pub mod analytics;
pub mod identity;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::debug;

use crate::client_log::parser::{
    classify_zone_name, humanize_area_code, is_confirmed_campaign_area_code, is_endgame_town,
    is_ignored_scene_name, ClientLogEvent, HydratedLogState, HydrationEvidenceEvent, ZoneKind,
};
use crate::client_log::transitions::{
    TransitionIdentity, TransitionSource, ZoneTransition, ZoneTransitionReducer,
};
use crate::client_log::PlayerDiedEvent;
use crate::db::{
    unix_timestamp, Database, DbCharacterHistorySummary, DetectedCharacterProfile, MapRunRecord,
    MapRunUpdate, MappingSessionRecord, NewMapRun,
};
use crate::error::{AppError, AppResult};
use crate::mapping::analytics::{
    compute_campaign_summary, compute_leveling_splits, compute_mapping_summary,
    CampaignSplitsSummary, LevelingSplitRow, LevelingSummaryMetrics, MappingSummaryMetrics,
};
use crate::mapping::identity::{
    decide_actor_ownership, normalize_character_key, should_replace_class_observation,
    ActorEventKind, ClassObservationRank, IdentityDecision, IdentityDecisionContext,
    OtherPlayerTracker, UnverifiedCandidateTracker,
};
use crate::state::OverlayRuntimeState;

/// Maximum pause window (15 min) for Safeguard 1: resuming an open map portal
/// when PoE 2 logs `: You have entered <Map>.` without a fresh `Generating level` line.
const NO_SEED_PORTAL_REENTRY_WINDOW_SECS: i64 = 15 * 60;

/// Cap single inter-map hideout gap attributed to a closing run (30 min) so overnight AFK
/// never distorts Hideout %.
const MAX_SINGLE_HIDEOUT_GAP_SECS: i64 = 30 * 60;

/// Unfocused PoE 2 inactivity threshold (10 min without `Client.txt` gameplay heartbeat)
/// before automatically pausing session accumulation. Focused PoE 2 stays active.
const SESSION_INACTIVITY_PAUSE_SECS: i64 = 10 * 60;

/// Maximum seconds a single 5s background tick can add (protects against OS sleep/hibernate jumps).
const MAX_SINGLE_TICK_DELTA_SECS: i64 = 15;

/// Minimum active map/zone duration before closing a zero-death, zero-hideout run (filters loading flickers).
const MIN_VALID_RUN_DURATION_SECS: i64 = 2;

#[derive(Debug, Clone)]
struct ActiveRunState {
    run_id: i64,
    session_id: i64,
    transition_identity: Option<TransitionIdentity>,
    map_name: String,
    area_code: String,
    area_level: u32,
    seed: Option<u64>,
    zone_kind: ZoneKind,
    started_at: i64,
    last_resumed_at: i64,
    accumulated_map_secs: i64,
    accumulated_hideout_secs: i64,
    paused_in_hideout_at: Option<i64>,
    /// Set when PoE 2 closes or goes unfocused-idle so offline gaps never inflate map/hideout timers.
    paused_offline_at: Option<i64>,
    deaths: u32,
    stash_start_snapshot_id: Option<i64>,
    /// True during historical replay for pre-existing duplicate runs (protected from ALL replay writes).
    read_only_duplicate: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GamePhase {
    Campaign,
    Endgame,
    #[default]
    Unknown,
}

/// Resolves whether the player is currently in PoE 2's Campaign Acts 1-6 or Endgame.
pub fn classify_game_phase(
    prev: GamePhase,
    zone_kind: Option<ZoneKind>,
    area_level: Option<u32>,
    zone_name: Option<&str>,
    area_code: Option<&str>,
    detected_char_level: Option<u32>,
) -> GamePhase {
    let is_high_level_char = detected_char_level.is_some_and(|lvl| lvl >= 65);
    if is_endgame_town(zone_name, area_code) {
        return GamePhase::Endgame;
    }

    match zone_kind {
        Some(ZoneKind::Map | ZoneKind::Pinnacle) => GamePhase::Endgame,
        Some(ZoneKind::Hideout) => {
            if prev == GamePhase::Campaign && !is_high_level_char {
                GamePhase::Campaign
            } else {
                GamePhase::Endgame
            }
        }
        Some(ZoneKind::Campaign) => {
            if area_level.is_some_and(|lvl| lvl >= 65) {
                return GamePhase::Endgame;
            }
            if is_high_level_char || prev == GamePhase::Endgame {
                let confirmed_low_campaign = area_level.is_some_and(|lvl| lvl < 65)
                    && area_code.is_some_and(is_confirmed_campaign_area_code);
                if confirmed_low_campaign {
                    GamePhase::Campaign
                } else {
                    GamePhase::Endgame
                }
            } else {
                GamePhase::Campaign
            }
        }
        Some(ZoneKind::Town) => {
            if area_level.is_some_and(|lvl| lvl >= 65)
                || is_high_level_char
                || prev == GamePhase::Endgame
            {
                GamePhase::Endgame
            } else {
                GamePhase::Campaign
            }
        }
        None => {
            if is_high_level_char {
                GamePhase::Endgame
            } else {
                prev
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CharacterChoiceSummary {
    pub character_name: String,
    pub class_name: Option<String>,
    pub level: Option<u32>,
    pub level_row_count: usize,
    pub last_seen_at: i64,
    pub can_pin: bool,
    pub can_remove: bool,
    pub unverified: bool,
    pub is_disqualified: bool,
}

#[derive(Debug)]
struct LiveMappingRuntime {
    transition_reducer: ZoneTransitionReducer,
    last_transition_identity: Option<TransitionIdentity>,
    location_kind: Option<ZoneKind>,
    game_phase: GamePhase,
    current_zone_name: Option<String>,
    current_area_code: Option<String>,
    current_area_level: Option<u32>,
    zone_entered_at: Option<i64>,
    active_run: Option<ActiveRunState>,
    awaiting_identity: bool,
    last_trusted_key_before_await: Option<String>,
    detected_character_name: Option<String>,
    detected_class_name: Option<String>,
    detected_class_observed_at: Option<i64>,
    detected_class_source_rank: ClassObservationRank,
    detected_level: Option<u32>,
    last_level_event_ts: Option<i64>,
    // Party-play isolation state
    active_league: Option<String>,
    identity_revision: u64,
    other_players: OtherPlayerTracker,
    unverified_candidates: UnverifiedCandidateTracker,
    pinned_character_name: Option<String>,
    confirmed_auto_character_name: Option<String>,
    pin_conflict: bool,
    removed_character_keys: HashSet<String>,
    removed_character_names: Vec<String>,
    disqualified_review_keys: HashSet<String>,
    stream_uncertain: bool,
    cached_db_league: Option<String>,
    cached_db_summaries: Vec<DbCharacterHistorySummary>,
    // Activity / pause tracking
    is_poe2_running: bool,
    is_poe2_focused: bool,
    last_activity_at: Option<i64>,
    last_tick_at: Option<i64>,
    session_paused: bool,
    session_pause_reason: Option<String>,
}

impl LiveMappingRuntime {
    fn bump_identity_revision(&mut self) {
        self.identity_revision = self.identity_revision.saturating_add(1);
    }

    fn pinned_key(&self) -> Option<String> {
        self.pinned_character_name
            .as_deref()
            .and_then(normalize_character_key)
    }

    fn confirmed_auto_key(&self) -> Option<String> {
        if self.awaiting_identity {
            return None;
        }
        self.confirmed_auto_character_name
            .as_deref()
            .and_then(normalize_character_key)
            .filter(|k| !self.is_key_disqualified(k))
    }

    fn established_key(&self) -> Option<String> {
        self.detected_character_name
            .as_deref()
            .and_then(normalize_character_key)
    }

    fn apply_class_observation(
        &mut self,
        class_name: Option<&str>,
        observed_at: i64,
        rank: ClassObservationRank,
    ) -> bool {
        if should_replace_class_observation(
            self.detected_class_name.as_deref(),
            self.detected_class_observed_at,
            self.detected_class_source_rank,
            class_name,
            observed_at,
            rank,
        ) {
            self.detected_class_name = class_name
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            self.detected_class_observed_at = Some(observed_at);
            self.detected_class_source_rank = rank;
            return true;
        }
        false
    }

    fn is_key_disqualified(&self, key: &str) -> bool {
        self.other_players.is_known_other(key)
            || self.removed_character_keys.contains(key)
            || self.disqualified_review_keys.contains(key)
    }

    fn has_unpaused_endgame_run(&self) -> bool {
        self.active_run.as_ref().is_some_and(|r| {
            matches!(r.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle)
                && r.paused_in_hideout_at.is_none()
        })
    }

    fn clear_detected_profile(&mut self) {
        self.detected_character_name = None;
        self.detected_class_name = None;
        self.detected_class_observed_at = None;
        self.detected_class_source_rank = ClassObservationRank::None;
        self.detected_level = None;
        self.last_level_event_ts = None;
    }

    fn resolve_profile_for_key(
        &self,
        target_key: &str,
        fallback_display_name: &str,
        now: i64,
    ) -> DetectedCharacterProfile {
        let db_match = self.cached_db_summaries.iter().find(|s| s.key == target_key);
        let same_runtime = self.established_key().as_deref() == Some(target_key);

        let mut best_class: Option<String> = None;
        let mut best_obs_at: Option<i64> = None;
        let mut best_rank = ClassObservationRank::None;

        if let Some(s) = db_match {
            if let Some(ref cls) = s.class_name {
                let ts = s.class_observed_at.unwrap_or(s.last_seen_at);
                let rank = ClassObservationRank::from_u8(s.class_source_rank)
                    .max(ClassObservationRank::ReplayOrDb);
                best_class = Some(cls.clone());
                best_obs_at = Some(ts);
                best_rank = rank;
            }
        }
        if same_runtime {
            if let Some(ref rt_cls) = self.detected_class_name {
                let rt_ts = self
                    .detected_class_observed_at
                    .or(self.last_level_event_ts)
                    .unwrap_or(now);
                let rt_rank = self
                    .detected_class_source_rank
                    .max(ClassObservationRank::CandidateOrHydration);
                if should_replace_class_observation(
                    best_class.as_deref(),
                    best_obs_at,
                    best_rank,
                    Some(rt_cls.as_str()),
                    rt_ts,
                    rt_rank,
                ) {
                    best_class = Some(rt_cls.clone());
                }
            }
        }

        let level = match (
            if same_runtime { self.detected_level } else { None },
            db_match.and_then(|s| s.level),
        ) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        DetectedCharacterProfile {
            character_name: db_match
                .map(|s| s.character_name.clone())
                .unwrap_or_else(|| fallback_display_name.to_string()),
            class_name: best_class,
            level,
            last_zone_name: self
                .current_zone_name
                .clone()
                .or_else(|| db_match.and_then(|s| s.last_zone_name.clone())),
            updated_at: db_match
                .map(|s| s.last_seen_at)
                .into_iter()
                .chain(if same_runtime {
                    self.last_level_event_ts
                } else {
                    None
                })
                .max()
                .unwrap_or(now),
        }
    }

    fn resolve_profile_from_cache(&self, now: i64) -> Option<DetectedCharacterProfile> {
        if let Some(pin_name) = self.pinned_character_name.as_deref() {
            let pin_key = normalize_character_key(pin_name)?;
            if self.pin_conflict || self.is_key_disqualified(&pin_key) {
                return None;
            }
            return Some(self.resolve_profile_for_key(&pin_key, pin_name, now));
        }

        if self.awaiting_identity {
            return None;
        }

        // Positive ownership required: Auto ONLY resolves an independently confirmed Auto
        // character — NEVER auto-promoting arbitrary historical DB records!
        if let Some(auto_name) = self.confirmed_auto_character_name.as_deref() {
            let auto_key = normalize_character_key(auto_name)?;
            if !self.is_key_disqualified(&auto_key) {
                return Some(self.resolve_profile_for_key(&auto_key, auto_name, now));
            }
        }

        None
    }

    fn apply_resolved_profile_to_runtime(&mut self, now: i64) {
        if let Some(profile) = self.resolve_profile_from_cache(now) {
            let next_key = normalize_character_key(&profile.character_name);
            let cur_key = self.established_key();
            if cur_key != next_key {
                self.clear_detected_profile();
                self.detected_character_name = Some(profile.character_name);
                if let Some(ref cls) = profile.class_name {
                    self.detected_class_name = Some(cls.clone());
                    self.detected_class_observed_at = Some(profile.updated_at);
                    self.detected_class_source_rank = ClassObservationRank::ReplayOrDb;
                }
                self.detected_level = profile.level;
            } else {
                if let Some(ref cls) = profile.class_name {
                    self.apply_class_observation(
                        Some(cls.as_str()),
                        profile.updated_at,
                        ClassObservationRank::ReplayOrDb,
                    );
                }
                if let Some(pl) = profile.level {
                    self.detected_level = Some(self.detected_level.map_or(pl, |cur| cur.max(pl)));
                }
            }
        } else {
            self.clear_detected_profile();
        }
        self.game_phase = classify_game_phase(
            self.game_phase,
            self.location_kind,
            self.current_area_level,
            self.current_zone_name.as_deref(),
            self.current_area_code.as_deref(),
            self.detected_level,
        );
    }

    /// Re-evaluates whether an active pin, confirmed Auto identity, or current profile was just
    /// disqualified by new presence/trade evidence. Returns `(state_changed, cleared_confirmed_auto)`.
    fn handle_newly_disqualified_key(&mut self, key: &str, now: i64) -> (bool, bool) {
        let mut changed = false;
        let mut cleared_confirmed_auto = false;
        self.unverified_candidates.remove_key(key);

        if self
            .confirmed_auto_character_name
            .as_deref()
            .and_then(normalize_character_key)
            .as_deref()
            == Some(key)
        {
            self.confirmed_auto_character_name = None;
            cleared_confirmed_auto = true;
            changed = true;
        }

        if self.pinned_key().as_deref() == Some(key) {
            if !self.pin_conflict {
                self.pin_conflict = true;
                self.disqualified_review_keys.insert(key.to_string());
                self.clear_detected_profile();
                self.bump_identity_revision();
                changed = true;
            }
            return (changed, cleared_confirmed_auto);
        }

        if self.established_key().as_deref() == Some(key) || cleared_confirmed_auto {
            self.disqualified_review_keys.insert(key.to_string());
            self.clear_detected_profile();
            self.apply_resolved_profile_to_runtime(now);
            self.bump_identity_revision();
            changed = true;
        }
        (changed, cleared_confirmed_auto)
    }

    fn check_campaign_transition(&mut self, confirmed_in_tail: bool) {
        // An explicit pin is NEVER demoted by low campaign entry
        if self.pinned_character_name.is_some() {
            if confirmed_in_tail
                || (self.location_kind == Some(ZoneKind::Campaign)
                    && self.current_area_level.is_some_and(|level| level < 65)
                    && self
                        .current_area_code
                        .as_deref()
                        .is_some_and(is_confirmed_campaign_area_code))
            {
                self.game_phase = GamePhase::Campaign;
            }
            return;
        }

        if confirmed_in_tail
            || (self.location_kind == Some(ZoneKind::Campaign)
                && self.current_area_level.is_some_and(|level| level < 65)
                && self
                    .current_area_code
                    .as_deref()
                    .is_some_and(is_confirmed_campaign_area_code))
        {
            self.game_phase = GamePhase::Campaign;
            if self.detected_level.is_some_and(|level| level < 65) {
                return;
            }
            if let Some(prev_key) = self.established_key() {
                self.last_trusted_key_before_await = Some(prev_key);
            }
            self.clear_detected_profile();
            self.awaiting_identity = true;
            self.bump_identity_revision();
        }
    }

    fn build_character_choices(&self, resolved: Option<&DetectedCharacterProfile>) -> Vec<CharacterChoiceSummary> {
        let pinned_key = self.pinned_key();
        let mut seen: HashSet<String> = HashSet::new();
        let mut choices: Vec<CharacterChoiceSummary> = Vec::new();

        // 1. All DB-recorded characters in this league (including known polluted ones for cleanup!)
        for summary in &self.cached_db_summaries {
            seen.insert(summary.key.clone());
            let is_disq = self.is_key_disqualified(&summary.key);
            let is_pinned = pinned_key.as_deref() == Some(summary.key.as_str()) && !self.pin_conflict;
            let can_remove = summary.level_row_count > 0 && !is_pinned;
            let can_pin = !is_disq;
            choices.push(CharacterChoiceSummary {
                character_name: summary.character_name.clone(),
                class_name: summary.class_name.clone(),
                level: summary.level,
                level_row_count: summary.level_row_count,
                last_seen_at: summary.last_seen_at,
                can_pin,
                can_remove,
                unverified: false,
                is_disqualified: is_disq,
            });
        }

        // 2. Currently resolved profile if not yet persisted in DB (e.g., pinned custom or fresh solo)
        if let Some(prof) = resolved {
            if let Some(key) = normalize_character_key(&prof.character_name) {
                if seen.insert(key.clone()) {
                    let is_disq = self.is_key_disqualified(&key);
                    choices.push(CharacterChoiceSummary {
                        character_name: prof.character_name.clone(),
                        class_name: prof.class_name.clone(),
                        level: prof.level,
                        level_row_count: 0,
                        last_seen_at: prof.updated_at,
                        can_pin: !is_disq,
                        can_remove: false,
                        unverified: false,
                        is_disqualified: is_disq,
                    });
                }
            }
        }

        // 3. Pinned name if conflicted or without DB rows so the user can see/clear it
        if let Some(pin_name) = self.pinned_character_name.as_deref() {
            if let Some(key) = normalize_character_key(pin_name) {
                if seen.insert(key.clone()) {
                    let is_disq = self.is_key_disqualified(&key) || self.pin_conflict;
                    choices.push(CharacterChoiceSummary {
                        character_name: pin_name.to_string(),
                        class_name: None,
                        level: None,
                        level_row_count: 0,
                        last_seen_at: 0,
                        can_pin: !is_disq,
                        can_remove: false,
                        unverified: false,
                        is_disqualified: is_disq,
                    });
                }
            }
        }

        // 4. Bounded in-memory unverified candidates observed during cold-start party/map play
        for cand in self.unverified_candidates.list_newest_first() {
            if self.is_key_disqualified(&cand.key) || !seen.insert(cand.key.clone()) {
                continue;
            }
            choices.push(CharacterChoiceSummary {
                character_name: cand.character_name,
                class_name: cand.class_name,
                level: cand.level,
                level_row_count: 0,
                last_seen_at: cand.last_seen_at,
                can_pin: true,
                can_remove: false,
                unverified: true,
                is_disqualified: false,
            });
        }

        choices
    }
}

impl Default for LiveMappingRuntime {
    fn default() -> Self {
        Self {
            transition_reducer: ZoneTransitionReducer::new(),
            last_transition_identity: None,
            location_kind: None,
            game_phase: GamePhase::Unknown,
            current_zone_name: None,
            current_area_code: None,
            current_area_level: None,
            zone_entered_at: None,
            active_run: None,
            awaiting_identity: false,
            last_trusted_key_before_await: None,
            detected_character_name: None,
            detected_class_name: None,
            detected_class_observed_at: None,
            detected_class_source_rank: ClassObservationRank::None,
            detected_level: None,
            last_level_event_ts: None,
            active_league: None,
            identity_revision: 1,
            other_players: OtherPlayerTracker::new(),
            unverified_candidates: UnverifiedCandidateTracker::default(),
            pinned_character_name: None,
            confirmed_auto_character_name: None,
            pin_conflict: false,
            removed_character_keys: HashSet::new(),
            removed_character_names: Vec::new(),
            disqualified_review_keys: HashSet::new(),
            stream_uncertain: false,
            cached_db_league: None,
            cached_db_summaries: Vec::new(),
            is_poe2_running: false,
            is_poe2_focused: false,
            last_activity_at: None,
            last_tick_at: None,
            session_paused: true,
            session_pause_reason: Some("offline".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveMappingStateSnapshot {
    pub location_kind: String, // "idle" | "hideout" | "town" | "campaign" | "map" | "pinnacle"
    pub game_phase: GamePhase, // "campaign" | "endgame" | "unknown"
    pub current_zone_name: Option<String>,
    pub current_area_code: Option<String>,
    pub current_area_level: Option<u32>,
    pub zone_entered_at: Option<i64>,
    pub active_run_id: Option<i64>,
    pub active_run_map_name: Option<String>,
    pub active_run_started_at: Option<i64>,
    pub active_run_elapsed_secs: i64,
    pub active_run_hideout_secs: i64,
    pub active_run_deaths: u32,
    pub active_run_in_hideout: bool,
    pub active_session_id: Option<i64>,
    pub is_poe2_running: bool,
    pub session_paused: bool,
    pub session_pause_reason: Option<String>,
    pub active_session_elapsed_secs: i64,
    pub snapshot_generated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingDashboardPayload {
    pub league: String,
    pub live_state: LiveMappingStateSnapshot,
    pub character_profile: Option<DetectedCharacterProfile>,
    pub pinned_character_name: Option<String>,
    pub character_choices: Vec<CharacterChoiceSummary>,
    pub removed_character_names: Vec<String>,
    pub pin_conflict: bool,
    pub identity_revision: u64,
    pub sessions: Vec<MappingSessionRecord>,
    pub selected_session: Option<MappingSessionRecord>,
    pub mapping_summary: MappingSummaryMetrics,
    pub map_runs: Vec<MapRunRecord>,
    pub campaign_summary: CampaignSplitsSummary,
    pub campaign_runs: Vec<MapRunRecord>,
    pub leveling_summary: LevelingSummaryMetrics,
    pub leveling_splits: Vec<LevelingSplitRow>,
}

#[derive(Debug, Default)]
pub struct ReplayMappingStats {
    pub map_runs_imported: usize,
    pub campaign_splits_imported: usize,
    pub leveling_events_imported: usize,
    pub detected_character: Option<String>,
}

#[derive(Default)]
pub struct MappingService {
    /// Serializes all mutating identity/replay/session/event operations cleanly.
    /// Strict lock order: `write_gate` -> `runtime` -> `db` (never emit while locked).
    write_gate: Mutex<()>,
    runtime: Mutex<LiveMappingRuntime>,
    /// True while `Client.txt` reports a full-screen UI scene (`[SCENE] Set Source [Atlas]`,
    /// `[Act 1..6]`, `[WorldMap]`, etc.) so stash overlay polling pauses immediately (`0% CPU`).
    ui_scene_overlay_active: AtomicBool,
}

impl MappingService {
    pub fn advisor_identity(&self, league: &str) -> Option<String> {
        let rt = self.runtime.lock().ok()?;
        if rt.active_league.as_deref() != Some(league) || rt.pin_conflict {
            return None;
        }
        rt.pinned_key()
            .or_else(|| rt.confirmed_auto_key())
            .filter(|k| !rt.is_key_disqualified(k))
    }

    fn sync_league_state_from_db_locked(
        db: &Database,
        league: &str,
        rt: &mut LiveMappingRuntime,
        force_reload: bool,
    ) {
        let league_changed = rt.active_league.as_deref() != Some(league);
        let cache_stale = force_reload || league_changed || rt.cached_db_league.as_deref() != Some(league);
        if !cache_stale {
            return;
        }

        if league_changed {
            rt.active_league = Some(league.to_string());
            rt.clear_detected_profile();
            rt.awaiting_identity = false;
            rt.last_trusted_key_before_await = None;
            rt.disqualified_review_keys.clear();
            rt.unverified_candidates.clear();
            rt.pin_conflict = false;
            rt.bump_identity_revision();
        }

        match db.get_pinned_character(league) {
            Ok(pin) => {
                rt.pinned_character_name = pin;
                // Check if loaded pin conflicts with already-known other players
                if let Some(pin_key) = rt.pinned_key() {
                    rt.pin_conflict = rt.other_players.is_known_other(&pin_key)
                        || rt.disqualified_review_keys.contains(&pin_key);
                } else {
                    rt.pin_conflict = false;
                }
            }
            Err(_) => {
                // Fail closed on corrupt/unreadable pin data — never silently relax a pin!
                rt.pin_conflict = true;
            }
        }

        if let Ok((removed_keys, removed_names)) = db.list_removed_characters(league) {
            rt.removed_character_keys = removed_keys;
            rt.removed_character_names = removed_names;
        }

        let current_log_ctx = db
            .get_settings()
            .map(|s| s.client_txt_path.trim().to_string())
            .unwrap_or_default();
        match db.get_confirmed_auto_character(league) {
            Ok(Some(rec)) => {
                let path_mismatch = !current_log_ctx.is_empty()
                    && !rec.log_path_context.is_empty()
                    && !rec.log_path_context.eq_ignore_ascii_case(&current_log_ctx);
                if path_mismatch || rt.is_key_disqualified(&rec.key) {
                    rt.confirmed_auto_character_name = None;
                } else {
                    rt.confirmed_auto_character_name = Some(rec.character_name);
                }
            }
            _ => {
                rt.confirmed_auto_character_name = None;
            }
        }

        if let Ok(summaries) = db.list_league_character_summaries(league) {
            rt.cached_db_summaries = summaries;
            rt.cached_db_league = Some(league.to_string());
        }

        let now = unix_timestamp();
        rt.apply_resolved_profile_to_runtime(now);
    }

    /// Seeds pin, manual removals, and eligible DB identity before the watcher starts.
    pub fn hydrate_character_from_db(&self, db: &Database, league: &str) {
        let Ok(_gate) = self.write_gate.lock() else {
            return;
        };
        let Ok(mut rt) = self.runtime.lock() else {
            return;
        };
        Self::sync_league_state_from_db_locked(db, league, &mut rt, true);
    }

    /// Resets stream/league-scoped identity state cleanly when league or `Client.txt` path changes.
    pub fn on_league_or_log_path_changed(&self, db: &Database, league: &str, path_changed: bool) {
        let Ok(_gate) = self.write_gate.lock() else {
            return;
        };
        let Ok(mut rt) = self.runtime.lock() else {
            return;
        };
        if path_changed {
            rt.transition_reducer.reset_stream();
            rt.last_transition_identity = None;
            rt.other_players.reset_all();
            rt.unverified_candidates.clear();
            rt.disqualified_review_keys.clear();
            rt.confirmed_auto_character_name = None;
            rt.stream_uncertain = false;
            let _ = db.clear_all_confirmed_auto_characters();
        }
        Self::sync_league_state_from_db_locked(db, league, &mut rt, true);
        rt.bump_identity_revision();
    }

    /// Marks the live event stream uncertain after broadcast lag until resynchronized by a clean zone boundary.
    pub fn on_broadcast_lag(&self) {
        if let Ok(mut rt) = self.runtime.lock() {
            rt.stream_uncertain = true;
            rt.other_players.on_new_physical_area();
        }
    }

    /// Lightweight synchronous snapshot for `tab_detector.rs` Hideout-only gating.
    pub fn current_zone_snapshot(&self) -> (Option<ZoneKind>, GamePhase, Option<String>) {
        match self.runtime.lock() {
            Ok(rt) => (rt.location_kind, rt.game_phase, rt.current_zone_name.clone()),
            Err(_) => (None, GamePhase::Unknown, None),
        }
    }

    /// Updates the lock-free full-screen UI-scene overlay flag (`Atlas`, `Act 1..6`, `WorldMap`).
    pub fn set_ui_scene_overlay_active(&self, active: bool) -> bool {
        self.ui_scene_overlay_active.swap(active, Ordering::SeqCst) != active
    }

    /// Lock-free check used by `tab_detector.rs` to suspend `BitBlt` polling while Atlas/WorldMap is open.
    pub fn is_ui_scene_overlay_active(&self) -> bool {
        self.ui_scene_overlay_active.load(Ordering::SeqCst)
    }

    /// Subscribes to the live `ClientLogService` broadcast channel.
    pub fn spawn_subscriber(app: AppHandle, mut rx: broadcast::Receiver<ClientLogEvent>) {
        tauri::async_runtime::spawn(async move {
            loop {
                let event = match rx.recv().await {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        debug!("MappingService subscriber lagged by {n} events");
                        if let Some(mapping) = app.try_state::<MappingService>() {
                            mapping.on_broadcast_lag();
                        }
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };

                let (Some(db), Some(mapping)) = (
                    app.try_state::<Database>(),
                    app.try_state::<MappingService>(),
                ) else {
                    continue;
                };
                let settings = db.get_settings().unwrap_or_default();
                let league = settings.league.clone();

                match mapping.handle_event(&db, &league, &event, false) {
                    Ok(outcome) => {
                        if let Some(died_evt) = outcome.player_died {
                            let _ = app.emit("player-died", &died_evt);
                        }
                        if outcome.state_changed {
                            let (zone_kind, _, _) = mapping.current_zone_snapshot();
                            if !crate::stash::tab_detector::is_stash_auto_detect_allowed(
                                zone_kind,
                                settings.stash_auto_detect_in_towns,
                            ) {
                                crate::stash::tab_detector::force_hide_stash_overlay_outside_hideout(
                                    &app,
                                    &db,
                                    &league,
                                );
                            }
                            if let Ok(dash) = mapping.get_dashboard(&db, &league, None) {
                                let _ = app.emit("mapping-state-updated", &dash);
                            }
                        }
                    }
                    Err(err) => {
                        debug!("MappingService event handling error: {err}");
                    }
                }
            }
        });
    }

    /// Lightweight 5-second background ticker accumulating active in-game session seconds.
    pub fn spawn_session_ticker(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            let mut ticks_since_emit: u32 = 0;
            loop {
                interval.tick().await;
                let (Some(db), Some(mapping), Some(overlay)) = (
                    app.try_state::<Database>(),
                    app.try_state::<MappingService>(),
                    app.try_state::<OverlayRuntimeState>(),
                ) else {
                    continue;
                };
                if overlay.is_quitting.load(Ordering::SeqCst) {
                    break;
                }
                let league = db.get_settings().map(|s| s.league).unwrap_or_default();
                let (poe2_running, poe2_focused) = overlay
                    .game_window
                    .lock()
                    .map(|gw| (gw.detected, gw.focused && !gw.minimized))
                    .unwrap_or((false, false));
                let now = unix_timestamp();

                match mapping.sync_activity_tick(&db, &league, poe2_running, poe2_focused, now) {
                    Ok(pause_state_changed) => {
                        ticks_since_emit = ticks_since_emit.saturating_add(1);
                        let should_emit =
                            pause_state_changed || (poe2_running && ticks_since_emit >= 3);
                        if should_emit {
                            ticks_since_emit = 0;
                            if let Ok(dash) = mapping.get_dashboard(&db, &league, None) {
                                let _ = app.emit("mapping-state-updated", &dash);
                            }
                        }
                    }
                    Err(err) => {
                        debug!("MappingService session ticker error: {err}");
                    }
                }
            }
        });
    }

    pub fn sync_activity_tick(
        &self,
        db: &Database,
        league: &str,
        poe2_running: bool,
        poe2_focused: bool,
        now_ts: i64,
    ) -> AppResult<bool> {
        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let was_running = rt.is_poe2_running;
        let prev_paused = rt.session_paused;
        let prev_reason = rt.session_pause_reason.clone();

        rt.is_poe2_running = poe2_running;
        rt.is_poe2_focused = poe2_running && poe2_focused;

        if poe2_running && (!was_running || poe2_focused) {
            rt.last_activity_at = Some(now_ts);
        }

        let (next_paused, next_reason) = if !poe2_running {
            (true, Some("offline".to_string()))
        } else if !poe2_focused
            && rt
                .last_activity_at
                .is_none_or(|last| now_ts.saturating_sub(last) > SESSION_INACTIVITY_PAUSE_SECS)
        {
            (true, Some("idle".to_string()))
        } else {
            (false, None)
        };

        rt.session_paused = next_paused;
        rt.session_pause_reason = next_reason.clone();

        if next_paused {
            if let Some(ref mut run) = rt.active_run {
                if run.paused_offline_at.is_none() {
                    if let Some(ho_ts) = run.paused_in_hideout_at {
                        run.accumulated_hideout_secs +=
                            (now_ts - ho_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
                        run.paused_in_hideout_at = Some(now_ts);
                    } else {
                        run.accumulated_map_secs += (now_ts - run.last_resumed_at).max(0);
                        run.last_resumed_at = now_ts;
                    }
                    run.paused_offline_at = Some(now_ts);
                    let _ = db.update_map_run(
                        run.run_id,
                        &MapRunUpdate {
                            ended_at: None,
                            duration_secs: run.accumulated_map_secs,
                            hideout_secs: run.accumulated_hideout_secs,
                            deaths: run.deaths,
                            net_currency_exalt: None,
                            net_currency_divine: None,
                            stash_end_snapshot_id: None,
                        },
                    );
                }
            }
            rt.last_tick_at = None;
        } else {
            if let Some(ref mut run) = rt.active_run {
                if run.paused_offline_at.take().is_some() {
                    run.last_resumed_at = now_ts;
                    if run.paused_in_hideout_at.is_some() {
                        run.paused_in_hideout_at = Some(now_ts);
                    }
                }
            }

            let delta = rt
                .last_tick_at
                .map(|prev| (now_ts - prev).clamp(0, MAX_SINGLE_TICK_DELTA_SECS))
                .unwrap_or(0);
            rt.last_tick_at = Some(now_ts);

            if delta > 0 {
                if let Ok(Some(sess)) = db.get_active_mapping_session(league) {
                    let _ = db.add_mapping_session_active_secs(sess.id, delta, now_ts);
                }
            }
        }

        Ok(prev_paused != next_paused || prev_reason != next_reason)
    }

    /// Safeguard 2: Silent, isolated 2-pass historical replay for "Import Today's Log".
    /// Never feeds historical transitions into live runtime, never mutates pre-existing duplicate
    /// runs, never broadcasts live alerts/OBS deaths, and merges newly learned counterparties cleanly.
    pub fn replay_historical_events(
        &self,
        db: &Database,
        league: &str,
        events: &[ClientLogEvent],
        now_ts: i64,
    ) -> AppResult<ReplayMappingStats> {
        let _gate = self
            .write_gate
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        // Snapshot current live identity & known-other state to seed the isolated replay runtime
        let mut replay_rt = {
            let mut live_rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            Self::sync_league_state_from_db_locked(db, league, &mut live_rt, true);

            let mut iso = LiveMappingRuntime {
                active_league: Some(league.to_string()),
                pinned_character_name: live_rt.pinned_character_name.clone(),
                confirmed_auto_character_name: live_rt.confirmed_auto_character_name.clone(),
                pin_conflict: live_rt.pin_conflict,
                removed_character_keys: live_rt.removed_character_keys.clone(),
                removed_character_names: live_rt.removed_character_names.clone(),
                disqualified_review_keys: live_rt.disqualified_review_keys.clone(),
                cached_db_league: live_rt.cached_db_league.clone(),
                cached_db_summaries: live_rt.cached_db_summaries.clone(),
                other_players: live_rt.other_players.clone(),
                ..Default::default()
            };
            iso.other_players.on_new_physical_area();
            if let Some(prof) = live_rt.resolve_profile_from_cache(now_ts) {
                iso.detected_character_name = Some(prof.character_name);
                iso.detected_class_name = prof.class_name;
                iso.detected_class_observed_at = live_rt.detected_class_observed_at.or(Some(prof.updated_at));
                iso.detected_class_source_rank = live_rt.detected_class_source_rank;
                iso.detected_level = prof.level;
            }
            iso
        };

        // Pass 1: Pre-reduce raw events with an isolated reducer & collect ALL batch-local
        // presence/trade counterparties (handles >500 unique names without losing disqualifications).
        let mut replay_reducer = ZoneTransitionReducer::new();
        let mut normalized_events: Vec<ClientLogEvent> = Vec::with_capacity(events.len());
        let mut batch_known_others: HashSet<String> = HashSet::new();
        let mut replay_learned_others = OtherPlayerTracker::new();

        for ev in events {
            match ev {
                ClientLogEvent::ZoneTransition(tr) => {
                    normalized_events.push(ClientLogEvent::ZoneTransition(tr.clone()));
                }
                ClientLogEvent::Hydrated(_) => {}
                other => {
                    normalized_events.extend(replay_reducer.push_event(other.clone()));
                }
            }
        }
        normalized_events.extend(replay_reducer.flush_all_events());

        for ev in &normalized_events {
            match ev {
                ClientLogEvent::PlayerAreaPresence { player_name, .. } => {
                    if let Some(key) = normalize_character_key(player_name) {
                        batch_known_others.insert(key.clone());
                        replay_learned_others.record_known_key(key);
                    }
                }
                ClientLogEvent::TradeWhisper { player_name, .. } => {
                    if let Some(key) = normalize_character_key(player_name) {
                        batch_known_others.insert(key.clone());
                        replay_learned_others.record_known_key(key);
                    }
                }
                _ => {}
            }
        }

        // Check if any prepass counterparty disqualifies the seeded pin/profile
        for key in &batch_known_others {
            let _ = replay_rt.handle_newly_disqualified_key(key, now_ts);
        }

        // Pass 2: Chronologically replay onto the isolated runtime (NEVER mutating live runtime!)
        let mut stats = ReplayMappingStats::default();
        let mut last_event_ts: Option<i64> = None;

        for ev in &normalized_events {
            let ev_ts = event_timestamp(ev);
            last_event_ts = Some(ev_ts);

            let outcome = self.apply_single_event_locked(
                db,
                league,
                &mut replay_rt,
                ev,
                true,
                Some(&batch_known_others),
            )?;
            if outcome.inserted_map_run {
                stats.map_runs_imported += 1;
            }
            if outcome.inserted_campaign_run {
                stats.campaign_splits_imported += 1;
            }
            if outcome.inserted_leveling_event {
                stats.leveling_events_imported += 1;
            }
        }

        // Finalize any newly created replay-only run at `last_event_ts` so replay NEVER leaves
        // an orphaned second active run (while strictly protecting read_only_duplicate runs!).
        if let Some(last_ts) = last_event_ts {
            if let Some(open_run) = replay_rt.active_run.take() {
                if !open_run.read_only_duplicate {
                    close_active_run_in_db(db, &open_run, last_ts, true)?;
                }
            }
        }

        // Idempotent active-time floor sync on the active session
        if let Some(last_ts) = last_event_ts {
            if let Ok(Some(sess)) = db.get_active_mapping_session(league) {
                if let Ok(runs) = db.list_map_runs_for_session(sess.id, 300) {
                    let play_secs: i64 = runs
                        .iter()
                        .filter(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
                        .map(|r| r.duration_secs.max(0) + r.hideout_secs.max(0))
                        .sum();
                    let _ = db.ensure_mapping_session_active_floor(sess.id, play_secs, last_ts);
                }
            }
        }

        // Merge newly learned bounded counterparties into live runtime without replacing live
        // occupancy, evicting newer live evidence, or rewinding a newer live profile!
        let mut clear_auto_in_db = false;
        {
            let mut live_rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            live_rt
                .other_players
                .merge_historical_known_without_evicting_live(&replay_learned_others);
            for key in &batch_known_others {
                let (_, cleared_auto) = live_rt.handle_newly_disqualified_key(key, now_ts);
                if cleared_auto {
                    clear_auto_in_db = true;
                }
            }
            // Surface any eligible unverified candidates discovered during replay for one-click confirmation
            for cand in replay_rt.unverified_candidates.list_newest_first() {
                if !live_rt.is_key_disqualified(&cand.key) && !batch_known_others.contains(&cand.key) {
                    live_rt.unverified_candidates.record(
                        &cand.character_name,
                        cand.class_name.as_deref(),
                        cand.level,
                        cand.last_seen_at,
                    );
                }
            }
            Self::sync_league_state_from_db_locked(db, league, &mut live_rt, true);

            // Merge newer same-key replay class & max level (INCLUDING when pinned!), while
            // never rewinding newer live values and never switching Auto to an unconfirmed name.
            if let Some(rep_name) = replay_rt.detected_character_name.clone() {
                if let Some(rep_key) = normalize_character_key(&rep_name) {
                    let active_key = live_rt
                        .pinned_key()
                        .filter(|_| !live_rt.pin_conflict)
                        .or_else(|| live_rt.confirmed_auto_key());
                    if active_key.as_deref() == Some(rep_key.as_str())
                        && !live_rt.is_key_disqualified(&rep_key)
                    {
                        if let Some(ref rep_cls) = replay_rt.detected_class_name {
                            let rep_cls_ts = replay_rt
                                .detected_class_observed_at
                                .or(replay_rt.last_level_event_ts)
                                .unwrap_or(0);
                            live_rt.apply_class_observation(
                                Some(rep_cls.as_str()),
                                rep_cls_ts,
                                ClassObservationRank::ReplayOrDb,
                            );
                        }
                        if let Some(rl) = replay_rt.detected_level {
                            live_rt.detected_level =
                                Some(live_rt.detected_level.map_or(rl, |cur| cur.max(rl)));
                        }
                    }
                }
            }
            live_rt.game_phase = classify_game_phase(
                live_rt.game_phase,
                live_rt.location_kind,
                live_rt.current_area_level,
                live_rt.current_zone_name.as_deref(),
                live_rt.current_area_code.as_deref(),
                live_rt.detected_level,
            );
            live_rt.bump_identity_revision();
            stats.detected_character = live_rt
                .resolve_profile_from_cache(now_ts)
                .map(|p| p.character_name);
        }
        if clear_auto_in_db {
            let _ = db.set_confirmed_auto_character(league, None, "");
        }

        Ok(stats)
    }

    pub fn on_stash_snapshot_captured(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        snapshot_id: i64,
    ) {
        if let Ok(Some(sess)) = db.get_active_mapping_session(league) {
            let _ = db.update_mapping_session_snapshots(sess.id, Some(snapshot_id), Some(snapshot_id));
            if let Ok(runs) = db.list_map_runs_for_session(sess.id, 2) {
                if let Some(latest_run) = runs
                    .iter()
                    .find(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
                {
                    if let Some(start_id) = latest_run.stash_start_snapshot_id {
                        if start_id != snapshot_id {
                            if let Some((dex, ddiv)) =
                                compute_snapshot_pair_delta(db, start_id, snapshot_id)
                            {
                                let _ = db.update_map_run(
                                    latest_run.id,
                                    &MapRunUpdate {
                                        ended_at: latest_run.ended_at,
                                        duration_secs: latest_run.duration_secs,
                                        hideout_secs: latest_run.hideout_secs,
                                        deaths: latest_run.deaths,
                                        net_currency_exalt: Some(dex),
                                        net_currency_divine: Some(ddiv),
                                        stash_end_snapshot_id: Some(snapshot_id),
                                    },
                                );
                            }
                        }
                    }
                }
            }
            if let Ok(dash) = self.get_dashboard(db, league, None) {
                let _ = app.emit("mapping-state-updated", &dash);
            }
        }
    }

    // -----------------------------------------------------------------------
    // User Character Picker & Safe History Cleanup Mutations (§3.3)
    // -----------------------------------------------------------------------

    pub fn set_pinned_character(
        &self,
        db: &Database,
        league: &str,
        character_name: Option<&str>,
        requested_session_id: Option<i64>,
        expected_revision: Option<u64>,
    ) -> AppResult<MappingDashboardPayload> {
        let _gate = self
            .write_gate
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let now = unix_timestamp();
        let league_trimmed = league.trim();
        if league_trimmed.is_empty() {
            return Err(AppError::InvalidInput("Active league is required.".to_string()));
        }

        // Validate session ownership if specified
        if let Some(sid) = requested_session_id {
            let sess = db.get_mapping_session_by_id(sid)?;
            if sess.as_ref().is_none_or(|s| s.league != league_trimmed) {
                return Err(AppError::InvalidInput(
                    "Selected session does not belong to the active league.".to_string(),
                ));
            }
        }

        let target_display: Option<String> = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            Self::sync_league_state_from_db_locked(db, league_trimmed, &mut rt, false);
            if let Some(exp) = expected_revision {
                if rt.identity_revision != exp {
                    return Err(AppError::InvalidInput(
                        "Character list updated in the background. Please try again.".to_string(),
                    ));
                }
            }

            match character_name.map(str::trim).filter(|s| !s.is_empty()) {
                None => None, // Auto mode
                Some(raw_name) => {
                    let Some(norm_key) = normalize_character_key(raw_name) else {
                        return Err(AppError::InvalidInput("Invalid character name.".to_string()));
                    };
                    if rt.is_key_disqualified(&norm_key) {
                        return Err(AppError::InvalidInput(
                            "That player is a party or trade counterparty and cannot be pinned as your character."
                                .to_string(),
                        ));
                    }
                    // Must match a known eligible history record, current profile, or unverified candidate
                    let valid_candidate = rt
                        .cached_db_summaries
                        .iter()
                        .find(|s| s.key == norm_key)
                        .map(|s| s.character_name.clone())
                        .or_else(|| {
                            rt.unverified_candidates
                                .find_by_key(&norm_key)
                                .map(|c| c.character_name.clone())
                        })
                        .or_else(|| {
                            rt.detected_character_name.as_ref().and_then(|d| {
                                (normalize_character_key(d).as_deref() == Some(norm_key.as_str()))
                                    .then(|| d.clone())
                            })
                        });
                    let Some(canonical) = valid_candidate else {
                        return Err(AppError::InvalidInput(
                            "Select a detected character from the list or switch to Auto."
                                .to_string(),
                        ));
                    };
                    Some(canonical)
                }
            }
        };

        // Write DB FIRST (never update runtime before DB commits!)
        let saved_pin = db.set_pinned_character(league_trimmed, target_display.as_deref())?;
        // Explicit pin confirmation seeds this league's confirmed Auto identity;
        // unpinning (None -> Auto) retains that confirmed Auto identity!
        if let Some(ref pin_name) = saved_pin {
            let log_ctx = db
                .get_settings()
                .map(|s| s.client_txt_path.trim().to_string())
                .unwrap_or_default();
            let _ = db.set_confirmed_auto_character(league_trimmed, Some(pin_name), &log_ctx);
        }

        let mut cand_class_to_persist: Option<(String, String, i64)> = None;
        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.pinned_character_name = saved_pin.clone();
            rt.pin_conflict = false;
            rt.clear_detected_profile();
            if let Some(ref pin_name) = saved_pin {
                rt.confirmed_auto_character_name = Some(pin_name.clone());
                rt.awaiting_identity = false;
                rt.last_trusted_key_before_await = None;
                if let Some(k) = normalize_character_key(pin_name) {
                    if let Some(cand) = rt.unverified_candidates.find_by_key(&k).cloned() {
                        rt.detected_character_name = Some(pin_name.clone());
                        if let Some(ref cls) = cand.class_name {
                            rt.apply_class_observation(
                                Some(cls.as_str()),
                                cand.last_seen_at,
                                ClassObservationRank::CandidateOrHydration,
                            );
                            cand_class_to_persist =
                                Some((k.clone(), cls.clone(), cand.last_seen_at));
                        }
                        rt.detected_level = cand.level;
                        rt.unverified_candidates.remove_key(&k);
                    }
                }
            }
            Self::sync_league_state_from_db_locked(db, league_trimmed, &mut rt, true);
            rt.apply_resolved_profile_to_runtime(now);
            rt.bump_identity_revision();
        }
        if let Some((k, cls, ts)) = cand_class_to_persist {
            let _ = db.record_class_observation(
                league_trimmed,
                &k,
                &cls,
                ts,
                ClassObservationRank::CandidateOrHydration,
            );
        }

        self.get_dashboard(db, league_trimmed, requested_session_id)
    }

    pub fn remove_character_history(
        &self,
        db: &Database,
        league: &str,
        character_name: &str,
        expected_row_count: usize,
        requested_session_id: Option<i64>,
        expected_revision: Option<u64>,
    ) -> AppResult<MappingDashboardPayload> {
        let _gate = self
            .write_gate
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let now = unix_timestamp();
        let league_trimmed = league.trim();
        if league_trimmed.is_empty() {
            return Err(AppError::InvalidInput("Active league is required.".to_string()));
        }
        let Some(norm_key) = normalize_character_key(character_name) else {
            return Err(AppError::InvalidInput("Invalid character name.".to_string()));
        };
        if let Some(sid) = requested_session_id {
            let sess = db.get_mapping_session_by_id(sid)?;
            if sess.as_ref().is_none_or(|s| s.league != league_trimmed) {
                return Err(AppError::InvalidInput(
                    "Selected session does not belong to the active league.".to_string(),
                ));
            }
        }

        let (display_name, replacement_char) = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            Self::sync_league_state_from_db_locked(db, league_trimmed, &mut rt, true);
            if let Some(exp) = expected_revision {
                if rt.identity_revision != exp {
                    return Err(AppError::InvalidInput(
                        "Character history changed. Refresh and confirm again.".to_string(),
                    ));
                }
            }
            // Refuse removing the currently active pinned character (require Auto or another pin first)
            if !rt.pin_conflict && rt.pinned_key().as_deref() == Some(norm_key.as_str()) {
                return Err(AppError::InvalidInput(
                    "Switch to Auto or pin another character before removing this character's history."
                        .to_string(),
                ));
            }
            let Some(target) = rt.cached_db_summaries.iter().find(|s| s.key == norm_key) else {
                return Err(AppError::InvalidInput(
                    "No leveling records found for that character in this league.".to_string(),
                ));
            };
            if target.level_row_count == 0 {
                return Err(AppError::InvalidInput(
                    "No leveling records exist to remove for that character.".to_string(),
                ));
            }
            // v1.1.8 §2.1-2.2: Never auto-promote an unconfirmed DB history row onto the active
            // session label — only use a remaining valid pinned or confirmed Auto identity!
            let next_eligible = if !rt.pin_conflict {
                rt.pinned_character_name
                    .as_ref()
                    .filter(|p| {
                        normalize_character_key(p)
                            .as_deref()
                            .is_some_and(|k| k != norm_key && !rt.is_key_disqualified(k))
                    })
                    .cloned()
                    .or_else(|| {
                        rt.confirmed_auto_character_name
                            .as_ref()
                            .filter(|c| {
                                normalize_character_key(c)
                                    .as_deref()
                                    .is_some_and(|k| k != norm_key && !rt.is_key_disqualified(k))
                            })
                            .cloned()
                    })
            } else {
                None
            };
            (target.character_name.clone(), next_eligible)
        };

        // Atomic DB removal + exclusion write + active session repair
        db.remove_character_history_tx(
            league_trimmed,
            &norm_key,
            &display_name,
            expected_row_count,
            replacement_char.as_deref(),
        )?;

        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.unverified_candidates.remove_key(&norm_key);
            if rt.established_key().as_deref() == Some(norm_key.as_str()) {
                rt.clear_detected_profile();
            }
            Self::sync_league_state_from_db_locked(db, league_trimmed, &mut rt, true);
            rt.apply_resolved_profile_to_runtime(now);
            rt.bump_identity_revision();
        }

        self.get_dashboard(db, league_trimmed, requested_session_id)
    }

    pub fn allow_character_detection(
        &self,
        db: &Database,
        league: &str,
        character_name: &str,
        requested_session_id: Option<i64>,
        expected_revision: Option<u64>,
    ) -> AppResult<MappingDashboardPayload> {
        let _gate = self
            .write_gate
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let now = unix_timestamp();
        let league_trimmed = league.trim();
        if league_trimmed.is_empty() {
            return Err(AppError::InvalidInput("Active league is required.".to_string()));
        }
        let Some(norm_key) = normalize_character_key(character_name) else {
            return Err(AppError::InvalidInput("Invalid character name.".to_string()));
        };
        if let Some(sid) = requested_session_id {
            let sess = db.get_mapping_session_by_id(sid)?;
            if sess.as_ref().is_none_or(|s| s.league != league_trimmed) {
                return Err(AppError::InvalidInput(
                    "Selected session does not belong to the active league.".to_string(),
                ));
            }
        }

        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            Self::sync_league_state_from_db_locked(db, league_trimmed, &mut rt, false);
            if let Some(exp) = expected_revision {
                if rt.identity_revision != exp {
                    return Err(AppError::InvalidInput(
                        "Character list updated in the background. Please try again.".to_string(),
                    ));
                }
            }
        }

        // Remove ONLY the manual exclusion (never rewrites history; user can reimport if desired)
        db.allow_removed_character(league_trimmed, &norm_key)?;

        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.disqualified_review_keys.remove(&norm_key);
            Self::sync_league_state_from_db_locked(db, league_trimmed, &mut rt, true);
            rt.apply_resolved_profile_to_runtime(now);
            rt.bump_identity_revision();
        }

        self.get_dashboard(db, league_trimmed, requested_session_id)
    }

    // -----------------------------------------------------------------------
    // Session CRUD & Dashboard
    // -----------------------------------------------------------------------

    pub fn start_new_session(
        &self,
        db: &Database,
        league: &str,
        notes: Option<&str>,
    ) -> AppResult<MappingDashboardPayload> {
        let _gate = self
            .write_gate
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let now = unix_timestamp();
        let latest_snap_id = db
            .list_stash_snapshots(league, 1)?
            .first()
            .map(|s| s.id);

        let char_name = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            Self::sync_league_state_from_db_locked(db, league, &mut rt, false);
            if let Some(open) = rt.active_run.take() {
                close_active_run_in_db(db, &open, now, false)?;
            }
            rt.resolve_profile_from_cache(now)
                .map(|p| p.character_name)
                .unwrap_or_default()
        };

        let sess = db.create_mapping_session(
            league,
            &char_name,
            now,
            latest_snap_id,
            notes.unwrap_or(""),
        )?;
        self.get_dashboard(db, league, Some(sess.id))
    }

    pub fn reset_current_session(
        &self,
        db: &Database,
        league: &str,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        {
            let _gate = self
                .write_gate
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.active_run = None;
            if let Some(active) = db.get_active_mapping_session(league)? {
                db.clear_runs_for_session(active.id)?;
                db.end_mapping_session(active.id, now)?;
            }
        }
        self.start_new_session(db, league, Some("Reset session"))
    }

    pub fn end_session(
        &self,
        db: &Database,
        league: &str,
        session_id: i64,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        {
            let _gate = self
                .write_gate
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            if let Some(open) = rt.active_run.as_ref() {
                if open.session_id == session_id {
                    let open = rt.active_run.take().unwrap();
                    close_active_run_in_db(db, &open, now, false)?;
                }
            }
            db.end_mapping_session(session_id, now)?;
        }
        self.get_dashboard(db, league, Some(session_id))
    }

    pub fn delete_run(
        &self,
        db: &Database,
        league: &str,
        run_id: i64,
        selected_session_id: Option<i64>,
    ) -> AppResult<MappingDashboardPayload> {
        {
            let _gate = self
                .write_gate
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            if rt.active_run.as_ref().map(|r| r.run_id) == Some(run_id) {
                rt.active_run = None;
            }
            db.delete_map_run(run_id)?;
        }
        self.get_dashboard(db, league, selected_session_id)
    }

    pub fn get_dashboard(
        &self,
        db: &Database,
        league: &str,
        requested_session_id: Option<i64>,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        let sessions = db.list_mapping_sessions(league, 30)?;
        let selected_session = match requested_session_id {
            Some(id) => sessions
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .or_else(|| {
                    db.get_mapping_session_by_id(id)
                        .ok()
                        .flatten()
                        .filter(|s| s.league == league)
                }),
            None => sessions
                .iter()
                .find(|s| s.active)
                .cloned()
                .or_else(|| sessions.first().cloned()),
        };

        let all_session_runs = match &selected_session {
            Some(s) => db.list_map_runs_for_session(s.id, 300)?,
            None => Vec::new(),
        };

        let session_stash_delta = selected_session.as_ref().and_then(|sess| {
            let start_id = sess.start_stash_snapshot_id?;
            let end_id = sess.latest_stash_snapshot_id?;
            if start_id == end_id {
                return None;
            }
            compute_snapshot_pair_delta(db, start_id, end_id)
        });

        let mapping_summary = compute_mapping_summary(
            selected_session.as_ref(),
            &all_session_runs,
            now,
            session_stash_delta,
        );

        let map_runs: Vec<MapRunRecord> = all_session_runs
            .iter()
            .filter(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
            .cloned()
            .collect();

        let campaign_runs: Vec<MapRunRecord> = all_session_runs
            .iter()
            .filter(|r| r.zone_kind == "campaign")
            .cloned()
            .collect();
        let campaign_summary = compute_campaign_summary(&campaign_runs);

        // Coherent snapshot of identity, choices, and live state under runtime lock
        let (
            live_state,
            character_profile,
            pinned_character_name,
            character_choices,
            removed_character_names,
            pin_conflict,
            identity_revision,
        ) = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            Self::sync_league_state_from_db_locked(db, league, &mut rt, false);
            let profile = rt.resolve_profile_from_cache(now);
            let choices = rt.build_character_choices(profile.as_ref());

            let (
                active_run_id,
                active_run_map_name,
                active_run_started_at,
                active_run_elapsed_secs,
                active_run_hideout_secs,
                active_run_deaths,
                active_run_in_hideout,
                active_session_id,
            ) = if let Some(ref run) = rt.active_run {
                let (live_map, live_ho, in_ho) = if run.paused_offline_at.is_some() {
                    (
                        run.accumulated_map_secs,
                        run.accumulated_hideout_secs,
                        run.paused_in_hideout_at.is_some(),
                    )
                } else if let Some(paused) = run.paused_in_hideout_at {
                    (
                        run.accumulated_map_secs,
                        run.accumulated_hideout_secs + (now - paused).max(0),
                        true,
                    )
                } else {
                    (
                        run.accumulated_map_secs + (now - run.last_resumed_at).max(0),
                        run.accumulated_hideout_secs,
                        false,
                    )
                };
                (
                    Some(run.run_id),
                    Some(run.map_name.clone()),
                    Some(run.started_at),
                    live_map,
                    live_ho,
                    run.deaths,
                    in_ho,
                    Some(run.session_id),
                )
            } else {
                (
                    None,
                    None,
                    None,
                    0,
                    0,
                    0,
                    false,
                    sessions.iter().find(|s| s.active).map(|s| s.id),
                )
            };

            let sub_tick_delta = if !rt.session_paused {
                rt.last_tick_at
                    .map(|prev| (now - prev).clamp(0, MAX_SINGLE_TICK_DELTA_SECS))
                    .unwrap_or(0)
            } else {
                0
            };
            let active_session_elapsed_secs = selected_session
                .as_ref()
                .map(|s| {
                    let base = s
                        .active_elapsed_secs
                        .max(mapping_summary.session_elapsed_secs);
                    if s.active && !rt.session_paused {
                        base + sub_tick_delta
                    } else {
                        base
                    }
                })
                .unwrap_or(mapping_summary.session_elapsed_secs);

            let live_state = LiveMappingStateSnapshot {
                location_kind: rt
                    .location_kind
                    .map(|k| k.as_str().to_string())
                    .unwrap_or_else(|| "idle".to_string()),
                game_phase: rt.game_phase,
                current_zone_name: rt.current_zone_name.clone(),
                current_area_code: rt.current_area_code.clone(),
                current_area_level: rt.current_area_level,
                zone_entered_at: rt.zone_entered_at,
                active_run_id,
                active_run_map_name,
                active_run_started_at,
                active_run_elapsed_secs,
                active_run_hideout_secs,
                active_run_deaths,
                active_run_in_hideout,
                active_session_id,
                is_poe2_running: rt.is_poe2_running,
                session_paused: rt.session_paused,
                session_pause_reason: rt.session_pause_reason.clone(),
                active_session_elapsed_secs,
                snapshot_generated_at: now,
            };

            (
                live_state,
                profile,
                rt.pinned_character_name.clone(),
                choices,
                rt.removed_character_names.clone(),
                rt.pin_conflict,
                rt.identity_revision,
            )
        };

        // Never fall back to unrestricted `list_leveling_events(league, None)`: no identity => empty splits!
        let raw_leveling = match character_profile
            .as_ref()
            .and_then(|p| normalize_character_key(&p.character_name))
        {
            Some(ref norm_key) => db.list_leveling_events_for_key(league, norm_key)?,
            None => Vec::new(),
        };
        let (leveling_summary, leveling_splits) = compute_leveling_splits(&raw_leveling);

        Ok(MappingDashboardPayload {
            league: league.to_string(),
            live_state,
            character_profile,
            pinned_character_name,
            character_choices,
            removed_character_names,
            pin_conflict,
            identity_revision,
            sessions,
            selected_session,
            mapping_summary,
            map_runs,
            campaign_summary,
            campaign_runs,
            leveling_summary,
            leveling_splits,
        })
    }

    #[doc(hidden)]
    pub fn handle_event(
        &self,
        db: &Database,
        league: &str,
        event: &ClientLogEvent,
        is_historical_replay: bool,
    ) -> AppResult<HandleEventOutcome> {
        let _gate = self
            .write_gate
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        Self::sync_league_state_from_db_locked(db, league, &mut rt, false);
        self.apply_single_event_locked(db, league, &mut rt, event, is_historical_replay, None)
    }

    fn apply_single_event_locked(
        &self,
        db: &Database,
        league: &str,
        rt: &mut LiveMappingRuntime,
        event: &ClientLogEvent,
        is_historical_replay: bool,
        batch_known_others: Option<&HashSet<String>>,
    ) -> AppResult<HandleEventOutcome> {
        match event {
            ClientLogEvent::Hydrated(state) => {
                self.apply_hydrated_state_locked(db, league, rt, state);
                Ok(HandleEventOutcome {
                    state_changed: true,
                    ..Default::default()
                })
            }

            ClientLogEvent::ZoneTransition(tr) => {
                if !is_historical_replay {
                    rt.last_activity_at = Some(tr.timestamp);
                }
                self.apply_zone_transition_locked(db, league, rt, tr, is_historical_replay)
            }

            ClientLogEvent::AreaGenerated {
                area_level,
                area_code,
                seed,
                zone_kind,
                timestamp,
            } => {
                if !is_historical_replay {
                    self.ui_scene_overlay_active.store(false, Ordering::SeqCst);
                    rt.last_activity_at = Some(*timestamp);
                }
                let reduced = rt.transition_reducer.push_area_generated_events(
                    *area_level,
                    area_code.clone(),
                    *seed,
                    *zone_kind,
                    *timestamp,
                );
                self.apply_reduced_events_locked(
                    db,
                    league,
                    rt,
                    &reduced,
                    is_historical_replay,
                    batch_known_others,
                )
            }

            ClientLogEvent::ZoneEntered {
                zone_name,
                from_scene_fallback,
                timestamp,
            } => {
                if is_ignored_scene_name(zone_name) {
                    return Ok(HandleEventOutcome::default());
                }
                if !is_historical_replay {
                    self.ui_scene_overlay_active.store(false, Ordering::SeqCst);
                    rt.last_activity_at = Some(*timestamp);
                }
                let reduced = rt.transition_reducer.push_zone_entered_events(
                    zone_name.clone(),
                    *from_scene_fallback,
                    *timestamp,
                );
                self.apply_reduced_events_locked(
                    db,
                    league,
                    rt,
                    &reduced,
                    is_historical_replay,
                    batch_known_others,
                )
            }

            ClientLogEvent::PlayerAreaPresence {
                player_name,
                joined,
                timestamp,
            } => {
                if !is_historical_replay {
                    rt.last_activity_at = Some(*timestamp);
                }
                // Route through reducer so presence after an uncommitted provisional zone stays ordered
                let reduced = rt.transition_reducer.push_event(event.clone());
                let mut combined = HandleEventOutcome::default();
                for sub in reduced {
                    match sub {
                        ClientLogEvent::ZoneTransition(ref tr) => {
                            let part = self.apply_zone_transition_locked(
                                db,
                                league,
                                rt,
                                tr,
                                is_historical_replay,
                            )?;
                            combined.merge(part);
                        }
                        ClientLogEvent::PlayerAreaPresence {
                            ref player_name,
                            joined,
                            timestamp,
                        } => {
                            if let Some(key) = rt.other_players.on_presence(player_name, joined) {
                                let (changed, cleared_auto) =
                                    rt.handle_newly_disqualified_key(&key, timestamp);
                                if cleared_auto && !is_historical_replay {
                                    let _ = db.set_confirmed_auto_character(league, None, "");
                                }
                                if changed {
                                    combined.state_changed = true;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let _ = (player_name, joined);
                Ok(combined)
            }

            ClientLogEvent::TradeWhisper {
                player_name,
                timestamp,
                ..
            } => {
                if !is_historical_replay {
                    rt.last_activity_at = Some(*timestamp);
                }
                let expired = rt.transition_reducer.flush_expired_events(*timestamp);
                let mut combined = self.apply_reduced_events_locked(
                    db,
                    league,
                    rt,
                    &expired,
                    is_historical_replay,
                    batch_known_others,
                )?;
                if let Some(key) = rt.other_players.on_trade_counterparty(player_name) {
                    let (changed, cleared_auto) =
                        rt.handle_newly_disqualified_key(&key, *timestamp);
                    if cleared_auto && !is_historical_replay {
                        let _ = db.set_confirmed_auto_character(league, None, "");
                    }
                    if changed {
                        combined.state_changed = true;
                    }
                }
                Ok(combined)
            }

            ClientLogEvent::PlayerDeath {
                character_name,
                timestamp,
                ..
            } => {
                // Flush pending provisional zones AND buffered presence FIRST; preserve flushed outcomes!
                let flushed = rt.transition_reducer.flush_all_events();
                let mut combined = self.apply_reduced_events_locked(
                    db,
                    league,
                    rt,
                    &flushed,
                    is_historical_replay,
                    batch_known_others,
                )?;

                let norm_opt = normalize_character_key(character_name);
                let is_known_other = norm_opt.as_deref().is_some_and(|k| {
                    rt.other_players.is_known_other(k)
                        || batch_known_others.is_some_and(|b| b.contains(k))
                });
                let is_removed = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.removed_character_keys.contains(k));
                let is_disq_review = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.disqualified_review_keys.contains(k));

                let pinned_key = rt.pinned_key();
                let established_key = rt.confirmed_auto_key();
                let ctx = IdentityDecisionContext {
                    actor_kind: ActorEventKind::PlayerDeath,
                    pinned_key: pinned_key.as_deref(),
                    pin_conflict: rt.pin_conflict,
                    established_key: established_key.as_deref(),
                    awaiting_identity: rt.awaiting_identity,
                    is_known_other,
                    is_removed,
                    is_disqualified_review: is_disq_review,
                    other_players_in_area: rt.other_players.other_players_in_current_area(),
                    zone_kind: rt.location_kind,
                    has_unpaused_endgame_run: rt.has_unpaused_endgame_run(),
                    stream_uncertain: rt.stream_uncertain,
                };

                let (_, decision) = decide_actor_ownership(character_name, &ctx);
                match decision {
                    IdentityDecision::AcceptCurrent => {
                        if !is_historical_replay {
                            rt.last_activity_at = Some(*timestamp);
                        }
                        // Count local death at most once ONLY in a matching active combat run
                        // (NEVER charge a paused map for a Town/Hideout death, and NEVER mutate a duplicate replay run!)
                        let in_combat_zone = matches!(
                            rt.location_kind,
                            Some(ZoneKind::Map | ZoneKind::Pinnacle | ZoneKind::Campaign)
                        );
                        if in_combat_zone {
                            if let Some(ref mut active) = rt.active_run {
                                if active.paused_in_hideout_at.is_none()
                                    && !active.read_only_duplicate
                                {
                                    active.deaths = active.deaths.saturating_add(1);
                                    let dur = active.accumulated_map_secs
                                        + (*timestamp - active.last_resumed_at).max(0);
                                    db.update_map_run(
                                        active.run_id,
                                        &MapRunUpdate {
                                            ended_at: None,
                                            duration_secs: dur,
                                            hideout_secs: active.accumulated_hideout_secs,
                                            deaths: active.deaths,
                                            net_currency_exalt: None,
                                            net_currency_divine: None,
                                            stash_end_snapshot_id: None,
                                        },
                                    )?;
                                }
                            }
                        }

                        // Live local death still emits ONE `player-died` even without an open run
                        if !is_historical_replay {
                            combined.player_died = Some(PlayerDiedEvent {
                                character_name: character_name.clone(),
                                zone_name: rt.current_zone_name.clone(),
                                area_level: rt.current_area_level,
                                timestamp: *timestamp,
                            });
                        }
                        combined.state_changed = true;
                        Ok(combined)
                    }
                    IdentityDecision::RejectOfferUnverified => {
                        if !is_historical_replay {
                            rt.unverified_candidates
                                .record(character_name, None, None, *timestamp);
                            rt.bump_identity_revision();
                            combined.state_changed = true;
                        }
                        Ok(combined)
                    }
                    IdentityDecision::RejectDisqualified
                    | IdentityDecision::RejectMismatch
                    | IdentityDecision::AcceptSoloSwitch => Ok(combined),
                }
            }

            ClientLogEvent::LevelUp {
                character_name,
                class_name,
                level,
                timestamp,
            } => {
                // Flush pending provisional zones AND buffered presence FIRST; preserve flushed outcomes!
                let flushed = rt.transition_reducer.flush_all_events();
                let mut combined = self.apply_reduced_events_locked(
                    db,
                    league,
                    rt,
                    &flushed,
                    is_historical_replay,
                    batch_known_others,
                )?;

                let norm_opt = normalize_character_key(character_name);
                let is_known_other = norm_opt.as_deref().is_some_and(|k| {
                    rt.other_players.is_known_other(k)
                        || batch_known_others.is_some_and(|b| b.contains(k))
                });
                let is_removed = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.removed_character_keys.contains(k));
                let is_disq_review = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.disqualified_review_keys.contains(k));

                let pinned_key = rt.pinned_key();
                let established_key = rt.confirmed_auto_key();
                let ctx = IdentityDecisionContext {
                    actor_kind: ActorEventKind::LevelUp,
                    pinned_key: pinned_key.as_deref(),
                    pin_conflict: rt.pin_conflict,
                    established_key: established_key.as_deref(),
                    awaiting_identity: rt.awaiting_identity,
                    is_known_other,
                    is_removed,
                    is_disqualified_review: is_disq_review,
                    other_players_in_area: rt.other_players.other_players_in_current_area(),
                    zone_kind: rt.location_kind,
                    has_unpaused_endgame_run: rt.has_unpaused_endgame_run(),
                    stream_uncertain: rt.stream_uncertain,
                };

                let (norm_key, decision) = decide_actor_ownership(character_name, &ctx);
                match decision {
                    IdentityDecision::AcceptCurrent | IdentityDecision::AcceptSoloSwitch => {
                        let zone = rt.current_zone_name.clone().unwrap_or_default();
                        // Commit DB split (+ active session label on live events) BEFORE updating runtime
                        let (saved_rec, inserted_new) = db.upsert_leveling_event_canonical_tx(
                            league,
                            character_name,
                            class_name.as_deref().unwrap_or(""),
                            *level,
                            &zone,
                            *timestamp,
                            !is_historical_replay,
                        )?;

                        if !is_historical_replay {
                            rt.last_activity_at = Some(*timestamp);
                        }
                        if let Some(ref k) = norm_key {
                            rt.unverified_candidates.remove_key(k);
                        }

                        if decision == IdentityDecision::AcceptSoloSwitch {
                            rt.clear_detected_profile();
                            rt.awaiting_identity = false;
                            rt.last_trusted_key_before_await = None;
                            rt.detected_character_name = Some(saved_rec.character_name.clone());
                            rt.apply_class_observation(
                                class_name.as_deref(),
                                *timestamp,
                                if is_historical_replay {
                                    ClassObservationRank::ReplayOrDb
                                } else {
                                    ClassObservationRank::LiveEvent
                                },
                            );
                            rt.detected_level = Some(*level);
                            rt.last_level_event_ts = Some(*timestamp);
                        } else {
                            rt.awaiting_identity = false;
                            rt.detected_character_name = Some(saved_rec.character_name.clone());
                            // Single class freshness rule: NEVER let an older observation overwrite a newer class
                            // or a blank overwrite a nonblank class (permits ascendancy/respec at equal level).
                            rt.apply_class_observation(
                                class_name.as_deref(),
                                *timestamp,
                                if is_historical_replay {
                                    ClassObservationRank::ReplayOrDb
                                } else {
                                    ClassObservationRank::LiveEvent
                                },
                            );
                            // Monotonic display level/time for same character on older replay rows
                            let should_advance_display =
                                rt.last_level_event_ts.is_none_or(|prev| *timestamp >= prev);
                            if should_advance_display {
                                rt.detected_level = Some(
                                    rt.detected_level
                                        .map_or(*level, |cur| cur.max(*level)),
                                );
                                rt.last_level_event_ts = Some(*timestamp);
                            } else if rt.detected_level.is_none() {
                                rt.detected_level = Some(*level);
                            }
                        }

                        rt.game_phase = classify_game_phase(
                            rt.game_phase,
                            rt.location_kind,
                            rt.current_area_level,
                            rt.current_zone_name.as_deref(),
                            rt.current_area_code.as_deref(),
                            rt.detected_level,
                        );
                        if !is_historical_replay {
                            if let Ok(summaries) = db.list_league_character_summaries(league) {
                                rt.cached_db_summaries = summaries;
                                rt.cached_db_league = Some(league.to_string());
                            }
                            rt.bump_identity_revision();
                        }

                        combined.state_changed = true;
                        combined.inserted_leveling_event = inserted_new;
                        Ok(combined)
                    }
                    IdentityDecision::RejectOfferUnverified => {
                        rt.unverified_candidates.record(
                            character_name,
                            class_name.as_deref(),
                            Some(*level),
                            *timestamp,
                        );
                        if !is_historical_replay {
                            rt.bump_identity_revision();
                            combined.state_changed = true;
                        }
                        Ok(combined)
                    }
                    IdentityDecision::RejectDisqualified | IdentityDecision::RejectMismatch => {
                        Ok(combined)
                    }
                }
            }
        }
    }

    fn apply_reduced_events_locked(
        &self,
        db: &Database,
        league: &str,
        rt: &mut LiveMappingRuntime,
        events: &[ClientLogEvent],
        is_historical_replay: bool,
        batch_known_others: Option<&HashSet<String>>,
    ) -> AppResult<HandleEventOutcome> {
        let mut combined = HandleEventOutcome::default();
        for ev in events {
            match ev {
                ClientLogEvent::ZoneTransition(tr) => {
                    let part = self.apply_zone_transition_locked(
                        db,
                        league,
                        rt,
                        tr,
                        is_historical_replay,
                    )?;
                    combined.merge(part);
                }
                ClientLogEvent::PlayerAreaPresence {
                    player_name,
                    joined,
                    timestamp,
                } => {
                    if let Some(key) = rt.other_players.on_presence(player_name, *joined) {
                        let (changed, cleared_auto) =
                            rt.handle_newly_disqualified_key(&key, *timestamp);
                        if cleared_auto && !is_historical_replay {
                            let _ = db.set_confirmed_auto_character(league, None, "");
                        }
                        if changed {
                            combined.state_changed = true;
                        }
                    }
                }
                other => {
                    let part = self.apply_single_event_locked(
                        db,
                        league,
                        rt,
                        other,
                        is_historical_replay,
                        batch_known_others,
                    )?;
                    combined.merge(part);
                }
            }
        }
        Ok(combined)
    }

    /// 2-pass party-safe silent startup hydration (never writes DB rows, never opens/closes runs,
    /// never triggers chimes, stash syncs, or OBS clips).
    fn apply_hydrated_state_locked(
        &self,
        db: &Database,
        league: &str,
        rt: &mut LiveMappingRuntime,
        state: &HydratedLogState,
    ) {
        let now = state.last_event_timestamp.unwrap_or_else(unix_timestamp);
        if state.stream_reset {
            rt.transition_reducer.reset_stream();
            rt.last_transition_identity = None;
            rt.other_players.on_new_physical_area();
            rt.stream_uncertain = false;
            Self::sync_league_state_from_db_locked(db, league, rt, true);
        }

        if !state.evidence.is_empty() {
            // Pass 1: Collect ALL batch-local presence/trade counterparties (even >500 unique names)
            // and retain the newest 500 in `rt.other_players`.
            let mut batch_others: HashSet<String> = HashSet::new();
            for ev in &state.evidence {
                match ev {
                    HydrationEvidenceEvent::PlayerAreaPresence { player_name, .. }
                    | HydrationEvidenceEvent::TradeCounterparty { player_name, .. } => {
                        if let Some(k) = normalize_character_key(player_name) {
                            batch_others.insert(k.clone());
                            rt.other_players.record_known_key(k);
                        }
                    }
                    _ => {}
                }
            }
            for key in &batch_others {
                let (_, cleared_auto) = rt.handle_newly_disqualified_key(key, now);
                if cleared_auto {
                    let _ = db.set_confirmed_auto_character(league, None, "");
                }
            }

            // Pass 2: Replay chronologically to derive occupancy, zone, phase, and eligible identity
            for ev in &state.evidence {
                match ev {
                    HydrationEvidenceEvent::ZoneTransition(tr) => {
                        if !tr.is_enrichment {
                            rt.other_players.on_new_physical_area();
                        }
                        if let (Some(ref code), Some(lvl)) = (&tr.area_code, tr.area_level) {
                            rt.location_kind = Some(tr.zone_kind);
                            rt.current_zone_name = Some(tr.display_label.clone());
                            rt.current_area_code = Some(code.clone());
                            rt.current_area_level = Some(lvl);
                            rt.zone_entered_at = Some(tr.timestamp);
                            rt.check_campaign_transition(false);
                        } else {
                            let resolved_kind =
                                classify_zone_name(&tr.display_label, rt.current_area_level);
                            rt.location_kind = Some(resolved_kind);
                            rt.current_zone_name = Some(tr.display_label.clone());
                            if resolved_kind == ZoneKind::Hideout || resolved_kind == ZoneKind::Town
                            {
                                rt.current_area_code = None;
                                rt.current_area_level = None;
                            }
                            rt.zone_entered_at = Some(tr.timestamp);
                        }
                    }
                    HydrationEvidenceEvent::PlayerAreaPresence {
                        player_name,
                        joined,
                        timestamp,
                    } => {
                        if let Some(k) = rt.other_players.on_presence(player_name, *joined) {
                            let (_, cleared_auto) = rt.handle_newly_disqualified_key(&k, *timestamp);
                            if cleared_auto {
                                let _ = db.set_confirmed_auto_character(league, None, "");
                            }
                        }
                    }
                    HydrationEvidenceEvent::TradeCounterparty {
                        player_name,
                        timestamp,
                    } => {
                        if let Some(k) = rt.other_players.on_trade_counterparty(player_name) {
                            let (_, cleared_auto) = rt.handle_newly_disqualified_key(&k, *timestamp);
                            if cleared_auto {
                                let _ = db.set_confirmed_auto_character(league, None, "");
                            }
                        }
                    }
                    HydrationEvidenceEvent::LevelCandidate {
                        character_name,
                        class_name,
                        level,
                        timestamp,
                    } => {
                        let norm_opt = normalize_character_key(character_name);
                        let is_other = norm_opt.as_deref().is_some_and(|k| {
                            batch_others.contains(k) || rt.other_players.is_known_other(k)
                        });
                        let is_removed = norm_opt
                            .as_deref()
                            .is_some_and(|k| rt.removed_character_keys.contains(k));
                        let is_disq_review = norm_opt
                            .as_deref()
                            .is_some_and(|k| rt.disqualified_review_keys.contains(k));
                        let pinned_key = rt.pinned_key();
                        let established_key = rt.confirmed_auto_key();
                        let ctx = IdentityDecisionContext {
                            actor_kind: ActorEventKind::LevelUp,
                            pinned_key: pinned_key.as_deref(),
                            pin_conflict: rt.pin_conflict,
                            established_key: established_key.as_deref(),
                            awaiting_identity: rt.awaiting_identity,
                            is_known_other: is_other,
                            is_removed,
                            is_disqualified_review: is_disq_review,
                            other_players_in_area: rt.other_players.other_players_in_current_area(),
                            zone_kind: rt.location_kind,
                            has_unpaused_endgame_run: false,
                            stream_uncertain: false,
                        };
                        let (_, dec) = decide_actor_ownership(character_name, &ctx);
                        match dec {
                            IdentityDecision::AcceptCurrent => {
                                rt.awaiting_identity = false;
                                rt.detected_character_name = Some(character_name.clone());
                                rt.apply_class_observation(
                                    class_name.as_deref(),
                                    *timestamp,
                                    ClassObservationRank::CandidateOrHydration,
                                );
                                // Never regress level or class on older hydration lines
                                rt.detected_level = Some(
                                    rt.detected_level.map_or(*level, |cur| cur.max(*level)),
                                );
                                rt.last_level_event_ts = Some(
                                    rt.last_level_event_ts
                                        .map_or(*timestamp, |cur| cur.max(*timestamp)),
                                );
                            }
                            IdentityDecision::AcceptSoloSwitch => {
                                rt.clear_detected_profile();
                                rt.awaiting_identity = false;
                                rt.last_trusted_key_before_await = None;
                                rt.detected_character_name = Some(character_name.clone());
                                rt.apply_class_observation(
                                    class_name.as_deref(),
                                    *timestamp,
                                    ClassObservationRank::CandidateOrHydration,
                                );
                                rt.detected_level = Some(*level);
                                rt.last_level_event_ts = Some(*timestamp);
                            }
                            IdentityDecision::RejectOfferUnverified => {
                                rt.unverified_candidates.record(
                                    character_name,
                                    class_name.as_deref(),
                                    Some(*level),
                                    *timestamp,
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
        } else {
            // Legacy synthetic `HydratedLogState` without `evidence` vector
            if state.has_zone() {
                rt.other_players.on_new_physical_area();
                rt.location_kind = state.zone_kind;
                rt.current_zone_name = state.current_zone_name.clone();
                rt.current_area_code = state.current_area_code.clone();
                rt.current_area_level = state.current_area_level;
                rt.zone_entered_at = state.last_event_timestamp;
                rt.check_campaign_transition(state.confirmed_campaign);
            }
            if let (Some(name), Some(level)) =
                (state.detected_character_name.as_deref(), state.detected_level)
            {
                let norm_opt = normalize_character_key(name);
                let is_other = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.other_players.is_known_other(k));
                let is_removed = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.removed_character_keys.contains(k));
                let is_disq_review = norm_opt
                    .as_deref()
                    .is_some_and(|k| rt.disqualified_review_keys.contains(k));
                let pinned_key = rt.pinned_key();
                let established_key = rt.confirmed_auto_key();
                let ctx = IdentityDecisionContext {
                    actor_kind: ActorEventKind::LevelUp,
                    pinned_key: pinned_key.as_deref(),
                    pin_conflict: rt.pin_conflict,
                    established_key: established_key.as_deref(),
                    awaiting_identity: rt.awaiting_identity,
                    is_known_other: is_other,
                    is_removed,
                    is_disqualified_review: is_disq_review,
                    other_players_in_area: rt.other_players.other_players_in_current_area(),
                    zone_kind: rt.location_kind,
                    has_unpaused_endgame_run: false,
                    stream_uncertain: false,
                };
                let (_, dec) = decide_actor_ownership(name, &ctx);
                match dec {
                    IdentityDecision::AcceptCurrent => {
                        rt.awaiting_identity = false;
                        rt.detected_character_name = Some(name.to_string());
                        rt.apply_class_observation(
                            state.detected_class_name.as_deref(),
                            now,
                            ClassObservationRank::CandidateOrHydration,
                        );
                        rt.detected_level =
                            Some(rt.detected_level.map_or(level, |cur| cur.max(level)));
                    }
                    IdentityDecision::AcceptSoloSwitch => {
                        rt.clear_detected_profile();
                        rt.awaiting_identity = false;
                        rt.detected_character_name = Some(name.to_string());
                        rt.apply_class_observation(
                            state.detected_class_name.as_deref(),
                            now,
                            ClassObservationRank::CandidateOrHydration,
                        );
                        rt.detected_level = Some(level);
                    }
                    IdentityDecision::RejectOfferUnverified => {
                        rt.unverified_candidates.record(
                            name,
                            state.detected_class_name.as_deref(),
                            Some(level),
                            now,
                        );
                    }
                    _ => {}
                }
            }
        }

        // Fill from eligible DB history if still unresolved and not awaiting a solo reroll alt
        rt.apply_resolved_profile_to_runtime(now);
        rt.bump_identity_revision();
    }

    fn apply_zone_transition_locked(
        &self,
        db: &Database,
        league: &str,
        rt: &mut LiveMappingRuntime,
        tr: &ZoneTransition,
        is_historical_replay: bool,
    ) -> AppResult<HandleEventOutcome> {
        let timestamp = tr.timestamp;
        let resolved_zone_name = if !is_ignored_scene_name(&tr.display_label) {
            tr.display_label.trim().to_string()
        } else if let Some(ref code) = tr.area_code {
            humanize_area_code(code)
        } else {
            return Ok(HandleEventOutcome::default());
        };
        if resolved_zone_name.is_empty() {
            return Ok(HandleEventOutcome::default());
        }

        if !is_historical_replay {
            self.ui_scene_overlay_active.store(false, Ordering::SeqCst);
        }

        // Enrichment of an already-applied transition identity: update display name ONLY,
        // preserve current-area occupancy, and NEVER mutate a read_only_duplicate replay run!
        if tr.is_enrichment {
            if rt.last_transition_identity != Some(tr.identity) {
                return Ok(HandleEventOutcome::default());
            }
            let name_changed = rt.current_zone_name.as_deref() != Some(resolved_zone_name.as_str());
            rt.current_zone_name = Some(resolved_zone_name.clone());
            if let Some(ref mut active) = rt.active_run {
                if !active.read_only_duplicate
                    && active.transition_identity == Some(tr.identity)
                    && active.map_name != resolved_zone_name
                {
                    active.map_name = resolved_zone_name.clone();
                    let _ = db.update_map_run_name(active.run_id, &resolved_zone_name);
                }
            }
            rt.game_phase = classify_game_phase(
                rt.game_phase,
                rt.location_kind,
                rt.current_area_level,
                rt.current_zone_name.as_deref(),
                rt.current_area_code.as_deref(),
                rt.detected_level,
            );
            return Ok(HandleEventOutcome {
                state_changed: name_changed,
                ..Default::default()
            });
        }

        // Skip duplicate unpaired `[SCENE]` fallback for the exact zone we are already standing in
        // (preserve occupancy!)
        if tr.source == TransitionSource::SceneFallback && tr.area_code.is_none() {
            if let Some(ref cur) = rt.current_zone_name {
                if cur.eq_ignore_ascii_case(&resolved_zone_name) {
                    return Ok(HandleEventOutcome::default());
                }
            }
        }

        // ---------------------------------------------------------------
        // SAFEGUARD 1: Portal Re-Entry & PoE 2 1.0 Checkpoint Respawn
        // ---------------------------------------------------------------
        if let Some(ref mut active) = rt.active_run {
            if matches!(active.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle) {
                let same_name = active.map_name.eq_ignore_ascii_case(&resolved_zone_name);
                let same_code = tr.area_code.as_deref().is_some_and(|c| {
                    !active.area_code.is_empty() && active.area_code.eq_ignore_ascii_case(c)
                });
                let same_seed = match (tr.seed, active.seed) {
                    (Some(s1), Some(s2)) => s1 == s2 && (same_name || same_code),
                    _ => false,
                };

                if let Some(paused_ts) = active.paused_in_hideout_at {
                    let no_seed_portal_reentry = tr.area_code.is_none()
                        && same_name
                        && (timestamp - paused_ts) >= 0
                        && (timestamp - paused_ts) <= NO_SEED_PORTAL_REENTRY_WINDOW_SECS;

                    if same_seed || no_seed_portal_reentry {
                        // Portal return is a physical area transition -> clear occupancy once before returning!
                        let ro_dup = active.read_only_duplicate;
                        if active.paused_offline_at.take().is_none() {
                            let interim_ho =
                                (timestamp - paused_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
                            active.accumulated_hideout_secs += interim_ho;
                        }
                        active.paused_in_hideout_at = None;
                        active.last_resumed_at = timestamp;
                        active.transition_identity = Some(tr.identity);

                        let run_id = active.run_id;
                        let dur = active.accumulated_map_secs;
                        let ho = active.accumulated_hideout_secs;
                        let deaths = active.deaths;
                        let kind = active.zone_kind;
                        let name = active.map_name.clone();
                        let code = active.area_code.clone();
                        let lvl = active.area_level;

                        if !ro_dup {
                            db.update_map_run(
                                run_id,
                                &MapRunUpdate {
                                    ended_at: None,
                                    duration_secs: dur,
                                    hideout_secs: ho,
                                    deaths,
                                    net_currency_exalt: None,
                                    net_currency_divine: None,
                                    stash_end_snapshot_id: None,
                                },
                            )?;
                        }

                        rt.other_players.on_new_physical_area();
                        rt.stream_uncertain = false;
                        rt.last_transition_identity = Some(tr.identity);
                        rt.location_kind = Some(kind);
                        rt.current_zone_name = Some(name);
                        rt.current_area_code = Some(code);
                        rt.current_area_level = Some(lvl);
                        rt.zone_entered_at = Some(timestamp);
                        rt.game_phase = classify_game_phase(
                            rt.game_phase,
                            rt.location_kind,
                            rt.current_area_level,
                            rt.current_zone_name.as_deref(),
                            rt.current_area_code.as_deref(),
                            rt.detected_level,
                        );

                        return Ok(HandleEventOutcome {
                            state_changed: true,
                            ..Default::default()
                        });
                    }
                } else if same_seed {
                    // Same-instance checkpoint respawn: preserve occupancy!
                    let ro_dup = active.read_only_duplicate;
                    if active.paused_offline_at.take().is_some() {
                        active.last_resumed_at = timestamp;
                    }
                    let dur = active.accumulated_map_secs
                        + (timestamp - active.last_resumed_at).max(0);
                    active.accumulated_map_secs = dur;
                    active.last_resumed_at = timestamp;
                    active.transition_identity = Some(tr.identity);
                    let run_id = active.run_id;
                    let ho = active.accumulated_hideout_secs;
                    let deaths = active.deaths;
                    if !ro_dup {
                        db.update_map_run(
                            run_id,
                            &MapRunUpdate {
                                ended_at: None,
                                duration_secs: dur,
                                hideout_secs: ho,
                                deaths,
                                net_currency_exalt: None,
                                net_currency_divine: None,
                                stash_end_snapshot_id: None,
                            },
                        )?;
                    }
                    rt.last_transition_identity = Some(tr.identity);
                    rt.zone_entered_at = Some(timestamp);
                    return Ok(HandleEventOutcome {
                        state_changed: true,
                        ..Default::default()
                    });
                }
            }
        }

        // Resolve zone kind & metadata strictly code-first when `area_code` is present.
        let (zone_kind, area_code, area_level, seed) = if let Some(ref code) = tr.area_code {
            (
                tr.zone_kind,
                code.clone(),
                tr.area_level.unwrap_or(0),
                tr.seed,
            )
        } else {
            let mut k = classify_zone_name(&resolved_zone_name, None);
            // Unpaired unknown `[SCENE]` line cannot create a campaign run or demote Endgame!
            if tr.source == TransitionSource::SceneFallback && k == ZoneKind::Campaign {
                return Ok(HandleEventOutcome::default());
            }
            if k == ZoneKind::Campaign
                && (rt.game_phase == GamePhase::Endgame
                    || rt.detected_level.is_some_and(|lvl| lvl >= 65))
            {
                k = ZoneKind::Map;
            }
            (k, String::new(), 0, None)
        };

        // Accepted new physical area -> clear current-area occupancy ONCE before any early return!
        rt.other_players.on_new_physical_area();
        rt.stream_uncertain = false;
        rt.last_transition_identity = Some(tr.identity);

        // Entering Hideout or Town
        if matches!(zone_kind, ZoneKind::Hideout | ZoneKind::Town) {
            if let Some(ref mut active) = rt.active_run {
                if matches!(active.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle) {
                    if active.paused_in_hideout_at.is_none() {
                        if active.paused_offline_at.is_none() {
                            active.accumulated_map_secs +=
                                (timestamp - active.last_resumed_at).max(0);
                        }
                        active.paused_in_hideout_at = Some(timestamp);
                        if !active.read_only_duplicate {
                            db.update_map_run(
                                active.run_id,
                                &MapRunUpdate {
                                    ended_at: None,
                                    duration_secs: active.accumulated_map_secs,
                                    hideout_secs: active.accumulated_hideout_secs,
                                    deaths: active.deaths,
                                    net_currency_exalt: None,
                                    net_currency_divine: None,
                                    stash_end_snapshot_id: None,
                                },
                            )?;
                        }
                    }
                } else {
                    let open = rt.active_run.take().unwrap();
                    if !open.read_only_duplicate {
                        close_active_run_in_db(db, &open, timestamp, is_historical_replay)?;
                    }
                }
            }

            rt.location_kind = Some(zone_kind);
            rt.current_zone_name = Some(resolved_zone_name);
            rt.current_area_code = if area_code.is_empty() {
                None
            } else {
                Some(area_code)
            };
            rt.current_area_level = if area_level > 0 { Some(area_level) } else { None };
            rt.zone_entered_at = Some(timestamp);
            rt.game_phase = classify_game_phase(
                rt.game_phase,
                rt.location_kind,
                rt.current_area_level,
                rt.current_zone_name.as_deref(),
                rt.current_area_code.as_deref(),
                rt.detected_level,
            );

            return Ok(HandleEventOutcome {
                state_changed: true,
                ..Default::default()
            });
        }

        // Entering a NEW Map, Pinnacle, or Campaign combat zone:
        // Close any previously active run first (skipping DB mutations on read_only_duplicate).
        if let Some(prev) = rt.active_run.take() {
            if !prev.read_only_duplicate {
                close_active_run_in_db(db, &prev, timestamp, is_historical_replay)?;
            }
        }

        // Update zone metadata & run `check_campaign_transition` BEFORE naming the new run!
        rt.location_kind = Some(zone_kind);
        rt.current_zone_name = Some(resolved_zone_name.clone());
        rt.current_area_code = if area_code.is_empty() {
            None
        } else {
            Some(area_code.clone())
        };
        rt.current_area_level = if area_level > 0 { Some(area_level) } else { None };
        rt.zone_entered_at = Some(timestamp);
        rt.check_campaign_transition(false);
        rt.game_phase = classify_game_phase(
            rt.game_phase,
            rt.location_kind,
            rt.current_area_level,
            rt.current_zone_name.as_deref(),
            rt.current_area_code.as_deref(),
            rt.detected_level,
        );

        let latest_snap_id = if is_historical_replay {
            None
        } else {
            db.list_stash_snapshots(league, 1)?.first().map(|s| s.id)
        };

        // Name newly created sessions/runs from the verified identity resolver
        let char_name = rt
            .resolve_profile_from_cache(timestamp)
            .map(|p| p.character_name)
            .unwrap_or_default();
        let session = db.get_or_create_active_mapping_session(
            league,
            &char_name,
            timestamp,
            latest_snap_id,
        )?;
        if is_historical_replay {
            db.update_mapping_session_started_at(session.id, timestamp)?;
        }

        let mut inserted_map_run = false;
        let mut inserted_campaign_run = false;
        let mut read_only_duplicate = false;

        let run_id = if is_historical_replay {
            if let Some(existing_id) = db.find_duplicate_map_run_by_code_or_name(
                league,
                &area_code,
                &resolved_zone_name,
                timestamp,
            )? {
                read_only_duplicate = true;
                existing_id
            } else {
                let created = db.insert_map_run(&NewMapRun {
                    session_id: session.id,
                    league: league.to_string(),
                    character_name: char_name.clone(),
                    map_name: resolved_zone_name.clone(),
                    area_code: area_code.clone(),
                    area_level,
                    zone_kind: zone_kind.as_str().to_string(),
                    started_at: timestamp,
                    ended_at: None,
                    duration_secs: 0,
                    hideout_secs: 0,
                    deaths: 0,
                    net_currency_exalt: None,
                    net_currency_divine: None,
                    stash_start_snapshot_id: None,
                    stash_end_snapshot_id: None,
                })?;
                if zone_kind == ZoneKind::Campaign {
                    inserted_campaign_run = true;
                } else {
                    inserted_map_run = true;
                }
                created.id
            }
        } else {
            let created = db.insert_map_run(&NewMapRun {
                session_id: session.id,
                league: league.to_string(),
                character_name: char_name.clone(),
                map_name: resolved_zone_name.clone(),
                area_code: area_code.clone(),
                area_level,
                zone_kind: zone_kind.as_str().to_string(),
                started_at: timestamp,
                ended_at: None,
                duration_secs: 0,
                hideout_secs: 0,
                deaths: 0,
                net_currency_exalt: None,
                net_currency_divine: None,
                stash_start_snapshot_id: latest_snap_id,
                stash_end_snapshot_id: None,
            })?;
            if zone_kind == ZoneKind::Campaign {
                inserted_campaign_run = true;
            } else {
                inserted_map_run = true;
            }
            created.id
        };

        rt.active_run = Some(ActiveRunState {
            run_id,
            session_id: session.id,
            transition_identity: Some(tr.identity),
            map_name: resolved_zone_name,
            area_code,
            area_level,
            seed,
            zone_kind,
            started_at: timestamp,
            last_resumed_at: timestamp,
            accumulated_map_secs: 0,
            accumulated_hideout_secs: 0,
            paused_in_hideout_at: None,
            paused_offline_at: None,
            deaths: 0,
            stash_start_snapshot_id: latest_snap_id,
            read_only_duplicate,
        });

        Ok(HandleEventOutcome {
            state_changed: true,
            inserted_map_run,
            inserted_campaign_run,
            ..Default::default()
        })
    }
}

#[doc(hidden)]
#[derive(Debug, Default)]
pub struct HandleEventOutcome {
    pub state_changed: bool,
    pub inserted_map_run: bool,
    pub inserted_campaign_run: bool,
    pub inserted_leveling_event: bool,
    pub player_died: Option<PlayerDiedEvent>,
}

impl HandleEventOutcome {
    fn merge(&mut self, other: Self) {
        self.state_changed |= other.state_changed;
        self.inserted_map_run |= other.inserted_map_run;
        self.inserted_campaign_run |= other.inserted_campaign_run;
        self.inserted_leveling_event |= other.inserted_leveling_event;
        if other.player_died.is_some() {
            self.player_died = other.player_died;
        }
    }
}

fn close_active_run_in_db(
    db: &Database,
    run: &ActiveRunState,
    end_ts: i64,
    is_historical_replay: bool,
) -> AppResult<()> {
    if run.read_only_duplicate {
        return Ok(());
    }
    let mut final_map_secs = run.accumulated_map_secs;
    let mut final_ho_secs = run.accumulated_hideout_secs;

    if run.paused_offline_at.is_none() {
        if let Some(paused_ts) = run.paused_in_hideout_at {
            final_ho_secs += (end_ts - paused_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
        } else {
            final_map_secs += (end_ts - run.last_resumed_at).max(0);
        }
    }

    if final_map_secs < MIN_VALID_RUN_DURATION_SECS && final_ho_secs == 0 && run.deaths == 0 {
        return db.delete_map_run(run.run_id);
    }

    let (end_snap_id, net_ex, net_div) = if is_historical_replay {
        (None, None, None)
    } else if let Some(start_id) = run.stash_start_snapshot_id {
        if let Some(sess) = db.get_mapping_session_by_id(run.session_id)? {
            let latest_id = db
                .list_stash_snapshots(&sess.league, 1)?
                .first()
                .map(|s| s.id);
            match latest_id {
                Some(eid) if eid != start_id => {
                    if let Some((dex, ddiv)) = compute_snapshot_pair_delta(db, start_id, eid) {
                        (Some(eid), Some(dex), Some(ddiv))
                    } else {
                        (Some(eid), None, None)
                    }
                }
                _ => (None, None, None),
            }
        } else {
            (None, None, None)
        }
    } else {
        (None, None, None)
    };

    db.update_map_run(
        run.run_id,
        &MapRunUpdate {
            ended_at: Some(end_ts.max(run.started_at)),
            duration_secs: final_map_secs,
            hideout_secs: final_ho_secs,
            deaths: run.deaths,
            net_currency_exalt: net_ex,
            net_currency_divine: net_div,
            stash_end_snapshot_id: end_snap_id,
        },
    )
}

fn compute_snapshot_pair_delta(db: &Database, start_id: i64, end_id: i64) -> Option<(f64, f64)> {
    let start = db.get_stash_snapshot_by_id(start_id).ok().flatten()?;
    let end = db.get_stash_snapshot_by_id(end_id).ok().flatten()?;
    let delta_ex = end.total_value_exalt - start.total_value_exalt;
    let d2e = [end.divine_to_exalt, start.divine_to_exalt]
        .into_iter()
        .find(|rate| rate.is_finite() && *rate > 0.0)?;
    let delta_div = delta_ex / d2e;
    Some((delta_ex, delta_div))
}

fn event_timestamp(ev: &ClientLogEvent) -> i64 {
    match ev {
        ClientLogEvent::Hydrated(st) => st.last_event_timestamp.unwrap_or_else(unix_timestamp),
        ClientLogEvent::ZoneTransition(tr) => tr.timestamp,
        ClientLogEvent::AreaGenerated { timestamp, .. }
        | ClientLogEvent::ZoneEntered { timestamp, .. }
        | ClientLogEvent::LevelUp { timestamp, .. }
        | ClientLogEvent::PlayerDeath { timestamp, .. }
        | ClientLogEvent::PlayerAreaPresence { timestamp, .. }
        | ClientLogEvent::TradeWhisper { timestamp, .. } => *timestamp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_seed_map_portal_reentry_resumes_single_run_and_tracks_hideout_time() {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Forbidden Rites";

        // Seed confirmed local character identity before entering map (v1.1.8 §2.1-2.2)
        db.upsert_leveling_event(
            league,
            "xDeadGEM",
            "Stormweaver",
            90,
            "Limestone Hideout",
            0,
            1_759_999_000,
        )
        .expect("seed self");
        db.set_confirmed_auto_character(league, Some("xDeadGEM"), "")
            .expect("confirm self");
        svc.hydrate_character_from_db(&db, league);

        // 1. Open map instance (level 81, seed 4242)
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 81,
                area_code: "MapExhumedRuins".to_string(),
                seed: Some(4242),
                zone_kind: ZoneKind::Map,
                timestamp: 1_760_000_000,
            },
            false,
        )
        .unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Exhumed Ruins".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_002,
            },
            false,
        )
        .unwrap();

        // 2. Spend 100s in map, then portal back to Hideout to dump loot/trade
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Limestone Hideout".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_102,
            },
            false,
        )
        .unwrap();

        // 3. Spend 45s in Hideout, then re-enter the SAME map portal WITHOUT a fresh AreaGenerated!
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Exhumed Ruins".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_147,
            },
            false,
        )
        .unwrap();

        // 4. Die once, spend 80 more seconds, then open a brand-new map (Razed Fields)
        let death_out = svc
            .handle_event(
                &db,
                league,
                &ClientLogEvent::PlayerDeath {
                    character_name: "xDeadGEM".to_string(),
                    zone_name: None,
                    timestamp: 1_760_000_190,
                },
                false,
            )
            .unwrap();
        assert!(death_out.player_died.is_some());
        assert_eq!(
            death_out.player_died.unwrap().zone_name.as_deref(),
            Some("Exhumed Ruins")
        );

        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 80,
                area_code: "MapRazedFields".to_string(),
                seed: Some(9999),
                zone_kind: ZoneKind::Map,
                timestamp: 1_760_000_226,
            },
            false,
        )
        .unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Razed Fields".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_227,
            },
            false,
        )
        .unwrap();

        let dash = svc.get_dashboard(&db, league, None).expect("dashboard");
        assert_eq!(dash.map_runs.len(), 2);
        let exhumed = dash
            .map_runs
            .iter()
            .find(|r| r.map_name == "Exhumed Ruins")
            .expect("exhumed ruins");
        assert_eq!(exhumed.area_level, 81);
        assert_eq!(exhumed.duration_secs, 181);
        assert_eq!(exhumed.hideout_secs, 45);
        assert_eq!(exhumed.deaths, 1);
        assert!(exhumed.ended_at.is_some());
    }

    #[test]
    fn unknown_identity_death_in_map_is_rejected_and_never_establishes_candidate_or_counts_death() {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";

        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 80,
                area_code: "MapExhumedRuins".to_string(),
                seed: Some(77),
                zone_kind: ZoneKind::Map,
                timestamp: 1_760_000_000,
            },
            false,
        )
        .unwrap();

        let death_out = svc
            .handle_event(
                &db,
                league,
                &ClientLogEvent::PlayerDeath {
                    character_name: "UnknownHost".to_string(),
                    zone_name: None,
                    timestamp: 1_760_000_030,
                },
                false,
            )
            .unwrap();
        assert!(death_out.player_died.is_none());
        let dash = svc.get_dashboard(&db, league, None).unwrap();
        assert!(dash.character_profile.is_none());
        assert_eq!(dash.map_runs[0].deaths, 0);
        // v1.1.8 §2.1: Deaths alone NEVER establish ownership or create unverified candidates
        assert!(dash.character_choices.is_empty());
    }

    #[test]
    fn historical_replay_is_silent_and_never_emits_player_died() {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let outcome = svc
            .handle_event(
                &db,
                "Forbidden Rites",
                &ClientLogEvent::PlayerDeath {
                    character_name: "xDeadGEM".to_string(),
                    zone_name: None,
                    timestamp: 1_760_000_500,
                },
                true,
            )
            .unwrap();
        assert!(outcome.player_died.is_none());
    }

    #[test]
    fn game_phase_transitions_handle_campaign_towns_hideout_lv60_endgame_and_alts() {
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Town),
                Some(1),
                Some("Clearfell Encampment"),
                Some("G1_town"),
                None,
            ),
            GamePhase::Campaign
        );

        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
                Some(ZoneKind::Hideout),
                Some(60),
                Some("Limestone Hideout"),
                Some("HideoutLimestone"),
                Some(56),
            ),
            GamePhase::Campaign
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
                Some(ZoneKind::Hideout),
                Some(60),
                Some("Limestone Hideout"),
                Some("HideoutLimestone"),
                Some(65),
            ),
            GamePhase::Endgame
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Hideout),
                Some(60),
                Some("Limestone Hideout"),
                Some("HideoutLimestone"),
                None,
            ),
            GamePhase::Endgame
        );

        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Map),
                Some(79),
                Some("Exhumed Ruins"),
                Some("MapExhumedRuins"),
                None,
            ),
            GamePhase::Endgame
        );

        assert_eq!(
            classify_game_phase(
                GamePhase::Endgame,
                Some(ZoneKind::Campaign),
                Some(2),
                Some("Clearfell"),
                Some("G1_2"),
                Some(88),
            ),
            GamePhase::Campaign
        );

        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
                Some(ZoneKind::Town),
                Some(65),
                Some("The Ziggurat Refuge"),
                Some("G_Endgame_Town"),
                None,
            ),
            GamePhase::Endgame
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Town),
                Some(60),
                Some("The Hideaway"),
                Some("G5_town"),
                None,
            ),
            GamePhase::Campaign
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Town),
                Some(64),
                Some("All That Remains"),
                Some("G6_town"),
                None,
            ),
            GamePhase::Campaign
        );

        assert_eq!(
            classify_game_phase(GamePhase::Unknown, None, None, None, None, Some(65)),
            GamePhase::Endgame
        );
    }

    #[test]
    fn poe2_v1_scene_null_atlas_and_checkpoint_respawn_produces_single_clean_run() {
        use crate::client_log::parser::parse_client_log_line;

        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";

        // Seed confirmed local character identity before entering map (v1.1.8 §2.1-2.2)
        db.upsert_leveling_event(
            league,
            "xDeadonuyom",
            "Master at Arms",
            92,
            "Labyrinth Hideout",
            0,
            1_760_000_000,
        )
        .expect("seed self");
        db.set_confirmed_auto_character(league, Some("xDeadonuyom"), "")
            .expect("confirm self");
        svc.hydrate_character_from_db(&db, league);

        let lines = [
            r#"2026/12/13 15:46:52 45942125 2caa05ff [DEBUG Client 4616] Generating level 79 area "MapMothersoul_Male_Quest" with seed 1914887549"#,
            r#"2026/12/13 15:46:52 45942203 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:46:52 45942218 775ae813 [INFO Client 4616] [SCENE] Set Source [The Patriarch Halls]"#,
            r#"2026/12/13 15:50:05 46135000 3ef23181 [INFO Client 4616] : xDeadonuyom has been slain."#,
            r#"2026/12/13 15:50:07 46137562 2caa05ff [DEBUG Client 4616] Generating level 79 area "MapMothersoul_Male_Quest" with seed 1914887549"#,
            r#"2026/12/13 15:50:08 46137640 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:50:08 46137656 775ae813 [INFO Client 4616] [SCENE] Set Source [The Patriarch Halls]"#,
            r#"2026/12/13 15:54:14 46384593 2caa05ff [DEBUG Client 4616] Generating level 65 area "HideoutMaze" with seed 1"#,
            r#"2026/12/13 15:54:15 46384687 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:54:15 46384703 775ae813 [INFO Client 4616] [SCENE] Set Source [Labyrinth Hideout]"#,
            r#"2026/12/13 15:54:30 46400000 775ae813 [INFO Client 4616] [SCENE] Set Source [Atlas]"#,
            r#"2026/12/13 15:54:45 46415000 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:54:45 46415015 775ae813 [INFO Client 4616] [SCENE] Set Source [Labyrinth Hideout]"#,
        ];

        for line in lines {
            if let Some(ev) = parse_client_log_line(line, &[]) {
                svc.handle_event(&db, league, &ev, false).unwrap();
            }
        }

        let dash = svc.get_dashboard(&db, league, None).expect("dashboard");
        assert_eq!(dash.map_runs.len(), 1, "must produce 1 clean map run");
        assert_eq!(dash.campaign_runs.len(), 0, "Atlas/(null) must never spawn campaign runs");
        let run = &dash.map_runs[0];
        assert_eq!(run.map_name, "The Patriarch Halls");
        assert_eq!(run.area_level, 79);
        assert_eq!(run.deaths, 1);
        assert_eq!(run.duration_secs, 442);
    }

    #[test]
    fn session_timer_and_active_run_pause_when_offline_or_unfocused_idle_and_keep_ticking_when_focused()
    {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";
        let t0 = 1_760_000_000i64;

        svc.sync_activity_tick(&db, league, true, true, t0).unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 79,
                area_code: "MapSanctuary".to_string(),
                seed: Some(777),
                zone_kind: ZoneKind::Map,
                timestamp: t0,
            },
            false,
        )
        .unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Sanctuary".to_string(),
                from_scene_fallback: true,
                timestamp: t0,
            },
            false,
        )
        .unwrap();

        for step in 1..=144 {
            svc.sync_activity_tick(&db, league, true, true, t0 + step * 5)
                .unwrap();
        }
        let d_focused = svc.get_dashboard(&db, league, None).unwrap();
        assert!(!d_focused.live_state.session_paused);
        assert_eq!(d_focused.selected_session.as_ref().unwrap().active_elapsed_secs, 720);

        let t_unfocus = t0 + 720;
        svc.sync_activity_tick(&db, league, true, false, t_unfocus + 605)
            .unwrap();
        let d_idle = svc.get_dashboard(&db, league, None).unwrap();
        assert!(d_idle.live_state.session_paused);
        assert_eq!(d_idle.live_state.session_pause_reason.as_deref(), Some("idle"));

        let t_close = t_unfocus + 610;
        svc.sync_activity_tick(&db, league, false, false, t_close)
            .unwrap();
        let t_next_day = t_close + 12 * 3600;
        svc.sync_activity_tick(&db, league, false, false, t_next_day)
            .unwrap();

        let d_offline = svc.get_dashboard(&db, league, None).unwrap();
        assert!(d_offline.live_state.session_paused);
        assert_eq!(
            d_offline.live_state.session_pause_reason.as_deref(),
            Some("offline")
        );
        assert_eq!(
            d_offline.selected_session.as_ref().unwrap().active_elapsed_secs,
            720
        );
        assert!(
            d_offline.live_state.active_run_elapsed_secs <= 1400,
            "active run must exclude 12h offline gap, got {}",
            d_offline.live_state.active_run_elapsed_secs
        );

        svc.sync_activity_tick(&db, league, true, true, t_next_day + 5)
            .unwrap();
        svc.sync_activity_tick(&db, league, true, true, t_next_day + 10)
            .unwrap();
        let d_resumed = svc.get_dashboard(&db, league, None).unwrap();
        assert!(!d_resumed.live_state.session_paused);
        assert_eq!(
            d_resumed.selected_session.as_ref().unwrap().active_elapsed_secs,
            725
        );
    }

    #[test]
    fn ui_scene_overlay_flag_toggles_and_clears_on_live_zone_events() {
        let db = Database::open_in_memory().expect("in-memory db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";

        assert!(!svc.is_ui_scene_overlay_active());
        assert!(svc.set_ui_scene_overlay_active(true));
        assert!(svc.is_ui_scene_overlay_active());
        assert!(!svc.set_ui_scene_overlay_active(true));

        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Limestone Hideout".to_string(),
                from_scene_fallback: false,
                timestamp: 1_700_000_000,
            },
            true,
        )
        .unwrap();
        assert!(svc.is_ui_scene_overlay_active());

        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Limestone Hideout".to_string(),
                from_scene_fallback: false,
                timestamp: 1_700_000_010,
            },
            false,
        )
        .unwrap();
        assert!(!svc.is_ui_scene_overlay_active());

        assert!(svc.set_ui_scene_overlay_active(true));
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 60,
                area_code: "HideoutLimestone".to_string(),
                seed: Some(99),
                zone_kind: ZoneKind::Hideout,
                timestamp: 1_700_000_020,
            },
            false,
        )
        .unwrap();
        assert!(!svc.is_ui_scene_overlay_active());
    }

    #[test]
    fn lv92_mapper_hydrates_from_sqlite_and_stays_endgame_across_hideout_1_0_maps_towns_and_scene_lines() {
        use crate::client_log::parser::{
            classify_area_code, parse_client_log_line, HydratedLogState,
        };

        let db = Database::open_in_memory().expect("in-memory db");
        let league = "Conquerors of Wraeclast";

        db.upsert_leveling_event(
            league,
            "xDeadonuyom",
            "Master at Arms",
            92,
            "Quarry Camp",
            0,
            1_760_000_000,
        )
        .expect("seed lv92 event");

        assert_eq!(
            classify_area_code("Conquerors_QuarryCamp_Endgame", 80),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("Conquerors_FaridunGates_Endgame", 79),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("Conquerors_Castle_Vampire", 82),
            ZoneKind::Pinnacle
        );
        assert_eq!(
            classify_area_code("Conquerors_Castle_Vampire_Arena", 82),
            ZoneKind::Pinnacle
        );
        assert_eq!(
            classify_area_code("ExpeditionLogBook_Tundra", 81),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("IncursionHubEndgame", 65),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("Conquerors_QuarryCamp", 55),
            ZoneKind::Campaign
        );

        let svc = MappingService::default();
        db.set_confirmed_auto_character(league, Some("xDeadonuyom"), "")
            .expect("confirm lv92 self");
        svc.hydrate_character_from_db(&db, league);
        assert_eq!(svc.current_zone_snapshot().1, GamePhase::Endgame);

        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::Hydrated(HydratedLogState {
                current_zone_name: Some("Maze Hideout".to_string()),
                current_area_code: Some("HideoutMaze".to_string()),
                current_area_level: Some(65),
                zone_kind: Some(ZoneKind::Hideout),
                detected_character_name: None,
                detected_class_name: None,
                detected_level: None,
                confirmed_campaign: false,
                last_event_timestamp: Some(1_760_010_000),
                ..Default::default()
            }),
            false,
        )
        .unwrap();
        assert_eq!(svc.current_zone_snapshot().1, GamePhase::Endgame);

        let lines = [
            r#"2026/12/16 03:10:00 1000 2caa [DEBUG Client 4616] Generating level 80 area "Conquerors_QuarryCamp_Endgame" with seed 777"#,
            r#"2026/12/16 03:10:01 1001 775a [INFO Client 4616] [SCENE] Set Source [Quarry Camp]"#,
            r#"2026/12/16 03:12:30 1002 775a [INFO Client 4616] [SCENE] Set Source [Noble Cemetery]"#,
            r#"2026/12/16 03:15:00 1003 2caa [DEBUG Client 4616] Generating level 82 area "Conquerors_Castle_Vampire" with seed 888"#,
            r#"2026/12/16 03:15:01 1004 775a [INFO Client 4616] [SCENE] Set Source [Vampire Castle]"#,
            r#"2026/12/16 03:18:00 1005 2caa [DEBUG Client 4616] Generating level 60 area "HideoutLimestone" with seed 1"#,
            r#"2026/12/16 03:18:01 1006 775a [INFO Client 4616] [SCENE] Set Source [Limestone Hideout]"#,
            r#"2026/12/16 03:19:00 1007 2caa [DEBUG Client 4616] Generating level 64 area "G6_town" with seed 1"#,
            r#"2026/12/16 03:19:01 1008 775a [INFO Client 4616] [SCENE] Set Source [All That Remains]"#,
            r#"2026/12/16 03:20:00 1009 2caa [DEBUG Client 4616] Generating level 81 area "ExpeditionLogBook_Tundra" with seed 999"#,
            r#"2026/12/16 03:20:01 1010 775a [INFO Client 4616] [SCENE] Set Source [Tundra]"#,
        ];

        for line in lines {
            if let Some(ev) = parse_client_log_line(line, &[]) {
                svc.handle_event(&db, league, &ev, false).unwrap();
                assert_eq!(
                    svc.current_zone_snapshot().1,
                    GamePhase::Endgame,
                    "Lv 92 mapper unexpectedly left Endgame after line: {line}"
                );
            }
        }

        let alt_lines = [
            r#"2026/12/16 03:30:00 1011 2caa [DEBUG Client 4616] Generating level 2 area "G1_2" with seed 1234"#,
            r#"2026/12/16 03:30:01 1012 775a [INFO Client 4616] [SCENE] Set Source [Clearfell]"#,
        ];
        for line in alt_lines.into_iter().chain([
            r#"2026/12/16 03:31:00 1013 2caa [DEBUG Client 4616] Generating level 1 area "G1_town" with seed 1"#,
            r#"2026/12/16 03:31:01 1014 775a [INFO Client 4616] [SCENE] Set Source [Clearfell Encampment]"#,
        ]) {
            let ev = parse_client_log_line(line, &[]).unwrap();
            svc.handle_event(&db, league, &ev, false).unwrap();
            svc.hydrate_character_from_db(&db, league);
            let dashboard = svc.get_dashboard(&db, league, None).unwrap();
            assert!(dashboard.character_profile.is_none());
            assert_eq!(svc.current_zone_snapshot().1, GamePhase::Campaign);
        }
        let restart = MappingService::default();
        restart.hydrate_character_from_db(&db, league);
        let tail = format!(
            "{}\n2026/12/16 03:31:00 1013 2caa [DEBUG Client 4616] Generating level 1 area \"G1_town\" with seed 1\n",
            alt_lines.join("\n")
        );
        let hydrated =
            crate::client_log::parser::hydrate_state_from_tail_bytes(tail.as_bytes(), false);
        restart
            .handle_event(&db, league, &ClientLogEvent::Hydrated(hydrated), false)
            .unwrap();
        assert!(restart
            .get_dashboard(&db, league, None)
            .unwrap()
            .character_profile
            .is_none());
        assert_eq!(restart.current_zone_snapshot().1, GamePhase::Campaign);
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::LevelUp {
                character_name: "Alt".into(),
                class_name: None,
                level: 3,
                timestamp: 1_800_000_000,
            },
            false,
        )
        .unwrap();
        // v1.1.8 §2.1-2.2: Unseen alt in G1_town requires explicit confirmation (never auto-adopted!)
        let pre_confirm = svc.get_dashboard(&db, league, None).unwrap();
        assert!(pre_confirm.character_profile.is_none());
        assert!(pre_confirm
            .character_choices
            .iter()
            .any(|c| c.character_name == "Alt" && c.unverified));
        let confirmed_alt = svc
            .set_pinned_character(
                &db,
                league,
                Some("Alt"),
                None,
                Some(pre_confirm.identity_revision),
            )
            .unwrap();
        let alt_prof = confirmed_alt.character_profile.unwrap();
        assert_eq!(alt_prof.character_name, "Alt");
        assert_eq!(alt_prof.level, Some(3));
        assert!(alt_prof.class_name.is_none());
        assert_eq!(svc.current_zone_snapshot().1, GamePhase::Campaign);
    }
}
