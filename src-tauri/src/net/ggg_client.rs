use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, USER_AGENT as HDR_USER_AGENT};
use reqwest::StatusCode;
use serde::Serialize;

use crate::clipboard::is_approved_trade2_host;
use crate::error::{AppError, AppResult};
use crate::net::rate_limiter::{parse_retry_after, GggRateLimiter};
use crate::net::USER_AGENT;

const INTERACTIVE_CONNECT_TIMEOUT_SECS: u64 = 5;
const INTERACTIVE_TOTAL_TIMEOUT_SECS: u64 = 12;

fn build_ggg_reqwest_client(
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
        // Strict no-redirect policy prevents cross-host/English redirect escapes (e.g. tw -> www).
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Network(format!("Failed to initialize GGG HTTP client: {e}")))
}

/// Resolved outbound security policy for an approved GGG / Trade2 URL.
/// Enforces exact-origin credential binding so `www.pathofexile.com` session cookies (`POESESSID` /
/// `cf_clearance`) are NEVER sent to localized sibling subdomains (`de.pathofexile.com`,
/// `fr.pathofexile.com`, `jp.pathofexile.com`, etc.), Kakao, or OAuth API hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboundGggPolicy {
    pub origin: String,
    pub host: String,
    pub allow_www_session_cookie: bool,
    pub allow_oauth_bearer: bool,
}

const APPROVED_GGG_PATH_PREFIXES: &[&str] = &[
    "/api/trade2/data/",
    "/api/trade2/search/poe2/",
    "/api/trade2/fetch/",
    "/api/trade2/history/poe2/",
    "/my-account",
    "/api/profile",
    "/character-window/",
];

pub fn is_www_session_origin(origin_or_url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(origin_or_url) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.port().is_none()
        && parsed.port_or_known_default() == Some(443)
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("www.pathofexile.com"))
}

/// Validates that an outbound Trade/GGG request URL uses strict HTTPS, default port 443 only,
/// no embedded credentials, an approved compiled host, and an approved API path prefix with no
/// traversal segments. Returns exact-origin credential permissions.
pub fn resolve_outbound_ggg_policy(url: &str) -> AppResult<OutboundGggPolicy> {
    let parsed = url::Url::parse(url)
        .map_err(|e| AppError::InvalidInput(format!("Invalid Trade request URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput(
            "Only HTTPS Trade endpoints are allowed.".to_string(),
        ));
    }
    if parsed.port().is_some()
        || parsed.port_or_known_default() != Some(443)
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(AppError::InvalidInput(
            "Custom ports and embedded credentials are not allowed in Trade URLs.".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::InvalidInput("Trade URL missing host.".to_string()))?
        .to_ascii_lowercase();
    let approved = is_approved_trade2_host(&host) || host == "api.pathofexile.com";
    if !approved {
        return Err(AppError::InvalidInput(format!(
            "Blocked unapproved Trade host '{host}'."
        )));
    }

    let raw_path = parsed.path();
    if raw_path.contains("..")
        || raw_path.contains('\\')
        || raw_path.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(AppError::InvalidInput(
            "Blocked malformed path in Trade request URL.".to_string(),
        ));
    }
    let path_lower = raw_path.to_ascii_lowercase();
    let path_approved = if host == "api.pathofexile.com" {
        path_lower.starts_with("/api/profile") || path_lower.starts_with("/character-window/")
    } else if host == "www.pathofexile.com" {
        APPROVED_GGG_PATH_PREFIXES
            .iter()
            .any(|p| path_lower.starts_with(p))
    } else {
        // Non-www approved Trade2 hosts (e.g., de/fr/jp/ko) only allow Trade2 API endpoints
        path_lower.starts_with("/api/trade2/data/")
            || path_lower.starts_with("/api/trade2/search/poe2/")
            || path_lower.starts_with("/api/trade2/fetch/")
    };
    if !path_approved {
        return Err(AppError::InvalidInput(format!(
            "Blocked unapproved Trade endpoint path '{raw_path}' on '{host}'."
        )));
    }

    // Strict exact-origin binding: www session cookies ONLY go to exact `https://www.pathofexile.com`.
    // Sibling subdomains (`de.pathofexile.com`, `fr.pathofexile.com`, etc.), Kakao, and OAuth API
    // hosts NEVER receive `www.pathofexile.com` cookies.
    let allow_www_session_cookie = host == "www.pathofexile.com";
    let allow_oauth_bearer = host == "api.pathofexile.com";

    Ok(OutboundGggPolicy {
        origin: format!("https://{host}"),
        host,
        allow_www_session_cookie,
        allow_oauth_bearer,
    })
}

/// Validates an outbound Trade/GGG URL and returns whether `https://www.pathofexile.com` session
/// cookies may be attached to this exact origin.
pub fn validate_ggg_request_url(url: &str) -> AppResult<bool> {
    resolve_outbound_ggg_policy(url).map(|p| p.allow_www_session_cookie)
}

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
    interactive_client: reqwest::Client,
}

impl GggHttpClient {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            client: build_ggg_reqwest_client(5, 20)?,
            interactive_client: build_ggg_reqwest_client(
                INTERACTIVE_CONNECT_TIMEOUT_SECS,
                INTERACTIVE_TOTAL_TIMEOUT_SECS,
            )?,
        })
    }

    /// Interactive GET with strict 5s connect / 12s total timeout and non-blocking rate-limit
    /// fast-fail whenever waiting would exceed `max_rate_limit_wait`.
    pub async fn get_text_interactive(
        &self,
        limiter: &GggRateLimiter,
        scope: &str,
        url: &str,
        cookie_header: Option<&str>,
        max_rate_limit_wait: Duration,
    ) -> AppResult<GggHttpResponse> {
        let allow_cookie = validate_ggg_request_url(url)?;
        if let Err(retry_secs) = limiter.try_acquire_scoped(scope, max_rate_limit_wait).await {
            return Err(AppError::RateLimitedRetry {
                retry_after_secs: retry_secs,
                message: format!("Trade is busy — ready in {retry_secs}s"),
            });
        }

        let mut req = self
            .interactive_client
            .get(url)
            .header(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT))
            .header(
                ACCEPT,
                HeaderValue::from_static("application/json, text/html;q=0.9, */*;q=0.8"),
            );

        if allow_cookie {
            if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
                let val = HeaderValue::from_str(cookie).map_err(|e| {
                    AppError::InvalidInput(format!("Invalid session cookie header: {e}"))
                })?;
                req = req.header(COOKIE, val);
            }
        }

        let io_fut = async {
            let resp = req.send().await.map_err(map_interactive_reqwest_error)?;
            let status = resp.status();
            let headers = resp.headers().clone();
            limiter.update_from_headers_scoped(scope, &headers).await;
            let retry_after_secs = parse_retry_after(&headers);
            let body = resp.text().await.map_err(map_interactive_reqwest_error)?;
            Ok::<_, AppError>((status, headers, body, retry_after_secs))
        };

        let (status, headers, body, retry_after_secs) =
            tokio::time::timeout(Duration::from_secs(INTERACTIVE_TOTAL_TIMEOUT_SECS), io_fut)
                .await
                .map_err(|_| {
                    AppError::Network(
                        "Trade search timed out — pathofexile.com did not respond in time. Please retry."
                            .to_string(),
                    )
                })??;

        classify_ggg_status_interactive(status, &headers, &body, retry_after_secs)?;

        Ok(GggHttpResponse {
            status: status.as_u16(),
            body,
        })
    }

    /// Interactive POST JSON with strict 5s connect / 12s total timeout and non-blocking
    /// rate-limit fast-fail whenever waiting would exceed `max_rate_limit_wait`.
    pub async fn post_json_interactive<B: Serialize + ?Sized>(
        &self,
        limiter: &GggRateLimiter,
        scope: &str,
        url: &str,
        cookie_header: Option<&str>,
        payload: &B,
        max_rate_limit_wait: Duration,
    ) -> AppResult<GggHttpResponse> {
        let allow_cookie = validate_ggg_request_url(url)?;
        if let Err(retry_secs) = limiter.try_acquire_scoped(scope, max_rate_limit_wait).await {
            return Err(AppError::RateLimitedRetry {
                retry_after_secs: retry_secs,
                message: format!("Trade is busy — ready in {retry_secs}s"),
            });
        }

        let mut req = self
            .interactive_client
            .post(url)
            .header(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT))
            .header(ACCEPT, HeaderValue::from_static("application/json"))
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .json(payload);

        if allow_cookie {
            if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
                let val = HeaderValue::from_str(cookie).map_err(|e| {
                    AppError::InvalidInput(format!("Invalid session cookie header: {e}"))
                })?;
                req = req.header(COOKIE, val);
            }
        }

        let io_fut = async {
            let resp = req.send().await.map_err(map_interactive_reqwest_error)?;
            let status = resp.status();
            let headers = resp.headers().clone();
            limiter.update_from_headers_scoped(scope, &headers).await;
            let retry_after_secs = parse_retry_after(&headers);
            let body = resp.text().await.map_err(map_interactive_reqwest_error)?;
            Ok::<_, AppError>((status, headers, body, retry_after_secs))
        };

        let (status, headers, body, retry_after_secs) =
            tokio::time::timeout(Duration::from_secs(INTERACTIVE_TOTAL_TIMEOUT_SECS), io_fut)
                .await
                .map_err(|_| {
                    AppError::Network(
                        "Trade search timed out — pathofexile.com did not respond in time. Please retry."
                            .to_string(),
                    )
                })??;

        classify_ggg_status_interactive(status, &headers, &body, retry_after_secs)?;

        Ok(GggHttpResponse {
            status: status.as_u16(),
            body,
        })
    }

    pub async fn get_text(
        &self,
        limiter: &GggRateLimiter,
        scope: &str,
        url: &str,
        cookie_header: Option<&str>,
    ) -> AppResult<GggHttpResponse> {
        let allow_cookie = validate_ggg_request_url(url)?;
        limiter.acquire_scoped(scope).await;

        let mut req = self
            .client
            .get(url)
            .header(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT))
            .header(ACCEPT, HeaderValue::from_static("application/json, text/html;q=0.9, */*;q=0.8"));

        if allow_cookie {
            if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
                let val = HeaderValue::from_str(cookie).map_err(|e| {
                    AppError::InvalidInput(format!("Invalid session cookie header: {e}"))
                })?;
                req = req.header(COOKIE, val);
            }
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
        let allow_cookie = validate_ggg_request_url(url)?;
        limiter.acquire_scoped(scope).await;

        let mut req = self
            .client
            .post(url)
            .header(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT))
            .header(ACCEPT, HeaderValue::from_static("application/json"))
            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
            .json(payload);

        if allow_cookie {
            if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
                let val = HeaderValue::from_str(cookie).map_err(|e| {
                    AppError::InvalidInput(format!("Invalid session cookie header: {e}"))
                })?;
                req = req.header(COOKIE, val);
            }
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

    if status.is_redirection() {
        return Err(AppError::Network(format!(
            "Trade endpoint returned an unexpected redirect (HTTP {}). Cross-origin redirects are blocked.",
            status.as_u16()
        )));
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

fn map_interactive_reqwest_error(err: reqwest::Error) -> AppError {
    if err.is_timeout() {
        AppError::Network(
            "Trade search timed out — pathofexile.com did not respond in time. Please retry."
                .to_string(),
        )
    } else if err.is_connect() {
        AppError::Network(
            "Could not connect to pathofexile.com. Check your internet connection and retry."
                .to_string(),
        )
    } else {
        AppError::Network(format!("Trade search request failed: {err}"))
    }
}

fn classify_ggg_status_interactive(
    status: StatusCode,
    headers: &HeaderMap,
    body: &str,
    retry_after_secs: Option<u64>,
) -> AppResult<()> {
    if status == StatusCode::TOO_MANY_REQUESTS {
        let wait_secs = retry_after_secs.unwrap_or(15).max(1);
        return Err(AppError::RateLimitedRetry {
            retry_after_secs: wait_secs,
            message: format!("Trade is busy — ready in {wait_secs}s"),
        });
    }
    classify_ggg_status(status, headers, body, retry_after_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_origin_cookie_binding_blocks_cross_origin_and_subdomain_leaks() {
        // Exact www.pathofexile.com trade/account paths allow www session cookies
        assert!(validate_ggg_request_url("https://www.pathofexile.com/api/trade2/search/poe2/Standard").unwrap());
        assert!(validate_ggg_request_url("https://www.pathofexile.com/api/trade2/fetch/abc?query=q&realm=poe2").unwrap());
        assert!(validate_ggg_request_url("https://www.pathofexile.com/api/trade2/history/poe2/Standard").unwrap());
        assert!(validate_ggg_request_url("https://www.pathofexile.com/my-account").unwrap());

        // Localized sibling subdomains MUST NOT receive www.pathofexile.com session cookies!
        for url in [
            "https://de.pathofexile.com/api/trade2/search/poe2/Standard",
            "https://fr.pathofexile.com/api/trade2/data/stats",
            "https://jp.pathofexile.com/api/trade2/fetch/abc?query=q&realm=poe2",
            "https://poe.kakaogames.com/api/trade2/search/poe2/Standard",
        ] {
            let allow = validate_ggg_request_url(url).expect("approved trade2 origin");
            assert!(!allow, "must NEVER send www session cookie to {url}");
        }

        // OAuth API host allows bearer only, never www session cookies
        let api_pol = resolve_outbound_ggg_policy("https://api.pathofexile.com/api/profile").unwrap();
        assert!(!api_pol.allow_www_session_cookie);
        assert!(api_pol.allow_oauth_bearer);

        // Default port :443 on exact www.pathofexile.com normalizes to effective port 443
        assert!(validate_ggg_request_url("https://www.pathofexile.com:443/api/trade2/data/stats").unwrap());

        // Unapproved hosts, regional hosts, HTTP, non-443 ports,
        // embedded credentials, path traversal, and unapproved paths are strictly blocked.
        for blocked in [
            "http://www.pathofexile.com/api/trade2/data/stats",
            "https://www.pathofexile.com:8443/api/trade2/data/stats",
            "https://www.pathofexile.com:80/api/trade2/data/stats",
            "https://user:pass@www.pathofexile.com/api/trade2/data/stats",
            "https://www.pathofexile.com/api/trade2/../logout",
            "https://www.pathofexile.com/logout",
            "https://de.pathofexile.com/my-account",
            "https://pathofexile.tw/api/trade2/data/stats",
            "https://poe.game.qq.com/api/trade2/data/stats",
            "https://evil.pathofexile.com/api/trade2/data/stats",
            "https://example.com/api/trade2/data/stats",
        ] {
            assert!(
                validate_ggg_request_url(blocked).is_err(),
                "expected blocked URL: {blocked}"
            );
        }
    }
}
