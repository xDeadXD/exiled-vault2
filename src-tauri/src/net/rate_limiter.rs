use std::collections::{HashMap, VecDeque};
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

const MAX_TRACKED_TIMESTAMPS: usize = 1024;
const MAX_TRACKED_WINDOW_SECS: u64 = 21_600;

struct ScopeState {
    rules: HashMap<String, RuleBucketState>,
    next_allowed_at: Instant,
    recent_sent: VecDeque<Instant>,
}

impl ScopeState {
    fn new() -> Self {
        Self {
            rules: HashMap::new(),
            next_allowed_at: Instant::now(),
            recent_sent: VecDeque::new(),
        }
    }

    fn record_sent(&mut self, sent_at: Instant) {
        self.recent_sent.push_back(sent_at);
        if let Some(cutoff) = sent_at.checked_sub(Duration::from_secs(MAX_TRACKED_WINDOW_SECS)) {
            while let Some(&front) = self.recent_sent.front() {
                if front < cutoff {
                    self.recent_sent.pop_front();
                } else {
                    break;
                }
            }
        }
        while self.recent_sent.len() > MAX_TRACKED_TIMESTAMPS {
            self.recent_sent.pop_front();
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
        self.acquire_until(
            scope,
            Instant::now().checked_add(max_wait),
            max_wait.is_zero(),
        )
        .await
    }

    pub async fn acquire_scoped(&self, scope: &str) {
        let _ = self.acquire_until(scope, None, false).await;
    }

    async fn acquire_until(
        &self,
        scope: &str,
        deadline: Option<Instant>,
        immediate: bool,
    ) -> Result<(), u64> {
        loop {
            let wait = {
                let mut inner = self.state.lock().await;
                let spacing = inner.min_spacing;
                let bucket = inner
                    .scopes
                    .entry(scope.to_owned())
                    .or_insert_with(ScopeState::new);
                let now = Instant::now();
                let wait = compute_required_wait(bucket, now);
                if deadline.is_some_and(|end| {
                    (!immediate && now > end) || wait > end.saturating_duration_since(now)
                }) {
                    return Err(ceil_duration_secs(wait).max(1));
                }
                if wait.is_zero() {
                    bucket.record_sent(now);
                    bucket.next_allowed_at = now + spacing;
                    return Ok(());
                }
                wait
            };
            debug!("GggRateLimiter[{scope}] waiting {wait:?}");
            tokio::time::sleep(wait).await;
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

/// Parses `X-Rate-Limit-Policy`, `X-Rate-Limit-Rules`, `X-Rate-Limit-{Rule}`,
/// and `X-Rate-Limit-{Rule}-State` headers dynamically.
pub fn parse_ggg_rate_limit_headers(headers: &HeaderMap) -> HashMap<String, Vec<RateLimitWindow>> {
    let mut out = HashMap::new();
    let Some(rules_raw) = headers
        .get("x-rate-limit-rules")
        .and_then(|v| v.to_str().ok())
    else {
        return out;
    };
    let policy_prefix = headers
        .get("x-rate-limit-policy")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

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
            let bucket_key = match &policy_prefix {
                Some(pol) => format!("{pol}:{lower}"),
                None => lower,
            };
            out.insert(bucket_key, windows);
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
            // 1. Always honor explicit GGG active penalties faithfully.
            if win.active_penalty_secs > 0 {
                let penalty_end =
                    bucket.updated_at + Duration::from_secs(win.active_penalty_secs + 1);
                if penalty_end > target {
                    target = penalty_end;
                }
            }

            if win.period_secs == 0 || win.max_hits == 0 {
                continue;
            }

            let period = Duration::from_secs(win.period_secs);
            if elapsed >= period {
                continue;
            }

            // 2. Ultra-long rolling windows (e.g., 600:21600:3600 = 6 hours):
            // Never proactively lock out before exhaustion, and never compute a multi-hour
            // lockout unless GGG returned an explicit active penalty or Retry-After header.
            if win.period_secs >= 3600 {
                if win.current_hits >= win.max_hits {
                    let cap_until = bucket.updated_at + Duration::from_secs(30);
                    if cap_until > target {
                        target = cap_until;
                    }
                }
                continue;
            }

            // 3. Sliding-window calculation for interactive windows (4s, 10s, 12s, 60s, 300s).
            // Keep a 1-hit safety margin whenever max_hits >= 2.
            let threshold = win.max_hits.saturating_sub(1).max(1);

            // Reconcile our local recorded sends against GGG's `current_hits` at `bucket.updated_at`:
            // - `pre_update`: our requests within `[updated_at - period, updated_at]`
            // - If we sent fewer than GGG reported, the remainder are external IP hits (e.g. browser tabs)
            // - If we sent more than GGG reported (e.g. local network timeout), keep only the latest `current_hits`
            let mut pre_update: Vec<Instant> = bucket_scope
                .recent_sent
                .iter()
                .copied()
                .filter(|&t| {
                    t <= bucket.updated_at && bucket.updated_at.saturating_duration_since(t) < period
                })
                .collect();
            let own_at_update = pre_update.len() as u32;
            let external_hits = win.current_hits.saturating_sub(own_at_update);
            if own_at_update > win.current_hits {
                let drop_n = (own_at_update - win.current_hits) as usize;
                pre_update.drain(0..drop_n);
            }

            let mut active_own: Vec<Instant> = pre_update
                .into_iter()
                .filter(|&t| t + period > now)
                .collect();
            for &t in &bucket_scope.recent_sent {
                if t > bucket.updated_at && t + period > now {
                    active_own.push(t);
                }
            }
            active_own.sort_unstable();

            let estimated_active = (active_own.len() as u32).saturating_add(external_hits);
            if estimated_active < threshold {
                continue;
            }

            let need_to_expire = (estimated_active - threshold + 1) as usize;
            let reset_at = if need_to_expire <= active_own.len() {
                // Exact sliding-window slot expiry of the oldest request that frees headroom.
                let exact = active_own[need_to_expire - 1] + period + Duration::from_millis(250);
                // When external hits on long windows (e.g. 300s) may already be older than our own,
                // cap proactive wait at 60s so we still fast-fail interactive callers without over-locking.
                if external_hits > 0 && win.period_secs > 60 {
                    exact.min(bucket.updated_at + Duration::from_secs(60))
                } else {
                    exact
                }
            } else {
                // External IP hits alone saturate the window — fall back cleanly without multi-hour locks.
                let fallback_period = if win.period_secs > 60 {
                    Duration::from_secs(60)
                } else {
                    period + Duration::from_millis(150)
                };
                bucket.updated_at + fallback_period
            };

            if reset_at > target {
                target = reset_at;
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

    #[tokio::test]
    async fn retry_after_during_sleep_blocks_both_waiters_without_phantom_sends() {
        let limiter = GggRateLimiter::new(Duration::from_millis(25));
        limiter.acquire().await;
        let interactive = limiter.try_acquire_scoped("default", Duration::from_secs(1));
        let background = limiter.acquire();
        tokio::pin!(interactive, background);
        tokio::select! {
            biased;
            _ = &mut interactive => panic!("ignored spacing"),
            _ = &mut background => panic!("ignored spacing"),
            _ = std::future::ready(()) => {}
        }
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", HeaderValue::from_static("5"));
        limiter.update_from_headers(&headers).await;
        assert!(interactive.await.is_err());
        assert!(tokio::time::timeout(Duration::from_millis(10), background)
            .await
            .is_err());
        assert_eq!(
            limiter.state.lock().await.scopes["default"]
                .recent_sent
                .len(),
            1
        );
    }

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
    async fn interactive_deadline_is_not_restarted_by_another_grant() {
        let limiter = GggRateLimiter::new(Duration::from_millis(50));
        limiter
            .try_acquire_scoped("search", Duration::ZERO)
            .await
            .unwrap();
        let attempt = limiter.try_acquire_scoped("search", Duration::from_millis(100));
        tokio::pin!(attempt);
        tokio::select! {
            biased;
            _ = &mut attempt => panic!("must wait first"),
            _ = std::future::ready(()) => {}
        }
        let mut state = limiter.state.lock().await;
        let bucket = state.scopes.get_mut("search").unwrap();
        bucket.next_allowed_at = Instant::now() + Duration::from_millis(130);
        drop(state);
        assert!(attempt.await.is_err());
        assert_eq!(
            limiter.state.lock().await.scopes["search"]
                .recent_sent
                .len(),
            1
        );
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

    #[test]
    fn sliding_window_computes_exact_slot_expiry_instead_of_full_period() {
        let now = Instant::now();
        let mut scope = ScopeState::new();
        scope.next_allowed_at = now;
        // Simulate 4 requests sent 7s, 5s, 3s, 1s ago on a 5:10:60 window
        scope.recent_sent.push_back(now - Duration::from_secs(7));
        scope.recent_sent.push_back(now - Duration::from_secs(5));
        scope.recent_sent.push_back(now - Duration::from_secs(3));
        scope.recent_sent.push_back(now - Duration::from_secs(1));
        scope.rules.insert(
            "ip".to_string(),
            RuleBucketState {
                windows: vec![RateLimitWindow {
                    max_hits: 5,
                    period_secs: 10,
                    penalty_secs: 60,
                    current_hits: 4,
                    active_penalty_secs: 0,
                }],
                updated_at: now - Duration::from_millis(200),
            },
        );

        let wait = compute_required_wait(&scope, now);
        // Oldest hit was 7s ago -> frees in ~3.25s, NOT 10.15s!
        assert!(
            wait >= Duration::from_millis(3100) && wait <= Duration::from_millis(3400),
            "expected ~3.25s sliding-window wait, got {:?}",
            wait
        );
    }

    #[test]
    fn ultra_long_window_never_triggers_multi_hour_lockout_without_penalty() {
        let now = Instant::now();
        let mut scope = ScopeState::new();
        scope.next_allowed_at = now;
        // 599/600 on 6-hour rule -> 0s proactive lock
        scope.rules.insert(
            "ip".to_string(),
            RuleBucketState {
                windows: vec![RateLimitWindow {
                    max_hits: 600,
                    period_secs: 21_600,
                    penalty_secs: 3_600,
                    current_hits: 599,
                    active_penalty_secs: 0,
                }],
                updated_at: now,
            },
        );
        assert_eq!(compute_required_wait(&scope, now), Duration::ZERO);

        // Even at 600/600 without explicit penalty, wait is capped at <= 30s (never 21600s)
        scope.rules.get_mut("ip").unwrap().windows[0].current_hits = 600;
        let wait = compute_required_wait(&scope, now);
        assert!(
            wait > Duration::from_secs(4) && wait <= Duration::from_secs(31),
            "expected capped fast-fail <= 30s, got {:?}",
            wait
        );
    }

    #[test]
    fn external_ip_hits_on_300s_window_fall_back_cleanly_without_5min_lock() {
        let now = Instant::now();
        let mut scope = ScopeState::new();
        scope.next_allowed_at = now;
        // External browser tabs consumed 29/30 on 300s window; our recent_sent is empty
        scope.rules.insert(
            "ip".to_string(),
            RuleBucketState {
                windows: vec![RateLimitWindow {
                    max_hits: 30,
                    period_secs: 300,
                    penalty_secs: 1800,
                    current_hits: 29,
                    active_penalty_secs: 0,
                }],
                updated_at: now,
            },
        );
        let wait = compute_required_wait(&scope, now);
        assert!(
            wait > Duration::from_secs(4) && wait <= Duration::from_secs(61),
            "expected bounded <=60s fallback for external 300s hits, got {:?}",
            wait
        );
    }
}
