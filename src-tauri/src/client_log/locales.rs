//! Multi-language PoE 2 `Client.txt` locale registry, longest-prefix whisper direction
//! dispatch, localized system event recognizers (`ZoneEntered`, `LevelUp`, `PlayerDeath`,
//! `PlayerAreaPresence`), localized UI scene sentinels, and exact currency alias normalization.
//!
//! All literal tokens are loaded from the single shared `data/poe2_client_locales.json` manifest
//! via `crate::clipboard::all_locale_profiles()`. All string parsing is 100% UTF-8 char-safe
//! (`strip_prefix`, `strip_suffix`, `regex` crate captures — zero byte-index slicing).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;

use crate::client_log::parser::{is_ignored_scene_name, ClientLogEvent, WhisperDirection};
use crate::clipboard::{all_locale_profiles, ClientLocale};

#[derive(Debug, Clone)]
pub struct DirectionPrefixEntry {
    pub prefix: String,
    pub direction: WhisperDirection,
    pub locales: Vec<ClientLocale>,
}

#[derive(Debug, Clone)]
pub struct DirectionPrefixMatch<'a> {
    pub direction: WhisperDirection,
    pub locale_hints: &'static [ClientLocale],
    pub rest: &'a str,
}

#[derive(Debug)]
struct CompiledLevelUpPattern {
    regex: Regex,
}

struct ClientLogLocaleRegistry {
    direction_prefixes: Vec<DirectionPrefixEntry>,
    zone_prefixes: Vec<(ClientLocale, String)>,
    zone_suffixes: Vec<(ClientLocale, String)>,
    slain_suffixes: Vec<String>,
    suicide_suffixes: Vec<String>,
    joined_suffixes: Vec<String>,
    left_suffixes: Vec<String>,
    level_up_patterns: Vec<CompiledLevelUpPattern>,
    ui_scene_sentinels_lower: HashSet<String>,
    currency_alias_map: HashMap<String, String>,
}

static CLIENT_LOG_LOCALES: OnceLock<ClientLogLocaleRegistry> = OnceLock::new();

fn registry() -> &'static ClientLogLocaleRegistry {
    CLIENT_LOG_LOCALES.get_or_init(|| {
        let mut dir_map: HashMap<(String, bool), Vec<ClientLocale>> = HashMap::new();
        let mut zone_prefixes = Vec::new();
        let mut zone_suffixes = Vec::new();
        let mut slain_set = HashSet::new();
        let mut slain_suffixes = Vec::new();
        let mut suicide_set = HashSet::new();
        let mut suicide_suffixes = Vec::new();
        let mut joined_set = HashSet::new();
        let mut joined_suffixes = Vec::new();
        let mut left_set = HashSet::new();
        let mut left_suffixes = Vec::new();
        let mut level_up_patterns = Vec::new();
        let mut ui_scene_sentinels_lower = HashSet::new();
        let mut currency_alias_map: HashMap<String, String> = HashMap::new();

        for profile in all_locale_profiles() {
            let log = &profile.client_log;
            let code = profile.code;

            for pref in &log.whisper_from_prefixes {
                let p = pref.trim().to_string();
                if !p.is_empty() {
                    dir_map.entry((p, true)).or_default().push(code);
                }
            }
            for pref in &log.whisper_to_prefixes {
                let p = pref.trim().to_string();
                if !p.is_empty() {
                    dir_map.entry((p, false)).or_default().push(code);
                }
            }

            for zp in &log.zone_entered_prefixes {
                if !zp.is_empty() {
                    zone_prefixes.push((code, zp.clone()));
                }
            }
            for zs in &log.zone_entered_suffixes {
                if !zs.is_empty() {
                    zone_suffixes.push((code, zs.clone()));
                }
            }

            for s in &log.player_slain_suffixes {
                if !s.is_empty() && slain_set.insert(s.clone()) {
                    slain_suffixes.push(s.clone());
                }
            }
            for s in &log.player_suicide_suffixes {
                if !s.is_empty() && suicide_set.insert(s.clone()) {
                    suicide_suffixes.push(s.clone());
                }
            }
            for s in &log.player_joined_suffixes {
                if !s.is_empty() && joined_set.insert(s.clone()) {
                    joined_suffixes.push(s.clone());
                }
            }
            for s in &log.player_left_suffixes {
                if !s.is_empty() && left_set.insert(s.clone()) {
                    left_suffixes.push(s.clone());
                }
            }

            if !log.level_up_suffix.is_empty() {
                // Build exact literal anchored regex per locale; French trailing '.' is escaped
                // literally so it NEVER accepts arbitrary trailing characters!
                let suffix_esc = regex::escape(&log.level_up_suffix);
                let trailing_esc = regex::escape(&log.level_up_trailing);
                let pat = if log.level_up_space_after_class {
                    // Notice `level_up_suffix` already starts with a leading space in spaced locales
                    // (e.g. " is now level "), so `(?:\s+\(([^)]+)\))?` sits right before it.
                    format!(
                        r"^([^\s:：<>@#\$%&]+)(?:\s+\(([^)]+)\))?{suffix_esc}(\d+){trailing_esc}$"
                    )
                } else {
                    // CJK (`ja`, `ko`) have NO space between `)` and the suffix (`は現在レベル` / `의 레벨이 `)
                    format!(
                        r"^([^\s:：<>@#\$%&]+)(?:\s*\(([^)]+)\))?{suffix_esc}(\d+){trailing_esc}$"
                    )
                };
                if let Ok(re) = Regex::new(&pat) {
                    level_up_patterns.push(CompiledLevelUpPattern { regex: re });
                }
            }

            for sentinel in &log.ui_scene_sentinels {
                let low = sentinel.trim().to_lowercase();
                if !low.is_empty() {
                    ui_scene_sentinels_lower.insert(low);
                }
            }

            for (canonical, aliases) in &log.currency_aliases {
                let canon_key = canonical.trim().to_ascii_lowercase();
                if canon_key.is_empty() {
                    continue;
                }
                for alias in aliases {
                    let norm = normalize_currency_lookup_token(alias);
                    if !norm.is_empty() {
                        currency_alias_map.insert(norm, canon_key.clone());
                    }
                }
            }
        }

        // Deduplicate & sort direction prefixes longest-first (UTF-8 byte length + char count)
        // so `@От кого` beats shorter prefixes and shared `@De` / `@Para` retain exact direction!
        let mut direction_prefixes: Vec<DirectionPrefixEntry> = dir_map
            .into_iter()
            .map(|((prefix, is_incoming), locales)| DirectionPrefixEntry {
                prefix,
                direction: if is_incoming {
                    WhisperDirection::Incoming
                } else {
                    WhisperDirection::Outgoing
                },
                locales,
            })
            .collect();
        direction_prefixes.sort_by(|a, b| {
            b.prefix
                .len()
                .cmp(&a.prefix.len())
                .then_with(|| a.prefix.cmp(&b.prefix))
        });

        // Sort zone prefixes & suffixes longest-first so more specific forms win cleanly
        zone_prefixes.sort_by_key(|a| std::cmp::Reverse(a.1.len()));
        zone_suffixes.sort_by_key(|a| std::cmp::Reverse(a.1.len()));
        slain_suffixes.sort_by_key(|a| std::cmp::Reverse(a.len()));
        suicide_suffixes.sort_by_key(|a| std::cmp::Reverse(a.len()));
        joined_suffixes.sort_by_key(|a| std::cmp::Reverse(a.len()));
        left_suffixes.sort_by_key(|a| std::cmp::Reverse(a.len()));

        ClientLogLocaleRegistry {
            direction_prefixes,
            zone_prefixes,
            zone_suffixes,
            slain_suffixes,
            suicide_suffixes,
            joined_suffixes,
            left_suffixes,
            level_up_patterns,
            ui_scene_sentinels_lower,
            currency_alias_map,
        }
    })
}

/// Rejects ASCII control characters (`\r`, `\n`, `\0`, `< 0x20`) that could spoof multi-line input.
pub fn contains_control_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Longest-prefix localized whisper direction matcher (`@From`, `@To`, `@Von`, `@An`, `@De`, `@À`,
/// `@Para`, `@От кого`, `@Кому`, `@差出人`, `@宛先`, `@จาก`, `@ถึง`, `@수신`, `@발신`, `@來自`, `@向`).
///
/// Requires a strict whitespace boundary (`' '`, `'\u{00A0}'`, `'\u{3000}'`) immediately after the
/// direction prefix so `@Fromage` or directionless `@PlayerName: hi` strictly fail closed.
pub fn match_whisper_direction_prefix(payload: &str) -> Option<DirectionPrefixMatch<'_>> {
    if !payload.starts_with('@') || contains_control_chars(payload) {
        return None;
    }
    let reg = registry();
    for entry in &reg.direction_prefixes {
        if let Some(after) = payload.strip_prefix(entry.prefix.as_str()) {
            let mut chars = after.chars();
            let first = chars.next()?;
            if first == ' ' || first == '\u{00A0}' || first == '\u{3000}' {
                let rest = chars.as_str().trim_start_matches([' ', '\u{00A0}', '\u{3000}']);
                if !rest.is_empty() {
                    return Some(DirectionPrefixMatch {
                        direction: entry.direction,
                        locale_hints: entry.locales.as_slice(),
                        rest,
                    });
                }
            }
        }
    }
    None
}

/// Returns `true` when `raw` matches a localized UI scene sentinel (`Weltkarte`, `Carte du monde`,
/// `Карта мира`, `アトラス`, `아틀라스`, `輿圖`, etc.) from `data/poe2_client_locales.json`.
pub fn is_localized_ui_scene_sentinel(raw: &str) -> bool {
    let low = raw.trim().to_lowercase();
    if low.is_empty() {
        return false;
    }
    registry().ui_scene_sentinels_lower.contains(&low)
}

pub(crate) fn is_valid_actor_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return false;
    }
    // Reject chat spoofing prefixes/separators, colons, angle brackets, or whitespace inside names
    !trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, ':' | '：' | '<' | '>' | '@' | '#' | '$' | '%' | '&' | '"')
    })
}

fn clean_zone_label(raw: &str, locale: ClientLocale) -> String {
    let mut s = raw.trim();
    if locale == ClientLocale::De {
        s = s.strip_suffix(" betreten.").unwrap_or(s);
        s = s.strip_suffix(" betreten").unwrap_or(s);
    }
    s = s.trim_end_matches(['.', '。', '!']).trim();
    // Strip matched surrounding single/double/guillemet/CJK quotes around zone names
    if (s.starts_with('\'') && s.ends_with('\''))
        || (s.starts_with('"') && s.ends_with('"'))
        || (s.starts_with('«') && s.ends_with('»'))
        || (s.starts_with('「') && s.ends_with('」'))
    {
        let mut chars = s.chars();
        chars.next();
        chars.next_back();
        s = chars.as_str().trim();
    }
    s.to_string()
}

/// Parses localized PoE 2 system lines strictly inside `: ` envelopes (`ZoneEntered`,
/// `PlayerAreaPresence`, `PlayerDeath`, `LevelUp`). Rejects chat impersonation and control chars.
pub fn parse_localized_system_event(sys_msg: &str, timestamp: i64) -> Option<ClientLogEvent> {
    if contains_control_chars(sys_msg) {
        return None;
    }
    let trimmed = sys_msg.trim();
    if trimmed.is_empty() {
        return None;
    }
    let reg = registry();

    // 1. ZoneEntered (prefix forms: en, de, fr, es, pt-BR, ru, th, zh-TW)
    for (loc, prefix) in &reg.zone_prefixes {
        if let Some(rest) = trimmed.strip_prefix(prefix.as_str()) {
            let zone = clean_zone_label(rest, *loc);
            if !zone.is_empty()
                && !zone.contains(':')
                && !zone.contains('：')
                && !is_ignored_scene_name(&zone)
            {
                return Some(ClientLogEvent::ZoneEntered {
                    zone_name: zone,
                    from_scene_fallback: false,
                    timestamp,
                });
            }
            return None;
        }
    }

    // 1b. ZoneEntered (suffix forms: ja `<Zone>に入りました。`, ko `<Zone>에 입장했습니다.`)
    for (loc, suffix) in &reg.zone_suffixes {
        if *loc == ClientLocale::De {
            continue; // German handled via prefix + ` betreten.` cleanup above
        }
        if let Some(rest) = trimmed.strip_suffix(suffix.as_str()) {
            let zone = clean_zone_label(rest, *loc);
            if !zone.is_empty()
                && !zone.contains(':')
                && !zone.contains('：')
                && !is_ignored_scene_name(&zone)
            {
                return Some(ClientLogEvent::ZoneEntered {
                    zone_name: zone,
                    from_scene_fallback: false,
                    timestamp,
                });
            }
            return None;
        }
    }

    // 2. PlayerAreaPresence (joined / left)
    for suffix in &reg.joined_suffixes {
        if let Some(player) = trimmed.strip_suffix(suffix.as_str()) {
            let player = player.trim();
            if is_valid_actor_name(player) {
                return Some(ClientLogEvent::PlayerAreaPresence {
                    player_name: player.to_string(),
                    joined: true,
                    timestamp,
                });
            }
            return None;
        }
    }
    for suffix in &reg.left_suffixes {
        if let Some(player) = trimmed.strip_suffix(suffix.as_str()) {
            let player = player.trim();
            if is_valid_actor_name(player) {
                return Some(ClientLogEvent::PlayerAreaPresence {
                    player_name: player.to_string(),
                    joined: false,
                    timestamp,
                });
            }
            return None;
        }
    }

    // 3. PlayerDeath (slain / suicide)
    for suffix in reg.slain_suffixes.iter().chain(reg.suicide_suffixes.iter()) {
        if let Some(ch) = trimmed.strip_suffix(suffix.as_str()) {
            let ch = ch.trim();
            if is_valid_actor_name(ch) {
                return Some(ClientLogEvent::PlayerDeath {
                    character_name: ch.to_string(),
                    zone_name: None,
                    timestamp,
                });
            }
            return None;
        }
    }

    // 4. LevelUp across all verified locale patterns
    for pat in &reg.level_up_patterns {
        if let Some(caps) = pat.regex.captures(trimmed) {
            let character_name = caps.get(1)?.as_str().trim().to_string();
            if !is_valid_actor_name(&character_name) {
                return None;
            }
            let class_name = caps
                .get(2)
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty());
            let level: u32 = caps.get(3)?.as_str().parse().ok()?;
            if level == 0 || level > 100 {
                return None;
            }
            return Some(ClientLogEvent::LevelUp {
                character_name,
                class_name,
                level,
                timestamp,
            });
        }
    }

    None
}

fn normalize_currency_lookup_token(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_end_matches(['.', '。', ',', '，', '!', '！'])
        .replace(['\u{2018}', '\u{2019}', '\u{02BC}', '`'], "'");
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Normalizes a currency token strictly by exact verified alias match (never broad substring
/// guessing like `contains("ex")`). Unknown currency names are preserved verbatim.
pub fn normalize_whisper_currency_exact(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_end_matches(['.', '。', ',', '，', '!', '！'])
        .trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let key = normalize_currency_lookup_token(trimmed);
    if let Some(canonical) = registry().currency_alias_map.get(&key) {
        return canonical.clone();
    }
    trimmed.to_string()
}

/// Unicode-safe scalar truncation for display fallbacks (never byte-indexes into UTF-8!).
pub fn truncate_unicode_chars(raw: &str, max_chars: usize) -> String {
    raw.chars().take(max_chars).collect()
}
