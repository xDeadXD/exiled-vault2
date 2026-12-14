pub mod client;
pub mod normalize;
pub mod types;

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Mutex;
use tracing::{debug, info, warn};

use crate::db::{unix_timestamp, CachedEconomySnapshot, Database};
use crate::economy::client::EconomyHttpClient;
use crate::economy::normalize::{
    compute_market_movers, extract_rates, normalize_exchange_overview, normalize_stash_overview,
    resolve_category_source, CategorySource,
};
use crate::economy::types::{
    CurrencyRates, EconomyCategoryResponse, EconomyItemRow, HomeMarketWatchResponse, LeagueInfo,
    NinjaExchangeOverview, NinjaStashItemOverview,
};
use crate::error::AppResult;
use crate::net::rate_limiter::GggRateLimiter;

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
}

impl EconomyService {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            http: EconomyHttpClient::new()?,
            leagues_cache: Mutex::new(None),
            in_flight: Mutex::new(HashMap::new()),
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
            "Forbidden Rites"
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
            "Forbidden Rites"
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

        // Fast path: serve fresh SQLite snapshot without locking singleflight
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

        // Deduplicate concurrent network fetches per (league, api_type)
        let flight_key = format!("{league}::{cache_key}");
        let lock = self.acquire_flight_lock(&flight_key).await;
        let _guard = lock.lock().await;

        let now_after = unix_timestamp();
        let existing = db.get_economy_snapshot(league, &cache_key)?;
        if !force_refresh {
            if let Some(snap) = existing.as_ref() {
                if now_after.saturating_sub(snap.fetched_at) < SNAPSHOT_TTL_SECS {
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
            name: "Forbidden Rites".to_string(),
            display_name: "Forbidden Rites".to_string(),
            url: "forbiddenrites".to_string(),
            hardcore: false,
            indexed: true,
            is_default: true,
        },
        LeagueInfo {
            name: "HC Forbidden Rites".to_string(),
            display_name: "HC Forbidden Rites".to_string(),
            url: "forbiddenriteshc".to_string(),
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
            assert_eq!(icon.content_type, "image/png");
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
