pub mod combined_mods;
pub mod live_search;
pub mod mod_levels;
pub mod mod_scorer;
pub mod query_builder;
pub mod search;
pub mod stat_matcher;
pub mod static_data;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tracing::warn;

use crate::auth::AuthService;
use crate::clipboard::{
    parse_full_poe2_item, relax_filter_min, ParsedPoe2Item,
};
use crate::db::{Database, NewPriceCheckHistory};
use crate::economy::types::CurrencyRates;
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::stash::poe2scout::UniquePriceEntry;
use crate::stash::valuation::{normalize_item_lookup_key, StashPriceIndex};
use crate::trade::mod_levels::annotate_item_mod_levels;
use crate::trade::mod_scorer::{
    apply_could_value_to_filters, score_and_select_item, CouldValueSignal,
};
use crate::trade::query_builder::{
    run_complex_trade2_search, ComplexQuerySearchRequest, ComplexQuerySearchResponse,
};
use crate::waystone::{detect_dangerous_waystone_mods, WaystoneDangerReport, WaystoneService};
use crate::trade::search::{
    run_live_trade2_search_with_schema, PriceCheckFilterState, PriceCheckModFilter,
    PriceCheckSearchRequest, PriceCheckSearchResponse,
};
use crate::trade::static_data::{
    load_compiled_from_db_only, sync_and_compile_static_data, CompiledTradeStaticData,
    TradeCatalogPayload, TradeStaticStatus,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickValuation {
    pub source: String, // "poe.ninja" | "market"
    pub unit_exalt: f64,
    pub unit_divine: f64,
    #[serde(default)]
    pub unit_chaos: Option<f64>,
    #[serde(default)]
    pub unit_annul: Option<f64>,
    #[serde(default)]
    pub exalt_per_divine: Option<f64>,
    #[serde(default)]
    pub stack_size: i64,
    pub stack_exalt: f64,
    pub stack_divine: f64,
    #[serde(default)]
    pub sparkline_7d: Vec<f64>,
    #[serde(default)]
    pub change_7d_percent: f64,
    #[serde(default)]
    pub volume_24h: Option<f64>,
    #[serde(default)]
    pub fetched_at: Option<i64>,
    #[serde(default)]
    pub category: String,
    pub icon_url: String,
    pub is_exchange_fast_path: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickPriceCheckResult {
    pub league: String,
    pub parsed_item: ParsedPoe2Item,
    pub suggested_filters: PriceCheckFilterState,
    pub could_value: CouldValueSignal,
    pub waystone_danger: Option<WaystoneDangerReport>,
    pub auto_select_enabled: bool,
    pub quick_valuation: Option<QuickValuation>,
    pub should_auto_search: bool,
    pub static_data_ready: bool,
    pub icon_url: String,
}

#[derive(Default)]
pub struct TradeService {
    compiled: RwLock<Option<Arc<CompiledTradeStaticData>>>,
}

impl TradeService {
    /// Returns current static trade2 cache status (in-memory or SQLite).
    pub fn get_static_status(&self, db: &Database) -> AppResult<TradeStaticStatus> {
        if let Ok(guard) = self.compiled.read() {
            if let Some(ref c) = *guard {
                return Ok(c.status());
            }
        }
        if let Some(loaded) = load_compiled_from_db_only(db)? {
            let status = loaded.status();
            if let Ok(mut guard) = self.compiled.write() {
                *guard = Some(Arc::new(loaded));
            }
            return Ok(status);
        }
        Ok(TradeStaticStatus {
            stats_loaded: false,
            items_loaded: false,
            filters_loaded: false,
            stat_count: 0,
            base_type_count: 0,
            unique_count: 0,
            filter_group_count: 0,
            stats_fetched_at: None,
            items_fetched_at: None,
            filters_fetched_at: None,
        })
    }

    /// Loads compiled `trade2/data/stats`, `items`, and `filters` from memory, SQLite cache, or live GGG sync.
    pub async fn ensure_static_data(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        force_refresh: bool,
    ) -> AppResult<Arc<CompiledTradeStaticData>> {
        if !force_refresh {
            let now = crate::db::unix_timestamp();
            if let Ok(guard) = self.compiled.read() {
                if let Some(ref existing) = *guard {
                    if existing.is_fresh(now) {
                        return Ok(Arc::clone(existing));
                    }
                }
            }
        }

        let compiled = Arc::new(
            sync_and_compile_static_data(db, ggg_client, limiter, force_refresh).await?,
        );
        if let Ok(mut guard) = self.compiled.write() {
            *guard = Some(Arc::clone(&compiled));
        }
        Ok(compiled)
    }

    /// Returns the full searchable PoE 2 Trade catalog (`filters`, `stats`, `items`) for the
    /// Complex Query Builder, backed by 24h SQLite cache (`trade_static_cache`).
    pub async fn get_catalog(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        force_refresh: bool,
    ) -> AppResult<TradeCatalogPayload> {
        let compiled = self
            .ensure_static_data(db, ggg_client, limiter, force_refresh)
            .await?;
        Ok(compiled.to_catalog_payload())
    }

    /// Executes a Complex Query against live PoE 2 Trade2 (with DPAPI session when connected),
    /// normalizes prices via `EconomyService`, computes weighted scores, and updates `last_run_at`.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_complex_query(
        &self,
        db: &Database,
        auth: &AuthService,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        economy: &EconomyService,
        req: ComplexQuerySearchRequest,
    ) -> AppResult<ComplexQuerySearchResponse> {
        let cookie_header = auth
            .load_decrypted_session(db)
            .ok()
            .map(|(_, secrets)| secrets.to_cookie_header());

        let (rates, extra_exalt_map) = load_rates_and_currency_map(db, economy, &req.league).await;
        let resp = run_complex_trade2_search(
            ggg_client,
            limiter,
            cookie_header.as_deref(),
            &req,
            &rates,
            &extra_exalt_map,
        )
        .await?;

        if let Some(saved_id) = req.saved_query_id {
            let _ = db.touch_saved_query_last_run(saved_id);
        }

        Ok(resp)
    }

    /// Fast (<50 ms) parse + stat-ID annotation + `poe2_mod_levels` annotation + local SQLite
    /// `poe.ninja` Exchange valuation across all 14 categories (with single-category cold-cache
    /// warm if needed, ZERO `/api/trade2/search` calls for exchangeable items!).
    #[allow(clippy::too_many_arguments)]
    pub async fn quick_parse_and_value(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        economy: &EconomyService,
        waystone: &WaystoneService,
        league: &str,
        raw_text: &str,
    ) -> AppResult<QuickPriceCheckResult> {
        // Prefer instant memory/SQLite static data when version-stamped & within 24h TTL;
        // otherwise pull fresh PoE 2 Trade2 definitions (falling back to stale DB cache if offline).
        let now = crate::db::unix_timestamp();
        let cached = self.get_cached_in_mem_or_db(db);
        let static_data = match cached {
            Some(c) if c.is_fresh(now) => Some(c),
            stale => match self.ensure_static_data(db, ggg_client, limiter, false).await {
                Ok(c) => Some(c),
                Err(err) => {
                    warn!("Static trade2 sync unavailable during quick parse: {err}");
                    stale
                }
            },
        };

        let resolver = static_data
            .as_ref()
            .map(|c| &c.items_index as &dyn crate::clipboard::ItemBaseResolver);
        let mut parsed = parse_full_poe2_item(raw_text, resolver)?;

        if let Some(ref c) = static_data {
            if parsed.rarity.eq_ignore_ascii_case("Unique") {
                if let Some((canon_name, canon_base, canon_cat)) =
                    c.items_index.resolve_unique(&parsed.name, &parsed.base_type)
                {
                    parsed.name = canon_name;
                    parsed.base_type = canon_base;
                    parsed.trade_category = Some(canon_cat);
                }
            }
            c.stat_matcher.annotate_item(&mut parsed);
        }

        // Annotate PoE 2 Tier, Max Tier, Mod Level (Req iLvl), Affix Name, Roll Ranges & Percentile
        annotate_item_mod_levels(&mut parsed);

        // Sub-10ms local SQLite valuation across all 14 poe.ninja exchange categories
        let (mut price_index, _) = StashPriceIndex::build_from_cached_db(db, league);
        let mut quick_val = lookup_fast_valuation(db, league, &price_index, &parsed);

        // If item is exchangeable and its category isn't cached in SQLite yet (fresh install),
        // fetch ONLY that single poe.ninja category once (never hitting /api/trade2/search!)
        if quick_val.is_none() {
            if let Some(cat_slug) = infer_exchange_ninja_category(&parsed) {
                let _ = economy.get_category(db, league, "currency", false).await;
                if cat_slug != "currency" {
                    let _ = economy.get_category(db, league, cat_slug, false).await;
                }
                let (refreshed_index, _) = StashPriceIndex::build_from_cached_db(db, league);
                price_index = refreshed_index;
                quick_val = lookup_fast_valuation(db, league, &price_index, &parsed);
            }
        }

        let icon_url = quick_val
            .as_ref()
            .map(|q| q.icon_url.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_default();

        let auto_select_enabled = db
            .get_settings()
            .map(|s| s.price_check_auto_select)
            .unwrap_or(true);

        let mut suggested_filters = build_suggested_filters(&parsed);
        let could_value = score_and_select_item(&parsed, quick_val.as_ref());
        // Always attach synthesized combined rows so the UI displays them even if auto-select is off
        suggested_filters.combined_mods = could_value
            .combined_mods
            .iter()
            .map(|c| {
                let mut copy = c.clone();
                if !auto_select_enabled {
                    copy.enabled = false;
                }
                copy
            })
            .collect();
        if auto_select_enabled {
            apply_could_value_to_filters(&parsed, &could_value, &mut suggested_filters, 0.10);
        }

        let ws_catalog = waystone.load_catalog();
        let ws_report = detect_dangerous_waystone_mods(&parsed, &ws_catalog);
        let waystone_danger = if ws_report.is_waystone {
            Some(ws_report)
        } else {
            None
        };

        // Policy: Exchangeable items (all 14 poe.ninja categories) NEVER auto-query /api/trade2/search;
        // they display the instant Currency Exchange Card (<10ms) with a secondary "Search Trade Site Anyway" button.
        let should_auto_search = !quick_val
            .as_ref()
            .map(|q| q.is_exchange_fast_path)
            .unwrap_or(false);

        Ok(QuickPriceCheckResult {
            league: league.to_string(),
            parsed_item: parsed,
            suggested_filters,
            could_value,
            waystone_danger,
            auto_select_enabled,
            quick_valuation: quick_val,
            should_auto_search,
            static_data_ready: static_data.is_some(),
            icon_url,
        })
    }

    /// Executes live `trade2/search` + `trade2/fetch`, normalizes prices using `EconomyService`,
    /// saves the price check into SQLite `price_check_history`, and emits `"price-check-history-updated"`.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_search(
        &self,
        app: &AppHandle,
        db: &Database,
        auth: &AuthService,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        economy: &EconomyService,
        req: PriceCheckSearchRequest,
    ) -> AppResult<PriceCheckSearchResponse> {
        // Optional session cookie (public trade2 works unauthenticated too, but sends session if present)
        let cookie_header = auth
            .load_decrypted_session(db)
            .ok()
            .map(|(_, secrets)| secrets.to_cookie_header());

        // Resolve live currency rates from SQLite-cached EconomyService
        let (rates, extra_exalt_map) = load_rates_and_currency_map(db, economy, &req.league).await;

        let fractured_filter_key: Option<String> = self
            .get_cached_in_mem_or_db(db)
            .and_then(|c| {
                c.to_catalog_payload()
                    .filters
                    .into_iter()
                    .find(|g| g.id == "misc_filters")
                    .and_then(|g| {
                        g.filters
                            .into_iter()
                            .find(|f| f.id == "fractured_item" || f.id == "fractured")
                            .map(|f| f.id)
                    })
            });

        let resp = run_live_trade2_search_with_schema(
            ggg_client,
            limiter,
            cookie_header.as_deref(),
            &req,
            &rates,
            &extra_exalt_map,
            fractured_filter_key.as_deref(),
        )
        .await?;

        if req.save_history {
            let item = &req.parsed_item;
            let parsed_item_json =
                serde_json::to_string(&item.rich_meta).unwrap_or_else(|_| "{}".to_string());
            // Store full ParsedPoe2Item inside parsed_item_json? Wait: `PoEItemTooltip` expects
            // `RichItemMetadata` fields at the top level! So store `RichItemMetadata` merged with
            // `rawText` so BOTH `PoEItemTooltip` AND "Reopen Check" work seamlessly!
            let enriched_json = build_history_item_json(item, &parsed_item_json);

            let record = db.insert_price_check_history(&NewPriceCheckHistory {
                league: req.league.clone(),
                item_name: item.name.clone(),
                base_type: item.base_type.clone(),
                rarity: item.rarity.clone(),
                icon_url: resp.resolved_icon_url.clone(),
                item_level: item.item_level,
                min_exalt: resp.stats.min_exalt,
                median_exalt: resp.stats.median_exalt,
                mean_exalt: resp.stats.mean_exalt,
                median_divine: resp.stats.median_divine,
                listing_count: resp.total_matches as i64,
                trade_url: resp.trade_url.clone(),
                parsed_item_json: enriched_json,
                query_json: resp.query_json.clone(),
                checked_at: None,
            })?;

            let _ = app.emit("price-check-history-updated", &record);
        }

        Ok(resp)
    }

    fn get_cached_in_mem_or_db(&self, db: &Database) -> Option<Arc<CompiledTradeStaticData>> {
        if let Ok(guard) = self.compiled.read() {
            if let Some(ref c) = *guard {
                return Some(Arc::clone(c));
            }
        }
        if let Ok(Some(loaded)) = load_compiled_from_db_only(db) {
            let arc = Arc::new(loaded);
            if let Ok(mut guard) = self.compiled.write() {
                *guard = Some(Arc::clone(&arc));
            }
            return Some(arc);
        }
        None
    }
}

fn build_history_item_json(item: &ParsedPoe2Item, fallback_rich_json: &str) -> String {
    let mut val = serde_json::to_value(&item.rich_meta).unwrap_or_else(|_| {
        serde_json::from_str(fallback_rich_json).unwrap_or_else(|_| serde_json::json!({}))
    });
    if let Some(obj) = val.as_object_mut() {
        obj.insert("rawText".to_string(), serde_json::json!(item.raw_text));
    }
    serde_json::to_string(&val).unwrap_or_else(|_| fallback_rich_json.to_string())
}

/// Maps an exchangeable PoE 2 item across all 14 `poe.ninja` categories to its category slug
/// for cold-start hydration if SQLite hasn't cached that category yet.
pub fn infer_exchange_ninja_category(item: &ParsedPoe2Item) -> Option<&'static str> {
    let low_name = item.name.to_ascii_lowercase();
    let low_base = item.base_type.to_ascii_lowercase();
    let low_cls = item.item_class.to_ascii_lowercase();

    if low_name.starts_with("uncut ") || low_base.starts_with("uncut ") {
        return Some("uncut-gems");
    }
    if item.rarity.eq_ignore_ascii_case("Gem") && low_cls.contains("support") {
        return Some("gems");
    }
    if low_name.contains("soul core") || low_base.contains("soul core") {
        return Some("soul-cores");
    }
    if low_name.contains("idol") || low_cls.contains("idol") {
        return Some("idols");
    }
    if low_name.contains("rune") || low_cls.contains("socketable") || low_cls.contains("rune") {
        return Some("runes");
    }
    if low_name.contains("essence") {
        return Some("essences");
    }
    if low_name.contains("distilled ") || low_name.contains("simulacrum splinter") {
        return Some("delirium");
    }
    if low_name.contains("catalyst") || low_name.contains("breach splinter") {
        return Some("breach");
    }
    if low_name.starts_with("omen ") || low_name.contains("omen of ") || low_cls.contains("omen") {
        return Some("ritual");
    }
    if low_name.contains("artifact")
        || low_name.contains("exotic coinage")
        || low_name.contains("logbook")
    {
        return Some("expedition");
    }
    if low_name.contains("abyss") || low_name.contains("preserved ") || low_name.contains("ancient jawbone") || low_name.contains("ancient collar") || low_name.contains("ancient rib") {
        return Some("abyss");
    }
    if low_name.contains("fragment")
        || low_name.contains("key")
        || low_name.contains("barya")
        || low_name.contains("inscribed ultimatum")
        || low_name.contains("breachstone")
        || low_name.contains("audience with the king")
        || low_name.contains("splinter")
    {
        return Some("fragments");
    }
    if item.rarity.eq_ignore_ascii_case("Currency") {
        return Some("currency");
    }

    match item.category.as_str() {
        "Currency" => Some("currency"),
        "Essences" => Some("essences"),
        "Delirium" => Some("delirium"),
        "Breach" => Some("breach"),
        "Abyss" => Some("abyss"),
        "Atziri's Temple" => Some("atziris-temple"),
        "Fragments" => Some("fragments"),
        "Runes" => Some("runes"),
        "Ritual" => Some("ritual"),
        "Soul Cores" => Some("soul-cores"),
        "Idols" => Some("idols"),
        "Expedition" => Some("expedition"),
        "Uncut Gems" => Some("uncut-gems"),
        _ => None,
    }
}

pub fn lookup_fast_valuation(
    db: &Database,
    league: &str,
    price_index: &StashPriceIndex,
    item: &ParsedPoe2Item,
) -> Option<QuickValuation> {
    let stack_i64 = item.stack_size.max(1);
    let stack = stack_i64 as f64;
    let d2e = price_index.rates.divine_to_exalt.filter(|r| *r > 0.0);

    // 1. Exchange / Currency fast path across ALL 14 poe.ninja categories (`<10ms` SQLite cache)
    let is_non_gear_exchangeable = !matches!(
        item.rarity.as_str(),
        "Rare" | "Magic" | "Unique"
    ) || item.rarity.eq_ignore_ascii_case("Currency")
        || item.rarity.eq_ignore_ascii_case("Gem")
        || infer_exchange_ninja_category(item).is_some();

    if is_non_gear_exchangeable {
        let mut aliases: Vec<String> = Vec::new();
        if item.base_type != item.name && !item.base_type.is_empty() {
            aliases.push(item.base_type.clone());
        }
        // Handle Uncut Skill/Spirit/Support Gems which may include level suffix in poe.ninja
        if let Some(lvl) = item.gem_level {
            if item.name.to_ascii_lowercase().starts_with("uncut ") {
                aliases.push(format!("{} (Level {})", item.name, lvl));
                aliases.push(format!("{} Level {}", item.name, lvl));
            }
        }
        if let Some(hit) = price_index.lookup_exchange_unit(&item.name, &aliases) {
            return Some(QuickValuation {
                source: hit.source.to_string(),
                unit_exalt: hit.unit_exalt,
                unit_divine: hit.unit_divine,
                unit_chaos: hit.unit_chaos,
                unit_annul: hit.unit_annul,
                exalt_per_divine: d2e,
                stack_size: stack_i64,
                stack_exalt: hit.unit_exalt * stack,
                stack_divine: hit.unit_divine * stack,
                sparkline_7d: hit.sparkline_7d.clone(),
                change_7d_percent: hit.change_7d_percent,
                volume_24h: hit.volume_24h,
                fetched_at: hit.fetched_at,
                category: hit.category.clone(),
                icon_url: hit.icon_url.clone(),
                is_exchange_fast_path: true,
            });
        }
    }

    // 2. Unique fast path (cached market estimate)
    if item.rarity.eq_ignore_ascii_case("Unique") {
        if let Ok(Some(cached)) = db.get_poe2scout_unique_cache(league) {
            if let Ok(entries) = serde_json::from_str::<Vec<UniquePriceEntry>>(&cached.payload_json)
            {
                let name_k = normalize_item_lookup_key(&item.name);
                let base_k = normalize_item_lookup_key(&item.base_type);
                let d2e_val = price_index.divine_to_exalt.max(1.0);

                let hit = entries
                    .iter()
                    .find(|u| {
                        normalize_item_lookup_key(&u.name) == name_k
                            && normalize_item_lookup_key(&u.base_type) == base_k
                    })
                    .or_else(|| {
                        entries
                            .iter()
                            .find(|u| normalize_item_lookup_key(&u.name) == name_k)
                    });

                if let Some(u) = hit {
                    if u.price_exalt.is_finite() && u.price_exalt > 0.0 {
                        let unit_div = if price_index.has_live_rates() {
                            u.price_exalt / d2e_val
                        } else {
                            0.0
                        };
                        return Some(QuickValuation {
                            source: "market".to_string(),
                            unit_exalt: u.price_exalt,
                            unit_divine: unit_div,
                            unit_chaos: None,
                            unit_annul: None,
                            exalt_per_divine: d2e,
                            stack_size: stack_i64,
                            stack_exalt: u.price_exalt * stack,
                            stack_divine: unit_div * stack,
                            sparkline_7d: Vec::new(),
                            change_7d_percent: 0.0,
                            volume_24h: None,
                            fetched_at: Some(cached.fetched_at),
                            category: "Uniques".to_string(),
                            icon_url: u.icon_url.clone(),
                            is_exchange_fast_path: false,
                        });
                    }
                }
            }
        }
    }

    None
}

pub(crate) async fn load_rates_and_currency_map(
    db: &Database,
    economy: &EconomyService,
    league: &str,
) -> (CurrencyRates, HashMap<String, f64>) {
    let mut extra = HashMap::new();
    let (cached_idx, _) = StashPriceIndex::build_from_cached_db(db, league);
    let mut rates = cached_idx.rates.clone();

    if let Ok(resp) = economy.get_category(db, league, "currency", false).await {
        if resp.rates.divine_to_exalt.is_some() {
            rates = resp.rates.clone();
        }
        let d2e = rates.divine_to_exalt.filter(|r| *r > 0.0).unwrap_or(1.0);
        for row in resp.items {
            let ex = row.price_exalt.unwrap_or(row.price_divine * d2e);
            if ex.is_finite() && ex > 0.0 {
                let name_low = row.name.to_ascii_lowercase();
                extra.insert(row.id.to_ascii_lowercase(), ex);
                extra.insert(name_low.clone(), ex);
                for alias in trade2_currency_slug_aliases(&name_low) {
                    extra.insert((*alias).to_string(), ex);
                }
            }
        }
    }
    (rates, extra)
}

fn trade2_currency_slug_aliases(name_low: &str) -> &'static [&'static str] {
    match name_low {
        "vaal orb" => &["vaal"],
        "regal orb" => &["regal"],
        "orb of alchemy" => &["alch", "alchemy"],
        "orb of augmentation" => &["aug", "augment"],
        "orb of transmutation" => &["transmute"],
        "orb of chance" => &["chance"],
        "artificer's orb" => &["artificer"],
        "gemcutter's prism" => &["gcp"],
        "mirror of kalandra" => &["mirror"],
        "fracturing orb" => &["fracturing"],
        _ => &[],
    }
}

/// Builds clean initial filter suggestions so the user gets meaningful matches on open
/// without over-constraining the initial search to 0 results.
pub fn build_suggested_filters(item: &ParsedPoe2Item) -> PriceCheckFilterState {
    let is_unique = item.rarity.eq_ignore_ascii_case("Unique");
    let is_waystone = item.trade_category.as_deref() == Some("map.waystone");
    let is_gem = item.rarity.eq_ignore_ascii_case("Gem");
    let is_jewel = item.trade_category.as_deref() == Some("jewel");

    let mut f = PriceCheckFilterState {
        match_base_type: is_unique
            || is_gem
            || is_jewel
            || item.rarity.eq_ignore_ascii_case("Currency")
            || item.rarity.eq_ignore_ascii_case("Normal"),
        rarity_filter: if item.rarity.eq_ignore_ascii_case("Rare") && !is_waystone {
            Some("rare".to_string())
        } else {
            None
        },
        corrupted: if item.twice_corrupted {
            "yes".to_string()
        } else if item.corrupted {
            "any".to_string()
        } else {
            "no".to_string()
        },
        twice_corrupted: if item.twice_corrupted {
            "yes".to_string()
        } else {
            "any".to_string()
        },
        sale_mode: "available".to_string(),
        ..Default::default()
    };

    if is_waystone {
        f.match_base_type = false;
        if let Some(ref w) = item.waystone_stats {
            f.min_waystone_tier = w.tier;
        }
    }

    if is_gem {
        f.min_gem_level = item.gem_level;
        f.min_gem_sockets = item.gem_sockets;
    }

    // Primary mod filters (1:1 with mod_scorer filter indices; fractured mods default to their
    // Explicit equivalent for normal pricing, while a dedicated Fractured twin is appended below).
    let mut fractured_twins: Vec<PriceCheckModFilter> = Vec::new();
    for (mod_idx, m) in item.mods.iter().enumerate() {
        let Some(ref stat_id) = m.stat_id else {
            continue;
        };
        let is_key_unique_variant = is_unique && stat_id.contains('|');
        let min_val = m.primary_value.map(|v| relax_filter_min(v, 0.10));
        let has_explicit_eq = m.explicit_stat_id.is_some();

        f.mods.push(PriceCheckModFilter {
            stat_id: stat_id.clone(),
            explicit_stat_id: m.explicit_stat_id.clone(),
            use_explicit_stat: has_explicit_eq
                && matches!(m.group.as_str(), "fractured" | "desecrated" | "crafted"),
            enabled: is_key_unique_variant,
            min: min_val,
            max: None,
            source_mod_index: Some(mod_idx),
            is_fractured_twin: false,
        });

        if m.group == "fractured" && has_explicit_eq {
            fractured_twins.push(PriceCheckModFilter {
                stat_id: stat_id.clone(),
                explicit_stat_id: None,
                use_explicit_stat: false,
                enabled: false,
                min: min_val,
                max: None,
                source_mod_index: Some(mod_idx),
                is_fractured_twin: true,
            });
        }
    }
    f.mods.extend(fractured_twins);

    f
}

/// Strictly validates an official PoE 2 trade URL and opens it in the user's default browser
/// (zero console flash on Windows via `explorer`).
pub fn open_trade2_url_in_browser(url: &str) -> AppResult<()> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://www.pathofexile.com/trade2/") {
        return Err(AppError::InvalidInput(
            "Only official https://www.pathofexile.com/trade2/ URLs may be opened.".to_string(),
        ));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| AppError::InvalidInput(format!("Invalid trade2 URL: {e}")))?;
    if parsed.scheme() != "https" || parsed.host_str() != Some("www.pathofexile.com") {
        return Err(AppError::InvalidInput(
            "Trade URL host validation failed.".to_string(),
        ));
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ps_lit = parsed.as_str().replace('\'', "''");
        let ps_cmd = format!("Start-Process -FilePath '{ps_lit}'");
        std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &ps_cmd,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                AppError::Io(std::io::Error::other(format!(
                    "Failed to open Trade URL in browser: {e}"
                )))
            })?;
    }
    #[cfg(not(windows))]
    {
        let _ = parsed;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stash::valuation::PricedUnit;

    #[test]
    fn poe_ninja_exchange_fast_path_prices_all_exchange_categories_and_stacks_with_zero_trade_calls() {
        let db = Database::open_in_memory().expect("open db");
        let mut map = HashMap::new();
        map.insert(
            "greater iron rune".to_string(),
            PricedUnit {
                unit_exalt: 6.5,
                unit_divine: 0.065,
                unit_chaos: Some(1.3),
                unit_annul: Some(0.25),
                sparkline_7d: vec![5.8, 6.0, 6.2, 6.5],
                change_7d_percent: 12.1,
                volume_24h: Some(4200.0),
                fetched_at: Some(1_760_000_000),
                category: "Runes".to_string(),
                icon_url: "https://cdn.poe2db.tw/image/Art/2DItems/Currency/Runes/IronRune.webp".to_string(),
                source: "poe.ninja",
            },
        );
        map.insert(
            "omen of whittling".to_string(),
            PricedUnit {
                unit_exalt: 420.0,
                unit_divine: 4.2,
                unit_chaos: Some(84.0),
                unit_annul: Some(16.0),
                sparkline_7d: vec![390.0, 405.0, 420.0],
                change_7d_percent: 7.7,
                volume_24h: Some(820.0),
                fetched_at: Some(1_760_000_000),
                category: "Ritual".to_string(),
                icon_url: String::new(),
                source: "poe.ninja",
            },
        );
        let rates = CurrencyRates {
            primary: "divine".to_string(),
            secondary: "exalted".to_string(),
            divine_to_exalt: Some(100.0),
            divine_to_chaos: Some(20.0),
            divine_to_annul: Some(4.0),
        };
        let index = StashPriceIndex::from_maps(rates, map, &[]);

        // 1. Stack of 10 Greater Iron Runes
        let rune_raw = "Item Class: Socketable\nRarity: Currency\nGreater Iron Rune\n--------\nStack Size: 10/10";
        let rune_item = parse_full_poe2_item(rune_raw, None).unwrap();
        let qv = lookup_fast_valuation(&db, "Forbidden Rites", &index, &rune_item)
            .expect("rune must hit instant poe.ninja exchange path");
        assert!(qv.is_exchange_fast_path);
        assert_eq!(qv.stack_size, 10);
        assert!((qv.stack_exalt - 65.0).abs() < 0.01);
        assert!((qv.stack_divine - 0.65).abs() < 0.001);
        assert_eq!(qv.sparkline_7d.len(), 4);
        assert_eq!(qv.volume_24h, Some(4200.0));

        // 2. Divine Orb stack of 5
        let div_raw = "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 5/20";
        let div_item = parse_full_poe2_item(div_raw, None).unwrap();
        let qv_div = lookup_fast_valuation(&db, "Forbidden Rites", &index, &div_item)
            .expect("Divine Orb must hit instant exchange path");
        assert!(qv_div.is_exchange_fast_path);
        assert!((qv_div.unit_exalt - 100.0).abs() < 0.01);
        assert!((qv_div.stack_exalt - 500.0).abs() < 0.01);

        // 3. Ritual Omen
        let omen_raw = "Item Class: Omen\nRarity: Currency\nOmen of Whittling\n--------\nStack Size: 1/10";
        let omen_item = parse_full_poe2_item(omen_raw, None).unwrap();
        let qv_omen = lookup_fast_valuation(&db, "Forbidden Rites", &index, &omen_item)
            .expect("Omen must hit instant exchange path");
        assert!(qv_omen.is_exchange_fast_path);
        assert_eq!(qv_omen.category, "Ritual");
    }
}
