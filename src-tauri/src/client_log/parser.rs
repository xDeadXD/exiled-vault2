use std::sync::OnceLock;

use chrono::{Local, NaiveDateTime, TimeZone};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::client_log::locales::{
    is_localized_ui_scene_sentinel, match_whisper_direction_prefix,
    normalize_whisper_currency_exact, parse_localized_system_event,
};
use crate::client_log::transitions::{ZoneTransition, ZoneTransitionReducer};
use crate::client_log::whispers::parse_localized_trade_whisper;
use crate::db::unix_timestamp;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ZoneKind {
    Hideout,
    Town,
    Campaign,
    Map,
    Pinnacle,
}

impl ZoneKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ZoneKind::Hideout => "hideout",
            ZoneKind::Town => "town",
            ZoneKind::Campaign => "campaign",
            ZoneKind::Map => "map",
            ZoneKind::Pinnacle => "pinnacle",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WhisperDirection {
    Incoming,
    Outgoing,
}

impl WhisperDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            WhisperDirection::Incoming => "incoming",
            WhisperDirection::Outgoing => "outgoing",
        }
    }
}

/// Minimal private chronological evidence collected from the final widening startup tail window
/// for 2-pass party-safe hydration (never serialized to UI events; never stores raw DMs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HydrationEvidenceEvent {
    ZoneTransition(ZoneTransition),
    PlayerAreaPresence {
        player_name: String,
        joined: bool,
        timestamp: i64,
    },
    TradeCounterparty {
        player_name: String,
        timestamp: i64,
    },
    LevelCandidate {
        character_name: String,
        class_name: Option<String>,
        level: u32,
        timestamp: i64,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HydratedLogState {
    pub current_zone_name: Option<String>,
    pub current_area_code: Option<String>,
    pub current_area_level: Option<u32>,
    pub zone_kind: Option<ZoneKind>,
    pub detected_character_name: Option<String>,
    pub detected_class_name: Option<String>,
    pub detected_level: Option<u32>,
    /// A confirmed low campaign zone can precede the final Town line in the startup tail.
    #[serde(default)]
    pub confirmed_campaign: bool,
    pub last_event_timestamp: Option<i64>,
    #[serde(skip, default)]
    pub evidence: Vec<HydrationEvidenceEvent>,
    #[serde(skip, default)]
    pub stream_reset: bool,
}

impl HydratedLogState {
    pub fn has_zone(&self) -> bool {
        self.current_zone_name.is_some() || self.current_area_code.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClientLogEvent {
    Hydrated(HydratedLogState),
    AreaGenerated {
        area_level: u32,
        area_code: String,
        seed: Option<u64>,
        zone_kind: ZoneKind,
        timestamp: i64,
    },
    ZoneEntered {
        zone_name: String,
        from_scene_fallback: bool,
        timestamp: i64,
    },
    ZoneTransition(ZoneTransition),
    LevelUp {
        character_name: String,
        class_name: Option<String>,
        level: u32,
        timestamp: i64,
    },
    PlayerDeath {
        character_name: String,
        zone_name: Option<String>,
        timestamp: i64,
    },
    PlayerAreaPresence {
        player_name: String,
        joined: bool,
        timestamp: i64,
    },
    TradeWhisper {
        direction: WhisperDirection,
        guild: Option<String>,
        player_name: String,
        item_name: String,
        price_amount: Option<f64>,
        price_currency: Option<String>,
        league: Option<String>,
        stash_tab: Option<String>,
        stash_x: Option<u32>,
        stash_y: Option<u32>,
        raw_message: String,
        timestamp: i64,
    },
}

/// Compiles user-supplied custom whisper regexes safely (linear-time `regex` crate; skips invalid patterns).
pub fn compile_custom_whisper_regexes(patterns: &[String]) -> Vec<Regex> {
    patterns
        .iter()
        .filter_map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            Regex::new(trimmed).ok()
        })
        .collect()
}

/// Validates a custom whisper regex pattern and optionally tests it against a sample whisper body.
pub fn validate_custom_whisper_regex(pattern: &str, sample: Option<&str>) -> Result<bool, String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err("Pattern cannot be empty.".to_string());
    }
    let re = Regex::new(trimmed).map_err(|e| format!("Invalid regex: {e}"))?;
    if let Some(s) = sample.filter(|t| !t.trim().is_empty()) {
        Ok(re.is_match(s.trim()))
    } else {
        Ok(true)
    }
}

/// Extracts the `YYYY/MM/DD` date prefix from a PoE 2 `Client.txt` line (stripping any leading UTF-8 BOM).
pub fn extract_log_date_prefix(line: &str) -> Option<&str> {
    let cleaned = line.trim_start_matches('\u{feff}');
    if cleaned.len() < 10 {
        return None;
    }
    let bytes = cleaned.as_bytes();
    if bytes[4] == b'/'
        && bytes[7] == b'/'
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        Some(&cleaned[..10])
    } else {
        None
    }
}

/// Parses a PoE 2 `Client.txt` local timestamp (`YYYY/MM/DD HH:MM:SS`) into a Unix epoch timestamp.
pub fn parse_log_timestamp(line: &str) -> Option<i64> {
    let cleaned = line.trim_start_matches('\u{feff}');
    let ts_str = cleaned.get(..19)?;
    let naive = NaiveDateTime::parse_from_str(ts_str, "%Y/%m/%d %H:%M:%S").ok()?;
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.timestamp())
        .or_else(|| Some(naive.and_utc().timestamp()))
}

/// Extracts the strict payload slice immediately following a real PoE 2 `Client.txt` header:
/// `YYYY/MM/DD HH:MM:SS <uptime> <hex> [INFO|DEBUG|WARN|CRIT Client <pid>] `.
/// Anchored at line start (after optional UTF-8 BOM) so a chat line containing `[INFO Client 1]`
/// can NEVER spoof a client log header!
pub fn extract_client_payload(line: &str) -> Option<(i64, &str)> {
    let cleaned = line.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']);
    if cleaned.is_empty() {
        return None;
    }

    static ANCHORED_HEADER_RE: OnceLock<Regex> = OnceLock::new();
    let header_re = ANCHORED_HEADER_RE.get_or_init(|| {
        Regex::new(
            r"^\d{4}/\d{2}/\d{2}\s+\d{2}:\d{2}:\d{2}\s+\d+\s+[0-9a-fA-F]+\s+\[(?:INFO|DEBUG|WARN|CRIT)\s+Client\s+\d+\]\s+",
        )
        .expect("valid anchored client log header regex")
    });

    let mat = header_re.find(cleaned)?;
    let timestamp = parse_log_timestamp(cleaned).unwrap_or_else(unix_timestamp);
    Some((timestamp, &cleaned[mat.end()..]))
}

/// Classifies a PoE 2 area code and level into `Hideout`, `Town`, `Campaign`, `Map`, or `Pinnacle`.
pub fn classify_area_code(area_code: &str, area_level: u32) -> ZoneKind {
    let lower = area_code.trim().to_ascii_lowercase();

    if lower.contains("hideout") {
        return ZoneKind::Hideout;
    }

    if lower.ends_with("_town")
        || lower.contains("endgame_town")
        || lower.contains("kingsmarch")
        || lower == "g1_town"
        || lower == "g2_town"
        || lower == "g3_town"
        || lower == "g4_town"
        || lower == "g_endgame_town"
        || lower.contains("zigguratrefuge")
        || lower.contains("ziggurat_refuge")
    {
        return ZoneKind::Town;
    }

    if lower.contains("uberboss")
        || lower.contains("pinnacle")
        || lower.contains("citadel")
        || lower.contains("monolith")
        || lower.contains("arbiter")
        || lower.contains("simulacrum")
        || lower.contains("xesht")
        || lower.contains("olroth")
        || lower.contains("kinginthemists")
        || lower.contains("trialmaster")
        || lower.contains("breachboss")
        || lower.contains("deliriumboss")
        || lower.contains("expeditionboss")
        || lower.contains("ritualboss")
        || lower.contains("boss_pin")
        || lower.starts_with("conquerors_castle_")
    {
        return ZoneKind::Pinnacle;
    }

    if lower.starts_with("map")
        || lower.starts_with("endgame_")
        || lower.starts_with("endgame")
        || lower.starts_with("atlas_")
        || lower.ends_with("_endgame")
        || lower.starts_with("expeditionlogbook")
        || lower.starts_with("expedition_logbook")
        || lower.starts_with("incursionhubendgame")
        || (lower.starts_with("incursiontemple") && area_level >= 65)
        || (lower.starts_with("conquerors_") && area_level >= 65)
        || (lower.contains("endgame") && !lower.contains("town"))
    {
        return ZoneKind::Map;
    }

    // Standard PoE 2 campaign act prefixes (G1_..G6_, C_G, plus legacy I1_..I3_ / P1_..P3_)
    if lower.starts_with("g1_")
        || lower.starts_with("g2_")
        || lower.starts_with("g3_")
        || lower.starts_with("g4_")
        || lower.starts_with("g5_")
        || lower.starts_with("g6_")
        || lower.starts_with("c_g")
        || lower.starts_with("i1_")
        || lower.starts_with("i2_")
        || lower.starts_with("i3_")
        || lower.starts_with("p1_")
        || lower.starts_with("p2_")
        || lower.starts_with("p3_")
    {
        return ZoneKind::Campaign;
    }

    if area_level >= 65 {
        ZoneKind::Map
    } else {
        ZoneKind::Campaign
    }
}

/// Returns true strictly for confirmed PoE 2 Campaign act area codes (`G1_..G6_`, `C_G*`,
/// legacy `I1_..I3_` / `P1_..P3_`, or low-level non-endgame `Conquerors_*` zones) — never
/// towns, hideouts, maps, or generic untagged `[SCENE]` lines.
pub fn is_confirmed_campaign_area_code(area_code: &str) -> bool {
    let lower = area_code.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.contains("hideout")
        || lower.ends_with("_town")
        || lower.contains("endgame")
        || lower.starts_with("conquerors_castle_")
    {
        return false;
    }
    lower.starts_with("g1_")
        || lower.starts_with("g2_")
        || lower.starts_with("g3_")
        || lower.starts_with("g4_")
        || lower.starts_with("g5_")
        || lower.starts_with("g6_")
        || lower.starts_with("c_g")
        || lower.starts_with("i1_")
        || lower.starts_with("i2_")
        || lower.starts_with("i3_")
        || lower.starts_with("p1_")
        || lower.starts_with("p2_")
        || lower.starts_with("p3_")
        || lower.starts_with("conquerors_")
}

/// Fallback zone classifier using human-readable zone name when no `AreaGenerated` code is available.
pub fn classify_zone_name(zone_name: &str, known_area_level: Option<u32>) -> ZoneKind {
    let trimmed = zone_name.trim();
    let lower = trimmed.to_ascii_lowercase();

    if lower.contains("hideout") {
        return ZoneKind::Hideout;
    }

    const TOWNS: &[&str] = &[
        "clearfell encampment",
        "the ardura caravan",
        "ardura caravan",
        "ziggurat encampment",
        "the ziggurat encampment",
        "the ziggurat refuge",
        "ziggurat refuge",
        "kingsmarch",
        "the hideaway",
        "hideaway",
        "all that remains",
        "the refuge",
        "the khari bazaar",
        "khari bazaar",
        "the glade",
    ];
    if TOWNS.contains(&lower.as_str()) {
        return ZoneKind::Town;
    }

    const PINNACLES: &[&str] = &[
        "the burning monolith",
        "the iron citadel",
        "iron citadel",
        "the copper citadel",
        "copper citadel",
        "the stone citadel",
        "stone citadel",
        "twisted domain",
        "crux of nothingness",
        "simulacrum",
        "the arbiter of ash",
    ];
    if PINNACLES.contains(&lower.as_str()) || lower.contains("citadel") || lower.contains("monolith") {
        return ZoneKind::Pinnacle;
    }

    if let Some(lvl) = known_area_level {
        if lvl >= 65 {
            return ZoneKind::Map;
        }
    }

    ZoneKind::Campaign
}

/// Parses a single PoE 2 `Client.txt` log line into a strongly-typed `ClientLogEvent`.
/// Enforces strict payload prefixing after `[INFO|DEBUG|WARN|CRIT Client <pid>] `:
/// - System events (`ZoneEntered`, `LevelUp`, `PlayerDeath`, `PlayerAreaPresence`) require `": "` prefix.
/// - `@From` / `@To` lines emit `TradeWhisper` ONLY when matching PoE 2 trade/bulk templates or `custom_regexes`.
pub fn parse_client_log_line(line: &str, custom_regexes: &[Regex]) -> Option<ClientLogEvent> {
    let (timestamp, payload) = extract_client_payload(line)?;

    // 1. AreaGenerated: `Generating level <N> area "<Code>" with seed <S>`
    if payload.starts_with("Generating level ") {
        return parse_area_generated(payload, timestamp);
    }

    // 2. `[SCENE] Set Source [<Zone>]` fallback awareness
    if payload.starts_with("[SCENE] Set Source") {
        return parse_scene_set_source(payload, timestamp);
    }

    // 3. System events strictly prefixed with `: ` (or rare direct `You have entered ` lines)
    if let Some(sys_msg) = payload.strip_prefix(": ") {
        return parse_localized_system_event(sys_msg, timestamp);
    }
    if payload.starts_with("You have entered ") {
        return parse_localized_system_event(payload, timestamp);
    }

    // 4. Multi-language Trade Whispers dispatched strictly by longest verified localized
    // direction prefix (`@From`, `@To`, `@Von`, `@An`, `@De`, `@À`, `@Para`, `@От кого`,
    // `@Кому`, `@差出人`, `@宛先`, `@จาก`, `@ถึง`, `@수신`, `@발신`, `@來自`, `@向`).
    if let Some(dir_match) = match_whisper_direction_prefix(payload) {
        return parse_localized_trade_whisper(
            dir_match.direction,
            dir_match.rest,
            dir_match.locale_hints,
            timestamp,
            custom_regexes,
        );
    }

    None
}

/// Returns true when a zone name or area code clearly refers to PoE 2's Endgame Town hub
/// (e.g. The Ziggurat Refuge / `g_endgame_town`).
pub fn is_endgame_town(zone_name: Option<&str>, area_code: Option<&str>) -> bool {
    if let Some(code) = area_code {
        let lower = code.trim().to_ascii_lowercase();
        if lower.contains("endgame_town")
            || lower == "g_endgame_town"
            || lower.contains("zigguratrefuge")
            || lower.contains("ziggurat_refuge")
        {
            return true;
        }
    }
    if let Some(name) = zone_name {
        let lower = name.trim().to_ascii_lowercase();
        if lower == "the ziggurat refuge" || lower == "ziggurat refuge" {
            return true;
        }
    }
    false
}

/// Silently scans a UTF-8-safe byte slice from the tail of `Client.txt` to resolve the player's
/// latest zone, `area_code`, `area_level`, `zone_kind`, and party-safe character level without
/// triggering whisper chimes, stash syncs, deaths, or OBS recordings.
pub fn hydrate_state_from_tail_bytes(tail_bytes: &[u8], started_mid_file: bool) -> HydratedLogState {
    hydrate_state_from_tail_bytes_with_regexes(tail_bytes, started_mid_file, &[])
}

/// Settings-aware silent startup tail hydration using the same compiled custom whisper regexes
/// as live tailing & import, performing a 2-pass party-safe reduction and capturing chronological
/// private evidence for `MappingService`.
pub fn hydrate_state_from_tail_bytes_with_regexes(
    tail_bytes: &[u8],
    started_mid_file: bool,
    custom_regexes: &[Regex],
) -> HydratedLogState {
    use std::collections::HashSet;

    use crate::mapping::identity::{
        decide_actor_ownership, normalize_character_key, ActorEventKind, IdentityDecision,
        IdentityDecisionContext, OtherPlayerTracker,
    };

    if tail_bytes.is_empty() {
        return HydratedLogState::default();
    }

    // Advance past any partial leading multi-byte UTF-8 continuation bytes
    let mut start = 0usize;
    while start < tail_bytes.len() && (tail_bytes[start] & 0b1100_0000) == 0b1000_0000 {
        start += 1;
    }

    // Drop the potentially torn first line when reading from the middle of a larger file
    if started_mid_file {
        if let Some(nl_pos) = tail_bytes[start..].iter().position(|&b| b == b'\n') {
            start += nl_pos + 1;
        } else {
            return HydratedLogState::default();
        }
    }

    let text = String::from_utf8_lossy(&tail_bytes[start..]);
    let mut state = HydratedLogState::default();
    let mut reducer = ZoneTransitionReducer::new();
    let mut reduced_events: Vec<ClientLogEvent> = Vec::new();

    for raw_line in text.lines() {
        let Some(event) = parse_client_log_line(raw_line, custom_regexes) else {
            continue;
        };
        reduced_events.extend(reducer.push_event(event));
    }
    reduced_events.extend(reducer.flush_all_events());

    // Pass 1: Build private evidence & collect ALL batch-local presence/trade counterparties
    // (including players whose leave/whisper appears AFTER their LevelUp in the same tail window).
    let mut batch_known_others: HashSet<String> = HashSet::new();
    for event in reduced_events {
        match event {
            ClientLogEvent::ZoneTransition(tr) => {
                state.evidence.push(HydrationEvidenceEvent::ZoneTransition(tr));
            }
            ClientLogEvent::PlayerAreaPresence {
                player_name,
                joined,
                timestamp,
            } => {
                if let Some(k) = normalize_character_key(&player_name) {
                    batch_known_others.insert(k);
                }
                state.evidence.push(HydrationEvidenceEvent::PlayerAreaPresence {
                    player_name,
                    joined,
                    timestamp,
                });
            }
            ClientLogEvent::TradeWhisper {
                player_name,
                timestamp,
                ..
            } => {
                if let Some(k) = normalize_character_key(&player_name) {
                    batch_known_others.insert(k);
                }
                state.evidence.push(HydrationEvidenceEvent::TradeCounterparty {
                    player_name,
                    timestamp,
                });
            }
            ClientLogEvent::LevelUp {
                character_name,
                class_name,
                level,
                timestamp,
            } => {
                state.evidence.push(HydrationEvidenceEvent::LevelCandidate {
                    character_name,
                    class_name,
                    level,
                    timestamp,
                });
            }
            _ => {}
        }
    }

    // Pass 2: Replay chronologically using the shared identity reducer so legacy summary fields
    // are already party-safe (never picking a party member or inheriting a prior character's class).
    let mut tracker = OtherPlayerTracker::new();
    let mut established_key: Option<String> = None;
    let mut awaiting_identity = false;

    for ev in &state.evidence {
        match ev {
            HydrationEvidenceEvent::ZoneTransition(tr) => {
                if !tr.is_enrichment {
                    tracker.on_new_physical_area();
                }
                if let (Some(ref code), Some(lvl)) = (&tr.area_code, tr.area_level) {
                    if tr.zone_kind == ZoneKind::Campaign
                        && lvl < 65
                        && is_confirmed_campaign_area_code(code)
                    {
                        state.confirmed_campaign = true;
                        if state.detected_level.is_some_and(|level| level >= 65) {
                            state.detected_character_name = None;
                            state.detected_class_name = None;
                            state.detected_level = None;
                            established_key = None;
                            awaiting_identity = true;
                        }
                    } else if matches!(tr.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle)
                        || (tr.zone_kind != ZoneKind::Hideout && lvl >= 65)
                    {
                        state.confirmed_campaign = false;
                    }
                    state.current_zone_name = Some(tr.display_label.clone());
                    state.current_area_code = Some(code.clone());
                    state.current_area_level = Some(lvl);
                    state.zone_kind = Some(tr.zone_kind);
                } else {
                    let resolved_kind =
                        classify_zone_name(&tr.display_label, state.current_area_level);
                    state.current_zone_name = Some(tr.display_label.clone());
                    state.zone_kind = Some(resolved_kind);
                    if resolved_kind == ZoneKind::Hideout || resolved_kind == ZoneKind::Town {
                        state.current_area_code = None;
                        state.current_area_level = None;
                    }
                }
                state.last_event_timestamp = Some(
                    state
                        .last_event_timestamp
                        .map_or(tr.timestamp, |prev| prev.max(tr.timestamp)),
                );
            }
            HydrationEvidenceEvent::PlayerAreaPresence {
                player_name,
                joined,
                timestamp,
            } => {
                tracker.on_presence(player_name, *joined);
                state.last_event_timestamp = Some(
                    state
                        .last_event_timestamp
                        .map_or(*timestamp, |prev| prev.max(*timestamp)),
                );
            }
            HydrationEvidenceEvent::TradeCounterparty {
                player_name,
                timestamp,
            } => {
                tracker.on_trade_counterparty(player_name);
                state.last_event_timestamp = Some(
                    state
                        .last_event_timestamp
                        .map_or(*timestamp, |prev| prev.max(*timestamp)),
                );
            }
            HydrationEvidenceEvent::LevelCandidate {
                character_name,
                class_name,
                level,
                timestamp,
            } => {
                let is_batch_other = normalize_character_key(character_name)
                    .as_deref()
                    .is_some_and(|k| batch_known_others.contains(k) || tracker.is_known_other(k));
                let ctx = IdentityDecisionContext {
                    actor_kind: ActorEventKind::LevelUp,
                    pinned_key: None,
                    pin_conflict: false,
                    established_key: established_key.as_deref(),
                    awaiting_identity,
                    is_known_other: is_batch_other,
                    is_removed: false,
                    is_disqualified_review: false,
                    other_players_in_area: tracker.other_players_in_current_area(),
                    zone_kind: state.zone_kind,
                    has_unpaused_endgame_run: false,
                    stream_uncertain: false,
                };
                let (norm_key, decision) = decide_actor_ownership(character_name, &ctx);
                match decision {
                    IdentityDecision::AcceptCurrent => {
                        if *level >= 65 {
                            state.confirmed_campaign = false;
                        }
                        awaiting_identity = false;
                        state.detected_character_name = Some(character_name.clone());
                        if let Some(cls) = class_name {
                            state.detected_class_name = Some(cls.clone());
                        }
                        state.detected_level = Some(*level);
                        state.last_event_timestamp = Some(
                            state
                                .last_event_timestamp
                                .map_or(*timestamp, |prev| prev.max(*timestamp)),
                        );
                    }
                    IdentityDecision::AcceptSoloSwitch => {
                        if *level >= 65 {
                            state.confirmed_campaign = false;
                        }
                        awaiting_identity = false;
                        established_key = norm_key;
                        state.detected_character_name = Some(character_name.clone());
                        // Clear old class on character switch so we NEVER inherit a prior alt's class!
                        state.detected_class_name = class_name.clone();
                        state.detected_level = Some(*level);
                        state.last_event_timestamp = Some(
                            state
                                .last_event_timestamp
                                .map_or(*timestamp, |prev| prev.max(*timestamp)),
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    state
}

fn parse_area_generated(payload: &str, timestamp: i64) -> Option<ClientLogEvent> {
    static AREA_RE: OnceLock<Regex> = OnceLock::new();
    let re = AREA_RE.get_or_init(|| {
        Regex::new(r#"^Generating level (\d+) area "([^"]+)"(?:\s+with seed (\d+))?"#)
            .expect("valid area generated regex")
    });

    let caps = re.captures(payload)?;
    let area_level: u32 = caps.get(1)?.as_str().parse().ok()?;
    let area_code = caps.get(2)?.as_str().trim().to_string();
    let seed = caps.get(3).and_then(|m| m.as_str().parse::<u64>().ok());
    let zone_kind = classify_area_code(&area_code, area_level);

    Some(ClientLogEvent::AreaGenerated {
        area_level,
        area_code,
        seed,
        zone_kind,
        timestamp,
    })
}

/// Returns true when a `[SCENE] Set Source [...]` name refers to a full-screen PoE 2 UI
/// overlay or non-gameplay screen (`Atlas`, `WorldMap`, `Act 1..6`, `Interlude 1..3`, `Cruel`,
/// `Endgame`, login/character select/menu screens) during which the Stash panel cannot be open.
/// Deliberately excludes transient loading sentinels (`(null)`, `(unknown)`, `loading`) so
/// brief area-load lines cannot leave UI suppression stuck active.
pub fn is_ui_overlay_scene_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "atlas"
            | "worldmap"
            | "world map"
            | "login"
            | "character_select"
            | "characterselect"
            | "selectcharacter"
            | "title"
            | "cruel"
            | "endgame"
    ) {
        return true;
    }
    if lower.starts_with("menu") {
        return true;
    }

    // Strict anchored check for World Map act selector UI tabs ("Act 1".."Act 6", "Interlude 1"..)
    static UI_OVERLAY_ACT_TAB_RE: OnceLock<Regex> = OnceLock::new();
    let ui_act_re = UI_OVERLAY_ACT_TAB_RE.get_or_init(|| {
        Regex::new(r"^(?:act|interlude)\s+\d+$").expect("valid ui act tab regex")
    });
    ui_act_re.is_match(&lower)
}

/// Inspects a raw `Client.txt` log line for full-screen UI-scene transitions (`Atlas`, `WorldMap`,
/// `Act 1..6`) vs returning to a real playable zone (`Hideout`, `Town`, `Map`, etc.):
/// - `Some(true)`: PoE 2 switched to a full-screen UI overlay (`[SCENE] Set Source [Atlas]`, etc.)
/// - `Some(false)`: PoE 2 returned to a real zone (`[SCENE] Set Source [<Hideout>]`, `You have entered`,
///   or `Generating level`)
/// - `None`: unrelated log line or transient `(null)`/`loading` sentinel
pub fn parse_ui_scene_overlay_transition(line: &str) -> Option<bool> {
    let (_timestamp, payload) = extract_client_payload(line)?;

    if payload.starts_with("Generating level ") {
        return Some(false);
    }

    if payload.starts_with("[SCENE] Set Source") {
        static UI_SCENE_RE: OnceLock<Regex> = OnceLock::new();
        let re = UI_SCENE_RE.get_or_init(|| {
            Regex::new(r#"^\[SCENE\]\s+Set Source\s+\[([^\]]+)\]"#)
                .expect("valid scene set source regex")
        });
        let caps = re.captures(payload)?;
        let raw_scene = caps.get(1)?.as_str().trim();
        if is_ui_overlay_scene_name(raw_scene) {
            return Some(true);
        }
        if !is_ignored_scene_name(raw_scene) {
            return Some(false);
        }
        return None;
    }

    let entered_msg = payload
        .strip_prefix(": ")
        .unwrap_or(payload)
        .trim();
    if let Some(rest) = entered_msg.strip_prefix("You have entered ") {
        let zone = rest.trim_end_matches('.').trim();
        if !is_ignored_scene_name(zone) {
            return Some(false);
        }
    }

    None
}

/// Returns true when a `[SCENE] Set Source [...]` or zone entry string is a non-zone UI overlay,
/// loading sentinel, or world-map/atlas tab rather than an actual playable PoE 2 instance.
/// Uses strict exact/anchored checks so real zone names containing substrings like "act"
/// (e.g., "Sanctuary", "Fractured Lake") are NEVER accidentally filtered out.
pub fn is_ignored_scene_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    if is_ui_overlay_scene_name(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if is_localized_ui_scene_sentinel(trimmed) {
        return true;
    }

    matches!(
        lower.as_str(),
        "(null)"
            | "null"
            | "(unknown)"
            | "unknown"
            | "(none)"
            | "none"
            | "(empty)"
            | "empty"
            | "loading"
    )
}

/// Converts a raw PoE 2 area code (e.g., `"MapSwampTower"` or `"Endgame_VaalCity"`) into
/// a clean human-readable fallback name when a display name is unavailable.
pub fn humanize_area_code(area_code: &str) -> String {
    let trimmed = area_code.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let stripped = trimmed
        .strip_prefix("MapUberBoss_")
        .or_else(|| trimmed.strip_prefix("MapBoss_"))
        .or_else(|| trimmed.strip_prefix("Map"))
        .or_else(|| trimmed.strip_prefix("Conquerors_Castle_"))
        .or_else(|| trimmed.strip_prefix("Conquerors_"))
        .or_else(|| trimmed.strip_prefix("ExpeditionLogBook_"))
        .or_else(|| trimmed.strip_prefix("Endgame_"))
        .or_else(|| trimmed.strip_prefix("Atlas_"))
        .unwrap_or(trimmed);
    let stripped = stripped.strip_suffix("_Endgame").unwrap_or(stripped);

    let mut out = String::with_capacity(stripped.len() + 8);
    let mut prev_is_lower = false;
    for ch in stripped.chars() {
        if ch == '_' || ch == '-' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            prev_is_lower = false;
        } else if ch.is_ascii_uppercase() && prev_is_lower {
            out.push(' ');
            out.push(ch);
            prev_is_lower = false;
        } else {
            out.push(ch);
            prev_is_lower = ch.is_ascii_lowercase();
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_scene_set_source(payload: &str, timestamp: i64) -> Option<ClientLogEvent> {
    static SCENE_RE: OnceLock<Regex> = OnceLock::new();
    let re = SCENE_RE.get_or_init(|| {
        Regex::new(r#"^\[SCENE\]\s+Set Source\s+\[([^\]]+)\]"#)
            .expect("valid scene set source regex")
    });

    let caps = re.captures(payload)?;
    let raw_scene = caps.get(1)?.as_str().trim();

    if is_ignored_scene_name(raw_scene) {
        return None;
    }

    Some(ClientLogEvent::ZoneEntered {
        zone_name: raw_scene.to_string(),
        from_scene_fallback: true,
        timestamp,
    })
}

pub fn normalize_whisper_currency(raw: &str) -> String {
    normalize_whisper_currency_exact(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_area_generated_and_classifies_poe2_zones() {
        let ev = parse_client_log_line(
            r#"2026/12/06 20:14:22 987123 cff94596 [DEBUG Client 4421] Generating level 80 area "MapUberBoss_IronCitadel" with seed 123456789"#,
            &[],
        )
        .expect("parse pinnacle");
        assert_eq!(
            ev,
            ClientLogEvent::AreaGenerated {
                area_level: 80,
                area_code: "MapUberBoss_IronCitadel".to_string(),
                seed: Some(123456789),
                zone_kind: ZoneKind::Pinnacle,
                timestamp: parse_log_timestamp("2026/12/06 20:14:22").unwrap(),
            }
        );

        let map_ev = parse_client_log_line(
            r#"2026/12/06 20:16:00 987123 cff94596 [DEBUG Client 4421] Generating level 79 area "MapExhumedRuins" with seed 9911"#,
            &[],
        )
        .expect("parse map");
        assert!(matches!(
            map_ev,
            ClientLogEvent::AreaGenerated {
                area_level: 79,
                zone_kind: ZoneKind::Map,
                ..
            }
        ));

        let ho_ev = parse_client_log_line(
            r#"2026/12/06 20:20:00 987123 cff94596 [DEBUG Client 4421] Generating level 60 area "HideoutLimestone" with seed 1"#,
            &[],
        )
        .expect("parse hideout");
        assert!(matches!(
            ho_ev,
            ClientLogEvent::AreaGenerated {
                zone_kind: ZoneKind::Hideout,
                ..
            }
        ));

        let town_ev = parse_client_log_line(
            r#"2026/12/06 20:21:00 987123 cff94596 [DEBUG Client 4421] Generating level 1 area "G1_town" with seed 1"#,
            &[],
        )
        .expect("parse town");
        assert!(matches!(
            town_ev,
            ClientLogEvent::AreaGenerated {
                zone_kind: ZoneKind::Town,
                ..
            }
        ));

        let camp_ev = parse_client_log_line(
            r#"2026/12/06 20:22:00 987123 cff94596 [DEBUG Client 4421] Generating level 4 area "G1_3" with seed 882"#,
            &[],
        )
        .expect("parse campaign");
        assert!(matches!(
            camp_ev,
            ClientLogEvent::AreaGenerated {
                zone_kind: ZoneKind::Campaign,
                ..
            }
        ));
    }

    #[test]
    fn parses_bom_prefixed_zone_level_death_presence_and_scene_fallback() {
        // Leading UTF-8 BOM on fresh/rotated files
        let zone = parse_client_log_line(
            "\u{feff}2026/12/06 20:14:22 987123 cff94596 [INFO Client 4421] : You have entered The Grelwood.",
            &[],
        )
        .expect("zone with bom");
        assert!(matches!(
            zone,
            ClientLogEvent::ZoneEntered {
                ref zone_name,
                from_scene_fallback: false,
                ..
            } if zone_name == "The Grelwood"
        ));

        // Scene fallback
        let scene = parse_client_log_line(
            "2026/12/06 20:14:22 987123 cff94596 [INFO Client 4421] [SCENE] Set Source [The Red Vale]",
            &[],
        )
        .expect("scene fallback");
        assert!(matches!(
            scene,
            ClientLogEvent::ZoneEntered {
                ref zone_name,
                from_scene_fallback: true,
                ..
            } if zone_name == "The Red Vale"
        ));
        assert!(parse_client_log_line(
            "2026/12/06 20:14:22 987123 cff94596 [INFO Client 4421] [SCENE] Set Source [login]",
            &[],
        )
        .is_none());

        // LevelUp with & without class
        let lvl = parse_client_log_line(
            "2026/12/06 20:15:10 987123 cff94596 [INFO Client 4421] : xDeadGEM (Gemling Legionnaire) is now level 97",
            &[],
        )
        .expect("level up");
        assert!(matches!(
            lvl,
            ClientLogEvent::LevelUp {
                ref character_name,
                class_name: Some(ref cls),
                level: 97,
                ..
            } if character_name == "xDeadGEM" && cls == "Gemling Legionnaire"
        ));

        // PlayerDeath
        let death = parse_client_log_line(
            "2026/12/06 20:18:01 987123 cff94596 [INFO Client 4421] : xDeadGEM has been slain.",
            &[],
        )
        .expect("death");
        assert!(matches!(
            death,
            ClientLogEvent::PlayerDeath { ref character_name, .. } if character_name == "xDeadGEM"
        ));

        // Presence joined & left
        let joined = parse_client_log_line(
            "2026/12/06 20:19:00 987123 cff94596 [INFO Client 4421] : TradeBuyer has joined the area.",
            &[],
        )
        .expect("joined");
        assert!(matches!(
            joined,
            ClientLogEvent::PlayerAreaPresence {
                ref player_name,
                joined: true,
                ..
            } if player_name == "TradeBuyer"
        ));

        let left = parse_client_log_line(
            "2026/12/06 20:19:45 987123 cff94596 [INFO Client 4421] : TradeBuyer has left the area.",
            &[],
        )
        .expect("left");
        assert!(matches!(
            left,
            ClientLogEvent::PlayerAreaPresence {
                ref player_name,
                joined: false,
                ..
            } if player_name == "TradeBuyer"
        ));
    }

    #[test]
    fn parses_trade_whispers_and_ignores_casual_dms_and_chat_spoofs() {
        // Incoming with guild + stash coords
        let inc = parse_client_log_line(
            r#"2026/12/06 20:20:10 987123 cff94596 [INFO Client 4421] @From <Exiles> FastBuyer: Hi, I would like to buy your Headhunter Heavy Belt listed for 45 divine in Forbidden Rites (stash tab "Sell"; position: left 3, top 7)"#,
            &[],
        )
        .expect("incoming whisper with guild and coords");
        match inc {
            ClientLogEvent::TradeWhisper {
                direction,
                guild,
                player_name,
                item_name,
                price_amount,
                price_currency,
                league,
                stash_tab,
                stash_x,
                stash_y,
                ..
            } => {
                assert_eq!(direction, WhisperDirection::Incoming);
                assert_eq!(guild.as_deref(), Some("Exiles"));
                assert_eq!(player_name, "FastBuyer");
                assert_eq!(item_name, "Headhunter Heavy Belt");
                assert_eq!(price_amount, Some(45.0));
                assert_eq!(price_currency.as_deref(), Some("divine"));
                assert_eq!(league.as_deref(), Some("Forbidden Rites"));
                assert_eq!(stash_tab.as_deref(), Some("Sell"));
                assert_eq!(stash_x, Some(3));
                assert_eq!(stash_y, Some(7));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Outgoing without guild or stash coords
        let out = parse_client_log_line(
            r#"2026/12/06 20:21:10 987123 cff94596 [INFO Client 4421] @To SellerOne: Hi, I would like to buy your Astramentis Stellar Amulet listed for 120 exalted in Forbidden Rites"#,
            &[],
        )
        .expect("outgoing whisper without coords");
        assert!(matches!(
            out,
            ClientLogEvent::TradeWhisper {
                direction: WhisperDirection::Outgoing,
                guild: None,
                ref player_name,
                ref item_name,
                price_amount: Some(120.0),
                price_currency: Some(ref cur),
                stash_tab: None,
                ..
            } if player_name == "SellerOne" && item_name == "Astramentis Stellar Amulet" && cur == "exalt"
        ));

        // Bulk currency whisper
        let bulk = parse_client_log_line(
            r#"2026/12/06 20:22:10 987123 cff94596 [INFO Client 4421] @From BulkTrader: Hi, I'd like to buy your 5 Divine Orb for my 1960 Exalted Orb in Forbidden Rites."#,
            &[],
        )
        .expect("bulk whisper");
        assert!(matches!(
            bulk,
            ClientLogEvent::TradeWhisper {
                ref item_name,
                price_amount: Some(1960.0),
                price_currency: Some(ref cur),
                ..
            } if item_name == "5 Divine Orb" && cur == "exalt"
        ));

        // Custom regex support
        let custom = compile_custom_whisper_regexes(&[
            r"(?i)WTB\s+(?P<item>.+?)\s+for\s+(?P<price>\d+(?:\.\d+)?)\s*(?P<currency>\w+)"
                .to_string(),
            r"[unclosed_invalid_regex(".to_string(), // must be ignored without panicking
        ]);
        assert_eq!(custom.len(), 1);
        let custom_ev = parse_client_log_line(
            "2026/12/06 20:23:00 987123 cff94596 [INFO Client 4421] @From CustomUser: WTB Breach Ring for 25 ex",
            &custom,
        )
        .expect("custom regex whisper");
        assert!(matches!(
            custom_ev,
            ClientLogEvent::TradeWhisper {
                ref item_name,
                price_amount: Some(25.0),
                price_currency: Some(ref cur),
                ..
            } if item_name == "Breach Ring" && cur == "exalt"
        ));

        // Safeguard 3: Casual non-trade friend DMs MUST be ignored
        assert!(parse_client_log_line(
            "2026/12/06 20:24:00 987123 cff94596 [INFO Client 4421] @From FriendGuy: hey want to run a map?",
            &custom,
        )
        .is_none());
        assert!(parse_client_log_line(
            "2026/12/06 20:24:05 987123 cff94596 [INFO Client 4421] @To FriendGuy: sure give me 2 mins",
            &custom,
        )
        .is_none());

        // Chat spoof of system messages MUST be ignored
        assert!(parse_client_log_line(
            "2026/12/06 20:24:10 987123 cff94596 [INFO Client 4421] @From Troll: You have entered Iron Citadel.",
            &custom,
        )
        .is_none());
        assert!(parse_client_log_line(
            "2026/12/06 20:24:12 987123 cff94596 [INFO Client 4421] #GlobalPlayer: xDeadGEM has been slain.",
            &custom,
        )
        .is_none());
    }

    #[test]
    fn parses_debug_generating_level_and_hydrates_utf8_safe_tail() {
        let line_debug = r#"2026/12/08 14:10:01 12345 cff9 [DEBUG Client 8812] Generating level 60 area "HideoutLimestone" with seed 424242"#;
        let ev = parse_client_log_line(line_debug, &[]).expect("DEBUG Generating level must parse");
        assert!(matches!(
            ev,
            ClientLogEvent::AreaGenerated {
                area_level: 60,
                ref area_code,
                zone_kind: ZoneKind::Hideout,
                ..
            } if area_code == "HideoutLimestone"
        ));

        // Torn multi-byte UTF-8 continuation bytes + partial first line must be skipped cleanly
        let mut raw = vec![0x80, 0xBF, b'p', b'a', b'r', b't', b'i', b'a', b'l', b'\n'];
        raw.extend_from_slice(
            br#"2026/12/08 14:10:00 12345 cff9 [DEBUG Client 8812] Generating level 4 area "G1_4" with seed 777
2026/12/08 14:10:02 12345 cff9 [INFO Client 8812] : You have entered The Grelwood.
2026/12/08 14:10:15 12345 cff9 [INFO Client 8812] @From Buyer: Hi, I would like to buy your Headhunter listed for 50 divine in Forbidden Rites
"#,
        );
        let hydrated = hydrate_state_from_tail_bytes(&raw, true);
        assert_eq!(hydrated.current_zone_name.as_deref(), Some("The Grelwood"));
        assert_eq!(hydrated.current_area_code.as_deref(), Some("G1_4"));
        assert_eq!(hydrated.current_area_level, Some(4));
        assert_eq!(hydrated.zone_kind, Some(ZoneKind::Campaign));
    }

    #[test]
    fn ignores_null_unknown_atlas_and_act_ui_scenes_without_blocking_real_zones() {
        for ignored in [
            "(null)",
            "null",
            "(unknown)",
            "unknown",
            "none",
            "(none)",
            "Atlas",
            "Act 1",
            "Act 5",
            "Act 6",
            "Interlude 1",
            "Cruel",
            "login",
            "loading",
            "menu_main",
        ] {
            let line = format!(
                "2026/12/13 15:46:52 45942203 775ae813 [INFO Client 4616] [SCENE] Set Source [{ignored}]"
            );
            assert!(
                parse_client_log_line(&line, &[]).is_none(),
                "scene '{ignored}' must be ignored"
            );
        }

        // Real zones whose names contain substrings like "act" or "atlas" MUST still parse!
        for valid in [
            "Sanctuary",
            "Fractured Lake",
            "The Patriarch Halls",
            "The Catalyst",
            "Cenotes",
            "Labyrinth Hideout",
        ] {
            let line = format!(
                "2026/12/13 15:46:52 45942218 775ae813 [INFO Client 4616] [SCENE] Set Source [{valid}]"
            );
            let ev = parse_client_log_line(&line, &[])
                .unwrap_or_else(|| panic!("real zone '{valid}' must NOT be ignored"));
            assert!(matches!(
                ev,
                ClientLogEvent::ZoneEntered {
                    ref zone_name,
                    from_scene_fallback: true,
                    ..
                } if zone_name == valid
            ));
        }

        assert_eq!(humanize_area_code("MapSwampTower"), "Swamp Tower");
        assert_eq!(
            humanize_area_code("MapMothersoul_Male_Quest"),
            "Mothersoul Male Quest"
        );
    }

    #[test]
    fn tracks_ui_scene_overlay_transitions_for_atlas_acts_worldmap_and_real_zones() {
        // Opening Atlas / WorldMap / Act tabs triggers UI suppression (Some(true))
        // while still keeping `parse_client_log_line` returning None (zero ghost map runs!)
        for ui_scene in ["Atlas", "WorldMap", "World Map", "Act 1", "Act 5", "Act 6", "Interlude 2"] {
            let line = format!(
                "2026/12/14 09:30:00 1000 abc [INFO Client 4616] [SCENE] Set Source [{ui_scene}]"
            );
            assert_eq!(
                parse_ui_scene_overlay_transition(&line),
                Some(true),
                "scene '{ui_scene}' must activate UI overlay suppression"
            );
            assert!(parse_client_log_line(&line, &[]).is_none());
        }

        // Returning to Hideout or entering any real zone clears UI suppression (Some(false))
        for clear_line in [
            "2026/12/14 09:30:05 1005 abc [INFO Client 4616] [SCENE] Set Source [Limestone Hideout]",
            "2026/12/14 09:30:06 1006 abc [INFO Client 4616] [SCENE] Set Source [Sanctuary]",
            "2026/12/14 09:30:07 1007 abc [INFO Client 4616] : You have entered Limestone Hideout.",
            r#"2026/12/14 09:30:08 1008 abc [DEBUG Client 4616] Generating level 60 area "HideoutLimestone" with seed 12345"#,
        ] {
            assert_eq!(
                parse_ui_scene_overlay_transition(clear_line),
                Some(false),
                "line '{clear_line}' must clear UI overlay suppression"
            );
        }

        // Transient sentinels & unrelated chat lines must return None (never stick suppression on)
        for neutral_line in [
            "2026/12/14 09:30:01 1001 abc [INFO Client 4616] [SCENE] Set Source [(null)]",
            "2026/12/14 09:30:02 1002 abc [INFO Client 4616] [SCENE] Set Source [loading]",
            "2026/12/14 09:30:03 1003 abc [INFO Client 4616] @From Buyer: hi",
        ] {
            assert_eq!(
                parse_ui_scene_overlay_transition(neutral_line),
                None,
                "neutral line '{neutral_line}' must not alter UI overlay flag"
            );
        }
    }

    #[test]
    fn utf8_multibyte_lines_crossing_byte_19_never_panic() {
        // P1-1: Turkish, Cyrillic, and CJK lines where byte 19 lands inside a multi-byte char
        let samples = [
            "aaaaaaaaaaaaaaaaaağ",          // 18 ASCII + 2-byte 'ğ' across byte 19
            "Хорошо, приходите пожалуйста!", // Cyrillic across byte 19
            "中文玩家名字テスト文字列長い行", // CJK 3-byte chars across byte 19
            "C:\\Users\\ÇağrıŞahin\\İçerik\\Client.txt",
        ];
        for s in samples {
            assert_eq!(parse_log_timestamp(s), None);
            assert!(extract_client_payload(s).is_none());
            assert!(parse_client_log_line(s, &[]).is_none());
        }
    }
}
