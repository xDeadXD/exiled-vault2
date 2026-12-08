use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, USER_AGENT as HDR_USER_AGENT};
use reqwest::StatusCode;
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::net::rate_limiter::{parse_retry_after, GggRateLimiter};
use crate::net::{build_http_client, USER_AGENT};

/// Response returned from a rate-limited `pathofexile.com` HTTP request.
#[derive(Debug, Clone)]
pub struct GggHttpResponse {
    pub status: u16,
    pub body: String,
}

/// Unified HTTP helper for every outbound request to `pathofexile.com`.
/// Guarantees descriptive `User-Agent`, scoped `GggRateLimiter` enforcement,
/// and clean diagnostics for `401 Unauthorized`, Cloudflare challenges, and `429 RateLimited`.
pub struct GggHttpClient {
    client: reqwest::Client,
}

impl GggHttpClient {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            client: build_http_client(20)?,
        })
    }

    pub async fn get_text(
        &self,
        limiter: &GggRateLimiter,
        scope: &str,
        url: &str,
        cookie_header: Option<&str>,
    ) -> AppResult<GggHttpResponse> {
        limiter.acquire_scoped(scope).await;

        let mut req = self
            .client
            .get(url)
            .header(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT))
            .header(ACCEPT, HeaderValue::from_static("application/json, text/html;q=0.9, */*;q=0.8"));

        if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
            let val = HeaderValue::from_str(cookie)
                .map_err(|e| AppError::InvalidInput(format!("Invalid session cookie header: {e}")))?;
            req = req.header(COOKIE, val);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| AppError::Network(format!("pathofexile.com GET failed: {e}")))?;

        let status = resp.status();
        let headers = resp.headers().clone();
        limiter.update_from_headers_scoped(scope, &headers).await;
        let retry_after_secs = parse_retry_after(&headers);

        let body = resp
            .text()
            .await
            .map_err(|e| AppError::Network(format!("Failed reading pathofexile.com body: {e}")))?;

        classify_ggg_status(status, &headers, &body, retry_after_secs)?;

        Ok(GggHttpResponse {
            status: status.as_u16(),
            body,
        })
    }

    pub async fn post_json<B: Serialize + ?Sized>(
        &self,
        limiter: &GggRateLimiter,
        scope: &str,
        url: &str,
        cookie_header: Option<&str>,
        payload: &B,
    ) -> AppResult<GggHttpResponse> {
        limiter.acquire_scoped(scope).await;

        let mut req = self
            .client
            .post(url)
            .header(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT))
            .header(ACCEPT, HeaderValue::from_static("application/json"))
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .json(payload);

        if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
            let val = HeaderValue::from_str(cookie)
                .map_err(|e| AppError::InvalidInput(format!("Invalid session cookie header: {e}")))?;
            req = req.header(COOKIE, val);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| AppError::Network(format!("pathofexile.com POST failed: {e}")))?;

        let status = resp.status();
        let headers = resp.headers().clone();
        limiter.update_from_headers_scoped(scope, &headers).await;
        let retry_after_secs = parse_retry_after(&headers);

        let body = resp
            .text()
            .await
            .map_err(|e| AppError::Network(format!("Failed reading pathofexile.com body: {e}")))?;

        classify_ggg_status(status, &headers, &body, retry_after_secs)?;

        Ok(GggHttpResponse {
            status: status.as_u16(),
            body,
        })
    }
}

pub fn looks_like_cloudflare_challenge(status: StatusCode, headers: &HeaderMap, body: &str) -> bool {
    if status != StatusCode::FORBIDDEN && status != StatusCode::SERVICE_UNAVAILABLE {
        return false;
    }
    let has_cf_header = headers.get("cf-mitigated").is_some()
        || headers
            .get("server")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_ascii_lowercase().contains("cloudflare"))
            .unwrap_or(false);
    let lower = body.to_ascii_lowercase();
    let has_cf_markup = lower.contains("just a moment")
        || lower.contains("cf-challenge")
        || lower.contains("challenge-platform")
        || lower.contains("enable javascript and cookies");
    has_cf_header && has_cf_markup
}

fn classify_ggg_status(
    status: StatusCode,
    headers: &HeaderMap,
    body: &str,
    retry_after_secs: Option<u64>,
) -> AppResult<()> {
    if status == StatusCode::UNAUTHORIZED {
        return Err(AppError::Unauthorized(
            "GGG session unauthorized or expired. Please reconnect your GGG account in Settings."
                .to_string(),
        ));
    }

    if looks_like_cloudflare_challenge(status, headers, body) {
        return Err(AppError::CloudflareBlocked(
            "Cloudflare verification is required by pathofexile.com. Re-open the GGG Login window in Settings to refresh your session."
                .to_string(),
        ));
    }

    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry_hint = retry_after_secs
            .map(|s| format!(" Retry after {s}s."))
            .unwrap_or_default();
        return Err(AppError::RateLimited(format!(
            "pathofexile.com rate limit reached (HTTP 429).{retry_hint}"
        )));
    }

    if status == StatusCode::FORBIDDEN {
        return Err(AppError::Unauthorized(
            "Access denied by pathofexile.com (HTTP 403). Verify your GGG login session in Settings."
                .to_string(),
        ));
    }

    if !status.is_success() {
        // Check if GGG returned a structured JSON error message
        let api_msg = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            });
        let detail = api_msg.unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        return Err(AppError::Network(format!(
            "pathofexile.com returned error ({}): {detail}",
            status.as_u16()
        )));
    }

    Ok(())
}
