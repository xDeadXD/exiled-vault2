use tauri::{AppHandle, State};

use crate::auth::AuthService;
use crate::clipboard::{read_clipboard_text, write_clipboard_text};
use crate::db::{Database, PriceCheckHistoryRecord};
use crate::economy::EconomyService;
use crate::error::AppResult;
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::trade::search::{PriceCheckSearchRequest, PriceCheckSearchResponse};
use crate::trade::static_data::TradeStaticStatus;
use crate::trade::{open_trade2_url_in_browser, QuickPriceCheckResult, TradeService};
use crate::waystone::WaystoneService;

#[tauri::command]
pub fn trade_get_static_status(
    db: State<'_, Database>,
    trade: State<'_, TradeService>,
) -> AppResult<TradeStaticStatus> {
    trade.get_static_status(&db)
}

#[tauri::command]
pub async fn trade_sync_static_data(
    db: State<'_, Database>,
    trade: State<'_, TradeService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    force: Option<bool>,
) -> AppResult<TradeStaticStatus> {
    let compiled = trade
        .ensure_static_data(&db, &ggg_client, &limiter, force.unwrap_or(false))
        .await?;
    Ok(compiled.status())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn price_check_parse_item(
    db: State<'_, Database>,
    trade: State<'_, TradeService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    economy: State<'_, EconomyService>,
    waystone: State<'_, WaystoneService>,
    auth: State<'_, AuthService>,
    league: String,
    raw_text: Option<String>,
) -> AppResult<QuickPriceCheckResult> {
    let text = match raw_text.filter(|s| !s.trim().is_empty()) {
        Some(t) => t,
        None => read_clipboard_text()?,
    };
    trade
        .quick_parse_and_value(&db, &ggg_client, &limiter, &economy, &waystone, &auth, &league, &text)
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn price_check_search(
    app: AppHandle,
    db: State<'_, Database>,
    auth: State<'_, AuthService>,
    trade: State<'_, TradeService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    economy: State<'_, EconomyService>,
    request: PriceCheckSearchRequest,
) -> AppResult<PriceCheckSearchResponse> {
    trade
        .execute_search(&app, &db, &auth, &ggg_client, &limiter, &economy, request)
        .await
}

#[tauri::command]
pub fn price_check_cancel_search(trade: State<'_, TradeService>) -> AppResult<()> {
    trade.cancel_active_search();
    Ok(())
}

#[tauri::command]
pub async fn trade_get_rate_limit_wait(
    limiter: State<'_, GggRateLimiter>,
    scope: Option<String>,
) -> AppResult<u64> {
    let target = scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("trade2:search");
    Ok(limiter.peek_wait_secs(target).await)
}

#[tauri::command]
pub fn price_check_list_history(
    db: State<'_, Database>,
    league: Option<String>,
    search: Option<String>,
    limit: Option<usize>,
) -> AppResult<Vec<PriceCheckHistoryRecord>> {
    db.list_price_check_history(league.as_deref(), search.as_deref(), limit.unwrap_or(200))
}

#[tauri::command]
pub fn price_check_delete_history(db: State<'_, Database>, id: i64) -> AppResult<()> {
    db.delete_price_check_history(id)
}

#[tauri::command]
pub fn price_check_clear_history(
    db: State<'_, Database>,
    league: Option<String>,
) -> AppResult<()> {
    db.clear_price_check_history(league.as_deref())
}

#[tauri::command]
pub fn clipboard_write_text(text: String) -> AppResult<()> {
    write_clipboard_text(&text)
}

#[tauri::command]
pub fn trade_open_url(url: String) -> AppResult<()> {
    open_trade2_url_in_browser(&url)
}
