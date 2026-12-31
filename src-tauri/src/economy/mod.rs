pub mod client;
pub mod normalize;
pub mod types;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use crate::db::{unix_timestamp, CachedEconomySnapshot, Database};
use crate::economy::client::EconomyHttpClient;
use crate::economy::normalize::{
    compute_market_movers, exchange_snapshot_cache_key, extract_rates, normalize_exchange_overview,
    normalize_stash_overview, resolve_category_source, CategorySource,
};
use crate::economy::types::{
    CurrencyRates, EconomyCategoryResponse, EconomyItemRow, GlobalItemSearchResponse,
    GlobalSearchItemMatch, HomeMarketWatchResponse, LeagueInfo, NinjaExchangeOverview,
    NinjaStashItemOverview,
};
use crate::error::AppResult;
use crate::net::rate_limiter::GggRateLimiter;
use crate::stash::poe2scout::UniquePriceEntry;

/// Snapshot cache TTL in SQLite: 30 minutes (polite to poe.ninja, prevents HMR/StrictMode spam).
pub const SNAPSHOT_TTL_SECS: i64 = 30 * 60;

/// In-memory league discovery cache TTL: 60 minutes.
const LEAGUES_TTL_SECS: i64 = 60 * 60;

/// Categories aggregated for Home Screen Top/Bottom Movers (also passively warms core
/// specialty stash categories including Abyssal Bones on launch).
const HOME_MOVER_CATEGORIES: &[&str] = &[
    "currency",
    "fragments",
    "abyss",
    "essences",
    "breach",
    "ritual",
    "soul-cores",
    "verisium",
    "forgemarks",
];

/// All 16 live `poe.ninja` PoE 2 `1.0` exchange UI categories indexed by Global Cross-Category Search.
pub const ALL_SEARCHABLE_EXCHANGE_CATEGORIES: &[&str] = &[
    "currency",
    "atziris-temple",
    "fragments",
    "abyss",
    "uncut-gems",
    "gems",
    "essences",
    "soul-cores",
    "idols",
    "runes",
    "ritual",
    "expedition",
    "delirium",
    "breach",
    "verisium",
    "forgemarks",
];

struct CachedLeagues {
    fetched_at: i64,
    leagues: Vec<LeagueInfo>,
}

/// Live `poe.ninja` PoE 2 Economy Service with SQLite TTL caching and per-`(league, api_type)`
/// singleflight request deduplication so concurrent React StrictMode / Vite HMR calls never
/// spam `poe.ninja`.
pub struct EconomyService {
    http: EconomyHttpClient,
    leagues_cache: Mutex<Option<CachedLeagues>>,
    in_flight: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    warming_search_leagues: Mutex<HashSet<String>>,
}

impl EconomyService {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            http: EconomyHttpClient::new()?,
            leagues_cache: Mutex::new(None),
            in_flight: Mutex::new(HashMap::new()),
            warming_search_leagues: Mutex::new(HashSet::new()),
        })
    }

    pub async fn get_leagues(
        &self,
        ggg_limiter: &GggRateLimiter,
        force_refresh: bool,
    ) -> AppResult<Vec<LeagueInfo>> {
        let now = unix_timestamp();
        {
            let guard = self.leagues_cache.lock().await;
            if !force_refresh {
                if let Some(cached) = guard.as_ref() {
                    if now.saturating_sub(cached.fetched_at) < LEAGUES_TTL_SECS
                        && !cached.leagues.is_empty()
                    {
                        return Ok(cached.leagues.clone());
                    }
                }
            }
        }

        let lock = self.acquire_flight_lock("__leagues__").await;
        let _guard = lock.lock().await;

        // Re-check cache after winning singleflight lock
        {
            let guard = self.leagues_cache.lock().await;
            if !force_refresh {
                if let Some(cached) = guard.as_ref() {
                    if now.saturating_sub(cached.fetched_at) < LEAGUES_TTL_SECS
                        && !cached.leagues.is_empty()
                    {
                        return Ok(cached.leagues.clone());
                    }
                }
            }
        }

        match self.http.fetch_leagues(ggg_limiter).await {
            Ok(leagues) if !leagues.is_empty() => {
                let mut guard = self.leagues_cache.lock().await;
                *guard = Some(CachedLeagues {
                    fetched_at: unix_timestamp(),
                    leagues: leagues.clone(),
                });
                Ok(leagues)
            }
            Ok(_) => Ok(default_fallback_leagues()),
            Err(err) => {
                warn!("League discovery failed, serving cached/fallback leagues: {err}");
                let guard = self.leagues_cache.lock().await;
                if let Some(cached) = guard.as_ref() {
                    return Ok(cached.leagues.clone());
                }
                Ok(default_fallback_leagues())
            }
        }
    }

    /// Loads a single UI economy category (or `favorites` view), honoring the SQLite 30-min TTL
    /// and deduplicating concurrent requests per `(league, api_type)`.
    pub async fn get_category(
        &self,
        db: &Database,
        league: &str,
        ui_category: &str,
        force_refresh: bool,
    ) -> AppResult<EconomyCategoryResponse> {
        let trimmed_league = league.trim();
        let league_name = if trimmed_league.is_empty() {
            "Conquerors of Wraeclast"
        } else {
            trimmed_league
        };

        if ui_category.eq_ignore_ascii_case("favorites") {
            return self
                .build_favorites_category(db, league_name, force_refresh)
                .await;
        }

        self.get_standard_category(db, league_name, ui_category, force_refresh)
            .await
    }

    async fn get_standard_category(
        &self,
        db: &Database,
        league_name: &str,
        ui_category: &str,
        force_refresh: bool,
    ) -> AppResult<EconomyCategoryResponse> {
        let source = resolve_category_source(ui_category);

        // Ensure Currency overview is hydrated first so `divine_to_annul` is accurate for every category
        let known_rates = if !matches!(
            source,
            CategorySource::Exchange {
                api_type: "Currency",
                ..
            }
        ) {
            self.load_or_fetch_exchange(db, league_name, "Currency", false)
                .await
                .ok()
                .map(|snap| snapshot_rates(&snap.snapshot))
        } else {
            None
        };

        let static_icon_lookup = build_static_icon_lookup(db);

        match source {
            CategorySource::Exchange {
                api_type,
                sub_category_filter,
            } => {
                let fetched = self
                    .load_or_fetch_exchange(db, league_name, api_type, force_refresh)
                    .await?;
                let raw: NinjaExchangeOverview =
                    serde_json::from_str(&fetched.snapshot.payload_json).unwrap_or_default();
                let (rates, mut items) = normalize_exchange_overview(
                    &raw,
                    ui_category,
                    sub_category_filter,
                    known_rates.as_ref(),
                );
                fill_missing_economy_icons(&mut items, &static_icon_lookup);
                Ok(EconomyCategoryResponse {
                    league: league_name.to_string(),
                    category: ui_category.to_string(),
                    fetched_at: fetched.snapshot.fetched_at,
                    from_cache: fetched.from_cache,
                    is_stale: fetched.is_stale,
                    rates,
                    items,
                    warning: fetched.warning,
                })
            }
            CategorySource::Stash { api_type } => {
                let fetched = self
                    .load_or_fetch_stash(db, league_name, api_type, force_refresh)
                    .await?;
                let raw: NinjaStashItemOverview =
                    serde_json::from_str(&fetched.snapshot.payload_json).unwrap_or_default();
                let (rates, mut items) =
                    normalize_stash_overview(&raw, ui_category, known_rates.as_ref());
                fill_missing_economy_icons(&mut items, &static_icon_lookup);
                Ok(EconomyCategoryResponse {
                    league: league_name.to_string(),
                    category: ui_category.to_string(),
                    fetched_at: fetched.snapshot.fetched_at,
                    from_cache: fetched.from_cache,
                    is_stale: fetched.is_stale,
                    rates,
                    items,
                    warning: fetched.warning,
                })
            }
        }
    }

    /// Aggregates live `Favorites`, `Top movers`, `Bottom movers`, and top-bar `rates` for Home.
    pub async fn get_home_market_watch(
        &self,
        db: &Database,
        league: &str,
        force_refresh: bool,
    ) -> AppResult<HomeMarketWatchResponse> {
        let league_name = if league.trim().is_empty() {
            "Conquerors of Wraeclast"
        } else {
            league.trim()
        };

        // Always load Currency first so Annul/Exalt/Chaos rates exist for all other categories
        let currency_res = self
            .get_category(db, league_name, "currency", force_refresh)
            .await;

        let mut all_rows: Vec<EconomyItemRow> = Vec::new();
        let mut rates = CurrencyRates::default();
        let mut latest_fetched_at = 0i64;
        let mut warning = None;

        match currency_res {
            Ok(resp) => {
                rates = resp.rates;
                latest_fetched_at = latest_fetched_at.max(resp.fetched_at);
                if resp.warning.is_some() {
                    warning = resp.warning;
                }
                all_rows.extend(resp.items);
            }
            Err(err) => {
                warning = Some(format!("Unable to sync live economy data: {err}"));
            }
        }

        // Also pull Vaal (reuses Currency cache, 0 extra requests!) + core mover categories
        let mut needed_cats: Vec<String> = HOME_MOVER_CATEGORIES
            .iter()
            .filter(|c| **c != "currency")
            .map(|s| (*s).to_string())
            .collect();
        needed_cats.push("atziris-temple".to_string());

        // Include any categories that the user has bookmarked items in
        let saved_favs = db.list_economy_favorites()?;
        for fav in &saved_favs {
            if !needed_cats.iter().any(|c| c == &fav.category) && fav.category != "currency" {
                needed_cats.push(fav.category.clone());
            }
        }

        for cat in needed_cats {
            match self.get_category(db, league_name, &cat, force_refresh).await {
                Ok(resp) => {
                    latest_fetched_at = latest_fetched_at.max(resp.fetched_at);
                    all_rows.extend(resp.items);
                }
                Err(err) => {
                    debug!("Skipping category '{}' for home movers: {}", cat, err);
                }
            }
        }

        // Join saved favorites with live rows
        let mut by_key: HashMap<(String, String), EconomyItemRow> = HashMap::new();
        let mut by_id: HashMap<String, EconomyItemRow> = HashMap::new();
        for row in &all_rows {
            by_key.insert((row.id.clone(), row.category.clone()), row.clone());
            by_id.entry(row.id.clone()).or_insert_with(|| row.clone());
        }

        let mut favorites = Vec::new();
        for fav in &saved_favs {
            if let Some(row) = by_key
                .get(&(fav.item_id.clone(), fav.category.clone()))
                .or_else(|| by_id.get(&fav.item_id))
            {
                favorites.push(row.clone());
            }
        }

        let (top_movers, bottom_movers) = compute_market_movers(&all_rows, 3);

        Ok(HomeMarketWatchResponse {
            league: league_name.to_string(),
            fetched_at: if latest_fetched_at > 0 {
                latest_fetched_at
            } else {
                unix_timestamp()
            },
            rates,
            favorites,
            top_movers,
            bottom_movers,
            warning,
        })
    }

    /// Instant (`<5ms`) cross-category search across ALL 16 `poe.ninja` PoE 2 exchange categories
    /// cached in SQLite `economy_snapshots` plus cached Uniques (`poe2scout_unique_cache`).
    /// Punctuation & apostrophe-insensitive (`"aldurs legacy"` matches `"Aldur's Legacy"`).
    pub fn search_all_cached(
        &self,
        db: &Database,
        league: &str,
        query: &str,
        limit: usize,
    ) -> AppResult<GlobalItemSearchResponse> {
        let league_name = if league.trim().is_empty() {
            "Conquerors of Wraeclast"
        } else {
            league.trim()
        };
        let total_categories = ALL_SEARCHABLE_EXCHANGE_CATEGORIES.len();
        let snaps = db
            .list_economy_snapshots_for_league(league_name)
            .unwrap_or_default();
        let now = unix_timestamp();

        let by_cache_key: HashMap<String, &CachedEconomySnapshot> = snaps
            .iter()
            .map(|s| (s.category.to_ascii_lowercase(), s))
            .collect();

        let mut cached_categories = 0usize;
        let mut stale_or_missing = false;
        for &cat in ALL_SEARCHABLE_EXCHANGE_CATEGORIES {
            let Some(key) = exchange_snapshot_cache_key(cat) else {
                continue;
            };
            if let Some(snap) = by_cache_key.get(&key.to_ascii_lowercase()) {
                cached_categories += 1;
                if now.saturating_sub(snap.fetched_at) >= SNAPSHOT_TTL_SECS {
                    stale_or_missing = true;
                }
            } else {
                stale_or_missing = true;
            }
        }

        let norm_query = normalize_search_text(query);
        if norm_query.is_empty() {
            return Ok(GlobalItemSearchResponse {
                league: league_name.to_string(),
                query: query.to_string(),
                results: Vec::new(),
                cached_categories,
                total_categories,
                warming_in_background: stale_or_missing,
            });
        }

        let known_rates = by_cache_key
            .get("exchange:currency")
            .map(|s| snapshot_rates(s));
        let d2e = known_rates
            .as_ref()
            .and_then(|r| r.divine_to_exalt)
            .filter(|v| *v > 0.0);
        let static_icon_lookup = build_static_icon_lookup(db);

        let mut raw_parsed: HashMap<String, NinjaExchangeOverview> = HashMap::new();
        for snap in &snaps {
            if snap.category.starts_with("exchange:") {
                if let Ok(ov) = serde_json::from_str::<NinjaExchangeOverview>(&snap.payload_json) {
                    raw_parsed.insert(snap.category.to_ascii_lowercase(), ov);
                }
            }
        }

        let mut matches: Vec<GlobalSearchItemMatch> = Vec::new();
        let mut seen_keys: HashSet<String> = HashSet::new();

        for &ui_cat in ALL_SEARCHABLE_EXCHANGE_CATEGORIES {
            let CategorySource::Exchange {
                api_type,
                sub_category_filter,
            } = resolve_category_source(ui_cat)
            else {
                continue;
            };
            let key = format!("exchange:{api_type}").to_ascii_lowercase();
            let Some(raw) = raw_parsed.get(&key) else {
                continue;
            };
            let (_, mut rows) =
                normalize_exchange_overview(raw, ui_cat, sub_category_filter, known_rates.as_ref());
            fill_missing_economy_icons(&mut rows, &static_icon_lookup);
            let cat_label = ui_category_display_label(ui_cat).to_string();

            for row in rows {
                let score = score_search_match(&row.name, Some(&row.details_id), &norm_query);
                if score == 0 {
                    continue;
                }
                let dedupe_key = format!("{}::{}", row.category, row.id);
                if !seen_keys.insert(dedupe_key) {
                    continue;
                }
                matches.push(GlobalSearchItemMatch {
                    id: row.id,
                    details_id: row.details_id,
                    name: row.name,
                    base_type: None,
                    category: row.category,
                    category_label: cat_label.clone(),
                    icon_url: row.icon_url,
                    price_divine: row.price_divine,
                    price_exalt: row.price_exalt,
                    price_chaos: row.price_chaos,
                    price_annul: row.price_annul,
                    default_display_currency: row.default_display_currency,
                    change_7d_percent: row.change_7d_percent,
                    volume_24h: row.volume_24h,
                    is_unique: false,
                    trade_url: None,
                    match_score: score,
                });
            }
        }

        // Also search cached Uniques (`poe2scout_unique_cache`) when populated
        if let Ok(Some(cached_uniques)) = db.get_poe2scout_unique_cache(league_name) {
            if let Ok(entries) =
                serde_json::from_str::<Vec<UniquePriceEntry>>(&cached_uniques.payload_json)
            {
                for u in entries {
                    let score = score_search_match(&u.name, Some(&u.base_type), &norm_query);
                    if score == 0 {
                        continue;
                    }
                    let dedupe_key = format!(
                        "unique::{}::{}",
                        u.name.to_ascii_lowercase(),
                        u.base_type.to_ascii_lowercase()
                    );
                    if !seen_keys.insert(dedupe_key) {
                        continue;
                    }
                    let ex = (u.price_exalt.is_finite() && u.price_exalt > 0.0)
                        .then_some(u.price_exalt);
                    let div = match (ex, d2e) {
                        (Some(e), Some(r)) => e / r,
                        _ => 0.0,
                    };
                    let icon_url = u
                        .icon_url
                        .replace("web.poecdn.com//gen/image/", "web.poecdn.com/gen/image/");
                    let trade_url = Some(build_unique_trade2_url(
                        league_name,
                        &u.name,
                        &u.base_type,
                    ));
                    matches.push(GlobalSearchItemMatch {
                        id: format!(
                            "unique:{}",
                            u.name.to_ascii_lowercase().replace(' ', "-")
                        ),
                        details_id: u.base_type.clone(),
                        name: u.name,
                        base_type: (!u.base_type.trim().is_empty()).then_some(u.base_type),
                        category: "unique".to_string(),
                        category_label: "Unique".to_string(),
                        icon_url,
                        price_divine: div,
                        price_exalt: ex,
                        price_chaos: None,
                        price_annul: None,
                        default_display_currency: if div >= 1.0 {
                            "divine".to_string()
                        } else {
                            "exalt".to_string()
                        },
                        change_7d_percent: 0.0,
                        volume_24h: 0.0,
                        is_unique: true,
                        trade_url,
                        match_score: score,
                    });
                }
            }
        }

        matches.sort_by(|a, b| {
            b.match_score
                .cmp(&a.match_score)
                .then_with(|| {
                    let av = a.price_exalt.unwrap_or(0.0);
                    let bv = b.price_exalt.unwrap_or(0.0);
                    bv.partial_cmp(&av).unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.name.len().cmp(&b.name.len()))
                .then_with(|| a.name.cmp(&b.name))
        });

        let cap = limit.clamp(1, 100);
        matches.truncate(cap);

        Ok(GlobalItemSearchResponse {
            league: league_name.to_string(),
            query: query.to_string(),
            results: matches,
            cached_categories,
            total_categories,
            warming_in_background: stale_or_missing,
        })
    }

    /// Polite singleflight background warmer for any uncached/stale exchange categories so typing in
    /// Global Search NEVER fires network calls per keystroke. Emits `"economy-search-cache-warmed"`
    /// when newly fetched categories land in SQLite.
    pub async fn maybe_spawn_background_warm_all(&self, app: AppHandle, league: String) {
        let league_name = if league.trim().is_empty() {
            "Conquerors of Wraeclast".to_string()
        } else {
            league.trim().to_string()
        };
        let key = league_name.to_ascii_lowercase();
        {
            let mut guard = self.warming_search_leagues.lock().await;
            if !guard.insert(key.clone()) {
                return;
            }
        }

        tauri::async_runtime::spawn(async move {
            let mut warmed_any = false;
            if let (Some(db), Some(eco)) = (
                app.try_state::<Database>(),
                app.try_state::<EconomyService>(),
            ) {
                let mut seen_api_types: HashSet<&'static str> = HashSet::new();
                for &cat in ALL_SEARCHABLE_EXCHANGE_CATEGORIES {
                    let CategorySource::Exchange { api_type, .. } = resolve_category_source(cat)
                    else {
                        continue;
                    };
                    if !seen_api_types.insert(api_type) {
                        continue;
                    }
                    match eco.get_category(&db, &league_name, cat, false).await {
                        Ok(resp) => {
                            if !resp.from_cache {
                                warmed_any = true;
                                tokio::time::sleep(Duration::from_millis(120)).await;
                            }
                        }
                        Err(err) => {
                            debug!("Background search warm skipped '{cat}': {err}");
                        }
                    }
                }
                let mut guard = eco.warming_search_leagues.lock().await;
                guard.remove(&key);
            }
            if warmed_any {
                let _ = app.emit("economy-search-cache-warmed", &league_name);
            }
        });
    }

    async fn build_favorites_category(
        &self,
        db: &Database,
        league: &str,
        force_refresh: bool,
    ) -> AppResult<EconomyCategoryResponse> {
        let favs = db.list_economy_favorites()?;
        let currency = self
            .get_standard_category(db, league, "currency", force_refresh)
            .await?;
        let mut rows_by_key: HashMap<(String, String), EconomyItemRow> = HashMap::new();
        let mut rows_by_id: HashMap<String, EconomyItemRow> = HashMap::new();

        for r in &currency.items {
            rows_by_key.insert((r.id.clone(), r.category.clone()), r.clone());
            rows_by_id.entry(r.id.clone()).or_insert_with(|| r.clone());
        }

        let mut extra_cats: Vec<String> = Vec::new();
        for fav in &favs {
            if fav.category != "currency"
                && !fav.category.eq_ignore_ascii_case("favorites")
                && !extra_cats.contains(&fav.category)
            {
                extra_cats.push(fav.category.clone());
            }
        }

        for cat in extra_cats {
            if let Ok(resp) = self
                .get_standard_category(db, league, &cat, force_refresh)
                .await
            {
                for r in resp.items {
                    rows_by_key.insert((r.id.clone(), r.category.clone()), r.clone());
                    rows_by_id.entry(r.id.clone()).or_insert(r);
                }
            }
        }

        let mut items = Vec::new();
        for fav in favs {
            if let Some(row) = rows_by_key
                .get(&(fav.item_id.clone(), fav.category.clone()))
                .or_else(|| rows_by_id.get(&fav.item_id))
            {
                items.push(row.clone());
            }
        }

        Ok(EconomyCategoryResponse {
            league: league.to_string(),
            category: "favorites".to_string(),
            fetched_at: currency.fetched_at,
            from_cache: currency.from_cache,
            is_stale: currency.is_stale,
            rates: currency.rates,
            items,
            warning: currency.warning,
        })
    }

    async fn acquire_flight_lock(&self, key: &str) -> Arc<Mutex<()>> {
        let mut map = self.in_flight.lock().await;
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    async fn load_or_fetch_exchange(
        &self,
        db: &Database,
        league: &str,
        api_type: &str,
        force_refresh: bool,
    ) -> AppResult<LoadedSnapshot> {
        let now = unix_timestamp();
        let cache_key = format!("exchange:{api_type}");

        let usable = |snap: &CachedEconomySnapshot| {
            api_type != "Currency" || snap.divine_to_exalt.is_some_and(|rate| rate.is_finite() && rate > 0.0)
        };
        // Fast path: serve fresh SQLite snapshot without locking singleflight
        if !force_refresh {
            if let Some(snap) = db.get_economy_snapshot(league, &cache_key)? {
                if usable(&snap) && now.saturating_sub(snap.fetched_at) < SNAPSHOT_TTL_SECS {
                    return Ok(LoadedSnapshot {
                        snapshot: snap,
                        from_cache: true,
                        is_stale: false,
                        warning: None,
                    });
                }
            }
        }

        // Deduplicate concurrent network fetches per (league, api_type)
        let flight_key = format!("{league}::{cache_key}");
        let lock = self.acquire_flight_lock(&flight_key).await;
        let _guard = lock.lock().await;

        let now_after = unix_timestamp();
        let existing = db.get_economy_snapshot(league, &cache_key)?;
        if !force_refresh {
            if let Some(snap) = existing.as_ref() {
                if usable(snap) && now_after.saturating_sub(snap.fetched_at) < SNAPSHOT_TTL_SECS {
                    return Ok(LoadedSnapshot {
                        snapshot: snap.clone(),
                        from_cache: true,
                        is_stale: false,
                        warning: None,
                    });
                }
            }
        }

        match self.http.fetch_exchange_overview(league, api_type).await {
            Ok(overview) => {
                let rates = extract_rates(&overview.core, &overview.lines, None);
                let payload_json = serde_json::to_string(&overview)?;
                let snap = CachedEconomySnapshot {
                    league: league.to_string(),
                    category: cache_key,
                    fetched_at: unix_timestamp(),
                    primary_currency: rates.primary,
                    secondary_currency: rates.secondary,
                    divine_to_exalt: rates.divine_to_exalt,
                    divine_to_chaos: rates.divine_to_chaos,
                    divine_to_annul: rates.divine_to_annul,
                    payload_json,
                };
                db.upsert_economy_snapshot(&snap)?;
                info!(
                    "Synced poe.ninja PoE 2 exchange '{}/{}' ({} lines)",
                    league,
                    api_type,
                    overview.lines.len()
                );
                Ok(LoadedSnapshot {
                    snapshot: snap,
                    from_cache: false,
                    is_stale: false,
                    warning: None,
                })
            }
            Err(err) => {
                warn!("poe.ninja fetch failed for '{league}/{api_type}': {err}");
                if let Some(stale) = existing {
                    return Ok(LoadedSnapshot {
                        snapshot: stale,
                        from_cache: true,
                        is_stale: true,
                        warning: Some(format!(
                            "Showing cached data (live sync failed: {err})"
                        )),
                    });
                }
                Err(err)
            }
        }
    }

    async fn load_or_fetch_stash(
        &self,
        db: &Database,
        league: &str,
        api_type: &str,
        force_refresh: bool,
    ) -> AppResult<LoadedSnapshot> {
        let now = unix_timestamp();
        let cache_key = format!("stash:{api_type}");

        if !force_refresh {
            if let Some(snap) = db.get_economy_snapshot(league, &cache_key)? {
                if now.saturating_sub(snap.fetched_at) < SNAPSHOT_TTL_SECS {
                    return Ok(LoadedSnapshot {
                        snapshot: snap,
                        from_cache: true,
                        is_stale: false,
                        warning: None,
                    });
                }
            }
        }

        let flight_key = format!("{league}::{cache_key}");
        let lock = self.acquire_flight_lock(&flight_key).await;
        let _guard = lock.lock().await;

        let existing = db.get_economy_snapshot(league, &cache_key)?;
        match self.http.fetch_stash_item_overview(league, api_type).await {
            Ok(overview) => {
                let payload_json = serde_json::to_string(&overview)?;
                let snap = CachedEconomySnapshot {
                    league: league.to_string(),
                    category: cache_key,
                    fetched_at: unix_timestamp(),
                    primary_currency: "divine".to_string(),
                    secondary_currency: "chaos".to_string(),
                    divine_to_exalt: None,
                    divine_to_chaos: None,
                    divine_to_annul: None,
                    payload_json,
                };
                db.upsert_economy_snapshot(&snap)?;
                Ok(LoadedSnapshot {
                    snapshot: snap,
                    from_cache: false,
                    is_stale: false,
                    warning: None,
                })
            }
            Err(err) => {
                if let Some(stale) = existing {
                    return Ok(LoadedSnapshot {
                        snapshot: stale,
                        from_cache: true,
                        is_stale: true,
                        warning: Some(format!(
                            "Showing cached stash data (live sync failed: {err})"
                        )),
                    });
                }
                Err(err)
            }
        }
    }
}

struct LoadedSnapshot {
    snapshot: CachedEconomySnapshot,
    from_cache: bool,
    is_stale: bool,
    warning: Option<String>,
}

fn build_static_icon_lookup(db: &Database) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(icons) = db.get_static_trade_icons() else {
        return map;
    };
    for entry in icons {
        let resolved = crate::economy::normalize::resolve_icon_url(&entry.image_path);
        if resolved.is_empty() {
            continue;
        }
        let id_key = entry.id.trim().to_ascii_lowercase();
        if !id_key.is_empty() {
            map.entry(id_key).or_insert_with(|| resolved.clone());
        }
        let label_key = entry.label.trim().to_ascii_lowercase();
        if !label_key.is_empty() {
            map.entry(label_key).or_insert(resolved);
        }
    }
    map
}

fn fill_missing_economy_icons(
    items: &mut [EconomyItemRow],
    static_lookup: &HashMap<String, String>,
) {
    if static_lookup.is_empty() {
        return;
    }
    for row in items {
        if !row.icon_url.trim().is_empty() {
            continue;
        }
        if let Some(url) = static_lookup
            .get(&row.name.trim().to_ascii_lowercase())
            .or_else(|| static_lookup.get(&row.id.trim().to_ascii_lowercase()))
            .or_else(|| static_lookup.get(&row.details_id.trim().to_ascii_lowercase()))
        {
            row.icon_url = url.clone();
        }
    }
}

fn ui_category_display_label(ui_cat: &str) -> &'static str {
    match ui_cat.trim().to_ascii_lowercase().as_str() {
        "currency" => "Currency",
        "atziris-temple" | "vaal" => "Atziri's Temple",
        "essences" | "essence" => "Essences",
        "delirium" => "Delirium",
        "breach" => "Breach",
        "abyss" => "Abyss",
        "fragments" | "fragment" => "Fragments",
        "runes" | "rune" => "Runes",
        "ritual" | "omen" | "omens" => "Ritual",
        "soul-cores" => "Soul Cores",
        "idols" => "Idols",
        "uncut-gems" => "Uncut Gems",
        "expedition" => "Expedition",
        "verisium" => "Verisium & Alloys",
        "forgemarks" => "Forgemarks",
        "gems" => "Lineage Gems",
        _ => "Economy",
    }
}

/// Normalizes item names and queries for punctuation & apostrophe-insensitive search:
/// strips apostrophes/quotes directly (`"Aldur's Legacy"` -> `"aldurs legacy"`,
/// `"Hinekora's Lock"` -> `"hinekoras lock"`) and converts other punctuation into single spaces.
pub fn normalize_search_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if matches!(ch, '\'' | '’' | '‘' | '`') {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// Ranks a search match cleanly: exact (1000) > prefix (800) > word-boundary (600) >
/// contiguous substring (400) > multi-token (250) > secondary details/base match (180).
pub fn score_search_match(name: &str, secondary: Option<&str>, norm_query: &str) -> u32 {
    if norm_query.is_empty() {
        return 0;
    }
    let norm_name = normalize_search_text(name);
    if norm_name == norm_query {
        return 1000;
    }
    if norm_name.starts_with(norm_query) {
        return 800;
    }
    let name_words: Vec<&str> = norm_name.split_whitespace().collect();
    if name_words.iter().any(|w| w.starts_with(norm_query)) {
        return 600;
    }
    let query_tokens: Vec<&str> = norm_query.split_whitespace().collect();
    if query_tokens.len() > 1
        && query_tokens
            .iter()
            .all(|qt| name_words.iter().any(|w| w.starts_with(qt)))
    {
        return 550;
    }
    if norm_name.contains(norm_query) {
        return 400;
    }
    if query_tokens.len() > 1 && query_tokens.iter().all(|qt| norm_name.contains(qt)) {
        return 250;
    }
    if let Some(sec) = secondary {
        let norm_sec = normalize_search_text(sec);
        if !norm_sec.is_empty() {
            if norm_sec == norm_query || norm_sec.starts_with(norm_query) {
                return 220;
            }
            if norm_sec.contains(norm_query)
                || (query_tokens.len() > 1 && query_tokens.iter().all(|qt| norm_sec.contains(qt)))
            {
                return 180;
            }
        }
    }
    0
}

fn build_unique_trade2_url(league: &str, name: &str, base_type: &str) -> String {
    let encoded_league = url::form_urlencoded::byte_serialize(league.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    let query_json = if base_type.trim().is_empty() {
        serde_json::json!({
            "query": {
                "status": { "option": "available" },
                "name": name,
            }
        })
    } else {
        serde_json::json!({
            "query": {
                "status": { "option": "available" },
                "name": name,
                "type": base_type,
            }
        })
    };
    let q_str = serde_json::to_string(&query_json).unwrap_or_default();
    let encoded_q = url::form_urlencoded::byte_serialize(q_str.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    format!("https://www.pathofexile.com/trade2/search/poe2/{encoded_league}?q={encoded_q}")
}

fn snapshot_rates(snap: &CachedEconomySnapshot) -> CurrencyRates {
    CurrencyRates {
        primary: snap.primary_currency.clone(),
        secondary: snap.secondary_currency.clone(),
        divine_to_exalt: snap.divine_to_exalt,
        divine_to_chaos: snap.divine_to_chaos,
        divine_to_annul: snap.divine_to_annul,
    }
}

fn default_fallback_leagues() -> Vec<LeagueInfo> {
    vec![
        LeagueInfo {
            name: "Conquerors of Wraeclast".to_string(),
            display_name: "Conquerors of Wraeclast".to_string(),
            url: "conquerorsofwraeclast".to_string(),
            hardcore: false,
            indexed: true,
            is_default: true,
        },
        LeagueInfo {
            name: "HC Conquerors of Wraeclast".to_string(),
            display_name: "HC Conquerors of Wraeclast".to_string(),
            url: "conquerorsofwraeclasthc".to_string(),
            hardcore: true,
            indexed: false,
            is_default: false,
        },
        LeagueInfo {
            name: "Standard".to_string(),
            display_name: "Standard".to_string(),
            url: "standard".to_string(),
            hardcore: false,
            indexed: false,
            is_default: false,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetCacheService;

    #[tokio::test]
    async fn sqlite_ttl_cache_serves_without_network() {
        let db = Database::open_in_memory().expect("open db");
        let svc = EconomyService::new().expect("init service");

        let payload = r#"{
            "core": {
                "items": [{ "id": "divine", "name": "Divine Orb", "image": "/gen/image/div.png", "category": "Currency", "detailsId": "divine-orb" }],
                "rates": { "exalted": 395.0, "chaos": 12.5 },
                "primary": "divine",
                "secondary": "chaos"
            },
            "lines": [
                { "id": "mirror", "primaryValue": 7800.0, "volumePrimaryValue": 15600.0, "maxVolumeCurrency": "divine", "maxVolumeRate": 0.000128, "sparkline": { "totalChange": 15.0, "data": [5.0, 15.0] } },
                { "id": "annul", "primaryValue": 0.5, "volumePrimaryValue": 500.0, "maxVolumeCurrency": "divine", "maxVolumeRate": 2.0, "sparkline": { "totalChange": 25.0, "data": [10.0, 25.0] } }
            ],
            "items": [
                { "id": "mirror", "name": "Mirror of Kalandra", "image": "/gen/image/mir.png", "category": "Currency", "detailsId": "mirror-of-kalandra" },
                { "id": "annul", "name": "Orb of Annulment", "image": "/gen/image/ann.png", "category": "Currency", "detailsId": "orb-of-annulment" }
            ]
        }"#;

        db.upsert_economy_snapshot(&CachedEconomySnapshot {
            league: "OfflineLeague".to_string(),
            category: "exchange:Currency".to_string(),
            fetched_at: unix_timestamp(),
            primary_currency: "divine".to_string(),
            secondary_currency: "chaos".to_string(),
            divine_to_exalt: Some(395.0),
            divine_to_chaos: Some(12.5),
            divine_to_annul: Some(2.0),
            payload_json: payload.to_string(),
        })
        .expect("seed snapshot");

        let resp = svc
            .get_category(&db, "OfflineLeague", "currency", false)
            .await
            .expect("cached response");
        assert!(resp.from_cache);
        assert!(!resp.is_stale);
        assert_eq!(resp.items.len(), 2);
        assert_eq!(resp.rates.divine_to_exalt, Some(395.0));
        assert_eq!(resp.rates.divine_to_annul, Some(2.0));
    }

    #[test]
    fn global_cross_category_search_is_apostrophe_insensitive_and_ranks_all_16_categories() {
        let db = Database::open_in_memory().expect("open db");
        let svc = EconomyService::new().expect("init service");
        let league = "Conquerors of Wraeclast";
        let now = unix_timestamp();

        let seed = |cat: &str, payload: &str| {
            db.upsert_economy_snapshot(&CachedEconomySnapshot {
                league: league.to_string(),
                category: cat.to_string(),
                fetched_at: now,
                primary_currency: "divine".to_string(),
                secondary_currency: "chaos".to_string(),
                divine_to_exalt: Some(400.0),
                divine_to_chaos: Some(12.0),
                divine_to_annul: Some(2.0),
                payload_json: payload.to_string(),
            })
            .unwrap();
        };

        seed(
            "exchange:Currency",
            r#"{
                "core": { "items": [], "rates": { "exalted": 400.0, "chaos": 12.0 }, "primary": "divine", "secondary": "chaos" },
                "lines": [{ "id": "hinekoras-lock", "primaryValue": 120.0, "volumePrimaryValue": 500.0, "sparkline": { "totalChange": 5.0, "data": [1.0, 5.0] } }],
                "items": [{ "id": "hinekoras-lock", "name": "Hinekora's Lock", "image": "/gen/image/lock.png", "category": "Currency", "detailsId": "hinekoras-lock" }]
            }"#,
        );
        seed(
            "exchange:Runes",
            r#"{
                "core": { "items": [], "rates": { "exalted": 400.0 }, "primary": "divine", "secondary": "chaos" },
                "lines": [{ "id": "aldurs-legacy", "primaryValue": 4.5, "volumePrimaryValue": 200.0, "sparkline": { "totalChange": 12.0, "data": [0.0, 12.0] } }],
                "items": [{ "id": "aldurs-legacy", "name": "Aldur's Legacy", "image": "https://assets.poe.ninja/poe2/items/stackablecurrency/gamewarpruneunique.webp", "category": "Runes", "detailsId": "aldurs-legacy" }]
            }"#,
        );
        seed(
            "exchange:Verisium",
            r#"{
                "core": { "items": [], "rates": { "exalted": 400.0 }, "primary": "divine", "secondary": "chaos" },
                "lines": [
                    { "id": "runic-alloy", "primaryValue": 0.25, "volumePrimaryValue": 80.0, "sparkline": { "totalChange": 3.0, "data": [1.0, 3.0] } },
                    { "id": "medveds-crest", "primaryValue": 0.5, "volumePrimaryValue": 40.0, "sparkline": { "totalChange": -2.0, "data": [0.0, -2.0] } }
                ],
                "items": [
                    { "id": "runic-alloy", "name": "Runic Alloy", "image": "https://assets.poe.ninja/poe2/items/stackablecurrency/alloy4.webp", "category": "Verisium", "detailsId": "runic-alloy" },
                    { "id": "medveds-crest", "name": "Medved's Crest of the Circle", "image": "https://assets.poe.ninja/poe2/items/stackablecurrency/uhtredcrest.webp", "category": "Verisium", "detailsId": "medveds-crest-of-the-circle" }
                ]
            }"#,
        );
        seed(
            "exchange:Forgemarks",
            r#"{
                "core": { "items": [], "rates": { "exalted": 400.0 }, "primary": "divine", "secondary": "chaos" },
                "lines": [{ "id": "bloodvial-of-eldra", "primaryValue": 0.8, "volumePrimaryValue": 60.0, "sparkline": { "totalChange": 4.2, "data": [0.0, 4.2] } }],
                "items": [{ "id": "bloodvial-of-eldra", "name": "Bloodvial of Eldra", "image": "https://assets.poe.ninja/poe2/items/stackablecurrency/ezomytebossbloodvial.webp", "category": "Forgemarks", "detailsId": "bloodvial-of-eldra" }]
            }"#,
        );

        // Apostrophe-insensitive exact matches
        let r1 = svc.search_all_cached(&db, league, "aldurs legacy", 20).unwrap();
        assert_eq!(r1.results.len(), 1);
        assert_eq!(r1.results[0].name, "Aldur's Legacy");
        assert_eq!(r1.results[0].category, "runes");
        assert_eq!(r1.results[0].match_score, 1000);

        let r2 = svc.search_all_cached(&db, league, "hinekoras lock", 20).unwrap();
        assert_eq!(r2.results[0].name, "Hinekora's Lock");
        assert_eq!(r2.results[0].category, "currency");

        let r3 = svc.search_all_cached(&db, league, "runic alloy", 20).unwrap();
        assert_eq!(r3.results[0].name, "Runic Alloy");
        assert_eq!(r3.results[0].category, "verisium");
        assert_eq!(r3.results[0].category_label, "Verisium & Alloys");

        let r4 = svc.search_all_cached(&db, league, "medveds crest", 20).unwrap();
        assert_eq!(r4.results[0].name, "Medved's Crest of the Circle");
        assert_eq!(r4.results[0].category, "verisium");

        let r5 = svc.search_all_cached(&db, league, "bloodvial", 20).unwrap();
        assert_eq!(r5.results[0].name, "Bloodvial of Eldra");
        assert_eq!(r5.results[0].category, "forgemarks");
        assert_eq!(r5.results[0].category_label, "Forgemarks");
        assert!(r5.warming_in_background);
    }

    /// Live end-to-end smoke test verifying real poe.ninja leagues, Currency exchange data,
    /// GGG trade2 static icons, and hardened poe2db/poecdn disk asset caching.
    /// Run manually via: `cargo test live_economy_and_asset_smoke_test -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_economy_and_asset_smoke_test() {
        let db = Database::open_in_memory().expect("open db");
        let limiter = GggRateLimiter::default();
        let eco = EconomyService::new().expect("init economy service");

        let leagues = eco
            .get_leagues(&limiter, true)
            .await
            .expect("fetch live poe.ninja leagues");
        assert!(!leagues.is_empty(), "expected active PoE 2 leagues");
        let default_league = leagues
            .iter()
            .find(|l| l.is_default)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| leagues[0].name.clone());
        println!("Live default PoE 2 league: {default_league} (total: {})", leagues.len());

        let curr = eco
            .get_category(&db, &default_league, "currency", true)
            .await
            .expect("fetch live Currency overview");
        assert!(!curr.items.is_empty(), "expected live Currency rows");
        assert!(
            curr.rates.divine_to_exalt.unwrap_or(0.0) > 1.0,
            "expected live Divine->Exalt ratio"
        );
        println!(
            "Live Currency synced: {} items, 1 Div = {:?} Ex, {:?} Chaos, {:?} Annul",
            curr.items.len(),
            curr.rates.divine_to_exalt,
            curr.rates.divine_to_chaos,
            curr.rates.divine_to_annul
        );

        // Verify second call hits SQLite cache cleanly
        let curr_cached = eco
            .get_category(&db, &default_league, "currency", false)
            .await
            .expect("cached Currency overview");
        assert!(curr_cached.from_cache);

        // Verify hardened asset cache against real cdn.poe2db.tw & web.poecdn.com URLs
        let temp_cache = std::env::temp_dir().join(format!(
            "exile_vault_smoke_cache_{}",
            unix_timestamp()
        ));
        let assets = AssetCacheService::new(temp_cache.clone()).expect("init asset cache");

        let hero = assets
            .get_or_fetch(
                "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/GemlingAscendancy.webp",
            )
            .await
            .expect("fetch poe2db hero artwork");
        assert_eq!(hero.content_type, "image/webp");
        assert!(!hero.from_cache);

        let hero_hit = assets
            .get_or_fetch(
                "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/GemlingAscendancy.webp",
            )
            .await
            .expect("cache hit for poe2db hero artwork");
        assert!(hero_hit.from_cache);

        if let Some(first_icon) = curr.items.iter().find(|i| !i.icon_url.is_empty()) {
            let icon = assets
                .get_or_fetch(&first_icon.icon_url)
                .await
                .expect("fetch poecdn currency icon");
            // The CDN serves both PNG and WebP. Check the decoded asset against its MIME.
            let format = image::guess_format(&icon.bytes).expect("recognized currency icon");
            assert!(matches!(format, image::ImageFormat::Png | image::ImageFormat::WebP));
            assert_eq!(icon.content_type, format.to_mime_type());
            let decoded = image::load_from_memory_with_format(&icon.bytes, format)
                .expect("decode live currency icon");
            assert!(decoded.width() > 0 && decoded.height() > 0);
            println!(
                "Verified live cached icon '{}' ({} bytes)",
                first_icon.name,
                icon.bytes.len()
            );
        }

        let static_icons = assets
            .sync_static_trade_icons(&db, &limiter, true)
            .await
            .expect("sync official GGG trade2 static icons");
        assert!(
            static_icons.len() > 50,
            "expected official trade2 static icon entries"
        );
        println!("Synced {} official GGG static trade2 icons", static_icons.len());

        let _ = std::fs::remove_dir_all(&temp_cache);
    }
}
