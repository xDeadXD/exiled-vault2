use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};
use url::Url;

use crate::db::{unix_timestamp, CachedPoe2ScoutUniques, Database};
use crate::error::{AppError, AppResult};
use crate::net::{build_http_client, build_http_client_with_timeouts};

const POE2SCOUT_BASE: &str = "https://api.poe2scout.com/poe2/Leagues";

/// Polite 60-minute SQLite TTL for `api.poe2scout.com` Unique item prices.
pub const POE2SCOUT_TTL_SECS: i64 = 60 * 60;

/// Verified PoE 2 Unique categories from `https://api.poe2scout.com/poe2/Leagues/{league}/Items/Categories`.
const UNIQUE_CATEGORIES: &[&str] = &[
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ScoutUniquePageResponse {
    #[serde(default)]
    pages: u32,
    #[serde(default)]
    items: Vec<ScoutUniqueItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ScoutUniqueItem {
    #[serde(default)]
    name: String,
    #[serde(rename = "Type", default)]
    base_type: String,
    #[serde(default)]
    category_api_id: String,
    #[serde(default)]
    icon_url: String,
    #[serde(default)]
    current_price: Option<f64>,
    #[serde(default)]
    current_quantity: Option<u64>,
}

/// Polite SQLite-cached client for `api.poe2scout.com` Unique item valuations (60-min TTL).
pub struct Poe2ScoutClient {
    client: reqwest::Client,
}

impl Poe2ScoutClient {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            client: build_http_client(15)?,
        })
    }

    /// Returns cached or freshly synced PoE 2 Unique item prices (denominated in Exalted Orbs)
    /// for the requested league, honoring the polite 60-minute SQLite TTL.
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
                    if let Ok(entries) = serde_json::from_str::<Vec<UniquePriceEntry>>(&c.payload_json)
                    {
                        return Ok(entries);
                    }
                }
            }
        }

        match self.fetch_all_unique_categories(league).await {
            Ok(entries) if !entries.is_empty() => {
                let payload_json = serde_json::to_string(&entries)?;
                db.upsert_poe2scout_unique_cache(&CachedPoe2ScoutUniques {
                    league: league.to_string(),
                    fetched_at: unix_timestamp(),
                    payload_json,
                })?;
                info!(
                    "Cached {} PoE 2 unique item prices from api.poe2scout.com for '{}'",
                    entries.len(),
                    league
                );
                Ok(entries)
            }
            Ok(_) => {
                if let Some(stale) = cached {
                    if let Ok(entries) =
                        serde_json::from_str::<Vec<UniquePriceEntry>>(&stale.payload_json)
                    {
                        return Ok(entries);
                    }
                }
                Ok(Vec::new())
            }
            Err(err) => {
                warn!("api.poe2scout.com unique sync failed for '{league}': {err}");
                if let Some(stale) = cached {
                    if let Ok(entries) =
                        serde_json::from_str::<Vec<UniquePriceEntry>>(&stale.payload_json)
                    {
                        return Ok(entries);
                    }
                }
                Err(err)
            }
        }
    }

    async fn fetch_all_unique_categories(&self, league: &str) -> AppResult<Vec<UniquePriceEntry>> {
        let encoded_league = url::form_urlencoded::byte_serialize(league.as_bytes())
            .collect::<String>()
            .replace('+', "%20");

        let mut dedup: HashMap<(String, String), UniquePriceEntry> = HashMap::new();

        for category in UNIQUE_CATEGORIES {
            let mut page = 1u32;
            let max_pages_guard = 6u32; // Bounded pagination safety cap per category

            while page <= max_pages_guard {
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
                let resp = self
                    .client
                    .get(url)
                    .send()
                    .await
                    .map_err(|e| AppError::Network(format!("poe2scout request failed: {e}")))?;

                if resp.status() == reqwest::StatusCode::NOT_FOUND
                    || resp.status() == reqwest::StatusCode::BAD_REQUEST
                {
                    break;
                }
                if !resp.status().is_success() {
                    return Err(AppError::Network(format!(
                        "poe2scout returned HTTP {} for {league}/{category}",
                        resp.status().as_u16()
                    )));
                }

                let parsed: ScoutUniquePageResponse = resp.json().await.map_err(|e| {
                    AppError::Network(format!("Invalid poe2scout unique JSON: {e}"))
                })?;

                for item in parsed.items {
                    let Some(price) = item.current_price.filter(|p| p.is_finite() && *p > 0.0)
                    else {
                        continue;
                    };
                    let name = item.name.trim().to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let base = item.base_type.trim().to_string();
                    let icon = normalize_scout_icon_url(&item.icon_url);
                    let key = (name.to_ascii_lowercase(), base.to_ascii_lowercase());
                    dedup.insert(
                        key,
                        UniquePriceEntry {
                            name,
                            base_type: base,
                            category: if item.category_api_id.is_empty() {
                                (*category).to_string()
                            } else {
                                item.category_api_id
                            },
                            icon_url: icon,
                            price_exalt: price,
                            quantity: item.current_quantity.unwrap_or(0),
                        },
                    );
                }

                if page >= parsed.pages || parsed.pages == 0 {
                    break;
                }
                page += 1;
            }
        }

        Ok(dedup.into_values().collect())
    }

    /// Tightly bounded (`<= 2s`) single-category `poe2scout` Unique lookup used ONLY on cold
    /// starts when `poe2scout_unique_cache` has no rows for `league` yet, keeping `Ctrl+D` fast.
    pub async fn fetch_category_uniques_fast(
        league: &str,
        category: &str,
    ) -> AppResult<Vec<UniquePriceEntry>> {
        let client = build_http_client_with_timeouts(2, 2)?;
        let encoded_league = url::form_urlencoded::byte_serialize(league.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        let mut url = Url::parse(&format!(
            "{POE2SCOUT_BASE}/{encoded_league}/Uniques/ByCategory"
        ))
        .map_err(|e| AppError::InvalidInput(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("category", category)
            .append_pair("page", "1")
            .append_pair("perPage", "100")
            .append_pair("referenceCurrency", "exalted");

        let resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| AppError::Network(format!("poe2scout fast category fetch failed: {e}")))?;

        if !resp.status().is_success() {
            return Ok(Vec::new());
        }

        let parsed: ScoutUniquePageResponse = resp
            .json()
            .await
            .map_err(|e| AppError::Network(format!("Invalid poe2scout unique JSON: {e}")))?;

        let mut out = Vec::with_capacity(parsed.items.len());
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
        Ok(out)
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
