use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tracing::{debug, info, warn};

use crate::clipboard::{infer_item_category, RichItemMetadata};
use crate::db::{Database, StashSetupConfig, StashTabConfigRecord};
use crate::economy::normalize::resolve_icon_url;
use crate::error::{AppError, AppResult};
use crate::merchant::client::{extract_str_array, format_poe_kv_array};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::stash::layouts::infer_specialty_tab_key;

/// Bounded partition categories queried ONLY when GGG's trade2 search returns
/// `total > 100` so larger stashes are not silently truncated at 100 items while remaining polite.
const PARTITION_CATEGORIES: &[&str] = &[
    "currency",
    "armour",
    "weapon",
    "accessory",
    "jewel",
    "gem",
];

/// Hard ceiling on total fetched items per sync pass to stay polite to GGG rate limits.
const MAX_FETCHED_ITEMS_PER_PASS: usize = 300;

/// Live progress notification emitted over Tauri (`stash-sync-progress`) during multi-tab syncs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashSyncProgress {
    pub current: usize,
    pub total: usize,
    pub tab_name: String,
    pub stage: String, // "player_tab" | "merchant" | "valuing" | "done"
    pub message: String,
}

/// Normalized unpriced item returned by any `StashProvider` implementation.
#[derive(Debug, Clone)]
pub struct RawStashItem {
    pub item_fingerprint: String,
    pub tab_name: String,
    pub stash_kind: String, // "player" | "merchant"
    pub specialty_tab_key: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub name: String,
    pub base_type: String,
    pub rarity: String,
    pub category: String,
    pub icon_url: String,
    pub stack_size: i64,
    pub listed_price_amount: Option<f64>,
    pub listed_price_currency: Option<String>,
    pub listed_price_text: String,
    pub is_sentinel_price: bool,
    pub is_merchant_listing: bool,
    #[allow(dead_code)]
    pub note: String,
    pub item_json: String,
}

#[derive(Debug, Clone)]
pub struct StashFetchOutcome {
    pub items: Vec<RawStashItem>,
    pub fetched_count: usize,
    pub total_matches: usize,
    pub provider_label: String,
}

pub type ProgressCallback<'a> = dyn Fn(StashSyncProgress) + Send + Sync + 'a;

pub struct StashSyncContext<'a> {
    pub db: &'a Database,
    pub ggg_client: &'a GggHttpClient,
    pub limiter: &'a GggRateLimiter,
    pub league: &'a str,
    pub account_name: &'a str,
    pub cookie_header: Option<&'a str>,
    pub setup: &'a StashSetupConfig,
    pub on_progress: Option<&'a ProgressCallback<'a>>,
}

impl<'a> StashSyncContext<'a> {
    pub fn emit_progress(&self, current: usize, total: usize, tab_name: &str, stage: &str, message: String) {
        if let Some(cb) = self.on_progress {
            cb(StashSyncProgress {
                current,
                total,
                tab_name: tab_name.to_string(),
                stage: stage.to_string(),
                message,
            });
        }
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Clean pluggable `StashProvider` trait supporting:
/// 1. `PublicTradeTabProvider` (Active Now — Per-Tab Sentinel `~price 99 waystone-N` + Unpriced Public Tabs)
/// 2. `MerchantTradeTabProvider` (Active Now — Async Instant Buyout `status: "securable"` Merchant Tabs)
/// 3. `ClipboardStashProvider` (Active Now — `Ctrl+Shift+C` local private stash scanner)
/// 4. `OfficialOAuthStashProvider` (Plug-and-Play Slot when GGG activates PoE 2 Account Stashes OAuth)
pub trait StashProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn fetch_items<'a>(&'a self, ctx: &'a StashSyncContext<'a>) -> BoxFuture<'a, AppResult<StashFetchOutcome>>;
}

/// Parses a sentinel buyout tab name like `~price 99 waystone-1` or `~b/o 99 waystone-2`
/// into `(amount, currency_id)`. Returns `None` for plain unpriced tab names (e.g. `"My Abyss"`).
pub fn parse_sentinel_tag(raw: &str) -> Option<(f64, String)> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split_whitespace();
    let prefix = parts.next()?.to_ascii_lowercase();
    if prefix != "~price" && prefix != "~b/o" {
        return None;
    }
    let amount: f64 = parts.next()?.parse().ok()?;
    if !amount.is_finite() || amount <= 0.0 {
        return None;
    }
    let currency = parts.next()?.trim().to_ascii_lowercase();
    if currency.is_empty() {
        return None;
    }
    Some((amount, currency))
}

/// Returns true if a listing currency slug is a PoE 2 Waystone sentinel (`waystone-1`..`waystone-16`)
/// so sentinel buyouts are NEVER treated as market values by `listed_price_fallback`.
pub fn is_waystone_sentinel_currency(currency: &str) -> bool {
    let lower = currency.trim().to_ascii_lowercase();
    lower == "waystone" || lower.starts_with("waystone-")
}

// ---------------------------------------------------------------------------
// 1. Per-Tab Public Player Stash Provider (Zero Merchant Conflicts, Solves 100-Cap)
// ---------------------------------------------------------------------------

pub struct PublicTradeTabProvider;

impl StashProvider for PublicTradeTabProvider {
    fn id(&self) -> &'static str {
        "public_player_tabs"
    }

    fn display_name(&self) -> &'static str {
        "Player Stash Tabs"
    }

    fn fetch_items<'a>(&'a self, ctx: &'a StashSyncContext<'a>) -> BoxFuture<'a, AppResult<StashFetchOutcome>> {
        Box::pin(async move {
            if ctx.account_name.trim().is_empty() {
                return Err(AppError::Unauthorized(
                    "Connect your GGG account in Settings before syncing Public Player Stash Tabs."
                        .to_string(),
                ));
            }

            if ctx.setup.tracking_mode.eq_ignore_ascii_case("unit_prices_only") {
                return Ok(StashFetchOutcome {
                    items: Vec::new(),
                    fetched_count: 0,
                    total_matches: 0,
                    provider_label: "Unit-Price Only Mode".to_string(),
                });
            }

            let active_tabs: Vec<&StashTabConfigRecord> = ctx
                .setup
                .tab_configs
                .iter()
                .filter(|t| {
                    t.enabled
                        && !t.skipped
                        && !t.tracking_mode.eq_ignore_ascii_case("unit_prices_only")
                        && !t.sentinel_tag.trim().is_empty()
                })
                .collect();

            if active_tabs.is_empty() {
                return Ok(StashFetchOutcome {
                    items: Vec::new(),
                    fetched_count: 0,
                    total_matches: 0,
                    provider_label: self.display_name().to_string(),
                });
            }

            let search_url = build_search_url(ctx.league);
            let mut sentinel_tabs: Vec<(&StashTabConfigRecord, f64, String)> = Vec::new();
            let mut unpriced_tabs: Vec<&StashTabConfigRecord> = Vec::new();

            for tab in active_tabs {
                if let Some((amt, curr)) = parse_sentinel_tag(&tab.sentinel_tag) {
                    sentinel_tabs.push((tab, amt, curr));
                } else {
                    unpriced_tabs.push(tab);
                }
            }

            let total_steps = sentinel_tabs.len() + usize::from(!unpriced_tabs.is_empty());
            let mut step_idx = 0usize;
            let mut seen_ids: HashSet<String> = HashSet::new();
            let mut raw_items: Vec<RawStashItem> = Vec::new();
            let mut fetched_count = 0usize;
            let mut total_matches = 0usize;

            // Pass 1A: Dedicated server-side sentinel query per enabled specialty tab
            for (tab, amount, currency_id) in sentinel_tabs {
                step_idx += 1;
                ctx.emit_progress(
                    step_idx,
                    total_steps,
                    &tab.display_name,
                    "player_tab",
                    format!("Syncing {} ({step_idx}/{total_steps})…", tab.display_name),
                );

                let payload = build_sentinel_tab_search_payload(ctx.account_name, amount, &currency_id);
                let search_resp = ctx
                    .ggg_client
                    .post_json(
                        ctx.limiter,
                        "trade2:search",
                        &search_url,
                        ctx.cookie_header,
                        &payload,
                    )
                    .await?;

                let parsed: TradeSearchResponse = serde_json::from_str(&search_resp.body)
                    .map_err(|e| AppError::Network(format!("Invalid GGG trade2 search JSON: {e}")))?;

                // Polite skip: zero results -> skip /fetch completely!
                if parsed.total == 0 || parsed.result.is_empty() {
                    debug!(
                        "Tab '{}' ({}) returned 0 matches; skipping /fetch",
                        tab.display_name, tab.sentinel_tag
                    );
                    continue;
                }

                total_matches += parsed.total;
                let fresh_ids: Vec<String> = parsed
                    .result
                    .into_iter()
                    .filter(|id| seen_ids.insert(id.clone()))
                    .collect();

                if fresh_ids.is_empty() {
                    continue;
                }

                let fetched = fetch_trade2_items_chunked(ctx, &parsed.id, &fresh_ids).await?;
                for mut item in fetched {
                    fetched_count += 1;
                    // Strictly reject async Merchant listings if any ever slipped in
                    if item.is_merchant_listing {
                        continue;
                    }
                    item.stash_kind = "player".to_string();
                    item.specialty_tab_key = tab.tab_key.clone();
                    item.is_sentinel_price = true;
                    // Replace raw sentinel name ("~price 99 waystone-1") with clean display label ("Abyss")
                    if item.tab_name.trim().eq_ignore_ascii_case(tab.sentinel_tag.trim())
                        || item.tab_name.trim().starts_with('~')
                    {
                        item.tab_name = tab.display_name.clone();
                    }
                    raw_items.push(item);
                }
            }

            // Pass 1B: Custom unpriced public tab names (e.g. user named a tab "My Currency")
            if !unpriced_tabs.is_empty() {
                step_idx += 1;
                ctx.emit_progress(
                    step_idx,
                    total_steps,
                    "Custom Public Tabs",
                    "player_tab",
                    format!("Syncing custom public tabs ({step_idx}/{total_steps})…"),
                );

                let payload = build_account_search_payload(ctx.account_name, "any", None);
                let search_resp = ctx
                    .ggg_client
                    .post_json(
                        ctx.limiter,
                        "trade2:search",
                        &search_url,
                        ctx.cookie_header,
                        &payload,
                    )
                    .await?;
                let parsed: TradeSearchResponse = serde_json::from_str(&search_resp.body)
                    .map_err(|e| AppError::Network(format!("Invalid GGG trade2 search JSON: {e}")))?;

                if parsed.total > 0 && !parsed.result.is_empty() {
                    total_matches += parsed.total;
                    let fresh_ids: Vec<String> = parsed
                        .result
                        .into_iter()
                        .filter(|id| seen_ids.insert(id.clone()))
                        .collect();
                    let fetched = fetch_trade2_items_chunked(ctx, &parsed.id, &fresh_ids).await?;
                    for mut item in fetched {
                        fetched_count += 1;
                        if item.is_merchant_listing {
                            continue;
                        }
                        if let Some(matched_tab) = unpriced_tabs.iter().find(|t| {
                            t.sentinel_tag.trim().eq_ignore_ascii_case(item.tab_name.trim())
                                || t.display_name.trim().eq_ignore_ascii_case(item.tab_name.trim())
                        }) {
                            item.stash_kind = "player".to_string();
                            item.specialty_tab_key = matched_tab.tab_key.clone();
                            item.tab_name = matched_tab.display_name.clone();
                            raw_items.push(item);
                        }
                    }
                }
            }

            Ok(StashFetchOutcome {
                items: raw_items,
                fetched_count,
                total_matches,
                provider_label: self.display_name().to_string(),
            })
        })
    }
}

// ---------------------------------------------------------------------------
// 2. Async Merchant Tab Provider (`status: "securable"`, Optional Preset Pass)
// ---------------------------------------------------------------------------

pub struct MerchantTradeTabProvider;

impl StashProvider for MerchantTradeTabProvider {
    fn id(&self) -> &'static str {
        "merchant_tabs"
    }

    fn display_name(&self) -> &'static str {
        "Merchant Tabs"
    }

    fn fetch_items<'a>(&'a self, ctx: &'a StashSyncContext<'a>) -> BoxFuture<'a, AppResult<StashFetchOutcome>> {
        Box::pin(async move {
            if ctx.account_name.trim().is_empty() {
                return Err(AppError::Unauthorized(
                    "Connect your GGG account in Settings before syncing Merchant Tabs.".to_string(),
                ));
            }

            ctx.emit_progress(
                1,
                1,
                "Merchant Tabs",
                "merchant",
                "Syncing Merchant Tabs (Instant Buyout)…".to_string(),
            );

            let search_url = build_search_url(ctx.league);
            let initial_body = build_account_search_payload(ctx.account_name, "securable", None);
            let initial_resp = ctx
                .ggg_client
                .post_json(
                    ctx.limiter,
                    "trade2:search",
                    &search_url,
                    ctx.cookie_header,
                    &initial_body,
                )
                .await?;

            let initial_parsed: TradeSearchResponse = serde_json::from_str(&initial_resp.body)
                .map_err(|e| AppError::Network(format!("Invalid GGG trade2 merchant search JSON: {e}")))?;

            if initial_parsed.total == 0 || initial_parsed.result.is_empty() {
                return Ok(StashFetchOutcome {
                    items: Vec::new(),
                    fetched_count: 0,
                    total_matches: 0,
                    provider_label: self.display_name().to_string(),
                });
            }

            let total_matches = initial_parsed.total;
            let mut seen_ids: HashSet<String> = HashSet::new();
            let mut batches: Vec<(String, Vec<String>)> = Vec::new();

            let initial_unique: Vec<String> = initial_parsed
                .result
                .into_iter()
                .filter(|id| seen_ids.insert(id.clone()))
                .collect();
            if !initial_unique.is_empty() {
                batches.push((initial_parsed.id, initial_unique));
            }

            if total_matches > 100 && seen_ids.len() < MAX_FETCHED_ITEMS_PER_PASS {
                info!(
                    "Merchant stash has {} instant-buyout listings (>100 cap); running bounded category partitioning",
                    total_matches
                );
                for cat in PARTITION_CATEGORIES {
                    if seen_ids.len() >= MAX_FETCHED_ITEMS_PER_PASS {
                        break;
                    }
                    let cat_body = build_account_search_payload(ctx.account_name, "securable", Some(cat));
                    match ctx
                        .ggg_client
                        .post_json(
                            ctx.limiter,
                            "trade2:search",
                            &search_url,
                            ctx.cookie_header,
                            &cat_body,
                        )
                        .await
                    {
                        Ok(cat_resp) => {
                            if let Ok(parsed) =
                                serde_json::from_str::<TradeSearchResponse>(&cat_resp.body)
                            {
                                let remaining_room =
                                    MAX_FETCHED_ITEMS_PER_PASS.saturating_sub(seen_ids.len());
                                let fresh: Vec<String> = parsed
                                    .result
                                    .into_iter()
                                    .filter(|id| seen_ids.insert(id.clone()))
                                    .take(remaining_room)
                                    .collect();
                                if !fresh.is_empty() {
                                    batches.push((parsed.id, fresh));
                                }
                            }
                        }
                        Err(err) => {
                            warn!("Skipping merchant partition '{cat}' due to error: {err}");
                            if matches!(err, AppError::RateLimited(_) | AppError::CloudflareBlocked(_))
                            {
                                break;
                            }
                        }
                    }
                }
            }

            let mut raw_items: Vec<RawStashItem> = Vec::new();
            let mut fetched_count = 0usize;

            for (query_id, ids) in batches {
                let fetched = fetch_trade2_items_chunked(ctx, &query_id, &ids).await?;
                for mut item in fetched {
                    fetched_count += 1;
                    item.stash_kind = "merchant".to_string();
                    item.specialty_tab_key = String::new();
                    item.is_merchant_listing = true;
                    if !item.tab_name.to_ascii_lowercase().starts_with("merchant") {
                        item.tab_name = format!("Merchant: {}", item.tab_name);
                    }
                    raw_items.push(item);
                }
            }

            Ok(StashFetchOutcome {
                items: raw_items,
                fetched_count,
                total_matches,
                provider_label: self.display_name().to_string(),
            })
        })
    }
}

// ---------------------------------------------------------------------------
// 3. Manual Clipboard Scan Provider (Active Now — Ctrl+Shift+C Private Tabs)
// ---------------------------------------------------------------------------

pub struct ClipboardStashProvider;

impl StashProvider for ClipboardStashProvider {
    fn id(&self) -> &'static str {
        "clipboard_scan"
    }

    fn display_name(&self) -> &'static str {
        "Clipboard Hover Scanner"
    }

    fn fetch_items<'a>(&'a self, ctx: &'a StashSyncContext<'a>) -> BoxFuture<'a, AppResult<StashFetchOutcome>> {
        Box::pin(async move {
            let stored = ctx.db.list_stash_clipboard_items(ctx.league)?;
            let mut items = Vec::with_capacity(stored.len());

            for (idx, row) in stored.into_iter().enumerate() {
                let col = (idx % 12) as i32;
                let row_y = ((idx / 12) % 12) as i32;
                let spec_key = infer_specialty_tab_key(&row.tab_name)
                    .unwrap_or("")
                    .to_string();
                items.push(RawStashItem {
                    item_fingerprint: format!("clip-{}", row.id),
                    tab_name: row.tab_name,
                    stash_kind: "player".to_string(),
                    specialty_tab_key: spec_key,
                    x: col,
                    y: row_y,
                    w: 1,
                    h: 1,
                    name: row.name,
                    base_type: row.base_type,
                    rarity: row.rarity,
                    category: row.category,
                    icon_url: row.icon_url,
                    stack_size: row.stack_size.max(1),
                    listed_price_amount: None,
                    listed_price_currency: None,
                    listed_price_text: String::new(),
                    is_sentinel_price: false,
                    is_merchant_listing: false,
                    note: String::new(),
                    item_json: row.item_json,
                });
            }

            let count = items.len();
            Ok(StashFetchOutcome {
                items,
                fetched_count: count,
                total_matches: count,
                provider_label: self.display_name().to_string(),
            })
        })
    }
}

// ---------------------------------------------------------------------------
// 4. Official OAuth PoE 2 Account Stashes Provider (Plug-and-Play Future Slot)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
pub struct OfficialOAuthStashProvider;

impl StashProvider for OfficialOAuthStashProvider {
    fn id(&self) -> &'static str {
        "official_oauth_poe2"
    }

    fn display_name(&self) -> &'static str {
        "Official GGG OAuth PoE 2 Stashes"
    }

    fn fetch_items<'a>(&'a self, _ctx: &'a StashSyncContext<'a>) -> BoxFuture<'a, AppResult<StashFetchOutcome>> {
        Box::pin(async move {
            Err(AppError::InvalidInput(
                "Official GGG OAuth Account Stashes API is currently PoE 1 only. Using Public Player Stash Tabs + Clipboard Scan until GGG enables PoE 2 private stash OAuth."
                    .to_string(),
            ))
        })
    }
}

// ---------------------------------------------------------------------------
// Helpers for Live-Verified Trade2 Search/Fetch DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, serde::Deserialize)]
struct TradeSearchResponse {
    id: String,
    #[serde(default)]
    result: Vec<String>,
    #[serde(default)]
    total: usize,
}

#[derive(Debug, serde::Deserialize)]
struct TradeFetchResponse {
    #[serde(default)]
    result: Vec<Option<Value>>,
}

fn build_search_url(league: &str) -> String {
    let encoded_league = url::form_urlencoded::byte_serialize(league.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    format!("https://www.pathofexile.com/api/trade2/search/poe2/{encoded_league}")
}

/// Verified against live `GET /api/trade2/data/filters` & `POST /api/trade2/search/poe2/Standard`:
/// Filters strictly to `accountName` + `collapse: "false"` + exact sentinel buyout `min=max=amount`
/// in `waystone-1`..`waystone-10` (or custom currency ID).
pub fn build_sentinel_tab_search_payload(
    account_name: &str,
    amount: f64,
    currency_id: &str,
) -> Value {
    json!({
        "query": {
            "status": {
                "option": "any"
            },
            "stats": [
                {
                    "type": "and",
                    "filters": []
                }
            ],
            "filters": {
                "trade_filters": {
                    "disabled": false,
                    "filters": {
                        "account": {
                            "input": account_name
                        },
                        "collapse": {
                            "option": "false"
                        },
                        "price": {
                            "option": currency_id,
                            "min": amount,
                            "max": amount
                        }
                    }
                }
            }
        },
        "sort": {
            "indexed": "desc"
        }
    })
}

/// Verified Trade2 search payload for either unpriced Player tabs (`status = "any"`)
/// or async Merchant tabs (`status = "securable"`), with account collapsing explicitly disabled.
pub fn build_account_search_payload(
    account_name: &str,
    status_option: &str,
    category_option: Option<&str>,
) -> Value {
    let mut filters = serde_json::Map::new();
    filters.insert(
        "trade_filters".to_string(),
        json!({
            "disabled": false,
            "filters": {
                "account": {
                    "input": account_name
                },
                "collapse": {
                    "option": "false"
                }
            }
        }),
    );

    if let Some(cat) = category_option {
        filters.insert(
            "type_filters".to_string(),
            json!({
                "disabled": false,
                "filters": {
                    "category": {
                        "option": cat
                    }
                }
            }),
        );
    }

    json!({
        "query": {
            "status": {
                "option": status_option
            },
            "stats": [
                {
                    "type": "and",
                    "filters": []
                }
            ],
            "filters": filters
        },
        "sort": {
            "indexed": "desc"
        }
    })
}

async fn fetch_trade2_items_chunked(
    ctx: &StashSyncContext<'_>,
    query_id: &str,
    ids: &[String],
) -> AppResult<Vec<RawStashItem>> {
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(10) {
        let joined = chunk.join(",");
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{joined}?query={query_id}&realm=poe2"
        );
        debug!("Fetching {} stash items for query {}", chunk.len(), query_id);
        let resp = ctx
            .ggg_client
            .get_text(ctx.limiter, "trade2:fetch", &fetch_url, ctx.cookie_header)
            .await?;

        let parsed: TradeFetchResponse = serde_json::from_str(&resp.body)
            .map_err(|e| AppError::Network(format!("Invalid GGG trade2 fetch JSON: {e}")))?;

        let mut harvested_icons = Vec::new();
        for entry_opt in parsed.result {
            let Some(entry) = entry_opt else {
                continue;
            };
            if let Some(h) =
                crate::trade::unique_icons::extract_identified_unique_icon_from_trade_entry(&entry)
            {
                harvested_icons.push(h);
            }
            if let Some(item) = parse_trade_fetch_entry(&entry) {
                out.push(item);
            }
        }
        if !harvested_icons.is_empty() {
            crate::trade::unique_icons::persist_unique_icon_observations(
                ctx.db,
                "poe2",
                crate::clipboard::ClientLocale::En,
                &harvested_icons,
                "stash_trade2_sync",
            );
        }
    }
    Ok(out)
}

pub fn parse_trade_fetch_entry(entry: &Value) -> Option<RawStashItem> {
    let item = entry.get("item")?;
    let listing = entry.get("listing");
    let stash = listing.and_then(|l| l.get("stash"));

    let tab_name = stash
        .and_then(|s| s.get("name"))
        .and_then(Value::as_str)
        .or_else(|| item.get("stash").and_then(Value::as_str))
        .unwrap_or("Public Tab")
        .trim()
        .to_string();

    // Live-verified: Async instant-buyout Merchant listings include a numeric Gold `listing.fee`
    let is_merchant_listing = listing
        .and_then(|l| l.get("fee"))
        .and_then(Value::as_i64)
        .is_some();

    let x = stash
        .and_then(|s| s.get("x"))
        .and_then(Value::as_i64)
        .or_else(|| item.get("x").and_then(Value::as_i64))
        .unwrap_or(0) as i32;
    let y = stash
        .and_then(|s| s.get("y"))
        .and_then(Value::as_i64)
        .or_else(|| item.get("y").and_then(Value::as_i64))
        .unwrap_or(0) as i32;
    let w = item.get("w").and_then(Value::as_i64).unwrap_or(1).max(1) as i32;
    let h = item.get("h").and_then(Value::as_i64).unwrap_or(1).max(1) as i32;

    let raw_name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let type_line = item
        .get("typeLine")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let base_raw = item
        .get("baseType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let name = if !raw_name.is_empty() {
        raw_name
    } else if !type_line.is_empty() {
        type_line.clone()
    } else if !base_raw.is_empty() {
        base_raw.clone()
    } else {
        "Unknown Item".to_string()
    };

    let base_type = if !base_raw.is_empty() {
        base_raw
    } else {
        type_line
    };

    let frame_type = item.get("frameType").and_then(Value::as_i64).unwrap_or(0);
    let rarity = match frame_type {
        1 => "Magic".to_string(),
        2 => "Rare".to_string(),
        3 => "Unique".to_string(),
        4 => "Gem".to_string(),
        5 => "Currency".to_string(),
        _ => "Normal".to_string(),
    };

    let icon_url = item
        .get("icon")
        .and_then(Value::as_str)
        .map(resolve_icon_url)
        .unwrap_or_default();

    let stack_size = item
        .get("stackSize")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .max(1);

    let note = item
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let listed_price_obj = listing.and_then(|l| l.get("price"));
    let listed_price_amount = listed_price_obj
        .and_then(|p| p.get("amount"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0);
    let raw_currency_slug = listed_price_obj
        .and_then(|p| p.get("currency"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let is_sentinel_price = is_waystone_sentinel_currency(raw_currency_slug)
        || parse_sentinel_tag(&tab_name)
            .map(|(_, c)| is_waystone_sentinel_currency(&c))
            .unwrap_or(false);

    let listed_price_currency = if raw_currency_slug.is_empty() {
        None
    } else {
        Some(crate::merchant::client::normalize_currency_slug(raw_currency_slug))
    };

    let listed_price_text = match (listed_price_amount, listed_price_currency.as_deref()) {
        (Some(amt), Some(curr)) => format!("{amt} {curr}"),
        _ => note.clone(),
    };

    let item_class = item
        .get("extended")
        .and_then(|e| e.get("category"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let category = infer_item_category(&item_class, &rarity, &name, &base_type);

    let rich = RichItemMetadata {
        tooltip_state: None,
        item_class,
        rarity: rarity.clone(),
        name: name.clone(),
        base_type: base_type.clone(),
        category: category.clone(),
        stack_size,
        max_stack_size: item.get("maxStackSize").and_then(Value::as_i64),
        item_level: item
            .get("ilvl")
            .and_then(Value::as_i64)
            .map(|v| v as i32),
        quality: None,
        corrupted: item.get("corrupted").and_then(Value::as_bool).unwrap_or(false),
        properties: format_poe_kv_array(item.get("properties")),
        requirements: format_poe_kv_array(item.get("requirements")),
        enchant_mods: extract_str_array(item.get("enchantMods")),
        rune_mods: extract_str_array(item.get("runeMods")),
        implicit_mods: extract_str_array(item.get("implicitMods")),
        fractured_mods: extract_str_array(item.get("fracturedMods")),
        explicit_mods: extract_str_array(item.get("explicitMods")),
        crafted_mods: extract_str_array(item.get("craftedMods")),
        desecrated_mods: extract_str_array(item.get("desecratedMods")),
        flavour_text: extract_str_array(item.get("flavourText")),
        note: if note.is_empty() { None } else { Some(note.clone()) },
    };

    let fingerprint = entry
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            let mut hasher = Sha256::new();
            hasher.update(format!("{tab_name}|{x}|{y}|{name}|{base_type}|{stack_size}"));
            let d = hasher.finalize();
            format!(
                "slot-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                d[0], d[1], d[2], d[3], d[4], d[5]
            )
        });

    let stash_kind = if is_merchant_listing {
        "merchant".to_string()
    } else {
        "player".to_string()
    };
    let specialty_tab_key = if is_merchant_listing {
        String::new()
    } else {
        infer_specialty_tab_key(&tab_name).unwrap_or("").to_string()
    };

    Some(RawStashItem {
        item_fingerprint: fingerprint,
        tab_name,
        stash_kind,
        specialty_tab_key,
        x,
        y,
        w,
        h,
        name,
        base_type,
        rarity,
        category,
        icon_url,
        stack_size,
        listed_price_amount,
        listed_price_currency,
        listed_price_text,
        is_sentinel_price,
        is_merchant_listing,
        note,
        item_json: serde_json::to_string(&rich).unwrap_or_else(|_| "{}".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sentinel_tags_and_builds_verified_trade2_queries() {
        assert_eq!(
            parse_sentinel_tag("~price 99 waystone-1"),
            Some((99.0, "waystone-1".to_string()))
        );
        assert_eq!(
            parse_sentinel_tag("~b/o 99 waystone-10"),
            Some((99.0, "waystone-10".to_string()))
        );
        assert_eq!(parse_sentinel_tag("My Public Abyss Tab"), None);
        assert!(is_waystone_sentinel_currency("waystone-1"));
        assert!(is_waystone_sentinel_currency("waystone-10"));
        assert!(!is_waystone_sentinel_currency("divine"));

        let q = build_sentinel_tab_search_payload("Exile#1234", 99.0, "waystone-1");
        assert_eq!(q["query"]["status"]["option"], "any");
        assert_eq!(
            q["query"]["filters"]["trade_filters"]["filters"]["collapse"]["option"],
            "false"
        );
        assert_eq!(
            q["query"]["filters"]["trade_filters"]["filters"]["price"]["option"],
            "waystone-1"
        );
        assert_eq!(
            q["query"]["filters"]["trade_filters"]["filters"]["price"]["min"],
            99.0
        );
        assert_eq!(
            q["query"]["filters"]["trade_filters"]["filters"]["price"]["max"],
            99.0
        );

        let mq = build_account_search_payload("Exile#1234", "securable", None);
        assert_eq!(mq["query"]["status"]["option"], "securable");
        assert_eq!(
            mq["query"]["filters"]["trade_filters"]["filters"]["collapse"]["option"],
            "false"
        );
    }

    #[test]
    fn distinguishes_player_sentinel_from_merchant_instant_buyout_listings() {
        let player_entry = json!({
            "id": "p-1",
            "listing": {
                "stash": { "name": "~price 99 waystone-1", "x": 2, "y": 0 },
                "price": { "type": "~price", "amount": 99, "currency": "waystone-1" },
                "whisper": "@Exile Hi"
            },
            "item": {
                "typeLine": "Omen of the Liege",
                "baseType": "Omen of the Liege",
                "frameType": 5,
                "stackSize": 21
            }
        });
        let p = parse_trade_fetch_entry(&player_entry).expect("player item");
        assert_eq!(p.stash_kind, "player");
        assert_eq!(p.specialty_tab_key, "abyss");
        assert!(p.is_sentinel_price);
        assert!(!p.is_merchant_listing);
        assert_eq!(p.stack_size, 21);

        let merchant_entry = json!({
            "id": "m-1",
            "listing": {
                "stash": { "name": "5", "x": 0, "y": 6 },
                "price": { "type": "~b/o", "amount": 1, "currency": "divine" },
                "fee": 6302
            },
            "item": {
                "name": "Astramentis",
                "typeLine": "Stellar Amulet",
                "baseType": "Stellar Amulet",
                "frameType": 3
            }
        });
        let m = parse_trade_fetch_entry(&merchant_entry).expect("merchant item");
        assert_eq!(m.stash_kind, "merchant");
        assert!(m.is_merchant_listing);
        assert!(!m.is_sentinel_price);
    }
}
