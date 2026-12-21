use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::clipboard::locales::{
    get_locale_profile, global_trade2_search_origin_for_locale, unsupported_search_message,
    ClientLocale,
};
use crate::clipboard::parser::extract_numbers_locale;
use crate::clipboard::relax_filter_min;
use crate::economy::types::CurrencyRates;
use crate::error::{AppError, AppResult};
use crate::merchant::client::{extract_indexed_str_array, extract_str_array};
use crate::net::ggg_client::{is_www_session_origin, GggHttpClient};
use crate::net::rate_limiter::GggRateLimiter;
use crate::trade::search::{
    build_safe_trade2_url_for_origin, compute_price_stats, encode_path_segment,
    parse_trade2_listing_row, PriceCheckStats, TradeListingRow,
};
use crate::trade::stat_matcher::{is_headhunter_stealing_enchant_id, StatMatcher};

/// Versioned local persistence envelope stored inside v11 `saved_queries.query_json` so
/// source locale, market, realm, league, origin, and catalog generation survive save/restart
/// cleanly without changing SQLite schema or ever being transmitted to GGG.
pub const LOCAL_QUERY_ENVELOPE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalQueryOriginMeta {
    #[serde(default)]
    pub source_locale: ClientLocale,
    #[serde(default = "default_market")]
    pub market: String,
    #[serde(default = "default_realm")]
    pub realm: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub league: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(default)]
    pub catalog_generation: u64,
    #[serde(default)]
    pub legacy_unscoped: bool,
}

fn default_market() -> String {
    "global".to_string()
}

fn default_realm() -> String {
    "poe2".to_string()
}

impl Default for LocalQueryOriginMeta {
    fn default() -> Self {
        Self {
            source_locale: ClientLocale::En,
            market: default_market(),
            realm: default_realm(),
            league: None,
            origin: Some("https://www.pathofexile.com".to_string()),
            catalog_generation: 0,
            legacy_unscoped: false,
        }
    }
}

/// Wraps a `ComplexQueryDocument` + origin metadata in the versioned local persistence envelope
/// (strictly for SQLite/localStorage — NEVER sent to GGG).
pub fn wrap_local_query_envelope(
    doc: &ComplexQueryDocument,
    meta: &LocalQueryOriginMeta,
) -> AppResult<String> {
    let payload = doc.to_trade2_payload();
    let origin = meta.origin.clone().or_else(|| {
        global_trade2_search_origin_for_locale(meta.source_locale).map(str::to_string)
    });
    let envelope = json!({
        "__exilevaultEnvelope": LOCAL_QUERY_ENVELOPE_VERSION,
        "sourceLocale": meta.source_locale.as_str(),
        "market": meta.market,
        "realm": meta.realm,
        "league": meta.league,
        "origin": origin,
        "catalogGeneration": meta.catalog_generation,
        "payload": payload,
    });
    Ok(serde_json::to_string(&envelope)?)
}

/// Unwraps either a versioned local persistence envelope or a legacy plain PoE 2 Trade JSON string,
/// returning both the canonical `ComplexQueryDocument` and its origin metadata.
pub fn unwrap_local_query_envelope(raw: &str) -> AppResult<(ComplexQueryDocument, LocalQueryOriginMeta)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "Trade JSON payload is empty.".to_string(),
        ));
    }
    let root: Value = serde_json::from_str(trimmed)
        .map_err(|e| AppError::InvalidInput(format!("Invalid JSON syntax: {e}")))?;
    if let Some(obj) = root.as_object() {
        if obj.get("__exilevaultEnvelope").and_then(Value::as_u64).is_some() {
            let payload_val = obj.get("payload").ok_or_else(|| {
                AppError::InvalidInput("Saved query envelope is missing payload.".to_string())
            })?;
            let payload_str = serde_json::to_string(payload_val)?;
            let doc = ComplexQueryDocument::from_trade2_json_inner(&payload_str)?;
            let source_locale = obj
                .get("sourceLocale")
                .and_then(Value::as_str)
                .and_then(ClientLocale::from_code)
                .unwrap_or(ClientLocale::En);
            let market = obj
                .get("market")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| get_locale_profile(source_locale).market.as_str().to_string());
            let realm = obj
                .get("realm")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(default_realm);
            let league = obj
                .get("league")
                .and_then(Value::as_str)
                .map(str::to_string);
            let origin = obj
                .get("origin")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    global_trade2_search_origin_for_locale(source_locale).map(str::to_string)
                });
            let catalog_generation = obj
                .get("catalogGeneration")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            return Ok((
                doc,
                LocalQueryOriginMeta {
                    source_locale,
                    market,
                    realm,
                    league,
                    origin,
                    catalog_generation,
                    legacy_unscoped: false,
                },
            ));
        }
    }
    let doc = ComplexQueryDocument::from_trade2_json_inner(trimmed)?;
    Ok((
        doc,
        LocalQueryOriginMeta {
            legacy_unscoped: true,
            ..LocalQueryOriginMeta::default()
        },
    ))
}

/// Validates a `ComplexQueryDocument` before sending to GGG:
/// - Rejects non-finite or reversed numeric bounds (`min > max`).
/// - Rejects unsupported opaque `option` types (arrays/objects).
/// - Rejects presence-only / text-capture stats placed inside enabled `weight`/`weight2` groups.
pub fn validate_complex_query_document(
    doc: &ComplexQueryDocument,
    matcher: Option<&StatMatcher>,
) -> AppResult<()> {
    for (g_idx, g) in doc.stats.iter().enumerate() {
        if g.disabled {
            continue;
        }
        if let (Some(lo), Some(hi)) = (g.min, g.max) {
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return Err(AppError::InvalidInput(format!(
                    "Invalid range on stat group #{}: min cannot exceed max.",
                    g_idx + 1
                )));
            }
        }
        let is_weight = matches!(g.group_type.as_str(), "weight" | "weight2");
        for row in &g.filters {
            if row.disabled {
                continue;
            }
            let sid = row.id.trim();
            if sid.is_empty() {
                continue;
            }
            if let Some(lo) = row.min {
                if !lo.is_finite() {
                    return Err(AppError::InvalidInput(
                        "Invalid modifier minimum bound.".to_string(),
                    ));
                }
            }
            if let Some(hi) = row.max {
                if !hi.is_finite() {
                    return Err(AppError::InvalidInput(
                        "Invalid modifier maximum bound.".to_string(),
                    ));
                }
            }
            if let (Some(lo), Some(hi)) = (row.min, row.max) {
                if lo > hi {
                    return Err(AppError::InvalidInput(format!(
                        "Invalid modifier range: min ({lo}) cannot exceed max ({hi})."
                    )));
                }
            }
            if let Some(ref opt) = row.option {
                if !opt.is_null() && !(opt.is_string() || opt.is_number()) {
                    return Err(AppError::InvalidInput(
                        "Unsupported opaque option value in query; remove or edit it before searching."
                            .to_string(),
                    ));
                }
            }
            if is_weight
                && (is_headhunter_stealing_enchant_id(sid)
                    || matcher.is_some_and(|m| {
                        !m.is_stat_supported_for_local_weighted_score(sid)
                            && !sid.starts_with("pseudo.")
                    }))
            {
                return Err(AppError::InvalidInput(
                    "Presence-only or non-scalar modifiers cannot be used in a Weighted Sum group."
                        .to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Maximum listings fetched for a Complex Query execution (3 chunks × 10 = polite to GGG limits).
const MAX_COMPLEX_QUERY_LISTINGS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComplexFilterValue {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
}

impl ComplexFilterValue {
    pub fn is_empty(&self) -> bool {
        self.min.is_none()
            && self.max.is_none()
            && self
                .option
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
            && self
                .input
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComplexFilterGroup {
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub filters: BTreeMap<String, ComplexFilterValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComplexStatFilterRow {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<Value>,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComplexStatGroup {
    /// `"and"` | `"not"` | `"if"` | `"count"` | `"weight"` | `"weight2"`
    #[serde(rename = "type")]
    pub group_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub filters: Vec<ComplexStatFilterRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComplexQueryDocument {
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term: Option<String>,
    #[serde(default)]
    pub filters: BTreeMap<String, ComplexFilterGroup>,
    #[serde(default)]
    pub stats: Vec<ComplexStatGroup>,
    #[serde(default = "default_sort")]
    pub sort: BTreeMap<String, String>,
    /// Preserves any exotic/future top-level `query.*` fields losslessly across raw JSON roundtrips.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_query_fields: BTreeMap<String, Value>,
}

fn default_status() -> String {
    "available".to_string()
}

fn default_sort() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    map.insert("price".to_string(), "asc".to_string());
    map
}

impl Default for ComplexQueryDocument {
    fn default() -> Self {
        Self {
            status: default_status(),
            name: None,
            type_name: None,
            term: None,
            filters: BTreeMap::new(),
            stats: vec![ComplexStatGroup {
                group_type: "and".to_string(),
                min: None,
                max: None,
                disabled: false,
                filters: Vec::new(),
            }],
            sort: default_sort(),
            extra_query_fields: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoRelaxChange {
    pub path: String,
    pub label: String,
    pub before: f64,
    pub after: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoRelaxResult {
    pub relax_pct: f64,
    pub relaxed_query: ComplexQueryDocument,
    pub changes: Vec<AutoRelaxChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplexQuerySearchRequest {
    pub league: String,
    pub query: ComplexQueryDocument,
    #[serde(default)]
    pub saved_query_id: Option<i64>,
    #[serde(default)]
    pub source_locale: ClientLocale,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplexQuerySearchResponse {
    pub league: String,
    pub query_id: String,
    pub trade_url: String,
    pub total_matches: usize,
    pub fetched_count: usize,
    pub stats: PriceCheckStats,
    pub listings: Vec<TradeListingRow>,
    pub query_json: String,
    pub has_weighted_groups: bool,
    pub requires_auth_hint: bool,
    pub warning: Option<String>,
    #[serde(default)]
    pub source_locale: ClientLocale,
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

impl ComplexQueryDocument {
    /// Returns `true` if the document contains at least one active weighted sum group with stats.
    pub fn has_active_weight_group(&self) -> bool {
        self.stats.iter().any(|g| {
            !g.disabled
                && matches!(g.group_type.as_str(), "weight" | "weight2")
                && g.filters
                    .iter()
                    .any(|f| !f.disabled && !f.id.trim().is_empty())
        })
    }

    /// Serializes this document to an official PoE 2 `POST /api/trade2/search/poe2/{league}` JSON payload.
    pub fn to_trade2_payload(&self) -> Value {
        let mut query = Map::new();

        // Preserve any extra exotic fields first so canonical fields win cleanly.
        for (k, v) in &self.extra_query_fields {
            if !matches!(
                k.as_str(),
                "status" | "name" | "type" | "term" | "filters" | "stats"
            ) {
                query.insert(k.clone(), v.clone());
            }
        }

        let status_opt = match self.status.trim() {
            "securable" => "securable",
            "onlineleague" => "onlineleague",
            "online" => "online",
            "any" => "any",
            _ => "available",
        };
        query.insert("status".to_string(), json!({ "option": status_opt }));

        if let Some(n) = self.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            query.insert("name".to_string(), json!(n));
        }
        if let Some(t) = self
            .type_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            query.insert("type".to_string(), json!(t));
        }
        if let Some(term) = self.term.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            query.insert("term".to_string(), json!(term));
        }

        // Structured filter groups (`type_filters`, `equipment_filters`, `req_filters`, `map_filters`, `misc_filters`, `trade_filters`, ...)
        let mut filters_map = Map::new();
        for (group_id, grp) in &self.filters {
            if group_id == "status_filters" {
                continue;
            }
            let mut inner = Map::new();
            for (field_id, fv) in &grp.filters {
                if fv.is_empty() {
                    continue;
                }
                let mut f_obj = Map::new();
                if let Some(min) = fv.min.filter(|v| v.is_finite()) {
                    f_obj.insert("min".to_string(), number_json(min));
                }
                if let Some(max) = fv.max.filter(|v| v.is_finite()) {
                    f_obj.insert("max".to_string(), number_json(max));
                }
                if let Some(opt) = fv
                    .option
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    f_obj.insert("option".to_string(), json!(opt));
                }
                if let Some(inp) = fv
                    .input
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    f_obj.insert("input".to_string(), json!(inp));
                }
                if !f_obj.is_empty() {
                    inner.insert(field_id.clone(), Value::Object(f_obj));
                }
            }
            if !inner.is_empty() {
                filters_map.insert(
                    group_id.clone(),
                    json!({
                        "disabled": grp.disabled,
                        "filters": inner
                    }),
                );
            }
        }
        if !filters_map.is_empty() {
            query.insert("filters".to_string(), Value::Object(filters_map));
        }

        // Stat groups (`and`, `not`, `if`, `count`, `weight`, `weight2`)
        let mut stats_arr: Vec<Value> = Vec::new();
        for g in &self.stats {
            let gtype = normalize_stat_group_type(&g.group_type);
            let mut group_filters: Vec<Value> = Vec::new();
            for row in &g.filters {
                let stat_id = row.id.trim();
                if stat_id.is_empty() {
                    continue;
                }
                let mut val_obj = Map::new();
                if let Some(min) = row.min.filter(|v| v.is_finite()) {
                    val_obj.insert("min".to_string(), number_json(min));
                }
                if let Some(max) = row.max.filter(|v| v.is_finite()) {
                    val_obj.insert("max".to_string(), number_json(max));
                }
                if matches!(gtype, "weight" | "weight2") {
                    let w = row.weight.filter(|v| v.is_finite()).unwrap_or(1.0);
                    val_obj.insert("weight".to_string(), number_json(w));
                }
                if let Some(ref opt) = row.option {
                    if !opt.is_null() {
                        val_obj.insert("option".to_string(), opt.clone());
                    }
                }

                let mut row_obj = Map::new();
                row_obj.insert("id".to_string(), json!(stat_id));
                if !val_obj.is_empty() {
                    row_obj.insert("value".to_string(), Value::Object(val_obj));
                }
                row_obj.insert("disabled".to_string(), json!(row.disabled));
                group_filters.push(Value::Object(row_obj));
            }

            if group_filters.is_empty() && !stats_arr.is_empty() {
                continue;
            }

            let mut grp_obj = Map::new();
            grp_obj.insert("type".to_string(), json!(gtype));
            if matches!(gtype, "count" | "weight" | "weight2") {
                let mut gval = Map::new();
                if let Some(min) = g.min.filter(|v| v.is_finite()) {
                    gval.insert("min".to_string(), number_json(min));
                }
                if let Some(max) = g.max.filter(|v| v.is_finite()) {
                    gval.insert("max".to_string(), number_json(max));
                }
                if !gval.is_empty() {
                    grp_obj.insert("value".to_string(), Value::Object(gval));
                }
            }
            if g.disabled {
                grp_obj.insert("disabled".to_string(), json!(true));
            }
            grp_obj.insert("filters".to_string(), Value::Array(group_filters));
            stats_arr.push(Value::Object(grp_obj));
        }

        if stats_arr.is_empty() {
            stats_arr.push(json!({ "type": "and", "filters": [] }));
        }
        query.insert("stats".to_string(), Value::Array(stats_arr));

        // Sort map (fall back to price asc if empty)
        let mut sort_map = Map::new();
        if self.sort.is_empty() {
            sort_map.insert("price".to_string(), json!("asc"));
        } else {
            for (k, v) in &self.sort {
                let dir = if v.eq_ignore_ascii_case("desc") {
                    "desc"
                } else {
                    "asc"
                };
                sort_map.insert(k.clone(), json!(dir));
            }
        }

        json!({
            "query": Value::Object(query),
            "sort": Value::Object(sort_map)
        })
    }

    /// Parses an official PoE 2 Trade JSON payload (full `{ "query": ..., "sort": ... }`,
    /// bare query object `{ "status": ..., "stats": ... }`, Slice 3 `query_json`, or a versioned
    /// local persistence envelope) into a canonical `ComplexQueryDocument`.
    pub fn from_trade2_json(raw: &str) -> AppResult<Self> {
        let (doc, _) = unwrap_local_query_envelope(raw)?;
        Ok(doc)
    }

    fn from_trade2_json_inner(raw: &str) -> AppResult<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "Trade JSON payload is empty.".to_string(),
            ));
        }
        let root: Value = serde_json::from_str(trimmed).map_err(|e| {
            AppError::InvalidInput(format!("Invalid JSON syntax: {e}"))
        })?;
        let root_obj = root.as_object().ok_or_else(|| {
            AppError::InvalidInput("Trade JSON root must be a JSON object.".to_string())
        })?;

        let (query_obj, sort_val) = if let Some(q) = root_obj.get("query") {
            let qo = q.as_object().ok_or_else(|| {
                AppError::InvalidInput("Field `query` must be a JSON object.".to_string())
            })?;
            (qo, root_obj.get("sort"))
        } else {
            (root_obj, root_obj.get("sort"))
        };

        let status = query_obj
            .get("status")
            .and_then(|s| s.get("option").and_then(Value::as_str).or_else(|| s.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("available")
            .to_string();

        let name = extract_string_or_option(query_obj.get("name"));
        let type_name = extract_string_or_option(query_obj.get("type"));
        let term = extract_string_or_option(query_obj.get("term"));

        let mut filters: BTreeMap<String, ComplexFilterGroup> = BTreeMap::new();
        if let Some(f_obj) = query_obj.get("filters").and_then(Value::as_object) {
            for (group_id, group_val) in f_obj {
                let Some(go) = group_val.as_object() else {
                    continue;
                };
                let disabled = go.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                let mut inner_map = BTreeMap::new();
                if let Some(inner_obj) = go.get("filters").and_then(Value::as_object) {
                    for (field_id, field_val) in inner_obj {
                        let Some(fo) = field_val.as_object() else {
                            continue;
                        };
                        let fv = ComplexFilterValue {
                            min: fo.get("min").and_then(value_as_f64),
                            max: fo.get("max").and_then(value_as_f64),
                            option: fo.get("option").and_then(value_as_option_string),
                            input: fo
                                .get("input")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string),
                        };
                        if !fv.is_empty() {
                            inner_map.insert(field_id.clone(), fv);
                        }
                    }
                }
                if !inner_map.is_empty() {
                    filters.insert(
                        group_id.clone(),
                        ComplexFilterGroup {
                            disabled,
                            filters: inner_map,
                        },
                    );
                }
            }
        }

        let mut stats: Vec<ComplexStatGroup> = Vec::new();
        if let Some(stats_arr) = query_obj.get("stats").and_then(Value::as_array) {
            for gval in stats_arr {
                let Some(go) = gval.as_object() else {
                    continue;
                };
                let gtype = normalize_stat_group_type(
                    go.get("type").and_then(Value::as_str).unwrap_or("and"),
                )
                .to_string();
                let disabled = go.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                let g_min = go
                    .get("value")
                    .and_then(|v| v.get("min"))
                    .and_then(value_as_f64);
                let g_max = go
                    .get("value")
                    .and_then(|v| v.get("max"))
                    .and_then(value_as_f64);

                let mut rows = Vec::new();
                if let Some(f_arr) = go.get("filters").and_then(Value::as_array) {
                    for rv in f_arr {
                        let Some(ro) = rv.as_object() else {
                            continue;
                        };
                        let id = ro
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if id.is_empty() {
                            continue;
                        }
                        let val_obj = ro.get("value").and_then(Value::as_object);
                        rows.push(ComplexStatFilterRow {
                            id,
                            min: val_obj.and_then(|v| v.get("min")).and_then(value_as_f64),
                            max: val_obj.and_then(|v| v.get("max")).and_then(value_as_f64),
                            weight: val_obj
                                .and_then(|v| v.get("weight"))
                                .and_then(value_as_f64),
                            option: val_obj
                                .and_then(|v| v.get("option"))
                                .filter(|v| !v.is_null())
                                .cloned(),
                            disabled: ro
                                .get("disabled")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        });
                    }
                }

                stats.push(ComplexStatGroup {
                    group_type: gtype,
                    min: g_min,
                    max: g_max,
                    disabled,
                    filters: rows,
                });
            }
        }
        if stats.is_empty() {
            stats.push(ComplexStatGroup {
                group_type: "and".to_string(),
                min: None,
                max: None,
                disabled: false,
                filters: Vec::new(),
            });
        }

        let mut sort = BTreeMap::new();
        if let Some(so) = sort_val.and_then(Value::as_object) {
            for (k, v) in so {
                if let Some(dir) = v.as_str() {
                    sort.insert(k.clone(), dir.to_ascii_lowercase());
                }
            }
        }
        if sort.is_empty() {
            sort = default_sort();
        }

        let mut extra_query_fields = BTreeMap::new();
        for (k, v) in query_obj {
            if !matches!(
                k.as_str(),
                "status" | "name" | "type" | "term" | "filters" | "stats" | "sort"
            ) {
                extra_query_fields.insert(k.clone(), v.clone());
            }
        }

        Ok(Self {
            status,
            name,
            type_name,
            term,
            filters,
            stats,
            sort,
            extra_query_fields,
        })
    }
}

/// Pure deterministic Auto-Relax engine.
/// Clones the query and loosens numeric `min` (and optional `max`) constraints by `relax_pct`
/// (`1.0..=50.0`, default `10.0`). Deliberately skips:
/// - `not` exclusion stat groups (lowering an exclusion threshold would exclude *more* items)
/// - `trade_filters` (never silently blows past the user's price budget or gold fee cap)
/// - `req_filters` (never overrides character level/attribute caps)
pub fn auto_relax_query(doc: &ComplexQueryDocument, relax_pct: f64) -> AutoRelaxResult {
    let clamped_pct = relax_pct.clamp(1.0, 50.0);
    let frac = clamped_pct / 100.0;
    let mut relaxed = doc.clone();
    let mut changes: Vec<AutoRelaxChange> = Vec::new();

    // 1. Relax structured numeric filters in equipment/type/map/misc groups
    for (group_id, grp) in &mut relaxed.filters {
        if grp.disabled
            || matches!(
                group_id.as_str(),
                "trade_filters" | "req_filters" | "status_filters"
            )
        {
            continue;
        }
        for (field_id, fv) in &mut grp.filters {
            if let Some(old_min) = fv.min.filter(|v| v.is_finite() && *v > 0.0) {
                let new_min = relax_positive_min(old_min, frac);
                if (new_min - old_min).abs() > f64::EPSILON {
                    fv.min = Some(new_min);
                    changes.push(AutoRelaxChange {
                        path: format!("filters.{group_id}.{field_id}.min"),
                        label: format!("{} (min)", humanize_filter_key(field_id)),
                        before: old_min,
                        after: new_min,
                    });
                }
            }
            if let Some(old_max) = fv.max.filter(|v| v.is_finite() && *v > 0.0) {
                let new_max = relax_filter_max(old_max, frac);
                if (new_max - old_max).abs() > f64::EPSILON {
                    fv.max = Some(new_max);
                    changes.push(AutoRelaxChange {
                        path: format!("filters.{group_id}.{field_id}.max"),
                        label: format!("{} (max)", humanize_filter_key(field_id)),
                        before: old_max,
                        after: new_max,
                    });
                }
            }
        }
    }

    // 2. Relax stat groups (`and`, `if`, `count`, `weight`, `weight2`; NEVER `not`)
    for (g_idx, grp) in relaxed.stats.iter_mut().enumerate() {
        if grp.disabled || grp.group_type.eq_ignore_ascii_case("not") {
            continue;
        }
        let mut inner_relaxed = 0usize;

        for (r_idx, row) in grp.filters.iter_mut().enumerate() {
            if row.disabled || row.id.trim().is_empty() {
                continue;
            }
            if let Some(old_min) = row.min.filter(|v| v.is_finite()) {
                let new_min = relax_stat_min(old_min, frac);
                if (new_min - old_min).abs() > f64::EPSILON {
                    row.min = Some(new_min);
                    inner_relaxed += 1;
                    changes.push(AutoRelaxChange {
                        path: format!("stats.{g_idx}.filters.{r_idx}.min"),
                        label: format!("Group #{} · {} (min)", g_idx + 1, row.id),
                        before: old_min,
                        after: new_min,
                    });
                }
            }
            if let Some(old_max) = row.max.filter(|v| v.is_finite()) {
                let new_max = relax_filter_max(old_max, frac);
                if (new_max - old_max).abs() > f64::EPSILON {
                    row.max = Some(new_max);
                    inner_relaxed += 1;
                    changes.push(AutoRelaxChange {
                        path: format!("stats.{g_idx}.filters.{r_idx}.max"),
                        label: format!("Group #{} · {} (max)", g_idx + 1, row.id),
                        before: old_max,
                        after: new_max,
                    });
                }
            }
        }

        if matches!(grp.group_type.as_str(), "weight" | "weight2") {
            if let Some(old_min) = grp.min.filter(|v| v.is_finite() && *v > 0.0) {
                let new_min = relax_positive_min(old_min, frac);
                if (new_min - old_min).abs() > f64::EPSILON {
                    grp.min = Some(new_min);
                    changes.push(AutoRelaxChange {
                        path: format!("stats.{g_idx}.value.min"),
                        label: format!("Weight Group #{} Min Sum", g_idx + 1),
                        before: old_min,
                        after: new_min,
                    });
                }
            }
        } else if grp.group_type == "count" && inner_relaxed == 0 {
            if let Some(old_min) = grp.min.filter(|v| v.is_finite() && *v > 1.0) {
                let new_min = (old_min - 1.0).max(1.0).floor();
                if (new_min - old_min).abs() > f64::EPSILON {
                    grp.min = Some(new_min);
                    changes.push(AutoRelaxChange {
                        path: format!("stats.{g_idx}.value.min"),
                        label: format!("Count Group #{} Min Match", g_idx + 1),
                        before: old_min,
                        after: new_min,
                    });
                }
            }
        }
    }

    AutoRelaxResult {
        relax_pct: clamped_pct,
        relaxed_query: relaxed,
        changes,
    }
}

/// Computes the exact weighted sum score for a fetched PoE 2 trade listing whenever the query
/// contains at least one enabled `weight` / `weight2` group:
/// 1. Prefers GGG's own `"Sum: X"` line in `item.pseudoMods` if returned (never overwritten).
/// 2. Otherwise deterministically matches `item.extended.hashes` stat IDs against hole-preserving
///    listing mod arrays (`extract_indexed_str_array`) using ID-aware `StatMatcher` extraction.
/// 3. Presence-only, text-capture, pseudo, hole-indexed, or multi-slot non-range weighted terms
///    return `None` (unavailable) instead of scraping prose digits or emitting a partial sum / `0`.
pub fn compute_listing_weighted_score(
    entry: &Value,
    doc: &ComplexQueryDocument,
    matcher: Option<&StatMatcher>,
    decimal_comma: bool,
) -> Option<f64> {
    if !doc.has_active_weight_group() {
        return None;
    }
    let item = entry.get("item")?;

    // 1. Check GGG-returned pseudoMods ("Sum: 142.5" or "[Sum: 142.5]")
    for pmod in extract_str_array(item.get("pseudoMods")) {
        let lower = pmod.to_ascii_lowercase();
        if let Some(pos) = lower.find("sum:") {
            let nums = extract_numbers_locale(&pmod[pos + 4..], decimal_comma);
            if let Some(&val) = nums.first() {
                if val.is_finite() {
                    return Some(round2(val));
                }
            }
        }
    }

    // 2. Collect stat_id -> weight across active weight groups
    let mut weights: HashMap<&str, f64> = HashMap::new();
    for g in &doc.stats {
        if g.disabled || !matches!(g.group_type.as_str(), "weight" | "weight2") {
            continue;
        }
        for row in &g.filters {
            if row.disabled || row.id.trim().is_empty() {
                continue;
            }
            let w = row.weight.filter(|v| v.is_finite()).unwrap_or(1.0);
            *weights.entry(row.id.trim()).or_insert(0.0) += w;
        }
    }
    if weights.is_empty() {
        return None;
    }

    // 3. Reject unsupported requested weighted terms (presence-only, text-capture, pseudo, multi-slot)
    for &stat_id in weights.keys() {
        if is_headhunter_stealing_enchant_id(stat_id) || stat_id.starts_with("pseudo.") {
            return None;
        }
        if let Some(m) = matcher {
            if !m.is_stat_supported_for_local_weighted_score(stat_id) {
                return None;
            }
        }
    }

    let hashes_obj = item
        .get("extended")
        .and_then(|e| e.get("hashes"))
        .and_then(Value::as_object)?;

    let mod_arrays: [(&str, Vec<Option<String>>); 9] = [
        ("explicit", extract_indexed_str_array(item.get("explicitMods"))),
        ("implicit", extract_indexed_str_array(item.get("implicitMods"))),
        ("enchant", extract_indexed_str_array(item.get("enchantMods"))),
        ("rune", extract_indexed_str_array(item.get("runeMods"))),
        ("fractured", extract_indexed_str_array(item.get("fracturedMods"))),
        ("desecrated", extract_indexed_str_array(item.get("desecratedMods"))),
        ("crafted", extract_indexed_str_array(item.get("craftedMods"))),
        ("sanctum", extract_indexed_str_array(item.get("sanctumMods"))),
        ("skill", extract_indexed_str_array(item.get("skillMods"))),
    ];
    let mod_lookup: HashMap<&str, &Vec<Option<String>>> =
        mod_arrays.iter().map(|(k, v)| (*k, v)).collect();

    let mut total_score = 0.0f64;
    let mut matched_any = false;

    for (group_key, hash_entries) in hashes_obj {
        let Some(entries) = hash_entries.as_array() else {
            continue;
        };
        let norm_key = if group_key == "augment" {
            "rune"
        } else {
            group_key.as_str()
        };
        let mods_opt = mod_lookup.get(norm_key);

        for pair in entries {
            let Some(arr) = pair.as_array() else {
                continue;
            };
            let Some(stat_id) = arr.first().and_then(Value::as_str) else {
                continue;
            };
            let Some(&weight) = weights.get(stat_id) else {
                continue;
            };
            let mods = mods_opt?;
            let indices = arr
                .get(1)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();

            for idx_val in indices {
                let idx = idx_val.as_u64().map(|v| v as usize)?;
                let Some(Some(mod_text)) = mods.get(idx) else {
                    // Missing index or empty hole — refuse to guess or emit a partial sum.
                    return None;
                };
                let extracted = if let Some(m) = matcher {
                    m.extract_scalar_for_stat_id(stat_id, mod_text, decimal_comma)
                } else {
                    extract_strict_unindexed_scalar(mod_text, decimal_comma)
                };
                let val = extracted?;
                total_score += val * weight;
                matched_any = true;
            }
        }
    }

    if matched_any {
        Some(round2(total_score))
    } else {
        None
    }
}

/// Executes a live Complex Query against PoE 2 Trade2 (`POST /search` + chunked `GET /fetch`),
/// attaching DPAPI session cookies when available, normalizing listing prices via `EconomyService`,
/// and computing exact weighted sum scores on every row.
#[allow(clippy::too_many_arguments)]
pub async fn run_complex_trade2_search(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    cookie_header: Option<&str>,
    req: &ComplexQuerySearchRequest,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
    matcher: Option<&StatMatcher>,
    decimal_comma: bool,
) -> AppResult<ComplexQuerySearchResponse> {
    let (resp, _) = run_complex_trade2_search_with_harvest(
        ggg_client,
        limiter,
        cookie_header,
        req,
        rates,
        extra_currency_exalt,
        matcher,
        decimal_comma,
    )
    .await?;
    Ok(resp)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_complex_trade2_search_with_harvest(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    cookie_header: Option<&str>,
    req: &ComplexQuerySearchRequest,
    rates: &CurrencyRates,
    extra_currency_exalt: &HashMap<String, f64>,
    matcher: Option<&StatMatcher>,
    decimal_comma: bool,
) -> AppResult<(
    ComplexQuerySearchResponse,
    Vec<crate::trade::unique_icons::HarvestedUniqueIcon>,
)> {
    let Some(origin) = global_trade2_search_origin_for_locale(req.source_locale) else {
        return Err(AppError::InvalidInput(
            unsupported_search_message(req.source_locale).unwrap_or_else(|| {
                "Complex Query cannot search this game language on the global league.".to_string()
            }),
        ));
    };
    validate_complex_query_document(&req.query, matcher)?;

    // Exact-origin credential binding: `www` session cookies ONLY go to `https://www.pathofexile.com`!
    let effective_cookie = if is_www_session_origin(origin) {
        cookie_header
    } else {
        None
    };

    let payload = req.query.to_trade2_payload();
    let query_json = serde_json::to_string(&payload)?;
    let enc_league = encode_path_segment(&req.league);
    let search_url = format!("{origin}/api/trade2/search/poe2/{enc_league}");
    let has_weighted = req.query.has_active_weight_group();

    let interactive_wait = std::time::Duration::from_secs(4);
    let search_resp = match ggg_client
        .post_json_interactive(
            limiter,
            "trade2:search",
            &search_url,
            effective_cookie,
            &payload,
            interactive_wait,
        )
        .await
    {
        Ok(resp) => resp,
        Err(AppError::Network(msg))
            if msg.contains("Logging in will increase this limit")
                || msg.contains("Query is too complex") =>
        {
            return Ok((
                ComplexQuerySearchResponse {
                    league: req.league.clone(),
                    query_id: String::new(),
                    trade_url: build_safe_trade2_url_for_origin(origin, &req.league, None, &query_json),
                    total_matches: 0,
                    fetched_count: 0,
                    stats: compute_price_stats(&[], rates.divine_to_exalt),
                    listings: Vec::new(),
                    query_json,
                    has_weighted_groups: has_weighted,
                    requires_auth_hint: true,
                    warning: Some(
                        "Path of Exile 2 Trade requires a connected GGG account (POESESSID) for Weighted Sum and high-complexity queries. Connect your GGG account in Settings and retry."
                            .to_string(),
                    ),
                    source_locale: req.source_locale,
                },
                Vec::new(),
            ));
        }
        Err(err) => return Err(err),
    };

    let search_parsed: TradeSearchApiResponse = serde_json::from_str(&search_resp.body)
        .map_err(|e| AppError::Network(format!("Invalid GGG trade2 search JSON: {e}")))?;

    let trade_url = build_safe_trade2_url_for_origin(
        origin,
        &req.league,
        Some(&search_parsed.id),
        &query_json,
    );
    if search_parsed.total == 0 || search_parsed.result.is_empty() {
        return Ok((
            ComplexQuerySearchResponse {
                league: req.league.clone(),
                query_id: search_parsed.id,
                trade_url,
                total_matches: 0,
                fetched_count: 0,
                stats: compute_price_stats(&[], rates.divine_to_exalt),
                listings: Vec::new(),
                query_json,
                has_weighted_groups: has_weighted,
                requires_auth_hint: false,
                warning: None,
                source_locale: req.source_locale,
            },
            Vec::new(),
        ));
    }

    let take_ids: Vec<String> = search_parsed
        .result
        .into_iter()
        .take(MAX_COMPLEX_QUERY_LISTINGS)
        .collect();

    let mut listings = Vec::with_capacity(take_ids.len());
    let mut harvested_icons = Vec::new();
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
                interactive_wait,
            )
            .await
        {
            Ok(resp) => resp,
            Err(AppError::RateLimitedRetry { .. }) if !listings.is_empty() => break,
            Err(err) => return Err(err),
        };

        let parsed: TradeFetchApiResponse = serde_json::from_str(&fetch_resp.body)
            .map_err(|e| AppError::Network(format!("Invalid GGG trade2 fetch JSON: {e}")))?;

        for entry_opt in parsed.result {
            let Some(entry) = entry_opt else {
                continue;
            };
            if let Some(h) =
                crate::trade::unique_icons::extract_identified_unique_icon_from_trade_entry(&entry)
            {
                harvested_icons.push(h);
            }
            if let Some(mut row) =
                parse_trade2_listing_row(&entry, rates, extra_currency_exalt)
            {
                row.weighted_score =
                    compute_listing_weighted_score(&entry, &req.query, matcher, decimal_comma);
                listings.push(row);
            }
        }
    }

    let exalt_values: Vec<f64> = listings
        .iter()
        .filter_map(|l| l.value_exalt.filter(|v| v.is_finite() && *v > 0.0))
        .collect();
    let stats = compute_price_stats(&exalt_values, rates.divine_to_exalt);

    Ok((
        ComplexQuerySearchResponse {
            league: req.league.clone(),
            query_id: search_parsed.id,
            trade_url,
            total_matches: search_parsed.total,
            fetched_count: listings.len(),
            stats,
            listings,
            query_json,
            has_weighted_groups: has_weighted,
            requires_auth_hint: false,
            warning: None,
            source_locale: req.source_locale,
        },
        harvested_icons,
    ))
}

fn normalize_stat_group_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "not" => "not",
        "if" => "if",
        "count" => "count",
        "weight" => "weight",
        "weight2" => "weight2",
        _ => "and",
    }
}

fn number_json(v: f64) -> Value {
    if v.fract().abs() < 1e-9 && v >= i64::MIN as f64 && v <= i64::MAX as f64 {
        json!(v.round() as i64)
    } else {
        json!(round2(v))
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn value_as_f64(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        if n.is_finite() {
            return Some(n);
        }
    }
    if let Some(s) = v.as_str() {
        if let Ok(n) = s.trim().parse::<f64>() {
            if n.is_finite() {
                return Some(n);
            }
        }
    }
    None
}

fn value_as_option_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn extract_string_or_option(v: Option<&Value>) -> Option<String> {
    let val = v?;
    if let Some(s) = val.as_str() {
        let t = s.trim();
        return if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        };
    }
    if let Some(opt) = val.get("option").and_then(Value::as_str) {
        let t = opt.trim();
        return if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        };
    }
    None
}

fn relax_filter_max(val: f64, frac: f64) -> f64 {
    if !val.is_finite() {
        return val;
    }
    let widened = if val >= 0.0 {
        val * (1.0 + frac)
    } else {
        val * (1.0 - frac)
    };
    if val.fract().abs() < 1e-9 {
        widened.ceil()
    } else {
        round2(widened)
    }
}

fn relax_positive_min(old: f64, frac: f64) -> f64 {
    if old.fract().abs() < 1e-9 {
        let floored = (old * (1.0 - frac)).floor().max(0.0);
        if old >= 2.0 && (floored - old).abs() < f64::EPSILON {
            (old - 1.0).max(0.0)
        } else {
            floored
        }
    } else {
        relax_filter_min(old, frac).max(0.0)
    }
}

fn relax_stat_min(old: f64, frac: f64) -> f64 {
    if old > 0.0 {
        relax_positive_min(old, frac)
    } else if old < 0.0 {
        relax_filter_min(old, frac)
    } else {
        0.0
    }
}

fn extract_strict_unindexed_scalar(mod_text: &str, decimal_comma: bool) -> Option<f64> {
    let nums = extract_numbers_locale(mod_text, decimal_comma);
    if nums.is_empty() {
        return None;
    }
    if nums.len() == 1 {
        return Some(nums[0]);
    }
    if nums.len() == 2 {
        // Accept ONLY adjacent range endpoints (`# to #`, `#% to #%`, `# - #`, `#% - #%`),
        // never non-adjacent prose like `"remove 10% ... to deal 20% more"`.
        let lower = mod_text.to_ascii_lowercase();
        let bytes = lower.as_bytes();
        let mut i = 0usize;
        let mut spans: Vec<(usize, usize)> = Vec::new();
        while i < bytes.len() {
            if bytes[i].is_ascii_digit()
                || ((bytes[i] == b'+' || bytes[i] == b'-')
                    && i + 1 < bytes.len()
                    && bytes[i + 1].is_ascii_digit())
            {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_digit()
                        || bytes[i] == b'.'
                        || (decimal_comma && bytes[i] == b','))
                {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'%' {
                    i += 1;
                }
                spans.push((start, i));
            } else {
                i += 1;
            }
        }
        if spans.len() == 2 {
            let between = &lower[spans[0].1..spans[1].0];
            let sep = between.trim();
            if sep == "to" || sep == "-" || sep == "–" {
                return Some((nums[0] + nums[1]) / 2.0);
            }
        }
    }
    None
}

fn humanize_filter_key(key: &str) -> &'static str {
    match key {
        "ilvl" => "Item Level",
        "quality" => "Item Quality",
        "damage" => "Damage",
        "aps" => "Attacks per Second",
        "crit" => "Critical Chance",
        "dps" => "Total DPS",
        "pdps" => "Physical DPS",
        "edps" => "Elemental DPS",
        "reload_time" => "Reload Time",
        "ar" => "Armour",
        "ev" => "Evasion",
        "es" => "Energy Shield",
        "ward" => "Runic Ward",
        "block" => "Block",
        "spirit" => "Spirit",
        "rune_sockets" => "Augmentable Sockets",
        "total_augment_sockets" => "Total Augment Sockets",
        "map_tier" => "Waystone Tier",
        "map_packsize" => "Waystone Packsize",
        "map_iir" => "Waystone IIR",
        "map_bonus" => "Waystone Drop Chance",
        "map_revives" => "Waystone Revives",
        "map_magic_monsters" => "Monster Effectiveness",
        "map_rare_monsters" => "Monster Rarity",
        "gem_level" => "Gem Level",
        "gem_sockets" => "Gem Sockets",
        "area_level" => "Area Level",
        _ => "Filter",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_stat_groups_roundtrip_and_slice3_query_import() {
        let mut doc = ComplexQueryDocument {
            status: "securable".to_string(),
            name: None,
            type_name: None,
            term: None,
            filters: BTreeMap::new(),
            stats: vec![
                ComplexStatGroup {
                    group_type: "and".to_string(),
                    min: None,
                    max: None,
                    disabled: false,
                    filters: vec![ComplexStatFilterRow {
                        id: "explicit.stat_3299347043".to_string(),
                        min: Some(80.0),
                        max: None,
                        weight: None,
                        option: None,
                        disabled: false,
                    }],
                },
                ComplexStatGroup {
                    group_type: "not".to_string(),
                    min: None,
                    max: None,
                    disabled: false,
                    filters: vec![ComplexStatFilterRow {
                        id: "explicit.stat_1050105434".to_string(),
                        min: Some(20.0),
                        max: None,
                        weight: None,
                        option: None,
                        disabled: false,
                    }],
                },
                ComplexStatGroup {
                    group_type: "if".to_string(),
                    min: None,
                    max: None,
                    disabled: false,
                    filters: vec![ComplexStatFilterRow {
                        id: "explicit.stat_4220027924".to_string(),
                        min: Some(30.0),
                        max: None,
                        weight: None,
                        option: None,
                        disabled: false,
                    }],
                },
                ComplexStatGroup {
                    group_type: "count".to_string(),
                    min: Some(2.0),
                    max: None,
                    disabled: false,
                    filters: vec![
                        ComplexStatFilterRow {
                            id: "explicit.stat_3372524247".to_string(),
                            min: Some(35.0),
                            max: None,
                            weight: None,
                            option: None,
                            disabled: false,
                        },
                        ComplexStatFilterRow {
                            id: "explicit.stat_1671376347".to_string(),
                            min: Some(35.0),
                            max: None,
                            weight: None,
                            option: None,
                            disabled: false,
                        },
                    ],
                },
                ComplexStatGroup {
                    group_type: "weight".to_string(),
                    min: Some(120.0),
                    max: None,
                    disabled: false,
                    filters: vec![
                        ComplexStatFilterRow {
                            id: "explicit.stat_3299347043".to_string(),
                            min: None,
                            max: None,
                            weight: Some(1.5),
                            option: None,
                            disabled: false,
                        },
                        ComplexStatFilterRow {
                            id: "explicit.stat_3372524247".to_string(),
                            min: None,
                            max: None,
                            weight: Some(2.0),
                            option: None,
                            disabled: false,
                        },
                    ],
                },
            ],
            sort: {
                let mut m = BTreeMap::new();
                m.insert("statgroup.4".to_string(), "desc".to_string());
                m
            },
            extra_query_fields: BTreeMap::new(),
        };

        let mut eq_filters = BTreeMap::new();
        eq_filters.insert(
            "ward".to_string(),
            ComplexFilterValue {
                min: Some(200.0),
                ..Default::default()
            },
        );
        doc.filters.insert(
            "equipment_filters".to_string(),
            ComplexFilterGroup {
                disabled: false,
                filters: eq_filters,
            },
        );

        let mut trade_filters = BTreeMap::new();
        trade_filters.insert(
            "price".to_string(),
            ComplexFilterValue {
                max: Some(10.0),
                option: Some("divine".to_string()),
                ..Default::default()
            },
        );
        trade_filters.insert(
            "account".to_string(),
            ComplexFilterValue {
                input: Some("Exile#1234".to_string()),
                ..Default::default()
            },
        );
        doc.filters.insert(
            "trade_filters".to_string(),
            ComplexFilterGroup {
                disabled: false,
                filters: trade_filters,
            },
        );

        assert!(doc.has_active_weight_group());

        let payload = doc.to_trade2_payload();
        assert_eq!(payload["query"]["status"]["option"], "securable");
        assert_eq!(payload["query"]["stats"].as_array().unwrap().len(), 5);
        assert_eq!(payload["query"]["stats"][4]["type"], "weight");
        assert_eq!(payload["query"]["stats"][4]["value"]["min"], 120);
        assert_eq!(
            payload["query"]["stats"][4]["filters"][0]["value"]["weight"],
            1.5
        );
        assert_eq!(
            payload["query"]["filters"]["trade_filters"]["filters"]["account"]["input"],
            "Exile#1234"
        );

        let json_str = serde_json::to_string_pretty(&payload).unwrap();
        let imported =
            ComplexQueryDocument::from_trade2_json(&json_str).expect("roundtrip raw trade2 JSON");
        assert_eq!(imported, doc);

        // Verify Slice 3 price check query_json compatibility
        let slice3_json = r#"{"query":{"status":{"option":"available"},"type":"Soaring Spear","filters":{"type_filters":{"disabled":false,"filters":{"ilvl":{"min":80},"rarity":{"option":"rare"}}},"equipment_filters":{"disabled":false,"filters":{"pdps":{"min":450},"rune_sockets":{"min":3}}},"misc_filters":{"disabled":false,"filters":{"corrupted":{"option":"false"}}},"trade_filters":{"disabled":false,"filters":{"price":{"min":0.0001}}}},"stats":[{"type":"and","filters":[{"id":"explicit.stat_1509134228","value":{"min":70},"disabled":false}]}]},"sort":{"price":"asc"}}"#;
        let from_s3 = ComplexQueryDocument::from_trade2_json(slice3_json).expect("import slice 3");
        assert_eq!(from_s3.type_name.as_deref(), Some("Soaring Spear"));
        assert_eq!(
            from_s3.filters["equipment_filters"].filters["pdps"].min,
            Some(450.0)
        );
        assert_eq!(from_s3.stats[0].filters[0].min, Some(70.0));
    }

    #[test]
    fn auto_relax_lowers_mins_skips_not_and_price_and_clamps_non_negative() {
        let mut doc = ComplexQueryDocument::default();
        let mut eq = BTreeMap::new();
        eq.insert(
            "pdps".to_string(),
            ComplexFilterValue {
                min: Some(500.0),
                ..Default::default()
            },
        );
        eq.insert(
            "rune_sockets".to_string(),
            ComplexFilterValue {
                min: Some(3.0),
                ..Default::default()
            },
        );
        doc.filters.insert(
            "equipment_filters".to_string(),
            ComplexFilterGroup {
                disabled: false,
                filters: eq,
            },
        );

        let mut tf = BTreeMap::new();
        tf.insert(
            "price".to_string(),
            ComplexFilterValue {
                max: Some(5.0),
                option: Some("divine".to_string()),
                ..Default::default()
            },
        );
        doc.filters.insert(
            "trade_filters".to_string(),
            ComplexFilterGroup {
                disabled: false,
                filters: tf,
            },
        );

        doc.stats = vec![
            ComplexStatGroup {
                group_type: "and".to_string(),
                min: None,
                max: None,
                disabled: false,
                filters: vec![
                    ComplexStatFilterRow {
                        id: "explicit.stat_3299347043".to_string(),
                        min: Some(100.0),
                        max: None,
                        weight: None,
                        option: None,
                        disabled: false,
                    },
                    ComplexStatFilterRow {
                        id: "explicit.stat_small".to_string(),
                        min: Some(1.0),
                        max: None,
                        weight: None,
                        option: None,
                        disabled: false,
                    },
                ],
            },
            ComplexStatGroup {
                group_type: "not".to_string(),
                min: None,
                max: None,
                disabled: false,
                filters: vec![ComplexStatFilterRow {
                    id: "explicit.stat_exclude".to_string(),
                    min: Some(50.0),
                    max: None,
                    weight: None,
                    option: None,
                    disabled: false,
                }],
            },
            ComplexStatGroup {
                group_type: "weight".to_string(),
                min: Some(120.0),
                max: None,
                disabled: false,
                filters: vec![ComplexStatFilterRow {
                    id: "explicit.stat_3299347043".to_string(),
                    min: None,
                    max: None,
                    weight: Some(1.0),
                    option: None,
                    disabled: false,
                }],
            },
        ];

        let res = auto_relax_query(&doc, 10.0);
        assert_eq!(
            res.relaxed_query.filters["equipment_filters"].filters["pdps"].min,
            Some(450.0)
        );
        assert_eq!(
            res.relaxed_query.filters["equipment_filters"].filters["rune_sockets"].min,
            Some(2.0)
        );
        // Price budget must NEVER be relaxed
        assert_eq!(
            res.relaxed_query.filters["trade_filters"].filters["price"].max,
            Some(5.0)
        );
        // AND stat lowered 100 -> 90; tiny positive stat stays >= 0
        assert_eq!(res.relaxed_query.stats[0].filters[0].min, Some(90.0));
        assert!(res.relaxed_query.stats[0].filters[1].min.unwrap() >= 0.0);
        // NOT group untouched
        assert_eq!(res.relaxed_query.stats[1].filters[0].min, Some(50.0));
        // WEIGHT min sum lowered 120 -> 108
        assert_eq!(res.relaxed_query.stats[2].min, Some(108.0));
        assert!(res.changes.len() >= 4);
    }

    #[test]
    fn computes_exact_weighted_score_from_extended_hashes() {
        let doc = ComplexQueryDocument {
            stats: vec![ComplexStatGroup {
                group_type: "weight".to_string(),
                min: Some(100.0),
                max: None,
                disabled: false,
                filters: vec![
                    ComplexStatFilterRow {
                        id: "explicit.stat_3299347043".to_string(),
                        min: None,
                        max: None,
                        weight: Some(1.0),
                        option: None,
                        disabled: false,
                    },
                    ComplexStatFilterRow {
                        id: "explicit.stat_3372524247".to_string(),
                        min: None,
                        max: None,
                        weight: Some(2.0),
                        option: None,
                        disabled: false,
                    },
                    ComplexStatFilterRow {
                        id: "explicit.stat_phys_add".to_string(),
                        min: None,
                        max: None,
                        weight: Some(1.5),
                        option: None,
                        disabled: false,
                    },
                ],
            }],
            ..Default::default()
        };

        let entry = json!({
            "item": {
                "explicitMods": [
                    "+74 to maximum Life",
                    "+38% to Fire Resistance",
                    "Adds 10 to 20 Physical Damage to Attacks"
                ],
                "extended": {
                    "hashes": {
                        "explicit": [
                            ["explicit.stat_3299347043", [0]],
                            ["explicit.stat_3372524247", [1]],
                            ["explicit.stat_phys_add", [2]]
                        ]
                    }
                }
            }
        });

        // 74*1.0 + 38*2.0 + 15*1.5 = 74 + 76 + 22.5 = 172.5
        let score = compute_listing_weighted_score(&entry, &doc, None, false)
            .expect("weighted score");
        assert!((score - 172.5).abs() < 1e-6);

        // If GGG supplies official pseudoMods Sum, prefer it
        let entry_with_pseudo = json!({
            "item": {
                "pseudoMods": ["Sum: 199.25"],
                "explicitMods": ["+74 to maximum Life"]
            }
        });
        assert_eq!(
            compute_listing_weighted_score(&entry_with_pseudo, &doc, None, false),
            Some(199.25)
        );
    }
}
