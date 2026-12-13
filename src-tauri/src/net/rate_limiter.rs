use std::collections::HashMap;
use std::time::{Duration, Instant};

use reqwest::header::HeaderMap;
use tokio::sync::Mutex;
use tracing::{debug, warn};

/// Single rate-limit bucket tuple parsed from GGG `X-Rate-Limit-{Rule}` / `-State` headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitWindow {
    pub max_hits: u32,
    pub period_secs: u64,
    pub penalty_secs: u64,
    pub current_hits: u32,
    pub active_penalty_secs: u64,
}

#[derive(Debug, Clone)]
struct RuleBucketState {
    windows: Vec<RateLimitWindow>,
    updated_at: Instant,
}

/// Shared Rust token-bucket rate limiter for all `pathofexile.com` HTTP requests.
/// Dynamically parses `X-Rate-Limit-Rules`, `X-Rate-Limit-{Rule}`, `X-Rate-Limit-{Rule}-State`,
/// and `Retry-After` headers to guarantee strict GGG Terms of Service compliance.
pub struct GggRateLimiter {
    state: Mutex<LimiterInner>,
}

struct ScopeState {
    rules: HashMap<String, RuleBucketState>,
    next_allowed_at: Instant,
}

impl ScopeState {
    fn new() -> Self {
        Self {
            rules: HashMap::new(),
            next_allowed_at: Instant::now(),
        }
    }
}

struct LimiterInner {
    scopes: HashMap<String, ScopeState>,
    min_spacing: Duration,
}

impl Default for GggRateLimiter {
    fn default() -> Self {
        Self::new(Duration::from_millis(350))
    }
}

impl GggRateLimiter {
    pub fn new(min_spacing: Duration) -> Self {
        Self {
            state: Mutex::new(LimiterInner {
                scopes: HashMap::new(),
                min_spacing,
            }),
        }
    }

    /// Acquires permission on the default `pathofexile.com` scope.
    pub async fn acquire(&self) {
        self.acquire_scoped("default").await;
    }

    /// Returns the remaining wait duration (rounded up to whole seconds, `0` when ready)
    /// for a named rate-limit scope without consuming or mutating quota state.
    pub async fn peek_wait_secs(&self, scope: &str) -> u64 {
        let inner = self.state.lock().await;
        let Some(bucket_scope) = inner.scopes.get(scope) else {
            return 0;
        };
        let wait = compute_required_wait(bucket_scope, Instant::now());
        ceil_duration_secs(wait)
    }

    /// Acquires permission for an interactive request on a named scope only if the required
    /// rate-limit wait is `<= max_wait`. When a longer cooldown is active, immediately returns
    /// `Err(retry_after_secs)` WITHOUT mutating `next_allowed_at` or blocking the caller.
    pub async fn try_acquire_scoped(&self, scope: &str, max_wait: Duration) -> Result<(), u64> {
        let sleep_for = {
            let mut inner = self.state.lock().await;
            let min_spacing = inner.min_spacing;
            let bucket_scope = inner
                .scopes
                .entry(scope.to_string())
                .or_insert_with(ScopeState::new);

            let now = Instant::now();
            let wait = compute_required_wait(bucket_scope, now);
            if wait > max_wait {
                return Err(ceil_duration_secs(wait).max(1));
            }
            let scheduled = now + wait;
            bucket_scope.next_allowed_at = scheduled + min_spacing;
            wait
        };

        if !sleep_for.is_zero() {
            debug!(
                "GggRateLimiter[{}] interactive wait {:?} before pathofexile.com request",
                scope, sleep_for
            );
            tokio::time::sleep(sleep_for).await;
        }
        Ok(())
    }

    /// Acquires permission to send a single request on a named `pathofexile.com` endpoint scope
    /// (e.g. `"trade2:search"`, `"trade2:fetch"`, `"trade2:history"`, `"web:profile"`),
    /// sleeping politely if any dynamic rule window is close to saturation or penalized.
    pub async fn acquire_scoped(&self, scope: &str) {
        let sleep_for = {
            let mut inner = self.state.lock().await;
            let min_spacing = inner.min_spacing;
            let bucket_scope = inner
                .scopes
                .entry(scope.to_string())
                .or_insert_with(ScopeState::new);

            let now = Instant::now();
            let wait = compute_required_wait(bucket_scope, now);
            let scheduled = now + wait;
            bucket_scope.next_allowed_at = scheduled + min_spacing;
            wait
        };

        if !sleep_for.is_zero() {
            debug!(
                "GggRateLimiter[{}] sleeping {:?} before pathofexile.com request",
                scope, sleep_for
            );
            tokio::time::sleep(sleep_for).await;
        }
    }

    /// Updates internal bucket states on the default scope from HTTP response headers.
    pub async fn update_from_headers(&self, headers: &HeaderMap) {
        self.update_from_headers_scoped("default", headers).await;
    }

    /// Updates internal bucket states on a named scope from HTTP response headers returned by `pathofexile.com`.
    pub async fn update_from_headers_scoped(&self, scope: &str, headers: &HeaderMap) {
        let parsed = parse_ggg_rate_limit_headers(headers);
        let retry_after = parse_retry_after(headers);

        if parsed.is_empty() && retry_after.is_none() {
            return;
        }

        let now = Instant::now();
        let mut inner = self.state.lock().await;
        let bucket_scope = inner
            .scopes
            .entry(scope.to_string())
            .or_insert_with(ScopeState::new);

        for (rule_name, windows) in parsed {
            for win in &windows {
                if win.active_penalty_secs > 0 {
                    warn!(
                        "GGG rate-limit penalty active on scope '{}' rule '{}': {}s",
                        scope, rule_name, win.active_penalty_secs
                    );
                    let until = now + Duration::from_secs(win.active_penalty_secs + 1);
                    if until > bucket_scope.next_allowed_at {
                        bucket_scope.next_allowed_at = until;
                    }
                }
            }
            bucket_scope.rules.insert(
                rule_name,
                RuleBucketState {
                    windows,
                    updated_at: now,
                },
            );
        }

        if let Some(retry_secs) = retry_after {
            warn!("GGG Retry-After header received on '{}': {}s", scope, retry_secs);
            let until = now + Duration::from_secs(retry_secs + 1);
            if until > bucket_scope.next_allowed_at {
                bucket_scope.next_allowed_at = until;
            }
        }
    }
}

/// Parses `X-Rate-Limit-Rules`, `X-Rate-Limit-{Rule}`, and `X-Rate-Limit-{Rule}-State`.
pub fn parse_ggg_rate_limit_headers(headers: &HeaderMap) -> HashMap<String, Vec<RateLimitWindow>> {
    let mut out = HashMap::new();
    let Some(rules_raw) = headers
        .get("x-rate-limit-rules")
        .and_then(|v| v.to_str().ok())
    else {
        return out;
    };

    for rule in rules_raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let lower = rule.to_ascii_lowercase();
        let limit_key = format!("x-rate-limit-{lower}");
        let state_key = format!("x-rate-limit-{lower}-state");

        let Some(limit_str) = headers.get(&limit_key).and_then(|v| v.to_str().ok()) else {
            continue;
        };
        let state_str = headers
            .get(&state_key)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");

        let limit_parts: Vec<&str> = limit_str.split(',').map(str::trim).collect();
        let state_parts: Vec<&str> = state_str.split(',').map(str::trim).collect();

        let mut windows = Vec::new();
        for (idx, lim) in limit_parts.iter().enumerate() {
            let Some((max_hits, period_secs, penalty_secs)) = parse_triplet(lim) else {
                continue;
            };
            let (current_hits, active_penalty_secs) = state_parts
                .get(idx)
                .and_then(|st| parse_triplet(st))
                .map(|(cur, _p, act_pen)| (cur, act_pen))
                .unwrap_or((0, 0));

            windows.push(RateLimitWindow {
                max_hits,
                period_secs,
                penalty_secs,
                current_hits,
                active_penalty_secs,
            });
        }

        if !windows.is_empty() {
            out.insert(lower, windows);
        }
    }

    out
}

fn parse_triplet(raw: &str) -> Option<(u32, u64, u64)> {
    let mut iter = raw.split(':');
    let first = iter.next()?.trim().parse::<u32>().ok()?;
    let second = iter.next()?.trim().parse::<u64>().ok()?;
    let third = iter.next()?.trim().parse::<u64>().ok()?;
    Some((first, second, third))
}

pub fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn compute_required_wait(bucket_scope: &ScopeState, now: Instant) -> Duration {
    let mut target = bucket_scope.next_allowed_at;

    for bucket in bucket_scope.rules.values() {
        let elapsed = now.saturating_duration_since(bucket.updated_at);
        for win in &bucket.windows {
            if win.active_penalty_secs > 0 {
                let penalty_end =
                    bucket.updated_at + Duration::from_secs(win.active_penalty_secs + 1);
                if penalty_end > target {
                    target = penalty_end;
                }
            }
            // Keep a 1-hit safety margin whenever max_hits >= 2
            let threshold = win.max_hits.saturating_sub(1).max(1);
            if win.current_hits >= threshold && elapsed < Duration::from_secs(win.period_secs) {
                let reset_at = bucket.updated_at
                    + Duration::from_secs(win.period_secs)
                    + Duration::from_millis(150);
                if reset_at > target {
                    target = reset_at;
                }
            }
        }
    }

    target.saturating_duration_since(now)
}

fn ceil_duration_secs(d: Duration) -> u64 {
    if d.is_zero() {
        0
    } else if d.subsec_nanos() > 0 {
        d.as_secs().saturating_add(1)
    } else {
        d.as_secs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn parses_multi_rule_ggg_headers() {
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Ip, Account"));
        headers.insert("x-rate-limit-ip", HeaderValue::from_static("12:4:60,16:12:120"));
        headers.insert("x-rate-limit-ip-state", HeaderValue::from_static("3:4:0,7:12:0"));
        headers.insert("x-rate-limit-account", HeaderValue::from_static("5:10:30"));
        headers.insert("x-rate-limit-account-state", HeaderValue::from_static("5:10:15"));
        headers.insert("retry-after", HeaderValue::from_static("45"));

        let parsed = parse_ggg_rate_limit_headers(&headers);
        assert_eq!(parsed.len(), 2);

        let ip = parsed.get("ip").expect("ip rule parsed");
        assert_eq!(ip.len(), 2);
        assert_eq!(
            ip[0],
            RateLimitWindow {
                max_hits: 12,
                period_secs: 4,
                penalty_secs: 60,
                current_hits: 3,
                active_penalty_secs: 0,
            }
        );
        assert_eq!(ip[1].max_hits, 16);
        assert_eq!(ip[1].current_hits, 7);

        let acct = parsed.get("account").expect("account rule parsed");
        assert_eq!(acct[0].active_penalty_secs, 15);
        assert_eq!(parse_retry_after(&headers), Some(45));
    }

    #[test]
    fn handles_missing_or_malformed_headers_gracefully() {
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Ip"));
        headers.insert("x-rate-limit-ip", HeaderValue::from_static("not:valid"));
        let parsed = parse_ggg_rate_limit_headers(&headers);
        assert!(parsed.is_empty());
        assert_eq!(parse_retry_after(&headers), None);
    }

    #[tokio::test]
    async fn try_acquire_scoped_fast_fails_without_sleeping_or_mutating_when_wait_exceeds_budget() {
        let limiter = GggRateLimiter::new(Duration::from_millis(50));
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Ip"));
        headers.insert("x-rate-limit-ip", HeaderValue::from_static("5:10:60,15:60:300"));
        headers.insert("x-rate-limit-ip-state", HeaderValue::from_static("1:10:0,14:60:0"));
        limiter.update_from_headers_scoped("trade2:search", &headers).await;

        let t0 = Instant::now();
        let res = limiter
            .try_acquire_scoped("trade2:search", Duration::from_secs(4))
            .await;
        let elapsed = t0.elapsed();

        let retry_secs = res.expect_err("saturated 60s window must fast-fail");
        assert!((55..=62).contains(&retry_secs), "got {retry_secs}");
        assert!(elapsed < Duration::from_millis(200), "must not sleep (elapsed {:?})", elapsed);

        // Verify peek_wait_secs reports the same cooldown without mutation
        let peek = limiter.peek_wait_secs("trade2:search").await;
        assert!((55..=62).contains(&peek), "peek got {peek}");
    }

    #[tokio::test]
    async fn try_acquire_scoped_succeeds_for_short_wait_and_zero_wait() {
        let limiter = GggRateLimiter::new(Duration::from_millis(20));
        assert_eq!(limiter.peek_wait_secs("trade2:fetch").await, 0);
        assert!(limiter
            .try_acquire_scoped("trade2:fetch", Duration::from_secs(4))
            .await
            .is_ok());
        // Second call within 20ms min spacing is well within 4s budget and succeeds promptly
        assert!(limiter
            .try_acquire_scoped("trade2:fetch", Duration::from_secs(4))
            .await
            .is_ok());
    }
}
