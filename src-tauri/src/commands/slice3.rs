use tauri::{AppHandle, State};

use crate::auth::AuthService;
use crate::clipboard::{write_clipboard_text, ClientLocale, ClipboardOwner};
use crate::db::{Database, PriceCheckHistoryRecord};
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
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
    locale: Option<String>,
) -> AppResult<TradeStaticStatus> {
    let loc = locale
        .as_deref()
        .and_then(ClientLocale::from_code)
        .unwrap_or(ClientLocale::En);
    trade.get_static_status_for_locale(&db, loc)
}

#[tauri::command]
pub async fn trade_sync_static_data(
    db: State<'_, Database>,
    trade: State<'_, TradeService>,
    ggg_client: State<'_, GggHttpClient>,
    limiter: State<'_, GggRateLimiter>,
    force: Option<bool>,
    locale: Option<String>,
) -> AppResult<TradeStaticStatus> {
    let loc = locale
        .as_deref()
        .and_then(ClientLocale::from_code)
        .unwrap_or(ClientLocale::En);
    let compiled = trade
        .ensure_static_data_for_locale(&db, &ggg_client, &limiter, loc, force.unwrap_or(false))
        .await?;
    Ok(compiled.status())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn price_check_parse_item(
    app: AppHandle,
    window: tauri::Window,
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
    let text = raw_text
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            AppError::InvalidInput(
                "No item text provided. Hover an item in Path of Exile 2 and press Ctrl+D, or paste item text below."
                    .to_string(),
            )
        })?;
    let result = trade
        .quick_parse_and_value(&db, &ggg_client, &limiter, &economy, &waystone, &auth, &league, &text)
        .await?;

    // Progressive non-blocking background warm when an Unidentified Unique picker opens:
    // returns immediately available manifest/cached artwork first, then emits
    // `price-check-candidates-updated` strictly to the requesting window once Scout warms.
    if result.parsed_item.rarity.eq_ignore_ascii_case("Unique")
        && result.parsed_item.unidentified
        && result.unidentified_unique_candidates.len() > 1
    {
        let priority_cat = crate::trade::infer_poe2scout_unique_category(
            result.parsed_item.trade_category.as_deref().or_else(|| {
                result
                    .unidentified_unique_candidates
                    .first()
                    .map(|c| c.trade_category.as_str())
            }),
            &result.parsed_item.item_class,
        );
        trade.spawn_league_unique_icon_warm(
            app,
            league,
            priority_cat,
            Some((
                window.label().to_string(),
                result.request_id.clone(),
                result.source_locale,
                result.unidentified_unique_candidates.clone(),
            )),
        );
    }

    Ok(result)
}

#[tauri::command]
pub fn price_check_build_complex_query_json(
    db: State<'_, Database>,
    trade: State<'_, TradeService>,
    request: PriceCheckSearchRequest,
) -> AppResult<String> {
    trade.build_complex_query_export_json(&db, &request)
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
pub fn clipboard_write_text(window: tauri::Window, text: String) -> AppResult<()> {
    write_clipboard_text(ClipboardOwner::from_window(&window)?, &text)
}

#[tauri::command]
pub fn trade_open_url(url: String) -> AppResult<()> {
    open_trade2_url_in_browser(&url)
}
