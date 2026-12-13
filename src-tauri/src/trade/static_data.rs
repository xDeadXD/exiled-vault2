use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{info, warn};

use crate::clipboard::{
    infer_trade_category, item_class_from_trade_category, ItemBaseResolver, ResolvedBaseInfo,
};
use crate::db::{unix_timestamp, Database, TradeStaticCacheRecord};
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::trade::stat_matcher::{StatMatcher, TradeStatsResponse};

/// 24-hour SQLite cache TTL for `trade2/data/stats`, `trade2/data/items`, and `trade2/data/filters`.
pub const TRADE_STATIC_TTL_SECS: i64 = 24 * 60 * 60;

/// Version stamp persisted in `trade_static_cache.league` so upgrading ExileVault II
/// automatically refreshes stale pre-update GGG Trade2 static definitions.
pub const TRADE_STATIC_CACHE_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

const TRADE2_STATS_URL: &str = "https://www.pathofexile.com/api/trade2/data/stats";
const TRADE2_ITEMS_URL: &str = "https://www.pathofexile.com/api/trade2/data/items";
const TRADE2_FILTERS_URL: &str = "https://www.pathofexile.com/api/trade2/data/filters";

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeCatalogItem {
    pub base_type: String,
    pub name: Option<String>,
    pub trade_category: String,
    pub group_label: String,
    pub is_unique: bool,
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
    pub icon_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_exalt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_divine: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct TradeItemsIndex {
    base_by_lower: HashMap<String, ResolvedBaseInfo>,
    /// `(lower_name, lower_base)` -> canonical `(name, base_type, trade_category)`
    uniques_by_pair: HashMap<(String, String), (String, String, String)>,
    uniques_by_name: HashMap<String, (String, String, String)>,
    /// `lower_base_type` -> deduplicated `(name, base_type, trade_category)` sorted alphabetically by `name`.
    uniques_by_base: HashMap<String, Vec<(String, String, String)>>,
    /// Sorted by base_type length descending for accurate Magic item base extraction.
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
        let mut uniques_by_pair: HashMap<(String, String), (String, String, String)> =
            HashMap::new();
        let mut uniques_by_name: HashMap<String, (String, String, String)> = HashMap::new();
        let mut uniques_by_base: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
        let mut catalog_items: Vec<TradeCatalogItem> = Vec::new();
        let mut seen_catalog_keys: std::collections::HashSet<(bool, String, String)> =
            std::collections::HashSet::new();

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
                let base_lower = base.to_ascii_lowercase();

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
                        let pair_key = (u_name.to_ascii_lowercase(), base_lower.clone());
                        let canon = (u_name.to_string(), base.to_string(), trade_cat.clone());
                        let is_new_pair = !uniques_by_pair.contains_key(&pair_key);
                        uniques_by_pair
                            .entry(pair_key.clone())
                            .or_insert_with(|| canon.clone());
                        uniques_by_name
                            .entry(u_name.to_ascii_lowercase())
                            .or_insert_with(|| canon.clone());
                        if is_new_pair {
                            uniques_by_base
                                .entry(base_lower.clone())
                                .or_default()
                                .push(canon);
                        }

                        if seen_catalog_keys.insert((true, pair_key.0, pair_key.1)) {
                            catalog_items.push(TradeCatalogItem {
                                base_type: base.to_string(),
                                name: Some(u_name.to_string()),
                                trade_category: trade_cat.clone(),
                                group_label: group_label.clone(),
                                is_unique: true,
                            });
                        }
                    }
                } else {
                    if seen_catalog_keys.insert((false, String::new(), base_lower.clone())) {
                        catalog_items.push(TradeCatalogItem {
                            base_type: base.to_string(),
                            name: None,
                            trade_category: trade_cat.clone(),
                            group_label: group_label.clone(),
                            is_unique: false,
                        });
                    }
                    base_by_lower.entry(base_lower).or_insert(resolved);
                }
            }
        }

        for list in uniques_by_base.values_mut() {
            list.sort_by(|a, b| {
                a.0.to_ascii_lowercase()
                    .cmp(&b.0.to_ascii_lowercase())
                    .then_with(|| a.0.cmp(&b.0))
            });
        }

        let mut bases_desc_len: Vec<(String, ResolvedBaseInfo)> = base_by_lower
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        bases_desc_len.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));

        Self {
            base_by_lower,
            uniques_by_pair,
            uniques_by_name,
            uniques_by_base,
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
    pub fn resolve_unique(&self, name: &str, base_type: &str) -> Option<(String, String, String)> {
        let n = name.trim().to_ascii_lowercase();
        let b = base_type.trim().to_ascii_lowercase();
        self.uniques_by_pair
            .get(&(n.clone(), b))
            .or_else(|| self.uniques_by_name.get(&n))
            .cloned()
    }

    /// Returns all known PoE 2 Unique items sharing `base_type`, sorted alphabetically by `name`.
    pub fn uniques_for_base_type(&self, base_type: &str) -> Vec<UnidentifiedUniqueCandidate> {
        let key = base_type.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Vec::new();
        }
        self.uniques_by_base
            .get(&key)
            .map(|entries| {
                entries
                    .iter()
                    .map(|(name, base, trade_cat)| UnidentifiedUniqueCandidate {
                        name: name.clone(),
                        base_type: base.clone(),
                        trade_category: trade_cat.clone(),
                        icon_url: String::new(),
                        price_exalt: None,
                        price_divine: None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl ItemBaseResolver for TradeItemsIndex {
    fn resolve_base(&self, base_type: &str) -> Option<ResolvedBaseInfo> {
        let key = base_type.trim().to_ascii_lowercase();
        if let Some(hit) = self.base_by_lower.get(&key) {
            return Some(hit.clone());
        }
        None
    }

    fn extract_magic_base(&self, full_name: &str) -> Option<ResolvedBaseInfo> {
        let lower = full_name.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        if let Some(exact) = self.base_by_lower.get(&lower) {
            return Some(exact.clone());
        }
        // Find the longest known base type that appears on word boundaries inside the Magic name.
        for (base_lower, info) in &self.bases_desc_len {
            if base_lower.len() < 3 {
                continue;
            }
            if let Some(pos) = lower.find(base_lower.as_str()) {
                let left_ok = pos == 0 || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
                let end = pos + base_lower.len();
                let right_ok = end == lower.len() || !lower.as_bytes()[end].is_ascii_alphanumeric();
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
    let mut out = Vec::new();
    for group in &resp.result {
        let g = group.id.trim().to_ascii_lowercase();
        for entry in &group.entries {
            let text = entry.text.replace("\r\n", "\n").replace('\r', "\n");
            let trimmed = text.trim();
            if entry.id.trim().is_empty() || trimmed.is_empty() {
                continue;
            }
            out.push(TradeCatalogStat {
                id: entry.id.clone(),
                text: trimmed.to_string(),
                group: g.clone(),
            });
        }
    }
    out
}

/// Compiled in-memory PoE 2 static trade index loaded from SQLite (24h TTL) or synced live.
pub struct CompiledTradeStaticData {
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

/// Loads `trade2/data/stats`, `trade2/data/items`, and (if cached) `trade2/data/filters` directly
/// from SQLite cache without hitting the network.
pub fn load_compiled_from_db_only(db: &Database) -> AppResult<Option<CompiledTradeStaticData>> {
    let stats_rec = db.get_trade_static_cache("stats")?;
    let items_rec = db.get_trade_static_cache("items")?;
    let (Some(s), Some(i)) = (stats_rec, items_rec) else {
        return Ok(None);
    };
    let stats_parsed: TradeStatsResponse = serde_json::from_str(&s.payload_json)
        .map_err(|e| AppError::Network(format!("Invalid cached trade2/data/stats JSON: {e}")))?;
    let stat_catalog = build_stat_catalog(&stats_parsed);
    let stat_matcher = StatMatcher::from_response(stats_parsed);
    let items_index = TradeItemsIndex::from_json(&i.payload_json)?;

    let (filters_schema, filters_fetched_at) = match db.get_trade_static_cache("filters")? {
        Some(f) => match parse_trade_filters_schema(&f.payload_json) {
            Ok(parsed) => (parsed, Some(f.fetched_at)),
            Err(err) => {
                warn!("Ignoring malformed cached trade2/data/filters JSON: {err}");
                (Vec::new(), None)
            }
        },
        None => (Vec::new(), None),
    };

    let cache_version = if s.league == i.league {
        s.league.clone()
    } else {
        String::new()
    };

    Ok(Some(CompiledTradeStaticData {
        stat_matcher,
        items_index,
        filters_schema,
        stat_catalog,
        cache_version,
        stats_fetched_at: s.fetched_at,
        items_fetched_at: i.fetched_at,
        filters_fetched_at,
    }))
}

/// Ensures `trade2/data/stats`, `trade2/data/items`, and `trade2/data/filters` are fresh in SQLite
/// (24h TTL) via `GggHttpClient` (`scope = "trade2:static"`), falling back gracefully to stale
/// SQLite cache on error.
pub async fn sync_and_compile_static_data(
    db: &Database,
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    force_refresh: bool,
) -> AppResult<CompiledTradeStaticData> {
    let now = unix_timestamp();
    let stats_rec = fetch_or_load_endpoint(
        db,
        ggg_client,
        limiter,
        "stats",
        TRADE2_STATS_URL,
        now,
        force_refresh,
    )
    .await?;

    let items_rec = fetch_or_load_endpoint(
        db,
        ggg_client,
        limiter,
        "items",
        TRADE2_ITEMS_URL,
        now,
        force_refresh,
    )
    .await?;

    let filters_rec = fetch_or_load_endpoint(
        db,
        ggg_client,
        limiter,
        "filters",
        TRADE2_FILTERS_URL,
        now,
        force_refresh,
    )
    .await?;

    let stats_parsed: TradeStatsResponse = serde_json::from_str(&stats_rec.payload_json)
        .map_err(|e| AppError::Network(format!("Invalid trade2/data/stats JSON: {e}")))?;
    let stat_catalog = build_stat_catalog(&stats_parsed);
    let stat_matcher = StatMatcher::from_response(stats_parsed);
    let items_index = TradeItemsIndex::from_json(&items_rec.payload_json)?;
    let filters_schema = parse_trade_filters_schema(&filters_rec.payload_json)?;

    info!(
        "Loaded PoE 2 trade static data: {} stats, {} base types, {} uniques, {} filter groups",
        stat_matcher.stat_count(),
        items_index.base_count(),
        items_index.unique_count(),
        filters_schema.len()
    );

    let cache_version = if stats_rec.league == TRADE_STATIC_CACHE_VERSION
        && items_rec.league == TRADE_STATIC_CACHE_VERSION
        && filters_rec.league == TRADE_STATIC_CACHE_VERSION
    {
        TRADE_STATIC_CACHE_VERSION.to_string()
    } else {
        stats_rec.league.clone()
    };

    Ok(CompiledTradeStaticData {
        stat_matcher,
        items_index,
        filters_schema,
        stat_catalog,
        cache_version,
        stats_fetched_at: stats_rec.fetched_at,
        items_fetched_at: items_rec.fetched_at,
        filters_fetched_at: Some(filters_rec.fetched_at),
    })
}

async fn fetch_or_load_endpoint(
    db: &Database,
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    key: &str,
    url: &str,
    now: i64,
    force_refresh: bool,
) -> AppResult<TradeStaticCacheRecord> {
    let cached = db.get_trade_static_cache(key)?;
    if !force_refresh {
        if let Some(ref rec) = cached {
            if rec.league == TRADE_STATIC_CACHE_VERSION
                && now.saturating_sub(rec.fetched_at) < TRADE_STATIC_TTL_SECS
                && !rec.payload_json.trim().is_empty()
            {
                return Ok(rec.clone());
            }
        }
    }

    match ggg_client
        .get_text(limiter, "trade2:static", url, None)
        .await
    {
        Ok(resp) => {
            let _: serde_json::Value = serde_json::from_str(&resp.body).map_err(|e| {
                AppError::Network(format!("GGG trade2/data/{key} returned invalid JSON: {e}"))
            })?;
            let rec = TradeStaticCacheRecord {
                endpoint_key: key.to_string(),
                league: TRADE_STATIC_CACHE_VERSION.to_string(),
                fetched_at: unix_timestamp(),
                payload_json: resp.body,
            };
            db.upsert_trade_static_cache(&rec)?;
            Ok(rec)
        }
        Err(err) => {
            if let Some(stale) = cached {
                warn!(
                    "Failed to refresh trade2/data/{key} ({err}); falling back to cached copy."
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
