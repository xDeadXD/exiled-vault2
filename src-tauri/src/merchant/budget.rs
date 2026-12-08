use serde::{Deserialize, Serialize};

use crate::db::MerchantBudgetLogEntry;
use crate::error::{AppError, AppResult};

/// Hard safety cap strictly below GGG's ~15 requests / 3-hour threshold.
pub const MAX_REQUESTS_PER_3H: usize = 12;

/// Rolling 3-hour budget window (10,800 seconds).
pub const ROLLING_WINDOW_SECS: i64 = 3 * 60 * 60;

/// Minimum auto-refresh interval (15 minutes = 900 seconds).
pub const AUTO_REFRESH_COOLDOWN_SECS: i64 = 15 * 60;

/// Minimum manual anti-spam debounce (60 seconds).
pub const MANUAL_DEBOUNCE_SECS: i64 = 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MerchantBudgetStatus {
    pub used_in_3h: usize,
    pub remaining_in_3h: usize,
    pub max_per_3h: usize,
    pub auto_cooldown_remaining_secs: i64,
    pub manual_cooldown_remaining_secs: i64,
    pub next_auto_allowed_at: i64,
    pub next_manual_allowed_at: i64,
    pub window_reset_at: Option<i64>,
    pub last_synced_at: Option<i64>,
    pub is_locked_out: bool,
    pub lockout_remaining_secs: i64,
    pub can_sync_manual: bool,
    pub can_sync_auto: bool,
    pub block_reason: Option<String>,
}

/// Evaluates the current rolling 3-hour budget, 15-min auto-refresh cooldown,
/// 60-second manual anti-spam debounce, and any active GGG 429 lockout.
pub fn evaluate_budget(now: i64, entries: &[MerchantBudgetLogEntry]) -> MerchantBudgetStatus {
    let window_start = now.saturating_sub(ROLLING_WINDOW_SECS);

    let mut in_window: Vec<i64> = entries
        .iter()
        .filter(|e| e.requested_at > window_start && e.requested_at <= now + 5)
        .map(|e| e.requested_at)
        .collect();
    in_window.sort_unstable();

    let used_in_3h = in_window.len();
    let remaining_in_3h = MAX_REQUESTS_PER_3H.saturating_sub(used_in_3h);
    let last_synced_at = entries.iter().map(|e| e.requested_at).max();
    let oldest_in_window = in_window.first().copied();
    let window_reset_at = oldest_in_window.map(|ts| ts + ROLLING_WINDOW_SECS);

    let max_lockout_until = entries
        .iter()
        .filter_map(|e| e.lockout_until)
        .filter(|&until| until > now)
        .max();
    let lockout_remaining_secs = max_lockout_until
        .map(|until| until.saturating_sub(now))
        .unwrap_or(0);
    let is_locked_out = lockout_remaining_secs > 0;

    // Next allowed time due to 12-request rolling 3h cap
    let cap_reset_at = if used_in_3h >= MAX_REQUESTS_PER_3H {
        window_reset_at.unwrap_or(now + ROLLING_WINDOW_SECS)
    } else {
        now
    };

    // Next allowed time due to 15m auto-refresh cooldown
    let auto_cooldown_until = last_synced_at
        .map(|ts| ts + AUTO_REFRESH_COOLDOWN_SECS)
        .unwrap_or(now);

    // Next allowed time due to 60s manual anti-spam debounce
    let manual_cooldown_until = last_synced_at
        .map(|ts| ts + MANUAL_DEBOUNCE_SECS)
        .unwrap_or(now);

    let lockout_until = max_lockout_until.unwrap_or(now);

    let next_auto_allowed_at = auto_cooldown_until.max(cap_reset_at).max(lockout_until).max(now);
    let next_manual_allowed_at = manual_cooldown_until.max(cap_reset_at).max(lockout_until).max(now);

    let auto_cooldown_remaining_secs = next_auto_allowed_at.saturating_sub(now);
    let manual_cooldown_remaining_secs = next_manual_allowed_at.saturating_sub(now);

    let can_sync_manual = !is_locked_out && manual_cooldown_remaining_secs == 0 && remaining_in_3h > 0;
    let can_sync_auto = !is_locked_out && auto_cooldown_remaining_secs == 0 && remaining_in_3h > 0;

    let block_reason = if is_locked_out {
        Some(format!(
            "GGG rate-limit lockout active. Retry in {}.",
            format_duration_human(lockout_remaining_secs)
        ))
    } else if remaining_in_3h == 0 {
        Some(format!(
            "3-hour safety cap reached ({}/{} requests). Next slot opens in {}.",
            used_in_3h,
            MAX_REQUESTS_PER_3H,
            format_duration_human(cap_reset_at.saturating_sub(now))
        ))
    } else if manual_cooldown_remaining_secs > 0 {
        Some(format!(
            "Anti-spam cooldown active. Retry in {} ({}/{} requests left in 3h window).",
            format_duration_human(manual_cooldown_remaining_secs),
            remaining_in_3h,
            MAX_REQUESTS_PER_3H
        ))
    } else {
        None
    };

    MerchantBudgetStatus {
        used_in_3h,
        remaining_in_3h,
        max_per_3h: MAX_REQUESTS_PER_3H,
        auto_cooldown_remaining_secs,
        manual_cooldown_remaining_secs,
        next_auto_allowed_at,
        next_manual_allowed_at,
        window_reset_at,
        last_synced_at,
        is_locked_out,
        lockout_remaining_secs,
        can_sync_manual,
        can_sync_auto,
        block_reason,
    }
}

/// Checks whether a merchant history request is permitted right now.
/// Politely refuses with an exact retry duration when blocked.
pub fn enforce_budget(
    now: i64,
    entries: &[MerchantBudgetLogEntry],
    is_auto: bool,
) -> AppResult<MerchantBudgetStatus> {
    let status = evaluate_budget(now, entries);

    if status.is_locked_out {
        return Err(AppError::RateLimited(format!(
            "GGG Merchant History lockout active. Retry in {}.",
            format_duration_human(status.lockout_remaining_secs)
        )));
    }

    if status.remaining_in_3h == 0 {
        let wait = status.next_manual_allowed_at.saturating_sub(now);
        return Err(AppError::RateLimited(format!(
            "Safety cap reached ({}/{} requests in rolling 3-hour window). Retry in {}.",
            status.used_in_3h,
            status.max_per_3h,
            format_duration_human(wait)
        )));
    }

    if is_auto && !status.can_sync_auto {
        return Err(AppError::RateLimited(format!(
            "Auto-refresh 15-minute cooldown active. Next auto-sync in {}.",
            format_duration_human(status.auto_cooldown_remaining_secs)
        )));
    }

    if !is_auto && !status.can_sync_manual {
        return Err(AppError::RateLimited(format!(
            "Please wait {} before refreshing Merchant History again ({}/{} left in 3h window).",
            format_duration_human(status.manual_cooldown_remaining_secs),
            status.remaining_in_3h,
            status.max_per_3h
        )));
    }

    Ok(status)
}

pub fn format_duration_human(secs: i64) -> String {
    let s = secs.max(0);
    let hours = s / 3600;
    let mins = (s % 3600) / 60;
    let rem = s % 60;
    if hours > 0 {
        format!("{hours}h {mins}m {rem}s")
    } else if mins > 0 {
        format!("{mins}m {rem}s")
    } else {
        format!("{rem}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_entry(ts: i64, lockout_until: Option<i64>) -> MerchantBudgetLogEntry {
        MerchantBudgetLogEntry {
            id: ts,
            account_name: "Exile#1234".to_string(),
            league: "Forbidden Rites".to_string(),
            requested_at: ts,
            http_status: if lockout_until.is_some() { 429 } else { 200 },
            lockout_until,
        }
    }

    #[test]
    fn enforces_15m_auto_cooldown_60s_manual_debounce_and_12_per_3h_cap() {
        let t0 = 1_750_000_000i64;

        // Fresh state allows both auto and manual
        let fresh = evaluate_budget(t0, &[]);
        assert_eq!(fresh.remaining_in_3h, 12);
        assert!(fresh.can_sync_manual);
        assert!(fresh.can_sync_auto);

        // 30s after 1 request: both manual (60s debounce) and auto (15m) blocked
        let entries = vec![mk_entry(t0, None)];
        let at_30s = evaluate_budget(t0 + 30, &entries);
        assert_eq!(at_30s.remaining_in_3h, 11);
        assert!(!at_30s.can_sync_manual);
        assert_eq!(at_30s.manual_cooldown_remaining_secs, 30);
        assert!(!at_30s.can_sync_auto);
        assert_eq!(at_30s.auto_cooldown_remaining_secs, 870);
        assert!(enforce_budget(t0 + 30, &entries, false).is_err());

        // 90s after 1 request: manual allowed, auto still locked until 900s
        assert!(enforce_budget(t0 + 90, &entries, false).is_ok());
        assert!(enforce_budget(t0 + 90, &entries, true).is_err());

        // 900s (15 min) after 1 request: auto allowed again
        assert!(enforce_budget(t0 + 900, &entries, true).is_ok());

        // 12 requests spread over last 2 hours -> hard cap reached, refuses manual & auto
        let full_12: Vec<MerchantBudgetLogEntry> = (0..12)
            .map(|i| mk_entry(t0 + (i as i64) * 600, None))
            .collect();
        let now_capped = t0 + 11 * 600 + 120; // 2 min after 12th request
        let capped = evaluate_budget(now_capped, &full_12);
        assert_eq!(capped.used_in_3h, 12);
        assert_eq!(capped.remaining_in_3h, 0);
        assert!(!capped.can_sync_manual);
        assert!(!capped.can_sync_auto);
        assert_eq!(capped.window_reset_at, Some(t0 + ROLLING_WINDOW_SECS));
        assert!(enforce_budget(now_capped, &full_12, false).is_err());

        // Once oldest request ages past 3 hours, slot re-opens!
        let after_window = t0 + ROLLING_WINDOW_SECS + 1;
        let reopened = evaluate_budget(after_window, &full_12);
        assert_eq!(reopened.used_in_3h, 11);
        assert_eq!(reopened.remaining_in_3h, 1);
        assert!(reopened.can_sync_manual);

        // Active 429 lockout overrides everything
        let locked = vec![mk_entry(t0, Some(t0 + 3600))];
        let lock_state = evaluate_budget(t0 + 1000, &locked);
        assert!(lock_state.is_locked_out);
        assert_eq!(lock_state.lockout_remaining_secs, 2600);
        assert!(enforce_budget(t0 + 1000, &locked, false).is_err());
    }
}
