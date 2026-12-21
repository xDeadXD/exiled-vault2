use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::auth::AuthService;
use crate::db::{
    Database, LiveSearchAlertRecord, SaveQueryInput, SavedQueryFolderRecord, SavedQueryRecord,
};
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::hotkeys::close_price_check_in_hud;
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::trade::live_search::{LiveSearchManager, LiveSearchSubscriptionState};
use crate::trade::query_builder::{
    auto_relax_query, AutoRelaxResult, ComplexQueryDocument, ComplexQuerySearchRequest,
    ComplexQuerySearchResponse,
};
use crate::trade::static_data::TradeCatalogPayload;
use crate::trade::TradeService;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenComplexQueryEventPayload {
    pub query_json: String,
    pub suggested_name: Option<String>,
    pub source_locale: Option<String>,
    pub league: Option<String>,
}

// ---------------------------------------------------------------------------
// Catalog, Execution, Auto-Relax, Raw JSON & Price Check Handoff
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn trade_get_catalog(
    db: State<'_, Database>,
    trade: State<'_, TradeService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    force: Option<bool>,
    locale: Option<String>,
) -> AppResult<TradeCatalogPayload> {
    let loc = locale
        .as_deref()
        .and_then(crate::clipboard::ClientLocale::from_code)
        .unwrap_or(crate::clipboard::ClientLocale::En);
    trade
        .get_catalog_for_locale(&db, &ggg_client, &limiter, loc, force.unwrap_or(false))
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn query_execute_complex(
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    trade: State<'_, TradeService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    economy: State<'_, EconomyService>,
    request: ComplexQuerySearchRequest,
) -> AppResult<ComplexQuerySearchResponse> {
    trade
        .execute_complex_query(&db, &auth, &ggg_client, &limiter, &economy, request)
        .await
}

#[tauri::command]
pub fn query_auto_relax_preview(
    query: ComplexQueryDocument,
    relax_pct: Option<f64>,
) -> AutoRelaxResult {
    auto_relax_query(&query, relax_pct.unwrap_or(10.0))
}

#[tauri::command]
pub fn query_import_raw_json(raw_json: String) -> AppResult<ComplexQueryDocument> {
    ComplexQueryDocument::from_trade2_json(&raw_json)
}

#[tauri::command]
pub fn query_export_raw_json(query: ComplexQueryDocument) -> AppResult<String> {
    let payload = query.to_trade2_payload();
    Ok(serde_json::to_string_pretty(&payload)?)
}

/// Hands off a Price Check's `query_json` from the HUD or Main window directly into the
/// Complex Query Builder screen, closing any active HUD Price Check popup and focusing `main`.
#[tauri::command]
pub fn open_complex_query_with_json(
    app: AppHandle,
    query_json: String,
    suggested_name: Option<String>,
    source_locale: Option<String>,
    league: Option<String>,
) -> AppResult<()> {
    // Validate JSON (plain or versioned local envelope) before transitioning windows
    let (_, meta) = crate::trade::query_builder::unwrap_local_query_envelope(&query_json)?;
    let _ = close_price_check_in_hud(&app, false);

    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }

    let resolved_locale = source_locale
        .or_else(|| (!meta.legacy_unscoped).then(|| meta.source_locale.as_str().to_string()));
    let resolved_league = league.or(meta.league);
    let payload = OpenComplexQueryEventPayload {
        query_json,
        suggested_name,
        source_locale: resolved_locale,
        league: resolved_league,
    };
    let _ = app.emit("open-complex-query", &payload);
    Ok(())
}

// ---------------------------------------------------------------------------
// Saved Query Folders & Saved Queries CRUD (with Running Live Auto-Restart)
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn query_list_folders(db: State<'_, Database>) -> AppResult<Vec<SavedQueryFolderRecord>> {
    db.list_saved_query_folders()
}

#[tauri::command]
pub fn query_create_folder(
    db: State<'_, Database>,
    name: String,
) -> AppResult<SavedQueryFolderRecord> {
    db.create_saved_query_folder(&name)
}

#[tauri::command]
pub fn query_rename_folder(
    db: State<'_, Database>,
    folder_id: i64,
    name: String,
) -> AppResult<SavedQueryFolderRecord> {
    db.rename_saved_query_folder(folder_id, &name)
}

#[tauri::command]
pub fn query_delete_folder(db: State<'_, Database>, folder_id: i64) -> AppResult<()> {
    db.delete_saved_query_folder(folder_id)
}

#[tauri::command]
pub fn query_list_saved(
    db: State<'_, Database>,
    league: Option<String>,
) -> AppResult<Vec<SavedQueryRecord>> {
    db.list_saved_queries(league.as_deref())
}

/// Saves a query to SQLite. If the saved query currently has an active Live Search running,
/// automatically restarts its subscription so it tracks the updated `query_json` & new `queryId`.
#[tauri::command]
pub async fn query_save(
    app: AppHandle,
    db: State<'_, Database>,
    live: State<'_, LiveSearchManager>,
    input: SaveQueryInput,
) -> AppResult<SavedQueryRecord> {
    // Validate query JSON before saving
    let _ = ComplexQueryDocument::from_trade2_json(&input.query_json)?;
    let saved = db.save_query(&input)?;

    if live.is_running(saved.id).await {
        let _ = live.start_subscription(app, saved.clone()).await;
    }

    Ok(saved)
}

#[tauri::command]
pub fn query_duplicate(db: State<'_, Database>, id: i64) -> AppResult<SavedQueryRecord> {
    db.duplicate_saved_query(id)
}

#[tauri::command]
pub async fn query_delete(
    app: AppHandle,
    db: State<'_, Database>,
    live: State<'_, LiveSearchManager>,
    id: i64,
) -> AppResult<()> {
    let _ = live.stop_subscription(&app, id).await;
    live.remove_query_status(id);
    db.delete_saved_query(id)
}

// ---------------------------------------------------------------------------
// WebSocket Live Search & Live Search Alerts
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn live_search_start(
    app: AppHandle,
    db: State<'_, Database>,
    live: State<'_, LiveSearchManager>,
    query_id: i64,
) -> AppResult<LiveSearchSubscriptionState> {
    let updated = db.update_saved_query_live_flags(query_id, Some(true), None, None)?;
    live.start_subscription(app, updated).await
}

#[tauri::command]
pub async fn live_search_stop(
    app: AppHandle,
    db: State<'_, Database>,
    live: State<'_, LiveSearchManager>,
    query_id: i64,
) -> AppResult<Option<LiveSearchSubscriptionState>> {
    let _ = db.update_saved_query_live_flags(query_id, Some(false), None, None);
    live.stop_subscription(&app, query_id).await
}

#[tauri::command]
pub async fn live_search_stop_all(
    app: AppHandle,
    live: State<'_, LiveSearchManager>,
) -> AppResult<()> {
    live.stop_all(Some(&app)).await;
    Ok(())
}

#[tauri::command]
pub async fn live_search_get_statuses(
    live: State<'_, LiveSearchManager>,
) -> AppResult<Vec<LiveSearchSubscriptionState>> {
    Ok(live.get_statuses().await)
}

/// Toggles opt-in Polite REST Polling Fallback (45s) on a saved query. If `start_now` is true
/// or the query is currently running, restarts the subscription cleanly in the requested mode.
#[tauri::command]
pub async fn live_search_set_poll_fallback(
    app: AppHandle,
    db: State<'_, Database>,
    live: State<'_, LiveSearchManager>,
    query_id: i64,
    enabled: bool,
    start_now: Option<bool>,
) -> AppResult<SavedQueryRecord> {
    let updated = db.update_saved_query_live_flags(query_id, None, None, Some(enabled))?;
    if start_now.unwrap_or(false) || live.is_running(query_id).await {
        let _ = db.update_saved_query_live_flags(query_id, Some(true), None, Some(enabled));
        let refreshed = db
            .get_saved_query(query_id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Saved query #{query_id} not found.")))?;
        let _ = live.start_subscription(app, refreshed.clone()).await?;
        return Ok(refreshed);
    }
    Ok(updated)
}

/// Resumes all saved queries for `league` whose `live_enabled` flag is persisted as `true`,
/// strictly honoring the 5-subscription concurrency cap (never auto-runs silently on boot).
#[tauri::command]
pub async fn live_search_resume_enabled(
    app: AppHandle,
    db: State<'_, Database>,
    live: State<'_, LiveSearchManager>,
    league: String,
) -> AppResult<Vec<LiveSearchSubscriptionState>> {
    let queries = db.list_saved_queries(Some(&league))?;
    let mut started = Vec::new();
    for q in queries.into_iter().filter(|q| q.live_enabled).take(5) {
        match live.start_subscription(app.clone(), q).await {
            Ok(st) => started.push(st),
            Err(_) => break,
        }
    }
    Ok(started)
}

#[tauri::command]
pub fn live_alerts_list(
    db: State<'_, Database>,
    league: Option<String>,
    limit: Option<usize>,
) -> AppResult<Vec<LiveSearchAlertRecord>> {
    db.list_live_search_alerts(league.as_deref(), limit.unwrap_or(200))
}

#[tauri::command]
pub fn live_alerts_mark_seen(
    db: State<'_, Database>,
    alert_id: Option<i64>,
    league: Option<String>,
) -> AppResult<()> {
    db.mark_live_alerts_seen(alert_id, league.as_deref())
}

#[tauri::command]
pub fn live_alerts_delete(db: State<'_, Database>, alert_id: i64) -> AppResult<()> {
    db.delete_live_search_alert(alert_id)
}

#[tauri::command]
pub fn live_alerts_clear(db: State<'_, Database>, league: Option<String>) -> AppResult<()> {
    db.clear_live_search_alerts(league.as_deref())
}
