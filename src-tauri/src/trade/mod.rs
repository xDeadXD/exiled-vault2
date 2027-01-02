pub mod combined_mods;
pub mod live_search;
pub mod mod_levels;
pub mod mod_scorer;
pub mod query_builder;
pub mod search;
pub mod stat_families;
pub mod stat_matcher;
pub mod static_data;
pub mod unique_icons;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tracing::warn;

use crate::auth::AuthService;
use crate::clipboard::{
    detect_clipboard_locale, get_locale_profile, global_trade2_search_origin_for_locale,
    is_approved_trade2_host, is_tablet_usage_mod, pick_more_specific_trade_category,
    relax_filter_max, relax_filter_min, unsupported_search_message, ClientLocale,
    GameLanguageSetting, LocaleDetectionResult, ParsedPoe2Item,
};
use crate::db::{Database, NewPriceCheckHistory};
use crate::economy::types::{CurrencyRates, NinjaStashItemOverview};
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::stash::poe2scout::{Poe2ScoutClient, UniquePriceEntry};
use crate::stash::valuation::{normalize_item_lookup_key, StashPriceIndex};
use crate::trade::mod_levels::annotate_item_mod_levels;
use crate::trade::mod_scorer::{
    apply_could_value_to_filters, score_and_select_item_with_known_stats_and_relax,
    CouldValueSignal,
};
use crate::trade::query_builder::{ComplexQuerySearchRequest, ComplexQuerySearchResponse};
use crate::waystone::{detect_dangerous_waystone_mods, WaystoneDangerReport, WaystoneService};
use crate::trade::search::{
    MiscFilterSchemaKeys, PriceCheckFilterState, PriceCheckModFilter, PriceCheckSearchRequest,
    PriceCheckSearchResponse,
};
use crate::trade::static_data::{
    load_compiled_from_db_only_for_locale, sync_and_compile_static_data_for_locale,
    CompiledTradeStaticData, TradeCatalogPayload, TradeStaticStatus, UnidentifiedUniqueCandidate,
};

struct FilterCapabilities {
    misc: HashSet<String>,
    maps: HashSet<String>,
}

impl FilterCapabilities {
    fn from_catalog(catalog: Option<&CompiledTradeStaticData>) -> Self {
        let ids = |group: &str| catalog
            .and_then(|c| c.filters_schema.iter().find(|g| g.id == group))
            .map(|g| g.filters.iter().map(|f| f.id.clone()).collect())
            .unwrap_or_default();
        Self { misc: ids("misc_filters"), maps: ids("map_filters") }
    }

    fn keys(&self) -> MiscFilterSchemaKeys<'_> {
        let available = |key| (self.misc.is_empty() || self.misc.contains(key)).then_some(key);
        MiscFilterSchemaKeys {
            fractured: ["fractured_item", "fractured"].into_iter().find(|key| self.misc.contains(*key)),
            identified: available("identified"),
            unidentified_tier: available("unidentified_tier"),
            supported_map_filters: (!self.maps.is_empty()).then_some(&self.maps),
            supported_misc_filters: Some(&self.misc),
        }
    }
}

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
    #[serde(default)]
    pub supported_misc_filters: HashSet<String>,
    #[serde(default)]
    pub supported_map_filters: HashSet<String>,
    pub league: String,
    pub parsed_item: ParsedPoe2Item,
    pub suggested_filters: PriceCheckFilterState,
    pub could_value: CouldValueSignal,
    pub waystone_danger: Option<WaystoneDangerReport>,
    pub auto_select_enabled: bool,
    pub quick_valuation: Option<QuickValuation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appraisal_sales: Vec<crate::db::AppraisalSale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appraisal_exalt_per_divine: Option<f64>,
    pub exchange_unavailable: bool,
    pub can_use_weighted_sum: bool,
    pub should_auto_search: bool,
    pub static_data_ready: bool,
    pub icon_url: String,
    #[serde(default)]
    pub unidentified_unique_candidates: Vec<UnidentifiedUniqueCandidate>,
    #[serde(default)]
    pub source_locale: ClientLocale,
    #[serde(default = "default_global_market")]
    pub market: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale_warning: Option<String>,
    #[serde(default)]
    pub request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckCandidatesUpdatedPayload {
    pub request_id: String,
    pub league: String,
    pub source_locale: ClientLocale,
    pub revision: u64,
    pub candidates: Vec<UnidentifiedUniqueCandidate>,
}

fn default_global_market() -> String {
    "global".to_string()
}

/// Bounded per-locale static catalog LRU: retains `ClientLocale::En` plus at most 2 recent
/// non-English catalogs so switching game languages never bloats memory or overwrites English.
#[derive(Default)]
struct LocaleStaticLru {
    english: Option<Arc<CompiledTradeStaticData>>,
    recent_other: Vec<(ClientLocale, Arc<CompiledTradeStaticData>)>,
}

impl LocaleStaticLru {
    fn get(&self, locale: ClientLocale) -> Option<Arc<CompiledTradeStaticData>> {
        if locale == ClientLocale::En {
            return self.english.as_ref().map(Arc::clone);
        }
        self.recent_other
            .iter()
            .find(|(loc, _)| *loc == locale)
            .map(|(_, data)| Arc::clone(data))
    }

    fn put(&mut self, locale: ClientLocale, data: Arc<CompiledTradeStaticData>) {
        if locale == ClientLocale::En {
            self.english = Some(data);
            return;
        }
        if let Some(pos) = self.recent_other.iter().position(|(loc, _)| *loc == locale) {
            self.recent_other.remove(pos);
        }
        self.recent_other.push((locale, data));
        while self.recent_other.len() > 2 {
            self.recent_other.remove(0);
        }
    }
}

type StaticFlightOutcome = Result<Arc<CompiledTradeStaticData>, String>;

struct ActiveStaticFlight {
    generation: u64,
    rx: tokio::sync::watch::Receiver<Option<StaticFlightOutcome>>,
}

#[derive(Default)]
pub struct TradeService {
    compiled_by_locale: RwLock<LocaleStaticLru>,
    static_in_flight: Mutex<HashMap<ClientLocale, ActiveStaticFlight>>,
    static_generation_seq: AtomicU64,
    league_warm_in_flight: Mutex<HashMap<String, tokio::sync::watch::Receiver<bool>>>,
    parse_request_seq: AtomicU64,
    candidates_revision_seq: AtomicU64,
    search_seq: AtomicU64,
    active_search: Mutex<Option<(u64, tokio::sync::oneshot::Sender<()>)>>,
}

struct ActiveSearchGuard<'a> {
    service: &'a TradeService,
    seq: u64,
}

impl Drop for ActiveSearchGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.service.active_search.lock() {
            if guard.as_ref().map(|(id, _)| *id) == Some(self.seq) {
                *guard = None;
            }
        }
    }
}

impl TradeService {
    /// Immediately cancels any in-flight interactive Price Check search so stale requests
    /// never hold sockets or overwrite newer results.
    pub fn cancel_active_search(&self) {
        if let Ok(mut guard) = self.active_search.lock() {
            self.search_seq.fetch_add(1, Ordering::SeqCst);
            if let Some((_, tx)) = guard.take() {
                let _ = tx.send(());
            }
        }
    }
    fn begin_search(&self) -> (ActiveSearchGuard<'_>, tokio::sync::oneshot::Receiver<()>) {
        let mut active = self.active_search.lock().unwrap_or_else(|e| e.into_inner());
        let seq = self.search_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = tokio::sync::oneshot::channel();
        if let Some((_, previous)) = active.replace((seq, tx)) {
            let _ = previous.send(());
        }
        (ActiveSearchGuard { service: self, seq }, rx)
    }

    /// Returns current static trade2 cache status for English (in-memory or SQLite).
    pub fn get_static_status(&self, db: &Database) -> AppResult<TradeStaticStatus> {
        self.get_static_status_for_locale(db, ClientLocale::En)
    }

    /// Returns current static trade2 cache status for a concrete locale (in-memory or SQLite).
    pub fn get_static_status_for_locale(
        &self,
        db: &Database,
        locale: ClientLocale,
    ) -> AppResult<TradeStaticStatus> {
        if let Ok(guard) = self.compiled_by_locale.read() {
            if let Some(c) = guard.get(locale) {
                return Ok(c.status());
            }
        }
        if let Some(loaded) = load_compiled_from_db_only_for_locale(db, locale)? {
            let status = loaded.status();
            if let Ok(mut guard) = self.compiled_by_locale.write() {
                guard.put(locale, Arc::new(loaded));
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
            locale,
        })
    }

    /// Loads compiled `trade2/data/stats`, `items`, and `filters` for English.
    pub async fn ensure_static_data(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        force_refresh: bool,
    ) -> AppResult<Arc<CompiledTradeStaticData>> {
        self.ensure_static_data_for_locale(db, ggg_client, limiter, ClientLocale::En, force_refresh)
            .await
    }

    /// Lock-free-across-await singleflight per-locale loader for compiled
    /// `trade2/data/{stats,items,filters}`. Concurrent callers — including overlapping forced
    /// refreshes — share ONE in-flight result per locale, release all locks before awaiting,
    /// clear failed flights immediately, and discard late generations.
    pub async fn ensure_static_data_for_locale(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        locale: ClientLocale,
        force_refresh: bool,
    ) -> AppResult<Arc<CompiledTradeStaticData>> {
        if !force_refresh {
            let now = crate::db::unix_timestamp();
            if let Ok(guard) = self.compiled_by_locale.read() {
                if let Some(existing) = guard.get(locale) {
                    if existing.is_fresh(now) {
                        return Ok(existing);
                    }
                }
            }
        }

        enum FlightRole {
            Join(tokio::sync::watch::Receiver<Option<StaticFlightOutcome>>),
            Owner {
                generation: u64,
                tx: tokio::sync::watch::Sender<Option<StaticFlightOutcome>>,
            },
        }

        let role = {
            let mut map = self
                .static_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = map.get(&locale) {
                FlightRole::Join(existing.rx.clone())
            } else {
                let generation = self.static_generation_seq.fetch_add(1, Ordering::SeqCst) + 1;
                let (tx, rx) = tokio::sync::watch::channel(None);
                map.insert(locale, ActiveStaticFlight { generation, rx });
                FlightRole::Owner { generation, tx }
            }
        };

        match role {
            FlightRole::Join(mut rx) => {
                loop {
                    if let Some(outcome) = rx.borrow().clone() {
                        return outcome.map_err(AppError::Network);
                    }
                    if rx.changed().await.is_err() {
                        return Err(AppError::Network(format!(
                            "Static trade data sync for '{}' was interrupted.",
                            locale.as_str()
                        )));
                    }
                }
            }
            FlightRole::Owner { generation, tx } => {
                struct FlightCleanupGuard<'a> {
                    service: &'a TradeService,
                    locale: ClientLocale,
                    generation: u64,
                    tx: Option<tokio::sync::watch::Sender<Option<StaticFlightOutcome>>>,
                }
                impl Drop for FlightCleanupGuard<'_> {
                    fn drop(&mut self) {
                        if let Ok(mut map) = self.service.static_in_flight.lock() {
                            if map.get(&self.locale).map(|f| f.generation) == Some(self.generation) {
                                map.remove(&self.locale);
                            }
                        }
                        if let Some(tx) = self.tx.take() {
                            let _ = tx.send(Some(Err(
                                "Static trade data sync was cancelled.".to_string()
                            )));
                        }
                    }
                }

                let mut guard = FlightCleanupGuard {
                    service: self,
                    locale,
                    generation,
                    tx: Some(tx),
                };

                let result = sync_and_compile_static_data_for_locale(
                    db,
                    ggg_client,
                    limiter,
                    locale,
                    force_refresh,
                )
                .await
                .map(Arc::new);

                // Remove in-flight entry BEFORE broadcasting outcome so subsequent retries start fresh.
                if let Ok(mut map) = self.static_in_flight.lock() {
                    if map.get(&locale).map(|f| f.generation) == Some(generation) {
                        map.remove(&locale);
                    }
                }

                match result {
                    Ok(compiled) => {
                        let latest_gen = self.static_generation_seq.load(Ordering::SeqCst);
                        if generation >= latest_gen {
                            if let Ok(mut cache) = self.compiled_by_locale.write() {
                                cache.put(locale, Arc::clone(&compiled));
                            }
                        }
                        if let Some(tx) = guard.tx.take() {
                            let _ = tx.send(Some(Ok(Arc::clone(&compiled))));
                        }
                        Ok(compiled)
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        if let Some(tx) = guard.tx.take() {
                            let _ = tx.send(Some(Err(msg)));
                        }
                        Err(err)
                    }
                }
            }
        }
    }

    /// Returns the full searchable PoE 2 Trade catalog (`filters`, `stats`, `items`) for the
    /// Complex Query Builder (defaults to English global market).
    pub async fn get_catalog(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        force_refresh: bool,
    ) -> AppResult<TradeCatalogPayload> {
        self.get_catalog_for_locale(db, ggg_client, limiter, ClientLocale::En, force_refresh)
            .await
    }

    pub async fn get_catalog_for_locale(
        &self,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        locale: ClientLocale,
        force_refresh: bool,
    ) -> AppResult<TradeCatalogPayload> {
        let compiled = self
            .ensure_static_data_for_locale(db, ggg_client, limiter, locale, force_refresh)
            .await?;
        Ok(compiled.to_catalog_payload())
    }

    /// Returns an already-compiled static dataset for `locale` from memory or SQLite without
    /// triggering any outbound HTTP requests.
    pub fn cached_compiled_for_locale(
        &self,
        db: &Database,
        locale: ClientLocale,
    ) -> Option<Arc<CompiledTradeStaticData>> {
        if let Ok(cache) = self.compiled_by_locale.read() {
            if let Some(hit) = cache.get(locale) {
                return Some(hit);
            }
        }
        if let Ok(Some(compiled)) = load_compiled_from_db_only_for_locale(db, locale) {
            let arc = Arc::new(compiled);
            if let Ok(mut cache) = self.compiled_by_locale.write() {
                cache.put(locale, Arc::clone(&arc));
            }
            return Some(arc);
        }
        None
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
        let locale = req.source_locale;
        let compiled = self.cached_compiled_for_locale(db, locale);
        let matcher = compiled.as_ref().map(|c| &c.stat_matcher);
        let dec_comma = get_locale_profile(locale).clipboard.decimal_comma;
        let (resp, harvested_icons) = crate::trade::query_builder::run_complex_trade2_search_with_harvest(
            ggg_client,
            limiter,
            cookie_header.as_deref(),
            &req,
            &rates,
            &extra_exalt_map,
            matcher,
            dec_comma,
        )
        .await?;
        if !harvested_icons.is_empty() {
            unique_icons::persist_unique_icon_observations(
                db,
                "poe2",
                locale,
                &harvested_icons,
                "trade2_complex_query",
            );
        }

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
        auth: &AuthService,
        league: &str,
        raw_text: &str,
    ) -> AppResult<QuickPriceCheckResult> {
        // 1. Detect clipboard item language BEFORE touching any static cache or network!
        let settings = db.get_settings().unwrap_or_default();
        let lang_setting = GameLanguageSetting::from_setting_str(&settings.game_language);
        let source_locale = match detect_clipboard_locale(raw_text, lang_setting) {
            LocaleDetectionResult::Resolved { locale, .. } => locale,
            LocaleDetectionResult::OverrideMismatch { message, .. } => {
                return Err(AppError::InvalidInput(message));
            }
            LocaleDetectionResult::AmbiguousOrMixed { message } => {
                return Err(AppError::InvalidInput(message));
            }
            LocaleDetectionResult::NotAnItem => {
                // Direct friendly InvalidInput BEFORE any cache or network I/O (never unwrap_err!).
                return Err(AppError::InvalidInput(
                    "Clipboard text does not appear to be a Path of Exile 2 item (missing Item Class / Rarity)."
                        .to_string(),
                ));
            }
        };

        let locale_profile = get_locale_profile(source_locale);
        let market = locale_profile.market.as_str().to_string();
        let locale_warning = unsupported_search_message(source_locale);
        let can_search_global = global_trade2_search_origin_for_locale(source_locale).is_some();

        // 2. Load per-locale static catalog ONLY when supported on the global market (never burn
        // network requests for Turkish DNS failures or mismatched Chinese markets).
        let static_data = if can_search_global {
            let now = crate::db::unix_timestamp();
            let cached = self.get_cached_in_mem_or_db_for_locale(db, source_locale);
            match cached {
                Some(c) if c.is_fresh(now) => Some(c),
                stale => match self
                    .ensure_static_data_for_locale(db, ggg_client, limiter, source_locale, false)
                    .await
                {
                    Ok(c) => Some(c),
                    Err(err) => {
                        warn!(
                            "Static trade2 sync unavailable for '{}' during quick parse: {err}",
                            source_locale.as_str()
                        );
                        stale
                    }
                },
            }
        } else {
            None
        };

        let resolver = static_data
            .as_ref()
            .map(|c| &c.items_index as &dyn crate::clipboard::ItemBaseResolver);
        let mut parsed =
            crate::clipboard::parse_full_poe2_item_with_locale(raw_text, resolver, source_locale)?;

        // Sub-10ms local SQLite valuation index (used for currency rates, fast valuation & candidate prices)
        let (mut price_index, _) = StashPriceIndex::build_from_cached_db(db, league);

        let request_id = format!(
            "pc-{}",
            self.parse_request_seq.fetch_add(1, Ordering::SeqCst) + 1
        );

        let mut unidentified_unique_candidates: Vec<UnidentifiedUniqueCandidate> = Vec::new();
        if let Some(ref c) = static_data {
            if parsed.rarity.eq_ignore_ascii_case("Unique") {
                if parsed.unidentified && parsed.name.trim().is_empty() {
                    let mut candidates = c
                        .items_index
                        .uniques_for_base_type_in_league(&parsed.base_type, league);
                    if !candidates.is_empty() {
                        // Instant non-blocking first-paint hydration from persistent sharded SQLite,
                        // audited URL-only manifest, fresh Scout cache, ninja snapshots, & history.
                        hydrate_unidentified_unique_candidates_for_locale(
                            db,
                            league,
                            source_locale,
                            &price_index,
                            &[],
                            &mut candidates,
                        );
                    }
                    if candidates.len() == 1 {
                        let only = &candidates[0];
                        parsed.name = only.name.clone();
                        parsed.disc = only.disc.clone();
                        if parsed.trade_category.is_none() && !only.trade_category.is_empty() {
                            parsed.trade_category = Some(only.trade_category.clone());
                        }
                        parsed.rich_meta.name = parsed.name.clone();
                    }
                    unidentified_unique_candidates = candidates;
                } else if let Some((canon_name, canon_base, canon_cat)) =
                    c.items_index.resolve_unique(&parsed.name, &parsed.base_type)
                {
                    parsed.name = canon_name;
                    parsed.base_type = canon_base;
                    parsed.trade_category = pick_more_specific_trade_category(
                        parsed.trade_category.clone(),
                        Some(canon_cat),
                        !parsed.item_class.trim().is_empty(),
                    );
                }
            }
            c.stat_matcher
                .annotate_item_with_locale(&mut parsed, source_locale);
        }

        // Annotate PoE 2 Tier, Max Tier, Mod Level (Req iLvl), Affix Name, Roll Ranges & Percentile
        annotate_item_mod_levels(&mut parsed);

        // Keep valuation blank for non-English localized item names unless verified English match
        let mut quick_val = if source_locale == ClientLocale::En {
            lookup_fast_valuation(db, league, &price_index, &parsed)
        } else {
            None
        };

        // If item is exchangeable (English) and its category isn't cached in SQLite yet (fresh install),
        // fetch ONLY the inferred poe.ninja category (never hitting /api/trade2/search!)
        if source_locale == ClientLocale::En && quick_val.is_none() {
            if let Some(cat_slug) = infer_exchange_ninja_category(&parsed) {
                // Exchange categories hydrate Currency first, including when its rate has expired.
                let _ = economy.get_category(db, league, cat_slug, false).await;
                let (refreshed_index, _) = StashPriceIndex::build_from_cached_db(db, league);
                price_index = refreshed_index;
                quick_val = lookup_fast_valuation(db, league, &price_index, &parsed);

                // Fallback for newly introduced PoE 2 1.0 stackable currencies whose names don't
                // match a static keyword yet: probe Verisium & Forgemarks once (cached 30 min).
                if price_index.has_live_rates() && quick_val.is_none() && cat_slug == "currency" {
                    let _ = economy.get_category(db, league, "verisium", false).await;
                    let _ = economy.get_category(db, league, "forgemarks", false).await;
                    let (refreshed2, _) = StashPriceIndex::build_from_cached_db(db, league);
                    price_index = refreshed2;
                    quick_val = lookup_fast_valuation(db, league, &price_index, &parsed);
                }
            }
        }

        let icon_url = quick_val
            .as_ref()
            .map(|q| q.icon_url.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                if unidentified_unique_candidates.len() == 1 {
                    let u = &unidentified_unique_candidates[0].icon_url;
                    if !u.is_empty() {
                        return Some(u.clone());
                    }
                }
                None
            })
            .unwrap_or_default();

        let auto_select_enabled = settings.price_check_auto_select;
        let select_scored_mods = auto_select_enabled && !is_normal_base(&parsed);
        let relax_pct = f64::from(settings.price_check_broad_percent.clamp(1, 50)) / 100.0;

        let mut suggested_filters = build_suggested_filters_with_relax(&parsed, relax_pct);
        let known_stat_ids = static_data
            .as_ref()
            .map(|c| c.stat_matcher.known_stat_ids());
        let could_value = score_and_select_item_with_known_stats_and_relax(
            &parsed,
            quick_val.as_ref(),
            known_stat_ids,
            relax_pct,
        );
        // Always attach synthesized combined rows so the UI displays them even if auto-select is off
        suggested_filters.combined_mods = could_value
            .combined_mods
            .iter()
            .map(|c| {
                let mut copy = c.clone();
                if !select_scored_mods {
                    copy.enabled = false;
                }
                copy
            })
            .collect();
        if select_scored_mods {
            apply_could_value_to_filters(&parsed, &could_value, &mut suggested_filters, relax_pct);
        }

        let ws_catalog = waystone.load_catalog();
        let ws_report = detect_dangerous_waystone_mods(&parsed, &ws_catalog);
        let waystone_danger = if ws_report.is_waystone {
            Some(ws_report)
        } else {
            None
        };

        // Policy:
        // - Unsupported locales / separate regional markets NEVER auto-query Trade2.
        // - Exchangeable items (all 16 poe.ninja categories) NEVER auto-query /api/trade2/search.
        // - Unidentified Uniques with 2+ base-type candidates pause on the "Select Item" picker first.
        let awaiting_unique_disambiguation = parsed.rarity.eq_ignore_ascii_case("Unique")
            && parsed.unidentified
            && parsed.name.trim().is_empty()
            && unidentified_unique_candidates.len() > 1;
        let exchange_unavailable = source_locale == ClientLocale::En
            && quick_val.is_none()
            && infer_exchange_ninja_category(&parsed).is_some();
        let should_auto_search = can_search_global
            && static_data.is_some()
            && !exchange_unavailable
            && !awaiting_unique_disambiguation
            && !quick_val
                .as_ref()
                .map(|q| q.is_exchange_fast_path)
                .unwrap_or(false);

        let capabilities = FilterCapabilities::from_catalog(static_data.as_deref());
        let appraisal_sales = if !parsed.unidentified
            && parsed.disc.is_none()
            && matches!(parsed.rarity.as_str(), "Normal" | "Magic" | "Rare" | "Unique")
            && parsed.trade_category.as_deref().is_some_and(|c| {
                c.starts_with("weapon.") || c.starts_with("armour.")
                    || c.starts_with("accessory.") || c.starts_with("jewel")
            })
        {
            let related: Vec<&str> = static_data.as_ref()
                .filter(|_| parsed.rarity == "Rare")
                .into_iter()
                .flat_map(|data| data.items_index.catalog_items())
                .filter(|e| !e.is_unique && e.disc.is_none()
                    && Some(e.trade_category.as_str()) == parsed.trade_category.as_deref()
                    && e.trade_category.contains('.') && e.base_type != parsed.base_type)
                .map(|e| e.base_type.as_str())
                .collect();
            db.appraisal_sales(league, &parsed.base_type, &parsed.rarity, &parsed.name, &related)
                .unwrap_or_else(|err| {
                    warn!("Could not read recent sales for price check: {err}");
                    Vec::new()
                })
        } else {
            Vec::new()
        };
        Ok(QuickPriceCheckResult {
            supported_misc_filters: capabilities.misc,
            supported_map_filters: capabilities.maps,
            league: league.to_string(),
            parsed_item: parsed,
            suggested_filters,
            could_value,
            waystone_danger,
            auto_select_enabled,
            quick_valuation: quick_val,
            appraisal_sales,
            appraisal_exalt_per_divine: price_index.has_live_rates().then_some(price_index.divine_to_exalt),
            exchange_unavailable,
            can_use_weighted_sum: auth.load_decrypted_session(db).is_ok(),
            should_auto_search,
            static_data_ready: static_data.is_some(),
            icon_url,
            unidentified_unique_candidates,
            source_locale,
            market,
            locale_warning,
            request_id,
        })
    }

    /// Builds an official Trade2 JSON payload (including disabled rows & authored combined intent)
    /// for lossless desktop `Price Check -> Edit in Complex Query` handoff via the shared planner.
    pub fn build_complex_query_export_json(
        &self,
        db: &Database,
        req: &PriceCheckSearchRequest,
    ) -> AppResult<String> {
        let catalog = self.get_cached_in_mem_or_db_for_locale(db, req.source_locale);
        let capabilities = FilterCapabilities::from_catalog(catalog.as_deref());
        let misc_keys = capabilities.keys();
        misc_keys.validate(&req.filters)?;
        let payload = crate::trade::search::build_trade2_search_payload_with_options(
            req, false, misc_keys, true,
        );
        Ok(serde_json::to_string(&payload)?)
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
        // Short-circuit unsupported locales / separate regional markets BEFORE loading rates or
        // burning any network/rate-limit budget.
        let Some(search_origin) = global_trade2_search_origin_for_locale(req.source_locale) else {
            return Err(AppError::InvalidInput(
                unsupported_search_message(req.source_locale).unwrap_or_else(|| {
                    "Price Check cannot search this game language on the global league.".to_string()
                }),
            ));
        };

        let catalog = self.get_cached_in_mem_or_db_for_locale(db, req.source_locale);
        let capabilities = FilterCapabilities::from_catalog(catalog.as_deref());
        let misc_schema_keys = capabilities.keys();
        misc_schema_keys.validate(&req.filters)?;

        let (active, mut cancel_rx) = self.begin_search();
        let seq = active.seq;

        // Exact-origin credential isolation: ONLY load the `www.pathofexile.com` session cookie
        // when the target search origin is strictly `https://www.pathofexile.com`.
        let cookie_header = if crate::net::ggg_client::is_www_session_origin(search_origin) {
            auth.load_decrypted_session(db)
                .ok()
                .map(|(_, secrets)| secrets.to_cookie_header())
        } else {
            None
        };

        let (rates, extra_exalt_map) = tokio::select! {
            biased;
            _ = &mut cancel_rx => return Err(AppError::Cancelled),
            rates = load_rates_and_currency_map(db, economy, &req.league) => rates,
        };

        let (resp, harvested_icons) = tokio::select! {
            biased;
            _ = cancel_rx => return Err(AppError::Cancelled),
            res = crate::trade::search::run_live_trade2_search_with_misc_schema_and_harvest(
                ggg_client,
                limiter,
                cookie_header.as_deref(),
                &req,
                &rates,
                &extra_exalt_map,
                misc_schema_keys,
            ) => res?,
        };
        if !harvested_icons.is_empty() {
            unique_icons::persist_unique_icon_observations(
                db,
                "poe2",
                req.source_locale,
                &harvested_icons,
                "trade2_search",
            );
        }

        // Never write stale history if a newer search or explicit cancel superseded this call,
        // or if the search fast-failed due to rate limiting.
        if self.search_seq.load(Ordering::SeqCst) != seq {
            return Err(AppError::Cancelled);
        }

        if req.save_history && !resp.rate_limited {
            let item = &req.parsed_item;
            let parsed_item_json =
                serde_json::to_string(&item.rich_meta).unwrap_or_else(|_| "{}".to_string());
            // Store full ParsedPoe2Item inside parsed_item_json? Wait: `PoEItemTooltip` expects
            // `RichItemMetadata` fields at the top level! So store `RichItemMetadata` merged with
            // `rawText` so BOTH `PoEItemTooltip` AND "Reopen Check" work seamlessly!
            let enriched_json = build_history_item_json(
                item,
                &parsed_item_json,
                req.source_locale,
                get_locale_profile(req.source_locale).market.as_str(),
            );

            let history_name = if !item.name.trim().is_empty() {
                item.name.clone()
            } else if item.unidentified && !item.base_type.trim().is_empty() {
                format!("Unidentified {}", item.base_type.trim())
            } else {
                item.base_type.clone()
            };

            let record = db.insert_price_check_history(&NewPriceCheckHistory {
                league: req.league.clone(),
                item_name: history_name,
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

    fn get_cached_in_mem_or_db_for_locale(
        &self,
        db: &Database,
        locale: ClientLocale,
    ) -> Option<Arc<CompiledTradeStaticData>> {
        if let Ok(guard) = self.compiled_by_locale.read() {
            if let Some(c) = guard.get(locale) {
                return Some(c);
            }
        }
        if let Ok(Some(loaded)) = load_compiled_from_db_only_for_locale(db, locale) {
            let arc = Arc::new(loaded);
            if let Ok(mut guard) = self.compiled_by_locale.write() {
                guard.put(locale, Arc::clone(&arc));
            }
            return Some(arc);
        }
        None
    }

    /// Coalesced non-blocking background warm for `poe2scout` Unique artwork & prices.
    /// Fetches ALL pages across ALL categories (prioritizing an active picker category first),
    /// persists validated icon URLs into sharded SQLite `unique-icons:v1:...` (and full priced
    /// snapshots into `poe2scout_unique_cache` when complete), and optionally emits an idempotent
    /// `"price-check-candidates-updated"` event scoped strictly to `target_window_label`.
    pub fn spawn_league_unique_icon_warm(
        &self,
        app: AppHandle,
        league: String,
        priority_category: Option<&'static str>,
        picker_context: Option<(String, String, ClientLocale, Vec<UnidentifiedUniqueCandidate>)>,
    ) {
        let league_clean = league.trim().to_string();
        if league_clean.is_empty() {
            return;
        }
        let key = league_clean.to_ascii_lowercase();
        enum WarmRole {
            Owner(tokio::sync::watch::Sender<bool>),
            Subscriber(tokio::sync::watch::Receiver<bool>),
        }
        let role = {
            let mut map = self
                .league_warm_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(existing_rx) = map.get(&key) {
                WarmRole::Subscriber(existing_rx.clone())
            } else {
                let (tx, rx) = tokio::sync::watch::channel(false);
                map.insert(key.clone(), rx);
                WarmRole::Owner(tx)
            }
        };

        tauri::async_runtime::spawn(async move {
            use tauri::Manager;
            match role {
                WarmRole::Owner(tx) => {
                    struct WarmCleanupGuard {
                        app: AppHandle,
                        key: String,
                        tx: Option<tokio::sync::watch::Sender<bool>>,
                    }
                    impl Drop for WarmCleanupGuard {
                        fn drop(&mut self) {
                            if let Some(trade) = self.app.try_state::<TradeService>() {
                                let mut map = trade
                                    .league_warm_in_flight
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner());
                                map.remove(&self.key);
                            }
                            if let Some(sender) = self.tx.take() {
                                let _ = sender.send(true);
                            }
                        }
                    }
                    let _guard = WarmCleanupGuard {
                        app: app.clone(),
                        key: key.clone(),
                        tx: Some(tx),
                    };

                    if let Ok(scout) = Poe2ScoutClient::new() {
                        match scout
                            .fetch_categories_paginated(
                                &league_clean,
                                crate::stash::poe2scout::UNIQUE_CATEGORIES,
                                priority_category,
                            )
                            .await
                        {
                            Ok(outcome) if !outcome.entries.is_empty() => {
                                let db = app.state::<Database>();
                                let harvested = unique_icons::harvested_icons_from_scout_entries(
                                    &outcome.entries,
                                );
                                unique_icons::persist_unique_icon_observations(
                                    &db,
                                    "poe2",
                                    ClientLocale::En,
                                    &harvested,
                                    "poe2scout",
                                );
                                if outcome.is_complete {
                                    let priced: Vec<UniquePriceEntry> = outcome
                                        .entries
                                        .iter()
                                        .filter(|e| e.price_exalt.is_finite() && e.price_exalt > 0.0)
                                        .cloned()
                                        .collect();
                                    if !priced.is_empty() {
                                        if let Ok(payload_json) = serde_json::to_string(&priced) {
                                            let _ = db.upsert_poe2scout_unique_cache(
                                                &crate::db::CachedPoe2ScoutUniques {
                                                    league: league_clean.clone(),
                                                    fetched_at: crate::db::unix_timestamp(),
                                                    payload_json,
                                                },
                                            );
                                        }
                                    }
                                }
                            }
                            Ok(_) => {}
                            Err(err) => {
                                warn!("Background poe2scout warm skipped for '{league_clean}': {err}");
                            }
                        }
                    }
                }
                WarmRole::Subscriber(mut rx) => {
                    // Wait for the in-flight warm owner to finish before hydrating so late-opening
                    // pickers receive fresh art and prices instead of racing an empty cache!
                    while !*rx.borrow() {
                        if rx.changed().await.is_err() {
                            break;
                        }
                    }
                }
            }

            if let Some((window_label, request_id, source_locale, mut candidates)) = picker_context
            {
                let db = app.state::<Database>();
                let (price_index, _) = StashPriceIndex::build_from_cached_db(&db, &league_clean);
                hydrate_unidentified_unique_candidates_for_locale(
                    &db,
                    &league_clean,
                    source_locale,
                    &price_index,
                    &[],
                    &mut candidates,
                );
                let revision = app
                    .try_state::<TradeService>()
                    .map(|t| t.candidates_revision_seq.fetch_add(1, Ordering::SeqCst) + 1)
                    .unwrap_or(1);
                let payload = PriceCheckCandidatesUpdatedPayload {
                    request_id,
                    league: league_clean,
                    source_locale,
                    revision,
                    candidates,
                };
                let _ = app.emit_to(&window_label, "price-check-candidates-updated", &payload);
            }
        });
    }
}

pub(crate) fn infer_poe2scout_unique_category(
    trade_category: Option<&str>,
    item_class: &str,
) -> Option<&'static str> {
    let tc = trade_category.unwrap_or("").to_ascii_lowercase();
    let cls = item_class.to_ascii_lowercase();
    if tc == "jewel" || cls.contains("jewel") {
        return Some("jewel");
    }
    if tc.starts_with("accessory")
        || cls.contains("ring")
        || cls.contains("amulet")
        || cls.contains("belt")
    {
        return Some("accessory");
    }
    if tc.starts_with("armour")
        || cls.contains("armour")
        || cls.contains("helmet")
        || cls.contains("boot")
        || cls.contains("glove")
        || cls.contains("shield")
        || cls.contains("buckler")
        || cls.contains("focus")
        || cls.contains("foci")
        || cls.contains("quiver")
    {
        return Some("armour");
    }
    if tc.starts_with("weapon")
        || cls.contains("bow")
        || cls.contains("spear")
        || cls.contains("wand")
        || cls.contains("staff")
        || cls.contains("staves")
        || cls.contains("sceptre")
        || cls.contains("sword")
        || cls.contains("axe")
        || cls.contains("mace")
        || cls.contains("dagger")
        || cls.contains("flail")
        || cls.contains("claw")
        || cls.contains("talisman")
        || cls.contains("trap")
    {
        return Some("weapon");
    }
    if tc.starts_with("flask") || cls.contains("flask") || cls.contains("charm") {
        return Some("flask");
    }
    if tc.starts_with("map") || cls.contains("waystone") || cls.contains("tablet") {
        return Some("map");
    }
    if tc.starts_with("sanctum") || cls.contains("relic") {
        return Some("sanctum");
    }
    None
}

/// Hydrates ordered remote `icon_urls` (plus backward-compatible `icon_url`) AND independent
/// league-specific `price_exalt` / `price_divine` on unidentified Unique candidates using the
/// canonical `unique_icons` pipeline:
/// - Artwork layers: Variant pins -> persistent sharded `unique-icons:v1:...` -> Scout (exact pair /
///   reviewed art-only base alias / unambiguous name) -> audited URL-only `data/unique_icon_urls_poe2.json`
///   -> compatible ninja snapshots / exact history.
/// - Price layers: strictly exact-pair (or unambiguous non-aliased single-variant) league prices;
///   art-only base aliases NEVER transfer prices!
const SCOUT_FRESHNESS_TTL_SECS: i64 = 3600;

pub fn hydrate_unidentified_unique_candidates(
    db: &Database,
    league: &str,
    price_index: &StashPriceIndex,
    extra_scout_entries: &[UniquePriceEntry],
    candidates: &mut [UnidentifiedUniqueCandidate],
) {
    hydrate_unidentified_unique_candidates_for_locale(
        db,
        league,
        ClientLocale::En,
        price_index,
        extra_scout_entries,
        candidates,
    );
}

pub fn hydrate_unidentified_unique_candidates_for_locale(
    db: &Database,
    league: &str,
    source_locale: ClientLocale,
    price_index: &StashPriceIndex,
    extra_scout_entries: &[UniquePriceEntry],
    candidates: &mut [UnidentifiedUniqueCandidate],
) {
    if candidates.is_empty() {
        return;
    }

    let d2e = price_index
        .rates
        .divine_to_exalt
        .filter(|r| r.is_finite() && *r > 0.0);

    // Load persisted icon observations for the exact requested locale (never silently cross locales).
    let persisted = unique_icons::load_all_persisted_icons(db, "poe2", source_locale);

    let mut scout_icon_by_pair: HashMap<(String, String), String> = HashMap::new();
    let mut scout_icon_sets_by_name: HashMap<String, HashSet<String>> = HashMap::new();
    let mut price_by_pair: HashMap<(String, String), (Option<f64>, Option<f64>)> = HashMap::new();

    let mut record_price = |nk: &str, bk: &str, ex_opt: Option<f64>, div_opt: Option<f64>| {
        if bk.is_empty() {
            return;
        }
        let ex = ex_opt.filter(|v| v.is_finite() && *v > 0.0);
        let div = div_opt
            .filter(|v| v.is_finite() && *v > 0.0)
            .or_else(|| ex.and_then(|e| d2e.map(|r| e / r)));
        if ex.is_none() && div.is_none() {
            return;
        }
        let slot = price_by_pair
            .entry((nk.to_string(), bk.to_string()))
            .or_insert((None, None));
        if slot.0.is_none() {
            slot.0 = ex;
        }
        if slot.1.is_none() {
            slot.1 = div;
        }
    };

    let mut ingest_scout = |u: &UniquePriceEntry, accept_price: bool| {
        let nk = unique_icons::normalize_unique_lookup_key(&u.name);
        let bk = unique_icons::normalize_unique_lookup_key(&u.base_type);
        if nk.is_empty() {
            return;
        }
        if let Some(valid_url) = unique_icons::validate_unique_icon_url(&u.icon_url) {
            if !unique_icons::is_inconsistent_upstream_icon(&nk, &bk, &valid_url) {
                if !bk.is_empty() {
                    scout_icon_by_pair
                        .entry((nk.clone(), bk.clone()))
                        .or_insert_with(|| valid_url.clone());
                }
                scout_icon_sets_by_name
                    .entry(nk.clone())
                    .or_default()
                    .insert(valid_url);
            }
        }
        if accept_price {
            let ex = (u.price_exalt.is_finite() && u.price_exalt > 0.0).then_some(u.price_exalt);
            record_price(&nk, &bk, ex, None);
        }
    };

    // 1. SQLite `poe2scout_unique_cache` — require fresh snapshot (<= 1h) for prices!
    let now_ts = crate::db::unix_timestamp();
    if let Ok(Some(cached)) = db.get_poe2scout_unique_cache(league) {
        let is_fresh = now_ts.saturating_sub(cached.fetched_at) <= SCOUT_FRESHNESS_TTL_SECS;
        if let Ok(entries) = serde_json::from_str::<Vec<UniquePriceEntry>>(&cached.payload_json) {
            for u in &entries {
                ingest_scout(u, is_fresh);
            }
        }
    }
    // 1B. Optional caller-provided fresh Scout entries
    for u in extra_scout_entries {
        ingest_scout(u, true);
    }

    let mut scout_unambiguous_by_name: HashMap<String, String> = HashMap::new();
    for (nk, set) in scout_icon_sets_by_name {
        if set.len() == 1 {
            if let Some(only) = set.into_iter().next() {
                scout_unambiguous_by_name.insert(nk, only);
            }
        }
    }

    // 2. SQLite `economy_snapshots` (compatible ninja snapshots) + `price_check_history`
    let mut extra_icon_by_pair: HashMap<(String, String), String> = HashMap::new();
    let mut extra_icon_sets_by_name: HashMap<String, HashSet<String>> = HashMap::new();

    if let Ok(snaps) = db.list_economy_snapshots_for_league(league) {
        for snap in snaps {
            if snap.category.starts_with("stash:") {
                if let Ok(stash_ov) =
                    serde_json::from_str::<NinjaStashItemOverview>(&snap.payload_json)
                {
                    for line in stash_ov.lines {
                        let nk = unique_icons::normalize_unique_lookup_key(&line.name);
                        let bk = unique_icons::normalize_unique_lookup_key(
                            line.base_type.as_deref().unwrap_or(""),
                        );
                        if nk.is_empty() {
                            continue;
                        }
                        if let Some(valid_url) = unique_icons::validate_unique_icon_url(&line.icon)
                        {
                            if !unique_icons::is_inconsistent_upstream_icon(&nk, &bk, &valid_url) {
                                if !bk.is_empty() {
                                    extra_icon_by_pair
                                        .entry((nk.clone(), bk.clone()))
                                        .or_insert_with(|| valid_url.clone());
                                }
                                extra_icon_sets_by_name
                                    .entry(nk.clone())
                                    .or_default()
                                    .insert(valid_url);
                            }
                        }
                        let div = line.divine_value.filter(|v| v.is_finite() && *v > 0.0);
                        let ex = line
                            .exalted_value
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .or_else(|| div.and_then(|d| d2e.map(|r| d * r)));
                        record_price(&nk, &bk, ex, div);
                    }
                }
            }
        }
    }

    if let Ok(history) = db.list_price_check_history(None, None, 200) {
        for row in history {
            if row.rarity.eq_ignore_ascii_case("Unique") && !row.icon_url.trim().is_empty() {
                let nk = unique_icons::normalize_unique_lookup_key(&row.item_name);
                let bk = unique_icons::normalize_unique_lookup_key(&row.base_type);
                if nk.is_empty() || bk.is_empty() {
                    continue;
                }
                if let Some(valid_url) = unique_icons::validate_unique_icon_url(&row.icon_url) {
                    if !unique_icons::is_inconsistent_upstream_icon(&nk, &bk, &valid_url) {
                        extra_icon_by_pair
                            .entry((nk.clone(), bk))
                            .or_insert_with(|| valid_url.clone());
                        extra_icon_sets_by_name
                            .entry(nk)
                            .or_default()
                            .insert(valid_url);
                    }
                }
            }
        }
    }

    let mut extra_unambiguous_by_name: HashMap<String, String> = HashMap::new();
    for (nk, set) in extra_icon_sets_by_name {
        if set.len() == 1 {
            if let Some(only) = set.into_iter().next() {
                extra_unambiguous_by_name.insert(nk, only);
            }
        }
    }

    // Apply ordered icon_urls + independent exact-pair prices onto each candidate
    for cand in candidates.iter_mut() {
        let nk = unique_icons::normalize_unique_lookup_key(&cand.name);
        let bk = unique_icons::normalize_unique_lookup_key(&cand.base_type);

        let ordered_urls = unique_icons::resolve_ordered_unique_icon_urls(
            &cand.name,
            &cand.base_type,
            cand.disc.as_deref(),
            &persisted,
            &scout_icon_by_pair,
            &scout_unambiguous_by_name,
            &extra_icon_by_pair,
            &extra_unambiguous_by_name,
        );
        if !ordered_urls.is_empty() {
            cand.icon_url = ordered_urls[0].clone();
            cand.icon_urls = ordered_urls;
        }

        // Strict fresh exact `(name, base)` pair pricing ONLY — NEVER borrow a price from another
        // base (e.g. Grand Spectrum Ruby must NEVER lend its price to Sapphire), art alias, or
        // non-default discriminator variant. Unknown prices stay blank (`None`).
        let is_legacy_or_disc = cand
            .disc
            .as_deref()
            .is_some_and(|d| !d.trim().is_empty());
        let exact_price = if is_legacy_or_disc {
            None
        } else {
            price_by_pair.get(&(nk.clone(), bk.clone())).copied()
        };
        if let Some((ex_opt, div_opt)) = exact_price {
            if cand.price_exalt.is_none() {
                cand.price_exalt = ex_opt;
            }
            if cand.price_divine.is_none() {
                cand.price_divine = div_opt;
            }
        }
    }
}

fn build_history_item_json(
    item: &ParsedPoe2Item,
    fallback_rich_json: &str,
    source_locale: ClientLocale,
    market: &str,
) -> String {
    let mut val = serde_json::to_value(&item.rich_meta).unwrap_or_else(|_| {
        serde_json::from_str(fallback_rich_json).unwrap_or_else(|_| serde_json::json!({}))
    });
    if let Some(obj) = val.as_object_mut() {
        obj.insert("rawText".to_string(), serde_json::json!(item.raw_text));
        obj.insert(
            "sourceLocale".to_string(),
            serde_json::json!(source_locale.as_str()),
        );
        obj.insert("market".to_string(), serde_json::json!(market));
    }
    serde_json::to_string(&val).unwrap_or_else(|_| fallback_rich_json.to_string())
}

/// Returns true when the parsed item is clearly equipment/gear/map/flask/jewel rather than a
/// stackable exchange commodity (v1.1.8 §4.7). Prevents `Enriched Bloodstone Amulet`,
/// `Runemastered`/`Runeforged` gear, `Abyssus`, `Aegis Aurora`, and similar gear from ever
/// diverting onto exchange categories!
pub fn is_equipment_item(item: &ParsedPoe2Item) -> bool {
    if let Some(ref tc) = item.trade_category {
        let t = tc.trim().to_ascii_lowercase();
        if t.starts_with("armour.")
            || t.starts_with("weapon.")
            || t.starts_with("accessory.")
            || t.starts_with("flask.")
            || t.starts_with("map.")
            || t.starts_with("sanctum.")
            || matches!(
                t.as_str(),
                "armour" | "weapon" | "accessory" | "flask" | "jewel" | "map" | "sanctum"
            )
        {
            return true;
        }
    }
    let low_cls = item.item_class.trim().to_ascii_lowercase();
    if low_cls.contains("armour")
        || low_cls.contains("helmet")
        || low_cls.contains("glove")
        || low_cls.contains("boot")
        || low_cls.contains("shield")
        || low_cls.contains("buckler")
        || low_cls.contains("focus")
        || low_cls.contains("foci")
        || low_cls.contains("quiver")
        || low_cls.contains("ring")
        || low_cls.contains("amulet")
        || low_cls.contains("belt")
        || low_cls.contains("jewel")
        || low_cls.contains("flask")
        || low_cls.contains("charm")
        || low_cls.contains("sword")
        || low_cls.contains("axe")
        || low_cls.contains("mace")
        || low_cls.contains("dagger")
        || low_cls.contains("claw")
        || low_cls.contains("bow")
        || low_cls.contains("crossbow")
        || low_cls.contains("staff")
        || low_cls.contains("staves")
        || low_cls.contains("wand")
        || low_cls.contains("sceptre")
        || low_cls.contains("spear")
        || low_cls.contains("flail")
        || low_cls.contains("talisman")
        || (low_cls.contains("trap") && !low_cls.contains("gem"))
        || low_cls.contains("waystone")
        || low_cls.contains("tablet")
        || low_cls.contains("relic")
    {
        return true;
    }
    if matches!(item.rarity.as_str(), "Unique" | "Rare" | "Magic")
        && !item.rarity.eq_ignore_ascii_case("Currency")
        && !item.rarity.eq_ignore_ascii_case("Gem")
    {
        return true;
    }
    matches!(
        item.category.as_str(),
        "Weapons" | "Armour" | "Accessories" | "Jewels" | "Flasks" | "Waystones" | "Uniques"
    )
}

/// Maps an exchangeable PoE 2 item across all 16 `poe.ninja` categories to its category slug
/// for cold-start hydration if SQLite hasn't cached that category yet.
/// Equipment and ordinary non-lineage support gems return `None` so they route cleanly to Trade2!
pub fn infer_exchange_ninja_category(item: &ParsedPoe2Item) -> Option<&'static str> {
    if is_equipment_item(item) {
        return None;
    }

    let low_name = item.name.trim().to_ascii_lowercase();
    let low_base = item.base_type.trim().to_ascii_lowercase();
    let low_cls = item.item_class.trim().to_ascii_lowercase();

    if low_name.starts_with("uncut ") || low_base.starts_with("uncut ") {
        return Some("uncut-gems");
    }
    // Ordinary Support Gems (`Scattered Fragments`, `Toxic Residue`) are NOT on poe.ninja's
    // `LineageSupportGems` exchange feed; only explicit Lineage supports infer `"gems"` here
    // (cached Lineage Support Gems still resolve via exact membership in `lookup_fast_valuation`).
    if item.rarity.eq_ignore_ascii_case("Gem") || low_cls.contains("gem") {
        if low_cls.contains("lineage") || low_name.contains("lineage") {
            return Some("gems");
        }
        return None;
    }
    if low_name.contains("verisium")
        || low_base.contains("verisium")
        || low_name.contains("alloy")
        || low_base.contains("alloy")
        || low_name.contains("starlit ore")
        || low_base.contains("starlit ore")
        || low_name.contains("crest of the ")
        || low_base.contains("crest of the ")
    {
        return Some("verisium");
    }
    if low_name.contains("bloodvial")
        || low_base.contains("bloodvial")
        || low_name.contains("bloodstone")
        || low_base.contains("bloodstone")
        || low_name.contains("forgemark")
        || low_name.contains("crimson iron")
        || low_name.contains("sanguine iron")
        || low_name.contains("sovereign iron")
        || low_name.contains("crimson copper")
        || low_name.contains("crimson silver")
        || low_name.contains("crimson leather")
        || low_name.contains("scarlet hide")
        || low_name.contains("incurable hide")
        || low_name.contains("undying hide")
        || low_name.contains("vermilion gold")
        || low_name.contains("auric gold")
        || low_name.contains("eternal gold")
    {
        return Some("forgemarks");
    }
    if low_name.contains("soul core") || low_base.contains("soul core") {
        return Some("soul-cores");
    }
    if low_name.contains("idol") || low_base.contains("idol") || low_cls.contains("idol") {
        return Some("idols");
    }
    if (low_name.contains("rune") || low_base.contains("rune") || low_cls.contains("socketable") || low_cls.contains("rune"))
        && !low_name.contains("runemastered")
        && !low_base.contains("runemastered")
        && !low_name.contains("runeforged")
        && !low_base.contains("runeforged")
    {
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
        || low_name.contains("blazing flux")
        || low_name.contains("chilling flux")
        || low_name.contains("crackling flux")
        || low_name.contains("void flux")
        || low_name.contains("perfect flux")
        || low_name.contains("thaumaturgic flux")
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
        "Verisium & Alloys" | "Verisium" => Some("verisium"),
        "Forgemarks" => Some("forgemarks"),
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
    let d2e = price_index.rates.divine_to_exalt.filter(|r| r.is_finite() && *r > 0.0);

    // 1. Exchange / Currency fast path across ALL 14 poe.ninja categories (`<10ms` SQLite cache)
    let is_non_gear_exchangeable = !is_equipment_item(item)
        && (!matches!(item.rarity.as_str(), "Rare" | "Magic" | "Unique")
            || item.rarity.eq_ignore_ascii_case("Currency")
            || item.rarity.eq_ignore_ascii_case("Gem")
            || infer_exchange_ninja_category(item).is_some());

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

    // 2. Unique fast path (cached market estimate; requires a resolved Unique name and exact base match)
    let has_disc = item.disc.as_deref().is_some_and(|d| !d.trim().is_empty());
    if item.rarity.eq_ignore_ascii_case("Unique") && !item.name.trim().is_empty() && !has_disc {
        if let Ok(Some(cached)) = db.get_poe2scout_unique_cache(league) {
            if let Ok(entries) = serde_json::from_str::<Vec<UniquePriceEntry>>(&cached.payload_json)
            {
                let name_k = normalize_item_lookup_key(&item.name);
                let base_k = normalize_item_lookup_key(&item.base_type);
                let d2e_val = price_index.divine_to_exalt;

                // Never borrow a price from another base when an explicit base_type is present!
                let hit = if !base_k.is_empty() {
                    entries.iter().find(|u| {
                        normalize_item_lookup_key(&u.name) == name_k
                            && normalize_item_lookup_key(&u.base_type) == base_k
                    })
                } else {
                    let matching: Vec<&UniquePriceEntry> = entries
                        .iter()
                        .filter(|u| normalize_item_lookup_key(&u.name) == name_k)
                        .collect();
                    if matching.len() == 1 {
                        Some(matching[0])
                    } else {
                        None
                    }
                };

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
    let mut rates = CurrencyRates::default();

    let mut populate_from_rows = |rows: &[crate::economy::types::EconomyItemRow], d2e: f64| {
        for row in rows {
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
    };

    if let Ok(resp) = economy.get_category(db, league, "currency", false).await {
        if !resp.is_stale {
            if let Some(d2e) = resp
                .rates
                .divine_to_exalt
                .filter(|r| r.is_finite() && *r > 0.0)
            {
                rates = resp.rates;
                populate_from_rows(&resp.items, d2e);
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
        "artificer's orb" => &["artificer", "artificers"],
        "gemcutter's prism" => &["gcp"],
        "mirror of kalandra" => &["mirror"],
        "fracturing orb" => &["fracturing", "fracturing-orb"],
        "greater exalted orb" => &["greater-exalted-orb", "greater-exalted"],
        "perfect exalted orb" => &["perfect-exalted-orb", "perfect-exalted"],
        "greater chaos orb" => &["greater-chaos-orb", "greater-chaos"],
        "perfect chaos orb" => &["perfect-chaos-orb", "perfect-chaos"],
        "greater regal orb" => &["greater-regal-orb", "greater-regal"],
        "perfect regal orb" => &["perfect-regal-orb", "perfect-regal"],
        "hinekora's lock" => &["hinekoras-lock", "hinekora-lock"],
        _ => &[],
    }
}

/// Returns `true` when the item's exact base type itself carries distinct market value
/// (so Trade2 should default to `type: <base_type>` rather than broadening to the whole class).
pub fn is_value_bearing_base_type(item: &ParsedPoe2Item) -> bool {
    let is_waystone = item.trade_category.as_deref() == Some("map.waystone");
    if is_waystone {
        return false;
    }
    if item.rarity.eq_ignore_ascii_case("Unique")
        || item.rarity.eq_ignore_ascii_case("Gem")
        || item.rarity.eq_ignore_ascii_case("Currency")
        || item.rarity.eq_ignore_ascii_case("Normal")
        || item.unidentified
    {
        return true;
    }
    if matches!(
        item.trade_category.as_deref(),
        Some("jewel" | "map.tablet")
    ) {
        return true;
    }
    if is_exceptional_crafting_base(item) {
        return true;
    }
    let base_low = item.base_type.trim().to_ascii_lowercase();
    matches!(
        base_low.as_str(),
        "breach ring"
            | "stellar amulet"
            | "solar amulet"
            | "gold ring"
            | "gold amulet"
            | "heavy belt"
            | "utility belt"
            | "gemini bow"
            | "dualstring bow"
    ) || base_low.starts_with("runeforged ")
        || base_low.starts_with("runemastered ")
}

/// Returns `true` for non-unique, uncorrupted Normal/Magic crafting bases carrying exceptional
/// quality (`>20%`), extra augment sockets, or an `Exceptional ` prefix.
pub fn is_exceptional_crafting_base(item: &ParsedPoe2Item) -> bool {
    if item.corrupted
        || item.twice_corrupted
        || !matches!(item.rarity.as_str(), "Normal" | "Magic")
    {
        return false;
    }
    let has_exceptional_q = item.quality.unwrap_or(0) > 20;
    let has_exceptional_name = item
        .name
        .trim()
        .to_ascii_lowercase()
        .starts_with("exceptional ");
    let extra_sockets = has_extra_augment_sockets_for_base(item);
    has_exceptional_q || has_exceptional_name || extra_sockets
}

fn has_extra_augment_sockets_for_base(item: &ParsedPoe2Item) -> bool {
    let s = item.sockets.unwrap_or(0);
    if s == 0 {
        return false;
    }
    let tc = item.trade_category.as_deref().unwrap_or("");
    let is_three_socket_base = matches!(
        tc,
        "armour.chest"
            | "weapon.spear"
            | "weapon.bow"
            | "weapon.crossbow"
            | "weapon.warstaff"
            | "weapon.staff"
            | "weapon.twosword"
            | "weapon.twoaxe"
            | "weapon.twomace"
            | "weapon.trap"
            | "weapon.talisman"
    );
    if is_three_socket_base {
        s >= 3
    } else {
        s >= 2
    }
}

/// Computes polarity-correct `(min, max)` bounds for a modifier:
/// - Standard positive/direct mods constrain `min` (relaxed downward).
/// - Polarity-inverted (`reduced` / `less`) mods carry a negative `primary_value` (e.g. `-55` for
///   `55% reduced Poison Duration` matching `#% increased Poison Duration`), where a BETTER roll is
///   more negative — so they MUST constrain `max` (relaxed upward toward 0, e.g. `-49`), NEVER `min`!
pub fn relaxed_bounds_for_mod(
    primary_value: Option<f64>,
    negated: bool,
    discrete_exact: bool,
    relax_pct: f64,
) -> (Option<f64>, Option<f64>) {
    let Some(val) = primary_value.filter(|v| v.is_finite()) else {
        return (None, None);
    };
    if negated && val < 0.0 {
        let bound = if discrete_exact || relax_pct <= 0.0 {
            val
        } else {
            relax_filter_max(val, relax_pct)
        };
        (None, Some(bound))
    } else {
        let bound = if discrete_exact || relax_pct <= 0.0 {
            val
        } else {
            relax_filter_min(val, relax_pct)
        };
        (Some(bound), None)
    }
}

fn is_normal_base(item: &ParsedPoe2Item) -> bool {
    item.rarity.eq_ignore_ascii_case("Normal")
        && !matches!(item.trade_category.as_deref(), Some("map.waystone" | "map.tablet"))
}

/// Builds clean initial filter suggestions so the user gets meaningful matches on open
/// without over-constraining the initial search to 0 results.
pub fn build_suggested_filters(item: &ParsedPoe2Item) -> PriceCheckFilterState {
    build_suggested_filters_with_relax(item, 0.10)
}

/// Same as `build_suggested_filters`, relaxing numeric floors by the caller's configured Broad
/// tolerance (`relax_pct`) while always keeping discrete tablet usage counts exact.
pub fn build_suggested_filters_with_relax(
    item: &ParsedPoe2Item,
    relax_pct: f64,
) -> PriceCheckFilterState {
    let is_unique = item.rarity.eq_ignore_ascii_case("Unique");
    let is_waystone = item.trade_category.as_deref() == Some("map.waystone");
    let is_gem = item.rarity.eq_ignore_ascii_case("Gem");
    let rarity = item.rarity.to_ascii_lowercase();

    let mut f = PriceCheckFilterState {
        match_base_type: is_value_bearing_base_type(item),
        rarity_filter: (!is_waystone && matches!(rarity.as_str(), "normal" | "magic" | "rare" | "unique"))
            .then_some(rarity),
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
        identified: if item.unidentified {
            "no".to_string()
        } else {
            "any".to_string()
        },
        min_unidentified_tier: if item.unidentified {
            item.unidentified_tier
        } else {
            None
        },
        sale_mode: "available".to_string(),
        ..Default::default()
    };

    if is_normal_base(item) {
        f.min_quality = item.quality;
        f.min_sockets = item.sockets;
        f.min_item_level = item.item_level.filter(|&level| level > 0);
    } else if is_exceptional_crafting_base(item) {
        f.min_quality = item.quality.filter(|&q| q > 20);
        if has_extra_augment_sockets_for_base(item) {
            f.min_sockets = item.sockets;
        }
        f.min_item_level = item.item_level.filter(|&ilvl| ilvl >= 81);
    }

    if is_waystone {
        f.match_base_type = false;
        if let Some(ref w) = item.waystone_stats {
            f.min_waystone_tier = w.tier;
        }
    }

    if is_gem {
        f.min_gem_level = item.gem_level.filter(|&l| l >= 15);
        f.min_gem_sockets = item.gem_sockets.filter(|&s| s >= 3);
        f.min_quality = item.quality.filter(|&q| q >= 15);
    }

    // Primary mod filters (1:1 with mod_scorer filter indices; fractured mods default to their
    // Explicit equivalent for normal pricing, while dedicated Fractured twins and unresolved
    // ambiguous rows are appended below so filter indices stay 1:1).
    let mut fractured_twins: Vec<PriceCheckModFilter> = Vec::new();
    let mut ambiguous_rows: Vec<PriceCheckModFilter> = Vec::new();
    for (mod_idx, m) in item.mods.iter().enumerate() {
        let Some(ref stat_id) = m.stat_id else {
            if !m.ambiguous_matches.is_empty() {
                ambiguous_rows.push(PriceCheckModFilter {
                    stat_id: String::new(),
                    explicit_stat_id: None,
                    use_explicit_stat: false,
                    enabled: false,
                    min: None,
                    max: None,
                    option: None,
                    value_capability: crate::clipboard::StatValueCapability::PresenceOnly,
                    ambiguous_matches: m.ambiguous_matches.clone(),
                    stat_options: Vec::new(),
                    source_mod_index: Some(mod_idx),
                    is_fractured_twin: false,
                });
            }
            continue;
        };
        let is_key_unique_variant = is_unique
            && (stat_id.contains('|')
                || crate::trade::stat_matcher::is_headhunter_stealing_enchant_id(stat_id));
        let numeric_allowed = matches!(
            m.value_capability,
            crate::clipboard::StatValueCapability::Numeric
                | crate::clipboard::StatValueCapability::NumericAndOption
        );
        let (min_val, max_val) = if numeric_allowed {
            relaxed_bounds_for_mod(
                m.primary_value,
                m.negated,
                is_tablet_usage_mod(item, m) || item.is_vaal_overroll(m),
                relax_pct,
            )
        } else {
            (None, None)
        };
        let default_any_explicit = m.explicit_stat_id.is_some()
            && matches!(m.group.as_str(), "crafted" | "fractured" | "desecrated");
        f.mods.push(PriceCheckModFilter {
            stat_id: stat_id.clone(),
            explicit_stat_id: m.explicit_stat_id.clone(),
            // Default to inclusive `explicit.stat_*` ("Any") whenever available so pricing
            // matches equivalent rolls regardless of crafted/fractured/desecrated origin;
            // origin-specific filtering (`Desecrated` / `Fractured` / `Crafted`) is opt-in
            // (and enabled automatically by the `Crafting Base` preset for fractured bases).
            use_explicit_stat: default_any_explicit,
            enabled: is_key_unique_variant,
            min: min_val,
            max: max_val,
            option: m.matched_option_id.clone(),
            value_capability: m.value_capability,
            ambiguous_matches: Vec::new(),
            stat_options: m.stat_options.clone(),
            source_mod_index: Some(mod_idx),
            is_fractured_twin: false,
        });
    }
    let _ = &mut fractured_twins;
    f.mods.extend(ambiguous_rows);

    f
}

/// Strictly validates an official PoE 2 trade URL and opens it in the user's default browser
/// Validates that `url` is strictly an official HTTPS `www.pathofexile.com/trade2/...` URL
/// (checked AFTER `url::Url::parse` so path-traversal tricks like `/trade2/../logout`,
/// custom ports, and userinfo credentials are rejected).
pub fn validate_trade2_browser_url(url: &str) -> AppResult<url::Url> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err(AppError::InvalidInput(
            "Invalid trade2 URL.".to_string(),
        ));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| AppError::InvalidInput(format!("Invalid trade2 URL: {e}")))?;
    let host_ok = parsed.host_str().is_some_and(is_approved_trade2_host);
    if parsed.scheme() != "https" || !host_ok {
        return Err(AppError::InvalidInput(
            "Only official PoE 2 Trade2 HTTPS URLs may be opened.".to_string(),
        ));
    }
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput(
            "Trade URL credentials or custom ports are not allowed.".to_string(),
        ));
    }
    if !parsed.path().starts_with("/trade2/") {
        return Err(AppError::InvalidInput(
            "Only official https://www.pathofexile.com/trade2/ URLs may be opened.".to_string(),
        ));
    }
    Ok(parsed)
}

/// Opens a validated `https://www.pathofexile.com/trade2/...` URL directly in the user's
/// default browser via Win32 `ShellExecuteW` (zero PowerShell, zero shell interpolation,
/// zero console flash, and preserves long `?q=...` query strings intact).
pub fn open_trade2_url_in_browser(url: &str) -> AppResult<()> {
    let parsed = validate_trade2_browser_url(url)?;

    #[cfg(windows)]
    {
        crate::win32::open_url_with_shell(parsed.as_str()).map_err(|e| {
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
    use crate::clipboard::parse_full_poe2_item;
    use crate::stash::valuation::PricedUnit;

    #[test]
    fn cancellation_during_rate_loading_survives_stale_guard_drop() {
        let service = TradeService::default();
        let (first, mut first_rx) = service.begin_search();
        let (_second, mut second_rx) = service.begin_search();
        first_rx.try_recv().unwrap();
        drop(first);
        service.cancel_active_search();
        second_rx.try_recv().unwrap();
    }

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

    #[test]
    fn unidentified_suggested_filters_and_remote_candidate_hydration() {
        use crate::db::{CachedEconomySnapshot, CachedPoe2ScoutUniques};

        let db = Database::open_in_memory().expect("open db");
        let league = "Conquerors of Wraeclast";

        // 1. Suggested filters on Unidentified Unique Diamond -> identified="no", min_item_level=None!
        let unid_diamond = parse_full_poe2_item(
            "Item Class: Jewels\nRarity: Unique\nDiamond\n--------\nItem Level: 84\n--------\nUnidentified",
            None,
        )
        .unwrap();
        let f_unid_u = build_suggested_filters(&unid_diamond);
        assert_eq!(f_unid_u.identified, "no");
        assert_eq!(f_unid_u.min_item_level, None, "Uniques must not pre-fill minItemLevel");
        assert_eq!(f_unid_u.rarity_filter.as_deref(), Some("unique"));

        // 2. Suggested filters on Unidentified Tier 5 Rare -> identified="no", min_unidentified_tier=Some(5)
        let unid_rare = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nSapphire Ring (Tier 5)\n--------\nItem Level: 81\n--------\nUnidentified",
            None,
        )
        .unwrap();
        let f_unid_r = build_suggested_filters(&unid_rare);
        assert_eq!(f_unid_r.identified, "no");
        assert_eq!(f_unid_r.min_unidentified_tier, Some(5));
        assert_eq!(f_unid_r.rarity_filter.as_deref(), Some("rare"));
        assert!(f_unid_r.match_base_type);

        // 3. Layered candidate hydration: poe2scout SQLite + poe.ninja stash SQLite + cdn.poe2db.tw fallback
        let scout_entries = vec![UniquePriceEntry {
            name: "From Nothing".to_string(),
            base_type: "Diamond".to_string(),
            category: "jewel".to_string(),
            icon_url: "https://web.poecdn.com//gen/image/from_nothing.png".to_string(),
            price_exalt: 120.0,
            quantity: 18,
        }];
        let fresh_ts = crate::db::unix_timestamp();
        db.upsert_poe2scout_unique_cache(&CachedPoe2ScoutUniques {
            league: league.to_string(),
            fetched_at: fresh_ts,
            payload_json: serde_json::to_string(&scout_entries).unwrap(),
        })
        .unwrap();

        let ninja_stash = r#"{
            "lines": [
                {
                    "id": 99,
                    "name": "The Adorned",
                    "icon": "https://assets.poe.ninja/poe2/items/jewels/theadorned.webp",
                    "baseType": "Diamond",
                    "divineValue": 12.5
                }
            ]
        }"#;
        db.upsert_economy_snapshot(&CachedEconomySnapshot {
            league: league.to_string(),
            category: "stash:UniqueJewel".to_string(),
            fetched_at: fresh_ts,
            primary_currency: "divine".to_string(),
            secondary_currency: "chaos".to_string(),
            divine_to_exalt: Some(100.0),
            divine_to_chaos: None,
            divine_to_annul: None,
            payload_json: ninja_stash.to_string(),
        })
        .unwrap();

        let rates = CurrencyRates {
            primary: "divine".to_string(),
            secondary: "exalted".to_string(),
            divine_to_exalt: Some(100.0),
            divine_to_chaos: None,
            divine_to_annul: None,
        };
        let price_index = StashPriceIndex::from_maps(rates, HashMap::new(), &[]);

        let mut candidates = vec![
            UnidentifiedUniqueCandidate {
                name: "Controlled Metamorphosis".to_string(),
                base_type: "Diamond".to_string(),
                trade_category: "jewel".to_string(),
                disc: None,
                icon_url: String::new(),
                icon_urls: Vec::new(),
                price_exalt: None,
                price_divine: None,
            },
            UnidentifiedUniqueCandidate {
                name: "From Nothing".to_string(),
                base_type: "Diamond".to_string(),
                trade_category: "jewel".to_string(),
                disc: None,
                icon_url: String::new(),
                icon_urls: Vec::new(),
                price_exalt: None,
                price_divine: None,
            },
            UnidentifiedUniqueCandidate {
                name: "The Adorned".to_string(),
                base_type: "Diamond".to_string(),
                trade_category: "jewel".to_string(),
                disc: None,
                icon_url: String::new(),
                icon_urls: Vec::new(),
                price_exalt: None,
                price_divine: None,
            },
        ];

        hydrate_unidentified_unique_candidates(&db, league, &price_index, &[], &mut candidates);

        // Controlled Metamorphosis -> audited URL-only manifest (zero hardcoded 3-entry list)
        assert!(
            candidates[0].icon_url.starts_with("https://web.poecdn.com/")
                || candidates[0].icon_url.starts_with("https://cdn.poe2db.tw/"),
            "expected validated manifest URL for Controlled Metamorphosis, got: {}",
            candidates[0].icon_url
        );
        assert!(!candidates[0].icon_urls.is_empty());
        // From Nothing -> poe2scout normalized web.poecdn.com + price (with manifest fallback in icon_urls)
        assert_eq!(
            candidates[1].icon_url,
            "https://web.poecdn.com/gen/image/from_nothing.png"
        );
        assert_eq!(candidates[1].price_exalt, Some(120.0));
        assert_eq!(candidates[1].price_divine, Some(1.2));
        // The Adorned -> manifest + poe.ninja stash assets.poe.ninja in ordered icon_urls + exact price
        assert!(
            candidates[2]
                .icon_urls
                .iter()
                .any(|u| u == "https://assets.poe.ninja/poe2/items/jewels/theadorned.webp"),
            "expected poe.ninja fallback in icon_urls, got: {:?}",
            candidates[2].icon_urls
        );
        assert_eq!(candidates[2].price_divine, Some(12.5));
        assert_eq!(candidates[2].price_exalt, Some(1250.0));
    }

    #[test]
    fn trade2_browser_url_rejects_traversal_and_preserves_long_query() {
        // P1-8: Post-parse path validation blocks /trade2/../logout traversal, ports, and userinfo
        assert!(validate_trade2_browser_url("https://www.pathofexile.com/trade2/../logout").is_err());
        assert!(validate_trade2_browser_url("https://www.pathofexile.com/logout").is_err());
        assert!(validate_trade2_browser_url("http://www.pathofexile.com/trade2/search/poe2/Standard").is_err());
        assert!(validate_trade2_browser_url("https://www.pathofexile.com:8443/trade2/search/poe2/Standard").is_err());
        assert!(validate_trade2_browser_url("https://u:p@www.pathofexile.com/trade2/search/poe2/Standard").is_err());

        // Long ~1,800-char ?q=<encoded_json> Trade2 search URL stays completely intact
        let long_filter_chunk = "%7B%22id%22%3A%22explicit.stat_3299347043%22%2C%22value%22%3A%7B%22min%22%3A80%7D%7D%2C";
        let repeated = long_filter_chunk.repeat(22);
        let long_url = format!(
            "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast?q=%7B%22query%22%3A%7B%22stats%22%3A%5B%7B%22type%22%3A%22and%22%2C%22filters%22%3A%5B{repeated}%5D%7D%5D%7D%7D"
        );
        assert!(long_url.len() >= 1_800, "test URL should exceed 1800 chars (got {})", long_url.len());
        let parsed = validate_trade2_browser_url(&long_url).expect("valid long trade2 url");
        assert_eq!(parsed.as_str(), long_url);
        assert!(parsed.path().starts_with("/trade2/"));
    }

    #[test]
    fn poe2_1_0_verisium_alloys_forgemarks_and_flux_parse_cleanly_and_hit_exchange_card() {
        let db = Database::open_in_memory().expect("open db");
        let mut map = HashMap::new();
        map.insert(
            "runic alloy".to_string(),
            PricedUnit {
                unit_exalt: 85.0,
                unit_divine: 0.2125,
                unit_chaos: Some(2.5),
                unit_annul: Some(0.5),
                sparkline_7d: vec![78.0, 80.0, 85.0],
                change_7d_percent: 8.9,
                volume_24h: Some(1840.0),
                fetched_at: Some(1_760_000_000),
                category: "Verisium & Alloys".to_string(),
                icon_url: "https://assets.poe.ninja/poe2/items/stackablecurrency/alloy4.webp"
                    .to_string(),
                source: "poe.ninja",
            },
        );
        map.insert(
            "bloodvial of eldra".to_string(),
            PricedUnit {
                unit_exalt: 320.0,
                unit_divine: 0.8,
                unit_chaos: Some(9.6),
                unit_annul: None,
                sparkline_7d: vec![300.0, 310.0, 320.0],
                change_7d_percent: 6.7,
                volume_24h: Some(412.0),
                fetched_at: Some(1_760_000_000),
                category: "Forgemarks".to_string(),
                icon_url:
                    "https://assets.poe.ninja/poe2/items/stackablecurrency/ezomytebossbloodvial.webp"
                        .to_string(),
                source: "poe.ninja",
            },
        );
        map.insert(
            "blazing flux".to_string(),
            PricedUnit {
                unit_exalt: 45.0,
                unit_divine: 0.1125,
                unit_chaos: Some(1.35),
                unit_annul: None,
                sparkline_7d: vec![40.0, 45.0],
                change_7d_percent: 12.5,
                volume_24h: Some(610.0),
                fetched_at: Some(1_760_000_000),
                category: "Expedition".to_string(),
                icon_url:
                    "https://assets.poe.ninja/poe2/items/stackablecurrency/blazingflux.webp"
                        .to_string(),
                source: "poe.ninja",
            },
        );
        let rates = CurrencyRates {
            primary: "divine".to_string(),
            secondary: "chaos".to_string(),
            divine_to_exalt: Some(400.0),
            divine_to_chaos: Some(12.0),
            divine_to_annul: Some(2.0),
        };
        let index = StashPriceIndex::from_maps(rates, map, &[]);

        let alloy_raw = "\
Item Class: Stackable Currency
Rarity: Currency
Runic Alloy
--------
Stack Size: 7/20
--------
Reforges a Runeforged item with Kalguuran Runic properties
Right click this item then left click a valid item to apply it.
Shift click to unstack.";

        let alloy = parse_full_poe2_item(alloy_raw, None).expect("parse Runic Alloy");
        assert_eq!(alloy.name, "Runic Alloy");
        assert_eq!(alloy.stack_size, 7);
        assert_eq!(alloy.max_stack_size, Some(20));
        assert!(
            alloy.mods.is_empty(),
            "Runic Alloy must emit 0 bogus unmatched mods, got: {:?}",
            alloy.mods
        );
        assert_eq!(infer_exchange_ninja_category(&alloy), Some("verisium"));
        let qv_alloy = lookup_fast_valuation(&db, "Conquerors of Wraeclast", &index, &alloy)
            .expect("Runic Alloy fast valuation");
        assert!(qv_alloy.is_exchange_fast_path);
        assert_eq!(qv_alloy.stack_size, 7);
        assert!((qv_alloy.stack_exalt - 595.0).abs() < 1e-6);
        assert_eq!(qv_alloy.category, "Verisium & Alloys");

        let bloodvial_raw = "\
Item Class: Stackable Currency
Rarity: Currency
Bloodvial of Eldra
--------
Stack Size: 3/10
--------
Imbues an item with Eldra's Forgemark at a Forgemaster's Bench
Shift click to unstack.";

        let bv = parse_full_poe2_item(bloodvial_raw, None).expect("parse Bloodvial of Eldra");
        assert_eq!(bv.stack_size, 3);
        assert!(bv.mods.is_empty(), "Bloodvial must emit 0 bogus mods");
        assert_eq!(infer_exchange_ninja_category(&bv), Some("forgemarks"));
        let qv_bv = lookup_fast_valuation(&db, "Conquerors of Wraeclast", &index, &bv)
            .expect("Bloodvial fast valuation");
        assert!(qv_bv.is_exchange_fast_path);
        assert!((qv_bv.stack_exalt - 960.0).abs() < 1e-6);
        assert_eq!(qv_bv.category, "Forgemarks");

        let flux_raw = "\
Item Class: Stackable Currency
Rarity: Currency
Blazing Flux
--------
Stack Size: 4/20
--------
Used at a Verisium Anvil to infuse fire modifiers";

        let flux = parse_full_poe2_item(flux_raw, None).expect("parse Blazing Flux");
        assert_eq!(flux.stack_size, 4);
        assert!(flux.mods.is_empty());
        assert_eq!(infer_exchange_ninja_category(&flux), Some("expedition"));
        let qv_flux = lookup_fast_valuation(&db, "Conquerors of Wraeclast", &index, &flux)
            .expect("Blazing Flux fast valuation");
        assert!(qv_flux.is_exchange_fast_path);
        assert!((qv_flux.stack_exalt - 180.0).abs() < 1e-6);
    }
}
