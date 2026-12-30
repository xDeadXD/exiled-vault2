//! Shared PoE 2 `1.0` client locale registry, compiled Trade2 origin routing,
//! header-first clipboard locale detection, and locale-scoped numeric token normalization.
//!
//! Security & honesty invariants:
//! - `data/poe2_client_locales.json` supplies reviewed literal labels and capability flags ONLY.
//! - Network origins come exclusively from compiled HTTPS constants in this module.
//! - Auto-detection never guesses from player names, UI language, last lookup, or single characters.
//! - Unsupported locales (`tr`) and separate regional markets (`zh-TW`, `zh-CN`) short-circuit
//!   cleanly with actionable player-facing messages instead of silently searching English or
//!   switching the player's market/league.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const RAW_CLIENT_LOCALES_JSON: &str = include_str!("../../../data/poe2_client_locales.json");

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum GameLanguageSetting {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "de")]
    De,
    #[serde(rename = "fr")]
    Fr,
    #[serde(rename = "es")]
    Es,
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "ru")]
    Ru,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "th")]
    Th,
    #[serde(rename = "ko")]
    Ko,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "tr")]
    Tr,
    #[serde(rename = "zh-CN")]
    ZhCn,
}

impl GameLanguageSetting {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::PtBr => "pt-BR",
            Self::Ru => "ru",
            Self::Ja => "ja",
            Self::Th => "th",
            Self::Ko => "ko",
            Self::ZhTw => "zh-TW",
            Self::Tr => "tr",
            Self::ZhCn => "zh-CN",
        }
    }

    pub fn from_setting_str(raw: &str) -> Self {
        let cleaned = raw.trim().replace('_', "-");
        match cleaned.to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en-gb" => Self::En,
            "de" | "de-de" => Self::De,
            "fr" | "fr-fr" => Self::Fr,
            "es" | "es-es" => Self::Es,
            "pt" | "pt-br" | "br" => Self::PtBr,
            "ru" | "ru-ru" => Self::Ru,
            "ja" | "jp" | "ja-jp" => Self::Ja,
            "th" | "th-th" => Self::Th,
            "ko" | "kr" | "ko-kr" => Self::Ko,
            "zh-tw" | "tw" | "cmn-hant" | "zh-hant" => Self::ZhTw,
            "tr" | "tr-tr" => Self::Tr,
            "zh-cn" | "cn" | "cmn-hans" | "zh-hans" => Self::ZhCn,
            _ => Self::Auto,
        }
    }

    pub fn concrete(self) -> Option<ClientLocale> {
        match self {
            Self::Auto => None,
            Self::En => Some(ClientLocale::En),
            Self::De => Some(ClientLocale::De),
            Self::Fr => Some(ClientLocale::Fr),
            Self::Es => Some(ClientLocale::Es),
            Self::PtBr => Some(ClientLocale::PtBr),
            Self::Ru => Some(ClientLocale::Ru),
            Self::Ja => Some(ClientLocale::Ja),
            Self::Th => Some(ClientLocale::Th),
            Self::Ko => Some(ClientLocale::Ko),
            Self::ZhTw => Some(ClientLocale::ZhTw),
            Self::Tr => Some(ClientLocale::Tr),
            Self::ZhCn => Some(ClientLocale::ZhCn),
        }
    }
}

pub fn normalize_game_language_setting(raw: &str) -> String {
    GameLanguageSetting::from_setting_str(raw)
        .as_str()
        .to_string()
}

/// Concrete resolved PoE 2 client locale (never `auto`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum ClientLocale {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "de")]
    De,
    #[serde(rename = "fr")]
    Fr,
    #[serde(rename = "es")]
    Es,
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "ru")]
    Ru,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "th")]
    Th,
    #[serde(rename = "ko")]
    Ko,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "tr")]
    Tr,
    #[serde(rename = "zh-CN")]
    ZhCn,
}

impl ClientLocale {
    pub const ALL: [ClientLocale; 12] = [
        ClientLocale::En,
        ClientLocale::De,
        ClientLocale::Fr,
        ClientLocale::Es,
        ClientLocale::PtBr,
        ClientLocale::Ru,
        ClientLocale::Ja,
        ClientLocale::Th,
        ClientLocale::Ko,
        ClientLocale::ZhTw,
        ClientLocale::Tr,
        ClientLocale::ZhCn,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::PtBr => "pt-BR",
            Self::Ru => "ru",
            Self::Ja => "ja",
            Self::Th => "th",
            Self::Ko => "ko",
            Self::ZhTw => "zh-TW",
            Self::Tr => "tr",
            Self::ZhCn => "zh-CN",
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        GameLanguageSetting::from_setting_str(raw).concrete()
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::En => "English",
            Self::De => "German",
            Self::Fr => "French",
            Self::Es => "Spanish",
            Self::PtBr => "Portuguese (Brazil)",
            Self::Ru => "Russian",
            Self::Ja => "Japanese",
            Self::Th => "Thai",
            Self::Ko => "Korean",
            Self::ZhTw => "Traditional Chinese (Taiwan)",
            Self::Tr => "Turkish",
            Self::ZhCn => "Simplified Chinese (Tencent)",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TradeMarket {
    Global,
    Taiwan,
    Tencent,
    None,
}

impl TradeMarket {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Taiwan => "taiwan",
            Self::Tencent => "tencent",
            Self::None => "none",
        }
    }
}

/// Compiled fixed HTTPS origins for Trade2 static feeds. Locale JSON can NEVER supply a URL.
pub fn trade2_static_origin_for_locale(locale: ClientLocale) -> Option<&'static str> {
    match locale {
        ClientLocale::En => Some("https://www.pathofexile.com"),
        ClientLocale::De => Some("https://de.pathofexile.com"),
        ClientLocale::Fr => Some("https://fr.pathofexile.com"),
        ClientLocale::Es => Some("https://es.pathofexile.com"),
        ClientLocale::PtBr => Some("https://br.pathofexile.com"),
        ClientLocale::Ru => Some("https://ru.pathofexile.com"),
        ClientLocale::Ja => Some("https://jp.pathofexile.com"),
        ClientLocale::Th => Some("https://th.pathofexile.com"),
        ClientLocale::Ko => Some("https://poe.kakaogames.com"),
        ClientLocale::ZhTw => Some("https://pathofexile.tw"),
        ClientLocale::ZhCn => Some("https://poe.game.qq.com"),
        ClientLocale::Tr => None,
    }
}

/// Compiled fixed HTTPS origin for live **global-market** Trade2 search, fetch & browser URLs.
/// Returns `None` for Turkish (no GGG Trade2 host) and for Taiwan/Tencent regional markets so
/// detecting CJK script never silently switches the player's market, league, or currency feed.
pub fn global_trade2_search_origin_for_locale(locale: ClientLocale) -> Option<&'static str> {
    let profile = get_locale_profile(locale);
    if profile.market != TradeMarket::Global || !profile.capabilities.market_search {
        return None;
    }
    trade2_static_origin_for_locale(locale)
}

/// Approved HTTPS hosts for browser trade2 URL launches (zero custom ports, credentials, or HTTP).
pub fn is_approved_trade2_host(host: &str) -> bool {
    matches!(
        host.trim().to_ascii_lowercase().as_str(),
        "www.pathofexile.com"
            | "pathofexile.com"
            | "de.pathofexile.com"
            | "fr.pathofexile.com"
            | "es.pathofexile.com"
            | "br.pathofexile.com"
            | "ru.pathofexile.com"
            | "jp.pathofexile.com"
            | "th.pathofexile.com"
            | "poe.kakaogames.com"
    )
}

/// Actionable player-facing notice when a concrete locale cannot search the global Trade2 market.
pub fn unsupported_search_message(locale: ClientLocale) -> Option<String> {
    match locale {
        ClientLocale::Tr => Some(
            "Price Check can't search Turkish item text yet. Copy the item in English to check its price."
                .to_string(),
        ),
        ClientLocale::ZhTw => Some(
            "Traditional Chinese items use the separate Taiwan Trade market. Copy the item in English to search your global league."
                .to_string(),
        ),
        ClientLocale::ZhCn => Some(
            "Simplified Chinese items use the separate Tencent Trade market. Copy the item in English to search your global league."
                .to_string(),
        ),
        _ => {
            let profile = get_locale_profile(locale);
            if profile.capabilities.market_search && profile.market == TradeMarket::Global {
                None
            } else {
                Some(format!(
                    "Price Check can't search {} item text yet. Copy the item in English to check its price.",
                    locale.display_name()
                ))
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocaleCapabilities {
    pub header_recognition: bool,
    pub clipboard_grammar: bool,
    pub static_feed: bool,
    pub market_search: bool,
    pub message_envelopes: bool,
    pub buyout_whispers: bool,
    pub bulk_whispers: bool,
    pub system_events: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocaleSentinel {
    pub filter_id: String,
    pub expected_text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocaleRarities {
    pub normal: Vec<String>,
    pub magic: Vec<String>,
    pub rare: Vec<String>,
    pub unique: Vec<String>,
    pub gem: Vec<String>,
    pub currency: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocaleGroupSuffixes {
    pub implicit: Vec<String>,
    pub enchant: Vec<String>,
    pub rune: Vec<String>,
    pub fractured: Vec<String>,
    pub desecrated: Vec<String>,
    pub crafted: Vec<String>,
    pub scourge: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardLocalePack {
    pub item_class_labels: Vec<String>,
    pub rarity_labels: Vec<String>,
    pub rarities: LocaleRarities,
    pub item_level_labels: Vec<String>,
    pub area_level_labels: Vec<String>,
    pub quality_labels: Vec<String>,
    pub stack_size_labels: Vec<String>,
    pub sockets_labels: Vec<String>,
    pub level_labels: Vec<String>,
    pub requires_labels: Vec<String>,
    pub requirements_headers: Vec<String>,
    pub grants_skill_labels: Vec<String>,
    pub note_labels: Vec<String>,
    pub radius_labels: Vec<String>,
    pub limited_to_labels: Vec<String>,
    pub charm_slots_labels: Vec<String>,
    pub spirit_labels: Vec<String>,
    pub armour_labels: Vec<String>,
    pub evasion_labels: Vec<String>,
    pub energy_shield_labels: Vec<String>,
    pub ward_labels: Vec<String>,
    pub block_labels: Vec<String>,
    pub physical_damage_labels: Vec<String>,
    pub elemental_damage_labels: Vec<String>,
    pub fire_damage_labels: Vec<String>,
    pub cold_damage_labels: Vec<String>,
    pub lightning_damage_labels: Vec<String>,
    pub chaos_damage_labels: Vec<String>,
    pub crit_chance_labels: Vec<String>,
    pub attacks_per_second_labels: Vec<String>,
    pub reload_time_labels: Vec<String>,
    pub waystone_tier_labels: Vec<String>,
    pub waystone_monster_level_labels: Vec<String>,
    pub waystone_revives_labels: Vec<String>,
    pub waystone_item_rarity_labels: Vec<String>,
    pub waystone_pack_size_labels: Vec<String>,
    pub waystone_monster_rarity_labels: Vec<String>,
    pub waystone_monster_effectiveness_labels: Vec<String>,
    pub waystone_drop_chance_labels: Vec<String>,
    pub waystone_magic_monsters_labels: Vec<String>,
    pub waystone_rare_monsters_labels: Vec<String>,
    pub waystone_magic_pack_size_labels: Vec<String>,
    pub waystone_delirious_labels: Vec<String>,
    pub remaining_uses_labels: Vec<String>,
    pub corrupted_labels: Vec<String>,
    pub twice_corrupted_labels: Vec<String>,
    pub mirrored_labels: Vec<String>,
    #[serde(default)]
    pub cultivated_labels: Vec<String>,
    #[serde(default)]
    pub mutated_labels: Vec<String>,
    #[serde(default)]
    pub vaal_unique_labels: Vec<String>,
    pub sanctified_labels: Vec<String>,
    pub fractured_item_labels: Vec<String>,
    pub foil_unique_labels: Vec<String>,
    pub unidentified_labels: Vec<String>,
    pub unmodifiable_labels: Vec<String>,
    pub cannot_use_prefix: String,
    pub prefix_modifier_labels: Vec<String>,
    pub suffix_modifier_labels: Vec<String>,
    pub implicit_modifier_labels: Vec<String>,
    pub enchant_modifier_labels: Vec<String>,
    pub corrupted_modifier_labels: Vec<String>,
    pub fractured_modifier_labels: Vec<String>,
    pub desecrated_modifier_labels: Vec<String>,
    pub unique_modifier_labels: Vec<String>,
    pub veiled_prefix_labels: Vec<String>,
    pub veiled_suffix_labels: Vec<String>,
    pub unscalable_markers: Vec<String>,
    pub augmented_tokens: Vec<String>,
    pub group_suffixes: LocaleGroupSuffixes,
    pub superior_prefixes: Vec<String>,
    pub superior_suffixes: Vec<String>,
    pub exceptional_prefixes: Vec<String>,
    pub exceptional_suffixes: Vec<String>,
    pub decimal_comma: bool,
    pub range_separator: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientLogLocalePack {
    pub whisper_from_prefixes: Vec<String>,
    pub whisper_to_prefixes: Vec<String>,
    pub level_up_suffix: String,
    pub level_up_trailing: String,
    pub level_up_space_after_class: bool,
    pub zone_entered_prefixes: Vec<String>,
    #[serde(default)]
    pub zone_entered_suffixes: Vec<String>,
    pub player_slain_suffixes: Vec<String>,
    pub player_suicide_suffixes: Vec<String>,
    pub player_joined_suffixes: Vec<String>,
    pub player_left_suffixes: Vec<String>,
    pub ui_scene_sentinels: Vec<String>,
    #[serde(default)]
    pub currency_aliases: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientLocaleProfile {
    pub code: ClientLocale,
    pub label: String,
    pub market: TradeMarket,
    pub provenance: String,
    pub capabilities: LocaleCapabilities,
    pub capability_note: Option<String>,
    pub sentinel: Option<LocaleSentinel>,
    pub clipboard: ClipboardLocalePack,
    pub client_log: ClientLogLocalePack,
}

#[derive(Debug, Deserialize)]
struct ClientLocalesManifest {
    locales: Vec<ClientLocaleProfile>,
}

static LOCALES_CACHE: OnceLock<Vec<ClientLocaleProfile>> = OnceLock::new();

pub fn all_locale_profiles() -> &'static [ClientLocaleProfile] {
    LOCALES_CACHE
        .get_or_init(|| {
            let parsed: ClientLocalesManifest = serde_json::from_str(RAW_CLIENT_LOCALES_JSON)
                .expect("valid embedded data/poe2_client_locales.json");
            parsed.locales
        })
        .as_slice()
}

pub fn get_locale_profile(locale: ClientLocale) -> &'static ClientLocaleProfile {
    all_locale_profiles()
        .iter()
        .find(|p| p.code == locale)
        .unwrap_or_else(|| &all_locale_profiles()[0])
}

/// Splits a clipboard `Key: Value` line supporting ASCII `:` and fullwidth `：` plus
/// regular spaces, NBSP (`\u{00A0}`), and narrow NBSP (`\u{202F}`) around the delimiter.
pub fn split_localized_kv(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (idx, delim_len) = trimmed
        .char_indices()
        .find_map(|(i, c)| match c {
            ':' => Some((i, 1)),
            '：' => Some((i, c.len_utf8())),
            _ => None,
        })?;
    let key = trim_unicode_spaces(&trimmed[..idx]);
    let val = trim_unicode_spaces(&trimmed[idx + delim_len..]);
    if key.is_empty() {
        return None;
    }
    Some((key, val))
}

pub fn trim_unicode_spaces(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{00A0}' || c == '\u{202F}' || c == '\u{FEFF}')
}

/// Unicode-safe case-insensitive label equality that preserves Turkic dotted/dotless I
/// cleanly (uses full Unicode `to_lowercase` rather than ASCII-only folding).
pub fn label_matches_any(candidate: &str, labels: &[String]) -> bool {
    let norm = trim_unicode_spaces(candidate).to_lowercase();
    if norm.is_empty() {
        return false;
    }
    labels
        .iter()
        .any(|lbl| trim_unicode_spaces(lbl).to_lowercase() == norm)
}

/// Resolves a localized rarity value to canonical English `"Normal" | "Magic" | "Rare" | "Unique" | "Gem" | "Currency"`.
pub fn canonical_rarity_for_locale(locale: ClientLocale, raw_val: &str) -> Option<&'static str> {
    let r = &get_locale_profile(locale).clipboard.rarities;
    if label_matches_any(raw_val, &r.unique) {
        Some("Unique")
    } else if label_matches_any(raw_val, &r.rare) {
        Some("Rare")
    } else if label_matches_any(raw_val, &r.magic) {
        Some("Magic")
    } else if label_matches_any(raw_val, &r.currency) {
        Some("Currency")
    } else if label_matches_any(raw_val, &r.gem) {
        Some("Gem")
    } else if label_matches_any(raw_val, &r.normal) {
        Some("Normal")
    } else {
        None
    }
}

/// Normalizes a numeric token (fullwidth digits `０-９`, Unicode minus `−`/`–`, optional
/// locale-scoped decimal comma) strictly for numeric parsing — never mutates display text.
pub fn normalize_numeric_token(token: &str, decimal_comma: bool) -> String {
    let mut out = String::with_capacity(token.len());
    for ch in token.chars() {
        match ch {
            '０'..='９' => {
                let d = (ch as u32) - ('０' as u32);
                out.push(char::from_u32(('0' as u32) + d).unwrap_or(ch));
            }
            '−' | '–' | '﹣' | '－' => out.push('-'),
            '＋' => out.push('+'),
            '％' => out.push('%'),
            '．' => out.push('.'),
            ',' if decimal_comma => out.push('.'),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocaleDetectionResult {
    Resolved {
        locale: ClientLocale,
        via_override: bool,
        header_class_matched: bool,
        header_rarity_matched: bool,
    },
    OverrideMismatch {
        expected: ClientLocale,
        detected: ClientLocale,
        message: String,
    },
    AmbiguousOrMixed {
        message: String,
    },
    NotAnItem,
}

/// Detects the PoE 2 clipboard item locale strictly from header lines in Section 0 (before the
/// first `--------` separator), honoring `setting` when compatible and returning explicit
/// mismatch/ambiguous diagnostics rather than guessing.
pub fn detect_clipboard_locale(
    raw: &str,
    setting: GameLanguageSetting,
) -> LocaleDetectionResult {
    let normalized = raw
        .trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let first_section: Vec<&str> = normalized
        .lines()
        .take_while(|l| !l.trim().starts_with("--------"))
        .map(trim_unicode_spaces)
        .filter(|l| !l.is_empty())
        .collect();

    if first_section.is_empty() {
        return LocaleDetectionResult::NotAnItem;
    }

    let mut class_line: Option<(&str, &str)> = None;
    let mut rarity_line: Option<(&str, &str)> = None;

    for &line in &first_section {
        if let Some((k, v)) = split_localized_kv(line) {
            let is_class_key = all_locale_profiles()
                .iter()
                .any(|p| label_matches_any(k, &p.clipboard.item_class_labels));
            let is_rarity_key = all_locale_profiles()
                .iter()
                .any(|p| label_matches_any(k, &p.clipboard.rarity_labels));
            if is_class_key {
                if let Some((_, prev_v)) = class_line {
                    if !prev_v.eq_ignore_ascii_case(v) {
                        return LocaleDetectionResult::AmbiguousOrMixed {
                            message: "Copied item contains duplicate conflicting Item Class headers. Copy the item directly from Path of Exile 2."
                                .to_string(),
                        };
                    }
                } else {
                    class_line = Some((k, v));
                }
            } else if is_rarity_key {
                if let Some((_, prev_v)) = rarity_line {
                    if !prev_v.eq_ignore_ascii_case(v) {
                        return LocaleDetectionResult::AmbiguousOrMixed {
                            message: "Copied item contains duplicate conflicting Rarity headers. Copy the item directly from Path of Exile 2."
                                .to_string(),
                        };
                    }
                } else {
                    rarity_line = Some((k, v));
                }
            }
        }
    }

    if class_line.is_none() && rarity_line.is_none() {
        return LocaleDetectionResult::NotAnItem;
    }

    // Evaluate every locale profile against the observed header key(s) & rarity value.
    let mut exact_both: Vec<ClientLocale> = Vec::new();
    let mut rarity_only_matches: Vec<ClientLocale> = Vec::new();
    let mut class_only_matches: Vec<ClientLocale> = Vec::new();

    for profile in all_locale_profiles() {
        let cls_ok = class_line
            .is_some_and(|(k, _)| label_matches_any(k, &profile.clipboard.item_class_labels));
        let rar_ok = rarity_line.is_some_and(|(k, v)| {
            label_matches_any(k, &profile.clipboard.rarity_labels)
                && canonical_rarity_for_locale(profile.code, v).is_some()
        });
        if class_line.is_some() && rarity_line.is_some() {
            if cls_ok && rar_ok {
                exact_both.push(profile.code);
            }
        } else if rarity_line.is_some() && rar_ok {
            rarity_only_matches.push(profile.code);
        } else if class_line.is_some() && cls_ok {
            class_only_matches.push(profile.code);
        }
    }

    // If BOTH Item Class and Rarity headers were present, they MUST agree on at least one locale.
    // Mixed headers (e.g. German Item Class + English Rarity) or invalid rarity values fail closed!
    if class_line.is_some() && rarity_line.is_some() && exact_both.is_empty() {
        return LocaleDetectionResult::AmbiguousOrMixed {
            message: "Copied item has mixed or unrecognized language headers. Copy the complete item directly from Path of Exile 2."
                .to_string(),
        };
    }

    // If a Rarity header key was recognized (e.g. `Rarity: Banana`), NEVER silently downgrade
    // to `NotAnItem` or English `Normal` — reject with a clean validation error before any I/O.
    if rarity_line.is_some() && exact_both.is_empty() && rarity_only_matches.is_empty() {
        return LocaleDetectionResult::AmbiguousOrMixed {
            message: "Copied item has an unrecognized Rarity header. Copy the complete item directly from Path of Exile 2."
                .to_string(),
        };
    }

    let candidates: Vec<ClientLocale> = if !exact_both.is_empty() {
        exact_both
    } else if !rarity_only_matches.is_empty() {
        rarity_only_matches
    } else {
        class_only_matches
    };

    if candidates.is_empty() {
        return LocaleDetectionResult::NotAnItem;
    }

    // Disambiguate overlapping rarity-only headers (e.g. `Rarity: Normal` shared or `稀有度: 稀有`
    // shared between zh-TW and zh-CN) using secondary section labels (Item Level, Corrupted, etc.)
    // WITHOUT guessing from player names or single CJK characters.
    let resolved_candidates = if candidates.len() > 1 {
        let rest_lines: Vec<&str> = normalized
            .lines()
            .skip_while(|l| !l.trim().starts_with("--------"))
            .map(trim_unicode_spaces)
            .filter(|l| !l.is_empty() && !l.starts_with("--------"))
            .collect();
        let mut best_score = 0usize;
        let mut best_list = Vec::new();
        for &loc in &candidates {
            let p = &get_locale_profile(loc).clipboard;
            let mut score = 0usize;
            for &line in &rest_lines {
                if let Some((k, _)) = split_localized_kv(line) {
                    if label_matches_any(k, &p.item_level_labels)
                        || label_matches_any(k, &p.quality_labels)
                        || label_matches_any(k, &p.sockets_labels)
                        || label_matches_any(k, &p.requires_labels)
                        || label_matches_any(k, &p.waystone_tier_labels)
                    {
                        score += 1;
                    }
                } else if label_matches_any(line, &p.corrupted_labels)
                    || label_matches_any(line, &p.unidentified_labels)
                    || label_matches_any(line, &p.mirrored_labels)
                {
                    score += 1;
                }
            }
            if score > best_score {
                best_score = score;
                best_list.clear();
                best_list.push(loc);
            } else if score == best_score {
                best_list.push(loc);
            }
        }
        if best_score > 0 {
            best_list
        } else {
            candidates
        }
    } else {
        candidates
    };

    if let Some(override_loc) = setting.concrete() {
        if resolved_candidates.contains(&override_loc) {
            return LocaleDetectionResult::Resolved {
                locale: override_loc,
                via_override: true,
                header_class_matched: class_line.is_some(),
                header_rarity_matched: rarity_line.is_some(),
            };
        }
        let detected = resolved_candidates[0];
        return LocaleDetectionResult::OverrideMismatch {
            expected: override_loc,
            detected,
            message: format!(
                "Copied item is in {}, but Game Language is set to {}. Switch Game Language to Auto-Detect in Settings.",
                detected.display_name(),
                override_loc.display_name()
            ),
        };
    }

    if resolved_candidates.len() == 1 {
        LocaleDetectionResult::Resolved {
            locale: resolved_candidates[0],
            via_override: false,
            header_class_matched: class_line.is_some(),
            header_rarity_matched: rarity_line.is_some(),
        }
    } else {
        // E.g. rarity-only `稀有度: 稀有` with zero other language markers in Auto mode
        LocaleDetectionResult::AmbiguousOrMixed {
            message: "Could not uniquely detect the item's game language. Copy the full item (including Item Class) or select your Game Language in Settings."
                .to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_origins_cover_verified_hosts_and_exclude_turkish_and_regional_markets() {
        assert_eq!(
            global_trade2_search_origin_for_locale(ClientLocale::En),
            Some("https://www.pathofexile.com")
        );
        assert_eq!(
            global_trade2_search_origin_for_locale(ClientLocale::De),
            Some("https://de.pathofexile.com")
        );
        assert_eq!(
            trade2_static_origin_for_locale(ClientLocale::PtBr),
            Some("https://br.pathofexile.com")
        );
        // Unverified locales (fr, es, pt-BR, ru, th) stay safely gated off for global live search
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::PtBr), None);
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::Fr), None);
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::Es), None);
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::Ru), None);
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::Th), None);
        assert_eq!(
            global_trade2_search_origin_for_locale(ClientLocale::Ja),
            Some("https://jp.pathofexile.com")
        );
        assert_eq!(
            global_trade2_search_origin_for_locale(ClientLocale::Ko),
            Some("https://poe.kakaogames.com")
        );
        assert_eq!(trade2_static_origin_for_locale(ClientLocale::Tr), None);
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::Tr), None);
        assert_eq!(
            trade2_static_origin_for_locale(ClientLocale::ZhTw),
            Some("https://pathofexile.tw")
        );
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::ZhTw), None);
        assert_eq!(
            trade2_static_origin_for_locale(ClientLocale::ZhCn),
            Some("https://poe.game.qq.com")
        );
        assert_eq!(global_trade2_search_origin_for_locale(ClientLocale::ZhCn), None);
    }

    #[test]
    fn detects_headers_across_locales_and_flags_override_mismatch_or_mixed_headers() {
        let de = "Gegenstandsklasse: Gürtel\nSeltenheit: Einzigartig\nKopfjäger\nSchwerer Gürtel";
        assert_eq!(
            detect_clipboard_locale(de, GameLanguageSetting::Auto),
            LocaleDetectionResult::Resolved {
                locale: ClientLocale::De,
                via_override: false,
                header_class_matched: true,
                header_rarity_matched: true,
            }
        );

        let ko = "\u{FEFF}아이템 종류: 허리띠\r\n아이템 희귀도: 고유\r\n헤드헌터";
        assert!(matches!(
            detect_clipboard_locale(ko, GameLanguageSetting::Auto),
            LocaleDetectionResult::Resolved {
                locale: ClientLocale::Ko,
                ..
            }
        ));

        // Override mismatch returns actionable switch-to-Auto hint
        assert!(matches!(
            detect_clipboard_locale(de, GameLanguageSetting::En),
            LocaleDetectionResult::OverrideMismatch {
                expected: ClientLocale::En,
                detected: ClientLocale::De,
                ..
            }
        ));

        // Mixed language headers fail closed
        let mixed = "Gegenstandsklasse: Gürtel\nRarity: Unique\nHeadhunter";
        assert!(matches!(
            detect_clipboard_locale(mixed, GameLanguageSetting::Auto),
            LocaleDetectionResult::AmbiguousOrMixed { .. }
        ));

        // Non-item chat text rejected
        assert_eq!(
            detect_clipboard_locale("hello world", GameLanguageSetting::Auto),
            LocaleDetectionResult::NotAnItem
        );
    }
}
