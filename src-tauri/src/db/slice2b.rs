use std::collections::HashMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

// ---------------------------------------------------------------------------
// GGG Auth Session Record (Encrypted via Windows DPAPI)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredGggSession {
    pub account_name: String,
    pub account_name_override: String,
    pub realm: String,
    pub encrypted_cookies_b64: String,
    pub has_cf_clearance: bool,
    pub connected_at: i64,
    pub last_verified_at: i64,
}

impl StoredGggSession {
    pub fn effective_account_name(&self) -> String {
        let trimmed = self.account_name_override.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            self.account_name.clone()
        }
    }
}

// ---------------------------------------------------------------------------
// Merchant Trade Archive & Rate Budget Records
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MerchantTradeRecord {
    pub id: i64,
    pub account_name: String,
    pub league: String,
    pub trade_id: String,
    pub direction: String, // "sell" | "buy"
    pub traded_at: i64,
    pub item_name: String,
    pub item_base_type: String,
    pub item_category: String,
    pub rarity: String,
    pub icon_url: String,
    pub stack_size: i64,
    pub price_amount: f64,
    pub price_currency: String,
    pub value_exalt: Option<f64>,
    pub value_divine: Option<f64>,
    pub counterparty: String,
    pub item_json: String,
    pub reviewed: bool,
    pub source: String, // "ggg_history" | "clipboard" | "manual"
    pub notes: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub struct MerchantTradePatch<'a> {
    pub id: i64,
    pub item_name: &'a str,
    pub item_base_type: &'a str,
    pub item_category: &'a str,
    pub rarity: &'a str,
    pub stack_size: i64,
    pub price_amount: f64,
    pub price_currency: &'a str,
    pub value_exalt: Option<f64>,
    pub value_divine: Option<f64>,
    pub notes: &'a str,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantTradeFilter {
    pub league: Option<String>,
    pub direction: Option<String>, // "sell" | "buy" | "all"
    pub currency: Option<String>,
    pub search: Option<String>,
    pub hide_reviewed: Option<bool>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MerchantBudgetLogEntry {
    pub id: i64,
    pub account_name: String,
    pub league: String,
    pub requested_at: i64,
    pub http_status: i64,
    pub lockout_until: Option<i64>,
}

// ---------------------------------------------------------------------------
// Stash Setup, Snapshots, Clipboard & Overlay Calibration Records
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StashTabConfigRecord {
    pub league: String,
    pub tab_key: String,
    pub display_name: String,
    pub enabled: bool,
    pub skipped: bool,
    pub sentinel_tag: String,
    pub tracking_mode: String, // "quantities" | "unit_prices_only"
    pub sort_order: i32,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashLayoutOverrideRecord {
    pub tab_key: String,
    pub sub_tab: String,
    pub slot_id: String,
    pub nx: f64,
    pub ny: f64,
    pub nw: f64,
    pub nh: f64,
    pub item_name: String,
    #[serde(default)]
    pub hidden: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashTabMicroOffset {
    pub resolution_key: String,
    pub tab_key: String,
    pub dx: f64,
    pub dy: f64,
    pub dw: f64,
    pub dh: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredNegativeFingerprint {
    pub id: i64,
    pub resolution_key: String,
    pub label: String,
    pub patches_json: String,
    pub mean_luma: f64,
    pub captured_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredStashTabFingerprint {
    pub resolution_key: String,
    pub tab_key: String,
    pub patches_json: String,
    pub mean_luma: f64,
    pub captured_at: i64,
}

pub const SPECIALTY_TAB_DEFAULTS: &[(&str, &str, &str)] = &[
    ("abyss", "Abyss", "~price 99 waystone-1"),
    ("currency", "Currency", "~price 99 waystone-2"),
    ("socketables", "Socketables / Augments", "~price 99 waystone-3"),
    ("essence", "Essence", "~price 99 waystone-4"),
    ("breach", "Breach", "~price 99 waystone-5"),
    ("delirium", "Delirium", "~price 99 waystone-6"),
    ("ritual", "Ritual", "~price 99 waystone-7"),
    ("fragments", "Fragments", "~price 99 waystone-8"),
    ("expedition", "Expedition", "~price 99 waystone-9"),
    ("gems_overflow", "Gems / Premium Overflow", "~price 99 waystone-10"),
];

pub fn default_specialty_tab_configs(league: &str) -> Vec<StashTabConfigRecord> {
    SPECIALTY_TAB_DEFAULTS
        .iter()
        .enumerate()
        .map(|(idx, (key, name, tag))| StashTabConfigRecord {
            league: league.to_string(),
            tab_key: (*key).to_string(),
            display_name: (*name).to_string(),
            enabled: true,
            skipped: false,
            sentinel_tag: (*tag).to_string(),
            tracking_mode: "quantities".to_string(),
            sort_order: idx as i32,
            updated_at: 0,
        })
        .collect()
}

pub fn normalize_preset_name(raw: &str) -> &'static str {
    match raw.trim() {
        "Player + Merchant Stash" => "Player + Merchant Stash",
        "Merchant Stash Only" => "Merchant Stash Only",
        _ => "Player Stash",
    }
}

pub fn preset_allows_kind(preset_name: &str, stash_kind: &str) -> bool {
    let is_merchant = stash_kind.eq_ignore_ascii_case("merchant");
    match normalize_preset_name(preset_name) {
        "Merchant Stash Only" => is_merchant,
        "Player + Merchant Stash" => true,
        _ => !is_merchant,
    }
}

fn default_tracking_mode() -> String {
    "quantities".to_string()
}

fn default_overlay_currency_mode() -> String {
    "auto".to_string()
}

fn default_overlay_price_basis() -> String {
    "unit".to_string()
}

fn default_false() -> bool {
    false
}

fn default_stash_kind() -> String {
    "player".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StashSetupConfig {
    pub league: String,
    pub preset_name: String, // "Player Stash" | "Player + Merchant Stash" | "Merchant Stash Only"
    #[serde(default = "default_tracking_mode")]
    pub tracking_mode: String, // "quantities" | "unit_prices_only"
    pub sentinel_filter_mode: String, // legacy + "per_tab_sentinel" | "all_public" | "tab_names"
    pub sentinel_note_pattern: String,
    pub included_tabs: Vec<String>,
    #[serde(default)]
    pub excluded_tabs: Vec<String>,
    pub tab_grid_types: HashMap<String, u8>, // tab_name -> 12 or 24
    #[serde(default)]
    pub tab_configs: Vec<StashTabConfigRecord>,
    #[serde(default = "default_overlay_currency_mode")]
    pub overlay_currency_mode: String, // "auto" | "divine" | "exalt"
    #[serde(default = "default_overlay_price_basis")]
    pub overlay_price_basis: String, // "unit" | "stack"
    #[serde(default = "default_false")]
    pub stash_auto_detect: bool,
    pub auto_refresh_on_zone: bool,
    pub use_poe2scout_uniques: bool,
    pub use_listed_price_fallback: bool,
    pub setup_completed: bool,
    pub updated_at: i64,
}

impl StashSetupConfig {
    pub fn default_for_league(league: &str) -> Self {
        Self {
            league: league.to_string(),
            preset_name: "Player Stash".to_string(),
            tracking_mode: "quantities".to_string(),
            sentinel_filter_mode: "per_tab_sentinel".to_string(),
            sentinel_note_pattern: "~price 99 waystone-1".to_string(),
            included_tabs: Vec::new(),
            excluded_tabs: Vec::new(),
            tab_grid_types: HashMap::new(),
            tab_configs: default_specialty_tab_configs(league),
            overlay_currency_mode: "auto".to_string(),
            overlay_price_basis: "unit".to_string(),
            stash_auto_detect: false,
            auto_refresh_on_zone: true,
            use_poe2scout_uniques: true,
            use_listed_price_fallback: false,
            setup_completed: false,
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashSnapshotSummary {
    pub id: i64,
    pub account_name: String,
    pub league: String,
    pub preset_name: String,
    pub captured_at: i64,
    pub total_value_exalt: f64,
    pub total_value_divine: f64,
    pub divine_to_exalt: f64,
    pub item_count: i64,
    pub tab_count: i64,
    pub fetched_count: i64,
    pub total_matches: i64,
    pub provider_summary: String,
    pub is_session_baseline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashSnapshotItemRecord {
    pub id: i64,
    pub snapshot_id: i64,
    pub item_fingerprint: String,
    pub tab_name: String,
    #[serde(default = "default_stash_kind")]
    pub stash_kind: String, // "player" | "merchant"
    #[serde(default)]
    pub specialty_tab_key: String, // "abyss" | "currency" | ... | ""
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub name: String,
    pub base_type: String,
    pub rarity: String,
    pub category: String,
    pub icon_url: String,
    pub stack_size: i64,
    pub unit_value_exalt: f64,
    pub unit_value_divine: f64,
    pub total_value_exalt: f64,
    pub total_value_divine: f64,
    pub price_source: String,
    pub listed_price_text: String,
    pub item_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashClipboardItemRecord {
    pub id: i64,
    pub league: String,
    pub tab_name: String,
    pub name: String,
    pub base_type: String,
    pub rarity: String,
    pub category: String,
    pub stack_size: i64,
    pub icon_url: String,
    pub item_json: String,
    pub captured_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CachedPoe2ScoutUniques {
    pub league: String,
    pub fetched_at: i64,
    pub payload_json: String,
}

/// High-DPI safe stash overlay calibration stored as normalized `[0.0..=1.0]` ratios
/// relative to the PoE 2 client rect, keyed by `{width}x{height}@{scale}` (e.g. `2560x1440@150`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashOverlayCalibration {
    pub resolution_key: String,
    pub norm_x: f64,
    pub norm_y: f64,
    pub norm_width: f64,
    pub norm_height: f64,
    pub default_grid_size: u8, // 12 or 24
    pub updated_at: i64,
}

/// Canonical PoE 2 Stash Inner Pane ratios relative to window height `H`,
/// measured pixel-exactly at 3840×2160 (`x=35, y=254, w=1260, h=1260`, exact 7/12 of `H`).
pub const CANONICAL_NORM_X_BY_H: f64 = 35.0 / 2160.0;
pub const CANONICAL_NORM_Y_BY_H: f64 = 254.0 / 2160.0;
pub const CANONICAL_NORM_W_BY_H: f64 = 1260.0 / 2160.0;
pub const CANONICAL_NORM_H_BY_H: f64 = 1260.0 / 2160.0;

/// Parses client width and height from a resolution key like `"2560x1440@150"` or `"3840x2160"`.
pub fn parse_resolution_dimensions(resolution_key: &str) -> Option<(u32, u32)> {
    let base = resolution_key.trim().split('@').next()?.trim();
    let (w_str, h_str) = base.split_once('x').or_else(|| base.split_once('X'))?;
    let w: u32 = w_str.trim().parse().ok()?;
    let h: u32 = h_str.trim().parse().ok()?;
    if w >= 640 && h >= 480 {
        Some((w, h))
    } else {
        None
    }
}

impl StashOverlayCalibration {
    /// True PoE 2 height-proportional (`H`) left-anchored canonical inner pane geometry
    /// for any window dimensions `(width, height)` — accurate across 16:9, 16:10, and 21:9.
    pub fn default_for_dimensions(resolution_key: &str, width: u32, height: u32) -> Self {
        let w = (width.max(640)) as f64;
        let h = (height.max(480)) as f64;
        let h_over_w = h / w;
        Self {
            resolution_key: resolution_key.to_string(),
            norm_x: (CANONICAL_NORM_X_BY_H * h_over_w).clamp(0.0, 0.90),
            norm_y: CANONICAL_NORM_Y_BY_H.clamp(0.0, 0.90),
            norm_width: (CANONICAL_NORM_W_BY_H * h_over_w).clamp(0.08, 0.96),
            norm_height: CANONICAL_NORM_H_BY_H.clamp(0.08, 0.96),
            default_grid_size: 12,
            updated_at: 0,
        }
    }

    /// Derives true height-proportional PoE 2 left-anchored default ratios from `resolution_key`
    /// (falling back to 16:9 `1920x1080` when `resolution_key` carries no dimensions, e.g. `"default"`).
    pub fn default_for_key(resolution_key: &str) -> Self {
        let (w, h) = parse_resolution_dimensions(resolution_key).unwrap_or((1920, 1080));
        Self::default_for_dimensions(resolution_key, w, h)
    }
}

// ---------------------------------------------------------------------------
// Database Methods for Slice 2B
// ---------------------------------------------------------------------------

impl Database {
    // --- GGG Auth Session ---

    pub fn get_ggg_session(&self) -> AppResult<Option<StoredGggSession>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT account_name, account_name_override, realm, encrypted_cookies_b64,
                    has_cf_clearance, connected_at, last_verified_at
             FROM ggg_auth_session WHERE id = 1",
        )?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            Ok(Some(StoredGggSession {
                account_name: row.get(0)?,
                account_name_override: row.get(1)?,
                realm: row.get(2)?,
                encrypted_cookies_b64: row.get(3)?,
                has_cf_clearance: row.get::<_, i64>(4)? != 0,
                connected_at: row.get(5)?,
                last_verified_at: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn save_ggg_session(&self, session: &StoredGggSession) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO ggg_auth_session (
                id, account_name, account_name_override, realm, encrypted_cookies_b64,
                has_cf_clearance, connected_at, last_verified_at
             ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                account_name = excluded.account_name,
                account_name_override = CASE
                    WHEN excluded.account_name_override != '' THEN excluded.account_name_override
                    ELSE ggg_auth_session.account_name_override
                END,
                realm = excluded.realm,
                encrypted_cookies_b64 = excluded.encrypted_cookies_b64,
                has_cf_clearance = excluded.has_cf_clearance,
                connected_at = excluded.connected_at,
                last_verified_at = excluded.last_verified_at",
            params![
                session.account_name,
                session.account_name_override,
                session.realm,
                session.encrypted_cookies_b64,
                i64::from(session.has_cf_clearance),
                session.connected_at,
                session.last_verified_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_ggg_account_name_override(&self, account_name_override: &str) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE ggg_auth_session SET account_name_override = ?1 WHERE id = 1",
            params![account_name_override.trim()],
        )?;
        Ok(())
    }

    pub fn update_ggg_last_verified(&self, account_name: Option<&str>, ts: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if let Some(name) = account_name.filter(|s| !s.trim().is_empty()) {
            conn.execute(
                "UPDATE ggg_auth_session SET account_name = ?1, last_verified_at = ?2 WHERE id = 1",
                params![name.trim(), ts],
            )?;
        } else {
            conn.execute(
                "UPDATE ggg_auth_session SET last_verified_at = ?1 WHERE id = 1",
                params![ts],
            )?;
        }
        Ok(())
    }

    pub fn clear_ggg_session(&self) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM ggg_auth_session WHERE id = 1", [])?;
        Ok(())
    }

    // --- Merchant Rate Budget ---

    pub fn record_merchant_budget_hit(
        &self,
        account_name: &str,
        league: &str,
        requested_at: i64,
        http_status: i64,
        lockout_until: Option<i64>,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO merchant_rate_budget (account_name, league, requested_at, http_status, lockout_until)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![account_name, league, requested_at, http_status, lockout_until],
        )?;
        // Prune rows older than 24h to keep table compact
        let cutoff = requested_at.saturating_sub(24 * 3600);
        let _ = conn.execute(
            "DELETE FROM merchant_rate_budget WHERE requested_at < ?1 AND (lockout_until IS NULL OR lockout_until < ?2)",
            params![cutoff, requested_at],
        );
        Ok(())
    }

    pub fn list_merchant_budget_since(
        &self,
        account_name: &str,
        since_epoch: i64,
    ) -> AppResult<Vec<MerchantBudgetLogEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, account_name, league, requested_at, http_status, lockout_until
             FROM merchant_rate_budget
             WHERE account_name = ?1 AND (requested_at >= ?2 OR (lockout_until IS NOT NULL AND lockout_until >= ?2))
             ORDER BY requested_at ASC",
        )?;
        let rows = stmt.query_map(params![account_name, since_epoch], |row| {
            Ok(MerchantBudgetLogEntry {
                id: row.get(0)?,
                account_name: row.get(1)?,
                league: row.get(2)?,
                requested_at: row.get(3)?,
                http_status: row.get(4)?,
                lockout_until: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // --- Merchant Trades ---

    /// Permanently archives merchant trades, deduplicating by `(account_name, league, trade_id)`
    /// while preserving user's `reviewed` flag and `notes` on conflict. Returns count of newly inserted rows.
    pub fn upsert_merchant_trades(&self, trades: &[MerchantTradeRecord]) -> AppResult<usize> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        let mut inserted = 0usize;

        for t in trades {
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM merchant_trades WHERE account_name = ?1 AND league = ?2 AND trade_id = ?3",
                params![t.account_name, t.league, t.trade_id],
                |r| r.get(0),
            )?;
            if exists == 0 {
                inserted += 1;
            }
            tx.execute(
                "INSERT INTO merchant_trades (
                    account_name, league, trade_id, direction, traded_at,
                    item_name, item_base_type, item_category, rarity, icon_url, stack_size,
                    price_amount, price_currency, value_exalt, value_divine,
                    counterparty, item_json, reviewed, source, notes, created_at
                 ) VALUES (
                    ?1, ?2, ?3, ?4, ?5,
                    ?6, ?7, ?8, ?9, ?10, ?11,
                    ?12, ?13, ?14, ?15,
                    ?16, ?17, ?18, ?19, ?20, ?21
                 )
                 ON CONFLICT(account_name, league, trade_id) DO UPDATE SET
                    traded_at = excluded.traded_at,
                    item_name = CASE WHEN excluded.item_name != 'Unknown Item' THEN excluded.item_name ELSE merchant_trades.item_name END,
                    item_base_type = CASE WHEN excluded.item_base_type != '' THEN excluded.item_base_type ELSE merchant_trades.item_base_type END,
                    item_category = excluded.item_category,
                    rarity = excluded.rarity,
                    icon_url = CASE WHEN excluded.icon_url != '' THEN excluded.icon_url ELSE merchant_trades.icon_url END,
                    stack_size = excluded.stack_size,
                    price_amount = excluded.price_amount,
                    price_currency = excluded.price_currency,
                    value_exalt = COALESCE(excluded.value_exalt, merchant_trades.value_exalt),
                    value_divine = COALESCE(excluded.value_divine, merchant_trades.value_divine),
                    counterparty = CASE WHEN excluded.counterparty != '' THEN excluded.counterparty ELSE merchant_trades.counterparty END,
                    item_json = CASE WHEN excluded.item_json != '{}' THEN excluded.item_json ELSE merchant_trades.item_json END",
                params![
                    t.account_name,
                    t.league,
                    t.trade_id,
                    t.direction,
                    t.traded_at,
                    t.item_name,
                    t.item_base_type,
                    t.item_category,
                    t.rarity,
                    t.icon_url,
                    t.stack_size,
                    t.price_amount,
                    t.price_currency,
                    t.value_exalt,
                    t.value_divine,
                    t.counterparty,
                    t.item_json,
                    i64::from(t.reviewed),
                    t.source,
                    t.notes,
                    t.created_at,
                ],
            )?;
        }

        tx.commit()?;
        Ok(inserted)
    }

    pub fn insert_merchant_trade(&self, t: &MerchantTradeRecord) -> AppResult<MerchantTradeRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO merchant_trades (
                account_name, league, trade_id, direction, traded_at,
                item_name, item_base_type, item_category, rarity, icon_url, stack_size,
                price_amount, price_currency, value_exalt, value_divine,
                counterparty, item_json, reviewed, source, notes, created_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20, ?21
             )",
            params![
                t.account_name,
                t.league,
                t.trade_id,
                t.direction,
                t.traded_at,
                t.item_name,
                t.item_base_type,
                t.item_category,
                t.rarity,
                t.icon_url,
                t.stack_size,
                t.price_amount,
                t.price_currency,
                t.value_exalt,
                t.value_divine,
                t.counterparty,
                t.item_json,
                i64::from(t.reviewed),
                t.source,
                t.notes,
                t.created_at,
            ],
        )?;
        let id = conn.last_insert_rowid();
        let mut created = t.clone();
        created.id = id;
        Ok(created)
    }

    pub fn update_merchant_trade(
        &self,
        patch: &MerchantTradePatch<'_>,
    ) -> AppResult<MerchantTradeRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let changed = conn.execute(
            "UPDATE merchant_trades
             SET item_name = ?1, item_base_type = ?2, item_category = ?3, rarity = ?4,
                 stack_size = ?5, price_amount = ?6, price_currency = ?7,
                 value_exalt = ?8, value_divine = ?9, notes = ?10
             WHERE id = ?11",
            params![
                patch.item_name,
                patch.item_base_type,
                patch.item_category,
                patch.rarity,
                patch.stack_size.max(1),
                patch.price_amount.max(0.0),
                patch.price_currency,
                patch.value_exalt,
                patch.value_divine,
                patch.notes,
                patch.id,
            ],
        )?;
        if changed == 0 {
            return Err(AppError::InvalidInput(format!("Trade #{} not found", patch.id)));
        }
        drop(conn);
        self.get_merchant_trade_by_id(patch.id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Trade #{} not found", patch.id)))
    }

    /// Only completed sales from the active account. No buyer, account or ledger
    /// notes are included. Prefer exact bases over other verified bases in the slot.
    pub fn appraisal_sales(
        &self,
        league: &str,
        base: &str,
        rarity: &str,
        name: &str,
        related_bases: &[&str],
    ) -> AppResult<Vec<AppraisalSale>> {
        let Some(session) = self.get_ggg_session()? else {
            return Ok(Vec::new());
        };
        let account = session.effective_account_name();
        if account.trim().is_empty() || base.trim().is_empty() {
            return Ok(Vec::new());
        }
        let now = unix_timestamp();
        let conn = self.conn.lock().map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare_cached(
            "SELECT traded_at, price_amount, price_currency, json_remove(item_json, '$.note'),
                    item_base_type != ?5 COLLATE NOCASE AS related
             FROM merchant_trades
             WHERE account_name = ?1 AND league = ?2 AND direction = 'sell'
               AND source = 'ggg_history' AND stack_size = 1 AND json_valid(item_json)
               AND traded_at BETWEEN ?3 AND ?4 AND price_amount > 0
               AND price_currency IN ('exalt', 'divine')
               AND rarity = ?6 AND (item_base_type = ?5 COLLATE NOCASE OR
                   (?6 = 'Rare' AND item_base_type IN (SELECT value FROM json_each(?8))))
               AND (?6 != 'Unique' OR item_name = ?7 COLLATE NOCASE)
             ORDER BY related, traded_at DESC, id DESC LIMIT 80",
        )?;
        let rows = stmt.query_map(
            params![account, league, now - 21 * 86400, now, base, rarity, name,
                    serde_json::to_string(related_bases)?],
            |row| {
                Ok(AppraisalSale {
                    traded_at: row.get(0)?,
                    amount: row.get(1)?,
                    currency: row.get(2)?,
                    item_json: row.get(3)?,
                    related: row.get(4)?,
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_merchant_trade_by_id(&self, id: i64) -> AppResult<Option<MerchantTradeRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, account_name, league, trade_id, direction, traded_at,
                    item_name, item_base_type, item_category, rarity, icon_url, stack_size,
                    price_amount, price_currency, value_exalt, value_divine,
                    counterparty, item_json, reviewed, source, notes, created_at
             FROM merchant_trades WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(map_merchant_trade_row(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn delete_merchant_trade(&self, id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM merchant_trades WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn set_merchant_trade_reviewed(&self, id: i64, reviewed: bool) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE merchant_trades SET reviewed = ?1 WHERE id = ?2",
            params![i64::from(reviewed), id],
        )?;
        Ok(())
    }

    pub fn list_merchant_trades(
        &self,
        filter: &MerchantTradeFilter,
    ) -> AppResult<Vec<MerchantTradeRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, account_name, league, trade_id, direction, traded_at,
                    item_name, item_base_type, item_category, rarity, icon_url, stack_size,
                    price_amount, price_currency, value_exalt, value_divine,
                    counterparty, item_json, reviewed, source, notes, created_at
             FROM merchant_trades
             ORDER BY traded_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], map_merchant_trade_row)?;

        let league_filter = filter
            .league
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
        let dir_filter = filter
            .direction
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
        let curr_filter = filter
            .currency
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
        let search_lower = filter
            .search
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let hide_reviewed = filter.hide_reviewed.unwrap_or(false);
        let limit = filter.limit.unwrap_or(1000);

        let mut out = Vec::new();
        for row in rows {
            let item = row?;
            if let Some(lg) = league_filter {
                if !item.league.eq_ignore_ascii_case(lg) {
                    continue;
                }
            }
            if let Some(dir) = dir_filter {
                if !item.direction.eq_ignore_ascii_case(dir) {
                    continue;
                }
            }
            if let Some(curr) = curr_filter {
                if !item.price_currency.eq_ignore_ascii_case(curr) {
                    continue;
                }
            }
            if hide_reviewed && item.reviewed {
                continue;
            }
            if let Some(q) = search_lower.as_deref() {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    item.item_name,
                    item.item_base_type,
                    item.item_category,
                    item.counterparty,
                    item.notes,
                    item.item_json
                )
                .to_ascii_lowercase();
                if !hay.contains(q) {
                    continue;
                }
            }
            out.push(item);
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    // --- Stash Setup Config & Per-Tab Configs ---

    /// The foreground detector only needs the opt-in flag on a capture tick.
    pub fn stash_auto_detect_enabled(&self, league: &str) -> AppResult<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM stash_setup_config WHERE league = ?1 AND stash_auto_detect != 0)",
        )?;
        Ok(stmt.query_row([league], |row| row.get(0))?)
    }

    /// Invalidate the overlay on writes through the shared connection or when
    /// the oldest live price snapshot expires, even if no new prices arrive.
    pub fn stash_overlay_revision(&self, league: &str, now: i64) -> AppResult<(u64, Option<i64>)> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare_cached(
            "SELECT MIN(fetched_at) FROM economy_snapshots WHERE league = ?1 AND fetched_at > ?2",
        )?;
        let oldest = stmt.query_row(
            params![
                league,
                now.saturating_sub(crate::economy::SNAPSHOT_TTL_SECS)
            ],
            |row| row.get(0),
        )?;
        Ok((conn.total_changes(), oldest))
    }

    pub fn get_stash_setup_config(&self, league: &str) -> AppResult<StashSetupConfig> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        // Load per-tab configs and merge with canonical 10-tab defaults
        let mut stored_tabs: HashMap<String, StashTabConfigRecord> = HashMap::new();
        {
            let mut tab_stmt = conn.prepare(
                "SELECT league, tab_key, display_name, enabled, skipped, sentinel_tag,
                        tracking_mode, sort_order, updated_at
                 FROM stash_tab_configs
                 WHERE league = ?1
                 ORDER BY sort_order ASC, tab_key ASC",
            )?;
            let tab_rows = tab_stmt.query_map(params![league], |row| {
                Ok(StashTabConfigRecord {
                    league: row.get(0)?,
                    tab_key: row.get(1)?,
                    display_name: row.get(2)?,
                    enabled: row.get::<_, i64>(3)? != 0,
                    skipped: row.get::<_, i64>(4)? != 0,
                    sentinel_tag: row.get(5)?,
                    tracking_mode: row.get(6)?,
                    sort_order: row.get(7)?,
                    updated_at: row.get(8)?,
                })
            })?;
            for r in tab_rows {
                let rec = r?;
                stored_tabs.insert(rec.tab_key.clone(), rec);
            }
        }

        let tab_configs: Vec<StashTabConfigRecord> = default_specialty_tab_configs(league)
            .into_iter()
            .map(|def| stored_tabs.remove(&def.tab_key).unwrap_or(def))
            .collect();

        let mut stmt = conn.prepare(
            "SELECT league, preset_name, sentinel_filter_mode, sentinel_note_pattern,
                    included_tabs_json, tab_grid_types_json, auto_refresh_on_zone,
                    use_poe2scout_uniques, use_listed_price_fallback, setup_completed, updated_at,
                    tracking_mode, excluded_tabs_json, overlay_currency_mode, overlay_price_basis,
                    stash_auto_detect
             FROM stash_setup_config WHERE league = ?1",
        )?;
        let mut rows = stmt.query(params![league])?;
        if let Some(row) = rows.next()? {
            let included_json: String = row.get(4)?;
            let grids_json: String = row.get(5)?;
            let excluded_json: String = row.get(12)?;
            let raw_preset: String = row.get(1)?;
            Ok(StashSetupConfig {
                league: row.get(0)?,
                preset_name: normalize_preset_name(&raw_preset).to_string(),
                sentinel_filter_mode: row.get(2)?,
                sentinel_note_pattern: row.get(3)?,
                included_tabs: serde_json::from_str(&included_json).unwrap_or_default(),
                tab_grid_types: serde_json::from_str(&grids_json).unwrap_or_default(),
                auto_refresh_on_zone: row.get::<_, i64>(6)? != 0,
                use_poe2scout_uniques: row.get::<_, i64>(7)? != 0,
                use_listed_price_fallback: row.get::<_, i64>(8)? != 0,
                setup_completed: row.get::<_, i64>(9)? != 0,
                updated_at: row.get(10)?,
                tracking_mode: row.get(11)?,
                excluded_tabs: serde_json::from_str(&excluded_json).unwrap_or_default(),
                overlay_currency_mode: row.get(13)?,
                overlay_price_basis: row.get(14)?,
                stash_auto_detect: row.get::<_, i64>(15)? != 0,
                tab_configs,
            })
        } else {
            let mut def = StashSetupConfig::default_for_league(league);
            def.tab_configs = tab_configs;
            Ok(def)
        }
    }

    pub fn save_stash_setup_config(&self, config: &StashSetupConfig) -> AppResult<StashSetupConfig> {
        let mut saved = config.clone();
        saved.updated_at = unix_timestamp();
        saved.preset_name = normalize_preset_name(&saved.preset_name).to_string();
        if saved.tracking_mode != "unit_prices_only" {
            saved.tracking_mode = "quantities".to_string();
        }
        if !matches!(
            saved.overlay_currency_mode.as_str(),
            "auto" | "divine" | "exalt"
        ) {
            saved.overlay_currency_mode = "auto".to_string();
        }
        if !matches!(saved.overlay_price_basis.as_str(), "unit" | "stack") {
            saved.overlay_price_basis = "unit".to_string();
        }
        if saved.tab_configs.is_empty() {
            saved.tab_configs = default_specialty_tab_configs(&saved.league);
        } else {
            for (idx, tc) in saved.tab_configs.iter_mut().enumerate() {
                tc.league = saved.league.clone();
                tc.sort_order = idx as i32;
                tc.updated_at = saved.updated_at;
                if tc.tracking_mode != "unit_prices_only" {
                    tc.tracking_mode = "quantities".to_string();
                }
            }
        }

        let included_json = serde_json::to_string(&saved.included_tabs)?;
        let excluded_json = serde_json::to_string(&saved.excluded_tabs)?;
        let grids_json = serde_json::to_string(&saved.tab_grid_types)?;
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;

        tx.execute(
            "INSERT INTO stash_setup_config (
                league, preset_name, sentinel_filter_mode, sentinel_note_pattern,
                included_tabs_json, tab_grid_types_json, auto_refresh_on_zone,
                use_poe2scout_uniques, use_listed_price_fallback, setup_completed, updated_at,
                tracking_mode, excluded_tabs_json, overlay_currency_mode, overlay_price_basis,
                stash_auto_detect
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(league) DO UPDATE SET
                preset_name = excluded.preset_name,
                sentinel_filter_mode = excluded.sentinel_filter_mode,
                sentinel_note_pattern = excluded.sentinel_note_pattern,
                included_tabs_json = excluded.included_tabs_json,
                tab_grid_types_json = excluded.tab_grid_types_json,
                auto_refresh_on_zone = excluded.auto_refresh_on_zone,
                use_poe2scout_uniques = excluded.use_poe2scout_uniques,
                use_listed_price_fallback = excluded.use_listed_price_fallback,
                setup_completed = excluded.setup_completed,
                updated_at = excluded.updated_at,
                tracking_mode = excluded.tracking_mode,
                excluded_tabs_json = excluded.excluded_tabs_json,
                overlay_currency_mode = excluded.overlay_currency_mode,
                overlay_price_basis = excluded.overlay_price_basis,
                stash_auto_detect = excluded.stash_auto_detect",
            params![
                saved.league,
                saved.preset_name,
                saved.sentinel_filter_mode,
                saved.sentinel_note_pattern,
                included_json,
                grids_json,
                i64::from(saved.auto_refresh_on_zone),
                i64::from(saved.use_poe2scout_uniques),
                i64::from(saved.use_listed_price_fallback),
                i64::from(saved.setup_completed),
                saved.updated_at,
                saved.tracking_mode,
                excluded_json,
                saved.overlay_currency_mode,
                saved.overlay_price_basis,
                i64::from(saved.stash_auto_detect),
            ],
        )?;

        for tc in &saved.tab_configs {
            tx.execute(
                "INSERT INTO stash_tab_configs (
                    league, tab_key, display_name, enabled, skipped, sentinel_tag,
                    tracking_mode, sort_order, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(league, tab_key) DO UPDATE SET
                    display_name = excluded.display_name,
                    enabled = excluded.enabled,
                    skipped = excluded.skipped,
                    sentinel_tag = excluded.sentinel_tag,
                    tracking_mode = excluded.tracking_mode,
                    sort_order = excluded.sort_order,
                    updated_at = excluded.updated_at",
                params![
                    saved.league,
                    tc.tab_key,
                    tc.display_name,
                    i64::from(tc.enabled),
                    i64::from(tc.skipped),
                    tc.sentinel_tag,
                    tc.tracking_mode,
                    tc.sort_order,
                    saved.updated_at,
                ],
            )?;
        }

        tx.commit()?;
        Ok(saved)
    }

    // --- Stash Layout Slot Overrides (User Calibration for Unmeasured Templates) ---

    pub fn list_stash_layout_overrides(
        &self,
        tab_key: Option<&str>,
    ) -> AppResult<Vec<StashLayoutOverrideRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut out = Vec::new();
        if let Some(tk) = tab_key {
            let mut stmt = conn.prepare(
                "SELECT tab_key, sub_tab, slot_id, nx, ny, nw, nh, item_name, hidden, updated_at
                 FROM stash_layout_overrides WHERE tab_key = ?1",
            )?;
            let rows = stmt.query_map(params![tk], map_layout_override_row)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT tab_key, sub_tab, slot_id, nx, ny, nw, nh, item_name, hidden, updated_at
                 FROM stash_layout_overrides",
            )?;
            let rows = stmt.query_map([], map_layout_override_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn upsert_stash_layout_override(
        &self,
        rec: &StashLayoutOverrideRecord,
    ) -> AppResult<StashLayoutOverrideRecord> {
        let saved = StashLayoutOverrideRecord {
            tab_key: rec.tab_key.trim().to_string(),
            sub_tab: if rec.sub_tab.trim().is_empty() {
                "default".to_string()
            } else {
                rec.sub_tab.trim().to_string()
            },
            slot_id: rec.slot_id.trim().to_string(),
            nx: rec.nx.clamp(0.0, 0.98),
            ny: rec.ny.clamp(0.0, 0.98),
            nw: rec.nw.clamp(0.02, 0.50),
            nh: rec.nh.clamp(0.02, 0.50),
            item_name: rec.item_name.trim().to_string(),
            hidden: rec.hidden,
            updated_at: unix_timestamp(),
        };
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO stash_layout_overrides (
                tab_key, sub_tab, slot_id, nx, ny, nw, nh, item_name, hidden, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(tab_key, sub_tab, slot_id) DO UPDATE SET
                nx = excluded.nx,
                ny = excluded.ny,
                nw = excluded.nw,
                nh = excluded.nh,
                item_name = excluded.item_name,
                hidden = excluded.hidden,
                updated_at = excluded.updated_at",
            params![
                saved.tab_key,
                saved.sub_tab,
                saved.slot_id,
                saved.nx,
                saved.ny,
                saved.nw,
                saved.nh,
                saved.item_name,
                i64::from(saved.hidden),
                saved.updated_at,
            ],
        )?;
        Ok(saved)
    }

    pub fn reset_stash_layout_overrides(&self, tab_key: &str) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "DELETE FROM stash_layout_overrides WHERE tab_key = ?1",
            params![tab_key],
        )?;
        Ok(())
    }

    // --- Stash Snapshots & Items ---

    pub fn insert_stash_snapshot(
        &self,
        summary: &StashSnapshotSummary,
        items: &[StashSnapshotItemRecord],
    ) -> AppResult<StashSnapshotSummary> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;

        // Auto-mark the very first snapshot of a league as the session baseline if none exists
        let existing_baseline: i64 = tx.query_row(
            "SELECT COUNT(*) FROM stash_snapshots WHERE league = ?1 AND is_session_baseline = 1",
            params![summary.league],
            |r| r.get(0),
        )?;
        let is_baseline = summary.is_session_baseline || existing_baseline == 0;

        if is_baseline && existing_baseline > 0 {
            tx.execute(
                "UPDATE stash_snapshots SET is_session_baseline = 0 WHERE league = ?1",
                params![summary.league],
            )?;
        }

        tx.execute(
            "INSERT INTO stash_snapshots (
                account_name, league, preset_name, captured_at,
                total_value_exalt, total_value_divine, divine_to_exalt,
                item_count, tab_count, fetched_count, total_matches,
                provider_summary, is_session_baseline
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                summary.account_name,
                summary.league,
                summary.preset_name,
                summary.captured_at,
                summary.total_value_exalt,
                summary.total_value_divine,
                summary.divine_to_exalt,
                summary.item_count,
                summary.tab_count,
                summary.fetched_count,
                summary.total_matches,
                summary.provider_summary,
                i64::from(is_baseline),
            ],
        )?;
        let snapshot_id = tx.last_insert_rowid();

        for item in items {
            tx.execute(
                "INSERT INTO stash_snapshot_items (
                    snapshot_id, item_fingerprint, tab_name, stash_kind, specialty_tab_key,
                    x, y, w, h,
                    name, base_type, rarity, category, icon_url, stack_size,
                    unit_value_exalt, unit_value_divine, total_value_exalt, total_value_divine,
                    price_source, listed_price_text, item_json
                 ) VALUES (
                    ?1, ?2, ?3, ?4, ?5,
                    ?6, ?7, ?8, ?9,
                    ?10, ?11, ?12, ?13, ?14, ?15,
                    ?16, ?17, ?18, ?19,
                    ?20, ?21, ?22
                 )",
                params![
                    snapshot_id,
                    item.item_fingerprint,
                    item.tab_name,
                    if item.stash_kind.eq_ignore_ascii_case("merchant") {
                        "merchant"
                    } else {
                        "player"
                    },
                    item.specialty_tab_key,
                    item.x,
                    item.y,
                    item.w.max(1),
                    item.h.max(1),
                    item.name,
                    item.base_type,
                    item.rarity,
                    item.category,
                    item.icon_url,
                    item.stack_size.max(1),
                    item.unit_value_exalt,
                    item.unit_value_divine,
                    item.total_value_exalt,
                    item.total_value_divine,
                    item.price_source,
                    item.listed_price_text,
                    item.item_json,
                ],
            )?;
        }

        // Retain newest 100 snapshots per league plus always keep the active session baseline
        // (ON DELETE CASCADE automatically cleans stash_snapshot_items to prevent 8-hour DB bloat).
        tx.execute(
            "DELETE FROM stash_snapshots
             WHERE league = ?1
               AND is_session_baseline = 0
               AND id NOT IN (
                   SELECT id FROM stash_snapshots
                   WHERE league = ?1
                   ORDER BY captured_at DESC, id DESC
                   LIMIT 100
               )",
            params![summary.league],
        )?;

        tx.commit()?;

        let mut out = summary.clone();
        out.id = snapshot_id;
        out.is_session_baseline = is_baseline;
        Ok(out)
    }

    pub fn list_stash_snapshots(
        &self,
        league: &str,
        limit: usize,
    ) -> AppResult<Vec<StashSnapshotSummary>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, account_name, league, preset_name, captured_at,
                    total_value_exalt, total_value_divine, divine_to_exalt,
                    item_count, tab_count, fetched_count, total_matches,
                    provider_summary, is_session_baseline
             FROM stash_snapshots
             WHERE league = ?1
             ORDER BY captured_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![league, limit as i64], map_stash_snapshot_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Aggregates filtered snapshot totals (Ex/Div, item count, tab count) via a single SQL
    /// GROUP BY query without reading `item_json` blobs (eliminates 200+ N+1 queries on zone changes).
    fn apply_filtered_totals_in_sql(
        &self,
        mut snaps: Vec<StashSnapshotSummary>,
        preset_name: &str,
        excluded_tabs: &[String],
    ) -> AppResult<Vec<StashSnapshotSummary>> {
        if snaps.is_empty() {
            return Ok(snaps);
        }

        let excluded_lower: std::collections::HashSet<String> = excluded_tabs
            .iter()
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        let id_csv = snaps
            .iter()
            .map(|s| s.id.to_string())
            .collect::<Vec<_>>()
            .join(",");

        let mut agg_by_snap: std::collections::HashMap<
            i64,
            (f64, f64, i64, std::collections::HashSet<String>),
        > = std::collections::HashMap::with_capacity(snaps.len());

        let sql = format!(
            "SELECT snapshot_id, tab_name, stash_kind,
                    COALESCE(SUM(total_value_exalt), 0.0),
                    COALESCE(SUM(total_value_divine), 0.0),
                    COUNT(*)
             FROM stash_snapshot_items
             WHERE snapshot_id IN ({id_csv})
             GROUP BY snapshot_id, tab_name, stash_kind"
        );

        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;

        for row in rows {
            let (snap_id, tab_name, stash_kind, ex, div, cnt) = row?;
            if !preset_allows_kind(preset_name, &stash_kind) {
                continue;
            }
            if excluded_lower.contains(&tab_name.trim().to_ascii_lowercase()) {
                continue;
            }
            let entry = agg_by_snap
                .entry(snap_id)
                .or_insert_with(|| (0.0, 0.0, 0, std::collections::HashSet::new()));
            entry.0 += ex;
            entry.1 += div;
            entry.2 += cnt;
            entry.3.insert(tab_name);
        }
        drop(stmt);
        drop(conn);

        for snap in &mut snaps {
            if let Some((ex, div, cnt, tabs)) = agg_by_snap.get(&snap.id) {
                snap.total_value_exalt = *ex;
                snap.total_value_divine = *div;
                snap.item_count = *cnt;
                snap.tab_count = tabs.len() as i64;
            } else {
                snap.total_value_exalt = 0.0;
                snap.total_value_divine = 0.0;
                snap.item_count = 0;
                snap.tab_count = 0;
            }
        }
        Ok(snaps)
    }

    /// Recomputes every historical snapshot's total value (Ex/Div), item count, and tab count
    /// directly in SQLite for the active Preset (`Player Stash` / `Player + Merchant Stash` /
    /// `Merchant Stash Only`) and per-tab `excluded_tabs` checkboxes—with ZERO GGG API calls!
    pub fn list_stash_snapshots_filtered(
        &self,
        league: &str,
        preset_name: &str,
        excluded_tabs: &[String],
        limit: usize,
    ) -> AppResult<Vec<StashSnapshotSummary>> {
        let base_snaps = self.list_stash_snapshots(league, limit)?;
        self.apply_filtered_totals_in_sql(base_snaps, preset_name, excluded_tabs)
    }

    /// Fetches ONLY the latest snapshot and the active session baseline (or oldest snapshot if
    /// no baseline is marked) with SQL-aggregated filtered totals — at most 2 snapshots total.
    pub fn get_session_latest_and_baseline_filtered(
        &self,
        league: &str,
        preset_name: &str,
        excluded_tabs: &[String],
    ) -> AppResult<(Option<StashSnapshotSummary>, Option<StashSnapshotSummary>)> {
        let (latest_raw, baseline_raw) = {
            let conn = self
                .conn
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let latest = conn
                .prepare(
                    "SELECT id, account_name, league, preset_name, captured_at,
                            total_value_exalt, total_value_divine, divine_to_exalt,
                            item_count, tab_count, fetched_count, total_matches,
                            provider_summary, is_session_baseline
                     FROM stash_snapshots
                     WHERE league = ?1
                     ORDER BY captured_at DESC, id DESC
                     LIMIT 1",
                )?
                .query_map(params![league], map_stash_snapshot_row)?
                .next()
                .transpose()?;

            let baseline = conn
                .prepare(
                    "SELECT id, account_name, league, preset_name, captured_at,
                            total_value_exalt, total_value_divine, divine_to_exalt,
                            item_count, tab_count, fetched_count, total_matches,
                            provider_summary, is_session_baseline
                     FROM stash_snapshots
                     WHERE league = ?1 AND is_session_baseline = 1
                     ORDER BY captured_at DESC, id DESC
                     LIMIT 1",
                )?
                .query_map(params![league], map_stash_snapshot_row)?
                .next()
                .transpose()?;

            let fallback_oldest = if baseline.is_none() && latest.is_some() {
                conn.prepare(
                    "SELECT id, account_name, league, preset_name, captured_at,
                            total_value_exalt, total_value_divine, divine_to_exalt,
                            item_count, tab_count, fetched_count, total_matches,
                            provider_summary, is_session_baseline
                     FROM stash_snapshots
                     WHERE league = ?1
                     ORDER BY captured_at ASC, id ASC
                     LIMIT 1",
                )?
                .query_map(params![league], map_stash_snapshot_row)?
                .next()
                .transpose()?
            } else {
                None
            };

            (latest, baseline.or(fallback_oldest))
        };

        let Some(latest) = latest_raw else {
            return Ok((None, None));
        };

        let mut pair = vec![latest.clone()];
        if let Some(ref base) = baseline_raw {
            if base.id != latest.id {
                pair.push(base.clone());
            }
        }
        let filtered = self.apply_filtered_totals_in_sql(pair, preset_name, excluded_tabs)?;
        let latest_out = filtered.first().cloned();
        let baseline_out = if let Some(ref base) = baseline_raw {
            filtered.iter().find(|s| s.id == base.id).cloned()
        } else {
            None
        };
        Ok((latest_out, baseline_out))
    }

    pub fn get_stash_snapshot_by_id(&self, snapshot_id: i64) -> AppResult<Option<StashSnapshotSummary>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, account_name, league, preset_name, captured_at,
                    total_value_exalt, total_value_divine, divine_to_exalt,
                    item_count, tab_count, fetched_count, total_matches,
                    provider_summary, is_session_baseline
             FROM stash_snapshots WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![snapshot_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(map_stash_snapshot_row(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_stash_snapshot_items(
        &self,
        snapshot_id: i64,
    ) -> AppResult<Vec<StashSnapshotItemRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, snapshot_id, item_fingerprint, tab_name, stash_kind, specialty_tab_key,
                    x, y, w, h,
                    name, base_type, rarity, category, icon_url, stack_size,
                    unit_value_exalt, unit_value_divine, total_value_exalt, total_value_divine,
                    price_source, listed_price_text, item_json
             FROM stash_snapshot_items
             WHERE snapshot_id = ?1
             ORDER BY total_value_exalt DESC, name ASC",
        )?;
        let rows = stmt.query_map(params![snapshot_id], |row| {
            Ok(StashSnapshotItemRecord {
                id: row.get(0)?,
                snapshot_id: row.get(1)?,
                item_fingerprint: row.get(2)?,
                tab_name: row.get(3)?,
                stash_kind: row.get(4)?,
                specialty_tab_key: row.get(5)?,
                x: row.get(6)?,
                y: row.get(7)?,
                w: row.get(8)?,
                h: row.get(9)?,
                name: row.get(10)?,
                base_type: row.get(11)?,
                rarity: row.get(12)?,
                category: row.get(13)?,
                icon_url: row.get(14)?,
                stack_size: row.get(15)?,
                unit_value_exalt: row.get(16)?,
                unit_value_divine: row.get(17)?,
                total_value_exalt: row.get(18)?,
                total_value_divine: row.get(19)?,
                price_source: row.get(20)?,
                listed_price_text: row.get(21)?,
                item_json: row.get(22)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn set_stash_session_baseline(&self, league: &str, snapshot_id: i64) -> AppResult<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE stash_snapshots SET is_session_baseline = 0 WHERE league = ?1",
            params![league],
        )?;
        tx.execute(
            "UPDATE stash_snapshots SET is_session_baseline = 1 WHERE league = ?1 AND id = ?2",
            params![league, snapshot_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_stash_snapshot(&self, snapshot_id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM stash_snapshots WHERE id = ?1", params![snapshot_id])?;
        Ok(())
    }

    // --- Clipboard Stash Items ---

    pub fn insert_stash_clipboard_item(
        &self,
        item: &StashClipboardItemRecord,
    ) -> AppResult<StashClipboardItemRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO stash_clipboard_items (
                league, tab_name, name, base_type, rarity, category, stack_size,
                icon_url, item_json, captured_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                item.league,
                item.tab_name,
                item.name,
                item.base_type,
                item.rarity,
                item.category,
                item.stack_size.max(1),
                item.icon_url,
                item.item_json,
                item.captured_at,
            ],
        )?;
        let mut out = item.clone();
        out.id = conn.last_insert_rowid();
        Ok(out)
    }

    pub fn list_stash_clipboard_items(&self, league: &str) -> AppResult<Vec<StashClipboardItemRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, league, tab_name, name, base_type, rarity, category, stack_size,
                    icon_url, item_json, captured_at
             FROM stash_clipboard_items
             WHERE league = ?1
             ORDER BY captured_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![league], |row| {
            Ok(StashClipboardItemRecord {
                id: row.get(0)?,
                league: row.get(1)?,
                tab_name: row.get(2)?,
                name: row.get(3)?,
                base_type: row.get(4)?,
                rarity: row.get(5)?,
                category: row.get(6)?,
                stack_size: row.get(7)?,
                icon_url: row.get(8)?,
                item_json: row.get(9)?,
                captured_at: row.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_stash_clipboard_item(&self, id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM stash_clipboard_items WHERE id = ?1", params![id])?;
        Ok(())
    }

    // --- poe2scout Unique Cache ---

    pub fn get_poe2scout_unique_cache(&self, league: &str) -> AppResult<Option<CachedPoe2ScoutUniques>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT league, fetched_at, payload_json FROM poe2scout_unique_cache WHERE league = ?1",
        )?;
        let mut rows = stmt.query(params![league])?;
        if let Some(row) = rows.next()? {
            Ok(Some(CachedPoe2ScoutUniques {
                league: row.get(0)?,
                fetched_at: row.get(1)?,
                payload_json: row.get(2)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_poe2scout_unique_cache(&self, cache: &CachedPoe2ScoutUniques) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO poe2scout_unique_cache (league, fetched_at, payload_json)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(league) DO UPDATE SET
                fetched_at = excluded.fetched_at,
                payload_json = excluded.payload_json",
            params![cache.league, cache.fetched_at, cache.payload_json],
        )?;
        Ok(())
    }

    // --- Stash Overlay Calibrations (DPI-Safe Normalized Ratios) ---

    pub fn get_stash_overlay_calibration(
        &self,
        resolution_key: &str,
    ) -> AppResult<StashOverlayCalibration> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let query_one = |key: &str| -> AppResult<Option<StashOverlayCalibration>> {
            let mut stmt = conn.prepare_cached(
                "SELECT resolution_key, norm_x, norm_y, norm_width, norm_height, default_grid_size, updated_at
                 FROM stash_overlay_calibrations WHERE resolution_key = ?1",
            )?;
            let mut rows = stmt.query(params![key])?;
            if let Some(row) = rows.next()? {
                let grid_raw: i64 = row.get(5)?;
                Ok(Some(StashOverlayCalibration {
                    resolution_key: row.get(0)?,
                    norm_x: row.get(1)?,
                    norm_y: row.get(2)?,
                    norm_width: row.get(3)?,
                    norm_height: row.get(4)?,
                    default_grid_size: if grid_raw == 24 { 24 } else { 12 },
                    updated_at: row.get(6)?,
                }))
            } else {
                Ok(None)
            }
        };

        if let Some(exact) = query_one(resolution_key)? {
            return Ok(exact);
        }
        if resolution_key != "default" {
            if let Some(fallback) = query_one("default")? {
                return Ok(StashOverlayCalibration {
                    resolution_key: resolution_key.to_string(),
                    ..fallback
                });
            }
        }
        Ok(StashOverlayCalibration::default_for_key(resolution_key))
    }

    pub fn save_stash_overlay_calibration(
        &self,
        cal: &StashOverlayCalibration,
    ) -> AppResult<StashOverlayCalibration> {
        let now = unix_timestamp();
        let grid = if cal.default_grid_size == 24 { 24 } else { 12 };
        let saved = StashOverlayCalibration {
            resolution_key: cal.resolution_key.trim().to_string(),
            norm_x: cal.norm_x.clamp(0.0, 0.95),
            norm_y: cal.norm_y.clamp(0.0, 0.95),
            norm_width: cal.norm_width.clamp(0.05, 0.98),
            norm_height: cal.norm_height.clamp(0.05, 0.98),
            default_grid_size: grid,
            updated_at: now,
        };

        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO stash_overlay_calibrations (
                resolution_key, norm_x, norm_y, norm_width, norm_height, default_grid_size, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(resolution_key) DO UPDATE SET
                norm_x = excluded.norm_x,
                norm_y = excluded.norm_y,
                norm_width = excluded.norm_width,
                norm_height = excluded.norm_height,
                default_grid_size = excluded.default_grid_size,
                updated_at = excluded.updated_at",
            params![
                saved.resolution_key,
                saved.norm_x,
                saved.norm_y,
                saved.norm_width,
                saved.norm_height,
                i64::from(saved.default_grid_size),
                saved.updated_at,
            ],
        )?;
        Ok(saved)
    }

    // --- Live-Captured Stash Tab Visual Fingerprints (Migration v8) ---

    pub fn upsert_stash_tab_fingerprint(&self, rec: &StoredStashTabFingerprint) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO stash_tab_fingerprints (
                resolution_key, tab_key, patches_json, mean_luma, captured_at
             ) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(resolution_key, tab_key) DO UPDATE SET
                patches_json = excluded.patches_json,
                mean_luma = excluded.mean_luma,
                captured_at = excluded.captured_at",
            params![
                rec.resolution_key.trim(),
                rec.tab_key.trim().to_ascii_lowercase(),
                rec.patches_json,
                rec.mean_luma,
                rec.captured_at,
            ],
        )?;
        Ok(())
    }

    /// Loads custom live-captured tab fingerprints for `resolution_key`, falling back to
    /// the most recent capture from another resolution for any `tab_key` not present under
    /// `resolution_key` (because normalized `[0..1]` patches transfer across aspect-matched sizes).
    pub fn list_stash_tab_fingerprints(
        &self,
        resolution_key: &str,
    ) -> AppResult<Vec<StoredStashTabFingerprint>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT resolution_key, tab_key, patches_json, mean_luma, captured_at
             FROM stash_tab_fingerprints
             ORDER BY CASE WHEN resolution_key = ?1 THEN 0 ELSE 1 END,
                      captured_at DESC",
        )?;
        let rows = stmt.query_map(params![resolution_key.trim()], |row| {
            Ok(StoredStashTabFingerprint {
                resolution_key: row.get(0)?,
                tab_key: row.get(1)?,
                patches_json: row.get(2)?,
                mean_luma: row.get(3)?,
                captured_at: row.get(4)?,
            })
        })?;

        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for row in rows {
            let rec = row?;
            if seen.insert(rec.tab_key.clone()) {
                out.push(rec);
            }
        }
        Ok(out)
    }

    pub fn delete_stash_tab_fingerprint(
        &self,
        resolution_key: Option<&str>,
        tab_key: &str,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let key_norm = tab_key.trim().to_ascii_lowercase();
        if let Some(res) = resolution_key.map(str::trim).filter(|s| !s.is_empty()) {
            conn.execute(
                "DELETE FROM stash_tab_fingerprints WHERE resolution_key = ?1 AND tab_key = ?2",
                params![res, key_norm],
            )?;
        } else {
            conn.execute(
                "DELETE FROM stash_tab_fingerprints WHERE tab_key = ?1",
                params![key_norm],
            )?;
        }
        Ok(())
    }

    // --- Per-Tab Calibration Micro-Offsets (Migration v9) ---

    pub fn list_stash_tab_micro_offsets(
        &self,
        resolution_key: &str,
    ) -> AppResult<Vec<StashTabMicroOffset>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT resolution_key, tab_key, dx, dy, dw, dh, updated_at
             FROM stash_tab_micro_offsets
             WHERE resolution_key = ?1
             ORDER BY tab_key ASC",
        )?;
        let rows = stmt.query_map(params![resolution_key.trim()], |row| {
            Ok(StashTabMicroOffset {
                resolution_key: row.get(0)?,
                tab_key: row.get(1)?,
                dx: row.get(2)?,
                dy: row.get(3)?,
                dw: row.get(4)?,
                dh: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_stash_tab_micro_offset(
        &self,
        offset: &StashTabMicroOffset,
    ) -> AppResult<StashTabMicroOffset> {
        let saved = StashTabMicroOffset {
            resolution_key: offset.resolution_key.trim().to_string(),
            tab_key: offset.tab_key.trim().to_ascii_lowercase(),
            dx: offset.dx.clamp(-0.08, 0.08),
            dy: offset.dy.clamp(-0.08, 0.08),
            dw: offset.dw.clamp(-0.08, 0.08),
            dh: offset.dh.clamp(-0.08, 0.08),
            updated_at: unix_timestamp(),
        };
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO stash_tab_micro_offsets (
                resolution_key, tab_key, dx, dy, dw, dh, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(resolution_key, tab_key) DO UPDATE SET
                dx = excluded.dx,
                dy = excluded.dy,
                dw = excluded.dw,
                dh = excluded.dh,
                updated_at = excluded.updated_at",
            params![
                saved.resolution_key,
                saved.tab_key,
                saved.dx,
                saved.dy,
                saved.dw,
                saved.dh,
                saved.updated_at,
            ],
        )?;
        Ok(saved)
    }

    pub fn delete_stash_tab_micro_offset(
        &self,
        resolution_key: &str,
        tab_key: &str,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "DELETE FROM stash_tab_micro_offsets WHERE resolution_key = ?1 AND tab_key = ?2",
            params![resolution_key.trim(), tab_key.trim().to_ascii_lowercase()],
        )?;
        Ok(())
    }

    // --- User-Captured Negative (Regular/Empty) Tab Fingerprints (Migration v9) ---

    pub fn insert_stash_negative_fingerprint(
        &self,
        resolution_key: &str,
        label: &str,
        patches_json: &str,
        mean_luma: f64,
    ) -> AppResult<StoredNegativeFingerprint> {
        let now = unix_timestamp();
        let res = resolution_key.trim().to_string();
        let lbl = if label.trim().is_empty() {
            "Regular / Empty Stash".to_string()
        } else {
            label.trim().to_string()
        };
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO stash_negative_fingerprints (
                resolution_key, label, patches_json, mean_luma, captured_at
             ) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![res, lbl, patches_json, mean_luma, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(StoredNegativeFingerprint {
            id,
            resolution_key: res,
            label: lbl,
            patches_json: patches_json.to_string(),
            mean_luma,
            captured_at: now,
        })
    }

    pub fn list_stash_negative_fingerprints(
        &self,
        resolution_key: Option<&str>,
    ) -> AppResult<Vec<StoredNegativeFingerprint>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut out = Vec::new();
        if let Some(res) = resolution_key.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = conn.prepare(
                "SELECT id, resolution_key, label, patches_json, mean_luma, captured_at
                 FROM stash_negative_fingerprints
                 WHERE resolution_key = ?1
                 ORDER BY captured_at DESC, id DESC",
            )?;
            let rows = stmt.query_map(params![res], map_negative_fingerprint_row)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, resolution_key, label, patches_json, mean_luma, captured_at
                 FROM stash_negative_fingerprints
                 ORDER BY captured_at DESC, id DESC",
            )?;
            let rows = stmt.query_map([], map_negative_fingerprint_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn clear_stash_negative_fingerprints(
        &self,
        resolution_key: Option<&str>,
    ) -> AppResult<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let deleted = if let Some(res) = resolution_key.map(str::trim).filter(|s| !s.is_empty()) {
            conn.execute(
                "DELETE FROM stash_negative_fingerprints WHERE resolution_key = ?1",
                params![res],
            )?
        } else {
            conn.execute("DELETE FROM stash_negative_fingerprints", [])?
        };
        Ok(deleted)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppraisalSale {
    pub related: bool,
    pub traded_at: i64,
    pub amount: f64,
    pub currency: String,
    pub item_json: String,
}

fn map_merchant_trade_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MerchantTradeRecord> {
    Ok(MerchantTradeRecord {
        id: row.get(0)?,
        account_name: row.get(1)?,
        league: row.get(2)?,
        trade_id: row.get(3)?,
        direction: row.get(4)?,
        traded_at: row.get(5)?,
        item_name: row.get(6)?,
        item_base_type: row.get(7)?,
        item_category: row.get(8)?,
        rarity: row.get(9)?,
        icon_url: row.get(10)?,
        stack_size: row.get(11)?,
        price_amount: row.get(12)?,
        price_currency: row.get(13)?,
        value_exalt: row.get(14)?,
        value_divine: row.get(15)?,
        counterparty: row.get(16)?,
        item_json: row.get(17)?,
        reviewed: row.get::<_, i64>(18)? != 0,
        source: row.get(19)?,
        notes: row.get(20)?,
        created_at: row.get(21)?,
    })
}

fn map_stash_snapshot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StashSnapshotSummary> {
    Ok(StashSnapshotSummary {
        id: row.get(0)?,
        account_name: row.get(1)?,
        league: row.get(2)?,
        preset_name: row.get(3)?,
        captured_at: row.get(4)?,
        total_value_exalt: row.get(5)?,
        total_value_divine: row.get(6)?,
        divine_to_exalt: row.get(7)?,
        item_count: row.get(8)?,
        tab_count: row.get(9)?,
        fetched_count: row.get(10)?,
        total_matches: row.get(11)?,
        provider_summary: row.get(12)?,
        is_session_baseline: row.get::<_, i64>(13)? != 0,
    })
}

fn map_layout_override_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StashLayoutOverrideRecord> {
    Ok(StashLayoutOverrideRecord {
        tab_key: row.get(0)?,
        sub_tab: row.get(1)?,
        slot_id: row.get(2)?,
        nx: row.get(3)?,
        ny: row.get(4)?,
        nw: row.get(5)?,
        nh: row.get(6)?,
        item_name: row.get(7)?,
        hidden: row.get::<_, i64>(8)? != 0,
        updated_at: row.get(9)?,
    })
}

fn map_negative_fingerprint_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<StoredNegativeFingerprint> {
    Ok(StoredNegativeFingerprint {
        id: row.get(0)?,
        resolution_key: row.get(1)?,
        label: row.get(2)?,
        patches_json: row.get(3)?,
        mean_luma: row.get(4)?,
        captured_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appraisal_uses_only_recent_completed_sales_for_this_account_league_and_base() {
        let db = Database::open_in_memory().unwrap();
        let now = unix_timestamp();
        let raw = serde_json::json!([{
            "id": "1", "time": now, "price": {"amount": 3, "currency": "divine"},
            "item": {"frameType": 2, "name": "Sun Crown", "baseType": "Iron Crown",
                "sockets": [{}, {}], "sanctified": true,
                "properties": [{"name":"Quality","values":[["+25%",1]]}],
                "explicitMods": ["+104 to maximum Life"]}
        }]);
        let mut rows = crate::merchant::client::parse_merchant_history_json(
            &raw.to_string(), "Hero", "League", now,
        ).unwrap();
        let sale = rows[0].clone();
        for n in 2..=10 {
            let mut row = sale.clone();
            row.trade_id = n.to_string();
            match n {
                2 => row.account_name = "Other".into(),
                3 => row.league = "Standard".into(),
                4 => row.traded_at -= 22 * 86400,
                5 => row.direction = "buy".into(),
                6 => row.item_base_type = "Golden Crown".into(),
                7 => row.source = "manual".into(),
                8 => row.price_currency = "chaos".into(),
                9 => row.rarity = "Magic".into(),
                _ => row.stack_size = 2,
            }
            rows.push(row);
        }
        db.upsert_merchant_trades(&rows).unwrap();
        let read = || db.appraisal_sales("League", "Iron Crown", "Rare", "Another Name", &[]).unwrap();
        assert!(read().is_empty());
        db.save_ggg_session(&StoredGggSession {
            account_name: "Hero".into(), account_name_override: String::new(),
            realm: "poe2".into(), encrypted_cookies_b64: String::new(),
            has_cf_clearance: false, connected_at: now, last_verified_at: now,
        }).unwrap();
        let recent = read();
        assert_eq!(recent.len(), 1);
        let item: serde_json::Value = serde_json::from_str(&recent[0].item_json).unwrap();
        assert_eq!(item["quality"], 25);
        assert_eq!(item["socketCount"], 2);
        assert_eq!(item["sanctified"], true);
        assert_eq!(recent[0].currency, "divine");
        let broader = db.appraisal_sales("League", "Iron Crown", "Rare", "", &["Golden Crown"]).unwrap();
        assert_eq!(broader.len(), 2);
        assert!(!broader[0].related && broader[1].related);
    }

    #[test]
    fn migration_v4_persists_per_tab_configs_overrides_and_filters_presets() {
        let db = Database::open_in_memory().expect("open in-memory db");
        let mut setup = db
            .get_stash_setup_config("Forbidden Rites")
            .expect("default setup");
        assert_eq!(setup.preset_name, "Player Stash");
        assert_eq!(setup.tab_configs.len(), 10);
        assert_eq!(setup.tab_configs[0].tab_key, "abyss");
        assert_eq!(setup.tab_configs[0].sentinel_tag, "~price 99 waystone-1");
        assert_eq!(setup.tab_configs[9].sentinel_tag, "~price 99 waystone-10");
        // Option A: new installs default safely to Manual Hotkey Only; opting in persists cleanly
        assert!(!setup.stash_auto_detect);
        assert!(!db.stash_auto_detect_enabled("Forbidden Rites").unwrap());

        // Customize a tab, opt into Auto-detect in Hideout, and skip another
        setup.stash_auto_detect = true;
        setup.tab_configs[0].sentinel_tag = "~price 99 waystone-11".to_string();
        setup.tab_configs[6].skipped = true;
        setup.tab_configs[6].enabled = false;
        setup.excluded_tabs = vec!["Breach".to_string()];
        setup.setup_completed = true;
        db.save_stash_setup_config(&setup).expect("save setup");

        let reloaded = db
            .get_stash_setup_config("Forbidden Rites")
            .expect("reload setup");
        assert!(reloaded.stash_auto_detect);
        assert!(db.stash_auto_detect_enabled("Forbidden Rites").unwrap());
        assert!(!db.stash_auto_detect_enabled("Standard").unwrap());
        assert_eq!(
            reloaded.tab_configs[0].sentinel_tag,
            "~price 99 waystone-11"
        );
        assert!(reloaded.tab_configs[6].skipped);
        assert!(!reloaded.tab_configs[6].enabled);
        assert_eq!(reloaded.excluded_tabs, vec!["Breach".to_string()]);

        // Insert mixed player + merchant snapshot items and verify instant SQLite preset & checkbox filtering
        let summary = StashSnapshotSummary {
            id: 0,
            account_name: "Exile#1234".to_string(),
            league: "Forbidden Rites".to_string(),
            preset_name: "Player + Merchant Stash".to_string(),
            captured_at: 1_700_000_000,
            total_value_exalt: 1_500.0,
            total_value_divine: 3.75,
            divine_to_exalt: 400.0,
            item_count: 3,
            tab_count: 3,
            fetched_count: 3,
            total_matches: 3,
            provider_summary: "Player + Merchant".to_string(),
            is_session_baseline: true,
        };
        let mk_item = |fp: &str, tab: &str, kind: &str, key: &str, ex: f64| StashSnapshotItemRecord {
            id: 0,
            snapshot_id: 0,
            item_fingerprint: fp.to_string(),
            tab_name: tab.to_string(),
            stash_kind: kind.to_string(),
            specialty_tab_key: key.to_string(),
            x: 0,
            y: 0,
            w: 1,
            h: 1,
            name: format!("Item {fp}"),
            base_type: "Base".to_string(),
            rarity: "Currency".to_string(),
            category: "Currency".to_string(),
            icon_url: String::new(),
            stack_size: 1,
            unit_value_exalt: ex,
            unit_value_divine: ex / 400.0,
            total_value_exalt: ex,
            total_value_divine: ex / 400.0,
            price_source: "poe.ninja".to_string(),
            listed_price_text: String::new(),
            item_json: "{}".to_string(),
        };
        db.insert_stash_snapshot(
            &summary,
            &[
                mk_item("p1", "Abyss", "player", "abyss", 500.0),
                mk_item("p2", "Breach", "player", "breach", 300.0),
                mk_item("m1", "Merchant: 1", "merchant", "", 700.0),
            ],
        )
        .expect("insert snapshot");

        // Player Stash preset (no exclusions) -> 500 + 300 = 800 Ex (excludes merchant 700!)
        let player_only = db
            .list_stash_snapshots_filtered("Forbidden Rites", "Player Stash", &[], 10)
            .expect("filter player");
        assert!((player_only[0].total_value_exalt - 800.0).abs() < 1e-6);

        // Player Stash preset excluding Breach -> 500 Ex
        let player_no_breach = db
            .list_stash_snapshots_filtered(
                "Forbidden Rites",
                "Player Stash",
                &["Breach".to_string()],
                10,
            )
            .expect("filter player excl breach");
        assert!((player_no_breach[0].total_value_exalt - 500.0).abs() < 1e-6);

        // Player + Merchant Stash -> 1500 Ex
        let combined = db
            .list_stash_snapshots_filtered("Forbidden Rites", "Player + Merchant Stash", &[], 10)
            .expect("filter combined");
        assert!((combined[0].total_value_exalt - 1500.0).abs() < 1e-6);

        // Merchant Stash Only -> 700 Ex
        let merchant_only = db
            .list_stash_snapshots_filtered("Forbidden Rites", "Merchant Stash Only", &[], 10)
            .expect("filter merchant");
        assert!((merchant_only[0].total_value_exalt - 700.0).abs() < 1e-6);
    }

    #[test]
    fn height_proportional_defaults_preserve_exact_square_canonical_pane_across_aspect_ratios() {
        let cases = [
            ("1920x1080@100", 1920.0_f64, 1080.0_f64),
            ("2560x1440@125", 2560.0_f64, 1440.0_f64),
            ("3840x2160@150", 3840.0_f64, 2160.0_f64),
            ("2560x1600@125", 2560.0_f64, 1600.0_f64),
            ("3440x1440@100", 3440.0_f64, 1440.0_f64),
        ];
        for (key, w, h) in cases {
            let cal = StashOverlayCalibration::default_for_key(key);
            let px_x = cal.norm_x * w;
            let px_y = cal.norm_y * h;
            let px_w = cal.norm_width * w;
            let px_h = cal.norm_height * h;
            let expected_side = (1260.0 / 2160.0) * h;
            assert!((px_w - expected_side).abs() < 0.05, "{key}: width {px_w} != {expected_side}");
            assert!((px_h - expected_side).abs() < 0.05, "{key}: height {px_h} != {expected_side}");
            assert!((px_w - px_h).abs() < 0.05, "{key}: pane must be exact 1:1 square");
            assert!((px_x - (35.0 / 2160.0) * h).abs() < 0.05, "{key}: x mismatch");
            assert!((px_y - (254.0 / 2160.0) * h).abs() < 0.05, "{key}: y mismatch");
            assert_eq!(cal.updated_at, 0);
        }
    }

    #[test]
    fn migration_v9_persists_hidden_slots_micro_offsets_and_negative_fingerprints() {
        let db = Database::open_in_memory().expect("open db");

        // Hidden slot override roundtrip
        let ov = StashLayoutOverrideRecord {
            tab_key: "currency".to_string(),
            sub_tab: "default".to_string(),
            slot_id: "curr_chaos".to_string(),
            nx: 0.028,
            ny: 0.467,
            nw: 0.0905,
            nh: 0.0905,
            item_name: "Chaos Orb".to_string(),
            hidden: true,
            updated_at: 0,
        };
        let saved = db.upsert_stash_layout_override(&ov).expect("save hidden override");
        assert!(saved.hidden);
        let list = db.list_stash_layout_overrides(Some("currency")).expect("list overrides");
        assert_eq!(list.len(), 1);
        assert!(list[0].hidden);

        // Micro-offset roundtrip + clamping + delete
        let mo = StashTabMicroOffset {
            resolution_key: "3840x2160@150".to_string(),
            tab_key: "Fragments".to_string(),
            dx: 0.004,
            dy: -0.002,
            dw: 0.25, // clamps to 0.08
            dh: -0.25, // clamps to -0.08
            updated_at: 0,
        };
        let saved_mo = db.upsert_stash_tab_micro_offset(&mo).expect("save micro offset");
        assert_eq!(saved_mo.tab_key, "fragments");
        assert!((saved_mo.dw - 0.08).abs() < 1e-6);
        assert!((saved_mo.dh + 0.08).abs() < 1e-6);
        let mo_list = db.list_stash_tab_micro_offsets("3840x2160@150").expect("list mo");
        assert_eq!(mo_list.len(), 1);
        db.delete_stash_tab_micro_offset("3840x2160@150", "fragments").expect("delete mo");
        assert!(db.list_stash_tab_micro_offsets("3840x2160@150").unwrap().is_empty());

        // Negative fingerprint insert, list, clear
        let nf = db
            .insert_stash_negative_fingerprint("3840x2160@150", "Empty Quad", "[]", 12.5)
            .expect("insert neg fp");
        assert!(nf.id > 0);
        let nf_list = db
            .list_stash_negative_fingerprints(Some("3840x2160@150"))
            .expect("list neg fp");
        assert_eq!(nf_list.len(), 1);
        assert_eq!(nf_list[0].label, "Empty Quad");
        let cleared = db
            .clear_stash_negative_fingerprints(Some("3840x2160@150"))
            .expect("clear neg fp");
        assert_eq!(cleared, 1);
        assert!(db.list_stash_negative_fingerprints(None).unwrap().is_empty());
    }
}
