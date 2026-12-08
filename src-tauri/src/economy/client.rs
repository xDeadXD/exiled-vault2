use serde::Deserialize;
use tracing::{debug, warn};
use url::Url;

use crate::economy::types::{
    LeagueInfo, NinjaExchangeOverview, NinjaIndexState, NinjaStashItemOverview,
};
use crate::error::{AppError, AppResult};
use crate::net::build_http_client;
use crate::net::rate_limiter::GggRateLimiter;

const POE_NINJA_BASE: &str = "https://poe.ninja/poe2/api";

#[derive(Debug, Deserialize)]
struct Trade2LeaguesResponse {
    result: Vec<Trade2LeagueItem>,
}

#[derive(Debug, Deserialize)]
struct Trade2LeagueItem {
    id: String,
    text: String,
}

/// Pure-Rust async HTTP client for `poe.ninja` PoE 2 public economy endpoints,
/// with polite rate-limited fallback to GGG `/api/trade2/data/leagues` for league discovery.
pub struct EconomyHttpClient {
    client: reqwest::Client,
}

impl EconomyHttpClient {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            client: build_http_client(18)?,
        })
    }

    pub async fn fetch_leagues(&self, ggg_limiter: &GggRateLimiter) -> AppResult<Vec<LeagueInfo>> {
        let url = format!("{POE_NINJA_BASE}/data/index-state");
        match self.client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let parsed: NinjaIndexState = resp.json().await.map_err(|e| {
                    AppError::Network(format!("Failed parsing poe.ninja index-state: {e}"))
                })?;
                let leagues = map_ninja_leagues(parsed);
                if !leagues.is_empty() {
                    return Ok(leagues);
                }
            }
            Ok(resp) => {
                warn!(
                    "poe.ninja index-state returned HTTP {}; trying GGG trade2 leagues fallback",
                    resp.status().as_u16()
                );
            }
            Err(err) => {
                warn!(
                    "poe.ninja index-state unreachable ({err}); trying GGG trade2 leagues fallback"
                );
            }
        }

        // Fallback: official PoE 2 Trade leagues endpoint (through GGG token-bucket limiter)
        ggg_limiter.acquire().await;
        let resp = self
            .client
            .get("https://www.pathofexile.com/api/trade2/data/leagues")
            .send()
            .await
            .map_err(|e| AppError::Network(format!("Failed fetching PoE 2 leagues: {e}")))?;
        ggg_limiter.update_from_headers(resp.headers()).await;

        if !resp.status().is_success() {
            return Err(AppError::Network(format!(
                "GGG trade2 leagues returned HTTP {}",
                resp.status().as_u16()
            )));
        }

        let parsed: Trade2LeaguesResponse = resp
            .json()
            .await
            .map_err(|e| AppError::Network(format!("Invalid trade2 leagues JSON: {e}")))?;

        let mut default_assigned = false;
        let mut out = Vec::new();
        for item in parsed.result {
            let lower = item.id.to_ascii_lowercase();
            let hardcore = lower.starts_with("hc ") || lower == "hardcore";
            let is_perm = lower == "standard" || lower == "hardcore";
            let is_default = !default_assigned && !hardcore && !is_perm;
            if is_default {
                default_assigned = true;
            }
            out.push(LeagueInfo {
                name: item.id.clone(),
                display_name: item.text,
                url: lower.replace(' ', ""),
                hardcore,
                indexed: true,
                is_default,
            });
        }

        if !default_assigned {
            if let Some(first) = out.first_mut() {
                first.is_default = true;
            }
        }

        Ok(out)
    }

    pub async fn fetch_exchange_overview(
        &self,
        league: &str,
        api_type: &str,
    ) -> AppResult<NinjaExchangeOverview> {
        let mut url = Url::parse(&format!("{POE_NINJA_BASE}/economy/exchange/current/overview"))
            .map_err(|e| AppError::InvalidInput(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("league", league)
            .append_pair("type", api_type);

        debug!("GET {}", url);
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| AppError::Network(format!("poe.ninja exchange fetch failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::NO_CONTENT || status == reqwest::StatusCode::NOT_FOUND {
            return Ok(NinjaExchangeOverview::default());
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(AppError::RateLimited(
                "poe.ninja rate limit exceeded; please retry shortly".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(AppError::Network(format!(
                "poe.ninja exchange overview returned HTTP {} for {}/{}",
                status.as_u16(),
                league,
                api_type
            )));
        }

        let text = resp
            .text()
            .await
            .map_err(|e| AppError::Network(format!("Failed reading poe.ninja response body: {e}")))?;
        if text.trim().is_empty() {
            return Ok(NinjaExchangeOverview::default());
        }

        serde_json::from_str::<NinjaExchangeOverview>(&text).map_err(|e| {
            AppError::Network(format!(
                "Failed parsing poe.ninja exchange JSON for {api_type}: {e}"
            ))
        })
    }

    /// Plug-and-play client for `poe.ninja` PoE 2 Stash Item Overview (uniques/equipment).
    /// Returns an empty overview gracefully when PoE 2 returns HTTP 404/204.
    pub async fn fetch_stash_item_overview(
        &self,
        league: &str,
        api_type: &str,
    ) -> AppResult<NinjaStashItemOverview> {
        let mut url = Url::parse(&format!("{POE_NINJA_BASE}/economy/stash/current/item/overview"))
            .map_err(|e| AppError::InvalidInput(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("league", league)
            .append_pair("type", api_type);

        debug!("GET {}", url);
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| AppError::Network(format!("poe.ninja stash fetch failed: {e}")))?;

        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::NO_CONTENT {
            return Ok(NinjaStashItemOverview::default());
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(AppError::RateLimited(
                "poe.ninja stash rate limit exceeded".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(AppError::Network(format!(
                "poe.ninja stash overview returned HTTP {} for {}/{}",
                status.as_u16(),
                league,
                api_type
            )));
        }

        let text = resp
            .text()
            .await
            .map_err(|e| AppError::Network(format!("Failed reading stash response body: {e}")))?;
        if text.trim().is_empty() {
            return Ok(NinjaStashItemOverview::default());
        }

        serde_json::from_str::<NinjaStashItemOverview>(&text).map_err(|e| {
            AppError::Network(format!(
                "Failed parsing poe.ninja stash JSON for {api_type}: {e}"
            ))
        })
    }
}

pub fn map_ninja_leagues(state: NinjaIndexState) -> Vec<LeagueInfo> {
    let mut out = Vec::new();
    let mut default_assigned = false;

    for lg in state.economy_leagues {
        if lg.is_private || lg.name.trim().is_empty() {
            continue;
        }
        let lower = lg.name.to_ascii_lowercase();
        let is_perm = lower == "standard" || lower == "hardcore";
        let is_default = !default_assigned && !lg.hardcore && !is_perm;
        if is_default {
            default_assigned = true;
        }
        let display_name = if lg.display_name.trim().is_empty() {
            lg.name.clone()
        } else {
            lg.display_name
        };
        out.push(LeagueInfo {
            name: lg.name,
            display_name,
            url: lg.url,
            hardcore: lg.hardcore,
            indexed: lg.indexed,
            is_default,
        });
    }

    if !default_assigned {
        if let Some(first) = out.first_mut() {
            first.is_default = true;
        }
    }

    out
}
