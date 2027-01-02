use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::clipboard::{
    global_trade2_search_origin_for_locale, infer_item_category, unsupported_search_message,
    ClientLocale, ParsedPoe2Item, RichItemMetadata,
};
use crate::economy::normalize::resolve_icon_url;
use crate::economy::types::CurrencyRates;
use crate::error::{AppError, AppResult};
use crate::merchant::client::{clean_poe2_markup, extract_str_array, format_poe_kv_array};
use crate::merchant::convert_price_to_ex_div;
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::trade::combined_mods::{
    build_trade2_combined_stat_group, is_genuine_auth_trade_error, CombinedModFilter,
};

/// Maximum listings fetched per live price check when signed in (`POESESSID`: 2 fetch chunks × 10).
const MAX_PRICE_CHECK_LISTINGS_AUTH: usize = 20;
/// Maximum listings fetched per live price check when unauthenticated (1 fetch chunk × 10 = half latency & rate-limit burn).
const MAX_PRICE_CHECK_LISTINGS_UNAUTH: usize = 10;
/// Maximum rate-limit wait we silently absorb on an interactive Price Check before returning
/// a clean player-facing countdown instead of holding `"Searching..."` open.
const INTERACTIVE_MAX_RATE_LIMIT_WAIT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckModFilter {
    pub stat_id: String,
    #[serde(default)]
    pub explicit_stat_id: Option<String>,
    #[serde(default)]
    pub use_explicit_stat: bool,
    pub enabled: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<serde_json::Value>,
    #[serde(default)]
    pub value_capability: crate::clipboard::StatValueCapability,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous_matches: Vec<crate::clipboard::StatAlternativeMatch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stat_options: Vec<crate::clipboard::StatOptionEntry>,
    #[serde(default)]
    pub source_mod_index: Option<usize>,
    #[serde(default)]
    pub is_fractured_twin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckFilterState {
    pub match_base_type: bool,
    pub rarity_filter: Option<String>, // None | "unique" | "rare" | "nonunique" | ...
    pub min_item_level: Option<i32>,
    #[serde(default)]
    pub max_item_level: Option<i32>,
    #[serde(default)]
    pub min_requires_level: Option<i32>,
    #[serde(default)]
    pub max_requires_level: Option<i32>,
    pub min_quality: Option<i32>,
    #[serde(default)]
    pub max_quality: Option<i32>,
    pub min_dps: Option<f64>,
    #[serde(default)]
    pub max_dps: Option<f64>,
    pub min_pdps: Option<f64>,
    #[serde(default)]
    pub max_pdps: Option<f64>,
    pub min_edps: Option<f64>,
    #[serde(default)]
    pub max_edps: Option<f64>,
    #[serde(default)]
    pub min_aps: Option<f64>,
    #[serde(default)]
    pub max_aps: Option<f64>,
    #[serde(default)]
    pub min_crit: Option<f64>,
    #[serde(default)]
    pub max_crit: Option<f64>,
    pub min_armour: Option<f64>,
    #[serde(default)]
    pub max_armour: Option<f64>,
    pub min_evasion: Option<f64>,
    #[serde(default)]
    pub max_evasion: Option<f64>,
    pub min_energy_shield: Option<f64>,
    #[serde(default)]
    pub max_energy_shield: Option<f64>,
    pub min_runic_ward: Option<f64>,
    #[serde(default)]
    pub max_runic_ward: Option<f64>,
    pub min_block: Option<f64>,
    #[serde(default)]
    pub max_block: Option<f64>,
    pub min_spirit: Option<f64>,
    #[serde(default)]
    pub max_spirit: Option<f64>,
    pub min_sockets: Option<u32>,
    #[serde(default)]
    pub max_sockets: Option<u32>,
    pub min_waystone_tier: Option<u32>,
    #[serde(default)]
    pub max_waystone_tier: Option<u32>,
    pub min_waystone_revives: Option<u32>,
    #[serde(default)]
    pub max_waystone_revives: Option<u32>,
    pub min_waystone_iir: Option<f64>,
    #[serde(default)]
    pub max_waystone_iir: Option<f64>,
    pub min_waystone_pack_size: Option<f64>,
    #[serde(default)]
    pub max_waystone_pack_size: Option<f64>,
    #[serde(default)]
    pub min_waystone_monster_rarity: Option<f64>,
    #[serde(default)]
    pub max_waystone_monster_rarity: Option<f64>,
    #[serde(default)]
    pub min_waystone_monster_effectiveness: Option<f64>,
    #[serde(default)]
    pub max_waystone_monster_effectiveness: Option<f64>,
    #[serde(default)]
    pub min_waystone_drop_chance: Option<f64>,
    #[serde(default)]
    pub max_waystone_drop_chance: Option<f64>,
    #[serde(default)]
    pub max_gem_level: Option<u32>,
    #[serde(default)]
    pub max_gem_sockets: Option<u32>,
    #[serde(default = "default_any_tri_state")]
    pub sanctified: String,
    #[serde(default = "default_any_tri_state")]
    pub mirrored: String,
    pub min_gem_level: Option<u32>,
    pub min_gem_sockets: Option<u32>,
    /// `"any" | "no" | "yes"`
    pub corrupted: String,
    /// `"any" | "no" | "yes"`
    pub twice_corrupted: String,
    /// `"any" | "no" | "yes"` (emitted when present in trade2/data/filters misc_filters)
    #[serde(default = "default_any_tri_state")]
    pub fractured: String,
    /// `"any" | "no" | "yes"` (`"yes"` -> `identified: "true"`, `"no"` -> `identified: "false"`)
    #[serde(default = "default_any_tri_state")]
    pub identified: String,
    #[serde(default)]
    pub min_unidentified_tier: Option<u32>,
    #[serde(default)]
    pub max_unidentified_tier: Option<u32>,
    /// `"available" | "securable" | "onlineleague" | "any"`
    pub sale_mode: String,
    /// Verified `trade_filters.filters.indexed.option`: `None | "1hour" | "1day" | "1week"`
    #[serde(default)]
    pub listed_age: Option<String>,
    #[serde(default)]
    pub mods: Vec<PriceCheckModFilter>,
    #[serde(default)]
    pub combined_mods: Vec<CombinedModFilter>,
}

impl Default for PriceCheckFilterState {
    fn default() -> Self {
        Self {
            match_base_type: true,
            rarity_filter: None,
            min_item_level: None,
            max_item_level: None,
            min_requires_level: None,
            max_requires_level: None,
            min_quality: None,
            max_quality: None,
            min_dps: None,
            max_dps: None,
            min_pdps: None,
            max_pdps: None,
            min_edps: None,
            max_edps: None,
            min_aps: None,
            max_aps: None,
            min_crit: None,
            max_crit: None,
            min_armour: None,
            max_armour: None,
            min_evasion: None,
            max_evasion: None,
            min_energy_shield: None,
            max_energy_shield: None,
            min_runic_ward: None,
            max_runic_ward: None,
            min_block: None,
            max_block: None,
            min_spirit: None,
            max_spirit: None,
            min_sockets: None,
            max_sockets: None,
            min_waystone_tier: None,
            max_waystone_tier: None,
            min_waystone_revives: None,
            max_waystone_revives: None,
            min_waystone_iir: None,
            max_waystone_iir: None,
            min_waystone_pack_size: None,
            max_waystone_pack_size: None,
            min_waystone_monster_rarity: None,
            max_waystone_monster_rarity: None,
            min_waystone_monster_effectiveness: None,
            max_waystone_monster_effectiveness: None,
            min_waystone_drop_chance: None,
            max_waystone_drop_chance: None,
            max_gem_level: None,
            max_gem_sockets: None,
            sanctified: default_any_tri_state(),
            mirrored: default_any_tri_state(),
            min_gem_level: None,
            min_gem_sockets: None,
            corrupted: "any".to_string(),
            twice_corrupted: "any".to_string(),
            fractured: "any".to_string(),
            identified: "any".to_string(),
            min_unidentified_tier: None,
            max_unidentified_tier: None,
            sale_mode: "available".to_string(),
            listed_age: None,
            mods: Vec::new(),
            combined_mods: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckSearchRequest {
    pub league: String,
    pub parsed_item: ParsedPoe2Item,
    pub filters: PriceCheckFilterState,
    #[serde(default = "default_save_history")]
    pub save_history: bool,
    #[serde(default)]
    pub source_locale: ClientLocale,
}

fn default_save_history() -> bool {
    true
}

fn default_any_tri_state() -> String {
    "any".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckStats {
    pub min_exalt: Option<f64>,
    pub p25_exalt: Option<f64>,
    pub median_exalt: Option<f64>,
    pub p75_exalt: Option<f64>,
    pub max_exalt: Option<f64>,
    pub mean_exalt: Option<f64>,
    pub min_divine: Option<f64>,
    pub p25_divine: Option<f64>,
    pub median_divine: Option<f64>,
    pub p75_divine: Option<f64>,
    pub max_divine: Option<f64>,
    pub mean_divine: Option<f64>,
    pub divine_to_exalt: Option<f64>,
    pub priced_count: usize,
    #[serde(default)]
    pub excluded_outlier_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ListingGroupScore {
    pub group_index: usize,
    pub active_weight_ordinal: usize,
    pub score: Option<f64>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_sum: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_item_total: Option<f64>,
    #[serde(default)]
    pub has_stacked_overlap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeListingRow {
    pub id: String,
    #[serde(default)]
    pub item_name: String,
    #[serde(default)]
    pub base_type: String,
    #[serde(default)]
    pub rarity: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub value_exalt: Option<f64>,
    pub value_divine: Option<f64>,
    pub indexed_at: String,
    pub account_name: String,
    pub online_status: Option<String>,
    pub is_merchant: bool,
    pub gold_fee: Option<i64>,
    pub whisper: Option<String>,
    pub item_level: Option<i32>,
    pub item_quality: Option<i32>,
    #[serde(default)]
    pub socket_count: Option<usize>,
    pub corrupted: bool,
    pub twice_corrupted: bool,
    pub icon_url: String,
    #[serde(default)]
    pub weighted_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_score_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_group_scores: Option<Vec<ListingGroupScore>>,
    pub item_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckSearchResponse {
    pub league: String,
    pub query_id: String,
    pub trade_url: String,
    pub total_matches: usize,
    pub fetched_count: usize,
    pub stats: PriceCheckStats,
    pub listings: Vec<TradeListingRow>,
    pub resolved_icon_url: String,
    pub query_json: String,
    pub warning: Option<String>,
    #[serde(default)]
    pub rate_limited: bool,
    #[serde(default)]
    pub retry_after_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TradeSearchApiResponse {
    id: String,
    #[serde(default)]
    result: Vec<String>,
    #[serde(default)]
    total: usize,
}

#[derive(Debug, Deserialize)]
struct TradeFetchApiResponse {
    #[serde(default)]
    result: Vec<Option<Value>>,
}

/// Resolved filter keys from live `GET /api/trade2/data/filters` (`misc_filters` + `map_filters`).
#[derive(Debug, Clone, Copy)]
pub struct MiscFilterSchemaKeys<'a> {
    pub fractured: Option<&'a str>,
    pub identified: Option<&'a str>,
    pub unidentified_tier: Option<&'a str>,
    pub supported_map_filters: Option<&'a HashSet<String>>,
    pub supported_misc_filters: Option<&'a HashSet<String>>,
}

impl MiscFilterSchemaKeys<'_> {
    pub fn validate(&self, f: &PriceCheckFilterState) -> AppResult<()> {
        validate_price_check_filters(f, self.supported_map_filters)?;
        for (key, value) in [("sanctified", &f.sanctified), ("mirrored", &f.mirrored)] {
            if value != "any" && (!matches!(value.as_str(), "yes" | "no")
                || !self.supported_misc_filters.is_some_and(|ids| ids.contains(key)))
            {
                return Err(AppError::InvalidInput(format!("The {key} filter is unavailable.")));
            }
        }
        if f.fractured != "any" && self.fractured.is_none() && self.supported_misc_filters.is_some() {
            return Err(AppError::InvalidInput("The fractured filter is unavailable.".into()));
        }
        Ok(())
    }
}

impl Default for MiscFilterSchemaKeys<'_> {
    fn default() -> Self {
        Self {
            fractured: None,
            identified: Some("identified"),
            unidentified_tier: Some("unidentified_tier"),
            supported_map_filters: None,
            supported_misc_filters: None,
        }
    }
}

/// Validates all 7 Waystone `map_filters` bounds before search dispatch:
/// rejects NaN, Infinite, negative percentages, or inverted (`min > max`) ranges.
/// Explicit `0` (e.g. `max_waystone_revives: Some(0)`) is strictly permitted.
pub fn validate_waystone_map_filters(f: &PriceCheckFilterState) -> AppResult<()> {
    let check_u32 = |label: &str, lo: Option<u32>, hi: Option<u32>| -> AppResult<()> {
        if let (Some(a), Some(b)) = (lo, hi) {
            if a > b {
                return Err(AppError::InvalidInput(format!(
                    "Invalid {label} range: min ({a}) cannot exceed max ({b})."
                )));
            }
        }
        Ok(())
    };
    let check_f64 = |label: &str, lo: Option<f64>, hi: Option<f64>| -> AppResult<()> {
        if let Some(a) = lo {
            if !a.is_finite() || a < 0.0 {
                return Err(AppError::InvalidInput(format!(
                    "Invalid {label} minimum bound."
                )));
            }
        }
        if let Some(b) = hi {
            if !b.is_finite() || b < 0.0 {
                return Err(AppError::InvalidInput(format!(
                    "Invalid {label} maximum bound."
                )));
            }
        }
        if let (Some(a), Some(b)) = (lo, hi) {
            if a > b {
                return Err(AppError::InvalidInput(format!(
                    "Invalid {label} range: min ({a}) cannot exceed max ({b})."
                )));
            }
        }
        Ok(())
    };

    check_u32("Waystone Tier", f.min_waystone_tier, f.max_waystone_tier)?;
    check_u32("Waystone Revives", f.min_waystone_revives, f.max_waystone_revives)?;
    check_f64("Item Rarity", f.min_waystone_iir, f.max_waystone_iir)?;
    check_f64("Pack Size", f.min_waystone_pack_size, f.max_waystone_pack_size)?;
    check_f64(
        "Monster Rarity",
        f.min_waystone_monster_rarity,
        f.max_waystone_monster_rarity,
    )?;
    check_f64(
        "Monster Effectiveness",
        f.min_waystone_monster_effectiveness,
        f.max_waystone_monster_effectiveness,
    )?;
    check_f64(
        "Waystone Drop Chance",
        f.min_waystone_drop_chance,
        f.max_waystone_drop_chance,
    )?;
    Ok(())
}

/// Builds a live-verified PoE 2 `POST /api/trade2/search/poe2/{league}` JSON payload:
/// - **Unique:** sends canonical `name` (when known/disambiguated) + `type`, or `type` + `rarity: "unique"` when unnamed.
/// - **Rare / Normal:** NEVER sends `query.name`; sends `query.type` when `match_base_type` is true,
///   otherwise `type_filters.filters.category`.
/// - **Magic:** NEVER sends `query.name`; sends ONLY clean `base_type` (never affixes!).
/// - **Currency / Gem:** sends `query.type = base_type` (never `query.name`).
#[allow(dead_code)]
pub fn build_trade2_search_payload(req: &PriceCheckSearchRequest) -> Value {
    build_trade2_search_payload_inner(req, false, None)
}

pub fn build_trade2_search_payload_inner(
    req: &PriceCheckSearchRequest,
    force_combined_count_mode: bool,
    fractured_filter_key: Option<&str>,
) -> Value {
    build_trade2_search_payload_with_schema(
        req,
        force_combined_count_mode,
        MiscFilterSchemaKeys {
            fractured: fractured_filter_key,
            ..MiscFilterSchemaKeys::default()
        },
    )
}

/// Validates `PriceCheckFilterState` before any network request or rate-limit spend:
/// - Rejects non-finite or reversed numeric bounds (including Waystone & equipment ranges).
/// - Rejects enabled rows with blank/unresolved ambiguous stat IDs.
/// - Rejects missing or non-scalar `option` values on `OptionOnly` stats.
/// - Rejects explicitly configured `map_filters` keys absent from the active catalog schema.
pub fn validate_price_check_filters(
    f: &PriceCheckFilterState,
    supported_map_filters: Option<&HashSet<String>>,
) -> AppResult<()> {
    validate_waystone_map_filters(f)?;
    let invalid = |lo: Option<f64>, hi: Option<f64>, floor: f64| {
        lo.into_iter().chain(hi).any(|v| !v.is_finite() || v < floor)
            || matches!((lo, hi), (Some(a), Some(b)) if a > b)
    };
    let ranges = [
        (f.min_item_level.map(f64::from), f.max_item_level.map(f64::from), 1.0),
        (f.min_requires_level.map(f64::from), f.max_requires_level.map(f64::from), 1.0),
        (f.min_quality.map(f64::from), f.max_quality.map(f64::from), 0.0),
        (f.min_sockets.map(f64::from), f.max_sockets.map(f64::from), 0.0),
        (f.min_gem_level.map(f64::from), f.max_gem_level.map(f64::from), 1.0),
        (f.min_gem_sockets.map(f64::from), f.max_gem_sockets.map(f64::from), 0.0),
        (f.min_unidentified_tier.map(f64::from), f.max_unidentified_tier.map(f64::from), 1.0),
        (f.min_waystone_tier.map(f64::from), f.max_waystone_tier.map(f64::from), 1.0),
        (f.min_armour, f.max_armour, 0.0),
        (f.min_evasion, f.max_evasion, 0.0),
        (f.min_energy_shield, f.max_energy_shield, 0.0),
        (f.min_runic_ward, f.max_runic_ward, 0.0),
        (f.min_spirit, f.max_spirit, 0.0),
        (f.min_block, f.max_block, 0.0),
        (f.min_dps, f.max_dps, 0.0),
        (f.min_pdps, f.max_pdps, 0.0),
        (f.min_edps, f.max_edps, 0.0),
        (f.min_aps, f.max_aps, 0.0),
        (f.min_crit, f.max_crit, 0.0),
    ];
    if ranges.into_iter().any(|(lo, hi, floor)| invalid(lo, hi, floor)) {
        return Err(AppError::InvalidInput("Invalid property range.".into()));
    }
    if f.combined_mods.iter().filter(|c| c.enabled).any(|c| {
        if c.mode == "count" {
            c.per_stat_min.is_some_and(|v| !v.is_finite())
        } else {
            invalid(c.min, c.max, f64::NEG_INFINITY)
        }
    }) {
        return Err(AppError::InvalidInput("Invalid combined modifier range.".into()));
    }

    if let Some(supported) = supported_map_filters {
        let map_checks: [(&str, &str, bool); 7] = [
            (
                "map_tier",
                "Waystone Tier",
                f.min_waystone_tier.is_some() || f.max_waystone_tier.is_some(),
            ),
            (
                "map_revives",
                "Waystone Revives",
                f.min_waystone_revives.is_some() || f.max_waystone_revives.is_some(),
            ),
            (
                "map_iir",
                "Waystone Item Rarity",
                f.min_waystone_iir.is_some() || f.max_waystone_iir.is_some(),
            ),
            (
                "map_packsize",
                "Waystone Pack Size",
                f.min_waystone_pack_size.is_some() || f.max_waystone_pack_size.is_some(),
            ),
            (
                "map_rare_monsters",
                "Waystone Monster Rarity",
                f.min_waystone_monster_rarity.is_some() || f.max_waystone_monster_rarity.is_some(),
            ),
            (
                "map_magic_monsters",
                "Waystone Monster Effectiveness",
                f.min_waystone_monster_effectiveness.is_some()
                    || f.max_waystone_monster_effectiveness.is_some(),
            ),
            (
                "map_bonus",
                "Waystone Drop Chance",
                f.min_waystone_drop_chance.is_some() || f.max_waystone_drop_chance.is_some(),
            ),
        ];
        for (key, label, is_set) in map_checks {
            if is_set && !supported.contains(key) {
                return Err(AppError::InvalidInput(format!(
                    "{label} filter is unavailable in the active trade catalog."
                )));
            }
        }
    }

    let covered_members: HashSet<usize> = f
        .combined_mods
        .iter()
        .filter(|cf| cf.enabled && (!cf.stat_entries.is_empty() || cf.pseudo_stat_id.is_some()))
        .flat_map(|cf| cf.member_mod_indices.iter().copied())
        .collect();

    for mf in &f.mods {
        if !mf.enabled {
            continue;
        }
        if let Some(src_idx) = mf.source_mod_index {
            if covered_members.contains(&src_idx) {
                continue;
            }
        }
        let chosen_id = if mf.use_explicit_stat {
            mf.explicit_stat_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(mf.stat_id.as_str())
        } else {
            mf.stat_id.as_str()
        };
        if chosen_id.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "Resolve or disable ambiguous modifiers before searching.".to_string(),
            ));
        }
        if let Some(lo) = mf.min {
            if !lo.is_finite() {
                return Err(AppError::InvalidInput(
                    "Invalid modifier minimum bound.".to_string(),
                ));
            }
        }
        if let Some(hi) = mf.max {
            if !hi.is_finite() {
                return Err(AppError::InvalidInput(
                    "Invalid modifier maximum bound.".to_string(),
                ));
            }
        }
        if let (Some(lo), Some(hi)) = (mf.min, mf.max) {
            if lo > hi {
                return Err(AppError::InvalidInput(format!(
                    "Invalid modifier range: min ({lo}) cannot exceed max ({hi})."
                )));
            }
        }
        if let Some(ref opt) = mf.option {
            if !(opt.is_string() || opt.is_number()) {
                return Err(AppError::InvalidInput(
                    "Unsupported modifier option value type.".to_string(),
                ));
            }
            if let Some(s) = opt.as_str() {
                if s.trim().is_empty() {
                    return Err(AppError::InvalidInput(
                        "Select a valid modifier option before searching.".to_string(),
                    ));
                }
            }
            if !mf.stat_options.is_empty() && !mf.stat_options.iter().any(|o| &o.id == opt) {
                return Err(AppError::InvalidInput(
                    "Selected modifier option is not in the active trade catalog.".to_string(),
                ));
            }
        } else if mf.value_capability == crate::clipboard::StatValueCapability::OptionOnly {
            return Err(AppError::InvalidInput(
                "Select an option for the enabled modifier before searching.".to_string(),
            ));
        }
    }

    Ok(())
}

/// Canonical single-source stat-row builder used by BOTH enabled-only live Trade2 searches AND
/// include-disabled Complex Query exports. Honors `value_capability` strictly:
/// - `PresenceOnly` omits `value` entirely (no `min`/`max`/`option`).
/// - `Numeric` emits finite `min`/`max` (preserving `0`).
/// - `OptionOnly` emits declared scalar `value.option` (preserving original JSON number/string type including `0`).
/// - `NumericAndOption` emits both `value.option` and finite `min`/`max`.
pub fn build_price_check_stat_filter_row(
    mf: &PriceCheckModFilter,
    effectively_enabled: bool,
    include_disabled: bool,
) -> Option<Value> {
    if !effectively_enabled && !include_disabled {
        return None;
    }
    let chosen_id = if mf.use_explicit_stat {
        mf.explicit_stat_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(mf.stat_id.as_str())
    } else {
        mf.stat_id.as_str()
    }
    .trim();
    if chosen_id.is_empty() {
        return None;
    }

    let mut val_obj = serde_json::Map::new();
    let numeric_allowed = matches!(
        mf.value_capability,
        crate::clipboard::StatValueCapability::Numeric
            | crate::clipboard::StatValueCapability::NumericAndOption
    );
    let option_allowed = matches!(
        mf.value_capability,
        crate::clipboard::StatValueCapability::OptionOnly
            | crate::clipboard::StatValueCapability::NumericAndOption
    );

    if numeric_allowed {
        if let Some(min) = mf.min.filter(|v| v.is_finite()) {
            val_obj.insert("min".to_string(), json!(min));
        }
        if let Some(max) = mf.max.filter(|v| v.is_finite()) {
            val_obj.insert("max".to_string(), json!(max));
        }
    }
    if option_allowed {
        if let Some(ref opt) = mf.option {
            let valid_scalar = opt.is_number()
                || opt.as_str().is_some_and(|s| !s.trim().is_empty());
            if valid_scalar {
                val_obj.insert("option".to_string(), opt.clone());
            }
        }
    }

    let mut entry = serde_json::Map::new();
    entry.insert("id".to_string(), json!(chosen_id));
    if !val_obj.is_empty() {
        entry.insert("value".to_string(), Value::Object(val_obj));
    }
    entry.insert("disabled".to_string(), json!(!effectively_enabled));
    Some(Value::Object(entry))
}

pub fn build_trade2_search_payload_with_schema(
    req: &PriceCheckSearchRequest,
    force_combined_count_mode: bool,
    misc_keys: MiscFilterSchemaKeys<'_>,
) -> Value {
    build_trade2_search_payload_with_options(req, force_combined_count_mode, misc_keys, false)
}

pub fn build_trade2_search_payload_with_options(
    req: &PriceCheckSearchRequest,
    force_combined_count_mode: bool,
    misc_keys: MiscFilterSchemaKeys<'_>,
    include_disabled_mods: bool,
) -> Value {
    let item = &req.parsed_item;
    let f = &req.filters;
    let mut query = serde_json::Map::new();

    let status_opt = match f.sale_mode.as_str() {
        "securable" => "securable",
        "onlineleague" => "onlineleague",
        "online" => "online",
        "any" => "any",
        _ => "available",
    };
    query.insert("status".to_string(), json!({ "option": status_opt }));

    let is_unique = item.rarity.eq_ignore_ascii_case("Unique");
    let is_currency_or_gem =
        item.rarity.eq_ignore_ascii_case("Currency") || item.rarity.eq_ignore_ascii_case("Gem");

    if is_unique {
        if !item.name.trim().is_empty() {
            query.insert("name".to_string(), json!(item.name.trim()));
        }
        if !item.base_type.trim().is_empty() {
            if let Some(disc) = item.disc.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                query.insert(
                    "type".to_string(),
                    json!({ "option": item.base_type.trim(), "discriminator": disc }),
                );
            } else {
                query.insert("type".to_string(), json!(item.base_type.trim()));
            }
        }
    } else if is_currency_or_gem {
        let target = if !item.base_type.trim().is_empty() {
            item.base_type.trim()
        } else {
            item.name.trim()
        };
        if !target.is_empty() {
            query.insert("type".to_string(), json!(target));
        }
    } else if f.match_base_type && !item.base_type.trim().is_empty() {
        // Rare / Magic / Normal with Exact Base: NEVER send `query.name`!
        query.insert("type".to_string(), json!(item.base_type.trim()));
    }

    // Defensive mutual exclusion: never emit individual member mods that are covered by an
    // enabled combined/merged row (prevents duplicate implicit/explicit over-constraining).
    let covered_members: HashSet<usize> = f
        .combined_mods
        .iter()
        .filter(|cf| cf.enabled && (!cf.stat_entries.is_empty() || cf.pseudo_stat_id.is_some()))
        .flat_map(|cf| cf.member_mod_indices.iter().copied())
        .collect();

    // Stat filters (`and` group) — single unified row builder for live POST and editor export
    let mut stat_filters: Vec<Value> = Vec::new();
    for mf in &f.mods {
        let covered = mf
            .source_mod_index
            .is_some_and(|src_idx| covered_members.contains(&src_idx));
        let effectively_enabled = mf.enabled && !covered;
        if let Some(row) =
            build_price_check_stat_filter_row(mf, effectively_enabled, include_disabled_mods)
        {
            stat_filters.push(row);
        }
    }

    // Emit official `pseudo.pseudo_*` totals (and single-group same-stat merges) directly into
    // `stats[0]` (`and`) so both logged-in and anonymous users get accurate Implicit + Explicit
    // totals with zero complexity overhead; fall back to `weight`/`count` groups otherwise.
    let mut extra_groups: Vec<Value> = Vec::new();
    for cf in &f.combined_mods {
        if (!cf.enabled && !include_disabled_mods)
            || (cf.stat_entries.is_empty() && cf.pseudo_stat_id.is_none())
        {
            continue;
        }
        let direct_stat_id: Option<&str> = if let Some(pid) = cf
            .pseudo_stat_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            // Official `pseudo.pseudo_*` stats work for BOTH logged-in and anonymous users in
            // `stats[0]` (`and`) with zero complexity penalty — never downgrade `combined_ele_res`
            // (or any non-count pseudo row) during an unauthenticated weight->count retry!
            if cf.id == "combined_ele_res" || !cf.mode.eq_ignore_ascii_case("count") {
                Some(pid)
            } else {
                None
            }
        } else if cf.is_same_stat_merge {
            cf.single_stat_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
        } else {
            None
        };

        if let Some(sid) = direct_stat_id {
            let mut val_obj = serde_json::Map::new();
            if let Some(min) = cf.min.filter(|v| v.is_finite()) {
                val_obj.insert("min".to_string(), json!(min));
            }
            if let Some(max) = cf.max.filter(|v| v.is_finite()) {
                val_obj.insert("max".to_string(), json!(max));
            }
            let mut entry = serde_json::Map::new();
            entry.insert("id".to_string(), json!(sid));
            if !val_obj.is_empty() {
                entry.insert("value".to_string(), Value::Object(val_obj));
            }
            entry.insert("disabled".to_string(), json!(!cf.enabled));
            stat_filters.push(Value::Object(entry));
            continue;
        }
        if !cf.stat_entries.is_empty() {
            let mut grp = build_trade2_combined_stat_group(cf, force_combined_count_mode);
            if !cf.enabled {
                if let Some(obj) = grp.as_object_mut() {
                    obj.insert("disabled".to_string(), json!(true));
                }
            }
            extra_groups.push(grp);
        }
    }

    let mut stats_groups: Vec<Value> = vec![json!({
        "type": "and",
        "filters": stat_filters
    })];
    stats_groups.extend(extra_groups);

    query.insert("stats".to_string(), Value::Array(stats_groups));

    // Structured filter groups verified against live `GET /api/trade2/data/filters`
    let mut filters = serde_json::Map::new();

    // 1. type_filters
    let mut type_f = serde_json::Map::new();
    if !is_unique && !is_currency_or_gem && !f.match_base_type {
        if let Some(cat) = item.trade_category.as_deref().filter(|s| !s.is_empty()) {
            type_f.insert("category".to_string(), json!({ "option": cat }));
        }
    }
    if let Some(rarity_opt) = f.rarity_filter.as_deref().filter(|s| !s.is_empty()) {
        type_f.insert("rarity".to_string(), json!({ "option": rarity_opt }));
    } else if is_unique && item.name.trim().is_empty() {
        type_f.insert("rarity".to_string(), json!({ "option": "unique" }));
    }
    insert_range_i32(&mut type_f, "ilvl", f.min_item_level, f.max_item_level);
    insert_range_i32(&mut type_f, "quality", f.min_quality, f.max_quality);
    if !type_f.is_empty() {
        filters.insert(
            "type_filters".to_string(),
            json!({ "disabled": false, "filters": type_f }),
        );
    }

    // 1B. req_filters (Requires Level)
    let mut req_f = serde_json::Map::new();
    insert_range_i32(&mut req_f, "lvl", f.min_requires_level, f.max_requires_level);
    if !req_f.is_empty() {
        filters.insert(
            "req_filters".to_string(),
            json!({ "disabled": false, "filters": req_f }),
        );
    }

    // 2. equipment_filters
    let mut eq_f = serde_json::Map::new();
    insert_range_f64(&mut eq_f, "dps", f.min_dps, f.max_dps);
    insert_range_f64(&mut eq_f, "pdps", f.min_pdps, f.max_pdps);
    insert_range_f64(&mut eq_f, "edps", f.min_edps, f.max_edps);
    insert_range_f64(&mut eq_f, "aps", f.min_aps, f.max_aps);
    insert_range_f64(&mut eq_f, "crit", f.min_crit, f.max_crit);
    insert_range_f64(&mut eq_f, "ar", f.min_armour, f.max_armour);
    insert_range_f64(&mut eq_f, "ev", f.min_evasion, f.max_evasion);
    insert_range_f64(&mut eq_f, "es", f.min_energy_shield, f.max_energy_shield);
    insert_range_f64(&mut eq_f, "ward", f.min_runic_ward, f.max_runic_ward);
    insert_range_f64(&mut eq_f, "block", f.min_block, f.max_block);
    insert_range_f64(&mut eq_f, "spirit", f.min_spirit, f.max_spirit);
    let is_gem = item.rarity.eq_ignore_ascii_case("Gem");
    if !is_gem {
        insert_range_u32(&mut eq_f, "rune_sockets", f.min_sockets, f.max_sockets);
    }
    if !eq_f.is_empty() {
        filters.insert(
            "equipment_filters".to_string(),
            json!({ "disabled": false, "filters": eq_f }),
        );
    }

    // 3. map_filters (Waystones — exact 7-field live GGG mapping; permits explicit 0 and checks active schema!)
    let mut map_f = serde_json::Map::new();
    let map_key_supported = |k: &str| -> bool {
        misc_keys
            .supported_map_filters
            .map(|set| set.contains(k))
            .unwrap_or(true)
    };
    if map_key_supported("map_tier") {
        insert_map_range_u32(&mut map_f, "map_tier", f.min_waystone_tier, f.max_waystone_tier, false);
    }
    if map_key_supported("map_revives") {
        insert_map_range_u32(
            &mut map_f,
            "map_revives",
            f.min_waystone_revives,
            f.max_waystone_revives,
            true,
        );
    }
    if map_key_supported("map_iir") {
        insert_map_range_f64(&mut map_f, "map_iir", f.min_waystone_iir, f.max_waystone_iir);
    }
    if map_key_supported("map_packsize") {
        insert_map_range_f64(
            &mut map_f,
            "map_packsize",
            f.min_waystone_pack_size,
            f.max_waystone_pack_size,
        );
    }
    if map_key_supported("map_rare_monsters") {
        insert_map_range_f64(
            &mut map_f,
            "map_rare_monsters",
            f.min_waystone_monster_rarity,
            f.max_waystone_monster_rarity,
        );
    }
    if map_key_supported("map_magic_monsters") {
        insert_map_range_f64(
            &mut map_f,
            "map_magic_monsters",
            f.min_waystone_monster_effectiveness,
            f.max_waystone_monster_effectiveness,
        );
    }
    if map_key_supported("map_bonus") {
        insert_map_range_f64(
            &mut map_f,
            "map_bonus",
            f.min_waystone_drop_chance,
            f.max_waystone_drop_chance,
        );
    }
    if !map_f.is_empty() {
        filters.insert(
            "map_filters".to_string(),
            json!({ "disabled": false, "filters": map_f }),
        );
    }

    // 4. misc_filters
    let mut misc_f = serde_json::Map::new();
    match f.corrupted.as_str() {
        "yes" => {
            misc_f.insert("corrupted".to_string(), json!({ "option": "true" }));
        }
        "no" => {
            misc_f.insert("corrupted".to_string(), json!({ "option": "false" }));
        }
        _ => {}
    }
    match f.twice_corrupted.as_str() {
        "yes" => {
            misc_f.insert("twice_corrupted".to_string(), json!({ "option": "true" }));
        }
        "no" => {
            misc_f.insert("twice_corrupted".to_string(), json!({ "option": "false" }));
        }
        _ => {}
    }
    if let Some(frac_key) = misc_keys.fractured {
        match f.fractured.as_str() {
            "yes" => {
                misc_f.insert(frac_key.to_string(), json!({ "option": "true" }));
            }
            "no" => {
                misc_f.insert(frac_key.to_string(), json!({ "option": "false" }));
            }
            _ => {}
        }
    }
    if let Some(id_key) = misc_keys.identified {
        match f.identified.as_str() {
            "yes" => {
                misc_f.insert(id_key.to_string(), json!({ "option": "true" }));
            }
            "no" => {
                misc_f.insert(id_key.to_string(), json!({ "option": "false" }));
            }
            _ => {}
        }
    }
    if let Some(tier_key) = misc_keys.unidentified_tier {
        insert_range_u32(
            &mut misc_f,
            tier_key,
            f.min_unidentified_tier,
            f.max_unidentified_tier,
        );
    }
    for (key, value) in [("sanctified", &f.sanctified), ("mirrored", &f.mirrored)] {
        if misc_keys.supported_misc_filters.is_some_and(|s| s.contains(key))
            && matches!(value.as_str(), "yes" | "no")
        {
            misc_f.insert(key.to_string(), json!({ "option": (value == "yes").to_string() }));
        }
    }
    if is_gem {
        insert_range_u32(&mut misc_f, "gem_level", f.min_gem_level, f.max_gem_level);
        insert_range_u32(&mut misc_f, "gem_sockets", f.min_gem_sockets, f.max_gem_sockets);
    }
    if !misc_f.is_empty() {
        filters.insert(
            "misc_filters".to_string(),
            json!({ "disabled": false, "filters": misc_f }),
        );
    }

    // 5. trade_filters (priced items + optional verified `indexed` listed age)
    let mut trade_f = serde_json::Map::new();
    trade_f.insert("price".to_string(), json!({ "min": 0.0001 }));
    if let Some(age) = f
        .listed_age
        .as_deref()
        .map(str::trim)
        .filter(|s| matches!(*s, "1hour" | "3hours" | "12hours" | "1day" | "3days" | "1week" | "2weeks" | "1month" | "2months"))
    {
        trade_f.insert("indexed".to_string(), json!({ "option": age }));
    }
    filters.insert(
        "trade_filters".to_string(),
        json!({
            "disabled": false,
            "filters": trade_f
        }),
    );

    if !filters.is_empty() {
        query.insert("filters".to_string(), Value::Object(filters));
    }

    json!({
        "query": Value::Object(query),
        "sort": { "price": "asc" }
    })
}

fn insert_map_range_u32(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    min_opt: Option<u32>,
    max_opt: Option<u32>,
    allow_zero: bool,
) {
    let valid_min = min_opt.filter(|v| allow_zero || *v > 0);
    let valid_max = max_opt.filter(|v| allow_zero || *v > 0);
    if let (Some(a), Some(b)) = (valid_min, valid_max) {
        if a > b {
            return;
        }
    }
    let mut obj = serde_json::Map::new();
    if let Some(v) = valid_min {
        obj.insert("min".to_string(), json!(v));
    }
    if let Some(v) = valid_max {
        obj.insert("max".to_string(), json!(v));
    }
    if !obj.is_empty() {
        map.insert(key.to_string(), Value::Object(obj));
    }
}

fn insert_map_range_f64(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    min_opt: Option<f64>,
    max_opt: Option<f64>,
) {
    let valid_min = min_opt.filter(|n| n.is_finite() && *n >= 0.0);
    let valid_max = max_opt.filter(|n| n.is_finite() && *n >= 0.0);
    if let (Some(a), Some(b)) = (valid_min, valid_max) {
        if a > b {
            return;
        }
    }
    let json_num = |v: f64| -> Value {
        let rounded = v.round();
        if (v - rounded).abs() < 1e-9 && rounded >= (i64::MIN as f64) && rounded <= (i64::MAX as f64)
        {
            json!(rounded as i64)
        } else {
            json!(v)
        }
    };
    let mut obj = serde_json::Map::new();
    if let Some(v) = valid_min {
        obj.insert("min".to_string(), json_num(v));
    }
    if let Some(v) = valid_max {
        obj.insert("max".to_string(), json_num(v));
    }
    if !obj.is_empty() {
        map.insert(key.to_string(), Value::Object(obj));
    }
}

fn insert_range_f64(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    min_opt: Option<f64>,
    max_opt: Option<f64>,
) {
    let mut obj = serde_json::Map::new();
    if let Some(v) = min_opt.filter(|n| n.is_finite() && *n >= 0.0) {
        obj.insert("min".to_string(), json!(v));
    }
    if let Some(v) = max_opt.filter(|n| n.is_finite() && *n >= 0.0) {
        obj.insert("max".to_string(), json!(v));
    }
    if !obj.is_empty() {
        map.insert(key.to_string(), Value::Object(obj));
    }
}

fn insert_range_i32(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    min_opt: Option<i32>,
    max_opt: Option<i32>,
) {
    let mut obj = serde_json::Map::new();
    if let Some(v) = min_opt.filter(|n| *n >= 0) {
        obj.insert("min".to_string(), json!(v));
    }
    if let Some(v) = max_opt.filter(|n| *n >= 0) {
        obj.insert("max".to_string(), json!(v));
    }
    if !obj.is_empty() {
        map.insert(key.to_string(), Value::Object(obj));
    }
}

fn insert_range_u32(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    min_opt: Option<u32>,
    max_opt: Option<u32>,
) {
    let mut obj = serde_json::Map::new();
    if let Some(v) = min_opt {
        obj.insert("min".to_string(), json!(v));
    }
    if let Some(v) = max_opt {
        obj.insert("max".to_string(), json!(v));
    }
    if !obj.is_empty() {
        map.insert(key.to_string(), Value::Object(obj));
    }
}

pub fn build_trade2_public_url_for_origin(origin: &str, league: &str, query_id: &str) -> String {
    let base = origin.trim_end_matches('/');
    let enc_league = encode_path_segment(league);
    format!("{base}/trade2/search/poe2/{enc_league}/{query_id}")
}

pub fn build_trade2_public_url(league: &str, query_id: &str) -> String {
    build_trade2_public_url_for_origin("https://www.pathofexile.com", league, query_id)
}

/// Builds a durable PoE 2 Trade website URL carrying `?q=<query_json>` on an explicit approved
/// origin so opening the link in an external browser preserves locale, league, and filters.
pub fn build_trade2_query_url_for_origin(origin: &str, league: &str, query_json: &str) -> String {
    let base = origin.trim_end_matches('/');
    let enc_league = encode_path_segment(league);
    let enc_q = encode_path_segment(query_json);
    format!("{base}/trade2/search/poe2/{enc_league}?q={enc_q}")
}

/// Builds a durable PoE 2 Trade website URL carrying `?q=<query_json>` so opening the link
/// in an external browser never fails with "The search is no longer valid".
pub fn build_trade2_query_url(league: &str, query_json: &str) -> String {
    build_trade2_query_url_for_origin("https://www.pathofexile.com", league, query_json)
}

/// Builds the canonical PoE 2 Trade website URL for an approved origin, encoding `league` and
/// `query_json` as separate URL components once:
/// - Always prefers `?q=` when length <= 1,900 chars.
/// - Over 1,900 chars, reuses `matching_query_id` ONLY when provided (caller guarantees exact
///   final body + origin + realm + league match); otherwise preserves the full `?q=` without
///   truncation (including on first empty 429).
pub fn build_safe_trade2_url_for_origin(
    origin: &str,
    league: &str,
    matching_query_id: Option<&str>,
    query_json: &str,
) -> String {
    let q_url = build_trade2_query_url_for_origin(origin, league, query_json);
    if q_url.len() <= 1900 {
        return q_url;
    }
    if let Some(qid) = matching_query_id.map(str::trim).filter(|s| !s.is_empty()) {
        return build_trade2_public_url_for_origin(origin, league, qid);
    }
    q_url
}

pub(crate) fn encode_path_segment(seg: &str) -> String {
    url::form_urlencoded::byte_serialize(seg.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// Executes a live PoE 2 `trade2/search` + chunked `trade2/fetch` (top 20 listings) through
/// `GggHttpClient` + `GggRateLimiter`, normalizes prices using live `EconomyService` rates,
/// and computes Min / P25 / Median / P75 / Mean valuation stats.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub async fn run_live_trade2_search(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    cookie_header: Option<&str>,
    req: &PriceCheckSearchRequest,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
) -> AppResult<PriceCheckSearchResponse> {
    run_live_trade2_search_with_schema(
        ggg_client,
        limiter,
        cookie_header,
        req,
        rates,
        extra_currency_exalt,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub async fn run_live_trade2_search_with_schema(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    cookie_header: Option<&str>,
    req: &PriceCheckSearchRequest,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
    fractured_filter_key: Option<&str>,
) -> AppResult<PriceCheckSearchResponse> {
    run_live_trade2_search_with_misc_schema(
        ggg_client,
        limiter,
        cookie_header,
        req,
        rates,
        extra_currency_exalt,
        MiscFilterSchemaKeys {
            fractured: fractured_filter_key,
            ..MiscFilterSchemaKeys::default()
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub async fn run_live_trade2_search_with_misc_schema(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    cookie_header: Option<&str>,
    req: &PriceCheckSearchRequest,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
    misc_keys: MiscFilterSchemaKeys<'_>,
) -> AppResult<PriceCheckSearchResponse> {
    let (resp, _) = run_live_trade2_search_with_misc_schema_and_harvest(
        ggg_client,
        limiter,
        cookie_header,
        req,
        rates,
        extra_currency_exalt,
        misc_keys,
    )
    .await?;
    Ok(resp)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_live_trade2_search_with_misc_schema_and_harvest(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    cookie_header: Option<&str>,
    req: &PriceCheckSearchRequest,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
    misc_keys: MiscFilterSchemaKeys<'_>,
) -> AppResult<(
    PriceCheckSearchResponse,
    Vec<crate::trade::unique_icons::HarvestedUniqueIcon>,
)> {
    let has_active_weight_combined = req.filters.combined_mods.iter().any(|c| {
        if !c.enabled || c.mode.eq_ignore_ascii_case("count") {
            return false;
        }
        let uses_direct_stat = c
            .pseudo_stat_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || (c.is_same_stat_merge
                && c.single_stat_id
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()));
        !uses_direct_stat && !c.stat_entries.is_empty()
    });

    // Short-circuit unsupported locales (`tr`) or separate regional markets (`zh-TW`, `zh-CN`)
    // BEFORE burning any rate-limit budget or making any outbound network calls.
    let Some(origin) = global_trade2_search_origin_for_locale(req.source_locale) else {
        return Err(AppError::InvalidInput(
            unsupported_search_message(req.source_locale).unwrap_or_else(|| {
                "Price Check cannot search this game language on the global league.".to_string()
            }),
        ));
    };

    // Exact-origin credential binding: `www.pathofexile.com` session cookies ONLY go to exact
    // `https://www.pathofexile.com`, NEVER to localized subdomains (`de.`, `fr.`, `jp.`) or Kakao.
    let effective_cookie = if crate::net::ggg_client::is_www_session_origin(origin) {
        cookie_header
    } else {
        None
    };

    // Validate Waystone, stat bounds, ambiguous rows, options & active map schema BEFORE spending any quota.
    misc_keys.validate(&req.filters)?;

    let sign_in_error = || AppError::InvalidInput(
        "Sign in to use Weighted Sum or switch to Count and search again.".into(),
    );
    if has_active_weight_combined && effective_cookie.is_none() {
        return Err(sign_in_error());
    }
    let payload = build_trade2_search_payload_with_schema(req, false, misc_keys);
    let query_json = serde_json::to_string(&payload)?;
    let enc_league = encode_path_segment(&req.league);
    let search_url = format!("{origin}/api/trade2/search/poe2/{enc_league}");

    let mut fallback_warning: Option<String> = None;

    // Never burn `trade2:search` quota when `trade2:fetch` is already cooling down beyond
    // our interactive wait budget — fail fast with a clean countdown before POSTing.
    let fetch_wait = limiter.peek_wait_secs("trade2:fetch").await;
    if fetch_wait > INTERACTIVE_MAX_RATE_LIMIT_WAIT.as_secs() {
        let trade_url = build_safe_trade2_url_for_origin(origin, &req.league, None, &query_json);
        return Ok((
            PriceCheckSearchResponse {
                league: req.league.clone(),
                query_id: String::new(),
                trade_url,
                total_matches: 0,
                fetched_count: 0,
                stats: compute_price_stats(&[], rates.divine_to_exalt),
                listings: Vec::new(),
                resolved_icon_url: String::new(),
                query_json,
                warning: Some(format!("Trade is busy — ready in {fetch_wait}s")),
                rate_limited: true,
                retry_after_secs: Some(fetch_wait),
            },
            Vec::new(),
        ));
    }

    let search_resp = match ggg_client
        .post_json_interactive(
            limiter,
            "trade2:search",
            &search_url,
            effective_cookie,
            &payload,
            INTERACTIVE_MAX_RATE_LIMIT_WAIT,
        )
        .await
    {
        Ok(resp) => resp,
        Err(AppError::RateLimitedRetry {
            retry_after_secs,
            message,
        }) => {
            let trade_url = build_trade2_query_url_for_origin(origin, &req.league, &query_json);
            return Ok((
                PriceCheckSearchResponse {
                    league: req.league.clone(),
                    query_id: String::new(),
                    trade_url,
                    total_matches: 0,
                    fetched_count: 0,
                    stats: compute_price_stats(&[], rates.divine_to_exalt),
                    listings: Vec::new(),
                    resolved_icon_url: String::new(),
                    query_json,
                    warning: Some(message),
                    rate_limited: true,
                    retry_after_secs: Some(retry_after_secs),
                },
                Vec::new(),
            ));
        }
        Err(err)
            if has_active_weight_combined
                && is_genuine_auth_trade_error(&err.to_string(), effective_cookie.is_some()) =>
        {
            return Err(sign_in_error());
        }
        Err(err) => {
            let msg = err.to_string();
            if msg.to_ascii_lowercase().contains("too complex") {
                let text = if effective_cookie.is_some() {
                    "Query is too complex for Path of Exile 2 Trade. Please reduce the number of active filters or stat groups."
                } else {
                    "Query is too complex. Please reduce the amount of filters used. Logging in will increase this limit."
                };
                return Err(AppError::Network(text.to_string()));
            }
            return Err(err);
        }
    };

    let search_parsed: TradeSearchApiResponse = serde_json::from_str(&search_resp.body)
        .map_err(|e| AppError::Network(format!("Invalid GGG trade2 search JSON: {e}")))?;

    let candidate_q_url = build_trade2_query_url_for_origin(origin, &req.league, &query_json);
    let trade_url = if candidate_q_url.len() <= 1900 {
        candidate_q_url
    } else {
        build_trade2_public_url_for_origin(origin, &req.league, &search_parsed.id)
    };
    if search_parsed.total == 0 || search_parsed.result.is_empty() {
        return Ok((
            PriceCheckSearchResponse {
                league: req.league.clone(),
                query_id: search_parsed.id,
                trade_url,
                total_matches: 0,
                fetched_count: 0,
                stats: compute_price_stats(&[], rates.divine_to_exalt),
                listings: Vec::new(),
                resolved_icon_url: String::new(),
                query_json,
                warning: fallback_warning,
                rate_limited: false,
                retry_after_secs: None,
            },
            Vec::new(),
        ));
    }

    let max_listings = if effective_cookie.is_some() {
        MAX_PRICE_CHECK_LISTINGS_AUTH
    } else {
        MAX_PRICE_CHECK_LISTINGS_UNAUTH
    };
    let take_ids: Vec<String> = search_parsed
        .result
        .into_iter()
        .take(max_listings)
        .collect();

    let mut listings = Vec::with_capacity(take_ids.len());
    let mut harvested_icons = Vec::new();
    let mut resolved_icon_url = String::new();
    let mut fetch_rate_limited = false;
    let mut fetch_retry_secs: Option<u64> = None;

    for chunk in take_ids.chunks(10) {
        let joined = chunk.join(",");
        let fetch_url = format!(
            "{origin}/api/trade2/fetch/{joined}?query={}&realm=poe2",
            search_parsed.id
        );
        let fetch_resp = match ggg_client
            .get_text_interactive(
                limiter,
                "trade2:fetch",
                &fetch_url,
                effective_cookie,
                INTERACTIVE_MAX_RATE_LIMIT_WAIT,
            )
            .await
        {
            Ok(r) => r,
            Err(AppError::RateLimitedRetry {
                retry_after_secs,
                message,
            }) => {
                fetch_retry_secs = Some(retry_after_secs);
                if listings.is_empty() {
                    fetch_rate_limited = true;
                    fallback_warning = Some(message);
                } else {
                    fallback_warning = Some(format!(
                        "Showing first {} listings ({message})",
                        listings.len()
                    ));
                }
                break;
            }
            Err(err) => {
                if listings.is_empty() {
                    return Err(err);
                }
                break;
            }
        };

        let parsed: TradeFetchApiResponse = serde_json::from_str(&fetch_resp.body)
            .map_err(|e| AppError::Network(format!("Invalid GGG trade2 fetch JSON: {e}")))?;

        for entry_opt in parsed.result {
            let Some(entry) = entry_opt else {
                continue;
            };
            // Harvest validated identified Unique artwork BEFORE price filtering!
            if let Some(h) =
                crate::trade::unique_icons::extract_identified_unique_icon_from_trade_entry(&entry)
            {
                harvested_icons.push(h);
            }
            if let Some(row) = parse_trade2_listing_row(&entry, rates, extra_currency_exalt) {
                if resolved_icon_url.is_empty() && !row.icon_url.is_empty() {
                    resolved_icon_url = row.icon_url.clone();
                }
                listings.push(row);
            }
        }
    }

    // Stably sort listings ascending by normalized Exalt price (finite Some(v) first, None last)
    // so mixed-currency listings (Chaos / Exalt / Divine) always align with live conversion rates.
    listings.sort_by(|a, b| {
        let va = a.value_exalt.filter(|v| v.is_finite() && *v > 0.0);
        let vb = b.value_exalt.filter(|v| v.is_finite() && *v > 0.0);
        match (va, vb) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    });

    let stats = compute_price_stats_from_listings(&listings, rates.divine_to_exalt);

    Ok((
        PriceCheckSearchResponse {
            league: req.league.clone(),
            query_id: search_parsed.id,
            trade_url,
            total_matches: search_parsed.total,
            fetched_count: listings.len(),
            stats,
            listings,
            resolved_icon_url,
            query_json,
            warning: fallback_warning,
            rate_limited: fetch_rate_limited,
            retry_after_secs: fetch_retry_secs,
        },
        harvested_icons,
    ))
}

pub fn parse_trade2_listing_row(
    entry: &Value,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
) -> Option<TradeListingRow> {
    let listing = entry.get("listing")?;
    let item = entry.get("item")?;
    let price = listing.get("price")?;

    let amount = price.get("amount").and_then(Value::as_f64)?;
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    let currency = price
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("exalted")
        .trim()
        .to_ascii_lowercase();

    let (value_exalt, value_divine) =
        normalize_trade_price(amount, &currency, rates, extra_currency_exalt);

    let id = entry
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let indexed_at = listing
        .get("indexed")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let account_name = listing
        .get("account")
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("Unknown")
        .to_string();

    let online_status = listing.get("account").and_then(|a| a.get("online")).and_then(|o| {
        if o.is_null() {
            None
        } else {
            Some(
                o.get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("online")
                    .to_string(),
            )
        }
    });

    let gold_fee = listing.get("fee").and_then(Value::as_i64);
    let is_merchant = gold_fee.is_some();
    let whisper = listing
        .get("whisper")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let item_level = item.get("ilvl").and_then(Value::as_i64).map(|v| v as i32);
    let item_quality = extract_item_quality_from_properties(item.get("properties"));
    let corrupted = item
        .get("corrupted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let twice_corrupted = item
        .get("twiceCorrupted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let icon_url = item
        .get("icon")
        .and_then(Value::as_str)
        .map(resolve_icon_url)
        .unwrap_or_default();

    let rich = build_rich_meta_from_trade_item(item, item_quality);
    let item_name = rich.name.clone();
    let base_type = rich.base_type.clone();
    let rarity = rich.rarity.clone();
    let item_json = serde_json::to_string(&rich).unwrap_or_else(|_| "{}".to_string());

    Some(TradeListingRow {
        id,
        item_name,
        base_type,
        rarity,
        price_amount: amount,
        price_currency: currency,
        value_exalt,
        value_divine,
        indexed_at,
        account_name,
        online_status,
        is_merchant,
        gold_fee,
        whisper,
        item_level,
        item_quality,
        socket_count: item.get("sockets").and_then(Value::as_array).map(Vec::len),
        corrupted: corrupted || twice_corrupted,
        twice_corrupted,
        icon_url,
        weighted_score: None,
        weighted_score_source: None,
        weighted_group_scores: None,
        item_json,
    })
}

pub(crate) fn extract_item_quality_from_properties(props: Option<&Value>) -> Option<i32> {
    let arr = props?.as_array()?;
    for prop in arr {
        let raw_name = prop.get("name").and_then(Value::as_str).unwrap_or("");
        let name = clean_poe2_markup(raw_name);
        if name.trim().to_ascii_lowercase().starts_with("quality") {
            let val_str = prop
                .get("values")
                .and_then(Value::as_array)
                .and_then(|v| v.first())
                .and_then(Value::as_array)
                .and_then(|pair| pair.first())
                .and_then(Value::as_str)
                .unwrap_or("");
            let digits: String = val_str.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(q) = digits.parse::<i32>() {
                return Some(q);
            }
        }
    }
    None
}

fn normalize_trade_price(
    amount: f64,
    currency: &str,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
) -> (Option<f64>, Option<f64>) {
    let (ex_opt, div_opt) = convert_price_to_ex_div(amount, currency, rates);
    if ex_opt.is_some() || div_opt.is_some() {
        return (ex_opt, div_opt);
    }
    let key = currency.trim().to_ascii_lowercase();
    if let Some(&unit_ex) = extra_currency_exalt.get(&key) {
        if unit_ex.is_finite() && unit_ex > 0.0 {
            let ex = amount * unit_ex;
            let div = rates
                .divine_to_exalt
                .filter(|r| *r > 0.0)
                .map(|d2e| ex / d2e);
            return (Some(ex), div);
        }
    }
    (None, None)
}

#[derive(Default)]
struct PartitionedTradeMods {
    enchant: Vec<String>,
    rune: Vec<String>,
    implicit: Vec<String>,
    fractured: Vec<String>,
    explicit: Vec<String>,
    crafted: Vec<String>,
    desecrated: Vec<String>,
    mutated: Vec<String>,
}

fn format_trade2_properties(val: Option<&Value>) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in arr {
        let name = clean_poe2_markup(
            entry
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim(),
        );
        if name.is_empty() {
            continue;
        }
        let mut any_augmented = false;
        let values: Vec<String> = entry
            .get("values")
            .and_then(Value::as_array)
            .map(|vals| {
                vals.iter()
                    .filter_map(|pair| {
                        if let Some(a) = pair.as_array() {
                            if a.get(1).and_then(Value::as_i64) == Some(1) {
                                any_augmented = true;
                            }
                            a.first().and_then(Value::as_str)
                        } else {
                            pair.as_str()
                        }
                    })
                    .map(|s| clean_poe2_markup(s.trim()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        if values.is_empty() {
            out.push(name);
        } else {
            let joined = values.join(", ");
            if any_augmented && !joined.to_ascii_lowercase().contains("(augmented)") {
                out.push(format!("{name}: {joined} (augmented)"));
            } else {
                out.push(format!("{name}: {joined}"));
            }
        }
    }
    out
}

fn route_trade_mod_array(
    val: Option<&Value>,
    default_bucket: &str,
    out: &mut PartitionedTradeMods,
) {
    let Some(arr) = val.and_then(Value::as_array) else {
        return;
    };
    for entry in arr {
        let mut bucket = default_bucket;
        let raw_text = if let Some(s) = entry.as_str() {
            s
        } else if let Some(obj) = entry.as_object() {
            let hash_domain = obj
                .get("hash")
                .or_else(|| obj.get("id"))
                .and_then(Value::as_str)
                .and_then(|s| s.strip_prefix("stat.").unwrap_or(s).split_once('.').map(|(d, _)| d.to_ascii_lowercase()));
            let domain = obj
                .get("domain")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .or(hash_domain);
            match domain.as_deref() {
                Some("fractured") => bucket = "fractured",
                Some("desecrated") => bucket = "desecrated",
                Some("crafted") => bucket = "crafted",
                Some("mutated") | Some("cultivated") => bucket = "mutated",
                Some("rune") | Some("augment") | Some("socketed") => bucket = "rune",
                Some("enchant") | Some("enchantment") => bucket = "enchant",
                Some("implicit") => bucket = "implicit",
                _ => {
                    let flags = obj.get("flags").and_then(Value::as_object);
                    let has_flag = |k: &str| -> bool {
                        flags
                            .and_then(|f| f.get(k))
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            || obj.get(k).and_then(Value::as_bool).unwrap_or(false)
                    };
                    if has_flag("fractured") {
                        bucket = "fractured";
                    } else if has_flag("mutated") || has_flag("cultivated") {
                        bucket = "mutated";
                    } else if has_flag("desecrated") {
                        bucket = "desecrated";
                    } else if has_flag("crafted") {
                        bucket = "crafted";
                    } else if has_flag("rune") || has_flag("augment") {
                        bucket = "rune";
                    } else if has_flag("enchant") {
                        bucket = "enchant";
                    } else if has_flag("implicit") {
                        bucket = "implicit";
                    }
                }
            }
            obj.get("description")
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("line"))
                .and_then(Value::as_str)
                .unwrap_or("")
        } else {
            ""
        };
        let cleaned = clean_poe2_markup(raw_text).trim().to_string();
        if cleaned.is_empty() {
            continue;
        }
        match bucket {
            "enchant" => out.enchant.push(cleaned),
            "rune" => out.rune.push(cleaned),
            "implicit" => out.implicit.push(cleaned),
            "fractured" => out.fractured.push(cleaned),
            "crafted" => out.crafted.push(cleaned),
            "desecrated" => out.desecrated.push(cleaned),
            "mutated" => out.mutated.push(cleaned),
            _ => out.explicit.push(cleaned),
        }
    }
}

fn build_rich_meta_from_trade_item(item: &Value, item_quality: Option<i32>) -> RichItemMetadata {
    let raw_name = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
    let type_line = item
        .get("typeLine")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let base_type = item
        .get("baseType")
        .and_then(Value::as_str)
        .unwrap_or(type_line)
        .trim();
    let name = if !raw_name.is_empty() {
        raw_name
    } else if !type_line.is_empty() {
        type_line
    } else {
        base_type
    };
    let rarity = match item
        .get("frameTypeId")
        .and_then(Value::as_str)
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("magic") => "Magic",
        Some("rare") => "Rare",
        Some("unique") | Some("foil") => "Unique",
        Some("gem") => "Gem",
        Some("currency") => "Currency",
        Some("normal") => "Normal",
        _ => match item.get("frameType").and_then(Value::as_i64).unwrap_or(0) {
            1 => "Magic",
            2 => "Rare",
            3 | 9 => "Unique",
            4 => "Gem",
            5 => "Currency",
            _ => "Normal",
        },
    };

    let mut mods = PartitionedTradeMods::default();
    route_trade_mod_array(item.get("enchantMods"), "enchant", &mut mods);
    route_trade_mod_array(item.get("runeMods"), "rune", &mut mods);
    route_trade_mod_array(item.get("implicitMods"), "implicit", &mut mods);
    route_trade_mod_array(item.get("fracturedMods"), "fractured", &mut mods);
    route_trade_mod_array(item.get("explicitMods"), "explicit", &mut mods);
    route_trade_mod_array(item.get("craftedMods"), "crafted", &mut mods);
    route_trade_mod_array(item.get("desecratedMods"), "desecrated", &mut mods);
    route_trade_mod_array(item.get("mutatedMods"), "mutated", &mut mods);
    route_trade_mod_array(item.get("cultivatedMods"), "mutated", &mut mods);

    let mut props = format_trade2_properties(item.get("properties"));
    for skill in format_trade2_properties(item.get("grantedSkills")) {
        let formatted = if skill.to_ascii_lowercase().starts_with("grants skill:") {
            skill
        } else {
            format!("Grants Skill: {skill}")
        };
        if !props.iter().any(|p| p == &formatted) {
            props.push(formatted);
        }
    }
    let twice_corrupted = item
        .get("twiceCorrupted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if twice_corrupted && !props.iter().any(|p| p.eq_ignore_ascii_case("Twice Corrupted")) {
        props.push("Twice Corrupted".to_string());
    }
    let identified = item
        .get("identified")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !identified
        && !props
            .iter()
            .any(|p| p.to_ascii_lowercase().starts_with("unidentified"))
    {
        if let Some(tier) = item
            .get("unidentifiedTier")
            .and_then(Value::as_u64)
            .filter(|t| *t > 0)
        {
            props.push(format!("Unidentified (Tier {tier})"));
        } else {
            props.push("Unidentified".to_string());
        }
    }

    let flag = |key: &str| item.get(key).and_then(Value::as_bool).unwrap_or_default();
    let has_mutated = flag("mutated") || !mods.mutated.is_empty();
    let has_cultivated = flag("cultivated");
    let mut display_mods = Vec::new();
    for (group, list) in [
        ("enchant", &mods.enchant),
        ("rune", &mods.rune),
        ("implicit", &mods.implicit),
        ("fractured", &mods.fractured),
        ("explicit", &mods.explicit),
        ("desecrated", &mods.desecrated),
        ("crafted", &mods.crafted),
        ("mutated", &mods.mutated),
    ] {
        for text in list {
            display_mods.push(crate::clipboard::tooltip::DisplayMod {
                group: group.to_string(),
                text: text.clone(),
            });
        }
    }
    let mut state = crate::clipboard::tooltip::TooltipState {
        foil: item.get("frameType").and_then(Value::as_i64) == Some(9)
            || item.get("frameTypeId").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("foil")),
        sanctified: flag("sanctified"),
        fractured: flag("fractured") || !mods.fractured.is_empty(),
        desecrated: flag("desecrated") || !mods.desecrated.is_empty(),
        crafted: flag("crafted") || !mods.crafted.is_empty(),
        cultivated: has_cultivated,
        mutated: has_mutated,
        vaal_unique: flag("vaalUnique")
            || has_cultivated
            || (rarity == "Unique"
                && (has_mutated || crate::clipboard::tooltip::is_vaal_unique_name(name))),
        display_mods,
        ..Default::default()
    };
    state.set_base(base_type, rarity);
    if flag("mirrored") { props.push("Mirrored".to_string()); }
    RichItemMetadata {
        tooltip_state: Some(state),
        item_class: String::new(),
        rarity: rarity.to_string(),
        name: name.to_string(),
        base_type: base_type.to_string(),
        category: infer_item_category("", rarity, name, base_type),
        stack_size: item.get("stackSize").and_then(Value::as_i64).unwrap_or(1),
        max_stack_size: item.get("maxStackSize").and_then(Value::as_i64),
        item_level: item.get("ilvl").and_then(Value::as_i64).map(|v| v as i32),
        quality: item_quality,
        corrupted: item
            .get("corrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || twice_corrupted,
        properties: props,
        requirements: format_poe_kv_array(item.get("requirements")),
        enchant_mods: mods.enchant,
        rune_mods: mods.rune,
        implicit_mods: mods.implicit,
        fractured_mods: mods.fractured,
        explicit_mods: mods.explicit,
        crafted_mods: mods.crafted,
        desecrated_mods: mods.desecrated,
        flavour_text: extract_str_array(item.get("flavourText")),
        note: item
            .get("note")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

/// Computes Min, P25, Median, P75, and Mean across normalized Exalt prices
/// (with linear-interpolated quartiles) and derives Divine equivalents.
pub fn compute_price_stats(exalt_prices: &[f64], divine_to_exalt: Option<f64>) -> PriceCheckStats {
    compute_price_stats_with_excluded(exalt_prices, divine_to_exalt, 0)
}

/// Computes robust valuation stats from fetched Trade2 listings, trimming obvious low-tail
/// price-fixer / whisper-bait listings from the headline summary while keeping ALL rows
/// visible in the listings table. Never trims legitimate flat cheap markets (e.g., 10× 1 ex IB).
pub fn compute_price_stats_from_listings(
    listings: &[TradeListingRow],
    divine_to_exalt: Option<f64>,
) -> PriceCheckStats {
    let mut priced: Vec<(f64, bool)> = listings
        .iter()
        .filter_map(|l| {
            l.value_exalt
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| (v, l.is_merchant))
        })
        .collect();
    priced.sort_by(|a, b| a.0.total_cmp(&b.0));

    if priced.len() < 5 {
        let vals: Vec<f64> = priced.into_iter().map(|(v, _)| v).collect();
        return compute_price_stats_with_excluded(&vals, divine_to_exalt, 0);
    }

    let raw_vals: Vec<f64> = priced.iter().map(|(v, _)| *v).collect();
    let raw_min = raw_vals[0];
    let raw_p25 = percentile_sorted(&raw_vals, 0.25);
    let raw_med = percentile_sorted(&raw_vals, 0.50);
    let raw_p75 = percentile_sorted(&raw_vals, 0.75);
    let iqr = (raw_p75 - raw_p25).max(0.0);

    // Guard legitimate flat cheap markets (e.g., 10× 1 ex Instant Buyout listings)
    // while still allowing a single low-tail bait listing below a flat floor (e.g. 1 ex WH before 9× 3 ex IB).
    let is_flat_cheap =
        raw_min >= raw_med * 0.70 || (iqr == 0.0 && raw_min == raw_p25 && raw_p25 == raw_med);
    if is_flat_cheap {
        return compute_price_stats_with_excluded(&raw_vals, divine_to_exalt, 0);
    }

    let ib_vals: Vec<f64> = priced
        .iter()
        .filter(|(_, is_merchant)| *is_merchant)
        .map(|(v, _)| *v)
        .collect();
    let ib_stats = if ib_vals.len() >= 3 {
        Some((
            percentile_sorted(&ib_vals, 0.25),
            percentile_sorted(&ib_vals, 0.50),
        ))
    } else {
        None
    };

    let tukey_lo = raw_p25 - 1.5 * iqr;
    let max_trim = ((priced.len() + 2) / 4).min(priced.len().saturating_sub(4));

    let mut kept: Vec<f64> = Vec::with_capacity(priced.len());
    let mut excluded: usize = 0;

    for (val, is_merchant) in priced {
        let is_low_outlier = if excluded < max_trim {
            let whisper_bait = !is_merchant
                && ib_stats.is_some_and(|(ib_p25, ib_med)| {
                    val < ib_med * 0.45 && val < ib_p25 * 0.60
                });
            let tukey_bait = tukey_lo > 0.0 && val < tukey_lo && val < raw_med * 0.40;
            let cliff_bait = val < raw_med * 0.25;
            whisper_bait || tukey_bait || cliff_bait
        } else {
            false
        };

        if is_low_outlier {
            excluded += 1;
        } else {
            kept.push(val);
        }
    }

    if kept.is_empty() {
        return compute_price_stats_with_excluded(&raw_vals, divine_to_exalt, 0);
    }
    compute_price_stats_with_excluded(&kept, divine_to_exalt, excluded)
}

fn compute_price_stats_with_excluded(
    exalt_prices: &[f64],
    divine_to_exalt: Option<f64>,
    excluded_outlier_count: usize,
) -> PriceCheckStats {
    let mut sorted: Vec<f64> = exalt_prices
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    sorted.sort_by(|a, b| a.total_cmp(b));

    let d2e = divine_to_exalt.filter(|r| r.is_finite() && *r > 0.0);
    if sorted.is_empty() {
        return PriceCheckStats {
            min_exalt: None,
            p25_exalt: None,
            median_exalt: None,
            p75_exalt: None,
            max_exalt: None,
            mean_exalt: None,
            min_divine: None,
            p25_divine: None,
            median_divine: None,
            p75_divine: None,
            max_divine: None,
            mean_divine: None,
            divine_to_exalt: d2e,
            priced_count: 0,
            excluded_outlier_count: 0,
        };
    }

    let min_ex = sorted[0];
    let p25_ex = percentile_sorted(&sorted, 0.25);
    let med_ex = percentile_sorted(&sorted, 0.50);
    let p75_ex = percentile_sorted(&sorted, 0.75);
    let max_ex = *sorted.last().unwrap_or(&min_ex);
    let mean_ex = sorted.iter().sum::<f64>() / (sorted.len() as f64);

    let to_div = |ex: f64| d2e.map(|rate| round3(ex / rate));

    PriceCheckStats {
        min_exalt: Some(round2(min_ex)),
        p25_exalt: Some(round2(p25_ex)),
        median_exalt: Some(round2(med_ex)),
        p75_exalt: Some(round2(p75_ex)),
        max_exalt: Some(round2(max_ex)),
        mean_exalt: Some(round2(mean_ex)),
        min_divine: to_div(min_ex),
        p25_divine: to_div(p25_ex),
        median_divine: to_div(med_ex),
        p75_divine: to_div(p75_ex),
        max_divine: to_div(max_ex),
        mean_divine: to_div(mean_ex),
        divine_to_exalt: d2e,
        priced_count: sorted.len(),
        excluded_outlier_count,
    }
}

fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    debug_assert!(!sorted.is_empty());
    if sorted.len() == 1 {
        return sorted[0];
    }
    let pos = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        let frac = pos - (lo as f64);
        sorted[lo] + (sorted[hi] - sorted[lo]) * frac
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;

    #[test]
    fn comparison_rows_keep_socket_counts_and_real_roll_text() {
        let mut entry = json!({
            "id":"one",
            "listing":{"price":{"amount":21,"currency":"exalted"},"account":{"name":"seller"}},
            "item":{"frameType":2,"baseType":"Breach Ring","explicitMods":["+42% to Fire Resistance"]}
        });
        let parse = |e: &Value| {
            parse_trade2_listing_row(e, &CurrencyRates::default(), &HashMap::new()).unwrap()
        };
        assert_eq!(parse(&entry).socket_count, None);
        entry["item"]["sockets"] = json!([]);
        assert_eq!(parse(&entry).socket_count, Some(0));
        entry["item"]["sockets"] = json!([{"group":0},{"group":1}]);
        let row = parse(&entry);
        assert_eq!(json!(row)["socketCount"], 2);
        let rich: Value = serde_json::from_str(&row.item_json).unwrap();
        assert_eq!(rich["tooltipState"]["displayMods"][0]["text"], "+42% to Fire Resistance");
    }

    #[test]
    fn builds_strict_poe2_payloads_for_unique_rare_magic_and_waystone() {
        // 1. Rare Spear with Twice Corrupted & Runic Ward check -> NEVER sends query.name
        let spear = parse_full_poe2_item(
            "Rarity: Rare\nGolem Edge\nSoaring Spear\n--------\nPhysical Damage: 37-68\nAttacks per Second: 2.93\n--------\nSockets: S S S\n--------\nItem Level: 81\n--------\nTwice Corrupted",
            None,
        )
        .unwrap();

        let rare_req = PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: spear,
            filters: PriceCheckFilterState {
                match_base_type: false,
                min_item_level: Some(80),
                max_item_level: Some(84),
                min_pdps: Some(140.0),
                max_pdps: Some(900.0),
                min_sockets: Some(3),
                twice_corrupted: "yes".to_string(),
                sale_mode: "securable".to_string(),
                listed_age: Some("1day".to_string()),
                mods: vec![PriceCheckModFilter {
                    stat_id: "desecrated.stat_1509134228".to_string(),
                    explicit_stat_id: Some("explicit.stat_1509134228".to_string()),
                    use_explicit_stat: true,
                    enabled: true,
                    min: Some(70.0),
                    max: None,
                    source_mod_index: None,
                    is_fractured_twin: false,
                    ..Default::default()
                }],
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        };

        let payload = build_trade2_search_payload(&rare_req);
        assert!(payload["query"].get("name").is_none());
        assert!(payload["query"].get("type").is_none());
        assert_eq!(payload["query"]["status"]["option"], "securable");
        assert_eq!(
            payload["query"]["filters"]["type_filters"]["filters"]["ilvl"]["max"],
            84
        );
        assert_eq!(
            payload["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "weapon.spear"
        );
        assert_eq!(
            payload["query"]["filters"]["equipment_filters"]["filters"]["pdps"]["min"],
            140.0
        );
        assert_eq!(
            payload["query"]["filters"]["equipment_filters"]["filters"]["pdps"]["max"],
            900.0
        );
        assert_eq!(
            payload["query"]["filters"]["trade_filters"]["filters"]["indexed"]["option"],
            "1day"
        );
        // Verify PoE 2 bracketed `[Quality]` and object-shaped `explicitMods` extraction
        let q_props = json!([
            { "name": "[Quality]", "values": [["+11%", 1]] },
            { "name": "[EnergyShield|Energy Shield]", "values": [["418", 1]] }
        ]);
        assert_eq!(extract_item_quality_from_properties(Some(&q_props)), Some(11));
        assert_eq!(
            format_poe_kv_array(Some(&q_props)),
            vec!["Quality: +11%".to_string(), "Energy Shield: 418".to_string()]
        );
        let obj_mods = json!([
            { "description": "17% increased [ItemRarity|Rarity of Items] found" },
            "+37% to [Resistances|Lightning Resistance]"
        ]);
        assert_eq!(
            extract_str_array(Some(&obj_mods)),
            vec![
                "17% increased Rarity of Items found".to_string(),
                "+37% to Lightning Resistance".to_string()
            ]
        );
        assert_eq!(
            payload["query"]["filters"]["equipment_filters"]["filters"]["rune_sockets"]["min"],
            3
        );
        assert_eq!(
            payload["query"]["filters"]["misc_filters"]["filters"]["twice_corrupted"]["option"],
            "true"
        );
        assert_eq!(
            payload["query"]["stats"][0]["filters"][0]["id"],
            "explicit.stat_1509134228"
        );

        // 2. Magic Charm -> uses clean base_type ("Dousing Charm"), NEVER affixes or query.name
        let charm = parse_full_poe2_item(
            "Rarity: Magic\nExperimenter's Dousing Charm of the Perpetual\n--------\nItem Level: 79",
            None,
        )
        .unwrap();
        let magic_req = PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: charm,
            filters: PriceCheckFilterState::default(),
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let magic_payload = build_trade2_search_payload(&magic_req);
        assert!(magic_payload["query"].get("name").is_none());
        assert_eq!(magic_payload["query"]["type"], "Dousing Charm");

        // 3. Unique -> canonical name + type
        let hh = parse_full_poe2_item(
            "Rarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 80",
            None,
        )
        .unwrap();
        let uniq_req = PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: hh,
            filters: PriceCheckFilterState::default(),
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let uniq_payload = build_trade2_search_payload(&uniq_req);
        assert_eq!(uniq_payload["query"]["name"], "Headhunter");
        assert_eq!(uniq_payload["query"]["type"], "Heavy Belt");
    }

    #[test]
    fn computes_min_p25_median_p75_mean_and_divine_equivalents() {
        let stats = compute_price_stats(&[10.0, 20.0, 30.0, 40.0, 100.0], Some(200.0));
        assert_eq!(stats.min_exalt, Some(10.0));
        assert_eq!(stats.p25_exalt, Some(20.0));
        assert_eq!(stats.median_exalt, Some(30.0));
        assert_eq!(stats.p75_exalt, Some(40.0));
        assert_eq!(stats.mean_exalt, Some(40.0));
        assert_eq!(stats.median_divine, Some(0.15));
        assert_eq!(stats.priced_count, 5);

        let even = compute_price_stats(&[10.0, 20.0, 30.0, 40.0], Some(100.0));
        assert_eq!(even.median_exalt, Some(25.0));
        assert_eq!(even.p25_exalt, Some(17.5));
        assert_eq!(even.p75_exalt, Some(32.5));

        let empty = compute_price_stats(&[], Some(100.0));
        assert_eq!(empty.priced_count, 0);
        assert_eq!(empty.median_exalt, None);
    }

    #[test]
    fn parses_2026_item_mod_flags_augmented_props_and_query_url() {
        let item_json = json!({
            "name": "Tempest Edge",
            "typeLine": "Akoyan Spear",
            "baseType": "Akoyan Spear",
            "frameTypeId": "rare",
            "ilvl": 82,
            "properties": [
                { "name": "Spear", "values": [] },
                { "name": "[Quality]", "values": [["+30%", 1]] },
                { "name": "Physical Damage", "values": [["357-631", 1]] }
            ],
            "explicitMods": [
                { "description": "+5% to Critical Hit Chance", "flags": { "fractured": true } },
                { "description": "28% increased Attack Speed", "flags": { "crafted": true } },
                { "description": "+3 to Level of all Attack Skills", "flags": { "desecrated": true } },
                { "description": "252% increased Physical Damage" }
            ]
        });

        let rich = build_rich_meta_from_trade_item(&item_json, Some(30));
        assert_eq!(rich.rarity, "Rare");
        assert!(rich.properties.iter().any(|p| p == "Quality: +30% (augmented)"));
        assert!(rich.properties.iter().any(|p| p == "Physical Damage: 357-631 (augmented)"));
        assert_eq!(rich.fractured_mods, vec!["+5% to Critical Hit Chance".to_string()]);
        assert_eq!(rich.crafted_mods, vec!["28% increased Attack Speed".to_string()]);
        assert_eq!(rich.desecrated_mods, vec!["+3 to Level of all Attack Skills".to_string()]);
        assert_eq!(rich.explicit_mods, vec!["252% increased Physical Damage".to_string()]);

        let q_url = build_trade2_query_url("Standard", r#"{"query":{"status":{"option":"available"}}}"#);
        assert!(q_url.starts_with("https://www.pathofexile.com/trade2/search/poe2/Standard?q="));
    }

    #[test]
    fn all_literal_stat_filter_emits_id_without_requiring_min_value() {
        let parsed = parse_full_poe2_item(
            "Rarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 80",
            None,
        )
        .unwrap();
        let mut filters = PriceCheckFilterState::default();
        filters.mods.push(PriceCheckModFilter {
            stat_id: "explicit.stat_armour100".to_string(),
            explicit_stat_id: None,
            use_explicit_stat: false,
            enabled: true,
            min: None,
            max: None,
            source_mod_index: Some(0),
            is_fractured_twin: false,
            ..Default::default()
        });
        let req = PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: parsed,
            filters,
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let payload = build_trade2_search_payload(&req);
        let stat_entry = &payload["query"]["stats"][0]["filters"][0];
        assert_eq!(stat_entry["id"], "explicit.stat_armour100");
        assert_eq!(stat_entry["disabled"], false);
        assert!(stat_entry.get("value").is_none());
    }

    #[test]
    fn implicit_plus_explicit_pseudo_and_non_pseudo_payloads_never_overconstrain() {
        use crate::trade::combined_mods::{
            synthesize_combined_mods, PSEUDO_TOTAL_FIRE_RES, PSEUDO_TOTAL_LIFE,
        };

        // 1. Ruby Ring: Implicit +25% Fire Res + Explicit +35% Fire Res = 60%
        // Must emit `pseudo.pseudo_total_fire_resistance` in `stats[0]`, NEVER `implicit.stat_* >= 60`,
        // AND suppress member mod filters defensively even if left enabled.
        let mut ring = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nEmber Band\nRuby Ring\n--------\nItem Level: 80\n--------\n+25% to Fire Resistance (implicit)\n--------\n+35% to Fire Resistance\n+60 to maximum Life",
            None,
        )
        .unwrap();
        ring.mods[0].stat_id = Some("implicit.stat_3372524247".to_string());
        ring.mods[0].explicit_stat_id = Some("explicit.stat_3372524247".to_string());
        ring.mods[1].stat_id = Some("explicit.stat_3372524247".to_string());
        ring.mods[2].stat_id = Some("explicit.stat_3299347043".to_string());

        let mut combined = synthesize_combined_mods(&ring, 0.10);
        let fire_row = combined
            .iter_mut()
            .find(|c| c.is_same_stat_merge && c.pseudo_stat_id.as_deref() == Some(PSEUDO_TOTAL_FIRE_RES))
            .expect("Ruby Ring should synthesize pseudo-backed Fire Res merge");
        fire_row.enabled = true;
        fire_row.min = Some(54.0);

        let mut filters = PriceCheckFilterState {
            match_base_type: false,
            combined_mods: combined,
            ..Default::default()
        };
        // Intentionally leave both member mods enabled to verify defensive mutual exclusion
        filters.mods.push(PriceCheckModFilter {
            stat_id: "implicit.stat_3372524247".to_string(),
            explicit_stat_id: Some("explicit.stat_3372524247".to_string()),
            use_explicit_stat: false,
            enabled: true,
            min: Some(25.0),
            max: None,
            source_mod_index: Some(0),
            is_fractured_twin: false,
            ..Default::default()
        });
        filters.mods.push(PriceCheckModFilter {
            stat_id: "explicit.stat_3372524247".to_string(),
            explicit_stat_id: None,
            use_explicit_stat: false,
            enabled: true,
            min: Some(35.0),
            max: None,
            source_mod_index: Some(1),
            is_fractured_twin: false,
            ..Default::default()
        });
        filters.mods.push(PriceCheckModFilter {
            stat_id: "explicit.stat_3299347043".to_string(),
            explicit_stat_id: None,
            use_explicit_stat: false,
            enabled: true,
            min: Some(54.0),
            max: None,
            source_mod_index: Some(2),
            is_fractured_twin: false,
            ..Default::default()
        });

        let ring_req = PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: ring,
            filters,
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let ring_payload = build_trade2_search_payload(&ring_req);
        let stats_arr = ring_payload["query"]["stats"].as_array().unwrap();
        assert_eq!(stats_arr.len(), 1, "pseudo merge should stay in stats[0] with zero extra groups");
        let and_filters = stats_arr[0]["filters"].as_array().unwrap();
        assert_eq!(and_filters.len(), 2, "only Life + pseudo Fire Res (member implicit/explicit suppressed)");
        assert!(and_filters.iter().any(|f| f["id"] == PSEUDO_TOTAL_FIRE_RES && f["value"]["min"] == 54.0));
        assert!(
            !and_filters.iter().any(|f| f["id"].as_str().unwrap_or("").starts_with("implicit.")),
            "must NEVER emit implicit.stat_* >= combined total"
        );
        // Verify ?q= URL carries exact payload JSON
        let q_json = serde_json::to_string(&ring_payload).unwrap();
        let q_url = build_trade2_query_url("Standard", &q_json);
        assert!(q_url.contains("pseudo.pseudo_total_fire_resistance"));

        // 2. Belt with Implicit +30 Life + Explicit +90 Life -> pseudo_total_life
        let mut belt = parse_full_poe2_item(
            "Item Class: Belts\nRarity: Rare\nGale Clasp\nRawhide Belt\n--------\nItem Level: 80\n--------\n+30 to maximum Life (implicit)\n--------\n+90 to maximum Life",
            None,
        )
        .unwrap();
        belt.mods[0].stat_id = Some("implicit.stat_3299347043".to_string());
        belt.mods[1].stat_id = Some("explicit.stat_3299347043".to_string());
        let mut belt_combined = synthesize_combined_mods(&belt, 0.10);
        belt_combined[0].enabled = true;
        let belt_payload = build_trade2_search_payload(&PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: belt,
            filters: PriceCheckFilterState {
                match_base_type: false,
                combined_mods: belt_combined,
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        });
        assert_eq!(belt_payload["query"]["stats"][0]["filters"][0]["id"], PSEUDO_TOTAL_LIFE);

        // 3. Gold Ring (non-pseudo): Implicit 15% IIR + Explicit 25% IIR = 40%
        // Must emit `weight` group in default mode, and proportional `count` in force_count mode,
        // NEVER `implicit.stat_3917489142 >= 36` or `implicit.stat_3917489142 >= 18`.
        let mut gold_ring = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nGilded Loop\nGold Ring\n--------\nItem Level: 80\n--------\n15% increased Rarity of Items found (implicit)\n--------\n25% increased Rarity of Items found",
            None,
        )
        .unwrap();
        gold_ring.mods[0].stat_id = Some("implicit.stat_3917489142".to_string());
        gold_ring.mods[1].stat_id = Some("explicit.stat_3917489142".to_string());
        let mut gold_combined = synthesize_combined_mods(&gold_ring, 0.10);
        gold_combined[0].enabled = true;
        gold_combined[0].min = Some(36.0);
        let gold_req = PriceCheckSearchRequest {
            league: "Standard".to_string(),
            parsed_item: gold_ring,
            filters: PriceCheckFilterState {
                match_base_type: false,
                combined_mods: gold_combined,
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let weight_payload = build_trade2_search_payload_inner(&gold_req, false, None);
        assert_eq!(weight_payload["query"]["stats"][0]["filters"].as_array().unwrap().len(), 0);
        assert_eq!(weight_payload["query"]["stats"][1]["type"], "weight");
        assert_eq!(weight_payload["query"]["stats"][1]["value"]["min"], 36.0);

        let count_payload = build_trade2_search_payload_inner(&gold_req, true, None);
        assert_eq!(count_payload["query"]["stats"][1]["type"], "count");
        let count_filters = count_payload["query"]["stats"][1]["filters"].as_array().unwrap();
        let imp_min = count_filters
            .iter()
            .find(|f| f["id"] == "implicit.stat_3917489142")
            .unwrap()["value"]["min"]
            .as_f64()
            .unwrap();
        let exp_min = count_filters
            .iter()
            .find(|f| f["id"] == "explicit.stat_3917489142")
            .unwrap()["value"]["min"]
            .as_f64()
            .unwrap();
        assert!((13.0..=15.0).contains(&imp_min), "implicit min must stay <= 15 (got {imp_min})");
        assert!((22.0..=25.0).contains(&exp_min), "explicit min must stay <= 25 (got {exp_min})");
    }

    #[test]
    fn single_res_and_all_res_payloads_emit_singular_pseudo_total_elemental_resistance() {
        use crate::trade::combined_mods::{
            synthesize_combined_mods, PSEUDO_TOTAL_ALL_ELE_RES, PSEUDO_TOTAL_ELE_RES,
        };

        // 1. Single-res Boots (+38% Fire Resistance only): Exact Match (min=38) & Broad (min=34)
        let mut boots = parse_full_poe2_item(
            "Item Class: Boots\nRarity: Rare\nAsh Greaves\nFortress Sabatons\n--------\nItem Level: 82\n--------\n+38% to Fire Resistance",
            None,
        )
        .unwrap();
        boots.mods[0].stat_id = Some("explicit.stat_3372524247".to_string());

        let mut combined = synthesize_combined_mods(&boots, 0.10);
        let ele = combined
            .iter_mut()
            .find(|c| c.id == "combined_ele_res")
            .expect("single-res boots combined_ele_res");
        ele.enabled = true;
        ele.min = Some(38.0); // Exact Match

        let req_exact = PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".to_string(),
            parsed_item: boots.clone(),
            filters: PriceCheckFilterState {
                match_base_type: false,
                combined_mods: combined.clone(),
                mods: vec![PriceCheckModFilter {
                    stat_id: "explicit.stat_3372524247".to_string(),
                    explicit_stat_id: None,
                    use_explicit_stat: false,
                    enabled: false,
                    min: Some(38.0),
                    max: None,
                    source_mod_index: Some(0),
                    is_fractured_twin: false,
                    ..Default::default()
                }],
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        };

        // Even under force_combined_count_mode = true (unauthenticated retry), pseudo_total_elemental_resistance
        // MUST stay in stats[0] (`and`) and NEVER emit `pseudo_total_all_elemental_resistances`!
        for force_count in [false, true] {
            let payload = build_trade2_search_payload_inner(&req_exact, force_count, None);
            let stats = payload["query"]["stats"].as_array().unwrap();
            assert_eq!(stats.len(), 1);
            let filters = stats[0]["filters"].as_array().unwrap();
            assert_eq!(filters.len(), 1);
            assert_eq!(filters[0]["id"], PSEUDO_TOTAL_ELE_RES);
            assert_ne!(filters[0]["id"], PSEUDO_TOTAL_ALL_ELE_RES);
            assert_eq!(filters[0]["value"]["min"], 38.0);
        }

        // 2. Single All-Res Ring (+15% to all Elemental Resistances = 45%)
        let mut ring = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nPrism Loop\nPrismatic Ring\n--------\nItem Level: 82\n--------\n+15% to all Elemental Resistances",
            None,
        )
        .unwrap();
        ring.mods[0].stat_id = Some("explicit.stat_2901986750".to_string());
        let mut ring_comb = synthesize_combined_mods(&ring, 0.10);
        let ring_ele = ring_comb
            .iter_mut()
            .find(|c| c.id == "combined_ele_res")
            .unwrap();
        ring_ele.enabled = true;
        ring_ele.min = Some(45.0);
        let ring_payload = build_trade2_search_payload(&PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".to_string(),
            parsed_item: ring,
            filters: PriceCheckFilterState {
                match_base_type: false,
                combined_mods: ring_comb,
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        });
        let ring_filter = &ring_payload["query"]["stats"][0]["filters"][0];
        assert_eq!(ring_filter["id"], PSEUDO_TOTAL_ELE_RES);
        assert_ne!(ring_filter["id"], PSEUDO_TOTAL_ALL_ELE_RES);
        assert_eq!(ring_filter["value"]["min"], 45.0);

        // 3. Manual override: unchecking Total Elemental Resistance & enabling single Fire Resistance
        //    emits exact single-element `explicit.stat_3372524247` (never all_elemental_resistances)
        let mut manual_comb = combined;
        manual_comb[0].enabled = false;
        let manual_payload = build_trade2_search_payload(&PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".to_string(),
            parsed_item: boots,
            filters: PriceCheckFilterState {
                match_base_type: false,
                combined_mods: manual_comb,
                mods: vec![PriceCheckModFilter {
                    stat_id: "explicit.stat_3372524247".to_string(),
                    explicit_stat_id: None,
                    use_explicit_stat: false,
                    enabled: true,
                    min: Some(38.0),
                    max: None,
                    source_mod_index: Some(0),
                    is_fractured_twin: false,
                    ..Default::default()
                }],
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        });
        let manual_filters = manual_payload["query"]["stats"][0]["filters"].as_array().unwrap();
        assert_eq!(manual_filters.len(), 1);
        assert_eq!(manual_filters[0]["id"], "explicit.stat_3372524247");
        assert_eq!(manual_filters[0]["value"]["min"], 38.0);
    }

    #[test]
    fn unidentified_unique_and_rare_payloads_emit_identified_filter_and_query_url_parity() {
        // 1. Disambiguated Unidentified Unique (From Nothing + Diamond) -> sends name + type + identified="false"
        let mut unid_diamond = parse_full_poe2_item(
            "Item Class: Jewels\nRarity: Unique\nDiamond\n--------\nItem Level: 80\n--------\nUnidentified",
            None,
        )
        .unwrap();
        unid_diamond.name = "From Nothing".to_string();

        let disambig_req = PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".to_string(),
            parsed_item: unid_diamond,
            filters: PriceCheckFilterState {
                match_base_type: true,
                identified: "no".to_string(),
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let p1 = build_trade2_search_payload_inner(&disambig_req, false, None);
        assert_eq!(p1["query"]["name"], "From Nothing");
        assert_eq!(p1["query"]["type"], "Diamond");
        assert_eq!(p1["query"]["filters"]["misc_filters"]["filters"]["identified"]["option"], "false");
        let q1_json = serde_json::to_string(&p1).unwrap();
        let q1_url = build_trade2_query_url("Conquerors of Wraeclast", &q1_json);
        assert!(q1_url.starts_with(
            "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast?q="
        ));
        assert!(q1_url.contains("identified"));
        assert!(q1_url.contains("From%20Nothing"));

        // 2. "Search Any" unnamed Unidentified Unique -> omits query.name, emits rarity="unique" + identified="false"
        let any_diamond = parse_full_poe2_item(
            "Item Class: Jewels\nRarity: Unique\nDiamond\n--------\nItem Level: 80\n--------\nUnidentified",
            None,
        )
        .unwrap();
        let any_req = PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".to_string(),
            parsed_item: any_diamond,
            filters: PriceCheckFilterState {
                match_base_type: true,
                identified: "no".to_string(),
                ..Default::default()
            },
            save_history: false,
            source_locale: ClientLocale::En,
        };
        let p2 = build_trade2_search_payload_inner(&any_req, false, None);
        assert!(p2["query"].get("name").is_none());
        assert_eq!(p2["query"]["type"], "Diamond");
        assert_eq!(p2["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"], "unique");
        assert_eq!(p2["query"]["filters"]["misc_filters"]["filters"]["identified"]["option"], "false");
        let q2_url = build_trade2_query_url("Conquerors of Wraeclast", &serde_json::to_string(&p2).unwrap());
        assert!(q2_url.contains("unique"));
        assert!(q2_url.contains("identified"));

        // 3. Unidentified Tier 5 Rare -> emits identified="false" + unidentified_tier min=5;
        //    toggling to "yes" emits identified="true"; "any" omits identified.
        let unid_ring = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nSapphire Ring (Tier 5)\n--------\nItem Level: 81\n--------\nUnidentified",
            None,
        )
        .unwrap();
        let p3 = build_trade2_search_payload_inner(
            &PriceCheckSearchRequest {
                league: "Conquerors of Wraeclast".to_string(),
                parsed_item: unid_ring.clone(),
                filters: PriceCheckFilterState {
                    match_base_type: true,
                    rarity_filter: Some("rare".to_string()),
                    identified: "no".to_string(),
                    min_unidentified_tier: Some(5),
                    ..Default::default()
                },
                save_history: false,
                source_locale: ClientLocale::En,
            },
            false,
            None,
        );
        assert!(p3["query"].get("name").is_none());
        assert_eq!(p3["query"]["type"], "Sapphire Ring");
        assert_eq!(p3["query"]["filters"]["misc_filters"]["filters"]["identified"]["option"], "false");
        assert_eq!(p3["query"]["filters"]["misc_filters"]["filters"]["unidentified_tier"]["min"], 5);

        let p_yes = build_trade2_search_payload_inner(
            &PriceCheckSearchRequest {
                league: "Conquerors of Wraeclast".to_string(),
                parsed_item: unid_ring.clone(),
                filters: PriceCheckFilterState {
                    identified: "yes".to_string(),
                    ..Default::default()
                },
                save_history: false,
                source_locale: ClientLocale::En,
            },
            false,
            None,
        );
        assert_eq!(p_yes["query"]["filters"]["misc_filters"]["filters"]["identified"]["option"], "true");

        let p_any = build_trade2_search_payload_inner(
            &PriceCheckSearchRequest {
                league: "Conquerors of Wraeclast".to_string(),
                parsed_item: unid_ring,
                filters: PriceCheckFilterState {
                    identified: "any".to_string(),
                    ..Default::default()
                },
                save_history: false,
                source_locale: ClientLocale::En,
            },
            false,
            None,
        );
        assert!(p_any["query"]["filters"]
            .get("misc_filters")
            .and_then(|m| m.get("filters"))
            .and_then(|f| f.get("identified"))
            .is_none());
    }

    #[test]
    fn outlier_trimming_blocks_price_fixers_while_preserving_flat_cheap_markets() {
        let mk = |ex: f64, is_merchant: bool| TradeListingRow {
            id: "id".to_string(),
            item_name: "Item".to_string(),
            base_type: "Base".to_string(),
            rarity: "Rare".to_string(),
            price_amount: ex,
            price_currency: "exalted".to_string(),
            value_exalt: Some(ex),
            value_divine: None,
            indexed_at: String::new(),
            account_name: "acc".to_string(),
            online_status: Some("online".to_string()),
            is_merchant,
            gold_fee: if is_merchant { Some(100) } else { None },
            whisper: None,
            item_level: Some(80),
            item_quality: None,
            socket_count: None,
            corrupted: false,
            twice_corrupted: false,
            icon_url: String::new(),
            weighted_score: None,
            weighted_score_source: None,
            weighted_group_scores: None,
            item_json: "{}".to_string(),
        };

        // 1. Classic 1-exalt price-fixer bait in a 50-80 ex market -> excluded from stats
        let baited = vec![
            mk(1.0, false),
            mk(1.0, false),
            mk(45.0, true),
            mk(50.0, true),
            mk(50.0, true),
            mk(55.0, true),
            mk(60.0, true),
            mk(65.0, true),
            mk(70.0, true),
            mk(80.0, true),
        ];
        let s1 = compute_price_stats_from_listings(&baited, Some(200.0));
        assert_eq!(s1.excluded_outlier_count, 2);
        assert_eq!(s1.min_exalt, Some(45.0));
        assert_eq!(s1.priced_count, 8);
        assert!(s1.median_exalt.unwrap() >= 55.0);

        // 2. Flat 1-exalt cheap market (10x 1 ex IB) -> NEVER trimmed!
        let flat_cheap: Vec<TradeListingRow> = (0..10).map(|_| mk(1.0, true)).collect();
        let s2 = compute_price_stats_from_listings(&flat_cheap, Some(200.0));
        assert_eq!(s2.excluded_outlier_count, 0);
        assert_eq!(s2.min_exalt, Some(1.0));
        assert_eq!(s2.median_exalt, Some(1.0));
        assert_eq!(s2.priced_count, 10);

        // 3. Normal 1-5 ex low-end market -> NEVER trimmed!
        let low_spread: Vec<TradeListingRow> = [1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 5.0, 5.0]
            .into_iter()
            .map(|v| mk(v, true))
            .collect();
        let s3 = compute_price_stats_from_listings(&low_spread, Some(200.0));
        assert_eq!(s3.excluded_outlier_count, 0);
        assert_eq!(s3.min_exalt, Some(1.0));
        assert_eq!(s3.priced_count, 8);
    }

    #[test]
    fn route_trade_mod_array_honors_poe2_domain_field() {
        let item_json = json!({
            "name": "Woe Edge",
            "typeLine": "Gilded Sword",
            "baseType": "Gilded Sword",
            "frameTypeId": "rare",
            "explicitMods": [
                { "description": "20% increased Attack Speed", "domain": "fractured" },
                { "description": "+40 to maximum Life", "domain": "desecrated" },
                { "description": "Adds 10 to 20 Fire Damage", "domain": "augment" }
            ]
        });
        let rich = build_rich_meta_from_trade_item(&item_json, None);
        assert_eq!(rich.fractured_mods, vec!["20% increased Attack Speed".to_string()]);
        assert_eq!(rich.desecrated_mods, vec!["+40 to maximum Life".to_string()]);
        assert_eq!(rich.rune_mods, vec!["Adds 10 to 20 Fire Damage".to_string()]);

        let vaal_json = json!({
            "name": "Soul Tether",
            "typeLine": "Long Belt",
            "baseType": "Long Belt",
            "frameTypeId": "unique",
            "mutated": true,
            "explicitMods": ["+29 to Intelligence"],
            "mutatedMods": ["Life Regeneration is applied to Energy Shield instead"]
        });
        let vaal_rich = build_rich_meta_from_trade_item(&vaal_json, None);
        let state = vaal_rich.tooltip_state.expect("tooltip_state");
        assert!(state.mutated);
        assert!(state.vaal_unique);
        assert!(state
            .display_mods
            .iter()
            .any(|m| m.group == "mutated" && m.text.contains("Energy Shield")));
    }
}
