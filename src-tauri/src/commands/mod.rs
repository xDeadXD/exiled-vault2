pub mod build_advisor;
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

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::assets::{AssetCacheService, AssetCacheStats, PrefetchReport};
use crate::db::{
    AppSettings, Database, EconomyFavoriteRecord, HudWidgetLayout, StaticTradeIcon,
};
use crate::economy::types::{
    EconomyCategoryResponse, GlobalItemSearchResponse, HomeMarketWatchResponse, LeagueInfo,
};
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::hotkeys::{
    close_price_check_in_hud, open_price_check_in_hud, register_hotkeys,
    set_hud_edit_mode_internal, sync_runtime_hotkeys,
};
use crate::net::rate_limiter::GggRateLimiter;
use crate::state::{
    emit_overlay_status, sync_hud_interactivity, HudInteractiveRect, OverlayRuntimeState,
    OverlayStatus, PriceCheckAnchorPayload,
};
use crate::win32::focus_game_window;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathValidationResult {
    pub path: String,
    pub exists: bool,
    pub is_file: bool,
}

#[tauri::command]
pub fn window_minimize(app: AppHandle) -> AppResult<()> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| AppError::Window("Main window not found".to_string()))?;
    win.minimize().map_err(|e| AppError::Window(e.to_string()))
}

#[tauri::command]
pub fn window_toggle_maximize(app: AppHandle) -> AppResult<bool> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| AppError::Window("Main window not found".to_string()))?;
    let maximized = win
        .is_maximized()
        .map_err(|e| AppError::Window(e.to_string()))?;
    if maximized {
        win.unmaximize()
            .map_err(|e| AppError::Window(e.to_string()))?;
        Ok(false)
    } else {
        win.maximize().map_err(|e| AppError::Window(e.to_string()))?;
        Ok(true)
    }
}

#[tauri::command]
pub fn window_close(app: AppHandle, db: State<'_, Database>) -> AppResult<()> {
    let minimize_to_tray = db
        .get_settings()
        .map(|s| s.minimize_to_tray_on_close)
        .unwrap_or(true);
    if minimize_to_tray {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.hide();
        }
        Ok(())
    } else {
        crate::quit_app_cleanly(&app);
        Ok(())
    }
}

#[tauri::command]
pub fn get_settings(db: State<'_, Database>) -> AppResult<AppSettings> {
    db.get_settings()
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    db: State<'_, Database>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    let previous = db.get_settings()?;
    let saved = db.save_settings(&settings)?;

    if previous.hotkeys != saved.hotkeys {
        register_hotkeys(&app, &saved.hotkeys)?;
    } else if previous.chat_macros_enabled != saved.chat_macros_enabled {
        sync_runtime_hotkeys(&app);
    }

    if previous.league != saved.league && !saved.league.trim().is_empty() {
        if let Some(trade) = app.try_state::<crate::trade::TradeService>() {
            trade.spawn_league_unique_icon_warm(app.clone(), saved.league.clone(), None, None);
        }
    }

    let league_changed = previous.league != saved.league;
    let log_path_changed = previous.client_txt_path.trim() != saved.client_txt_path.trim();
    if league_changed || log_path_changed {
        if let Some(mapping) = app.try_state::<crate::mapping::MappingService>() {
            mapping.on_league_or_log_path_changed(&db, &saved.league, log_path_changed);
            if let Ok(dash) = mapping.get_dashboard(&db, &saved.league, None) {
                let _ = app.emit("mapping-state-updated", &dash);
            }
        }
    }

    let _ = app.emit("settings-updated", &saved);
    Ok(saved)
}

#[tauri::command]
pub fn get_hud_layouts(db: State<'_, Database>) -> AppResult<Vec<HudWidgetLayout>> {
    db.get_hud_layouts()
}

#[tauri::command]
pub fn save_hud_layout(
    app: AppHandle,
    db: State<'_, Database>,
    layout: HudWidgetLayout,
) -> AppResult<HudWidgetLayout> {
    let saved = db.save_hud_layout(&layout)?;
    let all = db.get_hud_layouts()?;
    let _ = app.emit("hud-layouts-updated", &all);
    Ok(saved)
}

#[tauri::command]
pub fn reset_hud_layouts(
    app: AppHandle,
    db: State<'_, Database>,
) -> AppResult<Vec<HudWidgetLayout>> {
    let all = db.reset_hud_layouts()?;
    let _ = app.emit("hud-layouts-updated", &all);
    Ok(all)
}

#[tauri::command]
pub fn set_hud_edit_mode(app: AppHandle, enabled: bool) -> AppResult<bool> {
    set_hud_edit_mode_internal(&app, enabled)
}

#[tauri::command]
pub fn hud_set_interactive_rects(
    state: State<'_, OverlayRuntimeState>,
    rects: Vec<HudInteractiveRect>,
) -> AppResult<()> {
    let mut guard = state
        .hud_interactive_rects
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;
    *guard = rects;
    Ok(())
}

#[tauri::command]
pub fn hud_set_pointer_dragging(
    app: AppHandle,
    state: State<'_, OverlayRuntimeState>,
    dragging: bool,
) -> AppResult<()> {
    state
        .hud_pointer_dragging
        .store(dragging, std::sync::atomic::Ordering::SeqCst);
    let _ = sync_hud_interactivity(&app);
    Ok(())
}

#[tauri::command]
pub fn hud_refocus_game(state: State<'_, OverlayRuntimeState>) -> AppResult<bool> {
    let can_focus = state
        .game_window
        .lock()
        .map(|gw| gw.detected && !gw.minimized)
        .unwrap_or(false);
    if can_focus {
        Ok(focus_game_window())
    } else {
        Ok(false)
    }
}

#[tauri::command]
pub fn open_price_check_drawer(app: AppHandle) -> AppResult<PriceCheckAnchorPayload> {
    open_price_check_in_hud(&app)
}

#[tauri::command]
pub fn close_price_check_drawer(app: AppHandle, refocus_game: Option<bool>) -> AppResult<()> {
    close_price_check_in_hud(&app, refocus_game.unwrap_or(true))
}

/// Triggered safely by focused WebView `Escape` keydown handlers:
/// exits HUD edit mode, closes Price Check drawer, restores HUD click-through,
/// hides the main overlay window if PoE 2 is running, and returns focus to PoE 2.
#[tauri::command]
pub fn dismiss_overlay_to_game(
    app: AppHandle,
    state: State<'_, OverlayRuntimeState>,
    source_window: String,
) -> AppResult<()> {
    let was_hud_interactive = {
        let mut edit = state
            .hud_edit_mode
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut pc = state
            .price_check_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut cal = state
            .stash_calibration_mode
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut buy = state
            .purchase_capture_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let changed = *edit || *pc || *cal || *buy;
        *edit = false;
        *pc = false;
        *cal = false;
        *buy = false;
        if let Ok(mut draft) = state.calibration_draft.lock() {
            *draft = None;
        }
        changed
    };

    let was_dragging = state
        .hud_pointer_dragging
        .swap(false, std::sync::atomic::Ordering::SeqCst);
    state
        .hud_cursor_over_widget
        .store(false, std::sync::atomic::Ordering::SeqCst);

    if was_hud_interactive || was_dragging {
        if let Some(trade) = app.try_state::<crate::trade::TradeService>() {
            trade.cancel_active_search();
        }
        sync_hud_interactivity(&app)?;
        let _ = app.emit("hud-edit-mode-changed", false);
        let _ = app.emit("price-check-closed", ());
        let _ = app.emit("purchase-capture-closed", ());
        if let (Some(db), Some(stash)) = (
            app.try_state::<Database>(),
            app.try_state::<crate::stash::StashService>(),
        ) {
            if let Ok(settings) = db.get_settings() {
                let _ = stash.emit_overlay_payload(&app, &db, &settings.league);
            }
        }
    }

    let game_detected = state
        .game_window
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?
        .detected;

    if source_window == "main" && game_detected {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.hide();
        }
    }

    emit_overlay_status(&app)?;
    if game_detected {
        let _ = focus_game_window();
    }
    Ok(())
}

#[tauri::command]
pub fn get_overlay_status(state: State<'_, OverlayRuntimeState>) -> AppResult<OverlayStatus> {
    state.snapshot()
}

#[tauri::command]
pub fn validate_file_path(path: String) -> PathValidationResult {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return PathValidationResult {
            path: String::new(),
            exists: false,
            is_file: false,
        };
    }
    let p = PathBuf::from(trimmed);
    PathValidationResult {
        path: trimmed.to_string(),
        exists: p.exists(),
        is_file: p.is_file(),
    }
}

#[tauri::command]
pub fn detect_client_txt_path() -> Option<String> {
    crate::client_log::detect::detect_client_txt_path()
}

// ---------------------------------------------------------------------------
// Slice 2A: Live poe.ninja PoE 2 Economy & Local Asset Cache Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn economy_get_leagues(
    economy: State<'_, EconomyService>,
    ggg_limiter: State<'_, GggRateLimiter>,
    force_refresh: Option<bool>,
) -> AppResult<Vec<LeagueInfo>> {
    economy
        .get_leagues(&ggg_limiter, force_refresh.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn economy_get_category(
    db: State<'_, Database>,
    economy: State<'_, EconomyService>,
    league: String,
    category: String,
    force_refresh: Option<bool>,
) -> AppResult<EconomyCategoryResponse> {
    economy
        .get_category(&db, &league, &category, force_refresh.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn economy_get_home_watch(
    db: State<'_, Database>,
    economy: State<'_, EconomyService>,
    league: String,
    force_refresh: Option<bool>,
) -> AppResult<HomeMarketWatchResponse> {
    economy
        .get_home_market_watch(&db, &league, force_refresh.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn economy_search_all(
    app: AppHandle,
    db: State<'_, Database>,
    economy: State<'_, EconomyService>,
    league: String,
    query: String,
    limit: Option<usize>,
) -> AppResult<GlobalItemSearchResponse> {
    let resp = economy.search_all_cached(&db, &league, &query, limit.unwrap_or(30))?;
    if resp.warming_in_background {
        economy.maybe_spawn_background_warm_all(app, league).await;
    }
    Ok(resp)
}

#[tauri::command]
pub fn economy_list_favorites(db: State<'_, Database>) -> AppResult<Vec<EconomyFavoriteRecord>> {
    db.list_economy_favorites()
}

#[tauri::command]
pub fn economy_toggle_favorite(
    db: State<'_, Database>,
    item_id: String,
    category: String,
    item_name: String,
    icon_url: String,
) -> AppResult<bool> {
    db.toggle_economy_favorite(&item_id, &category, &item_name, &icon_url)
}

#[tauri::command]
pub async fn assets_sync_static_icons(
    db: State<'_, Database>,
    assets: State<'_, AssetCacheService>,
    ggg_limiter: State<'_, GggRateLimiter>,
    force: Option<bool>,
) -> AppResult<Vec<StaticTradeIcon>> {
    assets
        .sync_static_trade_icons(&db, &ggg_limiter, force.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn assets_prefetch(
    assets: State<'_, AssetCacheService>,
    urls: Vec<String>,
) -> AppResult<PrefetchReport> {
    Ok(assets.prefetch_urls(urls).await)
}

#[tauri::command]
pub fn assets_get_cache_stats(assets: State<'_, AssetCacheService>) -> AppResult<AssetCacheStats> {
    assets.stats()
}

#[tauri::command]
pub fn assets_clear_cache(assets: State<'_, AssetCacheService>) -> AppResult<()> {
    assets.clear()
}

// ---------------------------------------------------------------------------
// Built-In GitHub Auto-Updater & Overlay Screenshot Mode Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn updater_check_for_updates(
    updater: State<'_, crate::updater::UpdaterService>,
) -> AppResult<crate::updater::UpdateCheckResult> {
    crate::updater::check_for_updates(Some(&updater)).await
}

#[tauri::command]
pub async fn updater_download_and_install(
    app: AppHandle,
    updater: State<'_, crate::updater::UpdaterService>,
) -> AppResult<()> {
    crate::updater::download_and_launch_verified_update(&app, &updater).await
}

#[tauri::command]
pub fn updater_open_release_url(url: String) -> AppResult<()> {
    crate::updater::open_github_release_url(&url)
}

#[tauri::command]
pub fn overlay_get_screenshot_mode() -> bool {
    crate::win32::is_overlay_screenshot_mode()
}

#[tauri::command]
pub fn overlay_set_screenshot_mode(app: AppHandle, enabled: bool) -> bool {
    crate::win32::set_overlay_screenshot_mode(&app, enabled)
}
