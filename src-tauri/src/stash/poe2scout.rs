use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};
use url::Url;

use crate::db::{unix_timestamp, CachedPoe2ScoutUniques, Database};
use crate::error::{AppError, AppResult};
use crate::net::build_http_client_with_timeouts;

const POE2SCOUT_BASE: &str = "https://api.poe2scout.com/poe2/Leagues";

/// Polite 60-minute SQLite TTL for `api.poe2scout.com` Unique item valuations.
pub const POE2SCOUT_TTL_SECS: i64 = 60 * 60;

/// Maximum pagination safety cap per category (protects against upstream infinite `Pages`).
pub const POE2SCOUT_MAX_PAGES_PER_CATEGORY: u32 = 50;

/// Verified PoE 2 Unique categories from `https://api.poe2scout.com/poe2/Leagues/{league}/Items/Categories`.
pub const UNIQUE_CATEGORIES: &[&str] = &[
    "accessory",
    "armour",
    "flask",
    "jewel",
    "map",
    "weapon",
    "sanctum",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UniquePriceEntry {
    pub name: String,
    pub base_type: String,
    pub category: String,
    pub icon_url: String,
    pub price_exalt: f64,
    pub quantity: u64,
}

#[derive(Debug, Clone)]
pub struct ScoutPaginatedOutcome {
    /// All parsed Unique rows (including `price_exalt == 0.0` unpriced rows with valid icon URLs!).
    pub entries: Vec<UniquePriceEntry>,
    /// True only when EVERY requested category completed all reported pages without errors/aborts.
    pub is_complete: bool,
    /// Minimum retry-after delay reported by HTTP 429 or exponential backoff, if any.
    pub retry_after_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ScoutUniquePageResponse {
    #[serde(default)]
    pub pages: u32,
    #[serde(default)]
    pub items: Vec<ScoutUniqueItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ScoutUniqueItem {
    #[serde(default)]
    pub name: String,
    #[serde(rename = "Type", default)]
    pub base_type: String,
    #[serde(default)]
    pub category_api_id: String,
    #[serde(default)]
    pub icon_url: String,
    #[serde(default)]
    pub current_price: Option<f64>,
    #[serde(default)]
    pub current_quantity: Option<u64>,
}

#[derive(Debug, Default, Clone)]
struct LeagueBackoffState {
    consecutive_failures: u32,
    next_allowed_unix: i64,
}

static LEAGUE_INFLIGHT: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    OnceLock::new();
static LEAGUE_BACKOFF: OnceLock<Mutex<HashMap<String, LeagueBackoffState>>> = OnceLock::new();

fn league_flight_lock(league: &str) -> Arc<tokio::sync::Mutex<()>> {
    let key = league.trim().to_ascii_lowercase();
    let map_lock = LEAGUE_INFLIGHT.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(key)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

/// Checks if a league is currently in failure/429 backoff; returns remaining seconds if blocked.
pub fn scout_backoff_remaining_secs(league: &str, now: i64) -> Option<u64> {
    let key = league.trim().to_ascii_lowercase();
    let map_lock = LEAGUE_BACKOFF.get_or_init(|| Mutex::new(HashMap::new()));
    let map = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    map.get(&key)
        .filter(|st| st.next_allowed_unix > now)
        .map(|st| (st.next_allowed_unix - now) as u64)
}

/// Schedules exponential backoff (1m -> 5m -> 15m), respecting any explicit `Retry-After` minimum.
pub fn record_scout_failure(league: &str, now: i64, retry_after_secs: Option<u64>) -> u64 {
    let key = league.trim().to_ascii_lowercase();
    let map_lock = LEAGUE_BACKOFF.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    let st = map.entry(key).or_default();
    st.consecutive_failures = st.consecutive_failures.saturating_add(1);
    let base_delay = match st.consecutive_failures {
        1 => 60u64,
        2 => 5 * 60,
        _ => 15 * 60,
    };
    let delay = retry_after_secs.unwrap_or(0).max(base_delay);
    st.next_allowed_unix = now + delay as i64;
    delay
}

/// Resets failure backoff after a clean successful fetch.
pub fn record_scout_success(league: &str) {
    let key = league.trim().to_ascii_lowercase();
    let map_lock = LEAGUE_BACKOFF.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    map.remove(&key);
}

/// Pure page parser decoupled from positive-price filtering so icon metadata is NEVER dropped
/// for unpriced Uniques (`price_exalt == 0.0`), while valuation callers filter `price_exalt > 0.0`.
pub fn parse_scout_page_entries(
    category: &str,
    parsed: ScoutUniquePageResponse,
) -> (Vec<UniquePriceEntry>, u32, String) {
    let mut out = Vec::with_capacity(parsed.items.len());
    let mut fp_parts: Vec<String> = Vec::with_capacity(parsed.items.len());

    for item in parsed.items {
        let name = item.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let base = item.base_type.trim().to_string();
        let icon = normalize_scout_icon_url(&item.icon_url);
        let price = item
            .current_price
            .filter(|p| p.is_finite() && *p > 0.0)
            .unwrap_or(0.0);
        fp_parts.push(format!(
            "{}::{}",
            name.to_ascii_lowercase(),
            base.to_ascii_lowercase()
        ));
        out.push(UniquePriceEntry {
            name,
            base_type: base,
            category: if item.category_api_id.is_empty() {
                category.to_string()
            } else {
                item.category_api_id
            },
            icon_url: icon,
            price_exalt: price,
            quantity: item.current_quantity.unwrap_or(0),
        });
    }
    fp_parts.sort();
    let fingerprint = fp_parts.join("|");
    (out, parsed.pages, fingerprint)
}

/// Polite SQLite-cached client for `api.poe2scout.com` Unique item valuations & artwork metadata.
/// Uses a single 10-second deadline per request, one in-flight sync per league, full pagination
/// with repeated-page abort, and never poisons the 60-minute valuation cache on partial/empty runs.
pub struct Poe2ScoutClient {
    client: reqwest::Client,
}

impl Poe2ScoutClient {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            client: build_http_client_with_timeouts(10, 10)?,
        })
    }

    /// Returns cached or freshly synced PoE 2 Unique item **valuations** (strictly finite positive
    /// Exalted Orb prices) honoring the 60-minute SQLite TTL and never replacing a full valuation
    /// snapshot with partial/empty data.
    pub async fn get_unique_prices(
        &self,
        db: &Database,
        league: &str,
        force_refresh: bool,
    ) -> AppResult<Vec<UniquePriceEntry>> {
        let now = unix_timestamp();
        let cached = db.get_poe2scout_unique_cache(league)?;

        if !force_refresh {
            if let Some(ref c) = cached {
                if now.saturating_sub(c.fetched_at) < POE2SCOUT_TTL_SECS {
                    if let Ok(entries) =
                        serde_json::from_str::<Vec<UniquePriceEntry>>(&c.payload_json)
                    {
                        if !entries.is_empty() {
                            return Ok(entries
                                .into_iter()
                                .filter(|e| e.price_exalt.is_finite() && e.price_exalt > 0.0)
                                .collect());
                        }
                    }
                }
            }
        }

        let outcome = self
            .fetch_categories_paginated(league, UNIQUE_CATEGORIES, None)
            .await?;

        let priced: Vec<UniquePriceEntry> = outcome
            .entries
            .into_iter()
            .filter(|e| e.price_exalt.is_finite() && e.price_exalt > 0.0)
            .collect();

        if !priced.is_empty() && outcome.is_complete {
            let payload_json = serde_json::to_string(&priced)?;
            db.upsert_poe2scout_unique_cache(&CachedPoe2ScoutUniques {
                league: league.to_string(),
                fetched_at: unix_timestamp(),
                payload_json,
            })?;
            info!(
                "Cached {} PoE 2 unique item prices from api.poe2scout.com for '{}'",
                priced.len(),
                league
            );
            return Ok(priced);
        }

        // Preserve existing full snapshot rather than overwriting with partial/empty response!
        if let Some(stale) = cached {
            if let Ok(entries) = serde_json::from_str::<Vec<UniquePriceEntry>>(&stale.payload_json)
            {
                if !entries.is_empty() {
                    return Ok(entries
                        .into_iter()
                        .filter(|e| e.price_exalt.is_finite() && e.price_exalt > 0.0)
                        .collect());
                }
            }
        }

        // Only persist partial data when no prior snapshot existed, without poisoning full TTL
        // if incomplete (keep caller able to use what succeeded).
        Ok(priced)
    }

    /// Shared full-page paginated iterator across categories (optionally prioritizing a specific
    /// visible category first for rapid Select Item picker hydration).
    /// Extracts icon metadata BEFORE price filtering, enforces 1 in-flight request per league,
    /// max 50 pages/category, repeated-page fingerprint abort, and 429/backoff handling.
    pub async fn fetch_categories_paginated(
        &self,
        league: &str,
        categories: &[&str],
        priority_category: Option<&str>,
    ) -> AppResult<ScoutPaginatedOutcome> {
        let now = unix_timestamp();
        if let Some(rem) = scout_backoff_remaining_secs(league, now) {
            return Ok(ScoutPaginatedOutcome {
                entries: Vec::new(),
                is_complete: false,
                retry_after_secs: Some(rem),
            });
        }

        let flight_lock = league_flight_lock(league);
        let _flight_guard = flight_lock.lock().await;

        let now2 = unix_timestamp();
        if let Some(rem) = scout_backoff_remaining_secs(league, now2) {
            return Ok(ScoutPaginatedOutcome {
                entries: Vec::new(),
                is_complete: false,
                retry_after_secs: Some(rem),
            });
        }

        let encoded_league = url::form_urlencoded::byte_serialize(league.as_bytes())
            .collect::<String>()
            .replace('+', "%20");

        let mut ordered_cats: Vec<&str> = Vec::with_capacity(categories.len());
        if let Some(prio) = priority_category {
            if categories.contains(&prio) {
                ordered_cats.push(prio);
            }
        }
        for &c in categories {
            if !ordered_cats.contains(&c) {
                ordered_cats.push(c);
            }
        }

        let mut dedup: HashMap<(String, String), UniquePriceEntry> = HashMap::new();
        let mut is_complete = true;
        let mut rate_limit_retry: Option<u64> = None;

        'cat_loop: for category in ordered_cats {
            let mut page = 1u32;
            let mut seen_fingerprints: HashSet<String> = HashSet::new();

            while page <= POE2SCOUT_MAX_PAGES_PER_CATEGORY {
                let mut url = Url::parse(&format!(
                    "{POE2SCOUT_BASE}/{encoded_league}/Uniques/ByCategory"
                ))
                .map_err(|e| AppError::InvalidInput(e.to_string()))?;

                url.query_pairs_mut()
                    .append_pair("category", category)
                    .append_pair("page", &page.to_string())
                    .append_pair("perPage", "100")
                    .append_pair("referenceCurrency", "exalted");

                debug!("GET {}", url);
                let resp = match self.client.get(url).send().await {
                    Ok(r) => r,
                    Err(err) => {
                        warn!("poe2scout request failed for {league}/{category} p{page}: {err}");
                        is_complete = false;
                        break;
                    }
                };

                if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    let retry_hdr = resp
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok());
                    let delay = record_scout_failure(league, unix_timestamp(), retry_hdr);
                    is_complete = false;
                    rate_limit_retry = Some(delay);
                    break 'cat_loop;
                }

                if resp.status() == reqwest::StatusCode::NOT_FOUND
                    || resp.status() == reqwest::StatusCode::BAD_REQUEST
                {
                    break;
                }

                if !resp.status().is_success() {
                    warn!(
                        "poe2scout returned HTTP {} for {league}/{category} p{page}",
                        resp.status().as_u16()
                    );
                    is_complete = false;
                    break;
                }

                let parsed: ScoutUniquePageResponse = match resp.json().await {
                    Ok(p) => p,
                    Err(err) => {
                        warn!("Invalid poe2scout unique JSON for {league}/{category} p{page}: {err}");
                        is_complete = false;
                        break;
                    }
                };

                let (page_entries, reported_pages, fp) = parse_scout_page_entries(category, parsed);
                if page_entries.is_empty() {
                    break;
                }
                if !seen_fingerprints.insert(fp) {
                    warn!(
                        "Aborting poe2scout pagination for {league}/{category} at p{page}: repeated page content"
                    );
                    is_complete = false;
                    break;
                }

                for entry in page_entries {
                    let key = (
                        entry.name.to_ascii_lowercase(),
                        entry.base_type.to_ascii_lowercase(),
                    );
                    dedup
                        .entry(key)
                        .and_modify(|existing| {
                            if existing.icon_url.is_empty() && !entry.icon_url.is_empty() {
                                existing.icon_url = entry.icon_url.clone();
                            }
                            if existing.price_exalt <= 0.0 && entry.price_exalt > 0.0 {
                                existing.price_exalt = entry.price_exalt;
                                existing.quantity = entry.quantity;
                            }
                        })
                        .or_insert(entry);
                }

                if page >= reported_pages || reported_pages == 0 {
                    break;
                }
                page += 1;
            }
        }

        let entries: Vec<UniquePriceEntry> = dedup.into_values().collect();
        if is_complete && !entries.is_empty() {
            record_scout_success(league);
        } else if entries.is_empty() && rate_limit_retry.is_none() {
            let delay = record_scout_failure(league, unix_timestamp(), None);
            rate_limit_retry = Some(delay);
        }

        Ok(ScoutPaginatedOutcome {
            entries,
            is_complete,
            retry_after_secs: rate_limit_retry,
        })
    }

    /// Background-safe single-category full-page fetch sharing the exact paginated iterator.
    pub async fn fetch_category_all_pages(
        &self,
        league: &str,
        category: &str,
    ) -> AppResult<ScoutPaginatedOutcome> {
        self.fetch_categories_paginated(league, &[category], Some(category))
            .await
    }
}

pub fn normalize_scout_icon_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // poe2scout occasionally returns `https://web.poecdn.com//gen/image/...`
    trimmed.replace("web.poecdn.com//gen/image/", "web.poecdn.com/gen/image/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_scout_page_preserves_unpriced_icons_and_computes_deterministic_fingerprint() {
        let resp = ScoutUniquePageResponse {
            pages: 2,
            items: vec![
                ScoutUniqueItem {
                    name: "Unpriced Relic".to_string(),
                    base_type: "Diamond".to_string(),
                    category_api_id: "jewel".to_string(),
                    icon_url: "https://web.poecdn.com//gen/image/unpriced.png".to_string(),
                    current_price: None,
                    current_quantity: Some(0),
                },
                ScoutUniqueItem {
                    name: "From Nothing".to_string(),
                    base_type: "Diamond".to_string(),
                    category_api_id: "jewel".to_string(),
                    icon_url: "https://web.poecdn.com/gen/image/from_nothing.png".to_string(),
                    current_price: Some(120.0),
                    current_quantity: Some(5),
                },
            ],
        };
        let (entries, pages, fp) = parse_scout_page_entries("jewel", resp);
        assert_eq!(pages, 2);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].price_exalt, 0.0);
        assert_eq!(
            entries[0].icon_url,
            "https://web.poecdn.com/gen/image/unpriced.png"
        );
        assert!(fp.contains("from nothing::diamond"));
        assert!(fp.contains("unpriced relic::diamond"));
    }

    #[test]
    fn backoff_escalates_1m_5m_15m_respects_retry_after_and_resets_on_success() {
        let league = "TestBackoffLeague_v116";
        record_scout_success(league);
        let d1 = record_scout_failure(league, 1000, None);
        assert_eq!(d1, 60);
        assert_eq!(scout_backoff_remaining_secs(league, 1020), Some(40));

        let d2 = record_scout_failure(league, 1100, Some(420));
        assert_eq!(d2, 420); // Retry-After > 5m (300s)

        let d3 = record_scout_failure(league, 1600, None);
        assert_eq!(d3, 900); // 15m cap

        record_scout_success(league);
        assert_eq!(scout_backoff_remaining_secs(league, 1601), None);
    }
}
