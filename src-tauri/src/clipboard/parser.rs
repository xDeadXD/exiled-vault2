use super::tooltip::{Decoration, TooltipState};
use serde::{Deserialize, Serialize};

use crate::clipboard::locales::{
    canonical_rarity_for_locale, detect_clipboard_locale, get_locale_profile, label_matches_any,
    normalize_numeric_token, split_localized_kv, trim_unicode_spaces, ClientLocale,
    ClipboardLocalePack, GameLanguageSetting, LocaleDetectionResult,
};
use crate::clipboard::{infer_item_category, RichItemMetadata};
use crate::error::{AppError, AppResult};

const MAX_REMINDER_LINES: usize = 32;
const MAX_REMINDER_BYTES: usize = 8192;

/// Optional lookup interface passed into the parser by `trade::static_data::TradeItemsIndex`
/// so Magic base types and missing `Item Class:` headers resolve against live `trade2/data/items`.
pub trait ItemBaseResolver {
    fn resolve_base(&self, base_type: &str) -> Option<ResolvedBaseInfo>;
    fn extract_magic_base(&self, full_name: &str) -> Option<ResolvedBaseInfo>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBaseInfo {
    pub base_type: String,
    pub item_class: String,
    pub trade_category: String,
    pub ui_category: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeaponCombatStats {
    pub physical_dps: f64,
    pub elemental_dps: f64,
    pub chaos_dps: f64,
    pub total_dps: f64,
    pub attacks_per_second: f64,
    pub crit_chance: Option<f64>,
    pub reload_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_dps_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_dps_q20: Option<f64>,
    #[serde(default)]
    pub q20_applied: bool,
}

impl WeaponCombatStats {
    pub fn effective_physical_dps(&self) -> f64 {
        self.physical_dps_q20.unwrap_or(self.physical_dps)
    }

    pub fn effective_total_dps(&self) -> f64 {
        self.total_dps_q20.unwrap_or(self.total_dps)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DefenseStats {
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    pub runic_ward: Option<f64>,
    pub block_chance: Option<f64>,
    pub spirit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armour_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evasion_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy_shield_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runic_ward_q20: Option<f64>,
    #[serde(default)]
    pub q20_applied: bool,
}

impl DefenseStats {
    pub fn effective_armour(&self) -> Option<f64> {
        self.armour_q20.or(self.armour)
    }

    pub fn effective_evasion(&self) -> Option<f64> {
        self.evasion_q20.or(self.evasion)
    }

    pub fn effective_energy_shield(&self) -> Option<f64> {
        self.energy_shield_q20.or(self.energy_shield)
    }

    pub fn effective_runic_ward(&self) -> Option<f64> {
        self.runic_ward_q20.or(self.runic_ward)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneStats {
    pub tier: Option<u32>,
    pub revives: Option<u32>,
    pub item_rarity: Option<f64>,
    pub pack_size: Option<f64>,
    #[serde(default)]
    pub monster_rarity: Option<f64>,
    #[serde(default)]
    pub monster_effectiveness: Option<f64>,
    pub waystone_drop_chance: Option<f64>,
    #[serde(default)]
    pub monster_level: Option<u32>,
    pub magic_monsters: Option<f64>,
    pub rare_monsters: Option<f64>,
    #[serde(default)]
    pub monster_magic_pack_size: Option<f64>,
    #[serde(default)]
    pub delirious: Option<f64>,
    pub remaining_uses: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous_fields: Vec<String>,
}

impl WaystoneStats {
    pub fn has_any(&self) -> bool {
        self.tier.is_some()
            || self.revives.is_some()
            || self.item_rarity.is_some()
            || self.pack_size.is_some()
            || self.monster_rarity.is_some()
            || self.monster_effectiveness.is_some()
            || self.waystone_drop_chance.is_some()
            || self.monster_level.is_some()
            || self.magic_monsters.is_some()
            || self.rare_monsters.is_some()
            || self.monster_magic_pack_size.is_some()
            || self.delirious.is_some()
            || self.remaining_uses.is_some()
            || !self.ambiguous_fields.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingParenthesizedCandidate {
    pub section_index: usize,
    pub insert_before_mod_count: usize,
    pub group: String,
    pub header_seq: u32,
    pub raw_line: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModRollRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StatValueCapability {
    /// Presence-only / fixed-literal / Headhunter text-capture stat (emits ID only, no `value`).
    PresenceOnly,
    /// Numeric rollable stat (1+ `#` placeholders; emits `value.min` / `value.max`).
    #[default]
    Numeric,
    /// Catalog-declared choice dropdown stat without independent numeric roll (`value.option`).
    OptionOnly,
    /// Catalog-declared choice dropdown stat with independent numeric roll (`value.option` + `min`/`max`).
    NumericAndOption,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatOptionEntry {
    /// Raw JSON scalar ID (integer or string, including `0`).
    pub id: serde_json::Value,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StatMatchProvenance {
    /// Matched directly within the item modifier's own source group (`fractured` -> `fractured.*`).
    SameGroup,
    /// Matched via a fallback catalog group after missing the raw source group.
    Fallback,
    /// Unmatched or ambiguous (no authoritative stat ID).
    #[default]
    Unresolved,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RollKind {
    Single,
    Midpoint,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RollTarget {
    pub kind: RollKind,
    pub first_token: u16,
    pub last_token: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatAlternativeMatch {
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub value_capability: StatValueCapability,
    #[serde(default)]
    pub options: Vec<StatOptionEntry>,
    #[serde(default)]
    pub roll_target: Option<RollTarget>,
    pub stat_id: String,
    pub stat_text: String,
    pub scope: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedItemMod {
    #[serde(default)]
    pub cultivated: bool,
    #[serde(default)]
    pub mutated: bool,
    #[serde(default)]
    pub sanctified: bool,
    #[serde(default)]
    pub roll_target: Option<RollTarget>,
    /// Stable UI key within the item (`m0`, `m1`, ...).
    pub key: String,
    /// Canonical modifier text with `(tag)` and `Ctrl+Alt+C` inline `(min-max)` ranges stripped.
    pub text: String,
    /// Raw line as copied (excluding trailing tag).
    pub raw_text: String,
    /// PoE 2 group: `"implicit" | "explicit" | "enchant" | "rune" | "fractured" | "desecrated" | "crafted" | "skill"`.
    pub group: String,
    /// True when the line is a `Bonded: ... (rune)` augment modifier.
    pub is_bonded: bool,
    /// True when PoE 2 tagged the modifier with `— Unscalable Value`.
    #[serde(default)]
    pub unscalable: bool,
    /// Optional `Ctrl+Alt+C` affix kind: `"Prefix" | "Suffix"`.
    pub affix_kind: Option<String>,
    /// Optional `Ctrl+Alt+C` or `poe2_mod_levels.json` tier number (`Tier: 1` -> `Some(1)`).
    pub tier: Option<u32>,
    /// Optional total tiers in this modifier family (`Tier 1 of 9`).
    #[serde(default)]
    pub max_tier: Option<u32>,
    /// Optional required Item Level (`Mod Level`) parsed from `Ctrl+Alt+C` or `poe2_mod_levels.json`.
    #[serde(default)]
    pub mod_level: Option<u32>,
    /// Optional `Ctrl+Alt+C` or `poe2_mod_levels.json` affix display name (`"Merciless"`).
    pub mod_name: Option<String>,
    /// Optional `Ctrl+Alt+C` mod tags (`["Damage", "Physical", "Attack"]`).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Extracted numeric values in order of appearance.
    #[serde(default)]
    pub values: Vec<f64>,
    /// Primary numeric value for trade search filtering (midpoint for proven `# to #` range, single value otherwise).
    pub primary_value: Option<f64>,
    /// Optional `Ctrl+Alt+C` or `poe2_mod_levels.json` roll ranges `(min, max)`.
    #[serde(default)]
    pub roll_ranges: Vec<ModRollRange>,
    /// Roll quality relative to the tier range. Vaal and Sanctified rolls can exceed 100%.
    #[serde(default)]
    pub roll_percentile: Option<f64>,
    /// Matched official PoE 2 `trade2/data/stats` ID (populated by `StatMatcher`).
    pub stat_id: Option<String>,
    /// Catalog group of the matched `stat_id` (distinct from raw source `group`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_group: Option<String>,
    /// Provenance of the match (`sameGroup`, `fallback`, or `unresolved`).
    #[serde(default)]
    pub match_provenance: StatMatchProvenance,
    /// Optional explicit-group equivalent ID for fractured/desecrated/crafted mods so users can toggle exact vs any.
    pub explicit_stat_id: Option<String>,
    /// Matched official stat template text.
    pub stat_text: Option<String>,
    /// True if polarity was inverted (e.g. `reduced` matched against an `increased` template).
    pub negated: bool,
    /// Explicit wire value capability derived from the catalog template (defaults safely for v11 history).
    #[serde(default)]
    pub value_capability: StatValueCapability,
    /// Display-only captured text from bounded text-slot enchants (e.g. Headhunter stolen modifier).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_text: Option<String>,
    /// Populated when distinct full IDs tie unambiguously (no silent arbitrary winner).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous_matches: Vec<StatAlternativeMatch>,
    /// Catalog-declared option choices (only populated when the live catalog declares `option.options`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stat_options: Vec<StatOptionEntry>,
    /// Matched declared option scalar ID when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_option_id: Option<serde_json::Value>,
    /// Source `--------` section index (internal matching/join boundary only).
    #[serde(skip)]
    pub section_index: usize,
    /// Monotonic advanced `{ ... }` header sequence within the section (joins never cross headers).
    #[serde(skip)]
    pub header_seq: u32,
    /// True when a stripped reminder block sat immediately before this line (joins never cross reminders).
    #[serde(skip)]
    pub had_reminder_before: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedPoe2Item {
    #[serde(flatten)]
    pub tooltip_state: TooltipState,
    pub raw_text: String,
    pub item_class: String,
    pub trade_category: Option<String>,
    pub rarity: String,
    pub name: String,
    pub base_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<String>,
    pub category: String,
    pub stack_size: i64,
    pub max_stack_size: Option<i64>,
    pub item_level: Option<i32>,
    #[serde(default)]
    pub requires_level: Option<i32>,
    pub area_level: Option<i32>,
    pub quality: Option<i32>,
    pub quality_type: Option<String>,
    pub sockets: Option<u32>,
    /// Deduplicated count of replaceable socketed Runes / Soul Cores / Idols (from `(rune)` / `Bonded:` lines).
    #[serde(default)]
    pub socketed_rune_count: u32,
    /// Count of `Bonded:` rune lines detected on the item.
    #[serde(default)]
    pub bonded_rune_count: u32,
    /// Open (unsocketed) augment sockets (`sockets - socketed_rune_count`).
    #[serde(default)]
    pub open_augment_sockets: Option<u32>,
    pub gem_level: Option<u32>,
    pub gem_sockets: Option<u32>,
    pub corrupted: bool,
    pub twice_corrupted: bool,
    pub unidentified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unidentified_tier: Option<u32>,
    pub mirrored: bool,
    pub limited_to: Option<u32>,
    pub radius: Option<String>,
    pub weapon_stats: Option<WeaponCombatStats>,
    pub defense_stats: Option<DefenseStats>,
    pub waystone_stats: Option<WaystoneStats>,
    #[serde(default)]
    pub granted_skills: Vec<String>,
    #[serde(default)]
    pub properties: Vec<String>,
    #[serde(default)]
    pub requirements: Vec<String>,
    #[serde(default)]
    pub mods: Vec<ParsedItemMod>,
    #[serde(default)]
    pub flavour_text: Vec<String>,
    pub note: Option<String>,
    pub rich_meta: RichItemMetadata,
    /// Single-line balanced `(...)` blocks stripped as reminders, retained transiently so
    /// `StatMatcher::annotate_item` can restore an independently matched parenthesized stat.
    #[serde(skip)]
    pub pending_parenthesized_candidates: Vec<PendingParenthesizedCandidate>,
    /// Tentative terminal Unique flavour section stored transiently so `StatMatcher::annotate_item`
    /// can restore it if any line (or multi-line join) actually matches an official stat template.
    #[serde(skip)]
    pub tentative_flavour_mods: Vec<ParsedItemMod>,
    /// Whether this item had any non-property mechanical section (mods or granted skills).
    #[serde(skip)]
    pub had_mechanical_section: bool,
}

impl ParsedPoe2Item {
    /// Only a proven above-tier Vaal roll gets a protected Broad bound.
    /// Sanctification on its own can also produce a percentile above 100.
    pub(crate) fn is_vaal_overroll(&self, m: &ParsedItemMod) -> bool {
        let state = &self.tooltip_state;
        m.roll_percentile.is_some_and(|p| p > 100.0)
            && m.primary_value.is_some_and(f64::is_finite)
            && matches!(
                m.value_capability,
                StatValueCapability::Numeric | StatValueCapability::NumericAndOption
            )
            && !matches!(m.group.as_str(), "rune" | "skill")
            && (self.corrupted
                || self.twice_corrupted
                || state.vaal_unique
                || state.cultivated
                || state.mutated
                || m.cultivated
                || m.mutated)
    }

    pub(crate) fn allows_overroll(&self) -> bool {
        let state = &self.tooltip_state;
        self.corrupted
            || self.twice_corrupted
            || state.sanctified
            || state.vaal_unique
            || state.cultivated
            || state.mutated
    }

    /// Rebuilds `rich_meta` cleanly from the item's finalized `mods`, `properties`, and `flavour_text`.
    pub fn rebuild_rich_metadata(&mut self) {
        self.refresh_tooltip();
        // Footer flags follow the modifiers. Matching can also change their numeric values.
        let allow_overroll = self.allows_overroll();
        for m in &mut self.mods {
            m.roll_percentile = compute_roll_percentile(&m.values, &m.roll_ranges, allow_overroll);
        }
        self.rich_meta = build_rich_metadata(self);
    }

    /// Runs terminal Unique flavour/lore finalization AFTER `StatMatcher` has annotated all real
    /// mechanics (including 4->3->2->1 joins). Walks back over already-classified status/note/
    /// instruction sections and moves ONLY genuinely un-matched, positively prose-evidenced
    /// terminal sections to `flavour_text`, never hiding an ambiguous unmatched stat.
    pub fn finalize_unique_flavour_after_matching(&mut self) {
        if !self.rarity.eq_ignore_ascii_case("Unique") {
            return;
        }
        // Only inspect the final remaining mod section when there is prior mechanical context
        // (either another earlier mod section OR granted skills).
        let Some(last_sec) = self.mods.iter().map(|m| m.section_index).max() else {
            return;
        };
        let has_earlier_mechanics = !self.granted_skills.is_empty()
            || self.mods.iter().any(|m| m.section_index < last_sec);
        if !has_earlier_mechanics {
            return;
        }
        let tail_mods: Vec<&ParsedItemMod> = self
            .mods
            .iter()
            .filter(|m| m.section_index == last_sec)
            .collect();
        if tail_mods.is_empty() {
            return;
        }
        // If ANY line in the terminal section matched a stat, has a non-explicit group, has an
        // advanced header, or has roll ranges, it is 100% mechanical.
        if tail_mods.iter().any(|m| {
            m.stat_id.is_some()
                || m.group != "explicit"
                || m.affix_kind.is_some()
                || m.tier.is_some()
                || m.mod_name.is_some()
                || !m.tags.is_empty()
                || !m.roll_ranges.is_empty()
                || m.unscalable
        }) {
            return;
        }
        let lines: Vec<&str> = tail_mods.iter().map(|m| m.raw_text.as_str()).collect();
        if section_is_positive_unique_flavour(&lines) {
            for line in lines {
                if !self.flavour_text.iter().any(|existing| existing == line) {
                    self.flavour_text.push(line.to_string());
                }
            }
            self.mods.retain(|m| m.section_index != last_sec);
            for (idx, m) in self.mods.iter_mut().enumerate() {
                m.key = format!("m{idx}");
            }
            self.rebuild_rich_metadata();
        }
    }
}

#[derive(Debug, Clone, Default)]
struct PendingAdvancedHeader {
    decoration: Decoration,
    affix_kind: Option<String>,
    mod_name: Option<String>,
    tier: Option<u32>,
    mod_level: Option<u32>,
    tags: Vec<String>,
    header_group: Option<String>,
}

/// Parses both standard `Ctrl+C` and advanced `Ctrl+Alt+C` PoE 2 clipboard item descriptions.
/// Auto-detects the item's PoE 2 client language from Section 0 headers when possible and fails
/// closed on conflicting/invalid headers instead of falling back to English Normal.
pub fn parse_full_poe2_item(
    raw: &str,
    resolver: Option<&dyn ItemBaseResolver>,
) -> AppResult<ParsedPoe2Item> {
    let locale = match detect_clipboard_locale(raw, GameLanguageSetting::Auto) {
        LocaleDetectionResult::Resolved { locale, .. } => locale,
        LocaleDetectionResult::OverrideMismatch { message, .. }
        | LocaleDetectionResult::AmbiguousOrMixed { message } => {
            return Err(AppError::InvalidInput(message));
        }
        LocaleDetectionResult::NotAnItem => ClientLocale::En,
    };
    parse_full_poe2_item_with_locale(raw, resolver, locale)
}

/// Locale-aware parser for both plain `Ctrl+C` and advanced `Ctrl+Alt+C` PoE 2 clipboard copies.
/// Normalizes BOM and `\r\n` -> `\n` at entry and supports items with or without `Item Class:`.
pub fn parse_full_poe2_item_with_locale(
    raw: &str,
    resolver: Option<&dyn ItemBaseResolver>,
    locale: ClientLocale,
) -> AppResult<ParsedPoe2Item> {
    let profile = get_locale_profile(locale);
    let pack = &profile.clipboard;
    let dec_comma = pack.decimal_comma;

    let normalized = raw
        .trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "Clipboard text is empty. Hover an item in PoE 2 and copy it first.".to_string(),
        ));
    }

    let raw_sections = split_item_sections_preserving_blanks(trimmed);
    if raw_sections.is_empty() {
        return Err(AppError::InvalidInput(
            "Could not detect a Path of Exile 2 item in clipboard text.".to_string(),
        ));
    }

    let header: Vec<&str> = raw_sections[0]
        .iter()
        .map(|l| trim_unicode_spaces(l))
        .filter(|l| !l.is_empty())
        .collect();
    let mut item_class = String::new();
    let mut rarity = String::new();
    let mut seen_item_class = false;
    let mut seen_rarity = false;
    let mut header_names: Vec<&str> = Vec::new();

    for line in &header {
        if let Some((k, v)) = split_localized_kv(line) {
            if label_matches_any(k, &pack.item_class_labels) || k.eq_ignore_ascii_case("Item Class")
            {
                if seen_item_class && !item_class.eq_ignore_ascii_case(v) {
                    return Err(AppError::InvalidInput(
                        "Copied item contains duplicate conflicting Item Class headers."
                            .to_string(),
                    ));
                }
                seen_item_class = true;
                item_class = v.to_string();
                continue;
            }
            if label_matches_any(k, &pack.rarity_labels) || k.eq_ignore_ascii_case("Rarity") {
                let parsed_rarity = canonical_rarity_for_locale(locale, v)
                    .or_else(|| {
                        if locale == ClientLocale::En {
                            crate::clipboard::try_normalize_rarity(v)
                        } else {
                            None
                        }
                    })
                    .ok_or_else(|| {
                        AppError::InvalidInput(format!(
                            "Copied item has an unrecognized Rarity header ('{v}')."
                        ))
                    })?;
                if seen_rarity && !rarity.eq_ignore_ascii_case(parsed_rarity) {
                    return Err(AppError::InvalidInput(
                        "Copied item contains duplicate conflicting Rarity headers.".to_string(),
                    ));
                }
                seen_rarity = true;
                rarity = parsed_rarity.to_string();
                continue;
            }
        }
        header_names.push(line);
    }

    if rarity.is_empty() && item_class.is_empty() {
        return Err(AppError::InvalidInput(
            "Clipboard text does not appear to be a Path of Exile 2 item (missing Item Class / Rarity)."
                .to_string(),
        ));
    }

    if rarity.is_empty() {
        let low_cls = item_class.to_lowercase();
        rarity = if low_cls.contains("currency")
            || low_cls.contains("währung")
            || low_cls.contains("monétaire")
            || low_cls.contains("валюта")
            || low_cls.contains("화폐")
            || low_cls.contains("カレンシー")
            || low_cls.contains("通貨")
            || low_cls.contains("通货")
        {
            "Currency".to_string()
        } else if low_cls.contains("gem")
            || low_cls.contains("gemme")
            || low_cls.contains("камни")
            || low_cls.contains("젬")
            || low_cls.contains("ジェム")
            || low_cls.contains("寶石")
            || low_cls.contains("宝石")
        {
            "Gem".to_string()
        } else {
            "Normal".to_string()
        };
    }

    let single_header_line = header_names.len() == 1;
    let (name, mut base_type) = match header_names.as_slice() {
        [] => ("Unknown Item".to_string(), String::new()),
        [single] => {
            let s = (*single).trim().to_string();
            if rarity.eq_ignore_ascii_case("Magic") {
                let extracted = extract_magic_base_type_locale(&s, resolver, locale);
                (s, extracted)
            } else if rarity.eq_ignore_ascii_case("Normal") {
                let cleaned = extract_normal_base_type_locale(&s, resolver, pack);
                (s, cleaned)
            } else {
                (s.clone(), s)
            }
        }
        [first, second, ..] => ((*first).trim().to_string(), (*second).trim().to_string()),
    };

    // Resolve trade_category & missing item_class from live trade2/data/items or curated fallbacks
    let resolved_base = resolver
        .and_then(|r| r.resolve_base(&base_type))
        .or_else(|| {
            if rarity.eq_ignore_ascii_case("Magic") {
                resolver.and_then(|r| r.extract_magic_base(&name))
            } else {
                None
            }
        });

    if let Some(ref rb) = resolved_base {
        if rarity.eq_ignore_ascii_case("Magic") && !rb.base_type.is_empty() {
            base_type = rb.base_type.clone();
        }
        if item_class.is_empty() && !rb.item_class.is_empty() {
            item_class = rb.item_class.clone();
        }
    }

    let inferred_tc = infer_trade_category(&item_class, &rarity, &name, &base_type);
    let resolved_tc = resolved_base.as_ref().map(|rb| rb.trade_category.clone());
    let mut trade_category =
        pick_more_specific_trade_category(inferred_tc, resolved_tc, !item_class.trim().is_empty());

    if item_class.is_empty() {
        if let Some(ref tc) = trade_category {
            item_class = item_class_from_trade_category(tc).to_string();
        }
    }

    let ui_category = if rarity.eq_ignore_ascii_case("Unique") {
        "Uniques".to_string()
    } else if let Some(ref rb) = resolved_base {
        rb.ui_category.clone()
    } else {
        let inferred = infer_item_category(&item_class, &rarity, &name, &base_type);
        if inferred != "Other" {
            inferred
        } else if let Some(ref tc) = trade_category {
            ui_category_from_trade_category(tc).to_string()
        } else {
            inferred
        }
    };

    let mut item = ParsedPoe2Item {
        raw_text: trimmed.to_string(),
        item_class: item_class.clone(),
        trade_category: trade_category.clone(),
        rarity: rarity.clone(),
        name: name.clone(),
        base_type: base_type.clone(),
        category: ui_category,
        stack_size: 1,
        ..Default::default()
    };

    // Temporary accumulators for combat/defense/waystone math
    let mut phys_ranges: Vec<(f64, f64)> = Vec::new();
    let mut ele_ranges: Vec<(f64, f64)> = Vec::new();
    let mut chaos_ranges: Vec<(f64, f64)> = Vec::new();
    let mut aps: Option<f64> = None;
    let mut crit_chance: Option<f64> = None;
    let mut reload_time: Option<f64> = None;
    let mut defense = DefenseStats::default();
    let mut waystone = WaystoneStats::default();
    let mut explicit_waystone_label_seen = false;

    let mut seen_any_mechanical_section = false;
    let mut header_seq_counter: u32 = 0;

    let is_stackable_exchange_item = item.rarity.eq_ignore_ascii_case("Currency")
        || item.item_class.to_ascii_lowercase().contains("currency")
        || matches!(item.category.as_str(), "Verisium & Alloys" | "Forgemarks");

    for (sec_offset, raw_section) in raw_sections.iter().skip(1).enumerate() {
        let section_index = sec_offset + 1;
        // First strip bounded balanced multi-line `(...)` / `（...）` reminder blocks BEFORE testing
        // section classifications (skill, property, instruction, lore, or mods).
        let (cleaned_lines, stripped_candidates) =
            strip_balanced_reminders_from_section(raw_section, section_index, pack, &item.rarity);

        if cleaned_lines.is_empty() {
            // Standalone reminder section (e.g. immediately after skill or mod section) — skip cleanly
            // while retaining single-line parenthesized stat candidates for catalog check.
            for sc in stripped_candidates {
                item.pending_parenthesized_candidates.push(PendingParenthesizedCandidate {
                    section_index,
                    insert_before_mod_count: item.mods.len(),
                    group: "explicit".to_string(),
                    header_seq: header_seq_counter,
                    raw_line: sc,
                });
            }
            continue;
        }

        let section: Vec<&str> = cleaned_lines.iter().map(|l| l.text).collect();

        // 1. Requirements section (`Requirements:\nLevel: 64...` or `Requires: Level 70, 41 Str`)
        if is_requirements_header_line(section[0], pack) && section.len() > 1 {
            for req in section.iter().skip(1) {
                if item.requires_level.is_none() {
                    if let Some(lvl) = extract_requires_level_token(req, pack) {
                        item.requires_level = Some(lvl);
                    }
                }
                item.requirements.push((*req).to_string());
            }
            continue;
        }
        if section.len() == 1 {
            if let Some(rest) = strip_requires_inline_prefix(section[0], pack) {
                for part in rest.split([',', '、']) {
                    let clean = part.trim();
                    if !clean.is_empty() {
                        if item.requires_level.is_none() {
                            if let Some(lvl) = extract_requires_level_token(clean, pack) {
                                item.requires_level = Some(lvl);
                            }
                        }
                        item.requirements.push(clean.to_string());
                    }
                }
                continue;
            }
        }

        // 2. Pure status/footer section (handles single OR multi-line status/footer combinations
        //    such as Corrupted, Twice Corrupted, Mirrored, Sanctified, Fractured Item, Foil Unique,
        //    Unidentified, Unmodifiable, Cannot Use, Note:)
        if section.iter().all(|l| is_status_or_footer_line(l, pack)) {
            for &line in &section {
                consume_status_or_footer_line(line, pack, &mut item);
            }
            continue;
        }

        // 3. Untagged Grants Skill section (reminder blocks already stripped cleanly above;
        //    tagged lines like `Grants Skill: Purity of Lightning (fractured)` preserve their
        //    tagged group in Section 7 instead of being coerced into `skill`!)
        if section
            .iter()
            .all(|l| is_untagged_grants_skill_line(l, pack))
        {
            seen_any_mechanical_section = true;
            for &line in &section {
                push_granted_skill_line(line, section_index, header_seq_counter, dec_comma, &mut item);
            }
            continue;
        }

        // 4. Instructional description section on Currency / Gems / Waystones / Tablets
        if is_instructional_section(&section) {
            for line in &section { item.tooltip_state.instruction(line); }
            continue;
        }

        // 5. Property region (per-line recognition so one unknown label NEVER demotes the whole block!)
        let is_gem = item.rarity.eq_ignore_ascii_case("Gem");
        let known_prop_count = section
            .iter()
            .filter(|&&l| {
                is_property_line_locale(l, is_gem, pack)
                    || is_status_or_footer_line(l, pack)
                    || is_untagged_grants_skill_line(l, pack)
            })
            .count();
        let has_mod_syntax = section.iter().any(|&l| {
            parse_advanced_mod_header_locale(l, pack).is_some()
                || matches!(
                    strip_known_mod_tag_locale(l, pack).1,
                    Some("implicit" | "enchant" | "rune" | "fractured" | "desecrated" | "crafted")
                )
        });
        // A section belongs to the property region if:
        // - ALL lines are recognized property/status/skill lines, OR
        // - It appears in the property region (before mechanical mods) AND has no mod tags/headers
        //   AND either has at least one recognized property line OR every line is a `Key: Value`
        //   metadata line (not a colon-containing mechanic like `Bonded:`).
        let is_prop_block = !has_mod_syntax
            && (known_prop_count == section.len()
                || (!seen_any_mechanical_section
                    && (known_prop_count > 0
                        || section.iter().all(|&l| is_unknown_property_shaped_line(l)))));

        if is_prop_block {
            for &line in &section {
                if is_status_or_footer_line(line, pack) {
                    consume_status_or_footer_line(line, pack, &mut item);
                    continue;
                }
                if is_untagged_grants_skill_line(line, pack) {
                    seen_any_mechanical_section = true;
                    push_granted_skill_line(
                        line,
                        section_index,
                        header_seq_counter,
                        dec_comma,
                        &mut item,
                    );
                    continue;
                }
                if is_instructional_line(line) {
                    item.tooltip_state.instruction(line);
                    continue;
                }
                if parse_property_line_into_item(
                    line,
                    pack,
                    dec_comma,
                    &mut item,
                    &mut phys_ranges,
                    &mut ele_ranges,
                    &mut chaos_ranges,
                    &mut aps,
                    &mut crit_chance,
                    &mut reload_time,
                    &mut defense,
                    &mut waystone,
                    &mut explicit_waystone_label_seen,
                ) {
                    continue;
                }
                // Unknown property-shaped line inside the property region stays display-only
                // (never demotes sibling properties or leaks into mods!).
                if is_unknown_property_shaped_line(line)
                    || (is_gem && looks_like_gem_tag_line(line))
                {
                    item.properties.push(line.to_string());
                } else {
                    // Genuine non-property mechanic sitting beside a property line — preserve as mod
                    seen_any_mechanical_section = true;
                    item.mods.push(build_parsed_mod_from_line(
                        line,
                        "explicit",
                        None,
                        section_index,
                        header_seq_counter,
                        false,
                        pack,
                        dec_comma,
                        &mut waystone,
                    ));
                }
            }
            continue;
        }

        // 5B. Currency / Socketable / Omen / Verisium Alloy / Forgemark descriptive prose blocks
        if is_stackable_exchange_item {
            let has_explicit_mod_tag = section.iter().any(|l| {
                let (pre, _) = strip_unscalable_suffix_locale(l, pack);
                matches!(
                    strip_known_mod_tag_locale(&pre, pack).1,
                    Some("implicit" | "enchant" | "rune" | "fractured" | "desecrated" | "crafted")
                )
            });
            if !has_explicit_mod_tag {
                for line in section {
                    item.flavour_text.push((*line).to_string());
                }
                continue;
            }
        }

        // 6. Conservative Unique flavour/lore check (after ANY mechanical section — implicit,
        //    enchant, rune, skill, or explicit). Stores tentative lines so `StatMatcher` can
        //    still restore them if any line/join actually matches a real official stat template!
        let has_adv_or_tag_in_sec = section.iter().any(|&l| {
            parse_advanced_mod_header_locale(l, pack).is_some()
                || strip_known_mod_tag_locale(l, pack).1.is_some()
        });
        if item.rarity.eq_ignore_ascii_case("Unique")
            && seen_any_mechanical_section
            && !has_adv_or_tag_in_sec
            && section_is_positive_unique_flavour(&section)
        {
            for &line in &section {
                item.flavour_text.push(line.to_string());
                item.tentative_flavour_mods.push(build_parsed_mod_from_line(
                    line,
                    "explicit",
                    None,
                    section_index,
                    header_seq_counter,
                    false,
                    pack,
                    dec_comma,
                    &mut waystone,
                ));
            }
            continue;
        }

        // 7. Modifier section (supports both Ctrl+C and Ctrl+Alt+C advanced header blocks)
        let section_propagated_group = detect_dedicated_section_group_locale(&section, pack);
        let mut pending_header: Option<PendingAdvancedHeader> = None;
        let mut section_had_any_mod = false;

        for sc in stripped_candidates {
            item.pending_parenthesized_candidates.push(PendingParenthesizedCandidate {
                section_index,
                insert_before_mod_count: item.mods.len(),
                group: section_propagated_group
                    .unwrap_or("explicit")
                    .to_string(),
                header_seq: header_seq_counter,
                raw_line: sc,
            });
        }

        for cl in &cleaned_lines {
            let line = cl.text;
            if let Some(adv) = parse_advanced_mod_header_locale(line, pack) {
                header_seq_counter = header_seq_counter.wrapping_add(1);
                pending_header = Some(adv);
                continue;
            }
            if is_status_or_footer_line(line, pack) {
                consume_status_or_footer_line(line, pack, &mut item);
                continue;
            }
            if is_instructional_line(line) {
                item.tooltip_state.instruction(line);
                continue;
            }
            if is_grants_skill_line(line, pack) {
                let (pre_unsc, _) = strip_unscalable_suffix_locale(line, pack);
                let (clean_skill, explicit_tag, _) = strip_known_mod_tag_locale(&pre_unsc, pack);
                if explicit_tag.is_some() {
                    if !item.granted_skills.iter().any(|s| s == &clean_skill) {
                        item.granted_skills.push(clean_skill);
                    }
                    item.mods.push(build_parsed_mod_from_line(
                        line,
                        section_propagated_group.unwrap_or("explicit"),
                        pending_header.as_ref(),
                        section_index,
                        header_seq_counter,
                        cl.had_reminder_before,
                        pack,
                        dec_comma,
                        &mut waystone,
                    ));
                    section_had_any_mod = true;
                    continue;
                }
                seen_any_mechanical_section = true;
                push_granted_skill_line(
                    line,
                    section_index,
                    header_seq_counter,
                    dec_comma,
                    &mut item,
                );
                continue;
            }
            // Veiled Desecrated Prefix / Suffix placeholders are item state, NEVER real rolls.
            if is_veiled_placeholder_line(line, pack) {
                item.tooltip_state.unrevealed = true;
                item.tooltip_state.veiled_lines.push(line.to_owned());
                item.tooltip_state.desecrated = true;
                item.properties.push(line.to_string());
                continue;
            }

            let parsed_mod = build_parsed_mod_from_line(
                line,
                section_propagated_group.unwrap_or("explicit"),
                pending_header.as_ref(),
                section_index,
                header_seq_counter,
                cl.had_reminder_before,
                pack,
                dec_comma,
                &mut waystone,
            );
            section_had_any_mod = true;
            item.mods.push(parsed_mod);
        }

        if section_had_any_mod {
            seen_any_mechanical_section = true;
        }
    }

    item.had_mechanical_section = seen_any_mechanical_section;

    // Normalize unidentified items before combat/defense/rich metadata finalization
    if item.unidentified {
        if single_header_line {
            let raw_hdr = header_names[0].trim();
            if !is_waystone_text(raw_hdr, &item.item_class, trade_category.as_deref()) {
                let (clean_base, hdr_tier) = strip_trailing_item_tier(raw_hdr);
                if let Some(t) = hdr_tier {
                    if item.unidentified_tier.is_none() {
                        item.unidentified_tier = Some(t);
                    }
                }
                let final_base = if item.rarity.eq_ignore_ascii_case("Normal") {
                    extract_normal_base_type_locale(clean_base, resolver, pack)
                } else {
                    clean_base.to_string()
                };
                item.base_type = final_base;

                if let Some(rb) = resolver.and_then(|r| r.resolve_base(&item.base_type)) {
                    if item.item_class.is_empty() && !rb.item_class.is_empty() {
                        item.item_class = rb.item_class.clone();
                    }
                    let inferred = infer_trade_category(
                        &item.item_class,
                        &item.rarity,
                        &item.name,
                        &item.base_type,
                    );
                    trade_category = pick_more_specific_trade_category(
                        inferred,
                        Some(rb.trade_category.clone()),
                        !item.item_class.trim().is_empty(),
                    );
                    item.trade_category = trade_category.clone();
                    if !item.rarity.eq_ignore_ascii_case("Unique") {
                        item.category = rb.ui_category.clone();
                    }
                } else if trade_category.is_none() {
                    trade_category = infer_trade_category(
                        &item.item_class,
                        &item.rarity,
                        &item.name,
                        &item.base_type,
                    );
                    item.trade_category = trade_category.clone();
                }
            }
            if item.rarity.eq_ignore_ascii_case("Unique") {
                item.name.clear();
            }
        } else if !is_waystone_text(&item.base_type, &item.item_class, trade_category.as_deref()) {
            let (clean_base, hdr_tier) = strip_trailing_item_tier(&item.base_type);
            if let Some(t) = hdr_tier {
                if item.unidentified_tier.is_none() {
                    item.unidentified_tier = Some(t);
                }
                item.base_type = clean_base.to_string();
            }
        }
    }

    // Finalize weapon combat math (with PoE 2 multiplicative Q20 Physical DPS projection on
    // uncorrupted, non-mirrored martial weapons with quality < 20%)
    let has_weapon_damage =
        !phys_ranges.is_empty() || !ele_ranges.is_empty() || !chaos_ranges.is_empty();
    if has_weapon_damage || aps.is_some() {
        let effective_aps = aps.unwrap_or(1.0);
        let avg_phys: f64 = phys_ranges.iter().map(|(a, b)| (a + b) * 0.5).sum();
        let avg_ele: f64 = ele_ranges.iter().map(|(a, b)| (a + b) * 0.5).sum();
        let avg_chaos: f64 = chaos_ranges.iter().map(|(a, b)| (a + b) * 0.5).sum();

        let pdps = round2(avg_phys * effective_aps);
        let edps = round2(avg_ele * effective_aps);
        let cdps = round2(avg_chaos * effective_aps);
        let total = round2(pdps + edps + cdps);

        let cur_q = item.quality.unwrap_or(0).max(0);
        let (physical_dps_q20, total_dps_q20, q20_applied) =
            if is_weapon_q20_eligible(&item, pdps) {
                let p20 = project_weapon_pdps_q20(pdps, cur_q);
                let t20 = round2(p20 + edps + cdps);
                (Some(p20), Some(t20), true)
            } else {
                (None, None, false)
            };

        item.weapon_stats = Some(WeaponCombatStats {
            physical_dps: pdps,
            elemental_dps: edps,
            chaos_dps: cdps,
            total_dps: total,
            attacks_per_second: round2(effective_aps),
            crit_chance: crit_chance.map(round2),
            reload_time: reload_time.map(round2),
            physical_dps_q20,
            total_dps_q20,
            q20_applied,
        });
    }

    // Finalize defense stats
    if defense.armour.is_some()
        || defense.evasion.is_some()
        || defense.energy_shield.is_some()
        || defense.runic_ward.is_some()
        || defense.block_chance.is_some()
        || defense.spirit.is_some()
    {
        if is_armour_q20_eligible(&item, &defense) {
            let cur_q = item.quality.unwrap_or(0).max(0);
            defense.armour_q20 = defense
                .armour
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.evasion_q20 = defense
                .evasion
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.energy_shield_q20 = defense
                .energy_shield
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.runic_ward_q20 = defense
                .runic_ward
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.q20_applied = defense.armour_q20.is_some()
                || defense.evasion_q20.is_some()
                || defense.energy_shield_q20.is_some()
                || defense.runic_ward_q20.is_some();
        }
        item.defense_stats = Some(defense);
    }

    // Derive PoE 2 1.0 Waystone tier ONLY for confirmed Waystones (never Tablets, never from ilvl):
    // 1. Explicit `Waystone Tier:` (already populated; skip if ambiguous)
    // 2. Localized tier in base type (`Waystone (Tier 15)`, `Wegstein (Stufe 15)`, etc.)
    // 3. Confirmed Waystone `monster_level` / `area_level` strictly inside `65..=80` (`level - 64`)
    //    — NEVER clamp out-of-range future levels to a guessed tier!
    let is_tablet_item = is_tablet_text(&item.base_type, &item.item_class, trade_category.as_deref());
    let is_waystone_item = !is_tablet_item
        && (explicit_waystone_label_seen
            || is_waystone_text(&item.base_type, &item.item_class, trade_category.as_deref()));
    if is_waystone_item
        && waystone.tier.is_none()
        && !waystone.ambiguous_fields.iter().any(|f| f == "tier")
    {
        if let (_, Some(t)) = strip_trailing_item_tier(&item.base_type) {
            waystone.tier = Some(t);
        } else if let Some(alvl) = waystone.monster_level.or_else(|| {
            item.area_level.filter(|&v| v > 0).map(|v| v as u32)
        }) {
            if (65..=80).contains(&alvl) {
                waystone.tier = Some(alvl - 64);
            }
        }
    }

    // Synchronize `item.area_level` with `waystone.monster_level` when present
    if let Some(mlvl) = waystone.monster_level {
        if item.area_level.is_none() {
            item.area_level = Some(mlvl as i32);
        }
    }

    // Promote coarse `map` or unset category to `map.waystone` for confirmed localized Waystones
    // (e.g. German `Wegsteine` / `Wegstein (Stufe 15)`), NEVER promoting Tablets.
    if is_waystone_item && matches!(trade_category.as_deref(), None | Some("map")) {
        trade_category = Some("map.waystone".to_string());
        item.trade_category = trade_category.clone();
        if item.item_class.is_empty() {
            item.item_class = "Waystones".to_string();
        }
        item.category = "Waystones".to_string();
    }

    // Finalize waystone/tablet stats (`has_any()` covers ALL 13 fields + ambiguity flags!)
    if waystone.has_any() {
        item.waystone_stats = Some(waystone);
    }

    // Re-assign sequential keys `m0..mN`
    for (idx, m) in item.mods.iter_mut().enumerate() {
        m.key = format!("m{idx}");
    }

    // Compute deduplicated socketed/bonded rune counts vs total augmentable sockets
    let (socketed_runes, bonded_runes) = estimate_socketed_rune_counts(item.sockets, &item.mods);
    item.socketed_rune_count = socketed_runes;
    item.bonded_rune_count = bonded_runes;
    item.open_augment_sockets = item
        .sockets
        .map(|total| total.saturating_sub(socketed_runes));

    // Build embedded `RichItemMetadata` for PoEItemTooltip & Slice 2B compatibility
    item.rebuild_rich_metadata();

    Ok(item)
}

fn project_armour_q20(current_val: f64, current_quality: i32) -> f64 {
    let q = current_quality.max(0) as f64;
    (current_val * (1.20 / (1.0 + q / 100.0))).round()
}

fn project_weapon_pdps_q20(current_pdps: f64, current_quality: i32) -> f64 {
    let q = current_quality.max(0) as f64;
    round2(current_pdps * (1.20 / (1.0 + q / 100.0)))
}

fn is_armour_q20_eligible(item: &ParsedPoe2Item, defense: &DefenseStats) -> bool {
    if item.corrupted || item.twice_corrupted || item.mirrored || item.unidentified {
        return false;
    }
    if item.quality.unwrap_or(0) >= 20 {
        return false;
    }
    let has_scalable_defense = defense.armour.is_some_and(|v| v > 0.0)
        || defense.evasion.is_some_and(|v| v > 0.0)
        || defense.energy_shield.is_some_and(|v| v > 0.0)
        || defense.runic_ward.is_some_and(|v| v > 0.0);
    if !has_scalable_defense {
        return false;
    }
    let tc = item
        .trade_category
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if tc == "armour.quiver" {
        return false;
    }
    if matches!(
        tc.as_str(),
        "armour.chest"
            | "armour.helmet"
            | "armour.gloves"
            | "armour.boots"
            | "armour.shield"
            | "armour.buckler"
            | "armour.focus"
    ) {
        return true;
    }
    let cls = item.item_class.to_ascii_lowercase();
    !cls.contains("quiver")
        && (cls.contains("body armour")
            || cls.contains("helmet")
            || cls.contains("glove")
            || cls.contains("boot")
            || cls.contains("shield")
            || cls.contains("buckler")
            || cls.contains("focus")
            || cls.contains("foci"))
}

fn is_weapon_q20_eligible(item: &ParsedPoe2Item, pdps: f64) -> bool {
    if item.corrupted || item.twice_corrupted || item.mirrored || item.unidentified {
        return false;
    }
    if item.quality.unwrap_or(0) >= 20 || pdps <= 0.0 {
        return false;
    }
    let tc = item
        .trade_category
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(tc.as_str(), "weapon.wand" | "weapon.staff" | "weapon.sceptre") {
        return false;
    }
    let cls = item.item_class.to_ascii_lowercase();
    if cls.contains("wand")
        || cls.contains("sceptre")
        || (cls.contains("staves") && !cls.contains("quarter"))
    {
        return false;
    }
    tc.starts_with("weapon") || pdps > 0.0
}

fn build_rich_metadata(item: &ParsedPoe2Item) -> RichItemMetadata {
    let mut enchant_mods = Vec::new();
    let mut rune_mods = Vec::new();
    let mut implicit_mods = Vec::new();
    let mut fractured_mods = Vec::new();
    let mut explicit_mods = Vec::new();
    let mut crafted_mods = Vec::new();
    let mut desecrated_mods = Vec::new();

    for m in &item.mods {
        match m.group.as_str() {
            "enchant" => enchant_mods.push(m.text.clone()),
            "rune" => rune_mods.push(m.text.clone()),
            "implicit" => implicit_mods.push(m.text.clone()),
            "fractured" => fractured_mods.push(m.text.clone()),
            "crafted" => crafted_mods.push(m.text.clone()),
            "desecrated" => desecrated_mods.push(m.text.clone()),
            "skill" => {} // Already included in properties
            _ => explicit_mods.push(m.text.clone()),
        }
    }

    let mut props = item.properties.clone();
    if item.twice_corrupted && !props.iter().any(|p| p.eq_ignore_ascii_case("Twice Corrupted")) {
        props.push("Twice Corrupted".to_string());
    }

    RichItemMetadata {
        tooltip_state: Some(item.tooltip_state.clone()),
        item_class: item.item_class.clone(),
        rarity: item.rarity.clone(),
        name: item.name.clone(),
        base_type: item.base_type.clone(),
        category: item.category.clone(),
        stack_size: item.stack_size,
        max_stack_size: item.max_stack_size,
        item_level: item.item_level,
        quality: item.quality,
        corrupted: item.corrupted,
        properties: props,
        requirements: item.requirements.clone(),
        enchant_mods,
        rune_mods,
        implicit_mods,
        fractured_mods,
        explicit_mods,
        crafted_mods,
        desecrated_mods,
        flavour_text: item.flavour_text.clone(),
        note: item.note.clone(),
    }
}

#[derive(Debug, Clone, Copy)]
struct CleanedSectionLine<'a> {
    text: &'a str,
    had_reminder_before: bool,
}

fn split_item_sections_preserving_blanks(trimmed: &str) -> Vec<Vec<&str>> {
    let mut sections: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();

    for raw_line in trimmed.lines() {
        let line = trim_unicode_spaces(raw_line);
        if line.len() >= 4 && line.bytes().all(|b| b == b'-') {
            if current.iter().any(|l| !l.is_empty()) {
                sections.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
            continue;
        }
        current.push(line);
    }
    if current.iter().any(|l| !l.is_empty()) {
        sections.push(current);
    }
    sections
}

fn line_starts_with_signed_number(line: &str) -> bool {
    let mut chars = line.trim_start().chars();
    match (chars.next(), chars.next()) {
        (Some('+' | '-' | '−' | '–' | '＋' | '－'), Some(d)) => {
            d.is_ascii_digit() || ('０'..='９').contains(&d)
        }
        _ => false,
    }
}

fn line_contains_inline_roll_range(line: &str) -> bool {
    !strip_inline_roll_ranges(line).1.is_empty()
}

/// Scans a section (preserving internal blank lines) and strips bounded, balanced multi-line
/// `(...)` and `（...）` reminder/explanation blocks BEFORE any section-level classification.
/// Enforces max 32 lines / 8 KiB, handles nested parens, blank lines inside blocks, adjacent
/// blocks, short/numeric blocks, and rolls back cleanly on any barrier or unclosed paren.
fn strip_balanced_reminders_from_section<'a>(
    raw_lines: &[&'a str],
    section_index: usize,
    pack: &ClipboardLocalePack,
    rarity: &str,
) -> (Vec<CleanedSectionLine<'a>>, Vec<String>) {
    let is_gem = rarity.eq_ignore_ascii_case("Gem");
    let mut out: Vec<CleanedSectionLine<'a>> = Vec::new();
    let mut single_line_candidates: Vec<String> = Vec::new();
    let mut pending_reminder_boundary = false;
    let mut i = 0usize;

    while i < raw_lines.len() {
        let line = raw_lines[i];
        if line.is_empty() {
            i += 1;
            continue;
        }

        let starts_paren = line.starts_with('(') || line.starts_with('（');
        if starts_paren && section_index >= 1 {
            if let Some((end_idx, is_single_line)) = try_scan_balanced_reminder(
                raw_lines,
                i,
                pack,
                is_gem,
            ) {
                if is_single_line && line.len() <= 256 {
                    single_line_candidates.push(line.to_string());
                }
                pending_reminder_boundary = true;
                i = end_idx + 1;
                continue;
            }
        }

        out.push(CleanedSectionLine {
            text: line,
            had_reminder_before: pending_reminder_boundary,
        });
        pending_reminder_boundary = false;
        i += 1;
    }

    (out, single_line_candidates)
}

fn try_scan_balanced_reminder(
    raw_lines: &[&str],
    start: usize,
    pack: &ClipboardLocalePack,
    is_gem: bool,
) -> Option<(usize, bool)> {
    let first = raw_lines[start];
    if !(first.starts_with('(') || first.starts_with('（')) {
        return None;
    }
    // Never eat a standalone known tag like `(implicit)` or `(augmented)`
    if strip_known_mod_tag_locale(first, pack).1.is_some() {
        return None;
    }
    if pack
        .augmented_tokens
        .iter()
        .any(|t| t.eq_ignore_ascii_case(first))
    {
        return None;
    }

    let mut depth: i32 = 0;
    let mut total_bytes: usize = 0;
    let mut non_empty_lines: usize = 0;

    for offset in 0..MAX_REMINDER_LINES {
        let idx = start + offset;
        if idx >= raw_lines.len() {
            return None; // Unclosed at end of section -> roll back!
        }
        let line = raw_lines[idx];
        total_bytes += line.len() + 1;
        if total_bytes > MAX_REMINDER_BYTES {
            return None; // Over byte cap -> roll back!
        }

        if line.is_empty() {
            continue;
        }
        non_empty_lines += 1;

        // Barrier check on continuation lines (offset > 0): never swallow headers, status,
        // properties, skills, tagged mods, signed roll lines, or inline roll ranges!
        if offset > 0
            && ((line.len() >= 4 && line.bytes().all(|b| b == b'-'))
                || parse_advanced_mod_header_locale(line, pack).is_some()
                || is_status_or_footer_line(line, pack)
                || is_requirements_header_line(line, pack)
                || strip_requires_inline_prefix(line, pack).is_some()
                || is_grants_skill_line(line, pack)
                || is_property_line_locale(line, is_gem, pack)
                || strip_known_mod_tag_locale(line, pack).1.is_some()
                || line_starts_with_signed_number(line)
                || line_contains_inline_roll_range(line))
        {
            return None;
        }

        let mut closed_at_zero = false;
        let mut trailing_non_ws_after_zero = false;
        for ch in line.chars() {
            if closed_at_zero {
                if !ch.is_whitespace() {
                    trailing_non_ws_after_zero = true;
                    break;
                }
                continue;
            }
            match ch {
                '(' | '（' => depth += 1,
                ')' | '）' => {
                    depth -= 1;
                    if depth < 0 {
                        return None;
                    }
                    if depth == 0 {
                        closed_at_zero = true;
                    }
                }
                _ => {}
            }
        }

        if trailing_non_ws_after_zero {
            // E.g. `(15-25)% increased Damage` or `(Short) followed by mechanical text`
            return None;
        }
        if closed_at_zero && depth == 0 {
            return Some((idx, offset == 0 && non_empty_lines == 1));
        }
    }

    None
}

fn record_waystone_u32(
    slot: &mut Option<u32>,
    ambiguous: &mut Vec<String>,
    field_key: &str,
    val: u32,
) {
    if ambiguous.iter().any(|k| k == field_key) {
        *slot = None;
        return;
    }
    match *slot {
        None => *slot = Some(val),
        Some(prev) if prev == val => {}
        Some(_) => {
            *slot = None;
            ambiguous.push(field_key.to_string());
        }
    }
}

fn record_waystone_f64(
    slot: &mut Option<f64>,
    ambiguous: &mut Vec<String>,
    field_key: &str,
    val: f64,
) {
    if !val.is_finite() {
        return;
    }
    if ambiguous.iter().any(|k| k == field_key) {
        *slot = None;
        return;
    }
    match *slot {
        None => *slot = Some(val),
        Some(prev) if (prev - val).abs() < 1e-6 => {}
        Some(_) => {
            *slot = None;
            ambiguous.push(field_key.to_string());
        }
    }
}

fn is_tablet_text(base_or_hdr: &str, item_class: &str, trade_category: Option<&str>) -> bool {
    if trade_category == Some("map.tablet") {
        return true;
    }
    let combined = format!("{} {}", item_class, base_or_hdr).to_lowercase();
    combined.contains("tablet")
        || combined.contains("tafel")
        || combined.contains("tablette")
        || combined.contains("tablilla")
        || combined.contains("tabuleta")
        || combined.contains("скрижаль")
        || combined.contains("石板")
        || combined.contains("석판")
        || combined.contains("タブレット")
        || combined.contains("แท็บเล็ต")
}

/// Returns true when a modifier represents a Precursor Tablet remaining-uses count
/// (e.g. `10 uses remaining`, `Adds a Kalguuran Expedition to a Map\n10 uses remaining`,
/// `implicit.stat_1714888636`, or localized tablet remaining-uses implicit).
/// Discrete tablet usage counts must never be relaxed downward by Broad search tolerance.
pub fn is_tablet_usage_mod(item: &ParsedPoe2Item, m: &ParsedItemMod) -> bool {
    let low = m.text.to_lowercase();
    if low.contains("uses remaining")
        || low.contains("use remaining")
        || low.contains("remaining uses")
        || low.contains("remaining use")
    {
        return true;
    }
    if !is_tablet_text(&item.base_type, &item.item_class, item.trade_category.as_deref()) {
        return false;
    }
    if m.group == "implicit" {
        if m.stat_id
            .as_deref()
            .is_some_and(|id| id.ends_with(".stat_1714888636"))
        {
            return true;
        }
        if let (Some(rem), Some(val)) = (
            item.waystone_stats.as_ref().and_then(|w| w.remaining_uses),
            m.primary_value,
        ) {
            if (val - f64::from(rem)).abs() < 1e-6 {
                return true;
            }
        }
        if low.contains("nutzungen")
            || low.contains("残り使用")
            || low.contains("남은 사용")
            || low.contains("utilisations restantes")
            || low.contains("usos restantes")
            || low.contains("осталось использований")
            || low.contains("剩餘使用次數")
            || low.contains("剩余使用次数")
            || low.contains("kalan kullanım")
            || low.contains("เหลือการใช้งาน")
        {
            return true;
        }
    }
    false
}

fn is_waystone_text(base_or_hdr: &str, item_class: &str, trade_category: Option<&str>) -> bool {
    if is_tablet_text(base_or_hdr, item_class, trade_category) {
        return false;
    }
    if trade_category == Some("map.waystone") {
        return true;
    }
    let combined = format!("{} {}", item_class, base_or_hdr).to_lowercase();
    combined.contains("waystone")
        || combined.contains("wegstein")
        || combined.contains("pierre de téléportation")
        || combined.contains("piedra guía")
        || combined.contains("pedra de guia")
        || combined.contains("путевой камень")
        || combined.contains("путевые камни")
        || combined.contains("ウェイストーン")
        || combined.contains("ศิลาวิถี")
        || combined.contains("경로석")
        || combined.contains("換界石")
        || combined.contains("引路石")
        || combined.contains("yoltaş")
}

fn is_requirements_header_line(line: &str, pack: &ClipboardLocalePack) -> bool {
    let trimmed = trim_unicode_spaces(line);
    if let Some((k, v)) = split_localized_kv(trimmed) {
        v.is_empty()
            && (label_matches_any(k, &pack.requirements_headers)
                || k.eq_ignore_ascii_case("Requirements"))
    } else {
        false
    }
}

fn strip_requires_inline_prefix<'a>(line: &'a str, pack: &ClipboardLocalePack) -> Option<&'a str> {
    let (k, v) = split_localized_kv(line)?;
    if v.is_empty() {
        return None;
    }
    if label_matches_any(k, &pack.requires_labels) || k.eq_ignore_ascii_case("Requires") {
        Some(v)
    } else {
        None
    }
}

fn is_grants_skill_line(line: &str, pack: &ClipboardLocalePack) -> bool {
    if let Some((k, v)) = split_localized_kv(line) {
        !v.is_empty()
            && (label_matches_any(k, &pack.grants_skill_labels)
                || k.eq_ignore_ascii_case("Grants Skill"))
    } else {
        false
    }
}

fn is_untagged_grants_skill_line(line: &str, pack: &ClipboardLocalePack) -> bool {
    if !is_grants_skill_line(line, pack) {
        return false;
    }
    let (pre_unsc, _) = strip_unscalable_suffix_locale(line, pack);
    strip_known_mod_tag_locale(&pre_unsc, pack).1.is_none()
}

fn push_granted_skill_line(
    line: &str,
    section_index: usize,
    header_seq: u32,
    decimal_comma: bool,
    item: &mut ParsedPoe2Item,
) {
    if !item.granted_skills.iter().any(|s| s == line) {
        item.granted_skills.push(line.to_string());
    }
    if !item.properties.iter().any(|p| p == line) {
        item.properties.push(line.to_string());
    }
    let vals = extract_numbers_locale(line, decimal_comma);
    item.mods.push(ParsedItemMod {
        key: format!("m{}", item.mods.len()),
        text: line.to_string(),
        raw_text: line.to_string(),
        group: "skill".to_string(),
        values: vals.clone(),
        primary_value: vals.first().copied(),
        section_index,
        header_seq,
        ..Default::default()
    });
}

fn special_status(text: &str, pack: &ClipboardLocalePack) -> bool {
    label_matches_any(text, &pack.cultivated_labels)
        || label_matches_any(text, &pack.mutated_labels)
        || label_matches_any(text, &pack.vaal_unique_labels)
}

fn is_status_or_footer_line(line: &str, pack: &ClipboardLocalePack) -> bool {
    let trimmed = trim_unicode_spaces(line);
    if trimmed.is_empty() {
        return false;
    }
    if special_status(trimmed, pack)
        || label_matches_any(trimmed, &pack.corrupted_labels)
        || trimmed.eq_ignore_ascii_case("Corrupted")
        || label_matches_any(trimmed, &pack.twice_corrupted_labels)
        || trimmed.eq_ignore_ascii_case("Twice Corrupted")
        || label_matches_any(trimmed, &pack.mirrored_labels)
        || trimmed.eq_ignore_ascii_case("Mirrored")
        || label_matches_any(trimmed, &pack.sanctified_labels)
        || trimmed.eq_ignore_ascii_case("Sanctified")
        || label_matches_any(trimmed, &pack.fractured_item_labels)
        || trimmed.eq_ignore_ascii_case("Fractured Item")
        || label_matches_any(trimmed, &pack.foil_unique_labels)
        || trimmed.eq_ignore_ascii_case("Foil Unique")
        || label_matches_any(trimmed, &pack.unmodifiable_labels)
        || trimmed.eq_ignore_ascii_case("Unmodifiable")
        || parse_unidentified_line_locale(trimmed, pack).is_some()
    {
        return true;
    }
    if !pack.cannot_use_prefix.is_empty()
        && trimmed
            .to_lowercase()
            .starts_with(&pack.cannot_use_prefix.to_lowercase())
    {
        return true;
    }
    if trimmed
        .to_ascii_lowercase()
        .starts_with("you cannot use this item")
    {
        return true;
    }
    if let Some((k, _)) = split_localized_kv(trimmed) {
        if label_matches_any(k, &pack.note_labels) || k.eq_ignore_ascii_case("Note") {
            return true;
        }
    }
    false
}

fn consume_status_or_footer_line(
    line: &str,
    pack: &ClipboardLocalePack,
    item: &mut ParsedPoe2Item,
) {
    let trimmed = trim_unicode_spaces(line);
    let state = &mut item.tooltip_state;
    state.foil |= label_matches_any(trimmed, &pack.foil_unique_labels) || trimmed.eq_ignore_ascii_case("Foil Unique");
    state.fractured |= label_matches_any(trimmed, &pack.fractured_item_labels) || trimmed.eq_ignore_ascii_case("Fractured Item");
    state.sanctified |= label_matches_any(trimmed, &pack.sanctified_labels) || trimmed.eq_ignore_ascii_case("Sanctified");
    if special_status(trimmed, pack) {
        state.mutated |= label_matches_any(trimmed, &pack.mutated_labels);
        if item.rarity == "Unique" {
            state.cultivated |= label_matches_any(trimmed, &pack.cultivated_labels);
            state.vaal_unique |= label_matches_any(trimmed, &pack.vaal_unique_labels);
        }
        return;
    }
    if label_matches_any(trimmed, &pack.twice_corrupted_labels)
        || trimmed.eq_ignore_ascii_case("Twice Corrupted")
    {
        item.corrupted = true;
        item.twice_corrupted = true;
        return;
    }
    if label_matches_any(trimmed, &pack.corrupted_labels)
        || trimmed.eq_ignore_ascii_case("Corrupted")
    {
        item.corrupted = true;
        return;
    }
    if let Some(tier_opt) = parse_unidentified_line_locale(trimmed, pack) {
        item.unidentified = true;
        if let Some(t) = tier_opt {
            item.unidentified_tier = Some(t);
        }
        if !item.properties.iter().any(|p| p.eq_ignore_ascii_case(trimmed)) {
            item.properties.push(trimmed.to_string());
        }
        return;
    }
    if label_matches_any(trimmed, &pack.mirrored_labels) || trimmed.eq_ignore_ascii_case("Mirrored")
    {
        item.mirrored = true;
        if !item.properties.iter().any(|p| p == trimmed) {
            item.properties.push(trimmed.to_string());
        }
        return;
    }
    if label_matches_any(trimmed, &pack.fractured_item_labels)
        || trimmed.eq_ignore_ascii_case("Fractured Item")
        || label_matches_any(trimmed, &pack.sanctified_labels)
        || trimmed.eq_ignore_ascii_case("Sanctified")
        || label_matches_any(trimmed, &pack.foil_unique_labels)
        || trimmed.eq_ignore_ascii_case("Foil Unique")
        || label_matches_any(trimmed, &pack.unmodifiable_labels)
        || trimmed.eq_ignore_ascii_case("Unmodifiable")
    {
        if !item.properties.iter().any(|p| p == trimmed) {
            item.properties.push(trimmed.to_string());
        }
        return;
    }
    if let Some((k, v)) = split_localized_kv(trimmed) {
        if label_matches_any(k, &pack.note_labels) || k.eq_ignore_ascii_case("Note") {
            item.note = Some(v.to_string());
        }
    }
}

fn is_veiled_placeholder_line(line: &str, pack: &ClipboardLocalePack) -> bool {
    let trimmed = trim_unicode_spaces(line);
    label_matches_any(trimmed, &pack.veiled_prefix_labels)
        || label_matches_any(trimmed, &pack.veiled_suffix_labels)
        || trimmed.eq_ignore_ascii_case("Desecrated Prefix")
        || trimmed.eq_ignore_ascii_case("Desecrated Suffix")
}

fn is_unknown_property_shaped_line(line: &str) -> bool {
    let Some((k, v)) = split_localized_kv(line) else {
        return false;
    };
    if v.is_empty() || k.chars().count() > 48 {
        return false;
    }
    let low_k = k.to_lowercase();
    let low_v = v.to_lowercase();
    // Protect colon-containing mechanics such as `Bonded: ...`, `Left/Right ring slot: ...`,
    // trigger/conditional intros, or any clause whose value looks like a mechanical modifier sentence.
    !(low_k == "bonded"
        || low_k.contains("ring slot")
        || low_k.contains("weapon set")
        || low_k.contains("socketed")
        || low_k.contains("equipped")
        || low_k.starts_with("triggers ")
        || low_k.starts_with("when ")
        || low_k.starts_with("while ")
        || low_k.starts_with("if ")
        || low_k.contains("skills ")
        || low_k.contains("attacks ")
        || low_k.contains("spells ")
        || low_k.contains("hits ")
        || low_v.contains("projectiles ")
        || low_v.contains("cannot ")
        || low_v.contains("for 20 seconds")
        || (line.contains('(')
            && (line.to_ascii_lowercase().ends_with("(implicit)")
                || line.to_ascii_lowercase().ends_with("(enchant)")
                || line.to_ascii_lowercase().ends_with("(rune)")
                || line.to_ascii_lowercase().ends_with("(fractured)")
                || line.to_ascii_lowercase().ends_with("(desecrated)")
                || line.to_ascii_lowercase().ends_with("(crafted)"))))
}

#[allow(clippy::too_many_arguments)]
fn parse_property_line_into_item(
    line: &str,
    pack: &ClipboardLocalePack,
    decimal_comma: bool,
    item: &mut ParsedPoe2Item,
    phys_ranges: &mut Vec<(f64, f64)>,
    ele_ranges: &mut Vec<(f64, f64)>,
    chaos_ranges: &mut Vec<(f64, f64)>,
    aps: &mut Option<f64>,
    crit_chance: &mut Option<f64>,
    reload_time: &mut Option<f64>,
    defense: &mut DefenseStats,
    waystone: &mut WaystoneStats,
    explicit_waystone_label_seen: &mut bool,
) -> bool {
    let is_gem = item.rarity.eq_ignore_ascii_case("Gem");
    if !is_property_line_locale(line, is_gem, pack) {
        return false;
    }

    item.tooltip_state.property(line, pack);
    if let Some((q_type, q_val)) = parse_quality_line_locale(line, pack) {
        item.quality = Some(q_val);
        if q_type.is_some() {
            item.quality_type = q_type;
        }
        item.properties.push(line.to_string());
        return true;
    }

    if let Some((k, v)) = split_localized_kv(line) {
        let cleaned_val = strip_augmented_tokens(v, pack);
        if label_matches_any(k, &pack.stack_size_labels) || k.eq_ignore_ascii_case("Stack Size") {
            let (cur, max) = parse_stack_size(&cleaned_val);
            item.stack_size = cur;
            item.max_stack_size = max;
        } else if label_matches_any(k, &pack.item_level_labels)
            || k.eq_ignore_ascii_case("Item Level")
        {
            if let Ok(ilvl) = parse_leading_i32_locale(&cleaned_val) {
                item.item_level = Some(ilvl);
            }
            // Item Level is kept out of item.properties for backward compatibility when single-line
            if item.item_level.is_some() {
                item.properties.push(line.to_string());
            }
            return true;
        } else if label_matches_any(k, &pack.waystone_monster_level_labels)
            || k.eq_ignore_ascii_case("Monster Level")
            || k.eq_ignore_ascii_case("Waystone Area Level")
        {
            if let Ok(mlvl) = parse_leading_i32_locale(&cleaned_val) {
                if mlvl >= 0 {
                    record_waystone_u32(
                        &mut waystone.monster_level,
                        &mut waystone.ambiguous_fields,
                        "monsterLevel",
                        mlvl as u32,
                    );
                    item.area_level = waystone.monster_level.map(|m| m as i32);
                }
            }
        } else if label_matches_any(k, &pack.area_level_labels)
            || k.eq_ignore_ascii_case("Area Level")
        {
            if let Ok(alvl) = parse_leading_i32_locale(&cleaned_val) {
                item.area_level = Some(alvl);
            }
        } else if label_matches_any(k, &pack.sockets_labels) || k.eq_ignore_ascii_case("Sockets") {
            let count = count_poe2_sockets(&cleaned_val);
            if count > 0 || cleaned_val.trim() == "0" {
                if is_gem {
                    item.gem_sockets.get_or_insert(count);
                } else {
                    item.sockets = Some(count);
                }
            }
        } else if label_matches_any(k, &pack.level_labels) || k.eq_ignore_ascii_case("Level") {
            if let Ok(lvl) = parse_leading_i32_locale(&cleaned_val) {
                item.gem_level = Some(lvl.max(0) as u32);
            }
        } else if is_gem
            && (k.eq_ignore_ascii_case("Gem Sockets")
                || k.eq_ignore_ascii_case("Support Gem Sockets"))
        {
            if let Ok(gs) = parse_leading_i32_locale(&cleaned_val) {
                item.gem_sockets = Some(gs.max(0) as u32);
            }
        } else if label_matches_any(k, &pack.physical_damage_labels)
            || k.eq_ignore_ascii_case("Physical Damage")
        {
            phys_ranges.extend(extract_damage_ranges_locale(&cleaned_val, decimal_comma));
        } else if label_matches_any(k, &pack.elemental_damage_labels)
            || label_matches_any(k, &pack.fire_damage_labels)
            || label_matches_any(k, &pack.cold_damage_labels)
            || label_matches_any(k, &pack.lightning_damage_labels)
            || k.eq_ignore_ascii_case("Elemental Damage")
            || k.eq_ignore_ascii_case("Fire Damage")
            || k.eq_ignore_ascii_case("Cold Damage")
            || k.eq_ignore_ascii_case("Lightning Damage")
        {
            ele_ranges.extend(extract_damage_ranges_locale(&cleaned_val, decimal_comma));
        } else if label_matches_any(k, &pack.chaos_damage_labels)
            || k.eq_ignore_ascii_case("Chaos Damage")
        {
            chaos_ranges.extend(extract_damage_ranges_locale(&cleaned_val, decimal_comma));
        } else if label_matches_any(k, &pack.attacks_per_second_labels)
            || k.eq_ignore_ascii_case("Attacks per Second")
        {
            *aps = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.crit_chance_labels)
            || k.eq_ignore_ascii_case("Critical Hit Chance")
        {
            *crit_chance = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.reload_time_labels)
            || k.eq_ignore_ascii_case("Reload Time")
        {
            *reload_time = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.armour_labels) || k.eq_ignore_ascii_case("Armour") {
            defense.armour = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.evasion_labels)
            || k.eq_ignore_ascii_case("Evasion Rating")
        {
            defense.evasion = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.energy_shield_labels)
            || k.eq_ignore_ascii_case("Energy Shield")
        {
            defense.energy_shield = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.ward_labels) || k.eq_ignore_ascii_case("Runic Ward") {
            defense.runic_ward = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.block_labels)
            || k.eq_ignore_ascii_case("Block chance")
        {
            defense.block_chance = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.spirit_labels) || k.eq_ignore_ascii_case("Spirit") {
            defense.spirit = parse_first_f64_locale(&cleaned_val, decimal_comma);
        } else if label_matches_any(k, &pack.waystone_tier_labels)
            || k.eq_ignore_ascii_case("Waystone Tier")
        {
            *explicit_waystone_label_seen = true;
            if let Ok(t) = parse_leading_i32_locale(&cleaned_val) {
                if t >= 0 {
                    record_waystone_u32(
                        &mut waystone.tier,
                        &mut waystone.ambiguous_fields,
                        "tier",
                        t as u32,
                    );
                }
            }
        } else if label_matches_any(k, &pack.waystone_revives_labels)
            || k.eq_ignore_ascii_case("Revives Available")
            || k.eq_ignore_ascii_case("Waystone Revives")
        {
            if let Ok(r) = parse_leading_i32_locale(&cleaned_val) {
                if r >= 0 {
                    record_waystone_u32(
                        &mut waystone.revives,
                        &mut waystone.ambiguous_fields,
                        "revives",
                        r as u32,
                    );
                }
            }
        } else if label_matches_any(k, &pack.waystone_item_rarity_labels)
            || k.eq_ignore_ascii_case("Item Rarity")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.item_rarity,
                    &mut waystone.ambiguous_fields,
                    "itemRarity",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_magic_pack_size_labels)
            || k.eq_ignore_ascii_case("Monster Magic Pack Size")
        {
            // Disjoint from Pack Size / Monster Pack Size!
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.monster_magic_pack_size,
                    &mut waystone.ambiguous_fields,
                    "monsterMagicPackSize",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_pack_size_labels)
            || k.eq_ignore_ascii_case("Monster Pack Size")
            || k.eq_ignore_ascii_case("Pack Size")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.pack_size,
                    &mut waystone.ambiguous_fields,
                    "packSize",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_monster_rarity_labels)
            || k.eq_ignore_ascii_case("Monster Rarity")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.monster_rarity,
                    &mut waystone.ambiguous_fields,
                    "monsterRarity",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_monster_effectiveness_labels)
            || k.eq_ignore_ascii_case("Monster Effectiveness")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.monster_effectiveness,
                    &mut waystone.ambiguous_fields,
                    "monsterEffectiveness",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_drop_chance_labels)
            || k.eq_ignore_ascii_case("Waystone Drop Chance")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.waystone_drop_chance,
                    &mut waystone.ambiguous_fields,
                    "waystoneDropChance",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_magic_monsters_labels)
            || k.eq_ignore_ascii_case("Magic Monsters")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.magic_monsters,
                    &mut waystone.ambiguous_fields,
                    "magicMonsters",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_rare_monsters_labels)
            || k.eq_ignore_ascii_case("Rare Monsters")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.rare_monsters,
                    &mut waystone.ambiguous_fields,
                    "rareMonsters",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.waystone_delirious_labels)
            || k.eq_ignore_ascii_case("Delirious")
        {
            if let Some(val) = parse_first_f64_locale(&cleaned_val, decimal_comma) {
                record_waystone_f64(
                    &mut waystone.delirious,
                    &mut waystone.ambiguous_fields,
                    "delirious",
                    val,
                );
            }
        } else if label_matches_any(k, &pack.remaining_uses_labels)
            || k.eq_ignore_ascii_case("Remaining Uses")
        {
            if let Ok(u) = parse_leading_i32_locale(&cleaned_val) {
                if u >= 0 {
                    record_waystone_u32(
                        &mut waystone.remaining_uses,
                        &mut waystone.ambiguous_fields,
                        "remainingUses",
                        u as u32,
                    );
                }
            }
        } else if label_matches_any(k, &pack.limited_to_labels)
            || k.eq_ignore_ascii_case("Limited to")
            || k.eq_ignore_ascii_case("Limit")
        {
            item.limited_to = parse_leading_i32_locale(&cleaned_val)
                .ok()
                .map(|v| v.max(0) as u32);
        } else if label_matches_any(k, &pack.radius_labels) || k.eq_ignore_ascii_case("Radius") {
            item.radius = Some(cleaned_val.trim().to_string());
        } else if let Some(tier_opt) = parse_unidentified_line_locale(line, pack) {
            item.unidentified = true;
            if let Some(t) = tier_opt {
                item.unidentified_tier = Some(t);
            }
        }
    } else if let Some(tier_opt) = parse_unidentified_line_locale(line, pack) {
        item.unidentified = true;
        if let Some(t) = tier_opt {
            item.unidentified_tier = Some(t);
        }
    }

    item.properties.push(line.to_string());
    true
}

#[allow(clippy::too_many_arguments)]
fn build_parsed_mod_from_line(
    line: &str,
    default_group: &str,
    pending_header: Option<&PendingAdvancedHeader>,
    section_index: usize,
    header_seq: u32,
    had_reminder_before: bool,
    pack: &ClipboardLocalePack,
    decimal_comma: bool,
    waystone: &mut WaystoneStats,
) -> ParsedItemMod {
    let (pre_clean, unscalable_a) = strip_unscalable_suffix_locale(line, pack);
    let (after_tag, explicit_tag_group, decoration) = strip_known_mod_tag_locale(&pre_clean, pack);
    let (raw_without_tag, unscalable_b) = strip_unscalable_suffix_locale(&after_tag, pack);
    let unscalable = unscalable_a || unscalable_b;
    let header_group = pending_header.and_then(|h| h.header_group.as_deref());
    let group = match (header_group, explicit_tag_group) {
        (Some("fractured"), _) | (_, Some("fractured")) => "fractured".to_string(),
        (_, Some(tag)) if tag != "explicit" || header_group.is_none() => tag.to_string(),
        (Some(hdr), _) => hdr.to_string(),
        _ => default_group.to_string(),
    };

    // Capture Tablet implicit "N uses remaining" into structured metadata
    if waystone.remaining_uses.is_none() {
        let low_line = raw_without_tag.to_ascii_lowercase();
        if low_line.ends_with("uses remaining") || low_line.ends_with("use remaining") {
            if let Ok(uses) = parse_leading_i32_locale(&raw_without_tag) {
                if uses > 0 {
                    waystone.remaining_uses = Some(uses as u32);
                }
            }
        }
    }

    let is_bonded = group == "rune"
        && raw_without_tag
            .to_ascii_lowercase()
            .starts_with("bonded:");

    let (canonical_text, roll_ranges) =
        strip_inline_roll_ranges_locale(&raw_without_tag, decimal_comma);
    let values = extract_numbers_locale(&canonical_text, decimal_comma);
    let primary_value = compute_primary_value(&canonical_text, &values);

    let (affix_kind, tier, mod_level, mod_name, tags) = if let Some(hdr) = pending_header {
        (
            hdr.affix_kind.clone(),
            hdr.tier,
            hdr.mod_level,
            hdr.mod_name.clone(),
            hdr.tags.clone(),
        )
    } else {
        (None, None, None, None, Vec::new())
    };

    ParsedItemMod {
        key: String::new(),
        cultivated: decoration.cultivated || pending_header.is_some_and(|h| h.decoration.cultivated),
        mutated: decoration.mutated || pending_header.is_some_and(|h| h.decoration.mutated),
        sanctified: decoration.sanctified || pending_header.is_some_and(|h| h.decoration.sanctified),
        roll_target: None,
        text: canonical_text,
        raw_text: raw_without_tag,
        group,
        is_bonded,
        unscalable,
        affix_kind,
        tier,
        max_tier: None,
        mod_level,
        mod_name,
        tags,
        values,
        primary_value,
        roll_ranges,
        roll_percentile: None,
        stat_id: None,
        matched_group: None,
        match_provenance: StatMatchProvenance::Unresolved,
        explicit_stat_id: None,
        stat_text: None,
        negated: false,
        section_index,
        header_seq,
        had_reminder_before,
        value_capability: StatValueCapability::default(),
        captured_text: None,
        ambiguous_matches: Vec::new(),
        stat_options: Vec::new(),
        matched_option_id: None,
    }
}

/// Strips PoE 2 Normal item prefixes/suffixes (`Exceptional`, `Superior`, localized forms).
pub fn extract_normal_base_type(full_name: &str, resolver: Option<&dyn ItemBaseResolver>) -> String {
    extract_normal_base_type_locale(full_name, resolver, &get_locale_profile(ClientLocale::En).clipboard)
}

fn extract_normal_base_type_locale(
    full_name: &str,
    resolver: Option<&dyn ItemBaseResolver>,
    pack: &ClipboardLocalePack,
) -> String {
    let trimmed = full_name.trim();
    if let Some(r) = resolver {
        if let Some(exact) = r.resolve_base(trimmed) {
            return exact.base_type;
        }
    }
    let mut cur = trimmed.to_string();
    loop {
        let low = cur.to_lowercase();
        let mut changed = false;
        for pref in pack
            .exceptional_prefixes
            .iter()
            .chain(pack.superior_prefixes.iter())
        {
            let pl = pref.to_lowercase();
            if !pl.is_empty() && low.starts_with(&pl) {
                let char_len = pref.chars().count();
                cur = cur.chars().skip(char_len).collect::<String>().trim().to_string();
                changed = true;
                break;
            }
        }
        if changed {
            continue;
        }
        for suf in pack
            .exceptional_suffixes
            .iter()
            .chain(pack.superior_suffixes.iter())
        {
            let sl = suf.to_lowercase();
            if !sl.is_empty() && low.ends_with(&sl) {
                let keep_chars = cur.chars().count().saturating_sub(suf.chars().count());
                cur = cur.chars().take(keep_chars).collect::<String>().trim().to_string();
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }
    if let Some(r) = resolver {
        if let Some(resolved) = r.resolve_base(&cur) {
            return resolved.base_type;
        }
    }
    cur
}

pub fn extract_magic_base_type(full_name: &str, resolver: Option<&dyn ItemBaseResolver>) -> String {
    extract_magic_base_type_locale(full_name, resolver, ClientLocale::En)
}

fn extract_magic_base_type_locale(
    full_name: &str,
    resolver: Option<&dyn ItemBaseResolver>,
    locale: ClientLocale,
) -> String {
    if let Some(resolved) = resolver.and_then(|r| r.extract_magic_base(full_name)) {
        return resolved.base_type;
    }
    if locale != ClientLocale::En {
        return full_name.trim().to_string();
    }

    let mut candidate = full_name.trim();
    if let Some(idx) = candidate.find(" of ") {
        candidate = candidate[..idx].trim();
    }
    let words: Vec<&str> = candidate.split_whitespace().collect();
    if words.len() >= 3 {
        words[1..].join(" ")
    } else if words.len() == 2 && words[0].contains('\'') {
        words[1].to_string()
    } else {
        candidate.to_string()
    }
}

fn is_instructional_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.starts_with("take this item to the well of souls")
        || lower.starts_with("right click")
        || lower.starts_with("shift click")
        || lower.starts_with("place into")
        || lower.starts_with("place this item ")
        || lower.starts_with("can be used in")
        || lower.starts_with("can only be equipped")
        || lower.starts_with("travel to ")
        || lower.starts_with("randomises the numeric values")
        || lower.starts_with("augments a ")
        || lower.starts_with("upgrades a ")
        || lower.starts_with("removes a random modifier")
        || lower.starts_with("corrupts an item")
        || lower.starts_with("creates a mirrored copy")
}

fn is_instructional_section(section: &[&str]) -> bool {
    !section.is_empty() && section.iter().all(|l| is_instructional_line(l))
}

fn detect_dedicated_section_group_locale(
    section: &[&str],
    pack: &ClipboardLocalePack,
) -> Option<&'static str> {
    if section.len() < 2 {
        return None;
    }
    if section
        .iter()
        .any(|l| parse_advanced_mod_header_locale(l, pack).is_some())
    {
        return None;
    }
    let mut found: Option<&'static str> = None;
    let mut has_untagged = false;
    for line in section {
        let (pre, _) = strip_unscalable_suffix_locale(line, pack);
        let (_, tag_opt, _) = strip_known_mod_tag_locale(&pre, pack);
        match tag_opt {
            Some(grp @ ("implicit" | "enchant" | "rune")) => {
                if let Some(prev) = found {
                    if prev != grp {
                        return None;
                    }
                } else {
                    found = Some(grp);
                }
            }
            Some(_) => return None,
            None => has_untagged = true,
        }
    }
    if has_untagged {
        found
    } else {
        None
    }
}

fn looks_like_gem_tag_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.contains(':')
        || trimmed.contains('：')
        || trimmed.contains('%')
        || trimmed.chars().any(|c| c.is_ascii_digit())
    {
        return false;
    }
    let parts: Vec<&str> = trimmed
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return false;
    }
    parts.iter().all(|part| {
        let words: Vec<&str> = part.split_whitespace().collect();
        !words.is_empty()
            && words.len() <= 3
            && words.iter().all(|w| {
                let first = w.chars().next().unwrap_or(' ');
                (first.is_ascii_uppercase() || *w == "of")
                    && w.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
            })
    })
}

/// Matches ONLY genuine Flask/Charm charge & recovery header properties (e.g.
/// `Consumes 15 of 75 Charges on use`, `Lasts 5.00 Seconds`, `Currently has 75 Charges`,
/// `Recovers 450 Life over 3.00 Seconds`), NEVER mechanical modifiers such as
/// `Consumes all charges when used to grant Bloodwell for 10 seconds`.
fn is_flask_duration_or_charge_property(line: &str) -> bool {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("Consumes ") {
        let first_word_digit = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
        let low = rest.to_ascii_lowercase();
        return first_word_digit && low.contains(" of ") && low.contains("charge");
    }
    if let Some(rest) = trimmed.strip_prefix("Lasts ") {
        return rest.chars().next().is_some_and(|c| c.is_ascii_digit());
    }
    if let Some(rest) = trimmed.strip_prefix("Currently has ") {
        return rest.chars().next().is_some_and(|c| c.is_ascii_digit());
    }
    if let Some(rest) = trimmed.strip_prefix("Recovers ") {
        let first_word_digit = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
        let low = rest.to_ascii_lowercase();
        return first_word_digit && low.contains(" over ");
    }
    false
}

fn is_property_line_locale(line: &str, is_gem: bool, pack: &ClipboardLocalePack) -> bool {
    let lower = line.to_ascii_lowercase();
    if is_gem && looks_like_gem_tag_line(line) {
        return true;
    }
    if matches!(
        lower.as_str(),
        "soul core"
            | "rune"
            | "idol"
            | "talisman"
            | "channelled"
            | "support"
            | "meta"
            | "skill gem"
            | "spirit gem"
    ) {
        return true;
    }
    if parse_quality_line_locale(line, pack).is_some()
        || parse_unidentified_line_locale(line, pack).is_some()
    {
        return true;
    }
    if is_flask_duration_or_charge_property(line) {
        return true;
    }
    let Some((k, _)) = split_localized_kv(line) else {
        return false;
    };
    let k_low = k.to_ascii_lowercase();
    label_matches_any(k, &pack.stack_size_labels)
        || label_matches_any(k, &pack.quality_labels)
        || label_matches_any(k, &pack.sockets_labels)
        || label_matches_any(k, &pack.item_level_labels)
        || label_matches_any(k, &pack.area_level_labels)
        || label_matches_any(k, &pack.waystone_monster_level_labels)
        || label_matches_any(k, &pack.level_labels)
        || label_matches_any(k, &pack.armour_labels)
        || label_matches_any(k, &pack.evasion_labels)
        || label_matches_any(k, &pack.energy_shield_labels)
        || label_matches_any(k, &pack.ward_labels)
        || label_matches_any(k, &pack.block_labels)
        || label_matches_any(k, &pack.spirit_labels)
        || label_matches_any(k, &pack.charm_slots_labels)
        || label_matches_any(k, &pack.physical_damage_labels)
        || label_matches_any(k, &pack.elemental_damage_labels)
        || label_matches_any(k, &pack.fire_damage_labels)
        || label_matches_any(k, &pack.cold_damage_labels)
        || label_matches_any(k, &pack.lightning_damage_labels)
        || label_matches_any(k, &pack.chaos_damage_labels)
        || label_matches_any(k, &pack.crit_chance_labels)
        || label_matches_any(k, &pack.attacks_per_second_labels)
        || label_matches_any(k, &pack.reload_time_labels)
        || label_matches_any(k, &pack.waystone_tier_labels)
        || label_matches_any(k, &pack.waystone_revives_labels)
        || label_matches_any(k, &pack.waystone_item_rarity_labels)
        || label_matches_any(k, &pack.waystone_pack_size_labels)
        || label_matches_any(k, &pack.waystone_monster_rarity_labels)
        || label_matches_any(k, &pack.waystone_monster_effectiveness_labels)
        || label_matches_any(k, &pack.waystone_drop_chance_labels)
        || label_matches_any(k, &pack.waystone_magic_monsters_labels)
        || label_matches_any(k, &pack.waystone_rare_monsters_labels)
        || label_matches_any(k, &pack.waystone_magic_pack_size_labels)
        || label_matches_any(k, &pack.waystone_delirious_labels)
        || label_matches_any(k, &pack.remaining_uses_labels)
        || label_matches_any(k, &pack.limited_to_labels)
        || label_matches_any(k, &pack.radius_labels)
        || matches!(
            k_low.as_str(),
            "stack size"
                | "quality"
                | "sockets"
                | "item level"
                | "area level"
                | "monster level"
                | "waystone area level"
                | "minimum modifier level"
                | "level"
                | "gem sockets"
                | "support gem sockets"
                | "armour"
                | "evasion rating"
                | "energy shield"
                | "runic ward"
                | "physical damage"
                | "elemental damage"
                | "fire damage"
                | "cold damage"
                | "lightning damage"
                | "chaos damage"
                | "critical hit chance"
                | "attacks per second"
                | "reload time"
                | "weapon range"
                | "block chance"
                | "spirit"
                | "charm slots"
                | "waystone tier"
                | "waystone drop chance"
                | "revives available"
                | "waystone revives"
                | "item rarity"
                | "item quantity"
                | "monster rarity"
                | "monster effectiveness"
                | "monster pack size"
                | "pack size"
                | "monster magic pack size"
                | "delirious"
                | "gold"
                | "magic monsters"
                | "rare monsters"
                | "remaining uses"
                | "maps in range"
                | "limited to"
                | "limit"
                | "radius"
                | "cost"
                | "mana cost"
                | "reservation"
                | "cast time"
                | "cooldown time"
                | "attack speed"
                | "attack damage"
                | "attack time"
                | "effectiveness of added damage"
                | "projectile speed"
                | "experience"
                | "tier"
                | "unidentified tier"
        )
}

fn parse_unidentified_line_locale(line: &str, pack: &ClipboardLocalePack) -> Option<Option<u32>> {
    let trimmed = trim_unicode_spaces(line);
    if label_matches_any(trimmed, &pack.unidentified_labels) {
        return Some(None);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "unidentified" {
        return Some(None);
    }
    if let Some(rest) = lower.strip_prefix("unidentified tier:") {
        let tier = parse_leading_i32(rest)
            .ok()
            .filter(|v| *v > 0)
            .map(|v| v as u32);
        return Some(tier);
    }
    if let Some(rest) = lower.strip_prefix("unidentified") {
        let rest = rest.trim();
        let inner = rest
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .map(str::trim)
            .unwrap_or(rest);
        if let Some(after_tier) = inner.strip_prefix("tier") {
            let num_part = after_tier.trim().trim_start_matches(':').trim();
            if let Ok(n) = parse_leading_i32(num_part) {
                if n > 0 {
                    return Some(Some(n as u32));
                }
            }
        }
    }
    // Check localized `Unidentified (Tier N)` variants
    for lbl in &pack.unidentified_labels {
        let lbl_low = lbl.to_lowercase();
        let line_low = trimmed.to_lowercase();
        if !lbl_low.is_empty() && line_low.starts_with(&lbl_low) {
            let rest = trimmed
                .chars()
                .skip(lbl.chars().count())
                .collect::<String>();
            let rest = rest.trim();
            if rest.starts_with('(') && rest.ends_with(')') {
                if let Ok(n) = parse_leading_i32_locale(rest) {
                    if n > 0 {
                        return Some(Some(n as u32));
                    }
                }
            }
        }
    }
    None
}

/// Strips a trailing localized `(Tier N)` / `(Stufe N)` / `(Palier N)` / `(N등급)` / `(ティアN)`
/// suffix from an item base type (e.g. `"Waystone (Tier 15)"` -> `("Waystone", Some(15))`).
fn strip_trailing_item_tier(input: &str) -> (&str, Option<u32>) {
    let trimmed = input.trim();
    let open_close = trimmed
        .rfind('(')
        .filter(|&o| trimmed.ends_with(')') && o > 0)
        .map(|o| (o, trimmed.len() - 1, 1usize))
        .or_else(|| {
            trimmed
                .rfind('（')
                .filter(|&o| trimmed.ends_with('）') && o > 0)
                .map(|o| (o, trimmed.len() - '）'.len_utf8(), '（'.len_utf8()))
        });
    if let Some((open_idx, close_idx, open_len)) = open_close {
        let inside = trimmed[open_idx + open_len..close_idx].trim();
        let lower = inside.to_lowercase();
        const TIER_WORDS: [&str; 12] = [
            "tier", "stufe", "palier", "grado", "grau", "уровень", "ティア", "ระดับ", "등급",
            "階級", "阶级", "kademe",
        ];
        if TIER_WORDS.iter().any(|w| lower.contains(w)) {
            if let Ok(n) = parse_leading_i32_locale(inside) {
                if n > 0 {
                    return (trimmed[..open_idx].trim(), Some(n as u32));
                }
            }
        }
    }
    (trimmed, None)
}

/// Positive, conservative Unique lore/flavour recognizer:
/// - Leading dash + space (`- Lavianga, Advisor to Kaom` / `— Author`) is attribution, NOT a negative number.
/// - Title words like "Damage" or "Skills" inside poetic prose prove nothing on their own.
/// - Rejects any line containing signed numbers (`+53`, `-4`), numeric percents (`20%`), inline
///   roll syntax, `Grants Skill:`, `Allocates `, `Passives in Radius`, or `Bonded:`.
/// - Requires positive prose evidence (quotes, attribution dash, OR sentence punctuation without
///   an unquoted PoE game-rule starter) so novel unsupported mechanics are NEVER silently hidden!
pub(crate) fn section_is_positive_unique_flavour(section: &[&str]) -> bool {
    if section.is_empty() {
        return false;
    }

    let mut has_quotes = false;
    let mut has_attribution = false;
    let mut has_sentence_punct = false;

    for &raw_line in section {
        let line = trim_unicode_spaces(raw_line);
        if line.is_empty() {
            continue;
        }
        // Reject signed numbers (`+53`, `-4`, `−4`) — note `- Lavianga` has space after `-`, NOT a digit!
        if line_starts_with_signed_number(line) || line_contains_inline_roll_range(line) {
            return false;
        }
        // Reject percentage numbers (`20%`, `#%`) or leading numeric stats (`10 to 20 ...`)
        let chars: Vec<char> = line.chars().collect();
        if chars.first().is_some_and(|c| c.is_ascii_digit() || ('０'..='９').contains(c)) {
            return false;
        }
        if chars.windows(2).any(|w| {
            (w[0].is_ascii_digit() || ('０'..='９').contains(&w[0])) && (w[1] == '%' || w[1] == '％')
        }) {
            return false;
        }
        // Reject clear PoE mechanic prefixes / colon-key syntax
        let low = line.to_ascii_lowercase();
        if low.starts_with("grants skill:")
            || low.starts_with("allocates ")
            || low.starts_with("passives in radius")
            || low.starts_with("bonded:")
            || low.starts_with("adds ")
            || low.contains(" per 10 ")
            || low.contains(" for 60 seconds")
        {
            return false;
        }

        if line.starts_with('"')
            || line.starts_with('“')
            || line.starts_with('«')
            || line.starts_with('「')
            || line.starts_with('『')
            || line.ends_with('"')
            || line.ends_with('”')
            || line.ends_with('»')
            || line.ends_with('」')
            || line.ends_with('』')
        {
            has_quotes = true;
        }
        if line.starts_with("- ") || line.starts_with("— ") || line.starts_with("– ") {
            has_attribution = true;
        }
        if line.ends_with('.')
            || line.ends_with('!')
            || line.ends_with('?')
            || line.ends_with(',')
            || line.ends_with(';')
            || line.ends_with('。')
            || line.ends_with('！')
            || line.ends_with('？')
            || line.ends_with('…')
        {
            has_sentence_punct = true;
        }
    }

    if has_quotes || has_attribution {
        return true;
    }

    // Unquoted narrative: require sentence punctuation (PoE 2 stat lines almost never end with
    // `.`/`!`/`?`, and any official stat that does is caught/restored by StatMatcher!) AND reject
    // unquoted lines starting with classic PoE mechanical subject phrases.
    if has_sentence_punct {
        let first_low = trim_unicode_spaces(section[0]).to_ascii_lowercase();
        const UNQUOTED_MECH_PREFIXES: [&str; 12] = [
            "your ",
            "skills ",
            "attacks ",
            "spells ",
            "hits ",
            "modifiers to ",
            "players ",
            "monsters ",
            "minions ",
            "allies ",
            "enemies ",
            "socketed ",
        ];
        if section.len() == 1
            && UNQUOTED_MECH_PREFIXES
                .iter()
                .any(|p| first_low.starts_with(p))
        {
            return false;
        }
        return true;
    }

    false
}

/// Parses PoE 2 `Ctrl+Alt+C` header blocks across English and localized clients, including:
/// - `{ Prefix Modifier "Merciless" (Tier: 1) — Damage, Physical, Attack }`
/// - `{ Enhancement }` / `{ Verstärkung }` / `{ Amélioration }` -> `enchant`
/// - `{ Corruption Enhancement }` -> `enchant`
/// - `{ Desecrated Suffix Modifier "of Celerity" (Tier: 2) — Speed }`
/// - `{ Implicit Modifier — Life }`
/// - `{ Unique Modifier }`
fn parse_advanced_mod_header_locale(
    line: &str,
    pack: &ClipboardLocalePack,
) -> Option<PendingAdvancedHeader> {
    let trimmed = line.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return None;
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return None;
    }

    let (left, tags_part) = if let Some((l, r)) = inner.split_once('—') {
        (l.trim(), Some(r.trim()))
    } else if let Some((l, r)) = inner.split_once(" - ") {
        (l.trim(), Some(r.trim()))
    } else {
        (inner, None)
    };

    let lower = left.to_lowercase();
    let header_prefix = lower.split(['"', '«', '「']).next().unwrap_or_default();
    let contains_any = |labels: &[String]| {
        labels
            .iter()
            .any(|l| !l.is_empty() && header_prefix.contains(&l.to_lowercase()))
    };

    let affix_kind =
        if header_prefix.contains("prefix") || contains_any(&pack.prefix_modifier_labels) {
            Some("Prefix".to_string())
        } else if header_prefix.contains("suffix") || contains_any(&pack.suffix_modifier_labels) {
            Some("Suffix".to_string())
        } else {
            None
        };

    let header_group =
        if header_prefix.contains("implicit") || contains_any(&pack.implicit_modifier_labels) {
            Some("implicit".to_string())
        } else if header_prefix.contains("enchant")
            || header_prefix.contains("enhancement")
            || contains_any(&pack.enchant_modifier_labels)
            || contains_any(&pack.corrupted_modifier_labels)
        {
            Some("enchant".to_string())
        } else if header_prefix.contains("fractured")
            || contains_any(&pack.fractured_modifier_labels)
        {
            Some("fractured".to_string())
        } else if header_prefix.contains("desecrated")
            || contains_any(&pack.desecrated_modifier_labels)
        {
            Some("desecrated".to_string())
        } else if header_prefix.contains("rune") || header_prefix.contains("augment") {
            Some("rune".to_string())
        } else if header_prefix.contains("crafted") {
            Some("crafted".to_string())
        } else if header_prefix.contains("forgemark")
            || header_prefix.contains("bloodforged")
            || header_prefix.contains("bloodmark")
            || header_prefix.contains("sanctified")
            || header_prefix.contains("mutated")
            || header_prefix.contains("cultivated")
            || header_prefix.contains("modifier")
            || affix_kind.is_some()
            || contains_any(&pack.unique_modifier_labels)
        {
            Some("explicit".to_string())
        } else {
            None
        };

    let mod_name = left
        .split('"')
        .nth(1)
        .or_else(|| left.split('«').nth(1).and_then(|s| s.split('»').next()))
        .or_else(|| left.split('「').nth(1).and_then(|s| s.split('」').next()))
        .map(|s| s.trim().to_string());

    let tier = extract_parenthesized_header_int(left, &["tier", "stufe", "palier", "grado", "grau", "уровень", "ティア", "ระดับ", "등급", "階級", "阶级", "kademe"]);

    let mod_level = extract_parenthesized_header_int(left, &["level", "ilvl"]);

    let tags = tags_part
        .map(|tp| {
            tp.split([',', '、'])
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut decoration = Decoration::default();
    if header_prefix.contains("vaal unique") {
        decoration.cultivated = true;
        decoration.mutated = true;
    }
    for word in header_prefix.split_whitespace() {
        decoration.record(word);
    }
    Some(PendingAdvancedHeader {
        decoration,
        affix_kind,
        mod_name,
        tier,
        mod_level,
        tags,
        header_group,
    })
}

fn extract_parenthesized_header_int(left: &str, keys: &[&str]) -> Option<u32> {
    let lower = left.to_lowercase();
    for &key in keys {
        for sep in [":", "：", " "] {
            let needle = format!("{key}{sep}");
            if let Some(pos) = lower.find(&needle) {
                let tail = &lower[pos + needle.len()..];
                let norm = normalize_numeric_token(tail, false);
                let digits: String = norm
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(n) = digits.parse::<u32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn extract_requires_level_token(token: &str, pack: &ClipboardLocalePack) -> Option<i32> {
    let trimmed = trim_unicode_spaces(token);
    if let Some((k, v)) = split_localized_kv(trimmed) {
        if label_matches_any(k, &pack.level_labels) || k.eq_ignore_ascii_case("Level") {
            return parse_leading_i32_locale(v).ok();
        }
    }
    let lower = trimmed.to_lowercase();
    for lbl in pack.level_labels.iter().map(String::as_str).chain(std::iter::once("Level")) {
        let pref = format!("{} ", lbl.to_lowercase());
        if lower.starts_with(&pref) {
            let rest: String = trimmed.chars().skip(lbl.chars().count()).collect();
            if let Ok(n) = parse_leading_i32_locale(&rest) {
                return Some(n);
            }
        }
    }
    None
}

/// Strips PoE 2's `— Unscalable Value` marker (and localized variants) so mods match Trade2 stat templates cleanly.
pub fn strip_unscalable_suffix(line: &str) -> (String, bool) {
    strip_unscalable_suffix_locale(line, &get_locale_profile(ClientLocale::En).clipboard)
}

fn strip_unscalable_suffix_locale(line: &str, pack: &ClipboardLocalePack) -> (String, bool) {
    let trimmed = line.trim();
    let lower = trimmed.to_lowercase();
    const ENGLISH_MARKERS: [&str; 4] = [
        "— unscalable value",
        "– unscalable value",
        "- unscalable value",
        "(unscalable value)",
    ];
    for marker in ENGLISH_MARKERS
        .iter()
        .copied()
        .chain(pack.unscalable_markers.iter().map(String::as_str))
    {
        let m_low = marker.to_lowercase();
        if m_low.is_empty() {
            continue;
        }
        if let Some(pos) = lower.find(&m_low) {
            let char_pos = lower[..pos].chars().count();
            let marker_chars = m_low.chars().count();
            let before: String = trimmed.chars().take(char_pos).collect();
            let after: String = trimmed.chars().skip(char_pos + marker_chars).collect();
            let before = before.trim_end_matches(|c: char| c.is_whitespace() || c == '—' || c == '–' || c == '-');
            let after = after.trim_start();
            let combined = if after.is_empty() {
                before.to_string()
            } else {
                format!("{before} {after}")
            };
            return (combined, true);
        }
    }
    (trimmed.to_string(), false)
}

fn strip_augmented_tokens(val: &str, pack: &ClipboardLocalePack) -> String {
    let mut out = val.to_string();
    for tok in pack
        .augmented_tokens
        .iter()
        .map(String::as_str)
        .chain(std::iter::once("(augmented)"))
    {
        if tok.is_empty() {
            continue;
        }
        let low_out = out.to_lowercase();
        let low_tok = tok.to_lowercase();
        if let Some(pos) = low_out.find(&low_tok) {
            let char_pos = low_out[..pos].chars().count();
            let tok_chars = low_tok.chars().count();
            let before: String = out.chars().take(char_pos).collect();
            let after: String = out.chars().skip(char_pos + tok_chars).collect();
            out = format!("{}{}", before.trim_end(), after);
        }
    }
    out.trim().to_string()
}

pub(crate) fn compute_roll_percentile(
    values: &[f64],
    ranges: &[ModRollRange],
    allow_overroll: bool,
) -> Option<f64> {
    if values.is_empty() || ranges.is_empty() {
        return None;
    }
    let count = values.len().min(ranges.len());
    let mut sum = 0.0;
    for i in 0..count {
        let lo = ranges[i].min.min(ranges[i].max);
        let hi = ranges[i].min.max(ranges[i].max);
        let v = if lo >= 0.0 && hi >= 0.0 {
            values[i].abs()
        } else {
            values[i]
        };
        let pct = if (hi - lo).abs() < 1e-6 {
            100.0
        } else {
            ((v - lo) / (hi - lo) * 100.0).max(0.0)
        };
        sum += if allow_overroll { pct } else { pct.min(100.0) };
    }
    Some(((sum / count as f64) * 10.0).round() / 10.0)
}

/// Deduplicates PoE 2 `(rune)` and `Bonded: ... (rune)` lines to estimate how many sockets
/// currently hold replaceable Runes / Soul Cores / Idols vs open augmentable sockets.
fn estimate_socketed_rune_counts(total_sockets: Option<u32>, mods: &[ParsedItemMod]) -> (u32, u32) {
    let mut non_bonded_lines = 0u32;
    let mut bonded_lines = 0u32;
    for m in mods {
        if m.group == "rune" {
            if m.is_bonded {
                bonded_lines += 1;
            } else {
                non_bonded_lines += 1;
            }
        }
    }
    if non_bonded_lines == 0 && bonded_lines == 0 {
        return (0, 0);
    }
    let estimated = if non_bonded_lines > 0 {
        non_bonded_lines.max(bonded_lines)
    } else {
        bonded_lines
    };
    let clamped = match total_sockets {
        Some(total) => estimated.min(total),
        None => estimated,
    };
    (clamped, bonded_lines)
}

fn strip_known_mod_tag_locale(
    line: &str,
    pack: &ClipboardLocalePack,
) -> (String, Option<&'static str>, Decoration) {
    let mut decoration = Decoration::default();
    const GROUP_TAGS: [(&str, &str); 7] = [
        ("(implicit)", "implicit"),
        ("(enchant)", "enchant"),
        ("(rune)", "rune"),
        ("(augment)", "rune"),
        ("(fractured)", "fractured"),
        ("(desecrated)", "desecrated"),
        ("(crafted)", "crafted"),
    ];
    const AUX_TAGS: [&str; 7] = [
        "(cultivated)",
        "(forgemark)",
        "(bloodmark)",
        "(bloodforged)",
        "(sanctified)",
        "(mutated)",
        "(augmented)",
    ];

    let mut current = line.trim().to_string();
    let mut detected_group: Option<&'static str> = None;

    let locale_groups: [(&[String], &str); 6] = [
        (&pack.group_suffixes.implicit, "implicit"),
        (&pack.group_suffixes.enchant, "enchant"),
        (&pack.group_suffixes.rune, "rune"),
        (&pack.group_suffixes.fractured, "fractured"),
        (&pack.group_suffixes.desecrated, "desecrated"),
        (&pack.group_suffixes.crafted, "crafted"),
    ];

    loop {
        let lower = current.to_lowercase();
        let mut stripped_any = false;

        for (suffix, group) in GROUP_TAGS {
            if lower.ends_with(suffix) {
                let keep = current.chars().count().saturating_sub(suffix.chars().count());
                current = current.chars().take(keep).collect::<String>().trim().to_string();
                if group == "fractured"
                    || detected_group.is_none()
                    || detected_group == Some("explicit")
                {
                    detected_group = Some(group);
                }
                stripped_any = true;
                break;
            }
        }
        if stripped_any {
            continue;
        }

        for (suffixes, group) in locale_groups {
            for suf in suffixes {
                let suf_low = suf.to_lowercase();
                if !suf_low.is_empty() && lower.ends_with(&suf_low) {
                    let keep = current.chars().count().saturating_sub(suf.chars().count());
                    current = current.chars().take(keep).collect::<String>().trim().to_string();
                    if group == "fractured"
                        || detected_group.is_none()
                        || detected_group == Some("explicit")
                    {
                        detected_group = Some(group);
                    }
                    stripped_any = true;
                    break;
                }
            }
            if stripped_any {
                break;
            }
        }
        if stripped_any {
            continue;
        }

        for suffix in AUX_TAGS
            .iter()
            .copied()
            .chain(pack.augmented_tokens.iter().map(String::as_str))
        {
            let suf_low = suffix.to_lowercase();
            if !suf_low.is_empty() && lower.ends_with(&suf_low) {
                decoration.record(suf_low.trim_matches(['(', ')']));
                let keep = current.chars().count().saturating_sub(suffix.chars().count());
                current = current.chars().take(keep).collect::<String>().trim().to_string();
                if detected_group.is_none() {
                    detected_group = Some("explicit");
                }
                stripped_any = true;
                break;
            }
        }
        if !stripped_any {
            break;
        }
    }

    (current, detected_group, decoration)
}

/// Strips inline `Ctrl+Alt+C` roll range annotations like `179(170-179)%` -> `179%`,
/// descending ranges `29(30-25)%` -> `29%`, or negative ranges `-10(-12--8)%` -> `-10%`,
/// recording each `(min, max)` roll range.
pub fn strip_inline_roll_ranges(input: &str) -> (String, Vec<ModRollRange>) {
    strip_inline_roll_ranges_locale(input, false)
}

fn strip_inline_roll_ranges_locale(
    input: &str,
    decimal_comma: bool,
) -> (String, Vec<ModRollRange>) {
    let mut out = String::with_capacity(input.len());
    let mut ranges = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'(' {
            if let Some(close_rel) = input[i + 1..].find(')') {
                let inside = &input[i + 1..i + 1 + close_rel];
                if let Some((a, b)) = parse_roll_range_pair_locale(inside, decimal_comma) {
                    ranges.push(ModRollRange {
                        min: a.min(b),
                        max: a.max(b),
                    });
                    i += close_rel + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, ranges)
}

fn parse_roll_range_pair_locale(inside: &str, decimal_comma: bool) -> Option<(f64, f64)> {
    let normalized = normalize_numeric_token(inside.trim(), decimal_comma);
    let s = normalized.as_str();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate().skip(1) {
        if b == b'-' {
            let left = s[..idx].trim();
            let right = s[idx + 1..].trim();
            if let (Ok(a), Ok(b)) = (left.parse::<f64>(), right.parse::<f64>()) {
                if a.is_finite() && b.is_finite() {
                    return Some((a, b));
                }
            }
        }
    }
    None
}

pub fn extract_numbers(text: &str) -> Vec<f64> {
    extract_numbers_locale(text, false)
}

pub fn extract_numbers_locale(text: &str, decimal_comma: bool) -> Vec<f64> {
    let normalized = normalize_numeric_token(text, decimal_comma);
    let mut nums = Vec::new();
    let chars: Vec<char> = normalized.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let is_sign = (chars[i] == '+' || chars[i] == '-')
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());

        if chars[i].is_ascii_digit() || is_sign {
            let start = i;
            i += 1;
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.'
                    && !seen_dot
                    && i + 1 < chars.len()
                    && chars[i + 1].is_ascii_digit()
                {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let token: String = chars[start..i].iter().collect();
            if let Ok(v) = token.parse::<f64>() {
                if v.is_finite() {
                    nums.push(v);
                }
            }
        } else {
            i += 1;
        }
    }
    nums
}

fn compute_primary_value(text: &str, values: &[f64]) -> Option<f64> {
    match values {
        [] => None,
        [single] => Some(*single),
        [a, b, ..] => {
            let lower = text.to_ascii_lowercase();
            if lower.contains(" to ") {
                Some(round2((a + b) * 0.5))
            } else {
                Some(*a)
            }
        }
    }
}

fn parse_quality_line_locale(
    line: &str,
    pack: &ClipboardLocalePack,
) -> Option<(Option<String>, i32)> {
    let (k, v) = split_localized_kv(line)?;
    let k_trim = trim_unicode_spaces(k);
    if label_matches_any(k_trim, &pack.quality_labels) || k_trim.eq_ignore_ascii_case("Quality") {
        let norm = normalize_numeric_token(v, false);
        let digits: String = norm.chars().filter(|c| c.is_ascii_digit()).collect();
        return digits.parse::<i32>().ok().map(|val| (None, val));
    }
    // Catalyst quality form: `Quality (Defence Modifiers): +40%` (or localized equivalent)
    if let Some((base_k, after_open)) = k_trim.split_once('(') {
        let base_k = trim_unicode_spaces(base_k);
        if (label_matches_any(base_k, &pack.quality_labels)
            || base_k.eq_ignore_ascii_case("Quality"))
            && after_open.ends_with(')')
        {
            let q_type = after_open[..after_open.len() - 1].trim().to_string();
            let norm = normalize_numeric_token(v, false);
            let digits: String = norm.chars().filter(|c| c.is_ascii_digit()).collect();
            return digits.parse::<i32>().ok().map(|val| (Some(q_type), val));
        }
    }
    None
}

fn parse_stack_size(raw: &str) -> (i64, Option<i64>) {
    let cleaned = raw.replace(',', "");
    let mut parts = cleaned.split('/');
    let cur = parts
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let max = parts.next().and_then(|s| s.trim().parse::<i64>().ok());
    (cur, max)
}

fn count_poe2_sockets(rest: &str) -> u32 {
    if let Ok(count) = rest.trim().parse::<u32>() {
        return count;
    }
    rest.split_whitespace()
        .filter(|tok| !tok.is_empty() && tok.chars().all(|c| c.is_ascii_alphabetic()))
        .count() as u32
}

fn extract_damage_ranges_locale(rest: &str, decimal_comma: bool) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for segment in rest.split(',') {
        let cleaned = normalize_numeric_token(
            &segment
                .replace("(augmented)", "")
                .replace("(fire)", "")
                .replace("(cold)", "")
                .replace("(lightning)", ""),
            decimal_comma,
        );
        if let Some((a_s, b_s)) = cleaned.trim().split_once('-') {
            let a_nums = extract_numbers_locale(a_s, false);
            let b_nums = extract_numbers_locale(b_s, false);
            if let (Some(&a), Some(&b)) = (a_nums.last(), b_nums.first()) {
                if a.is_finite() && b.is_finite() {
                    out.push((a, b));
                }
            }
        }
    }
    out
}

fn parse_leading_i32(rest: &str) -> Result<i32, std::num::ParseIntError> {
    parse_leading_i32_locale(rest)
}

fn parse_leading_i32_locale(rest: &str) -> Result<i32, std::num::ParseIntError> {
    let norm = normalize_numeric_token(rest, false);
    let token: String = norm
        .trim()
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && *c != '-')
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    token.parse::<i32>()
}

fn parse_first_f64_locale(rest: &str, decimal_comma: bool) -> Option<f64> {
    extract_numbers_locale(rest, decimal_comma).into_iter().next()
}

#[cfg(test)]
fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Returns `true` for a leaf/specific Trade2 category (`weapon.onesword`, `armour.chest`,
/// `jewel`, `map.waystone`, `gem.activegem`, etc.) rather than a coarse parent (`weapon`, `armour`).
pub fn is_specific_trade_category(tc: &str) -> bool {
    let t = tc.trim();
    !t.is_empty() && (t.contains('.') || t.eq_ignore_ascii_case("jewel"))
}

/// Picks the most specific Trade2 category between clipboard-inferred (`Item Class:` / base)
/// and static-items-resolved category so coarse `"weapon"` / `"armour"` fallbacks NEVER overwrite
/// an exact `Item Class:` like `"One Hand Swords"` -> `"weapon.onesword"`.
pub fn pick_more_specific_trade_category(
    inferred: Option<String>,
    resolved: Option<String>,
    has_item_class: bool,
) -> Option<String> {
    match (inferred, resolved) {
        (Some(inf), Some(res)) => {
            let inf_spec = is_specific_trade_category(&inf);
            let res_spec = is_specific_trade_category(&res);
            if inf_spec && !res_spec {
                Some(inf)
            } else if res_spec && !inf_spec {
                Some(res)
            } else if has_item_class && inf_spec {
                Some(inf)
            } else {
                Some(res)
            }
        }
        (Some(inf), None) => Some(inf),
        (None, Some(res)) => Some(res),
        (None, None) => None,
    }
}

/// Curated fallback mapping when `trade2/data/items` hasn't been synced yet (or in offline tests).
pub fn infer_trade_category(
    item_class: &str,
    rarity: &str,
    name: &str,
    base_type: &str,
) -> Option<String> {
    let cls = item_class.to_ascii_lowercase();
    let base = base_type.to_ascii_lowercase();
    let full = format!("{cls} {base} {}", name.to_ascii_lowercase());

    if cls.contains("spear") || base.contains("spear") {
        return Some("weapon.spear".to_string());
    }
    if cls.contains("sceptre") || base.contains("sceptre") {
        return Some("weapon.sceptre".to_string());
    }
    if cls.contains("crossbow") || base.contains("crossbow") {
        return Some("weapon.crossbow".to_string());
    }
    if cls.contains("bow") || base.ends_with(" bow") {
        return Some("weapon.bow".to_string());
    }
    if cls.contains("quartersta") || base.contains("quarterstaff") {
        return Some("weapon.warstaff".to_string());
    }
    if cls.contains("staff") || cls.contains("staves") || base.ends_with(" staff") {
        return Some("weapon.staff".to_string());
    }
    if cls.contains("wand") || base.ends_with(" wand") {
        return Some("weapon.wand".to_string());
    }
    if cls.contains("two hand sword")
        || cls.contains("two-handed sword")
        || base.contains("greatsword")
        || base.contains("claymore")
        || base.contains("zweihander")
    {
        return Some("weapon.twosword".to_string());
    }
    if cls.contains("sword")
        || base.ends_with(" sword")
        || base.ends_with(" blade")
        || base.ends_with(" rapier")
        || base.ends_with(" sabre")
        || base.ends_with(" falchion")
        || base.ends_with(" cutlass")
        || base.ends_with(" foil")
    {
        return Some("weapon.onesword".to_string());
    }
    if cls.contains("two hand axe")
        || cls.contains("two-handed axe")
        || base.contains("greataxe")
        || base.contains("halberd")
    {
        return Some("weapon.twoaxe".to_string());
    }
    if cls.contains("axe") || base.ends_with(" axe") || base.ends_with(" hatchet") || base.ends_with(" cleaver") {
        return Some("weapon.oneaxe".to_string());
    }
    if cls.contains("two hand mace")
        || cls.contains("two-handed mace")
        || base.contains("greatmace")
        || base.contains("maul")
        || base.ends_with(" greatclub")
        || base.ends_with(" greathammer")
    {
        return Some("weapon.twomace".to_string());
    }
    if cls.contains("mace")
        || base.ends_with(" mace")
        || base.ends_with(" hammer")
        || base.ends_with(" club")
        || base.ends_with(" morningstar")
    {
        return Some("weapon.onemace".to_string());
    }
    if cls.contains("dagger")
        || base.ends_with(" dagger")
        || base.ends_with(" knife")
        || base.ends_with(" kris")
        || base.ends_with(" shank")
        || base.ends_with(" dirk")
        || base.ends_with(" stiletto")
    {
        return Some("weapon.dagger".to_string());
    }
    if cls.contains("claw") || base.ends_with(" claw") || base.ends_with(" claws") || base.ends_with(" talons") {
        return Some("weapon.claw".to_string());
    }
    if cls.contains("flail") || base.ends_with(" flail") || base.ends_with(" censer") {
        return Some("weapon.flail".to_string());
    }
    if cls.contains("talisman") || base.ends_with(" talisman") {
        return Some("weapon.talisman".to_string());
    }
    if cls == "traps"
        || (cls.contains("trap") && !cls.contains("gem"))
        || base.ends_with(" trap")
    {
        return Some("weapon.trap".to_string());
    }
    if cls.contains("ring") || base.ends_with(" ring") {
        return Some("accessory.ring".to_string());
    }
    if cls.contains("amulet") || base.ends_with(" amulet") {
        return Some("accessory.amulet".to_string());
    }
    if (cls.contains("belt") && !cls.contains("body armour"))
        || base.ends_with(" belt")
        || base.ends_with(" sash")
        || base.ends_with(" obi")
    {
        return Some("accessory.belt".to_string());
    }
    if cls.contains("charm") || base.ends_with(" charm") {
        return Some("flask.charm".to_string());
    }
    if base.contains("life flask") || cls.contains("life flask") {
        return Some("flask.life".to_string());
    }
    if base.contains("mana flask") || cls.contains("mana flask") {
        return Some("flask.mana".to_string());
    }
    if cls.contains("flask") || base.contains("flask") {
        return Some("flask".to_string());
    }
    if cls.contains("jewel")
        || matches!(
            base.as_str(),
            "diamond"
                | "ruby"
                | "emerald"
                | "sapphire"
                | "time-lost ruby"
                | "time-lost emerald"
                | "time-lost sapphire"
                | "time-lost diamond"
        )
    {
        return Some("jewel".to_string());
    }
    if is_tablet_text(base_type, item_class, None) {
        return Some("map.tablet".to_string());
    }
    if is_waystone_text(base_type, item_class, None) {
        return Some("map.waystone".to_string());
    }
    if cls.contains("relic") || cls.contains("sanctum") || base.ends_with(" relic") {
        return Some("sanctum.relic".to_string());
    }
    if cls.contains("quiver") || base.contains("quiver") {
        return Some("armour.quiver".to_string());
    }
    if cls.contains("buckler") || base.contains("buckler") {
        return Some("armour.buckler".to_string());
    }
    if cls.contains("shield") || base.contains("shield") {
        return Some("armour.shield".to_string());
    }
    if cls.contains("focus") || cls.contains("foci") || base.ends_with(" focus") {
        return Some("armour.focus".to_string());
    }
    if cls.contains("helmet")
        || base.contains("tiara")
        || base.contains("helm")
        || base.contains("hood")
        || base.contains("crown")
        || base.contains("mask")
        || base.contains("circlet")
        || base.ends_with(" cap")
        || base.ends_with(" coif")
        || base.ends_with(" casque")
        || base.ends_with(" bascinet")
        || base.ends_with(" visage")
    {
        return Some("armour.helmet".to_string());
    }
    if cls.contains("body armour")
        || base.contains("regalia")
        || base.contains("vest")
        || base.contains("robe")
        || base.contains("cuirass")
        || base.contains("jacket")
        || base.contains("coat")
        || base.contains("plate")
        || base.contains("raiment")
        || base.contains("garb")
        || base.contains("mantle")
        || base.contains("tunic")
        || base.contains("brigandine")
        || base.contains("doublet")
        || base.contains("hauberk")
        || base.contains("jerkin")
        || base.contains("shroud")
        || base.ends_with(" mail")
        || base.ends_with(" armour")
    {
        return Some("armour.chest".to_string());
    }
    if cls.contains("boot")
        || base.contains("shoes")
        || base.contains("boots")
        || base.contains("greaves")
        || base.contains("sandals")
        || base.contains("slippers")
        || base.contains("sabatons")
        || base.contains("leggings")
    {
        return Some("armour.boots".to_string());
    }
    if cls.contains("glove")
        || base.contains("gloves")
        || base.contains("gauntlets")
        || base.contains("mitts")
        || base.contains("bracers")
        || base.contains("wraps")
        || base.contains("cuffs")
    {
        return Some("armour.gloves".to_string());
    }
    if cls.contains("support gem") {
        return Some("gem.supportgem".to_string());
    }
    if cls.contains("meta gem") {
        return Some("gem.metagem".to_string());
    }
    if cls.contains("skill gem") || cls.contains("spirit gem") {
        return Some("gem.activegem".to_string());
    }
    if cls.contains("gem") || rarity.eq_ignore_ascii_case("Gem") {
        return Some("gem".to_string());
    }
    if full.contains("omen of") {
        return Some("currency.omen".to_string());
    }
    if full.contains("soul core") {
        return Some("currency.soulcore".to_string());
    }
    if base.contains("idol")
        && (cls.is_empty() || cls.contains("currency") || cls.contains("socketable") || cls.contains("idol"))
    {
        return Some("currency.idol".to_string());
    }
    if base.contains("rune")
        && !base.contains("runemastered")
        && !base.contains("runeforged")
        && (cls.is_empty() || cls.contains("currency") || cls.contains("socketable") || cls.contains("rune"))
    {
        return Some("currency.rune".to_string());
    }
    if cls.contains("currency") || rarity.eq_ignore_ascii_case("Currency") {
        return Some("currency".to_string());
    }
    None
}

pub fn item_class_from_trade_category(tc: &str) -> &'static str {
    match tc {
        "weapon.spear" => "Spears",
        "weapon.sceptre" => "Sceptres",
        "weapon.bow" => "Bows",
        "weapon.crossbow" => "Crossbows",
        "weapon.warstaff" => "Quarterstaves",
        "weapon.staff" => "Staves",
        "weapon.wand" => "Wands",
        "weapon.onesword" => "One Hand Swords",
        "weapon.twosword" => "Two Hand Swords",
        "weapon.oneaxe" => "One Hand Axes",
        "weapon.twoaxe" => "Two Hand Axes",
        "weapon.onemace" => "One Hand Maces",
        "weapon.twomace" => "Two Hand Maces",
        "weapon.dagger" => "Daggers",
        "weapon.claw" => "Claws",
        "weapon.flail" => "Flails",
        "weapon.talisman" => "Talismans",
        "weapon.trap" => "Traps",
        "armour.helmet" => "Helmets",
        "armour.chest" => "Body Armours",
        "armour.gloves" => "Gloves",
        "armour.boots" => "Boots",
        "armour.shield" => "Shields",
        "armour.buckler" => "Bucklers",
        "armour.focus" => "Foci",
        "armour.quiver" => "Quivers",
        "accessory.ring" => "Rings",
        "accessory.amulet" => "Amulets",
        "accessory.belt" => "Belts",
        "flask.charm" => "Charms",
        "flask.life" => "Life Flasks",
        "flask.mana" => "Mana Flasks",
        "flask" => "Flasks",
        "jewel" => "Jewels",
        "map.waystone" => "Waystones",
        "map.tablet" => "Tablets",
        "sanctum.relic" => "Relics",
        "map.fragment" | "map.bosskey" | "map.breachstone" => "Map Fragments",
        "gem" | "gem.activegem" | "gem.supportgem" | "gem.metagem" => "Gems",
        "currency" | "currency.omen" | "currency.rune" | "currency.soulcore" | "currency.idol" => {
            "Stackable Currency"
        }
        _ => "",
    }
}

pub fn ui_category_from_trade_category(tc: &str) -> &'static str {
    if tc.starts_with("weapon") {
        "Weapons"
    } else if tc.starts_with("armour") {
        "Armour"
    } else if tc.starts_with("accessory") {
        "Accessories"
    } else if tc.starts_with("flask") {
        "Flasks"
    } else if tc == "jewel" {
        "Jewels"
    } else if tc.starts_with("map") {
        "Waystones"
    } else if tc.starts_with("gem") {
        "Gems"
    } else if tc.starts_with("currency") {
        "Currency"
    } else {
        "Other"
    }
}

/// Sign-aware `-10%` roll relax math so positive bounds loosen downward (e.g. `100 -> 90`)
/// and negative bounds loosen further negative (e.g. `-8 -> -8.8`) for `min` filters,
/// while `max` filters loosen upward (`+10%` of `abs(val)`).
pub fn relax_filter_min(value: f64, pct: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let delta = value.abs() * pct;
    let relaxed = value - delta;
    if value.abs() >= 10.0 && (value.fract().abs() < 1e-6) {
        (relaxed + 1e-9).floor()
    } else {
        ((relaxed * 100.0) + 1e-9).floor() / 100.0
    }
}

pub fn relax_filter_max(value: f64, pct: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let delta = value.abs() * pct;
    let relaxed = value + delta;
    if value.abs() >= 10.0 && (value.fract().abs() < 1e-6) {
        (relaxed - 1e-9).ceil()
    } else {
        ((relaxed * 100.0) - 1e-9).ceil() / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split_sample_items(raw: &str) -> Vec<String> {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        let mut items = Vec::new();
        let mut current = String::new();
        for line in normalized.lines() {
            if line.trim().starts_with("Rarity:") && !current.trim().is_empty() {
                items.push(std::mem::take(&mut current));
            }
            if !line.trim().is_empty() || !current.is_empty() {
                current.push_str(line);
                current.push('\n');
            }
        }
        if !current.trim().is_empty() {
            items.push(current);
        }
        items
    }

    #[test]
    fn parses_all_21_real_poe2_items_from_samples_txt() {
        let raw = include_str!("../../../references/sample_items/Samples.txt");
        let chunks = split_sample_items(raw);
        assert_eq!(chunks.len(), 21, "expected 21 real PoE 2 items in Samples.txt");

        let parsed: Vec<ParsedPoe2Item> = chunks
            .iter()
            .enumerate()
            .map(|(idx, txt)| {
                parse_full_poe2_item(txt, None)
                    .unwrap_or_else(|e| panic!("failed to parse Samples.txt item #{}: {e}", idx + 1))
            })
            .collect();

        // #1 Golem Edge — Soaring Spear (Twice Corrupted, Bonded rune, fractured/desecrated/crafted)
        let spear1 = &parsed[0];
        assert_eq!(spear1.name, "Golem Edge");
        assert_eq!(spear1.base_type, "Soaring Spear");
        assert_eq!(spear1.rarity, "Rare");
        assert_eq!(spear1.trade_category.as_deref(), Some("weapon.spear"));
        assert_eq!(spear1.item_level, Some(81));
        assert_eq!(spear1.quality, Some(5));
        assert_eq!(spear1.sockets, Some(3));
        assert!(spear1.corrupted && spear1.twice_corrupted);
        let ws1 = spear1.weapon_stats.as_ref().expect("weapon stats");
        assert!((ws1.physical_dps - 153.83).abs() < 0.05, "got {}", ws1.physical_dps);
        assert!((ws1.attacks_per_second - 2.93).abs() < 1e-6);
        assert!(spear1.mods.iter().any(|m| m.group == "rune" && m.is_bonded));
        assert!(spear1.mods.iter().any(|m| m.group == "fractured"));
        assert!(spear1.mods.iter().any(|m| m.group == "desecrated"));
        assert!(spear1.mods.iter().any(|m| m.group == "crafted"));

        // #3 Blight Choker — Catalyst quality "(Defence Modifiers): +40%"
        let amulet = &parsed[2];
        assert_eq!(amulet.name, "Blight Choker");
        assert_eq!(amulet.base_type, "Gold Amulet");
        assert_eq!(amulet.quality, Some(40));
        assert_eq!(amulet.quality_type.as_deref(), Some("Defence Modifiers"));

        // #4 Morior Invictus — 5 sockets, 12 rune lines incl. 5 Bonded, Twice Corrupted
        let chest = &parsed[3];
        assert_eq!(chest.name, "Morior Invictus");
        assert_eq!(chest.rarity, "Unique");
        assert_eq!(chest.sockets, Some(5));
        assert!(chest.twice_corrupted);
        let def = chest.defense_stats.as_ref().expect("defense stats");
        assert_eq!(def.armour, Some(1024.0));
        assert_eq!(def.evasion, Some(942.0));
        assert_eq!(def.energy_shield, Some(290.0));
        assert_eq!(chest.mods.iter().filter(|m| m.is_bonded).count(), 5);

        // #7 Grim Edge — Akoyan Spear high pDPS
        let spear2 = &parsed[6];
        let ws2 = spear2.weapon_stats.as_ref().expect("grim edge dps");
        assert!((ws2.physical_dps - 722.4).abs() < 0.1, "got {}", ws2.physical_dps);
        assert_eq!(ws2.crit_chance, Some(11.98));

        // #8 Sacred Flame — Spirit: 100 + Grants Skill
        let sceptre = &parsed[7];
        assert_eq!(
            sceptre.defense_stats.as_ref().and_then(|d| d.spirit),
            Some(100.0)
        );
        assert_eq!(sceptre.granted_skills, vec!["Grants Skill: Level 18 Purity of Fire"]);

        // #10 Rune Goad — Runic Ward: 233
        let boots = &parsed[9];
        assert_eq!(boots.trade_category.as_deref(), Some("armour.boots"));
        let bdef = boots.defense_stats.as_ref().expect("boots def");
        assert_eq!(bdef.runic_ward, Some(233.0));
        assert_eq!(bdef.evasion, Some(126.0));
        assert_eq!(bdef.energy_shield, Some(38.0));

        // #12 Magic Charm base extraction
        let charm = &parsed[11];
        assert_eq!(charm.rarity, "Magic");
        assert_eq!(charm.base_type, "Dousing Charm");
        assert_eq!(charm.trade_category.as_deref(), Some("flask.charm"));
        assert_eq!(charm.mods.len(), 3); // 1 implicit + 2 explicit; flask charges NOT in mods!

        // #16 Controlled Metamorphosis — negative resistance + Limited to + Radius
        let cm = &parsed[15];
        assert_eq!(cm.limited_to, Some(1));
        assert_eq!(cm.radius.as_deref(), Some("Variable"));
        assert!(cm.mods.iter().any(|m| m.primary_value == Some(-8.0)));

        // #21 Damnation Hope — Time-Lost Emerald
        let tl = &parsed[20];
        assert_eq!(tl.base_type, "Time-Lost Emerald");
        assert_eq!(tl.radius.as_deref(), Some("Very Large"));
        assert_eq!(tl.mods.len(), 5);
    }

    #[test]
    fn parses_ctrl_alt_c_advanced_tiers_waystone_tablet_gem_and_currency() {
        let adv_raw = "\
Item Class: Spears
Rarity: Rare
Grim Edge
Akoyan Spear
--------
Quality: +24% (augmented)
Physical Damage: 311-592 (augmented)
Elemental Damage: 20-40 (augmented), 10-50 (augmented)
Critical Hit Chance: 11.98% (augmented)
Attacks per Second: 1.60
--------
Item Level: 82
--------
{ Fractured Suffix Modifier \"of Incision\" (Tier: 1) — Attack, Critical }
+4.98(4.5-5.0)% to Critical Hit Chance (fractured)
{ Prefix Modifier \"Merciless\" (Tier: 1) — Damage, Physical, Attack }
179(170-179)% increased Physical Damage
{ Prefix Modifier \"Flaring\" (Tier: 1) — Damage, Physical, Attack }
Adds 24(20-26) to 48(42-52) Physical Damage";

        let adv = parse_full_poe2_item(adv_raw, None).expect("parse ctrl+alt+c spear");
        let ws = adv.weapon_stats.as_ref().expect("weapon stats");
        assert!((ws.physical_dps - 722.4).abs() < 0.1);
        assert!((ws.elemental_dps - 96.0).abs() < 0.1);
        assert!((ws.total_dps - 818.4).abs() < 0.1);
        assert_eq!(adv.mods.len(), 3);
        assert_eq!(adv.mods[0].group, "fractured");
        assert_eq!(adv.mods[0].tier, Some(1));
        assert_eq!(adv.mods[0].affix_kind.as_deref(), Some("Suffix"));
        assert_eq!(adv.mods[0].text, "+4.98% to Critical Hit Chance");
        assert_eq!(adv.mods[0].roll_ranges[0], ModRollRange { min: 4.5, max: 5.0 });
        assert_eq!(adv.mods[2].text, "Adds 24 to 48 Physical Damage");
        assert_eq!(adv.mods[2].primary_value, Some(36.0));
        assert_eq!(adv.mods[2].roll_ranges.len(), 2);

        let waystone_raw = "\
Item Class: Waystones
Rarity: Rare
Blighted Path
Waystone (Tier 15)
--------
Waystone Tier: 15
Revives Available: 2
Item Rarity: +92% (augmented)
Monster Pack Size: +28% (augmented)
Waystone Drop Chance: +210% (augmented)
--------
Item Level: 80
--------
Monsters deal 31% of Damage as Extra Fire
32% increased Monster Movement Speed";

        let ws_item = parse_full_poe2_item(waystone_raw, None).expect("parse waystone");
        assert_eq!(ws_item.trade_category.as_deref(), Some("map.waystone"));
        let w = ws_item.waystone_stats.as_ref().expect("waystone stats");
        assert_eq!(w.tier, Some(15));
        assert_eq!(w.revives, Some(2));
        assert_eq!(w.item_rarity, Some(92.0));
        assert_eq!(w.pack_size, Some(28.0));
        assert_eq!(w.waystone_drop_chance, Some(210.0));

        let gem_raw = "\
Item Class: Skill Gems
Rarity: Gem
Lightning Spear
--------
Level: 20 (Max)
Quality: +20% (augmented)
Gem Sockets: 5
--------
Corrupted";
        let gem = parse_full_poe2_item(gem_raw, None).expect("parse gem");
        assert_eq!(gem.rarity, "Gem");
        assert_eq!(gem.gem_level, Some(20));
        assert_eq!(gem.quality, Some(20));
        assert_eq!(gem.gem_sockets, Some(5));
        assert!(gem.corrupted);
    }

    #[test]
    fn relax_filter_math_is_sign_aware() {
        assert_eq!(relax_filter_min(100.0, 0.10), 90.0);
        assert_eq!(relax_filter_min(4.98, 0.10), 4.48);
        // Negative stat (-8% all res) relaxes LOOSER (-8.8%), never tighter (-7.2%)!
        assert!((relax_filter_min(-8.0, 0.10) - (-8.8)).abs() < 1e-6);
        assert_eq!(relax_filter_max(50.0, 0.10), 55.0);
        assert!((relax_filter_max(-8.0, 0.10) - (-7.2)).abs() < 1e-6);
    }

    #[test]
    fn projects_q20_for_armours_and_martial_weapons_with_strict_guards() {
        // 1. 0% Quality uncorrupted ES chest: 500 ES -> 600 ES Q20 (raw preserved in properties & defense.energy_shield)
        let chest_0 = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Rare\nAstral Shroud\nFlowing Raiment\n--------\nEnergy Shield: 500 (augmented)\n--------\nItem Level: 82",
            None,
        )
        .unwrap();
        let d0 = chest_0.defense_stats.as_ref().unwrap();
        assert!(d0.q20_applied);
        assert_eq!(d0.energy_shield, Some(500.0));
        assert_eq!(d0.energy_shield_q20, Some(600.0));
        assert_eq!(d0.effective_energy_shield(), Some(600.0));
        assert!(chest_0.rich_meta.properties.iter().any(|p| p == "Energy Shield: 500 (augmented)"));

        // 2. 10% Quality uncorrupted Armour/Evasion piece: 550 -> 600 Q20
        let helm_10 = parse_full_poe2_item(
            "Item Class: Helmets\nRarity: Rare\nIron Visage\nBarbute Helm\n--------\nQuality: +10% (augmented)\nArmour: 550 (augmented)\nEvasion Rating: 550 (augmented)\n--------\nItem Level: 81",
            None,
        )
        .unwrap();
        let d10 = helm_10.defense_stats.as_ref().unwrap();
        assert!(d10.q20_applied);
        assert_eq!(d10.armour, Some(550.0));
        assert_eq!(d10.armour_q20, Some(600.0));
        assert_eq!(d10.evasion, Some(550.0));
        assert_eq!(d10.evasion_q20, Some(600.0));

        // 3. 0% Quality Runic Ward armour: 448 AR / 126 Ward -> 538 AR / 151 Ward (Block & Spirit untouched)
        let shield_0 = parse_full_poe2_item(
            "Item Class: Shields\nRarity: Rare\nRunic Wall\nTower Shield\n--------\nBlock chance: 26%\nArmour: 448 (augmented)\nRunic Ward: 126 (augmented)\nSpirit: 40\n--------\nItem Level: 80",
            None,
        )
        .unwrap();
        let ds = shield_0.defense_stats.as_ref().unwrap();
        assert!(ds.q20_applied);
        assert_eq!(ds.armour_q20, Some(538.0));
        assert_eq!(ds.runic_ward_q20, Some(151.0));
        assert_eq!(ds.block_chance, Some(26.0));
        assert_eq!(ds.spirit, Some(40.0));

        // 4. 23% Exceptional Quality piece -> unchanged (never scaled down!)
        let chest_23 = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Rare\nExceptional Vest\nFlowing Raiment\n--------\nQuality: +23% (augmented)\nEnergy Shield: 700 (augmented)\n--------\nItem Level: 84",
            None,
        )
        .unwrap();
        let d23 = chest_23.defense_stats.as_ref().unwrap();
        assert!(!d23.q20_applied);
        assert_eq!(d23.energy_shield_q20, None);
        assert_eq!(d23.effective_energy_shield(), Some(700.0));

        // 5. 0% Quality Corrupted / Twice Corrupted / Mirrored pieces -> unchanged (never scaled up!)
        for tag in ["Corrupted", "Twice Corrupted", "Mirrored"] {
            let item = parse_full_poe2_item(
                &format!(
                    "Item Class: Body Armours\nRarity: Rare\nLocked Plate\nFull Plate\n--------\nArmour: 500 (augmented)\n--------\nItem Level: 82\n--------\n{tag}"
                ),
                None,
            )
            .unwrap();
            let d = item.defense_stats.as_ref().unwrap();
            assert!(!d.q20_applied, "{tag} armour must NOT scale to Q20");
            assert_eq!(d.armour_q20, None);
            assert_eq!(d.effective_armour(), Some(500.0));
        }

        // 6. 0% Quality uncorrupted Bow (Phys + Ele): only Physical DPS scales ×1.20; eDPS untouched!
        let bow_0 = parse_full_poe2_item(
            "Item Class: Bows\nRarity: Rare\nStorm String\nWarmonger Bow\n--------\nPhysical Damage: 97-146 (augmented)\nElemental Damage: 3-90 (augmented)\nAttacks per Second: 1.20\n--------\nItem Level: 80",
            None,
        )
        .unwrap();
        let w0 = bow_0.weapon_stats.as_ref().unwrap();
        assert!(w0.q20_applied);
        assert_eq!(w0.physical_dps, 145.8);
        assert_eq!(w0.elemental_dps, 55.8);
        assert_eq!(w0.physical_dps_q20, Some(174.96));
        assert_eq!(w0.total_dps_q20, Some(230.76));

        // 7. 10% Quality uncorrupted Spear -> 550 pDPS -> 600 pDPS Q20
        let spear_10 = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nKeen Lance\nAkoyan Spear\n--------\nQuality: +10% (augmented)\nPhysical Damage: 250-300 (augmented)\nAttacks per Second: 2.00\n--------\nItem Level: 82",
            None,
        )
        .unwrap();
        let w10 = spear_10.weapon_stats.as_ref().unwrap();
        assert!(w10.q20_applied);
        assert_eq!(w10.physical_dps, 550.0);
        assert_eq!(w10.physical_dps_q20, Some(600.0));
        assert_eq!(w10.total_dps_q20, Some(600.0));

        // 8. 24% Exceptional Spear & 0% Corrupted Spear -> unchanged
        let spear_24 = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nGilded Lance\nAkoyan Spear\n--------\nQuality: +24% (augmented)\nPhysical Damage: 250-300 (augmented)\nAttacks per Second: 2.00\n--------\nItem Level: 82",
            None,
        )
        .unwrap();
        assert!(!spear_24.weapon_stats.as_ref().unwrap().q20_applied);
        assert_eq!(spear_24.weapon_stats.as_ref().unwrap().physical_dps_q20, None);

        let spear_corr = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nVaal Lance\nAkoyan Spear\n--------\nPhysical Damage: 250-300 (augmented)\nAttacks per Second: 2.00\n--------\nItem Level: 82\n--------\nCorrupted",
            None,
        )
        .unwrap();
        assert!(!spear_corr.weapon_stats.as_ref().unwrap().q20_applied);
        assert_eq!(spear_corr.weapon_stats.as_ref().unwrap().physical_dps_q20, None);
    }

    #[test]
    fn parses_unidentified_unique_rare_tiered_and_skips_q20_projection() {
        // 1. Unidentified Unique Diamond (1 header line -> base_type="Diamond", name="")
        let unid_diamond = parse_full_poe2_item(
            "Item Class: Jewels\nRarity: Unique\nDiamond\n--------\nItem Level: 80\n--------\nUnidentified",
            None,
        )
        .expect("parse unidentified diamond");
        assert!(unid_diamond.unidentified);
        assert_eq!(unid_diamond.unidentified_tier, None);
        assert_eq!(unid_diamond.rarity, "Unique");
        assert_eq!(unid_diamond.base_type, "Diamond");
        assert_eq!(unid_diamond.name, "");
        assert_eq!(unid_diamond.item_level, Some(80));

        // 2. Unidentified Unique Heavy Belt (1 header line + implicit mod)
        let unid_belt = parse_full_poe2_item(
            "Item Class: Belts\nRarity: Unique\nHeavy Belt\n--------\nRequires: Level 50\n--------\nItem Level: 82\n--------\n+26 to Strength (implicit)\n--------\nUnidentified",
            None,
        )
        .expect("parse unidentified heavy belt");
        assert!(unid_belt.unidentified);
        assert_eq!(unid_belt.name, "");
        assert_eq!(unid_belt.base_type, "Heavy Belt");
        assert_eq!(unid_belt.mods.len(), 1);
        assert_eq!(unid_belt.mods[0].group, "implicit");

        // 3. Unidentified Tiered Rare forms: header `(Tier 5)`, `Unidentified (Tier 4)`, `Unidentified Tier: 3`
        let tiered_hdr = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nSapphire Ring (Tier 5)\n--------\nItem Level: 81\n--------\n+25% to Cold Resistance (implicit)\n--------\nUnidentified",
            None,
        )
        .expect("parse tiered header rare");
        assert!(tiered_hdr.unidentified);
        assert_eq!(tiered_hdr.base_type, "Sapphire Ring");
        assert_eq!(tiered_hdr.unidentified_tier, Some(5));

        let tiered_line = parse_full_poe2_item(
            "Item Class: Belts\nRarity: Rare\nHeavy Belt\n--------\nItem Level: 80\n--------\nUnidentified (Tier 4)",
            None,
        )
        .expect("parse unidentified (tier 4)");
        assert!(tiered_line.unidentified);
        assert_eq!(tiered_line.unidentified_tier, Some(4));

        let tiered_prop = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nAkoyan Spear\n--------\nPhysical Damage: 250-300\nAttacks per Second: 2.00\nUnidentified Tier: 3\n--------\nItem Level: 80",
            None,
        )
        .expect("parse unidentified tier property");
        assert!(tiered_prop.unidentified);
        assert_eq!(tiered_prop.unidentified_tier, Some(3));
        // Q20 guard: unidentified martial weapon MUST NOT project Q20!
        assert!(!tiered_prop.weapon_stats.as_ref().unwrap().q20_applied);
        assert_eq!(tiered_prop.weapon_stats.as_ref().unwrap().physical_dps_q20, None);

        // 4. Q20 guard on unidentified armour vs identified uncorrupted Unique armour
        let unid_chest = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Unique\nFlowing Raiment\n--------\nEnergy Shield: 500\n--------\nItem Level: 82\n--------\nUnidentified",
            None,
        )
        .expect("parse unidentified unique armour");
        assert!(unid_chest.unidentified);
        assert_eq!(unid_chest.name, "");
        assert!(!unid_chest.defense_stats.as_ref().unwrap().q20_applied);
        assert_eq!(unid_chest.defense_stats.as_ref().unwrap().energy_shield_q20, None);

        let id_unique_chest = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Unique\nMorior Invictus\nGrand Regalia\n--------\nArmour: 500 (augmented)\n--------\nItem Level: 82",
            None,
        )
        .expect("parse identified uncorrupted unique armour");
        assert!(!id_unique_chest.unidentified);
        assert!(id_unique_chest.defense_stats.as_ref().unwrap().q20_applied);
        assert_eq!(id_unique_chest.defense_stats.as_ref().unwrap().armour_q20, Some(600.0));
    }

    #[test]
    fn utf8_multibyte_property_lines_never_panic_in_prefix_strip() {
        // P1-1: Cyrillic/Turkish/em-dash lines where byte 13 ("Block chance:".len()) splits a char
        assert_eq!(strip_prefix_ignore_ascii_case("Уклонение: 500", "Block chance:"), None);
        assert_eq!(strip_prefix_ignore_ascii_case("Hasar Türü: ğşüöç", "Block chance:"), None);
        assert_eq!(strip_prefix_ignore_ascii_case("Damage: 120—240", "Block chance:"), None);
        assert_eq!(
            strip_prefix_ignore_ascii_case("Block Chance: 32%", "Block chance:"),
            Some(" 32%")
        );

        let raw = "Item Class: Shields\nRarity: Rare\nAegis Guard\nTower Shield\n--------\nУклонение: 500\nHasar Türü: ğşüöç\nDamage: 120—240\n--------\nItem Level: 80";
        let parsed = parse_full_poe2_item(raw, None).expect("parse item with utf-8 property lines");
        assert_eq!(parsed.base_type, "Tower Shield");
    }
}
