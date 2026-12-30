use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{info, warn};

use crate::clipboard::{
    get_locale_profile, infer_trade_category, item_class_from_trade_category,
    trade2_static_origin_for_locale, ClientLocale, ItemBaseResolver, ResolvedBaseInfo,
    StatOptionEntry, StatValueCapability,
};
use crate::db::{unix_timestamp, Database, TradeStaticCacheRecord};
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::trade::stat_matcher::{
    is_headhunter_stealing_enchant_id, is_internal_dnt_stat_text, StatMatcher, TradeStatsResponse,
};

/// 24-hour SQLite cache TTL for `trade2/data/stats`, `trade2/data/items`, and `trade2/data/filters`.
pub const TRADE_STATIC_TTL_SECS: i64 = 24 * 60 * 60;

/// Version stamp persisted in `trade_static_cache.league` so upgrading ExileVault II
/// or static payload format revision automatically refreshes stale GGG Trade2 definitions.
pub const TRADE_STATIC_CACHE_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"), "-r2");

/// Canonical SQLite `trade_static_cache.endpoint_key` keyed by product, market, approved origin
/// host, concrete locale, and endpoint (never `"auto"`).
pub fn static_endpoint_key(locale: ClientLocale, endpoint: &str) -> String {
    let profile = get_locale_profile(locale);
    let host = trade2_static_origin_for_locale(locale)
        .and_then(|o| url::Url::parse(o).ok())
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_else(|| "none".to_string());
    format!("poe2:{}:{}:{}:{endpoint}", profile.market.as_str(), host, locale.as_str())
}

/// Returns true for GGG Trade2 placeholder/unfinished sentinel Unique entries (e.g. `INCOMPLETE`).
pub fn is_provider_sentinel_unique(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case("INCOMPLETE")
}

/// Returns true when a Trade2 item row carries an explicit `legacy` discriminator.
pub fn is_legacy_discriminator(disc: Option<&str>) -> bool {
    disc.is_some_and(|d| d.trim().eq_ignore_ascii_case("legacy"))
}

/// Returns true ONLY for exact permanent leagues where legacy item variants may legitimately
/// drop/trade — NEVER seasonal leagues that happen to start with `"Hardcore "` (e.g.
/// `"Hardcore Conquerors of Wraeclast"`).
pub fn league_allows_legacy_variants(league: &str) -> bool {
    matches!(
        league.trim().to_ascii_lowercase().as_str(),
        "standard"
            | "hardcore"
            | "ssf standard"
            | "ssf hardcore"
            | "standard (ssf)"
            | "hardcore (ssf)"
            | "ruthless"
            | "hardcore ruthless"
            | "ssf ruthless"
            | "ssf hardcore ruthless"
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeStaticStatus {
    pub stats_loaded: bool,
    pub items_loaded: bool,
    #[serde(default)]
    pub filters_loaded: bool,
    pub stat_count: usize,
    pub base_type_count: usize,
    pub unique_count: usize,
    #[serde(default)]
    pub filter_group_count: usize,
    pub stats_fetched_at: Option<i64>,
    pub items_fetched_at: Option<i64>,
    #[serde(default)]
    pub filters_fetched_at: Option<i64>,
    #[serde(default)]
    pub locale: ClientLocale,
}

// ---------------------------------------------------------------------------
// Live PoE 2 `/api/trade2/data/filters` Schema
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct RawTradeFiltersResponse {
    #[serde(default)]
    result: Vec<RawTradeFilterGroup>,
}

#[derive(Debug, Deserialize)]
struct RawTradeFilterGroup {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub filters: Vec<RawTradeFilterField>,
}

#[derive(Debug, Deserialize)]
struct RawTradeFilterField {
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(rename = "minMax", default)]
    pub min_max: bool,
    #[serde(rename = "fullSpan", default)]
    pub full_span: bool,
    #[serde(default)]
    pub input: Option<RawTradeFilterInput>,
    #[serde(default)]
    pub option: Option<RawTradeFilterOptionWrapper>,
}

#[derive(Debug, Deserialize)]
struct RawTradeFilterInput {
    #[serde(default)]
    pub placeholder: String,
}

#[derive(Debug, Deserialize)]
struct RawTradeFilterOptionWrapper {
    #[serde(default)]
    pub options: Vec<RawTradeFilterOption>,
}

#[derive(Debug, Deserialize)]
struct RawTradeFilterOption {
    #[serde(default)]
    pub id: Option<Value>,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TradeFilterOptionSchema {
    /// `None` corresponds to PoE 2 Trade's `<null>` ("Any" / default) option.
    pub id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TradeFilterFieldSchema {
    pub id: String,
    pub text: String,
    pub min_max: bool,
    pub full_span: bool,
    pub input_placeholder: Option<String>,
    pub options: Vec<TradeFilterOptionSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TradeFilterGroupSchema {
    pub id: String,
    pub title: String,
    pub filters: Vec<TradeFilterFieldSchema>,
}

pub fn parse_trade_filters_schema(raw_json: &str) -> AppResult<Vec<TradeFilterGroupSchema>> {
    let parsed: RawTradeFiltersResponse = serde_json::from_str(raw_json)
        .map_err(|e| AppError::Network(format!("Invalid trade2/data/filters JSON: {e}")))?;
    let mut out = Vec::with_capacity(parsed.result.len());
    for grp in parsed.result {
        let mut fields = Vec::with_capacity(grp.filters.len());
        for f in grp.filters {
            let options = f
                .option
                .map(|w| {
                    w.options
                        .into_iter()
                        .map(|o| {
                            let id = o.id.and_then(|v| match v {
                                Value::Null => None,
                                Value::String(s) => Some(s),
                                Value::Bool(b) => Some(b.to_string()),
                                Value::Number(n) => Some(n.to_string()),
                                other => Some(other.to_string()),
                            });
                            TradeFilterOptionSchema { id, text: o.text }
                        })
                        .collect()
                })
                .unwrap_or_default();
            fields.push(TradeFilterFieldSchema {
                id: f.id,
                text: f.text,
                min_max: f.min_max,
                full_span: f.full_span,
                input_placeholder: f.input.map(|i| i.placeholder),
                options,
            });
        }
        out.push(TradeFilterGroupSchema {
            id: grp.id,
            title: grp.title,
            filters: fields,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Searchable Frontend Catalog Entries (`stats` + `items` + `filters`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeCatalogStat {
    pub id: String,
    pub text: String,
    pub group: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub value_capability: StatValueCapability,
    #[serde(default)]
    pub is_internal_dnt: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<StatOptionEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeCatalogItem {
    pub base_type: String,
    pub name: Option<String>,
    pub trade_category: String,
    pub group_label: String,
    pub is_unique: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeCatalogPayload {
    pub status: TradeStaticStatus,
    pub filters: Vec<TradeFilterGroupSchema>,
    pub stats: Vec<TradeCatalogStat>,
    pub items: Vec<TradeCatalogItem>,
}

// ---------------------------------------------------------------------------
// PoE 2 `/api/trade2/data/items` Index
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct TradeItemsResponse {
    #[serde(default)]
    pub result: Vec<TradeItemGroup>,
}

#[derive(Debug, Deserialize)]
pub struct TradeItemGroup {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub entries: Vec<TradeItemEntry>,
}

#[derive(Debug, Deserialize)]
pub struct TradeItemEntry {
    #[serde(rename = "type", default)]
    pub base_type: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub disc: Option<String>,
    #[serde(default)]
    pub flags: Option<TradeItemFlags>,
}

#[derive(Debug, Deserialize)]
pub struct TradeItemFlags {
    #[serde(default)]
    pub unique: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnidentifiedUniqueCandidate {
    pub name: String,
    pub base_type: String,
    pub trade_category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<String>,
    pub icon_url: String,
    #[serde(default)]
    pub icon_urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_exalt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_divine: Option<f64>,
}

#[derive(Debug, Clone)]
struct UniqueCatalogRecord {
    name: String,
    base_type: String,
    trade_category: String,
    disc: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TradeItemsIndex {
    base_by_lower: HashMap<String, ResolvedBaseInfo>,
    /// `(lower_name, lower_base)` -> canonical record (prefers non-legacy variant when both exist)
    uniques_by_pair: HashMap<(String, String), UniqueCatalogRecord>,
    /// `lower_name` -> all distinct non-sentinel non-legacy records sharing `lower_name`
    uniques_by_name_all: HashMap<String, Vec<UniqueCatalogRecord>>,
    /// `lower_base_type` -> deduplicated non-sentinel non-legacy records sorted alphabetically
    uniques_by_base: HashMap<String, Vec<UniqueCatalogRecord>>,
    /// `lower_base_type` -> deduplicated non-sentinel records INCLUDING legacy variants
    uniques_by_base_with_legacy: HashMap<String, Vec<UniqueCatalogRecord>>,
    /// Sorted by base_type char length descending for accurate script-aware Magic base extraction.
    bases_desc_len: Vec<(String, ResolvedBaseInfo)>,
    /// Flat catalog entries for the Complex Query Builder item picker.
    catalog_items: Vec<TradeCatalogItem>,
}

impl TradeItemsIndex {
    pub fn from_json(raw_json: &str) -> AppResult<Self> {
        let parsed: TradeItemsResponse = serde_json::from_str(raw_json)
            .map_err(|e| AppError::Network(format!("Invalid trade2/data/items JSON: {e}")))?;
        Ok(Self::from_response(parsed))
    }

    pub fn from_response(resp: TradeItemsResponse) -> Self {
        let mut base_by_lower: HashMap<String, ResolvedBaseInfo> = HashMap::new();
        let mut uniques_by_pair: HashMap<(String, String), UniqueCatalogRecord> = HashMap::new();
        let mut uniques_by_name_all: HashMap<String, Vec<UniqueCatalogRecord>> = HashMap::new();
        let mut uniques_by_base: HashMap<String, Vec<UniqueCatalogRecord>> = HashMap::new();
        let mut uniques_by_base_with_legacy: HashMap<String, Vec<UniqueCatalogRecord>> =
            HashMap::new();
        let mut seen_base_current: HashSet<(String, String, Option<String>)> = HashSet::new();
        let mut seen_base_all: HashSet<(String, String, Option<String>)> = HashSet::new();
        let mut catalog_items: Vec<TradeCatalogItem> = Vec::new();
        let mut seen_catalog_keys: HashSet<(bool, String, String, Option<String>)> = HashSet::new();

        for group in resp.result {
            let group_id = group.id.trim().to_ascii_lowercase();
            let group_ui = ui_category_for_group(&group_id);
            let group_label = if group.label.trim().is_empty() {
                group_ui.to_string()
            } else {
                group.label.clone()
            };

            for entry in group.entries {
                let base = entry.base_type.trim();
                if base.is_empty() {
                    continue;
                }
                let is_unique = entry.flags.as_ref().map(|f| f.unique).unwrap_or(false);
                let base_lower = base.to_lowercase();
                let disc = entry
                    .disc
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);

                let trade_cat = refine_trade_category(&group_id, base);
                let item_class = item_class_from_trade_category(&trade_cat);
                let resolved = ResolvedBaseInfo {
                    base_type: base.to_string(),
                    item_class: if item_class.is_empty() {
                        group.label.clone()
                    } else {
                        item_class.to_string()
                    },
                    trade_category: trade_cat.clone(),
                    ui_category: if is_unique {
                        "Uniques".to_string()
                    } else {
                        group_ui.to_string()
                    },
                };

                if is_unique {
                    if let Some(u_name) =
                        entry.name.as_deref().map(str::trim).filter(|s| !s.is_empty())
                    {
                        // Strip provider sentinel rows (e.g. `INCOMPLETE`) BEFORE grouping.
                        if is_provider_sentinel_unique(u_name) {
                            continue;
                        }
                        let is_legacy = is_legacy_discriminator(disc.as_deref());
                        let u_lower = u_name.to_lowercase();
                        let pair_key = (u_lower.clone(), base_lower.clone());
                        let canon = UniqueCatalogRecord {
                            name: u_name.to_string(),
                            base_type: base.to_string(),
                            trade_category: trade_cat.clone(),
                            disc: disc.clone(),
                        };

                        // Prefer non-legacy entry in `uniques_by_pair` if both exist.
                        let should_replace_pair = uniques_by_pair
                            .get(&pair_key)
                            .is_none_or(|prev| {
                                is_legacy_discriminator(prev.disc.as_deref()) && !is_legacy
                            });
                        if should_replace_pair {
                            uniques_by_pair.insert(pair_key.clone(), canon.clone());
                        }

                        let disc_norm = disc.as_deref().map(|d| d.to_ascii_lowercase());
                        if !is_legacy {
                            let name_list = uniques_by_name_all.entry(u_lower.clone()).or_default();
                            if !name_list.iter().any(|r| {
                                r.base_type.to_lowercase() == base_lower
                                    && r.disc.as_deref().map(|d| d.to_ascii_lowercase()) == disc_norm
                            }) {
                                name_list.push(canon.clone());
                            }
                            if seen_base_current.insert((
                                base_lower.clone(),
                                u_lower.clone(),
                                disc_norm.clone(),
                            )) {
                                uniques_by_base
                                    .entry(base_lower.clone())
                                    .or_default()
                                    .push(canon.clone());
                            }
                        }

                        if seen_base_all.insert((
                            base_lower.clone(),
                            u_lower.clone(),
                            disc_norm.clone(),
                        )) {
                            uniques_by_base_with_legacy
                                .entry(base_lower.clone())
                                .or_default()
                                .push(canon);
                        }

                        if seen_catalog_keys.insert((true, u_lower, base_lower, disc_norm)) {
                            catalog_items.push(TradeCatalogItem {
                                base_type: base.to_string(),
                                name: Some(u_name.to_string()),
                                trade_category: trade_cat.clone(),
                                group_label: group_label.clone(),
                                is_unique: true,
                                disc,
                            });
                        }
                    }
                } else {
                    if seen_catalog_keys.insert((false, String::new(), base_lower.clone(), None)) {
                        catalog_items.push(TradeCatalogItem {
                            base_type: base.to_string(),
                            name: None,
                            trade_category: trade_cat.clone(),
                            group_label: group_label.clone(),
                            is_unique: false,
                            disc: None,
                        });
                    }
                    base_by_lower.entry(base_lower).or_insert(resolved);
                }
            }
        }

        let sort_records = |list: &mut Vec<UniqueCatalogRecord>| {
            list.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.disc.cmp(&b.disc))
            });
        };
        for list in uniques_by_base.values_mut() {
            sort_records(list);
        }
        for list in uniques_by_base_with_legacy.values_mut() {
            sort_records(list);
        }

        let mut bases_desc_len: Vec<(String, ResolvedBaseInfo)> = base_by_lower
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        bases_desc_len.sort_by(|a, b| {
            b.0.chars()
                .count()
                .cmp(&a.0.chars().count())
                .then_with(|| a.0.cmp(&b.0))
        });

        Self {
            base_by_lower,
            uniques_by_pair,
            uniques_by_name_all,
            uniques_by_base,
            uniques_by_base_with_legacy,
            bases_desc_len,
            catalog_items,
        }
    }

    pub fn base_count(&self) -> usize {
        self.base_by_lower.len()
    }

    pub fn unique_count(&self) -> usize {
        self.uniques_by_pair.len()
    }

    pub fn catalog_items(&self) -> &[TradeCatalogItem] {
        &self.catalog_items
    }

    /// Resolves canonical `(name, base_type, trade_category)` for a Unique item.
    /// Matches exact `(name, base)` pair first; only falls back to name-only when the Unique
    /// maps unambiguously to a single base type (never replaces a valid variant base with another).
    pub fn resolve_unique(&self, name: &str, base_type: &str) -> Option<(String, String, String)> {
        let n = name.trim().to_lowercase();
        let b = base_type.trim().to_lowercase();
        if let Some(hit) = self.uniques_by_pair.get(&(n.clone(), b.clone())) {
            return Some((
                hit.name.clone(),
                hit.base_type.clone(),
                hit.trade_category.clone(),
            ));
        }
        // Only fall back to name-only when no explicit variant base is contradicted and the
        // name uniquely identifies a single base type.
        if let Some(list) = self.uniques_by_name_all.get(&n) {
            if list.len() == 1 && (b.is_empty() || list[0].base_type.to_lowercase() == b) {
                let only = &list[0];
                return Some((
                    only.name.clone(),
                    only.base_type.clone(),
                    only.trade_category.clone(),
                ));
            }
        }
        None
    }

    /// Returns all known current-league PoE 2 Unique items sharing `base_type`, sorted alphabetically.
    /// Excludes provider sentinel rows (`INCOMPLETE`) and `legacy`-discriminated rows.
    pub fn uniques_for_base_type(&self, base_type: &str) -> Vec<UnidentifiedUniqueCandidate> {
        self.uniques_for_base_type_in_league(base_type, "")
    }

    /// League-aware variant of `uniques_for_base_type` (includes `legacy` variants in Standard/Hardcore).
    pub fn uniques_for_base_type_in_league(
        &self,
        base_type: &str,
        league: &str,
    ) -> Vec<UnidentifiedUniqueCandidate> {
        let key = base_type.trim().to_lowercase();
        if key.is_empty() {
            return Vec::new();
        }
        let table = if league_allows_legacy_variants(league) {
            &self.uniques_by_base_with_legacy
        } else {
            &self.uniques_by_base
        };
        table
            .get(&key)
            .map(|entries| {
                entries
                    .iter()
                    .map(|rec| UnidentifiedUniqueCandidate {
                        name: rec.name.clone(),
                        base_type: rec.base_type.clone(),
                        trade_category: rec.trade_category.clone(),
                        disc: rec.disc.clone(),
                        icon_url: String::new(),
                        icon_urls: Vec::new(),
                        price_exalt: None,
                        price_divine: None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Returns all multi-candidate bases (`>= 2` eligible Uniques) for auditing and census checks.
    pub fn multi_candidate_bases(&self, include_legacy: bool) -> HashMap<String, Vec<UnidentifiedUniqueCandidate>> {
        let table = if include_legacy {
            &self.uniques_by_base_with_legacy
        } else {
            &self.uniques_by_base
        };
        let mut out = HashMap::new();
        for entries in table.values() {
            if entries.len() >= 2 {
                let canonical_base = entries[0].base_type.clone();
                let list = entries
                    .iter()
                    .map(|rec| UnidentifiedUniqueCandidate {
                        name: rec.name.clone(),
                        base_type: rec.base_type.clone(),
                        trade_category: rec.trade_category.clone(),
                        disc: rec.disc.clone(),
                        icon_url: String::new(),
                        icon_urls: Vec::new(),
                        price_exalt: None,
                        price_divine: None,
                    })
                    .collect();
                out.insert(canonical_base, list);
            }
        }
        out
    }
}

fn is_cjk_or_thai(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0E00..=0x0E7F // Thai
            | 0x3040..=0x30FF // Hiragana & Katakana
            | 0x4E00..=0x9FFF // CJK Unified
            | 0x3400..=0x4DBF // CJK Ext A
            | 0xAC00..=0xD7AF // Hangul
    )
}

impl ItemBaseResolver for TradeItemsIndex {
    fn resolve_base(&self, base_type: &str) -> Option<ResolvedBaseInfo> {
        let key = base_type.trim().to_lowercase();
        if let Some(hit) = self.base_by_lower.get(&key) {
            return Some(hit.clone());
        }
        None
    }

    fn extract_magic_base(&self, full_name: &str) -> Option<ResolvedBaseInfo> {
        let lower = full_name.trim().to_lowercase();
        if lower.is_empty() {
            return None;
        }
        if let Some(exact) = self.base_by_lower.get(&lower) {
            return Some(exact.clone());
        }
        // Find the longest known base type appearing on script-aware boundaries inside the Magic name.
        for (base_lower, info) in &self.bases_desc_len {
            let char_len = base_lower.chars().count();
            let base_has_non_spaced_script = base_lower.chars().any(is_cjk_or_thai);
            if (!base_has_non_spaced_script && char_len < 3) || char_len < 2 {
                continue;
            }
            if let Some(pos) = lower.find(base_lower.as_str()) {
                let end = pos + base_lower.len();
                let left_char = lower[..pos].chars().next_back();
                let right_char = lower[end..].chars().next();
                let left_ok = match left_char {
                    None => true,
                    Some(c) if base_has_non_spaced_script => !c.is_ascii_alphanumeric(),
                    Some(c) => !c.is_alphanumeric(),
                };
                let right_ok = match right_char {
                    None => true,
                    Some(c) if base_has_non_spaced_script => !c.is_ascii_alphanumeric(),
                    Some(c) => !c.is_alphanumeric(),
                };
                if left_ok && right_ok {
                    return Some(info.clone());
                }
            }
        }
        None
    }
}

fn ui_category_for_group(group_id: &str) -> &'static str {
    match group_id {
        "weapon" => "Weapons",
        "armour" => "Armour",
        "accessory" => "Accessories",
        "flask" => "Flasks",
        "jewel" => "Jewels",
        "map" => "Waystones",
        "gem" => "Gems",
        "currency" => "Currency",
        _ => "Other",
    }
}

fn refine_trade_category(group_id: &str, base: &str) -> String {
    let low = base.trim().to_ascii_lowercase();
    if group_id == "currency" {
        if low.contains("soul core") {
            return "currency.soulcore".to_string();
        }
        if low.contains("omen of") || low.starts_with("omen ") {
            return "currency.omen".to_string();
        }
        if low.contains("idol") {
            return "currency.idol".to_string();
        }
        if low.contains("rune") && !low.contains("runemastered") && !low.contains("runeforged") {
            return "currency.rune".to_string();
        }
        return "currency".to_string();
    }
    if let Some(refined) = infer_trade_category("", "", "", base) {
        if refined == group_id || refined.starts_with(&format!("{group_id}.")) {
            return refined;
        }
    }
    match group_id {
        "weapon" | "armour" | "accessory" | "flask" | "jewel" | "map" | "gem" | "currency" => {
            group_id.to_string()
        }
        "sanctum" => "sanctum.relic".to_string(),
        _ => group_id.to_string(),
    }
}

fn build_stat_catalog(resp: &TradeStatsResponse) -> Vec<TradeCatalogStat> {
    let mut out: Vec<TradeCatalogStat> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();

    for group in &resp.result {
        let g = {
            let low = group.id.trim().to_ascii_lowercase();
            if low == "augment" {
                "rune".to_string()
            } else {
                low
            }
        };
        for entry in &group.entries {
            let id = entry.id.trim();
            let text = entry.text.replace("\r\n", "\n").replace('\r', "\n");
            let trimmed = text.trim();
            if id.is_empty() || trimmed.is_empty() {
                continue;
            }
            if let Some(&existing_idx) = index_by_id.get(id) {
                let existing = &mut out[existing_idx];
                if existing.text != trimmed && !existing.aliases.iter().any(|a| a == trimmed) {
                    existing.aliases.push(trimmed.to_string());
                }
                if existing.options.is_empty() {
                    if let Some(opt) = &entry.option {
                        existing.options = opt.options.clone();
                    }
                }
                continue;
            }

            let options = entry
                .option
                .as_ref()
                .map(|o| o.options.clone())
                .unwrap_or_default();
            let hash_count = trimmed.matches('#').count();
            let is_hh = is_headhunter_stealing_enchant_id(id) && hash_count == 1;
            let value_capability = if is_hh {
                StatValueCapability::PresenceOnly
            } else if !options.is_empty() {
                if hash_count > 1 {
                    StatValueCapability::NumericAndOption
                } else {
                    StatValueCapability::OptionOnly
                }
            } else if hash_count > 0 {
                StatValueCapability::Numeric
            } else {
                StatValueCapability::PresenceOnly
            };

            let idx = out.len();
            index_by_id.insert(id.to_string(), idx);
            out.push(TradeCatalogStat {
                id: id.to_string(),
                text: trimmed.to_string(),
                group: g.clone(),
                aliases: Vec::new(),
                value_capability,
                is_internal_dnt: is_internal_dnt_stat_text(trimmed),
                options,
            });
        }
    }
    out
}

/// Compiled in-memory PoE 2 static trade index loaded from SQLite (24h TTL) or synced live.
pub struct CompiledTradeStaticData {
    pub locale: ClientLocale,
    pub stat_matcher: StatMatcher,
    pub items_index: TradeItemsIndex,
    pub filters_schema: Vec<TradeFilterGroupSchema>,
    pub stat_catalog: Vec<TradeCatalogStat>,
    pub cache_version: String,
    pub stats_fetched_at: i64,
    pub items_fetched_at: i64,
    pub filters_fetched_at: Option<i64>,
}

impl CompiledTradeStaticData {
    pub fn is_fresh(&self, now: i64) -> bool {
        self.cache_version == TRADE_STATIC_CACHE_VERSION
            && now.saturating_sub(self.stats_fetched_at) < TRADE_STATIC_TTL_SECS
            && now.saturating_sub(self.items_fetched_at) < TRADE_STATIC_TTL_SECS
            && self
                .filters_fetched_at
                .is_some_and(|ft| now.saturating_sub(ft) < TRADE_STATIC_TTL_SECS)
    }

    pub fn status(&self) -> TradeStaticStatus {
        TradeStaticStatus {
            stats_loaded: self.stat_matcher.stat_count() > 0,
            items_loaded: self.items_index.base_count() > 0,
            filters_loaded: !self.filters_schema.is_empty(),
            stat_count: self.stat_matcher.stat_count(),
            base_type_count: self.items_index.base_count(),
            unique_count: self.items_index.unique_count(),
            filter_group_count: self.filters_schema.len(),
            stats_fetched_at: Some(self.stats_fetched_at),
            items_fetched_at: Some(self.items_fetched_at),
            filters_fetched_at: self.filters_fetched_at,
            locale: self.locale,
        }
    }

    pub fn to_catalog_payload(&self) -> TradeCatalogPayload {
        TradeCatalogPayload {
            status: self.status(),
            filters: self.filters_schema.clone(),
            stats: self.stat_catalog.clone(),
            items: self.items_index.catalog_items().to_vec(),
        }
    }
}

fn looks_like_html_payload(raw: &str) -> bool {
    let trimmed = raw.trim_start();
    let head: String = trimmed.chars().take(32).collect();
    let low = head.to_ascii_lowercase();
    low.starts_with("<!doctype") || low.starts_with("<html") || low.starts_with("<head")
}

fn text_has_expected_non_latin_script(locale: ClientLocale, text: &str) -> bool {
    match locale {
        ClientLocale::Ja => text
            .chars()
            .any(|c| ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)),
        ClientLocale::Ko => text
            .chars()
            .any(|c| ('\u{AC00}'..='\u{D7AF}').contains(&c) || ('\u{1100}'..='\u{11FF}').contains(&c)),
        ClientLocale::Ru => text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
        ClientLocale::Th => text.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c)),
        ClientLocale::ZhTw | ClientLocale::ZhCn => {
            text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
        }
        _ => true,
    }
}

/// Validates independent locale evidence across `stats` so an English `stats.json` paired with a
/// single localized filter label can NEVER poison a non-English locale cache.
fn validate_stats_locale_evidence(locale: ClientLocale, stats: &TradeStatsResponse) -> AppResult<()> {
    let group_ids: HashSet<String> = stats
        .result
        .iter()
        .map(|g| {
            let low = g.id.trim().to_ascii_lowercase();
            if low == "augment" {
                "rune".to_string()
            } else {
                low
            }
        })
        .collect();
    for req in ["explicit", "implicit", "enchant"] {
        if !group_ids.contains(req) {
            return Err(AppError::Network(format!(
                "Trade2 static stats feed for '{}' missing required group '{req}'.",
                locale.as_str()
            )));
        }
    }

    if locale == ClientLocale::En {
        return Ok(());
    }

    // Known canonical English stat texts that MUST be localized on every non-English Trade2 host.
    const ENGLISH_CANONICAL_STATS: &[(&str, &str)] = &[
        ("explicit.stat_3299347043", "+# to maximum life"),
        ("explicit.stat_1050105434", "+# to maximum mana"),
        ("explicit.stat_3372524247", "+#% to fire resistance"),
        ("explicit.stat_4220027924", "+#% to cold resistance"),
        ("explicit.stat_1671376347", "+#% to lightning resistance"),
        ("explicit.stat_2901986750", "+#% to all elemental resistances"),
        ("explicit.stat_2250533757", "#% increased movement speed"),
        ("explicit.stat_3695891184", "+# to level of all skill gems"),
        ("explicit.stat_1379411836", "+# to all attributes"),
    ];

    let mut checked_canonical = 0usize;
    let mut english_canonical_hits = 0usize;
    let mut english_phrase_hits = 0usize;
    let mut non_latin_hits = 0usize;
    let mut total_entries = 0usize;

    for grp in &stats.result {
        for e in &grp.entries {
            total_entries += 1;
            let trimmed = e.text.trim();
            let low = trimmed.to_ascii_lowercase();
            if text_has_expected_non_latin_script(locale, trimmed) {
                non_latin_hits += 1;
            }
            if let Some((_, en_text)) = ENGLISH_CANONICAL_STATS
                .iter()
                .find(|(id, _)| *id == e.id.trim())
            {
                checked_canonical += 1;
                if low == *en_text {
                    english_canonical_hits += 1;
                }
            }
            if low.contains("increased movement speed")
                || low.contains("to maximum life")
                || low.contains("to fire resistance")
                || low.contains("to all elemental resistances")
                || low.contains("increased armour")
                || low.contains("increased evasion rating")
                || low.contains("increased item rarity")
            {
                english_phrase_hits += 1;
            }
        }
    }

    if total_entries == 0 {
        return Err(AppError::Network(format!(
            "Trade2 static stats feed for '{}' contained zero entries.",
            locale.as_str()
        )));
    }
    if matches!(
        locale,
        ClientLocale::Ja
            | ClientLocale::Ko
            | ClientLocale::Ru
            | ClientLocale::Th
            | ClientLocale::ZhTw
            | ClientLocale::ZhCn
    ) && non_latin_hits == 0
    {
        return Err(AppError::Network(format!(
            "Trade2 static stats feed for '{}' lacked expected localized script text.",
            locale.as_str()
        )));
    }
    if (checked_canonical > 0 && english_canonical_hits * 2 >= checked_canonical)
        || (english_phrase_hits >= 2 && english_phrase_hits * 4 >= total_entries.min(20))
    {
        return Err(AppError::Network(format!(
            "Trade2 static stats feed for '{}' appears to be English instead of localized.",
            locale.as_str()
        )));
    }
    Ok(())
}

/// Validates independent locale evidence across `items` so an English `items.json` cannot poison
/// a non-English locale cache even if `filters.json` has a matching localized sentinel.
fn validate_items_locale_evidence(locale: ClientLocale, items_json: &str) -> AppResult<()> {
    if locale == ClientLocale::En {
        return Ok(());
    }
    let parsed: TradeItemsResponse = serde_json::from_str(items_json)
        .map_err(|e| AppError::Network(format!("Invalid trade2/data/items JSON: {e}")))?;

    const ENGLISH_GROUP_LABELS: &[&str] = &[
        "accessories",
        "armour",
        "weapons",
        "flasks",
        "jewels",
        "maps",
        "gems",
        "currency",
    ];
    const ENGLISH_CANONICAL_BASES: &[&str] = &[
        "heavy belt",
        "breach ring",
        "gold ring",
        "stellar amulet",
        "waystone (tier 15)",
        "waystone (tier 1)",
        "divine orb",
        "exalted orb",
        "diamond",
    ];

    let mut english_group_hits = 0usize;
    let mut non_empty_groups = 0usize;
    let mut english_base_hits = 0usize;
    let mut non_latin_hits = 0usize;

    for grp in &parsed.result {
        let lbl = grp.label.trim();
        if !lbl.is_empty() {
            non_empty_groups += 1;
            if ENGLISH_GROUP_LABELS.contains(&lbl.to_ascii_lowercase().as_str()) {
                english_group_hits += 1;
            }
            if text_has_expected_non_latin_script(locale, lbl) {
                non_latin_hits += 1;
            }
        }
        for e in &grp.entries {
            let t = e.base_type.trim();
            if ENGLISH_CANONICAL_BASES.contains(&t.to_ascii_lowercase().as_str()) {
                english_base_hits += 1;
            }
            if text_has_expected_non_latin_script(locale, t)
                || e.name
                    .as_deref()
                    .is_some_and(|n| text_has_expected_non_latin_script(locale, n))
            {
                non_latin_hits += 1;
            }
        }
    }

    if matches!(
        locale,
        ClientLocale::Ja
            | ClientLocale::Ko
            | ClientLocale::Ru
            | ClientLocale::Th
            | ClientLocale::ZhTw
            | ClientLocale::ZhCn
    ) && non_latin_hits == 0
    {
        return Err(AppError::Network(format!(
            "Trade2 static items feed for '{}' lacked expected localized script text.",
            locale.as_str()
        )));
    }
    if (non_empty_groups >= 2 && english_group_hits * 2 >= non_empty_groups)
        || english_base_hits >= 2
    {
        return Err(AppError::Network(format!(
            "Trade2 static items feed for '{}' appears to be English instead of localized.",
            locale.as_str()
        )));
    }
    Ok(())
}

/// Validates a `(stats, items, filters)` JSON triple for a concrete `locale` BEFORE committing
/// to SQLite or replacing the active catalog. Rejects HTML error pages, empty feeds, malformed
/// structures, missing required groups, and wrong-language / English-poisoned responses across
/// ALL THREE feeds independently (`stats`, `items`, `filters`).
#[allow(clippy::too_many_arguments)]
pub fn compile_and_validate_static_triple(
    locale: ClientLocale,
    stats_json: &str,
    items_json: &str,
    filters_json: &str,
    cache_version: String,
    stats_fetched_at: i64,
    items_fetched_at: i64,
    filters_fetched_at: Option<i64>,
) -> AppResult<CompiledTradeStaticData> {
    for (name, body) in [
        ("stats", stats_json),
        ("items", items_json),
        ("filters", filters_json),
    ] {
        if body.trim().is_empty() || looks_like_html_payload(body) {
            return Err(AppError::Network(format!(
                "Trade2 static {name} feed for '{}' returned empty or HTML payload.",
                locale.as_str()
            )));
        }
    }

    let stats_parsed: TradeStatsResponse = serde_json::from_str(stats_json)
        .map_err(|e| AppError::Network(format!("Invalid trade2/data/stats JSON: {e}")))?;
    if stats_parsed.result.is_empty() {
        return Err(AppError::Network(format!(
            "Trade2 static stats feed for '{}' returned zero groups.",
            locale.as_str()
        )));
    }
    validate_stats_locale_evidence(locale, &stats_parsed)?;
    let stat_catalog = build_stat_catalog(&stats_parsed);
    let stat_matcher = StatMatcher::from_response(stats_parsed);
    if stat_matcher.stat_count() == 0 {
        return Err(AppError::Network(format!(
            "Trade2 static stats feed for '{}' contained zero stat entries.",
            locale.as_str()
        )));
    }

    validate_items_locale_evidence(locale, items_json)?;
    let items_index = TradeItemsIndex::from_json(items_json)?;
    if items_index.base_count() == 0 && items_index.unique_count() == 0 {
        return Err(AppError::Network(format!(
            "Trade2 static items feed for '{}' contained zero items.",
            locale.as_str()
        )));
    }

    let filters_schema = parse_trade_filters_schema(filters_json)?;
    if filters_schema.is_empty() {
        return Err(AppError::Network(format!(
            "Trade2 static filters feed for '{}' contained zero filter groups.",
            locale.as_str()
        )));
    }
    let filter_group_ids: HashSet<&str> = filters_schema.iter().map(|g| g.id.as_str()).collect();
    for req_group in ["type_filters", "misc_filters", "trade_filters"] {
        if !filter_group_ids.contains(req_group) {
            return Err(AppError::Network(format!(
                "Trade2 static filters feed for '{}' missing required group '{req_group}'.",
                locale.as_str()
            )));
        }
    }

    // Verify expected localized filter sentinel so English redirects (e.g. kr/tw -> www)
    // can NEVER poison a non-English locale cache.
    if let Some(ref sentinel) = get_locale_profile(locale).sentinel {
        let observed = filters_schema
            .iter()
            .flat_map(|g| g.filters.iter())
            .find(|f| f.id == sentinel.filter_id)
            .map(|f| f.text.trim());
        match observed {
            Some(actual)
                if actual.to_lowercase() == sentinel.expected_text.trim().to_lowercase() => {}
            Some(actual) => {
                return Err(AppError::Network(format!(
                    "Trade2 static feed language mismatch for '{}': expected sentinel '{}' for {}, got '{}'.",
                    locale.as_str(),
                    sentinel.expected_text,
                    sentinel.filter_id,
                    actual
                )));
            }
            None => {
                return Err(AppError::Network(format!(
                    "Trade2 static filters feed for '{}' missing required sentinel '{}'.",
                    locale.as_str(),
                    sentinel.filter_id
                )));
            }
        }
    }

    Ok(CompiledTradeStaticData {
        locale,
        stat_matcher,
        items_index,
        filters_schema,
        stat_catalog,
        cache_version,
        stats_fetched_at,
        items_fetched_at,
        filters_fetched_at,
    })
}

/// Loads `trade2/data/{stats,items,filters}` for English from SQLite cache without network access.
pub fn load_compiled_from_db_only(db: &Database) -> AppResult<Option<CompiledTradeStaticData>> {
    load_compiled_from_db_only_for_locale(db, ClientLocale::En)
}

/// Loads compiled `(stats, items, filters)` for one concrete locale from SQLite cache without
/// hitting the network. Requires ALL THREE versioned namespaced rows with matching revision and
/// identical generation timestamp so mixed stamps, partial triples, or incompatible legacy keys
/// can never leak into active state.
pub fn load_compiled_from_db_only_for_locale(
    db: &Database,
    locale: ClientLocale,
) -> AppResult<Option<CompiledTradeStaticData>> {
    let s_key = static_endpoint_key(locale, "stats");
    let i_key = static_endpoint_key(locale, "items");
    let f_key = static_endpoint_key(locale, "filters");

    let (Some(s), Some(i), Some(f)) = (
        db.get_trade_static_cache(&s_key)?,
        db.get_trade_static_cache(&i_key)?,
        db.get_trade_static_cache(&f_key)?,
    ) else {
        return Ok(None);
    };

    // Reject mixed generations or mismatched cache revisions across the triple.
    if s.league != TRADE_STATIC_CACHE_VERSION
        || i.league != TRADE_STATIC_CACHE_VERSION
        || f.league != TRADE_STATIC_CACHE_VERSION
        || s.fetched_at != i.fetched_at
        || i.fetched_at != f.fetched_at
    {
        warn!(
            "Ignoring mismatched or outdated trade2 static triple for '{}' (versions: {}, {}, {}; stamps: {}, {}, {})",
            locale.as_str(),
            s.league,
            i.league,
            f.league,
            s.fetched_at,
            i.fetched_at,
            f.fetched_at
        );
        return Ok(None);
    }

    match compile_and_validate_static_triple(
        locale,
        &s.payload_json,
        &i.payload_json,
        &f.payload_json,
        s.league,
        s.fetched_at,
        i.fetched_at,
        Some(f.fetched_at),
    ) {
        Ok(compiled) => Ok(Some(compiled)),
        Err(err) => {
            warn!(
                "Ignoring invalid cached trade2 static triple for '{}': {err}",
                locale.as_str()
            );
            Ok(None)
        }
    }
}

/// Ensures English `trade2/data/{stats,items,filters}` are fresh in SQLite (24h TTL).
pub async fn sync_and_compile_static_data(
    db: &Database,
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    force_refresh: bool,
) -> AppResult<CompiledTradeStaticData> {
    sync_and_compile_static_data_for_locale(db, ggg_client, limiter, ClientLocale::En, force_refresh)
        .await
}

/// Ensures `trade2/data/{stats,items,filters}` for a concrete `locale` are fresh in SQLite
/// (24h TTL) via `GggHttpClient` (`scope = "trade2:static"`), validating all three feeds before
/// atomically replacing the previous generation and falling back ONLY to a same-locale cache.
pub async fn sync_and_compile_static_data_for_locale(
    db: &Database,
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    locale: ClientLocale,
    force_refresh: bool,
) -> AppResult<CompiledTradeStaticData> {
    let now = unix_timestamp();
    let mut existing = load_compiled_from_db_only_for_locale(db, locale)?;
    if !force_refresh {
        if let Some(c) = existing.take() {
            if c.is_fresh(now) {
                return Ok(c);
            }
            existing = Some(c);
        }
    }

    let Some(origin) = trade2_static_origin_for_locale(locale) else {
        return Err(AppError::InvalidInput(
            crate::clipboard::unsupported_search_message(locale).unwrap_or_else(|| {
                format!(
                    "No Trade2 static catalog is available for {}.",
                    locale.display_name()
                )
            }),
        ));
    };

    let stats_url = format!("{origin}/api/trade2/data/stats");
    let items_url = format!("{origin}/api/trade2/data/items");
    let filters_url = format!("{origin}/api/trade2/data/filters");

    let fetched_triple = async {
        let stats_resp = ggg_client
            .get_text(limiter, "trade2:static", &stats_url, None)
            .await?;
        let items_resp = ggg_client
            .get_text(limiter, "trade2:static", &items_url, None)
            .await?;
        let filters_resp = ggg_client
            .get_text(limiter, "trade2:static", &filters_url, None)
            .await?;
        let fetched_at = unix_timestamp();
        let compiled = compile_and_validate_static_triple(
            locale,
            &stats_resp.body,
            &items_resp.body,
            &filters_resp.body,
            TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at,
            fetched_at,
            Some(fetched_at),
        )?;
        let stats_rec = TradeStaticCacheRecord {
            endpoint_key: static_endpoint_key(locale, "stats"),
            league: TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at,
            payload_json: stats_resp.body,
        };
        let items_rec = TradeStaticCacheRecord {
            endpoint_key: static_endpoint_key(locale, "items"),
            league: TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at,
            payload_json: items_resp.body,
        };
        let filters_rec = TradeStaticCacheRecord {
            endpoint_key: static_endpoint_key(locale, "filters"),
            league: TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at,
            payload_json: filters_resp.body,
        };
        db.upsert_trade_static_triple(&stats_rec, &items_rec, &filters_rec)?;
        Ok::<CompiledTradeStaticData, AppError>(compiled)
    }
    .await;

    match fetched_triple {
        Ok(compiled) => {
            info!(
                "Loaded PoE 2 trade static data [{}]: {} stats, {} base types, {} uniques, {} filter groups",
                locale.as_str(),
                compiled.stat_matcher.stat_count(),
                compiled.items_index.base_count(),
                compiled.items_index.unique_count(),
                compiled.filters_schema.len()
            );
            Ok(compiled)
        }
        Err(err) => {
            if let Some(stale) = existing {
                warn!(
                    "Failed to refresh trade2 static data for '{}' ({err}); keeping same-locale cached copy.",
                    locale.as_str()
                );
                Ok(stale)
            } else {
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_index_resolves_bases_uniques_and_magic_names() {
        let sample_json = r#"{
            "result": [
                {
                    "id": "weapon",
                    "label": "Weapons",
                    "entries": [
                        { "type": "Soaring Spear" },
                        { "type": "Akoyan Spear" },
                        { "type": "Shrine Sceptre" },
                        { "type": "Shrine Sceptre", "name": "Sacred Flame", "flags": { "unique": true } }
                    ]
                },
                {
                    "id": "flask",
                    "label": "Flasks",
                    "entries": [
                        { "type": "Dousing Charm" },
                        { "type": "Golden Charm" },
                        { "type": "Ultimate Life Flask" }
                    ]
                },
                {
                    "id": "jewel",
                    "label": "Jewels",
                    "entries": [
                        { "type": "Emerald" },
                        { "type": "Time-Lost Emerald" },
                        { "type": "Diamond", "name": "Controlled Metamorphosis", "flags": { "unique": true } }
                    ]
                }
            ]
        }"#;

        let idx = TradeItemsIndex::from_json(sample_json).expect("parse items index");
        assert_eq!(idx.base_count(), 8);
        assert_eq!(idx.unique_count(), 2);
        assert_eq!(idx.catalog_items().len(), 10);

        let spear = idx.resolve_base("Soaring Spear").expect("resolve spear");
        assert_eq!(spear.trade_category, "weapon.spear");
        assert_eq!(spear.item_class, "Spears");

        let charm = idx
            .extract_magic_base("Experimenter's Dousing Charm of the Perpetual")
            .expect("extract magic charm");
        assert_eq!(charm.base_type, "Dousing Charm");
        assert_eq!(charm.trade_category, "flask.charm");

        let tl = idx
            .extract_magic_base("Sanguine Time-Lost Emerald of Potency")
            .expect("extract time-lost emerald");
        assert_eq!(tl.base_type, "Time-Lost Emerald");

        let sf = idx
            .resolve_unique("Sacred Flame", "Shrine Sceptre")
            .expect("resolve sacred flame");
        assert_eq!(sf.0, "Sacred Flame");
        assert_eq!(sf.1, "Shrine Sceptre");
        assert_eq!(sf.2, "weapon.sceptre");
    }

    #[test]
    fn parses_live_poe2_trade_filters_schema() {
        let sample = r#"{
            "result": [
                {
                    "id": "status_filters",
                    "title": "",
                    "filters": [
                        {
                            "id": "status",
                            "text": "",
                            "option": {
                                "options": [
                                    { "id": "available", "text": "Instant Buyout and In Person" },
                                    { "id": "securable", "text": "Instant Buyout" }
                                ]
                            }
                        }
                    ]
                },
                {
                    "id": "equipment_filters",
                    "title": "Equipment Filters",
                    "filters": [
                        { "id": "ward", "text": "Runic Ward", "minMax": true },
                        { "id": "spirit", "text": "Spirit", "minMax": true },
                        { "id": "rune_sockets", "text": "Augmentable Sockets", "minMax": true }
                    ]
                },
                {
                    "id": "trade_filters",
                    "title": "Trade Filters",
                    "filters": [
                        { "id": "account", "text": "Seller Account", "fullSpan": true, "input": { "placeholder": "Enter account name..." } },
                        {
                            "id": "price",
                            "text": "Buyout Price",
                            "minMax": true,
                            "fullSpan": true,
                            "option": {
                                "options": [
                                    { "id": null, "text": "Exalted Orb Equivalent" },
                                    { "id": "divine", "text": "Divine Orb" }
                                ]
                            }
                        }
                    ]
                }
            ]
        }"#;

        let groups = parse_trade_filters_schema(sample).expect("parse filters schema");
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[1].id, "equipment_filters");
        assert_eq!(groups[1].filters[0].id, "ward");
        assert!(groups[1].filters[0].min_max);
        assert_eq!(
            groups[2].filters[0].input_placeholder.as_deref(),
            Some("Enter account name...")
        );
        assert_eq!(groups[2].filters[1].options[0].id, None);
        assert_eq!(
            groups[2].filters[1].options[1].id.as_deref(),
            Some("divine")
        );
    }

    #[test]
    fn uniques_for_base_type_handles_zero_one_and_multi_candidate_bases() {
        let sample_json = r#"{
            "result": [
                {
                    "id": "weapon",
                    "label": "Weapons",
                    "entries": [
                        { "type": "Shrine Sceptre" },
                        { "type": "Shrine Sceptre", "name": "Sacred Flame", "flags": { "unique": true } }
                    ]
                },
                {
                    "id": "jewel",
                    "label": "Jewels",
                    "entries": [
                        { "type": "Diamond" },
                        { "type": "Diamond", "name": "The Adorned", "flags": { "unique": true } },
                        { "type": "Diamond", "name": "From Nothing", "flags": { "unique": true } },
                        { "type": "Diamond", "name": "Controlled Metamorphosis", "flags": { "unique": true } },
                        { "type": "Diamond", "name": "From Nothing", "flags": { "unique": true } },
                        { "type": "Diamond", "name": "Prism of Belief", "flags": { "unique": true } }
                    ]
                }
            ]
        }"#;

        let idx = TradeItemsIndex::from_json(sample_json).expect("parse items index");

        // 0 candidates
        assert!(idx.uniques_for_base_type("Unknown Base").is_empty());
        assert!(idx.uniques_for_base_type("").is_empty());

        // 1 candidate (case-insensitive)
        let single = idx.uniques_for_base_type("shrine sceptre");
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].name, "Sacred Flame");
        assert_eq!(single[0].base_type, "Shrine Sceptre");
        assert_eq!(single[0].trade_category, "weapon.sceptre");

        // Multi-candidate base (deduplicated + sorted alphabetically)
        let diamonds = idx.uniques_for_base_type("Diamond");
        let names: Vec<&str> = diamonds.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Controlled Metamorphosis",
                "From Nothing",
                "Prism of Belief",
                "The Adorned"
            ]
        );
    }
}
