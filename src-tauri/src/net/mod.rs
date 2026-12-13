pub mod ggg_client;
pub mod rate_limiter;

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, USER_AGENT as HDR_USER_AGENT};

use crate::error::{AppError, AppResult};

/// Descriptive User-Agent sent on every outbound HTTP request per GGG ToS and poe.ninja etiquette.
pub const USER_AGENT: &str =
    "ExileVaultII/1.1.2 (https://github.com/exilevault/exile-vault-2; contact: dev@exilevault.local)";

pub fn build_http_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
    build_http_client_with_timeouts(10, timeout_secs)
}

pub fn build_http_client_with_timeouts(
    connect_timeout_secs: u64,
    total_timeout_secs: u64,
) -> AppResult<reqwest::Client> {
    let mut default_headers = HeaderMap::new();
    default_headers.insert(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT));
    default_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));

    reqwest::Client::builder()
        .default_headers(default_headers)
        .timeout(Duration::from_secs(total_timeout_secs))
        .connect_timeout(Duration::from_secs(connect_timeout_secs))
        .pool_max_idle_per_host(6)
        .build()
        .map_err(|e| AppError::Network(format!("Failed to initialize HTTP client: {e}")))
}
