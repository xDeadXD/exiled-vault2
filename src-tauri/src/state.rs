use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::db::StashOverlayCalibration;
use crate::error::{AppError, AppResult};
use crate::stash::overlay::AutoDetectStatus;
use crate::stash::tab_detector::TabDetectorDiagnostics;
use crate::win32::GameWindowState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStatus {
    pub hud_edit_mode: bool,
    pub price_check_open: bool,
    pub stash_overlay_visible: bool,
    pub stash_calibration_mode: bool,
    pub purchase_capture_open: bool,
    pub game_window: GameWindowState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckAnchorPayload {
    pub x: f64,
    pub y: f64,
    pub physical_x: i32,
    pub physical_y: i32,
    pub raw_clipboard_text: Option<String>,
    pub source: String, // "hotkey" | "manual" | "history"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HudInteractiveRect {
    pub widget_id: String,
    /// Physical pixels relative to the HUD window top-left origin.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckToastPayload {
    pub message: String,
    pub duration_ms: u32,
}

pub struct OverlayRuntimeState {
    pub hud_edit_mode: Mutex<bool>,
    pub price_check_open: Mutex<bool>,
    pub stash_overlay_visible: Mutex<bool>,
    pub stash_calibration_mode: Mutex<bool>,
    pub purchase_capture_open: Mutex<bool>,
    pub active_stash_overlay_tab: Mutex<Option<String>>,
    pub active_stash_overlay_sub_tab: Mutex<Option<String>>,
    pub auto_detect_status: Mutex<AutoDetectStatus>,
    /// Tracks whether the overlay was automatically shown by `tab_detector` so it only auto-hides
    /// an auto-shown overlay (never auto-hides a manually toggled or manually cycled overlay!).
    pub auto_detect_owns_visibility: Mutex<bool>,
    /// Tracks whether `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` succeeded on `"hud"`.
    pub hud_excluded_from_capture: Mutex<bool>,
    /// Epoch seconds until which manual tab cycling pauses automatic tab switching/hiding.
    pub manual_override_until: Mutex<i64>,
    /// Unsaved live calibration draft rect while dragging/resizing in Calibration Mode.
    pub calibration_draft: Mutex<Option<StashOverlayCalibration>>,
    /// Epoch seconds until which 2Hz live diagnostics thumbnail encoding stays active.
    pub diagnostics_active_until: Mutex<i64>,
    /// Latest live detector diagnostics snapshot (updated by detector loop & on-demand poll).
    pub latest_diagnostics: Mutex<TabDetectorDiagnostics>,
    pub game_window: Mutex<GameWindowState>,
    /// True once user clicks "Quit ExileVault II" from tray or closes with tray disabled.
    pub is_quitting: AtomicBool,
    /// Dynamic PoE 2 foreground-only shortcuts currently registered (`F5` / `F6`).
    pub active_foreground_hotkeys: Mutex<Vec<String>>,
    /// Serializes dynamic hotkey unregister/register cycles so concurrent settings edits and
    /// focus-loss ticks can never leave orphaned global hotkeys active outside PoE 2.
    pub hotkey_sync_lock: Mutex<()>,
    /// Live physical-pixel bounding rects of visible interactive HUD widgets (Act Tracker, Currency/h, Whispers).
    pub hud_interactive_rects: Mutex<Vec<HudInteractiveRect>>,
    /// True while the user is actively pointer-dragging a HUD widget.
    pub hud_pointer_dragging: AtomicBool,
    /// True while the cursor is currently hovering an interactive HUD widget rect.
    pub hud_cursor_over_widget: AtomicBool,
    /// Serializes every `hud.set_ignore_cursor_events(...)` call and caches the last applied value
    /// (`Some(true)` = click-through, `Some(false)` = interactive) so modal transitions and the
    /// 35ms hover hit-test tracker never race and strand modals click-through.
    pub hud_ignore_cursor_lock: Mutex<Option<bool>>,
}

impl Default for OverlayRuntimeState {
    fn default() -> Self {
        Self {
            hud_edit_mode: Mutex::new(false),
            price_check_open: Mutex::new(false),
            stash_overlay_visible: Mutex::new(false),
            stash_calibration_mode: Mutex::new(false),
            purchase_capture_open: Mutex::new(false),
            active_stash_overlay_tab: Mutex::new(None),
            active_stash_overlay_sub_tab: Mutex::new(None),
            auto_detect_status: Mutex::new(AutoDetectStatus::default()),
            auto_detect_owns_visibility: Mutex::new(false),
            hud_excluded_from_capture: Mutex::new(false),
            manual_override_until: Mutex::new(0),
            calibration_draft: Mutex::new(None),
            diagnostics_active_until: Mutex::new(0),
            latest_diagnostics: Mutex::new(TabDetectorDiagnostics::default()),
            game_window: Mutex::new(GameWindowState::default()),
            is_quitting: AtomicBool::new(false),
            active_foreground_hotkeys: Mutex::new(Vec::new()),
            hotkey_sync_lock: Mutex::new(()),
            hud_interactive_rects: Mutex::new(Vec::new()),
            hud_pointer_dragging: AtomicBool::new(false),
            hud_cursor_over_widget: AtomicBool::new(false),
            hud_ignore_cursor_lock: Mutex::new(None),
        }
    }
}

impl OverlayRuntimeState {
    pub fn snapshot(&self) -> AppResult<OverlayStatus> {
        let hud_edit_mode = *self
            .hud_edit_mode
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let price_check_open = *self
            .price_check_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let stash_overlay_visible = *self
            .stash_overlay_visible
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let stash_calibration_mode = *self
            .stash_calibration_mode
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let purchase_capture_open = *self
            .purchase_capture_open
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let game_window = self
            .game_window
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?
            .clone();

        Ok(OverlayStatus {
            hud_edit_mode,
            price_check_open,
            stash_overlay_visible,
            stash_calibration_mode,
            purchase_capture_open,
            game_window,
        })
    }
}

/// Emits a Tauri event directly to BOTH `"main"` and `"hud"` webview windows so overlay
/// state transitions (auto-sync or manual hotkeys) update both windows immediately in lockstep.
pub fn emit_to_main_and_hud<S: Serialize>(app: &AppHandle, event: &str, payload: &S) {
    let mut delivered = false;
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit(event, payload);
        delivered = true;
    }
    if let Some(hud) = app.get_webview_window("hud") {
        let _ = hud.emit(event, payload);
        delivered = true;
    }
    if !delivered {
        let _ = app.emit(event, payload);
    }
}

/// Ensures the transparent `hud` window's click-through property always matches
/// interactive modes (`hud_edit_mode`, `price_check_open`, `stash_calibration_mode`,
/// `purchase_capture_open`), active widget dragging, and cursor hover state.
/// Serialized through `hud_ignore_cursor_lock` so modal open/close and the 35ms
/// hit-test tracker can never race. Normal `stash_overlay_visible` gameplay stays 100% click-through!
pub fn sync_hud_interactivity(app: &AppHandle) -> AppResult<bool> {
    sync_hud_interactivity_inner(app, true)
}

/// Fast path used by the 35ms hit-test tracker: evaluates all interactive flags under
/// `hud_ignore_cursor_lock` and only invokes `hud.set_ignore_cursor_events` when the desired
/// click-through state actually changed.
pub fn sync_hud_interactivity_if_changed(app: &AppHandle) -> AppResult<bool> {
    sync_hud_interactivity_inner(app, false)
}

fn sync_hud_interactivity_inner(app: &AppHandle, force_apply: bool) -> AppResult<bool> {
    let state = app.state::<OverlayRuntimeState>();
    let mut applied_ignore = state
        .hud_ignore_cursor_lock
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;

    let edit_mode = *state
        .hud_edit_mode
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;
    let price_check_open = *state
        .price_check_open
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;
    let stash_calibration = *state
        .stash_calibration_mode
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;
    let purchase_capture = *state
        .purchase_capture_open
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;

    let modal_interactive =
        edit_mode || price_check_open || stash_calibration || purchase_capture;
    let widget_interactive = state.hud_pointer_dragging.load(Ordering::SeqCst)
        || state.hud_cursor_over_widget.load(Ordering::SeqCst);
    let interactive = modal_interactive || widget_interactive;
    let want_ignore = !interactive;

    if force_apply || *applied_ignore != Some(want_ignore) {
        if let Some(hud) = app.get_webview_window("hud") {
            hud.set_ignore_cursor_events(want_ignore)
                .map_err(|e| AppError::Window(e.to_string()))?;
            *applied_ignore = Some(want_ignore);
        }
    }
    Ok(interactive)
}

pub fn emit_overlay_status(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<OverlayRuntimeState>();
    let snapshot = state.snapshot()?;
    emit_to_main_and_hud(app, "overlay-status-changed", &snapshot);
    Ok(())
}
