#[doc(hidden)]
pub mod assets;
pub mod build_advisor;
#[doc(hidden)]
pub mod auth;
#[doc(hidden)]
pub mod campaign;
mod cheatsheets;
#[doc(hidden)]
pub mod client_log;
#[doc(hidden)]
pub mod clipboard;
mod commands;
#[doc(hidden)]
pub mod db;
#[doc(hidden)]
pub mod economy;
#[doc(hidden)]
pub mod error;
#[doc(hidden)]
pub mod hotkeys;
#[doc(hidden)]
pub mod mapping;
mod merchant;
#[doc(hidden)]
pub mod net;
mod obs;
#[doc(hidden)]
pub mod stash;
mod state;
#[doc(hidden)]
pub mod trade;
#[doc(hidden)]
pub mod trade_companion;
mod updater;
#[doc(hidden)]
pub mod waystone;
#[doc(hidden)]
pub mod win32;

use std::sync::atomic::Ordering;

use tauri::http::Response;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tracing::{error, info, warn};

use crate::assets::{extract_proxy_url_param, AssetCacheService};
use crate::auth::AuthService;
use crate::campaign::{ensure_routes_dir, CampaignService};
use crate::cheatsheets::CheatSheetsService;
use crate::client_log::ClientLogService;
use crate::db::Database;
use crate::economy::EconomyService;
use crate::error::AppError;
use crate::hotkeys::{register_hotkeys, unregister_foreground_chat_hotkeys};
use crate::mapping::MappingService;
use crate::merchant::MerchantService;
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::obs::ObsService;
use crate::stash::tab_detector::spawn_stash_tab_detector;
use crate::stash::{spawn_stash_zone_subscriber, StashService};
use crate::state::{sync_hud_interactivity, OverlayRuntimeState};
use crate::trade::live_search::LiveSearchManager;
use crate::trade::TradeService;
use crate::trade_companion::TradeCompanionService;
use crate::updater::UpdaterService;
use crate::waystone::WaystoneService;
use crate::win32::{
    apply_main_window_big_icon, exclude_window_from_capture, set_process_app_user_model_id,
    spawn_game_window_tracker,
};

/// Performs full graceful shutdown: marks `is_quitting`, unregisters dynamic foreground hotkeys,
/// stops live searches & watchers, checkpoints SQLite WAL, and exits the process cleanly.
pub fn quit_app_cleanly(app: &AppHandle) {
    if let Some(st) = app.try_state::<OverlayRuntimeState>() {
        st.is_quitting.store(true, Ordering::SeqCst);
    }
    unregister_foreground_chat_hotkeys(app);
    if let Some(live) = app.try_state::<LiveSearchManager>() {
        live.abort_all_blocking();
    }
    if let Some(clog) = app.try_state::<ClientLogService>() {
        clog.shutdown();
    }
    if let Some(obs) = app.try_state::<ObsService>() {
        obs.shutdown();
    }
    if let Some(db) = app.try_state::<Database>() {
        db.checkpoint_wal();
    }
    app.exit(0);
}

fn show_and_focus_main_window(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}

fn reopen_hud_widget_from_tray(app_handle: &AppHandle, widget_id: &str) {
    if let Some(db) = app_handle.try_state::<Database>() {
        if let Ok(mut settings) = db.get_settings() {
            let mut settings_changed = false;
            if !settings.hud_enabled {
                settings.hud_enabled = true;
                settings_changed = true;
            }
            if widget_id == "act_tracker" && settings.act_tracker_hud_mode == "hidden" {
                settings.act_tracker_hud_mode = "auto".to_string();
                settings_changed = true;
            }
            if widget_id == "session_profit" && settings.wealth_hud_mode == "hidden" {
                settings.wealth_hud_mode = "auto".to_string();
                settings_changed = true;
            }
            if widget_id == "trade_whispers" && settings.trade_whispers_hud_mode == "hidden" {
                settings.trade_whispers_hud_mode = "auto".to_string();
                settings_changed = true;
            }
            if settings_changed {
                if let Ok(saved) = db.save_settings(&settings) {
                    let _ = app_handle.emit("settings-updated", &saved);
                }
            }
        }
        if let Ok(layouts) = db.get_hud_layouts() {
            if let Some(mut target) = layouts.into_iter().find(|w| w.widget_id == widget_id) {
                target.visible = true;
                target.collapsed = false;
                if db.save_hud_layout(&target).is_ok() {
                    if let Ok(all) = db.get_hud_layouts() {
                        let _ = app_handle.emit("hud-layouts-updated", &all);
                    }
                }
            }
        }
    }
}

fn setup_system_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let open_item = MenuItemBuilder::with_id("tray_open", "Open ExileVault II").build(app)?;
    let toggle_hud_item =
        MenuItemBuilder::with_id("tray_toggle_hud", "Toggle HUD Overlay").build(app)?;
    let show_act_hud_item =
        MenuItemBuilder::with_id("tray_show_act_hud", "Show Act Tracker HUD").build(app)?;
    let show_wealth_hud_item =
        MenuItemBuilder::with_id("tray_show_wealth_hud", "Show Currency/h HUD").build(app)?;
    let show_trade_hud_item =
        MenuItemBuilder::with_id("tray_show_trade_hud", "Show Trade Whispers HUD").build(app)?;
    let settings_item = MenuItemBuilder::with_id("tray_settings", "Settings").build(app)?;
    let quit_item = MenuItemBuilder::with_id("tray_quit", "Quit ExileVault II").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&open_item)
        .item(&toggle_hud_item)
        .item(&show_act_hud_item)
        .item(&show_wealth_hud_item)
        .item(&show_trade_hud_item)
        .item(&settings_item)
        .separator()
        .item(&quit_item)
        .build()?;

    let mut builder = TrayIconBuilder::with_id("exilevault-tray")
        .tooltip("ExileVault II")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            "tray_open" => {
                show_and_focus_main_window(app_handle);
            }
            "tray_toggle_hud" => {
                if let Some(db) = app_handle.try_state::<Database>() {
                    if let Ok(mut settings) = db.get_settings() {
                        settings.hud_enabled = !settings.hud_enabled;
                        if let Ok(saved) = db.save_settings(&settings) {
                            let _ = app_handle.emit("settings-updated", &saved);
                            if !saved.hud_enabled {
                                if let Some(hud) = app_handle.get_webview_window("hud") {
                                    let _ = hud.hide();
                                }
                            }
                        }
                    }
                }
            }
            "tray_show_act_hud" => {
                reopen_hud_widget_from_tray(app_handle, "act_tracker");
            }
            "tray_show_wealth_hud" => {
                reopen_hud_widget_from_tray(app_handle, "session_profit");
            }
            "tray_show_trade_hud" => {
                reopen_hud_widget_from_tray(app_handle, "trade_whispers");
            }
            "tray_settings" => {
                show_and_focus_main_window(app_handle);
                let _ = app_handle.emit("navigate-route", "settings");
            }
            "tray_quit" => {
                quit_app_cleanly(app_handle);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                show_and_focus_main_window(tray.app_handle());
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _tray = builder.build(app)?;
    Ok(())
}

fn build_error_response(status: u16, msg: String) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(msg.into_bytes())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "exile_vault_2=info".into()),
        )
        .init();

    let context = tauri::generate_context!();

    #[cfg(windows)]
    if matches!(
        tauri::utils::platform::bundle_type(),
        Some(tauri::utils::config::BundleType::Nsis | tauri::utils::config::BundleType::Msi)
    ) {
        let app_id = context.config().identifier.as_str();
        if let Err(err) = set_process_app_user_model_id(app_id) {
            warn!("Failed to set explicit Windows AppUserModelID '{app_id}': {err}");
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("evasset", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let uri = request.uri().to_string();

            tauri::async_runtime::spawn(async move {
                let raw_url = match extract_proxy_url_param(&uri) {
                    Ok(u) => u,
                    Err(err) => {
                        responder.respond(build_error_response(400, err.to_string()));
                        return;
                    }
                };

                let asset_svc = app.state::<AssetCacheService>();
                match asset_svc.get_or_fetch(&raw_url).await {
                    Ok(asset) => {
                        let cache_hdr = if asset.from_cache { "HIT" } else { "MISS" };
                        let resp = Response::builder()
                            .status(200)
                            .header("Content-Type", asset.content_type)
                            .header("Cache-Control", "public, max-age=31536000, immutable")
                            .header("X-ExileVault-Cache", cache_hdr)
                            .header("Access-Control-Allow-Origin", "*")
                            .header("X-Content-Type-Options", "nosniff")
                            .body(asset.bytes)
                            .unwrap_or_else(|_| build_error_response(500, "Response error".into()));
                        responder.respond(resp);
                    }
                    Err(AppError::AssetBlocked(reason)) => {
                        responder.respond(build_error_response(403, reason));
                    }
                    Err(err) => {
                        warn!("evasset proxy error for '{}': {}", raw_url, err);
                        responder.respond(build_error_response(404, err.to_string()));
                    }
                }
            });
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir().map_err(|e| {
                error!("Failed to resolve Tauri app_data_dir: {e}");
                e
            })?;
            let db_path = data_dir.join("exile_vault.db");
            let cache_dir = data_dir.join("assets_cache");

            let database = Database::open(&db_path).map_err(|e| {
                error!("Failed to initialize SQLite database at {:?}: {e}", db_path);
                e
            })?;
            let settings = database.get_settings().unwrap_or_default();
            let asset_cache = AssetCacheService::new(cache_dir).map_err(|e| {
                error!("Failed to initialize local asset cache: {e}");
                e
            })?;
            let asset_cache_path = asset_cache.cache_dir().to_path_buf();
            let economy_service = EconomyService::new().map_err(|e| {
                error!("Failed to initialize poe.ninja economy service: {e}");
                e
            })?;
            let ggg_http_client = GggHttpClient::new().map_err(|e| {
                error!("Failed to initialize GGG rate-limited HTTP client: {e}");
                e
            })?;
            let stash_service = StashService::new().map_err(|e| {
                error!("Failed to initialize Stash Tracker service: {e}");
                e
            })?;
            let routes_dir = ensure_routes_dir(&data_dir);
            let campaign_service = CampaignService::new(routes_dir).map_err(|e| {
                error!("Failed to initialize Campaign service: {e}");
                e
            })?;
            let user_data_dir = data_dir.join("data");
            let _ = std::fs::create_dir_all(&user_data_dir);
            let waystone_service = WaystoneService::new(user_data_dir.clone()).map_err(|e| {
                error!("Failed to initialize Waystone service: {e}");
                e
            })?;
            let cheatsheets_service = CheatSheetsService::new(user_data_dir).map_err(|e| {
                error!("Failed to initialize Cheat Sheets service: {e}");
                e
            })?;
            let obs_service = ObsService::default();
            let client_log_service = ClientLogService::default();

            let stash_log_rx = client_log_service.subscribe();
            let mapping_log_rx = client_log_service.subscribe();
            let campaign_log_rx = client_log_service.subscribe();
            let companion_log_rx = client_log_service.subscribe();

            let mapping_service = MappingService::default();
            mapping_service.hydrate_character_from_db(&database, &settings.league);
            crate::stash::layouts::load_cached_remote_layouts_from_db(&database);
            app.manage(database);
            app.manage(GggRateLimiter::default());
            app.manage(ggg_http_client);
            app.manage(AuthService::default());
            app.manage(MerchantService);
            app.manage(stash_service);
            app.manage(TradeService::default());
            app.manage(LiveSearchManager::default());
            app.manage(client_log_service);
            app.manage(mapping_service);
            app.manage(campaign_service);
            app.manage(TradeCompanionService);
            app.manage(waystone_service);
            app.manage(cheatsheets_service);
            app.manage(obs_service);
            app.manage(UpdaterService::default());
            app.manage(asset_cache);
            app.manage(economy_service);
            app.manage(OverlayRuntimeState::default());

            // Guarantee HUD overlay starts 100% click-through & excluded from desktop BitBlt capture
            if let Err(err) = sync_hud_interactivity(app.handle()) {
                warn!("Failed to set initial HUD click-through state: {err}");
            }
            let _ = exclude_window_from_capture(app.handle(), "hud");

            if let Err(err) = register_hotkeys(app.handle(), &settings.hotkeys) {
                warn!("Initial hotkey registration issue: {err}");
            }

            if let Err(err) = setup_system_tray(app) {
                warn!("System tray initialization warning: {err}");
            }

            if let Some(main_win) = app.get_webview_window("main") {
                if let Some(icon) = app.default_window_icon().cloned() {
                    if let Err(err) = main_win.set_icon(icon) {
                        warn!("Failed to apply main window small icon: {err}");
                    }
                } else {
                    warn!("Default window icon unavailable; main window small icon not applied");
                }
                if let Err(err) = apply_main_window_big_icon(&main_win) {
                    warn!("Failed to apply main window large taskbar icon: {err}");
                }
            }

            spawn_game_window_tracker(app.handle().clone());
            // Single unified Client.txt watcher feeding Stash, Mapping, Campaign & Trade Companion
            app.state::<ClientLogService>()
                .spawn_watcher(app.handle().clone());
            spawn_stash_zone_subscriber(app.handle().clone(), stash_log_rx);
            MappingService::spawn_subscriber(app.handle().clone(), mapping_log_rx);
            MappingService::spawn_session_ticker(app.handle().clone());
            CampaignService::spawn_subscriber(app.handle().clone(), campaign_log_rx);
            TradeCompanionService::spawn_subscriber(app.handle().clone(), companion_log_rx);
            app.state::<ObsService>()
                .attach_death_listener(app.handle().clone());
            spawn_stash_tab_detector(app.handle().clone());

            // Non-blocking background warm of PoE 2 trade2/data/stats, items & official 3-part nameplate textures
            let warm_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let db = warm_handle.state::<Database>();
                let trade = warm_handle.state::<TradeService>();
                let ggg_client = warm_handle.state::<GggHttpClient>();
                let limiter = warm_handle.state::<GggRateLimiter>();
                let asset_cache = warm_handle.state::<AssetCacheService>();
                let nameplate_urls: Vec<String> = crate::assets::POE2_NAMEPLATE_ASSET_URLS
                    .iter()
                    .map(|u| (*u).to_string())
                    .collect();
                let _ = asset_cache.prefetch_urls(nameplate_urls).await;
                if let Err(err) = trade
                    .ensure_static_data(&db, &ggg_client, &limiter, false)
                    .await
                {
                    warn!("Background trade2 static data warm skipped: {err}");
                }
                if let Ok(cur_settings) = db.get_settings() {
                    if !cur_settings.league.trim().is_empty() {
                        trade.spawn_league_unique_icon_warm(
                            warm_handle.clone(),
                            cur_settings.league,
                            None,
                            None,
                        );
                    }
                }
                match crate::stash::layouts::sync_remote_layouts_if_stale(&db).await {
                    Ok(true) => {
                        if let (Some(stash), Ok(cur_settings)) =
                            (warm_handle.try_state::<StashService>(), db.get_settings())
                        {
                            let _ = stash.emit_overlay_payload(&warm_handle, &db, &cur_settings.league);
                        }
                    }
                    Ok(false) => {}
                    Err(err) => {
                        warn!("Background remote stash_tab_layouts sync skipped: {err}");
                    }
                }
            });
            info!(
                "ExileVault II native core initialized (db={:?}, assets={:?})",
                db_path, asset_cache_path
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let app_handle = window.app_handle();
                    let is_quitting = app_handle
                        .try_state::<OverlayRuntimeState>()
                        .map(|st| st.is_quitting.load(Ordering::SeqCst))
                        .unwrap_or(false);
                    let minimize_to_tray = app_handle
                        .try_state::<Database>()
                        .and_then(|db| db.get_settings().ok())
                        .map(|s| s.minimize_to_tray_on_close)
                        .unwrap_or(true);
                    if !is_quitting {
                        api.prevent_close();
                        if minimize_to_tray {
                            let _ = window.hide();
                        } else {
                            // Never let "main" destroy itself while hidden "hud" keeps a zombie
                            // process alive (Alt+F4 / taskbar Close with tray disabled).
                            quit_app_cleanly(app_handle);
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::build_advisor::pob2_detect_local,
            commands::build_advisor::build_discover,
            commands::build_advisor::build_import_cancel,
            commands::build_advisor::build_import_preview,
            commands::build_advisor::build_list,
            commands::build_advisor::build_get,
            commands::build_advisor::build_change,
            commands::build_advisor::build_context,
            commands::build_advisor::build_compare_batch,
            commands::get_settings,
            commands::save_settings,
            commands::get_hud_layouts,
            commands::save_hud_layout,
            commands::reset_hud_layouts,
            commands::set_hud_edit_mode,
            commands::hud_set_interactive_rects,
            commands::hud_set_pointer_dragging,
            commands::hud_refocus_game,
            commands::open_price_check_drawer,
            commands::close_price_check_drawer,
            commands::dismiss_overlay_to_game,
            commands::get_overlay_status,
            commands::validate_file_path,
            commands::detect_client_txt_path,
            commands::economy_get_leagues,
            commands::economy_get_category,
            commands::economy_get_home_watch,
            commands::economy_search_all,
            commands::economy_list_favorites,
            commands::economy_toggle_favorite,
            commands::assets_sync_static_icons,
            commands::assets_prefetch,
            commands::assets_get_cache_stats,
            commands::assets_clear_cache,
            commands::auth_get_status,
            commands::auth_open_login_window,
            commands::auth_open_in_default_browser,
            commands::auth_connect_manual_session,
            commands::auth_capture_login_now,
            commands::auth_verify_session,
            commands::auth_update_account_name,
            commands::auth_disconnect,
            commands::merchant_get_budget,
            commands::merchant_sync_sales,
            commands::merchant_list_trades,
            commands::merchant_add_purchase,
            commands::merchant_update_trade,
            commands::merchant_delete_trade,
            commands::merchant_toggle_reviewed,
            commands::merchant_get_analytics,
            commands::merchant_export_csv,
            commands::clipboard_parse_current_item,
            commands::close_purchase_capture,
            commands::stash_get_setup,
            commands::stash_save_setup,
            commands::stash_sync_now,
            commands::stash_list_snapshots,
            commands::stash_get_snapshot_detail,
            commands::stash_delete_snapshot,
            commands::stash_set_session_baseline,
            commands::stash_get_session_delta,
            commands::stash_scan_clipboard_item,
            commands::stash_list_clipboard_items,
            commands::stash_delete_clipboard_item,
            commands::stash_get_overlay_payload,
            commands::stash_set_overlay_visible,
            commands::stash_set_calibration_mode,
            commands::stash_save_calibration,
            commands::stash_set_active_overlay_tab,
            commands::stash_cycle_overlay_tab,
            commands::stash_cycle_overlay_sub_tab,
            commands::stash_cycle_overlay_currency,
            commands::stash_set_overlay_display_options,
            commands::stash_save_layout_override,
            commands::stash_reset_layout_overrides,
            commands::stash_get_detector_diagnostics,
            commands::stash_capture_live_fingerprint,
            commands::stash_delete_live_fingerprint,
            commands::stash_set_calibration_draft,
            commands::stash_auto_calibrate,
            commands::stash_capture_negative_fingerprint,
            commands::stash_clear_negative_fingerprints,
            commands::stash_save_tab_micro_offset,
            commands::stash_reset_tab_micro_offset,
            commands::trade_get_static_status,
            commands::trade_sync_static_data,
            commands::price_check_parse_item,
            commands::price_check_build_complex_query_json,
            commands::price_check_search,
            commands::price_check_cancel_search,
            commands::trade_get_rate_limit_wait,
            commands::price_check_list_history,
            commands::price_check_delete_history,
            commands::price_check_clear_history,
            commands::clipboard_write_text,
            commands::trade_open_url,
            commands::trade_get_catalog,
            commands::query_execute_complex,
            commands::query_auto_relax_preview,
            commands::query_import_raw_json,
            commands::query_export_raw_json,
            commands::open_complex_query_with_json,
            commands::query_list_folders,
            commands::query_create_folder,
            commands::query_rename_folder,
            commands::query_delete_folder,
            commands::query_list_saved,
            commands::query_save,
            commands::query_duplicate,
            commands::query_delete,
            commands::live_search_start,
            commands::live_search_stop,
            commands::live_search_stop_all,
            commands::live_search_get_statuses,
            commands::live_search_set_poll_fallback,
            commands::live_search_resume_enabled,
            commands::live_alerts_list,
            commands::live_alerts_mark_seen,
            commands::live_alerts_delete,
            commands::live_alerts_clear,
            commands::client_log_get_status,
            commands::client_log_import_today,
            commands::client_log_test_custom_regex,
            commands::mapping_get_dashboard,
            commands::mapping_start_session,
            commands::mapping_reset_session,
            commands::mapping_end_session,
            commands::mapping_delete_run,
            commands::mapping_set_pinned_character,
            commands::mapping_remove_character_history,
            commands::mapping_allow_character_detection,
            commands::campaign_get_state,
            commands::campaign_select_route,
            commands::campaign_select_zone,
            commands::campaign_toggle_step,
            commands::campaign_reset_progress,
            commands::campaign_import_route,
            commands::campaign_delete_route,
            commands::trade_companion_list_whispers,
            commands::trade_companion_copy_action,
            commands::trade_companion_set_status,
            commands::trade_companion_clear,
            commands::waystone_get_catalog,
            commands::waystone_compile_regex,
            commands::waystone_test_regex,
            commands::waystone_list_presets,
            commands::waystone_save_preset,
            commands::waystone_rename_preset,
            commands::waystone_delete_preset,
            commands::cheatsheets_get_data,
            commands::obs_get_status,
            commands::obs_save_password,
            commands::obs_clear_password,
            commands::obs_test_connection,
            commands::updater_check_for_updates,
            commands::updater_download_and_install,
            commands::updater_open_release_url,
            commands::overlay_get_screenshot_mode,
            commands::overlay_set_screenshot_mode,
        ])
        .build(context)
        .expect("error while building ExileVault II")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(st) = app_handle.try_state::<OverlayRuntimeState>() {
                    st.is_quitting.store(true, Ordering::SeqCst);
                }
                unregister_foreground_chat_hotkeys(app_handle);
                if let Some(live) = app_handle.try_state::<LiveSearchManager>() {
                    live.abort_all_blocking();
                }
                if let Some(clog) = app_handle.try_state::<ClientLogService>() {
                    clog.shutdown();
                }
                if let Some(obs) = app_handle.try_state::<ObsService>() {
                    obs.shutdown();
                }
                // Give detached OS tracker/detector threads a brief beat to observe `is_quitting`
                // and drop GDI handles before checkpointing SQLite WAL.
                std::thread::sleep(std::time::Duration::from_millis(60));
                if let Some(db) = app_handle.try_state::<Database>() {
                    db.checkpoint_wal();
                }
            }
        });
}
