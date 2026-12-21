use tauri::{AppHandle, State};

use crate::auth::{AuthService, GggAuthStatus, ManualSessionInput};
use crate::clipboard::{parse_poe2_clipboard_item, read_clipboard_text, RichItemMetadata};
use crate::db::{
    unix_timestamp, Database, MerchantTradeFilter, MerchantTradeRecord, StashClipboardItemRecord,
    StashLayoutOverrideRecord, StashOverlayCalibration, StashSetupConfig, StashSnapshotSummary,
    StashTabMicroOffset,
};
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::hotkeys::{
    close_purchase_capture_in_hud, cycle_stash_overlay_currency_internal,
    cycle_stash_overlay_sub_tab_internal, cycle_stash_overlay_tab_internal,
    set_stash_calibration_mode_internal, set_stash_overlay_visible_internal,
};
use crate::merchant::budget::MerchantBudgetStatus;
use crate::merchant::{
    AddPurchaseInput, MerchantAnalytics, MerchantService, MerchantSyncResult, UpdateTradeInput,
};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::stash::overlay::StashOverlayPayload;
use crate::stash::tab_detector::{
    auto_calibrate_stash_pane, capture_live_tab_fingerprint, capture_negative_stash_fingerprint,
    clear_negative_stash_fingerprints, evaluate_diagnostics_snapshot, AutoCalibrationResult,
    CapturedFingerprintResult, CapturedNegativeFingerprintResult, TabDetectorDiagnostics,
    MANUAL_OVERRIDE_PAUSE_SECS,
};
use crate::stash::{StashService, StashSessionDelta, StashSnapshotDetail};
use crate::state::OverlayRuntimeState;

// ---------------------------------------------------------------------------
// GGG Account Session Auth Commands (WebView2 + Windows DPAPI)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn auth_get_status(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
) -> AppResult<GggAuthStatus> {
    auth.get_status(&app, &db)
}

#[tauri::command]
pub async fn auth_open_login_window(
    app: AppHandle,
    auth: State<'_, AuthService>,
) -> AppResult<GggAuthStatus> {
    auth.open_login_window(&app).await
}

#[tauri::command]
pub fn auth_open_in_default_browser(auth: State<'_, AuthService>) -> AppResult<()> {
    auth.open_in_default_browser()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn auth_connect_manual_session(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    account_name: String,
    poesessid: String,
    cf_clearance: Option<String>,
) -> AppResult<GggAuthStatus> {
    auth.connect_manual_session(
        &app,
        &db,
        &ggg_client,
        &limiter,
        ManualSessionInput {
            account_name: &account_name,
            poesessid: &poesessid,
            cf_clearance: cf_clearance.as_deref(),
        },
    )
    .await
}

#[tauri::command]
pub async fn auth_capture_login_now(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
) -> AppResult<GggAuthStatus> {
    auth.capture_from_login_window_now(&app, &db, &ggg_client, &limiter)
        .await
}

#[tauri::command]
pub async fn auth_verify_session(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
) -> AppResult<GggAuthStatus> {
    auth.verify_session(&app, &db, &ggg_client, &limiter).await
}

#[tauri::command]
pub fn auth_update_account_name(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    account_name: String,
) -> AppResult<GggAuthStatus> {
    auth.update_account_name_override(&app, &db, &account_name)
}

#[tauri::command]
pub fn auth_disconnect(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
) -> AppResult<GggAuthStatus> {
    auth.disconnect(&app, &db)
}

// ---------------------------------------------------------------------------
// Merchant History & Purchase Ledger Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn merchant_get_budget(
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    merchant: State<'_, MerchantService>,
    league: String,
) -> AppResult<MerchantBudgetStatus> {
    merchant.get_budget_status(&db, &auth, &league)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn merchant_sync_sales(
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    economy: State<'_, EconomyService>,
    merchant: State<'_, MerchantService>,
    league: String,
    is_auto: Option<bool>,
) -> AppResult<MerchantSyncResult> {
    merchant
        .sync_sales(
            &db,
            &auth,
            &ggg_client,
            &limiter,
            &economy,
            &league,
            is_auto.unwrap_or(false),
        )
        .await
}

#[tauri::command]
pub fn merchant_list_trades(
    db: State<'_, Database>,
    filter: Option<MerchantTradeFilter>,
) -> AppResult<Vec<MerchantTradeRecord>> {
    db.list_merchant_trades(&filter.unwrap_or_default())
}

#[tauri::command]
pub async fn merchant_add_purchase(
    db: State<'_, Database>,
    economy: State<'_, EconomyService>,
    merchant: State<'_, MerchantService>,
    input: AddPurchaseInput,
) -> AppResult<MerchantTradeRecord> {
    merchant.add_purchase(&db, &economy, input).await
}

#[tauri::command]
pub async fn merchant_update_trade(
    db: State<'_, Database>,
    economy: State<'_, EconomyService>,
    merchant: State<'_, MerchantService>,
    input: UpdateTradeInput,
) -> AppResult<MerchantTradeRecord> {
    merchant.update_trade(&db, &economy, input).await
}

#[tauri::command]
pub fn merchant_delete_trade(db: State<'_, Database>, id: i64) -> AppResult<()> {
    db.delete_merchant_trade(id)
}

#[tauri::command]
pub fn merchant_toggle_reviewed(
    db: State<'_, Database>,
    id: i64,
    reviewed: bool,
) -> AppResult<()> {
    db.set_merchant_trade_reviewed(id, reviewed)
}

#[tauri::command]
pub async fn merchant_get_analytics(
    db: State<'_, Database>,
    economy: State<'_, EconomyService>,
    merchant: State<'_, MerchantService>,
    league: String,
) -> AppResult<MerchantAnalytics> {
    merchant.get_analytics(&db, &economy, &league).await
}

#[tauri::command]
pub fn merchant_export_csv(
    db: State<'_, Database>,
    merchant: State<'_, MerchantService>,
    filter: Option<MerchantTradeFilter>,
) -> AppResult<String> {
    merchant.export_csv(&db, &filter.unwrap_or_default())
}

#[tauri::command]
pub fn clipboard_parse_current_item(raw_text: Option<String>) -> AppResult<RichItemMetadata> {
    let text = match raw_text.filter(|s| !s.trim().is_empty()) {
        Some(t) => t,
        None => {
            let owned = crate::win32::is_current_process_foreground()
                || crate::win32::query_game_window_state().in_foreground();
            if !owned {
                return Err(AppError::InvalidInput(
                    "Focus ExileVault II or Path of Exile 2 before reading the clipboard."
                        .to_string(),
                ));
            }
            read_clipboard_text()?
        }
    };
    parse_poe2_clipboard_item(&text)
}

#[tauri::command]
pub fn close_purchase_capture(app: AppHandle, refocus_game: Option<bool>) -> AppResult<()> {
    close_purchase_capture_in_hud(&app, refocus_game.unwrap_or(true))
}

// ---------------------------------------------------------------------------
// Stash Tracker & Click-Through In-Game Stash Slot Overlay Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn stash_get_setup(db: State<'_, Database>, league: String) -> AppResult<StashSetupConfig> {
    db.get_stash_setup_config(&league)
}

#[tauri::command]
pub fn stash_save_setup(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    config: StashSetupConfig,
) -> AppResult<StashSetupConfig> {
    stash.save_setup(&app, &db, config)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn stash_sync_now(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    economy: State<'_, EconomyService>,
    stash: State<'_, StashService>,
    league: String,
    mark_as_baseline: Option<bool>,
) -> AppResult<StashSnapshotDetail> {
    stash
        .sync_snapshot(
            &app,
            &db,
            &auth,
            &ggg_client,
            &limiter,
            &economy,
            &league,
            mark_as_baseline.unwrap_or(false),
        )
        .await
}

#[tauri::command]
pub fn stash_list_snapshots(
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    limit: Option<usize>,
) -> AppResult<Vec<StashSnapshotSummary>> {
    stash.list_snapshots_filtered(&db, &league, limit.unwrap_or(50))
}

#[tauri::command]
pub fn stash_get_snapshot_detail(
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    snapshot_id: i64,
) -> AppResult<StashSnapshotDetail> {
    stash.get_snapshot_detail(&db, snapshot_id)
}

#[tauri::command]
pub fn stash_delete_snapshot(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    snapshot_id: i64,
) -> AppResult<()> {
    db.delete_stash_snapshot(snapshot_id)?;
    let _ = stash.emit_overlay_payload(&app, &db, &league);
    Ok(())
}

#[tauri::command]
pub fn stash_set_session_baseline(
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    snapshot_id: i64,
) -> AppResult<StashSessionDelta> {
    db.set_stash_session_baseline(&league, snapshot_id)?;
    stash.get_session_delta(&db, &league)
}

#[tauri::command]
pub fn stash_get_session_delta(
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
) -> AppResult<StashSessionDelta> {
    stash.get_session_delta(&db, &league)
}

#[tauri::command]
pub fn stash_scan_clipboard_item(
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    tab_name: Option<String>,
    raw_text: Option<String>,
) -> AppResult<StashClipboardItemRecord> {
    let text = match raw_text.filter(|s| !s.trim().is_empty()) {
        Some(t) => t,
        None => {
            let owned = crate::win32::is_current_process_foreground()
                || crate::win32::query_game_window_state().in_foreground();
            if !owned {
                return Err(AppError::InvalidInput(
                    "Focus ExileVault II or Path of Exile 2 before scanning the clipboard."
                        .to_string(),
                ));
            }
            read_clipboard_text()?
        }
    };
    stash.scan_clipboard_text(&db, &league, tab_name.as_deref(), &text)
}

#[tauri::command]
pub fn stash_list_clipboard_items(
    db: State<'_, Database>,
    league: String,
) -> AppResult<Vec<StashClipboardItemRecord>> {
    db.list_stash_clipboard_items(&league)
}

#[tauri::command]
pub fn stash_delete_clipboard_item(db: State<'_, Database>, id: i64) -> AppResult<()> {
    db.delete_stash_clipboard_item(id)
}

#[tauri::command]
pub fn stash_get_overlay_payload(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
) -> AppResult<StashOverlayPayload> {
    let payload = stash.build_overlay_payload(&app, &db, &league)?;
    if payload.economy_updated_at.is_none() || payload.divine_to_exalt <= 0.0 {
        StashService::warm_overlay_economy_async(app.clone(), league.clone());
    }
    stash.ensure_tab_economy_warm_async(app, &db, &league, payload.active_tab.as_deref());
    Ok(payload)
}

#[tauri::command]
pub fn stash_set_overlay_visible(app: AppHandle, visible: bool) -> AppResult<bool> {
    set_stash_overlay_visible_internal(&app, visible)
}

#[tauri::command]
pub fn stash_set_calibration_mode(app: AppHandle, enabled: bool) -> AppResult<bool> {
    set_stash_calibration_mode_internal(&app, enabled)
}

#[tauri::command]
pub fn stash_save_calibration(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    calibration: StashOverlayCalibration,
) -> AppResult<StashOverlayCalibration> {
    let saved = stash.save_calibration(&app, &db, &league, calibration)?;
    // Automatically exit calibration mode and restore 100% click-through!
    let _ = set_stash_calibration_mode_internal(&app, false);
    Ok(saved)
}

#[tauri::command]
pub fn stash_set_active_overlay_tab(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    state: State<'_, OverlayRuntimeState>,
    league: String,
    tab_name: String,
    sub_tab: Option<String>,
) -> AppResult<StashOverlayPayload> {
    {
        let mut guard = state
            .active_stash_overlay_tab
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        *guard = if tab_name.trim().is_empty() {
            None
        } else {
            Some(tab_name.trim().to_string())
        };
    }
    if let Ok(mut sub_g) = state.active_stash_overlay_sub_tab.lock() {
        *sub_g = sub_tab
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    let in_cal = state
        .stash_calibration_mode
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    if !in_cal {
        if let Ok(mut own) = state.auto_detect_owns_visibility.lock() {
            *own = false;
        }
        if let Ok(mut until) = state.manual_override_until.lock() {
            *until = unix_timestamp() + MANUAL_OVERRIDE_PAUSE_SECS;
        }
    }
    stash.emit_overlay_payload(&app, &db, &league)
}

#[tauri::command]
pub fn stash_cycle_overlay_tab(app: AppHandle, delta: i32) -> AppResult<()> {
    cycle_stash_overlay_tab_internal(&app, delta)
}

#[tauri::command]
pub fn stash_cycle_overlay_sub_tab(app: AppHandle) -> AppResult<()> {
    cycle_stash_overlay_sub_tab_internal(&app)
}

#[tauri::command]
pub fn stash_cycle_overlay_currency(app: AppHandle) -> AppResult<()> {
    cycle_stash_overlay_currency_internal(&app)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn stash_set_overlay_display_options(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    state: State<'_, OverlayRuntimeState>,
    league: String,
    currency_mode: Option<String>,
    price_basis: Option<String>,
    auto_detect: Option<bool>,
) -> AppResult<StashOverlayPayload> {
    let mut setup = db.get_stash_setup_config(&league)?;
    if let Some(mode) = currency_mode {
        setup.overlay_currency_mode = mode;
    }
    if let Some(basis) = price_basis {
        setup.overlay_price_basis = basis;
    }
    if let Some(ad) = auto_detect {
        setup.stash_auto_detect = ad;
        if ad {
            if let Ok(mut until) = state.manual_override_until.lock() {
                *until = 0;
            }
        }
    }
    let _ = stash.save_setup(&app, &db, setup)?;
    stash.build_overlay_payload(&app, &db, &league)
}

#[tauri::command]
pub fn stash_save_layout_override(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    override_record: StashLayoutOverrideRecord,
) -> AppResult<StashOverlayPayload> {
    stash.save_layout_override(&app, &db, &league, override_record)
}

#[tauri::command]
pub fn stash_reset_layout_overrides(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    tab_key: String,
) -> AppResult<StashOverlayPayload> {
    stash.reset_layout_overrides(&app, &db, &league, &tab_key)
}

#[tauri::command]
pub fn stash_get_detector_diagnostics(
    app: AppHandle,
    db: State<'_, Database>,
    calibration_override: Option<StashOverlayCalibration>,
) -> AppResult<TabDetectorDiagnostics> {
    evaluate_diagnostics_snapshot(&app, &db, calibration_override)
}

#[tauri::command]
pub fn stash_capture_live_fingerprint(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    tab_key: String,
    calibration_override: Option<StashOverlayCalibration>,
) -> AppResult<CapturedFingerprintResult> {
    capture_live_tab_fingerprint(&app, &db, &stash, &league, &tab_key, calibration_override)
}

#[tauri::command]
pub fn stash_delete_live_fingerprint(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    resolution_key: Option<String>,
    tab_key: String,
) -> AppResult<Vec<String>> {
    db.delete_stash_tab_fingerprint(resolution_key.as_deref(), &tab_key)?;
    let payload = stash.emit_overlay_payload(&app, &db, &league)?;
    Ok(payload.auto_detect.custom_fingerprint_tabs)
}

#[tauri::command]
pub fn stash_set_calibration_draft(
    state: State<'_, OverlayRuntimeState>,
    calibration: Option<StashOverlayCalibration>,
) -> AppResult<()> {
    let mut guard = state
        .calibration_draft
        .lock()
        .map_err(|e| AppError::StateLock(e.to_string()))?;
    *guard = calibration;
    Ok(())
}

#[tauri::command]
pub async fn stash_auto_calibrate(
    app: AppHandle,
    league: String,
) -> AppResult<AutoCalibrationResult> {
    auto_calibrate_stash_pane(app, league).await
}

#[tauri::command]
pub fn stash_capture_negative_fingerprint(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    label: Option<String>,
    calibration_override: Option<StashOverlayCalibration>,
) -> AppResult<CapturedNegativeFingerprintResult> {
    capture_negative_stash_fingerprint(
        &app,
        &db,
        &stash,
        &league,
        label.as_deref(),
        calibration_override,
    )
}

#[tauri::command]
pub fn stash_clear_negative_fingerprints(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    resolution_key: Option<String>,
) -> AppResult<usize> {
    clear_negative_stash_fingerprints(&app, &db, &stash, &league, resolution_key.as_deref())
}

#[tauri::command]
pub fn stash_save_tab_micro_offset(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    offset: StashTabMicroOffset,
) -> AppResult<StashOverlayPayload> {
    stash.save_tab_micro_offset(&app, &db, &league, offset)
}

#[tauri::command]
pub fn stash_reset_tab_micro_offset(
    app: AppHandle,
    db: State<'_, Database>,
    stash: State<'_, StashService>,
    league: String,
    resolution_key: String,
    tab_key: String,
) -> AppResult<StashOverlayPayload> {
    stash.reset_tab_micro_offset(&app, &db, &league, &resolution_key, &tab_key)
}
