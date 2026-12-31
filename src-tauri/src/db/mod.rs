mod advisor;
pub mod migrations;
pub mod slice2b;
pub mod slice3;
pub mod slice4;
pub mod slice5;
pub mod slice6;

pub use slice2b::*;
pub use slice3::*;
pub use slice4::*;
pub use slice5::*;
pub use slice6::*;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

fn default_purchase_capture_hotkey() -> String {
    "Ctrl+Shift+B".to_string()
}

fn default_stash_clipboard_scan_hotkey() -> String {
    "Ctrl+Shift+C".to_string()
}

fn default_toggle_stash_overlay_hotkey() -> String {
    "Ctrl+Shift+V".to_string()
}

fn default_stash_overlay_next_tab_hotkey() -> String {
    "Alt+Right".to_string()
}

fn default_stash_overlay_prev_tab_hotkey() -> String {
    "Alt+Left".to_string()
}

fn default_stash_overlay_cycle_currency_hotkey() -> String {
    "Alt+Up".to_string()
}

fn default_stash_overlay_next_sub_tab_hotkey() -> String {
    "Alt+Down".to_string()
}

fn default_quick_hideout_hotkey() -> String {
    "F5".to_string()
}

fn default_quick_dnd_hotkey() -> String {
    "F6".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    pub toggle_main: String,
    pub toggle_hud_edit: String,
    pub price_check: String,
    #[serde(default = "default_purchase_capture_hotkey")]
    pub purchase_capture: String,
    #[serde(default = "default_stash_clipboard_scan_hotkey")]
    pub stash_clipboard_scan: String,
    #[serde(default = "default_toggle_stash_overlay_hotkey")]
    pub toggle_stash_overlay: String,
    #[serde(default = "default_stash_overlay_next_tab_hotkey")]
    pub stash_overlay_next_tab: String,
    #[serde(default = "default_stash_overlay_prev_tab_hotkey")]
    pub stash_overlay_prev_tab: String,
    #[serde(default = "default_stash_overlay_cycle_currency_hotkey")]
    pub stash_overlay_cycle_currency: String,
    #[serde(default = "default_stash_overlay_next_sub_tab_hotkey")]
    pub stash_overlay_next_sub_tab: String,
    #[serde(default = "default_quick_hideout_hotkey")]
    pub quick_hideout: String,
    #[serde(default = "default_quick_dnd_hotkey")]
    pub quick_dnd: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_main: "Shift+Space".to_string(),
            toggle_hud_edit: "F8".to_string(),
            price_check: "Ctrl+D".to_string(),
            purchase_capture: default_purchase_capture_hotkey(),
            stash_clipboard_scan: default_stash_clipboard_scan_hotkey(),
            toggle_stash_overlay: default_toggle_stash_overlay_hotkey(),
            stash_overlay_next_tab: default_stash_overlay_next_tab_hotkey(),
            stash_overlay_prev_tab: default_stash_overlay_prev_tab_hotkey(),
            stash_overlay_cycle_currency: default_stash_overlay_cycle_currency_hotkey(),
            stash_overlay_next_sub_tab: default_stash_overlay_next_sub_tab_hotkey(),
            quick_hideout: default_quick_hideout_hotkey(),
            quick_dnd: default_quick_dnd_hotkey(),
        }
    }
}

fn default_auto_copy_on_price_check() -> bool {
    true
}

fn default_whisper_sound_enabled() -> bool {
    false
}

fn default_active_campaign_route_id() -> String {
    "builtin:recommended".to_string()
}

fn default_campaign_auto_advance() -> bool {
    true
}

fn default_price_check_auto_select() -> bool {
    true
}

pub const DEFAULT_PRICE_CHECK_BROAD_PERCENT: u8 = 5;

fn default_price_check_broad_percent() -> u8 {
    DEFAULT_PRICE_CHECK_BROAD_PERCENT
}

fn default_obs_enabled() -> bool {
    false
}

fn default_obs_host() -> String {
    "127.0.0.1".to_string()
}

fn default_obs_port() -> u16 {
    4455
}

fn default_obs_cooldown_secs() -> u32 {
    20
}

fn default_hud_visibility_mode() -> String {
    "auto".to_string()
}

fn default_chat_macros_enabled() -> bool {
    true
}

fn default_minimize_to_tray_on_close() -> bool {
    true
}

fn default_game_language() -> String {
    "auto".to_string()
}

fn normalize_hud_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "always" => "always".to_string(),
        "hidden" => "hidden".to_string(),
        _ => "auto".to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub client_txt_path: String,
    pub league: String,
    pub hotkeys: HotkeyConfig,
    pub hud_opacity: u8,
    pub hud_enabled: bool,
    pub hud_dev_preview: bool,
    #[serde(default = "default_auto_copy_on_price_check")]
    pub auto_copy_on_price_check: bool,
    #[serde(default = "default_price_check_auto_select")]
    pub price_check_auto_select: bool,
    #[serde(default = "default_price_check_broad_percent")]
    pub price_check_broad_percent: u8,
    #[serde(default = "default_whisper_sound_enabled")]
    pub whisper_sound_enabled: bool,
    #[serde(default)]
    pub custom_whisper_regexes: Vec<String>,
    #[serde(default = "default_active_campaign_route_id")]
    pub active_campaign_route_id: String,
    #[serde(default = "default_campaign_auto_advance")]
    pub campaign_auto_advance: bool,
    #[serde(default = "default_obs_enabled")]
    pub obs_enabled: bool,
    #[serde(default = "default_obs_host")]
    pub obs_host: String,
    #[serde(default = "default_obs_port")]
    pub obs_port: u16,
    #[serde(default = "default_obs_cooldown_secs")]
    pub obs_cooldown_secs: u32,
    #[serde(default = "default_hud_visibility_mode")]
    pub act_tracker_hud_mode: String,
    #[serde(default = "default_hud_visibility_mode")]
    pub wealth_hud_mode: String,
    #[serde(default = "default_hud_visibility_mode")]
    pub trade_whispers_hud_mode: String,
    #[serde(default)]
    pub stash_auto_detect_in_towns: bool,
    #[serde(default = "default_chat_macros_enabled")]
    pub chat_macros_enabled: bool,
    #[serde(default)]
    pub dnd_message: String,
    #[serde(default = "default_minimize_to_tray_on_close")]
    pub minimize_to_tray_on_close: bool,
    #[serde(default = "default_game_language")]
    pub game_language: String,
    #[serde(default)]
    pub developer_mode: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", skip_deserializing)]
    pub upgrade_comparison_enabled: Option<bool>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            client_txt_path: String::new(),
            league: "Forbidden Rites".to_string(),
            hotkeys: HotkeyConfig::default(),
            hud_opacity: 92,
            hud_enabled: true,
            hud_dev_preview: false,
            auto_copy_on_price_check: true,
            price_check_auto_select: true,
            price_check_broad_percent: DEFAULT_PRICE_CHECK_BROAD_PERCENT,
            whisper_sound_enabled: false,
            custom_whisper_regexes: Vec::new(),
            active_campaign_route_id: default_active_campaign_route_id(),
            campaign_auto_advance: true,
            obs_enabled: false,
            obs_host: default_obs_host(),
            obs_port: default_obs_port(),
            obs_cooldown_secs: default_obs_cooldown_secs(),
            act_tracker_hud_mode: default_hud_visibility_mode(),
            wealth_hud_mode: default_hud_visibility_mode(),
            trade_whispers_hud_mode: default_hud_visibility_mode(),
            stash_auto_detect_in_towns: false,
            chat_macros_enabled: true,
            dnd_message: String::new(),
            minimize_to_tray_on_close: true,
            game_language: default_game_language(),
            developer_mode: false,
            upgrade_comparison_enabled: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CachedEconomySnapshot {
    pub league: String,
    pub category: String,
    pub fetched_at: i64,
    pub primary_currency: String,
    pub secondary_currency: String,
    pub divine_to_exalt: Option<f64>,
    pub divine_to_chaos: Option<f64>,
    pub divine_to_annul: Option<f64>,
    pub payload_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EconomyFavoriteRecord {
    pub item_id: String,
    pub category: String,
    pub item_name: String,
    pub icon_url: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StaticTradeIcon {
    pub id: String,
    pub category: String,
    pub label: String,
    pub image_path: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HudWidgetLayout {
    pub widget_id: String,
    pub x: f64,
    pub y: f64,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub visible: bool,
    pub collapsed: bool,
}

pub fn default_hud_layouts() -> Vec<HudWidgetLayout> {
    vec![
        HudWidgetLayout {
            widget_id: "session_profit".to_string(),
            x: 68.0,
            y: 56.0,
            width: Some(296.0),
            height: None,
            visible: true,
            collapsed: false,
        },
        HudWidgetLayout {
            widget_id: "act_tracker".to_string(),
            x: 68.0,
            y: 196.0,
            width: Some(304.0),
            height: None,
            visible: true,
            collapsed: false,
        },
        HudWidgetLayout {
            widget_id: "trade_whispers".to_string(),
            x: 928.0,
            y: 56.0,
            width: Some(320.0),
            height: None,
            visible: true,
            collapsed: false,
        },
    ]
}

pub fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct Database {
    conn: Mutex<Connection>,
    /// In-memory cache of `app_settings` updated coherently on every `save_settings` call,
    /// eliminating idle SQLite polling overhead from background tracker/detector loops.
    settings_cache: Mutex<Option<AppSettings>>,
}

impl Drop for Database {
    fn drop(&mut self) {
        self.checkpoint_wal();
    }
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;",
        )?;
        migrations::run_migrations(&mut conn)?;
        let db = Self {
            conn: Mutex::new(conn),
            settings_cache: Mutex::new(None),
        };
        db.seed_default_hud_layouts_if_empty()?;
        Ok(db)
    }

    #[doc(hidden)]
    pub fn open_in_memory() -> AppResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        migrations::run_migrations(&mut conn)?;
        let db = Self {
            conn: Mutex::new(conn),
            settings_cache: Mutex::new(None),
        };
        db.seed_default_hud_layouts_if_empty()?;
        Ok(db)
    }

    fn seed_default_hud_layouts_if_empty(&self) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM hud_layouts", [], |row| row.get(0))?;
        if count == 0 {
            let now = unix_timestamp();
            for layout in default_hud_layouts() {
                conn.execute(
                    "INSERT INTO hud_layouts (widget_id, x, y, width, height, visible, collapsed, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        layout.widget_id,
                        layout.x,
                        layout.y,
                        layout.width,
                        layout.height,
                        i64::from(layout.visible),
                        i64::from(layout.collapsed),
                        now,
                    ],
                )?;
            }
        }
        Ok(())
    }

    pub fn get_settings(&self) -> AppResult<AppSettings> {
        let mut cache = self
            .settings_cache
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if let Some(ref cached) = *cache {
            return Ok(cached.clone());
        }
        let mut map = HashMap::new();
        {
            let conn = self
                .conn
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let mut stmt = conn.prepare(
                "SELECT key, value FROM app_settings
                 WHERE key NOT LIKE 'waystone_regex_preset_extra:%'
                   AND key NOT GLOB 'build_advisor:*'
                   AND key NOT IN (
                       'pinned_character_name',
                       'removed_character_names',
                       'confirmed_auto_character_name',
                       'character_class_freshness'
                   )",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;

            for row in rows {
                let (k, v) = row?;
                map.insert(k, v);
            }
        }

        let mut settings = AppSettings::default();
        if let Some(v) = map.get("client_txt_path") {
            settings.client_txt_path = v.clone();
        }
        if let Some(v) = map.get("league") {
            if !v.trim().is_empty() {
                settings.league = v.clone();
            }
        }
        if let Some(v) = map.get("hotkeys") {
            if let Ok(parsed) = serde_json::from_str::<HotkeyConfig>(v) {
                settings.hotkeys = parsed;
            }
        }
        if let Some(v) = map.get("hud_opacity") {
            if let Ok(parsed) = v.parse::<u8>() {
                settings.hud_opacity = parsed.clamp(30, 100);
            }
        }
        if let Some(v) = map.get("hud_enabled") {
            settings.hud_enabled = v == "true" || v == "1";
        }
        if let Some(v) = map.get("hud_dev_preview") {
            settings.hud_dev_preview = v == "true" || v == "1";
        }
        if let Some(v) = map.get("auto_copy_on_price_check") {
            settings.auto_copy_on_price_check = v == "true" || v == "1";
        }
        if let Some(v) = map.get("price_check_auto_select") {
            settings.price_check_auto_select = v == "true" || v == "1";
        }
        if let Some(v) = map.get("price_check_broad_percent") {
            if let Ok(parsed) = v.parse::<u8>() {
                settings.price_check_broad_percent = parsed.clamp(1, 50);
            }
        }
        if let Some(v) = map.get("whisper_sound_enabled") {
            settings.whisper_sound_enabled = v == "true" || v == "1";
        }
        if let Some(v) = map.get("custom_whisper_regexes") {
            if let Ok(parsed) = serde_json::from_str::<Vec<String>>(v) {
                settings.custom_whisper_regexes = parsed;
            }
        }
        if let Some(v) = map.get("active_campaign_route_id") {
            if !v.trim().is_empty() {
                settings.active_campaign_route_id = v.clone();
            }
        }
        if let Some(v) = map.get("campaign_auto_advance") {
            settings.campaign_auto_advance = v == "true" || v == "1";
        }
        if let Some(v) = map.get("obs_enabled") {
            settings.obs_enabled = v == "true" || v == "1";
        }
        if let Some(v) = map.get("obs_host") {
            if !v.trim().is_empty() {
                settings.obs_host = v.trim().to_string();
            }
        }
        if let Some(v) = map.get("obs_port") {
            if let Ok(parsed) = v.parse::<u16>() {
                if parsed > 0 {
                    settings.obs_port = parsed;
                }
            }
        }
        if let Some(v) = map.get("obs_cooldown_secs") {
            if let Ok(parsed) = v.parse::<u32>() {
                settings.obs_cooldown_secs = parsed.clamp(5, 300);
            }
        }
        if let Some(v) = map.get("act_tracker_hud_mode") {
            settings.act_tracker_hud_mode = normalize_hud_mode(v);
        }
        if let Some(v) = map.get("wealth_hud_mode") {
            settings.wealth_hud_mode = normalize_hud_mode(v);
        }
        if let Some(v) = map.get("trade_whispers_hud_mode") {
            settings.trade_whispers_hud_mode = normalize_hud_mode(v);
        }
        if let Some(v) = map.get("stash_auto_detect_in_towns") {
            settings.stash_auto_detect_in_towns = v == "true" || v == "1";
        }
        if let Some(v) = map.get("chat_macros_enabled") {
            settings.chat_macros_enabled = v == "true" || v == "1";
        }
        if let Some(v) = map.get("dnd_message") {
            settings.dnd_message = v.clone();
        }
        if let Some(v) = map.get("minimize_to_tray_on_close") {
            settings.minimize_to_tray_on_close = v == "true" || v == "1";
        }
        if let Some(v) = map.get("game_language") {
            settings.game_language = crate::clipboard::normalize_game_language_setting(v);
        }
        if let Some(v) = map.get("developer_mode") {
            settings.developer_mode = v == "true" || v == "1";
        }

        settings.upgrade_comparison_enabled = map
            .get("build_comparison_enabled")
            .filter(|v| *v == "1")
            .map(|_| true);
        *cache = Some(settings.clone());

        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> AppResult<AppSettings> {
        let mut cache = self
            .settings_cache
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut normalized = settings.clone();
        normalized.hud_opacity = normalized.hud_opacity.clamp(30, 100);
        normalized.price_check_broad_percent = normalized.price_check_broad_percent.clamp(1, 50);
        if normalized.league.trim().is_empty() {
            normalized.league = AppSettings::default().league;
        }
        if normalized.active_campaign_route_id.trim().is_empty() {
            normalized.active_campaign_route_id = default_active_campaign_route_id();
        }
        normalized.obs_host = normalized.obs_host.trim().to_string();
        if normalized.obs_host.is_empty() {
            normalized.obs_host = default_obs_host();
        }
        if normalized.obs_port == 0 {
            normalized.obs_port = default_obs_port();
        }
        normalized.obs_cooldown_secs = normalized.obs_cooldown_secs.clamp(5, 300);
        normalized.act_tracker_hud_mode = normalize_hud_mode(&normalized.act_tracker_hud_mode);
        normalized.wealth_hud_mode = normalize_hud_mode(&normalized.wealth_hud_mode);
        normalized.trade_whispers_hud_mode =
            normalize_hud_mode(&normalized.trade_whispers_hud_mode);
        normalized.game_language =
            crate::clipboard::normalize_game_language_setting(&normalized.game_language);
        normalized.dnd_message = normalized
            .dnd_message
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
            .collect::<String>()
            .trim()
            .chars()
            .take(180)
            .collect();
        normalized.custom_whisper_regexes = normalized
            .custom_whisper_regexes
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .take(20)
            .collect();

        let hotkeys_json = serde_json::to_string(&normalized.hotkeys)?;
        let custom_regexes_json = serde_json::to_string(&normalized.custom_whisper_regexes)?;
        let now = unix_timestamp();

        let entries: [(&str, String); 26] = [
            ("client_txt_path", normalized.client_txt_path.clone()),
            ("league", normalized.league.clone()),
            ("hotkeys", hotkeys_json),
            ("hud_opacity", normalized.hud_opacity.to_string()),
            ("hud_enabled", normalized.hud_enabled.to_string()),
            ("hud_dev_preview", normalized.hud_dev_preview.to_string()),
            (
                "auto_copy_on_price_check",
                normalized.auto_copy_on_price_check.to_string(),
            ),
            (
                "price_check_auto_select",
                normalized.price_check_auto_select.to_string(),
            ),
            (
                "price_check_broad_percent",
                normalized.price_check_broad_percent.to_string(),
            ),
            (
                "whisper_sound_enabled",
                normalized.whisper_sound_enabled.to_string(),
            ),
            ("custom_whisper_regexes", custom_regexes_json),
            (
                "active_campaign_route_id",
                normalized.active_campaign_route_id.clone(),
            ),
            (
                "campaign_auto_advance",
                normalized.campaign_auto_advance.to_string(),
            ),
            ("obs_enabled", normalized.obs_enabled.to_string()),
            ("obs_host", normalized.obs_host.clone()),
            ("obs_port", normalized.obs_port.to_string()),
            ("obs_cooldown_secs", normalized.obs_cooldown_secs.to_string()),
            (
                "act_tracker_hud_mode",
                normalized.act_tracker_hud_mode.clone(),
            ),
            ("wealth_hud_mode", normalized.wealth_hud_mode.clone()),
            (
                "trade_whispers_hud_mode",
                normalized.trade_whispers_hud_mode.clone(),
            ),
            (
                "stash_auto_detect_in_towns",
                normalized.stash_auto_detect_in_towns.to_string(),
            ),
            (
                "chat_macros_enabled",
                normalized.chat_macros_enabled.to_string(),
            ),
            ("dnd_message", normalized.dnd_message.clone()),
            (
                "minimize_to_tray_on_close",
                normalized.minimize_to_tray_on_close.to_string(),
            ),
            ("game_language", normalized.game_language.clone()),
            ("developer_mode", normalized.developer_mode.to_string()),
        ];

        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        // Only the library transaction owns this marker. An older Settings draft
        // must not be able to enable or reset comparisons.
        normalized.upgrade_comparison_enabled = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM app_settings WHERE key='build_comparison_enabled' AND value='1')",
            [], |row| row.get::<_, bool>(0)
        )?.then_some(true);
        for (key, value) in entries {
            tx.execute(
                "INSERT INTO app_settings (key, value, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, value, now],
            )?;
        }
        tx.commit()?;
        drop(conn);

        *cache = Some(normalized.clone());

        Ok(normalized)
    }

    pub fn get_hud_layouts(&self) -> AppResult<Vec<HudWidgetLayout>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT widget_id, x, y, width, height, visible, collapsed
             FROM hud_layouts
             ORDER BY widget_id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(HudWidgetLayout {
                widget_id: row.get(0)?,
                x: row.get(1)?,
                y: row.get(2)?,
                width: row.get(3)?,
                height: row.get(4)?,
                visible: row.get::<_, i64>(5)? != 0,
                collapsed: row.get::<_, i64>(6)? != 0,
            })
        })?;

        let mut result = Vec::new();
        for row in rows {
            result.push(row?);
        }
        Ok(result)
    }

    pub fn save_hud_layout(&self, layout: &HudWidgetLayout) -> AppResult<HudWidgetLayout> {
        let now = unix_timestamp();
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO hud_layouts (widget_id, x, y, width, height, visible, collapsed, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(widget_id) DO UPDATE SET
               x = excluded.x,
               y = excluded.y,
               width = excluded.width,
               height = excluded.height,
               visible = excluded.visible,
               collapsed = excluded.collapsed,
               updated_at = excluded.updated_at",
            params![
                layout.widget_id,
                layout.x,
                layout.y,
                layout.width,
                layout.height,
                i64::from(layout.visible),
                i64::from(layout.collapsed),
                now,
            ],
        )?;
        Ok(layout.clone())
    }

    pub fn reset_hud_layouts(&self) -> AppResult<Vec<HudWidgetLayout>> {
        let defaults = default_hud_layouts();
        let now = unix_timestamp();
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM hud_layouts", [])?;
        for layout in &defaults {
            tx.execute(
                "INSERT INTO hud_layouts (widget_id, x, y, width, height, visible, collapsed, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    layout.widget_id,
                    layout.x,
                    layout.y,
                    layout.width,
                    layout.height,
                    i64::from(layout.visible),
                    i64::from(layout.collapsed),
                    now,
                ],
            )?;
        }
        tx.commit()?;
        drop(conn);
        self.get_hud_layouts()
    }

    pub fn get_economy_snapshot(
        &self,
        league: &str,
        category: &str,
    ) -> AppResult<Option<CachedEconomySnapshot>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT league, category, fetched_at, primary_currency, secondary_currency,
                    divine_to_exalt, divine_to_chaos, divine_to_annul, payload_json
             FROM economy_snapshots
             WHERE league = ?1 AND category = ?2",
        )?;
        let mut rows = stmt.query(params![league, category])?;
        if let Some(row) = rows.next()? {
            Ok(Some(CachedEconomySnapshot {
                league: row.get(0)?,
                category: row.get(1)?,
                fetched_at: row.get(2)?,
                primary_currency: row.get(3)?,
                secondary_currency: row.get(4)?,
                divine_to_exalt: row.get(5)?,
                divine_to_chaos: row.get(6)?,
                divine_to_annul: row.get(7)?,
                payload_json: row.get(8)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_economy_snapshot(&self, snapshot: &CachedEconomySnapshot) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO economy_snapshots (
                league, category, fetched_at, primary_currency, secondary_currency,
                divine_to_exalt, divine_to_chaos, divine_to_annul, payload_json
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(league, category) DO UPDATE SET
                fetched_at = excluded.fetched_at,
                primary_currency = excluded.primary_currency,
                secondary_currency = excluded.secondary_currency,
                divine_to_exalt = excluded.divine_to_exalt,
                divine_to_chaos = excluded.divine_to_chaos,
                divine_to_annul = excluded.divine_to_annul,
                payload_json = excluded.payload_json",
            params![
                snapshot.league,
                snapshot.category,
                snapshot.fetched_at,
                snapshot.primary_currency,
                snapshot.secondary_currency,
                snapshot.divine_to_exalt,
                snapshot.divine_to_chaos,
                snapshot.divine_to_annul,
                snapshot.payload_json,
            ],
        )?;
        Ok(())
    }

    pub fn list_economy_snapshots_for_league(
        &self,
        league: &str,
    ) -> AppResult<Vec<CachedEconomySnapshot>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT league, category, fetched_at, primary_currency, secondary_currency,
                    divine_to_exalt, divine_to_chaos, divine_to_annul, payload_json
             FROM economy_snapshots
             WHERE league = ?1
             ORDER BY category ASC",
        )?;
        let rows = stmt.query_map(params![league], |row| {
            Ok(CachedEconomySnapshot {
                league: row.get(0)?,
                category: row.get(1)?,
                fetched_at: row.get(2)?,
                primary_currency: row.get(3)?,
                secondary_currency: row.get(4)?,
                divine_to_exalt: row.get(5)?,
                divine_to_chaos: row.get(6)?,
                divine_to_annul: row.get(7)?,
                payload_json: row.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_economy_favorites(&self) -> AppResult<Vec<EconomyFavoriteRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT item_id, category, item_name, icon_url, created_at
             FROM economy_favorites
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(EconomyFavoriteRecord {
                item_id: row.get(0)?,
                category: row.get(1)?,
                item_name: row.get(2)?,
                icon_url: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Toggles a favorite in SQLite. Returns `true` if now favorited, `false` if removed.
    pub fn toggle_economy_favorite(
        &self,
        item_id: &str,
        category: &str,
        item_name: &str,
        icon_url: &str,
    ) -> AppResult<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let existing: i64 = conn.query_row(
            "SELECT COUNT(*) FROM economy_favorites WHERE item_id = ?1 AND category = ?2",
            params![item_id, category],
            |row| row.get(0),
        )?;
        if existing > 0 {
            conn.execute(
                "DELETE FROM economy_favorites WHERE item_id = ?1 AND category = ?2",
                params![item_id, category],
            )?;
            Ok(false)
        } else {
            let now = unix_timestamp();
            conn.execute(
                "INSERT INTO economy_favorites (item_id, category, item_name, icon_url, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![item_id, category, item_name, icon_url, now],
            )?;
            Ok(true)
        }
    }

    pub fn upsert_static_trade_icons(&self, icons: &[StaticTradeIcon]) -> AppResult<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        for icon in icons {
            tx.execute(
                "INSERT INTO static_trade_icons (id, category, label, image_path, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                   category = excluded.category,
                   label = excluded.label,
                   image_path = excluded.image_path,
                   updated_at = excluded.updated_at",
                params![
                    icon.id,
                    icon.category,
                    icon.label,
                    icon.image_path,
                    icon.updated_at,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_static_trade_icons(&self) -> AppResult<Vec<StaticTradeIcon>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, category, label, image_path, updated_at
             FROM static_trade_icons
             ORDER BY category ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StaticTradeIcon {
                id: row.get(0)?,
                category: row.get(1)?,
                label: row.get(2)?,
                image_path: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn checkpoint_wal(&self) {
        if let Ok(conn) = self.conn.lock() {
            if let Err(err) = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
                tracing::warn!("SQLite WAL checkpoint failed: {err}");
            }
        }
    }

    pub fn get_static_trade_icons_last_updated(&self) -> AppResult<Option<i64>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let ts: Option<i64> =
            conn.query_row("SELECT MAX(updated_at) FROM static_trade_icons", [], |row| {
                row.get(0)
            })?;
        Ok(ts)
    }

    #[doc(hidden)]
    pub fn schema_version(&self) -> AppResult<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let version: i64 = conn.query_row(
            "SELECT MAX(version) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version)
    }

    #[doc(hidden)]
    pub fn get_raw_app_setting(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare("SELECT value FROM app_settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    #[doc(hidden)]
    pub fn set_raw_app_setting(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let now = unix_timestamp();
        conn.execute(
            "INSERT INTO app_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_idempotent() {
        let mut conn = Connection::open_in_memory().expect("in-memory sqlite");
        let v1 = migrations::run_migrations(&mut conn).expect("first migration");
        let v2 = migrations::run_migrations(&mut conn).expect("second migration");
        assert_eq!(v1, 11);
        assert_eq!(v2, 11);
    }

    #[test]
    fn settings_roundtrip_and_opacity_clamping() {
        let db = Database::open_in_memory().expect("open db");
        let initial = db.get_settings().expect("default settings");
        assert_eq!(initial, AppSettings::default());

        let updated = AppSettings {
            client_txt_path: r"C:\Games\Path of Exile 2\logs\Client.txt".to_string(),
            league: "Standard".to_string(),
            hotkeys: HotkeyConfig {
                toggle_main: "Alt+Space".to_string(),
                toggle_hud_edit: "F9".to_string(),
                price_check: "Ctrl+Shift+D".to_string(),
                purchase_capture: "Ctrl+Shift+B".to_string(),
                stash_clipboard_scan: "Ctrl+Shift+C".to_string(),
                toggle_stash_overlay: "Ctrl+Shift+V".to_string(),
                ..HotkeyConfig::default()
            },
            hud_opacity: 10, // should clamp to 30
            hud_enabled: false,
            hud_dev_preview: true,
            auto_copy_on_price_check: false,
            price_check_auto_select: false,
            price_check_broad_percent: 80, // should clamp to 50
            whisper_sound_enabled: true,
            custom_whisper_regexes: vec![r"WTB (?P<item>.+) for (?P<price>\d+) (?P<currency>\w+)".to_string()],
            active_campaign_route_id: "builtin:speedrun".to_string(),
            campaign_auto_advance: false,
            obs_enabled: true,
            obs_host: "127.0.0.1".to_string(),
            obs_port: 4455,
            obs_cooldown_secs: 2, // should clamp to 5
            trade_whispers_hud_mode: "always".to_string(),
            ..AppSettings::default()
        };

        let saved = db.save_settings(&updated).expect("save settings");
        assert_eq!(saved.hud_opacity, 30);
        assert_eq!(saved.price_check_broad_percent, 50);
        assert_eq!(saved.obs_cooldown_secs, 5);
        assert_eq!(saved.trade_whispers_hud_mode, "always");

        let loaded = db.get_settings().expect("reload settings");
        assert_eq!(loaded, saved);
    }

    #[test]
    fn hud_layout_seed_save_and_reset() {
        let db = Database::open_in_memory().expect("open db");
        let layouts = db.get_hud_layouts().expect("seeded layouts");
        assert_eq!(layouts.len(), 3);

        let custom = HudWidgetLayout {
            widget_id: "act_tracker".to_string(),
            x: 412.5,
            y: 288.0,
            width: Some(320.0),
            height: Some(180.0),
            visible: false,
            collapsed: true,
        };
        db.save_hud_layout(&custom).expect("save custom layout");

        let custom_trade = HudWidgetLayout {
            widget_id: "trade_whispers".to_string(),
            x: 840.0,
            y: 120.0,
            width: Some(320.0),
            height: None,
            visible: false,
            collapsed: false,
        };
        db.save_hud_layout(&custom_trade)
            .expect("save custom trade_whispers layout");

        let reloaded = db.get_hud_layouts().expect("reload layouts");
        let act = reloaded
            .iter()
            .find(|w| w.widget_id == "act_tracker")
            .expect("act_tracker exists");
        assert_eq!(act, &custom);
        let trade = reloaded
            .iter()
            .find(|w| w.widget_id == "trade_whispers")
            .expect("trade_whispers exists");
        assert_eq!(trade, &custom_trade);

        let reset = db.reset_hud_layouts().expect("reset layouts");
        let act_reset = reset
            .iter()
            .find(|w| w.widget_id == "act_tracker")
            .expect("act_tracker after reset");
        assert_eq!(act_reset.x, 68.0);
        assert!(act_reset.visible);
        assert!(!act_reset.collapsed);
        let trade_reset = reset
            .iter()
            .find(|w| w.widget_id == "trade_whispers")
            .expect("trade_whispers after reset");
        assert_eq!(trade_reset.x, 928.0);
        assert!(trade_reset.visible);
        assert!(!trade_reset.collapsed);
    }

    #[test]
    fn economy_snapshots_and_favorites_roundtrip() {
        let db = Database::open_in_memory().expect("open db");
        let snap = CachedEconomySnapshot {
            league: "Forbidden Rites".to_string(),
            category: "Currency".to_string(),
            fetched_at: 1_733_500_000,
            primary_currency: "divine".to_string(),
            secondary_currency: "chaos".to_string(),
            divine_to_exalt: Some(391.5),
            divine_to_chaos: Some(12.44),
            divine_to_annul: Some(1.88),
            payload_json: r#"{"lines":[]}"#.to_string(),
        };
        db.upsert_economy_snapshot(&snap).expect("upsert snapshot");

        let loaded = db
            .get_economy_snapshot("Forbidden Rites", "Currency")
            .expect("get snapshot")
            .expect("snapshot exists");
        assert_eq!(loaded, snap);

        let all = db
            .list_economy_snapshots_for_league("Forbidden Rites")
            .expect("list snapshots");
        assert_eq!(all.len(), 1);

        let added = db
            .toggle_economy_favorite(
                "mirror",
                "currency",
                "Mirror of Kalandra",
                "https://web.poecdn.com/gen/image/mirror.png",
            )
            .expect("add fav");
        assert!(added);
        assert_eq!(db.list_economy_favorites().expect("list favs").len(), 1);

        let removed = db
            .toggle_economy_favorite(
                "mirror",
                "currency",
                "Mirror of Kalandra",
                "https://web.poecdn.com/gen/image/mirror.png",
            )
            .expect("remove fav");
        assert!(!removed);
        assert!(db.list_economy_favorites().expect("list favs").is_empty());
    }
}
