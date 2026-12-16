pub mod chat_macro;

use std::str::FromStr;
use std::sync::atomic::{AtomicI64, Ordering};

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tracing::{info, warn};

use crate::clipboard::{
    parse_poe2_clipboard_item, read_clipboard_text, trigger_single_game_copy_and_read,
    GameCopyOutcome, RichItemMetadata,
};
use crate::db::{unix_timestamp, Database, HotkeyConfig};
use crate::error::{AppError, AppResult};
use crate::stash::tab_detector::MANUAL_OVERRIDE_PAUSE_SECS;
use crate::stash::StashService;
use crate::state::{
    emit_overlay_status, sync_hud_interactivity, OverlayRuntimeState, PriceCheckAnchorPayload,
    PriceCheckToastPayload,
};
use crate::win32::{
    align_hud_to_physical_rect, align_hud_to_primary_monitor, clamp_drawer_origin,
    exclude_window_from_capture, get_cursor_physical_pos, GameRect,
};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseCaptureTriggerPayload {
    pub parsed_item: Option<RichItemMetadata>,
    pub raw_error: Option<String>,
    pub target_window: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardStashScanPayload {
    pub success: bool,
    pub item_name: Option<String>,
    pub stack_size: i64,
    pub tab_name: String,
    pub message: String,
}

const DRAWER_DEFAULT_PHYSICAL_W: i32 = 736;
const DRAWER_DEFAULT_PHYSICAL_H: i32 = 660;
const DRAWER_MARGIN_PX: i32 = 16;

pub fn toggle_main_window(app: &AppHandle) -> AppResult<()> {
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| AppError::Window("Main window not found".to_string()))?;

    let is_visible = main.is_visible().unwrap_or(false);
    let is_focused = main.is_focused().unwrap_or(false);

    if is_visible && is_focused {
        main.hide().map_err(|e| AppError::Window(e.to_string()))?;
        let _ = crate::win32::focus_game_window();
    } else {
        let _ = main.unminimize();
        main.show().map_err(|e| AppError::Window(e.to_string()))?;
        let _ = main.set_focus();
    }
    Ok(())
}

pub fn set_hud_edit_mode_internal(app: &AppHandle, enabled: bool) -> AppResult<bool> {
    let state = app.state::<OverlayRuntimeState>();
    {
        let mut guard = state
            .hud_edit_mode
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *guard = enabled;
    }

    if enabled {
        let bounds = state
            .game_window
            .lock()
            .ok()
            .and_then(|g| g.bounds);
        if let Some(b) = bounds {
            align_hud_to_physical_rect(app, b);
        } else {
            let _ = align_hud_to_primary_monitor(app);
        }
        if let Some(hud) = app.get_webview_window("hud") {
            let _ = hud.show();
            let _ = hud.set_focus();
        }
    }

    sync_hud_interactivity(app)?;
    let _ = app.emit("hud-edit-mode-changed", enabled);
    emit_overlay_status(app)?;
    Ok(enabled)
}

/// Opens the Ctrl+D Price Check popup exclusively inside the transparent `hud` window,
/// anchored near the cursor (clamped to the game/monitor physical rect) and making ONLY
/// the `hud` window interactive—never popping open the 1280x800 `main` window.
pub fn open_price_check_in_hud(app: &AppHandle) -> AppResult<PriceCheckAnchorPayload> {
    let raw_clip = read_clipboard_text().ok().filter(|s| !s.trim().is_empty());
    open_price_check_in_hud_with_text(app, raw_clip, "manual")
}

pub fn open_price_check_in_hud_with_text(
    app: &AppHandle,
    raw_clipboard_text: Option<String>,
    source: &str,
) -> AppResult<PriceCheckAnchorPayload> {
    let state = app.state::<OverlayRuntimeState>();
    let (game_bounds, game_dpi_scale) = {
        let gw = state
            .game_window
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let dpi = if gw.detected && gw.dpi_scale_pct > 0 {
            Some(gw.dpi_scale())
        } else {
            None
        };
        (gw.bounds, dpi)
    };

    let active_bounds = if let Some(b) = game_bounds {
        align_hud_to_physical_rect(app, b);
        b
    } else {
        align_hud_to_primary_monitor(app).unwrap_or(GameRect {
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
        })
    };

    let (cursor_x, cursor_y) = get_cursor_physical_pos().unwrap_or((
        active_bounds.x + (active_bounds.width as i32 / 2) - (DRAWER_DEFAULT_PHYSICAL_W / 2),
        active_bounds.y + (active_bounds.height as i32 / 2) - (DRAWER_DEFAULT_PHYSICAL_H / 2),
    ));

    let hud = app
        .get_webview_window("hud")
        .ok_or_else(|| AppError::Window("HUD window not found".to_string()))?;
    let scale = game_dpi_scale
        .unwrap_or_else(|| hud.scale_factor().unwrap_or(1.0))
        .max(0.5);

    let scaled_w = (f64::from(DRAWER_DEFAULT_PHYSICAL_W) * scale).round() as i32;
    let scaled_h = (f64::from(DRAWER_DEFAULT_PHYSICAL_H) * scale).round() as i32;
    let scaled_margin = (f64::from(DRAWER_MARGIN_PX) * scale).round() as i32;

    let (phys_x, phys_y) = clamp_drawer_origin(
        cursor_x,
        cursor_y,
        active_bounds,
        scaled_w,
        scaled_h,
        scaled_margin,
    );

    let payload = PriceCheckAnchorPayload {
        x: f64::from(phys_x) / scale,
        y: f64::from(phys_y) / scale,
        physical_x: phys_x,
        physical_y: phys_y,
        raw_clipboard_text,
        source: source.to_string(),
    };

    {
        let mut guard = state
            .price_check_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *guard = true;
    }

    sync_hud_interactivity(app)?;
    let _ = hud.show();
    let _ = hud.set_focus();
    let _ = hud.emit("price-check-opened", &payload);
    emit_overlay_status(app)?;
    // Keep `Ctrl+D` hotkey active immediately while HUD is focused over PoE 2 so pressing
    // `Ctrl+D` over another item re-checks cleanly without first closing the popup.
    sync_runtime_hotkeys(app, false, true);

    Ok(payload)
}

/// Emits a non-intrusive, 100% click-through HUD toast (never steals focus from PoE 2)
/// when `Ctrl+D` is pressed in-game without hovering an item.
fn emit_non_focus_price_check_toast(app: &AppHandle, message: &str, duration_ms: u32) {
    // Drop `game_window` lock BEFORE calling `align_hud_to_physical_rect` (which dispatches onto
    // the main UI thread) to eliminate AB-BA deadlock risk against main-thread commands/hotkeys.
    let bounds = app
        .try_state::<OverlayRuntimeState>()
        .and_then(|state| state.game_window.lock().ok().and_then(|gw| gw.bounds));
    if let Some(b) = bounds {
        align_hud_to_physical_rect(app, b);
    }
    if let Some(hud) = app.get_webview_window("hud") {
        // Ensure HUD remains 100% click-through and never takes focus!
        let _ = sync_hud_interactivity(app);
        let _ = hud.show();
        let _ = hud.emit(
            "price-check-toast",
            &PriceCheckToastPayload {
                message: message.to_string(),
                duration_ms,
            },
        );
    }
}

/// Async handler for the global `Ctrl+D` hotkey so Win32 `SendInput` + clipboard polling
/// never stalls the global shortcut callback thread.
fn spawn_price_check_hotkey_flow(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let was_price_check_open = app
            .try_state::<OverlayRuntimeState>()
            .and_then(|st| st.price_check_open.lock().ok().map(|g| *g))
            .unwrap_or(false);

        // Re-query live Win32 foreground state immediately so a <250ms Alt-Tab to CS2, browser,
        // or desktop NEVER receives synthetic Ctrl+Alt+C or a focus-stealing HUD popup.
        let (live_gw, ev_focused) = tokio::task::spawn_blocking(|| {
            (
                crate::win32::query_game_window_state(),
                crate::win32::is_current_process_foreground(),
            )
        })
        .await
        .unwrap_or_default();

        if !live_gw.detected || live_gw.minimized {
            return;
        }

        let mut recheck_from_open_popup = false;
        if !live_gw.focused {
            // Strict CS2/desktop safety: only allow re-check when ExileVault's Price Check popup
            // is open AND ExileVault itself is the foreground process (no unrelated app focused).
            if !(was_price_check_open && ev_focused) {
                return;
            }
            recheck_from_open_popup = true;
            let _ = tokio::task::spawn_blocking(crate::win32::focus_game_window).await;
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            let after_gw = tokio::task::spawn_blocking(crate::win32::query_game_window_state)
                .await
                .unwrap_or_default();
            if !(after_gw.detected && after_gw.focused && !after_gw.minimized) {
                return;
            }
        }

        let auto_copy = app
            .try_state::<Database>()
            .and_then(|db| db.get_settings().ok())
            .map(|s| s.auto_copy_on_price_check)
            .unwrap_or(true);

        if auto_copy {
            match tokio::task::spawn_blocking(trigger_single_game_copy_and_read).await {
                Ok(Ok(GameCopyOutcome::Copied(text))) => {
                    if let Err(e) = open_price_check_in_hud_with_text(&app, Some(text), "hotkey") {
                        warn!("price_check open after auto-copy failed: {e}");
                    }
                }
                Ok(Ok(GameCopyOutcome::NoItemUnderCursor)) => {
                    if recheck_from_open_popup {
                        let _ = close_price_check_in_hud(&app, true);
                    } else {
                        emit_non_focus_price_check_toast(
                            &app,
                            "Hover an item in PoE 2 before pressing Ctrl+D",
                            1500,
                        );
                    }
                }
                Ok(Err(e)) => {
                    warn!("Auto-copy clipboard read failed: {e}");
                    if recheck_from_open_popup {
                        let _ = close_price_check_in_hud(&app, true);
                    } else {
                        emit_non_focus_price_check_toast(
                            &app,
                            "Hover an item in PoE 2 before pressing Ctrl+D",
                            1500,
                        );
                    }
                }
                Err(e) => {
                    warn!("Auto-copy task join failed: {e}");
                }
            }
        } else {
            let clip = read_clipboard_text().ok().filter(|s| !s.trim().is_empty());
            if let Err(e) = open_price_check_in_hud_with_text(&app, clip, "hotkey") {
                warn!("price_check hotkey failed: {e}");
            }
        }
    });
}

pub fn close_price_check_in_hud(app: &AppHandle, refocus_game: bool) -> AppResult<()> {
    if let Some(trade) = app.try_state::<crate::trade::TradeService>() {
        trade.cancel_active_search();
    }
    let state = app.state::<OverlayRuntimeState>();
    {
        let mut guard = state
            .price_check_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *guard = false;
    }

    sync_hud_interactivity(app)?;
    let _ = app.emit("price-check-closed", ());
    emit_overlay_status(app)?;

    if refocus_game {
        let _ = crate::win32::focus_game_window();
    }
    Ok(())
}

/// Triggers the compact 1-second `Ctrl+Shift+B` Purchase Capture bar.
/// If PoE 2 is focused, opens inside the transparent `hud` window; otherwise opens inside `main`.
pub fn trigger_purchase_capture(app: &AppHandle) -> AppResult<()> {
    let (parsed_item, raw_error) = match read_clipboard_text().and_then(|t| parse_poe2_clipboard_item(&t)) {
        Ok(item) => (Some(item), None),
        Err(err) => (None, Some(err.to_string())),
    };

    let state = app.state::<OverlayRuntimeState>();
    let (game_focused, game_bounds) = {
        let gw = state
            .game_window
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        (gw.detected && gw.focused && !gw.minimized, gw.bounds)
    };

    if game_focused {
        if let Some(b) = game_bounds {
            align_hud_to_physical_rect(app, b);
        } else {
            let _ = align_hud_to_primary_monitor(app);
        }
        {
            let mut guard = state
                .purchase_capture_open
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            *guard = true;
        }
        sync_hud_interactivity(app)?;
        if let Some(hud) = app.get_webview_window("hud") {
            let _ = hud.show();
            let _ = hud.set_focus();
        }
        let payload = PurchaseCaptureTriggerPayload {
            parsed_item,
            raw_error,
            target_window: "hud".to_string(),
        };
        let _ = app.emit("purchase-capture-triggered", &payload);
        emit_overlay_status(app)?;
    } else {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.unminimize();
            let _ = main.show();
            let _ = main.set_focus();
        }
        let payload = PurchaseCaptureTriggerPayload {
            parsed_item,
            raw_error,
            target_window: "main".to_string(),
        };
        let _ = app.emit("purchase-capture-triggered", &payload);
    }

    Ok(())
}

pub fn close_purchase_capture_in_hud(app: &AppHandle, refocus_game: bool) -> AppResult<()> {
    let state = app.state::<OverlayRuntimeState>();
    {
        let mut guard = state
            .purchase_capture_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *guard = false;
    }
    sync_hud_interactivity(app)?;
    let _ = app.emit("purchase-capture-closed", ());
    emit_overlay_status(app)?;
    if refocus_game {
        let _ = crate::win32::focus_game_window();
    }
    Ok(())
}

/// Scans the currently copied PoE 2 clipboard item (`Ctrl+Shift+C`) into local SQLite
/// `stash_clipboard_items` for non-public stash tab tracking.
pub fn trigger_stash_clipboard_scan(app: &AppHandle) -> AppResult<()> {
    let db = app.state::<Database>();
    let stash = app.state::<StashService>();
    let league = db.get_settings()?.league;

    let payload = match read_clipboard_text()
        .and_then(|raw| stash.scan_clipboard_text(&db, &league, None, &raw))
    {
        Ok(rec) => ClipboardStashScanPayload {
            success: true,
            item_name: Some(rec.name.clone()),
            stack_size: rec.stack_size,
            tab_name: rec.tab_name.clone(),
            message: format!(
                "Scanned {}× {} into '{}'. Refresh Stash Snapshot to value.",
                rec.stack_size, rec.name, rec.tab_name
            ),
        },
        Err(err) => ClipboardStashScanPayload {
            success: false,
            item_name: None,
            stack_size: 0,
            tab_name: "Clipboard Scan".to_string(),
            message: err.to_string(),
        },
    };

    let _ = app.emit("stash-clipboard-scanned", &payload);
    Ok(())
}

/// Toggles the transparent click-through Stash Slot Overlay inside the `hud` window.
pub fn set_stash_overlay_visible_internal(app: &AppHandle, visible: bool) -> AppResult<bool> {
    let state = app.state::<OverlayRuntimeState>();
    {
        let mut guard = state
            .stash_overlay_visible
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *guard = visible;
    }
    if let Ok(mut own) = state.auto_detect_owns_visibility.lock() {
        *own = false;
    }
    if !visible {
        if let Ok(mut m) = state.manual_override_until.lock() {
            *m = 0;
        }
    }

    if visible {
        let _ = exclude_window_from_capture(app, "hud");
        let bounds = state.game_window.lock().ok().and_then(|g| g.bounds);
        if let Some(b) = bounds {
            align_hud_to_physical_rect(app, b);
        } else {
            let _ = align_hud_to_primary_monitor(app);
        }
        if let Some(hud) = app.get_webview_window("hud") {
            let _ = hud.show();
        }
    }

    // Normal Stash Slot Overlay ALWAYS stays 100% click-through!
    sync_hud_interactivity(app)?;
    emit_overlay_status(app)?;

    if let (Some(db), Some(stash)) = (app.try_state::<Database>(), app.try_state::<StashService>()) {
        if let Ok(settings) = db.get_settings() {
            let _ = stash.emit_overlay_payload(app, &db, &settings.league);
        }
    }
    Ok(visible)
}

/// Ensures the click-through overlay wakes cleanly when the user manually presses
/// `Alt+Left`/`Alt+Right`/`Alt+Down` while PoE 2 is focused, pauses auto-detect override
/// for `MANUAL_OVERRIDE_PAUSE_SECS` (8s), and keeps `auto_detect_owns_visibility = false`
/// so auto-detect never abruptly hides a manually cycled tab.
fn apply_manual_cycle_guard_and_wake(app: &AppHandle, state: &OverlayRuntimeState) {
    if let Ok(mut own) = state.auto_detect_owns_visibility.lock() {
        *own = false;
    }
    if let Ok(mut until) = state.manual_override_until.lock() {
        *until = unix_timestamp() + MANUAL_OVERRIDE_PAUSE_SECS;
    }

    let (gw, currently_visible) = {
        let g = state
            .game_window
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let vis = state
            .stash_overlay_visible
            .lock()
            .map(|guard| *guard)
            .unwrap_or(false);
        (g, vis)
    };

    if gw.detected && gw.focused && !gw.minimized && !currently_visible {
        if let Ok(mut vis) = state.stash_overlay_visible.lock() {
            *vis = true;
        }
        let _ = exclude_window_from_capture(app, "hud");
        if let Some(b) = gw.bounds {
            align_hud_to_physical_rect(app, b);
        }
        if let Some(hud) = app.get_webview_window("hud") {
            let _ = hud.show();
        }
        let _ = sync_hud_interactivity(app);
        let _ = emit_overlay_status(app);
    }
}

/// Click-through global hotkey handler (`Alt+Right` / `Alt+Left`) cycling to the next/previous
/// enabled stash overlay tab while staying 100% click-through (never steals focus from PoE 2).
pub fn cycle_stash_overlay_tab_internal(app: &AppHandle, delta: i32) -> AppResult<()> {
    let (Some(db), Some(stash), Some(state)) = (
        app.try_state::<Database>(),
        app.try_state::<StashService>(),
        app.try_state::<OverlayRuntimeState>(),
    ) else {
        return Ok(());
    };

    let league = db.get_settings()?.league;
    let payload = stash.build_overlay_payload(app, &db, &league)?;
    if payload.tabs.is_empty() {
        return Ok(());
    }

    let current_idx = payload
        .active_tab
        .as_deref()
        .and_then(|cur| {
            payload
                .tabs
                .iter()
                .position(|t| t.tab_key.eq_ignore_ascii_case(cur) || t.tab_name.eq_ignore_ascii_case(cur))
        })
        .unwrap_or(0);

    let len = payload.tabs.len() as isize;
    let next_idx = ((current_idx as isize + delta as isize).rem_euclid(len)) as usize;
    let next_tab = &payload.tabs[next_idx];

    if let Ok(mut guard) = state.active_stash_overlay_tab.lock() {
        *guard = Some(next_tab.tab_key.clone());
    }
    if let Ok(mut sub_g) = state.active_stash_overlay_sub_tab.lock() {
        *sub_g = next_tab
            .sub_tabs
            .first()
            .map(|s| s.sub_tab_key.clone());
    }

    apply_manual_cycle_guard_and_wake(app, &state);
    let _ = stash.emit_overlay_payload(app, &db, &league);
    Ok(())
}

/// Click-through global hotkey handler (`Alt+Down`) cycling sub-tabs inside multi-sub-tab
/// specialty tabs (e.g. Socketables: `RUNES → KALGUURAN RUNES → SOUL CORES → IDOLS → ANCIENT AUGMENTS`).
pub fn cycle_stash_overlay_sub_tab_internal(app: &AppHandle) -> AppResult<()> {
    let (Some(db), Some(stash), Some(state)) = (
        app.try_state::<Database>(),
        app.try_state::<StashService>(),
        app.try_state::<OverlayRuntimeState>(),
    ) else {
        return Ok(());
    };

    let league = db.get_settings()?.league;
    let payload = stash.build_overlay_payload(app, &db, &league)?;
    let Some(active_key) = payload.active_tab.as_deref() else {
        return Ok(());
    };
    let Some(tab) = payload
        .tabs
        .iter()
        .find(|t| t.tab_key.eq_ignore_ascii_case(active_key))
    else {
        return Ok(());
    };
    if tab.sub_tabs.len() <= 1 {
        return Ok(());
    }

    let cur_idx = tab
        .sub_tabs
        .iter()
        .position(|s| s.sub_tab_key.eq_ignore_ascii_case(&tab.active_sub_tab))
        .unwrap_or(0);
    let next_idx = (cur_idx + 1) % tab.sub_tabs.len();
    let next_sub = tab.sub_tabs[next_idx].sub_tab_key.clone();

    if let Ok(mut sub_g) = state.active_stash_overlay_sub_tab.lock() {
        *sub_g = Some(next_sub);
    }

    apply_manual_cycle_guard_and_wake(app, &state);
    let _ = stash.emit_overlay_payload(app, &db, &league);
    Ok(())
}

/// Click-through global hotkey handler (`Alt+Up`) cycling `Auto → Divine → Exalt → Auto` on the fly.
pub fn cycle_stash_overlay_currency_internal(app: &AppHandle) -> AppResult<()> {
    let (Some(db), Some(stash)) = (app.try_state::<Database>(), app.try_state::<StashService>()) else {
        return Ok(());
    };

    let league = db.get_settings()?.league;
    let mut setup = db.get_stash_setup_config(&league)?;
    setup.overlay_currency_mode = match setup.overlay_currency_mode.as_str() {
        "auto" => "divine".to_string(),
        "divine" => "exalt".to_string(),
        _ => "auto".to_string(),
    };
    let _ = stash.save_setup(app, &db, setup)?;
    Ok(())
}

/// Enters or exits one-time Stash Overlay Calibration Mode (drag/resize alignment box over
/// the in-game 12×12 or 24×24 grid). Automatically restores 100% click-through on exit!
pub fn set_stash_calibration_mode_internal(app: &AppHandle, enabled: bool) -> AppResult<bool> {
    let state = app.state::<OverlayRuntimeState>();
    {
        let mut cal = state
            .stash_calibration_mode
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *cal = enabled;
        if enabled {
            if let Ok(mut vis) = state.stash_overlay_visible.lock() {
                *vis = true;
            }
        }
    }

    if enabled {
        let _ = exclude_window_from_capture(app, "hud");
        let bounds = state.game_window.lock().ok().and_then(|g| g.bounds);
        if let Some(b) = bounds {
            align_hud_to_physical_rect(app, b);
        } else {
            let _ = align_hud_to_primary_monitor(app);
        }
        if let Some(hud) = app.get_webview_window("hud") {
            let _ = hud.show();
            let _ = hud.set_focus();
        }
    } else if let Ok(mut draft) = state.calibration_draft.lock() {
        *draft = None;
    }

    sync_hud_interactivity(app)?;
    emit_overlay_status(app)?;

    if let (Some(db), Some(stash)) = (app.try_state::<Database>(), app.try_state::<StashService>()) {
        if let Ok(settings) = db.get_settings() {
            let _ = stash.emit_overlay_payload(app, &db, &settings.league);
        }
    }
    Ok(enabled)
}

/// Debounce timestamp (ms) preventing accidental double-firing of chat macros on key bounce.
static LAST_CHAT_MACRO_MS: AtomicI64 = AtomicI64::new(0);

fn current_epoch_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn unregister_foreground_chat_hotkeys_inner(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
    if let Some(state) = app.try_state::<OverlayRuntimeState>() {
        if let Ok(mut guard) = state.active_foreground_hotkeys.lock() {
            if !guard.is_empty() {
                info!("Unregistered {} PoE 2 hotkeys (PoE 2 not focused)", guard.len());
                guard.clear();
            }
        }
    }
}

/// Unregisters all dynamically bound PoE 2 overlay & chat shortcuts cleanly.
pub fn unregister_foreground_chat_hotkeys(app: &AppHandle) {
    let state = app.try_state::<OverlayRuntimeState>();
    let _sync_guard = state.as_ref().and_then(|st| st.hotkey_sync_lock.lock().ok());
    unregister_foreground_chat_hotkeys_inner(app);
}

/// Wrapper kept for settings save call sites.
pub fn sync_foreground_chat_hotkeys(app: &AppHandle, poe2_focused: bool) {
    let app_or_game = poe2_focused || crate::win32::is_current_process_foreground();
    sync_runtime_hotkeys(app, poe2_focused, app_or_game);
}

/// Dynamically binds ALL ExileVault II hotkeys strictly based on executable focus:
/// - **PoE 2 Focused ONLY:** `Ctrl+D`, `Ctrl+Shift+B/C/V`, `Alt+Arrows`, `F5` (`/hideout`), `F6` (`/dnd`).
/// - **PoE 2 or ExileVault II Focused (while PoE 2 running / preview):** `Shift+Space`, `F8`.
/// - **Other Games (CS2, etc.) / Browser / Desktop:** ZERO global hotkeys registered in Windows!
pub fn sync_runtime_hotkeys(app: &AppHandle, poe2_focused: bool, overlay_controls_active: bool) {
    let settings = app
        .try_state::<Database>()
        .and_then(|db| db.get_settings().ok())
        .unwrap_or_default();
    let cfg = &settings.hotkeys;

    let mut desired: Vec<(&'static str, String)> = Vec::new();
    let mut push_unique = |action: &'static str, raw: &str| {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !desired.iter().any(|(_, k)| k.eq_ignore_ascii_case(trimmed)) {
            desired.push((action, trimmed.to_string()));
        }
    };

    if overlay_controls_active {
        push_unique("toggle_main", &cfg.toggle_main);
        push_unique("toggle_hud_edit", &cfg.toggle_hud_edit);
    }

    let allow_price_check_recheck = overlay_controls_active
        && app
            .try_state::<OverlayRuntimeState>()
            .map(|st| {
                let pc = st.price_check_open.lock().ok().map(|g| *g).unwrap_or(false);
                let gw_ok = st
                    .game_window
                    .lock()
                    .ok()
                    .map(|gw| gw.detected && !gw.minimized)
                    .unwrap_or(false);
                pc && gw_ok
            })
            .unwrap_or(false);

    if poe2_focused || allow_price_check_recheck {
        push_unique("price_check", &cfg.price_check);
    }

    if poe2_focused {
        push_unique("purchase_capture", &cfg.purchase_capture);
        push_unique("stash_clipboard_scan", &cfg.stash_clipboard_scan);
        push_unique("toggle_stash_overlay", &cfg.toggle_stash_overlay);
        push_unique("stash_overlay_next_tab", &cfg.stash_overlay_next_tab);
        push_unique("stash_overlay_prev_tab", &cfg.stash_overlay_prev_tab);
        push_unique(
            "stash_overlay_cycle_currency",
            &cfg.stash_overlay_cycle_currency,
        );
        push_unique("stash_overlay_next_sub_tab", &cfg.stash_overlay_next_sub_tab);
        if settings.chat_macros_enabled {
            push_unique("quick_hideout", &cfg.quick_hideout);
            push_unique("quick_dnd", &cfg.quick_dnd);
        }
    }

    let desired_sig: Vec<String> = desired
        .iter()
        .map(|(act, key)| format!("{act}:{key}"))
        .collect();

    let state_handle = app.try_state::<OverlayRuntimeState>();
    let _sync_guard = state_handle
        .as_ref()
        .and_then(|st| st.hotkey_sync_lock.lock().ok());

    if let Some(ref state) = state_handle {
        if let Ok(guard) = state.active_foreground_hotkeys.lock() {
            if *guard == desired_sig {
                return;
            }
        }
    }

    unregister_foreground_chat_hotkeys_inner(app);
    if desired.is_empty() {
        return;
    }

    let gs = app.global_shortcut();
    let mut active_sig = Vec::new();
    for (action, key_str) in desired {
        let Ok(shortcut) = Shortcut::from_str(&key_str) else {
            warn!("Invalid shortcut '{key_str}' for {action}");
            continue;
        };
        let action_owned = action.to_string();
        if let Err(err) = gs.on_shortcut(shortcut, move |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            match action_owned.as_str() {
                "toggle_main" => {
                    if let Err(e) = toggle_main_window(app_handle) {
                        warn!("toggle_main hotkey failed: {e}");
                    }
                }
                "toggle_hud_edit" => {
                    let current = app_handle
                        .try_state::<OverlayRuntimeState>()
                        .and_then(|s| s.hud_edit_mode.lock().ok().map(|g| *g))
                        .unwrap_or(false);
                    if let Err(e) = set_hud_edit_mode_internal(app_handle, !current) {
                        warn!("toggle_hud_edit hotkey failed: {e}");
                    }
                }
                "price_check" => {
                    spawn_price_check_hotkey_flow(app_handle.clone());
                }
                "purchase_capture" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    if let Err(e) = trigger_purchase_capture(app_handle) {
                        warn!("purchase_capture hotkey failed: {e}");
                    }
                }
                "stash_clipboard_scan" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    if let Err(e) = trigger_stash_clipboard_scan(app_handle) {
                        warn!("stash_clipboard_scan hotkey failed: {e}");
                    }
                }
                "toggle_stash_overlay" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    let current = app_handle
                        .try_state::<OverlayRuntimeState>()
                        .and_then(|s| s.stash_overlay_visible.lock().ok().map(|g| *g))
                        .unwrap_or(false);
                    if let Err(e) = set_stash_overlay_visible_internal(app_handle, !current) {
                        warn!("toggle_stash_overlay hotkey failed: {e}");
                    }
                }
                "stash_overlay_next_tab" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    if let Err(e) = cycle_stash_overlay_tab_internal(app_handle, 1) {
                        warn!("stash_overlay_next_tab hotkey failed: {e}");
                    }
                }
                "stash_overlay_prev_tab" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    if let Err(e) = cycle_stash_overlay_tab_internal(app_handle, -1) {
                        warn!("stash_overlay_prev_tab hotkey failed: {e}");
                    }
                }
                "stash_overlay_cycle_currency" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    if let Err(e) = cycle_stash_overlay_currency_internal(app_handle) {
                        warn!("stash_overlay_cycle_currency hotkey failed: {e}");
                    }
                }
                "stash_overlay_next_sub_tab" => {
                    let gw = crate::win32::query_game_window_state();
                    if !(gw.detected && gw.focused && !gw.minimized) {
                        return;
                    }
                    if let Err(e) = cycle_stash_overlay_sub_tab_internal(app_handle) {
                        warn!("stash_overlay_next_sub_tab hotkey failed: {e}");
                    }
                }
                "quick_hideout" | "quick_dnd" => {
                    let now_ms = current_epoch_ms();
                    let prev_ms = LAST_CHAT_MACRO_MS.load(Ordering::SeqCst);
                    if now_ms.saturating_sub(prev_ms) < 300 {
                        return;
                    }
                    LAST_CHAT_MACRO_MS.store(now_ms, Ordering::SeqCst);

                    let cmd_result = if action_owned == "quick_hideout" {
                        Ok(chat_macro::build_hideout_command().to_string())
                    } else {
                        let dnd_msg = app_handle
                            .try_state::<Database>()
                            .and_then(|db| db.get_settings().ok())
                            .map(|s| s.dnd_message)
                            .unwrap_or_default();
                        chat_macro::build_dnd_command(&dnd_msg)
                    };

                    match cmd_result {
                        Ok(command) => {
                            tauri::async_runtime::spawn(async move {
                                let res = tokio::task::spawn_blocking(move || {
                                    chat_macro::send_chat_command_to_poe2(&command)
                                })
                                .await;
                                if let Ok(Err(err)) = res {
                                    warn!("Chat macro dispatch failed: {err}");
                                }
                            });
                        }
                        Err(err) => warn!("Blocked unsafe chat macro command: {err}"),
                    }
                }
                _ => {}
            }
        }) {
            warn!("Could not register PoE 2 shortcut '{key_str}' for {action}: {err}");
        } else {
            active_sig.push(format!("{action}:{key_str}"));
        }
    }

    if !active_sig.is_empty() {
        info!("Active PoE 2 foreground hotkeys: {}", active_sig.len());
    }
    if let Some(state) = app.try_state::<OverlayRuntimeState>() {
        if let Ok(mut guard) = state.active_foreground_hotkeys.lock() {
            *guard = active_sig;
        }
    }
}

/// Validates all configured shortcut syntax and immediately re-syncs foreground-only bindings.
/// Never leaves global hotkeys active when PoE 2 is unfocused (e.g. CS2 or desktop).
pub fn register_hotkeys(app: &AppHandle, config: &HotkeyConfig) -> AppResult<()> {
    let to_validate: [(&str, &str); 12] = [
        ("toggle_main", config.toggle_main.trim()),
        ("toggle_hud_edit", config.toggle_hud_edit.trim()),
        ("price_check", config.price_check.trim()),
        ("purchase_capture", config.purchase_capture.trim()),
        ("stash_clipboard_scan", config.stash_clipboard_scan.trim()),
        ("toggle_stash_overlay", config.toggle_stash_overlay.trim()),
        ("stash_overlay_next_tab", config.stash_overlay_next_tab.trim()),
        ("stash_overlay_prev_tab", config.stash_overlay_prev_tab.trim()),
        (
            "stash_overlay_cycle_currency",
            config.stash_overlay_cycle_currency.trim(),
        ),
        (
            "stash_overlay_next_sub_tab",
            config.stash_overlay_next_sub_tab.trim(),
        ),
        ("quick_hideout", config.quick_hideout.trim()),
        ("quick_dnd", config.quick_dnd.trim()),
    ];

    for (action, key_str) in to_validate {
        if !key_str.is_empty() {
            Shortcut::from_str(key_str).map_err(|e| {
                AppError::Hotkey(format!("Invalid shortcut '{key_str}' for {action}: {e}"))
            })?;
        }
    }

    // Force fresh sync on config edit
    unregister_foreground_chat_hotkeys(app);
    let poe2_focused = app
        .try_state::<OverlayRuntimeState>()
        .and_then(|st| {
            st.game_window
                .lock()
                .ok()
                .map(|gw| gw.detected && gw.focused && !gw.minimized)
        })
        .unwrap_or(false);
    let poe2_detected = app
        .try_state::<OverlayRuntimeState>()
        .and_then(|st| st.game_window.lock().ok().map(|gw| gw.detected))
        .unwrap_or(false);
    let dev_preview = app
        .try_state::<Database>()
        .and_then(|db| db.get_settings().ok())
        .map(|s| s.hud_dev_preview)
        .unwrap_or(false);
    let overlay_controls =
        poe2_focused || (crate::win32::is_current_process_foreground() && (poe2_detected || dev_preview));
    sync_runtime_hotkeys(app, poe2_focused, overlay_controls);

    Ok(())
}
