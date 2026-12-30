use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, COOKIE, ORIGIN, USER_AGENT};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tracing::{debug, info, warn};

use crate::auth::AuthService;
use crate::db::{unix_timestamp, Database, NewLiveSearchAlert, SavedQueryRecord};
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::net::USER_AGENT as APP_USER_AGENT;
use crate::trade::load_rates_and_currency_map;
use crate::trade::query_builder::{compute_listing_weighted_score, ComplexQueryDocument};
use crate::trade::search::{
    build_trade2_public_url, encode_path_segment, parse_trade2_listing_row,
};

/// Hard concurrency cap for simultaneous live searches (WebSocket or polite REST polling).
pub const MAX_ACTIVE_LIVE_SEARCHES: usize = 5;

/// Debounce window for batching bursty incoming `{"new": [...]}` WebSocket IDs into chunked fetches.
pub const FETCH_DEBOUNCE_MS: u64 = 600;

/// Minimum interval (seconds) for opt-in polite REST polling fallback (+ 0..=5s jitter).
pub const POLITE_POLL_MIN_SECS: u64 = 45;

/// Maximum newly listed items fetched per polite REST polling tick.
const POLITE_POLL_MAX_NEW_PER_TICK: usize = 5;

/// Maximum consecutive transient reconnect failures before halting cleanly (zero infinite spam).
const MAX_TRANSIENT_RECONNECTS: u32 = 6;

const GGG_ORIGIN: &str = "https://www.pathofexile.com";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LiveSearchStatusCode {
    Connecting,
    Connected,
    Reconnecting,
    Polling,
    AuthRequired,
    CloudflareBlocked,
    RateLimited,
    Error,
    Stopped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSearchSubscriptionState {
    pub query_id: i64,
    pub query_name: String,
    pub league: String,
    pub mode: String, // "websocket" | "polling"
    pub status: LiveSearchStatusCode,
    pub status_code_label: String, // "CONNECTING" | "LIVE" | "POLLING" | "AUTH_REQUIRED" | "CLOUDFLARE_BLOCKED" | "RATE_LIMITED" | "RECONNECTING" | "ERROR" | "STOPPED"
    pub message: Option<String>,
    pub trade_query_id: Option<String>,
    pub trade_url: Option<String>,
    pub alerts_count: u64,
    pub reconnect_attempt: u32,
    pub poll_fallback_enabled: bool,
    pub sound_enabled: bool,
    pub updated_at: i64,
}

impl LiveSearchSubscriptionState {
    fn new(query: &SavedQueryRecord, mode: &str, status: LiveSearchStatusCode) -> Self {
        Self {
            query_id: query.id,
            query_name: query.name.clone(),
            league: query.league.clone(),
            mode: mode.to_string(),
            status,
            status_code_label: status_label(status).to_string(),
            message: None,
            trade_query_id: None,
            trade_url: None,
            alerts_count: 0,
            reconnect_attempt: 0,
            poll_fallback_enabled: query.poll_fallback_enabled,
            sound_enabled: query.sound_enabled,
            updated_at: unix_timestamp(),
        }
    }
}

pub fn status_label(status: LiveSearchStatusCode) -> &'static str {
    match status {
        LiveSearchStatusCode::Connecting => "CONNECTING",
        LiveSearchStatusCode::Connected => "LIVE",
        LiveSearchStatusCode::Reconnecting => "RECONNECTING",
        LiveSearchStatusCode::Polling => "POLLING",
        LiveSearchStatusCode::AuthRequired => "AUTH_REQUIRED",
        LiveSearchStatusCode::CloudflareBlocked => "CLOUDFLARE_BLOCKED",
        LiveSearchStatusCode::RateLimited => "RATE_LIMITED",
        LiveSearchStatusCode::Error => "ERROR",
        LiveSearchStatusCode::Stopped => "STOPPED",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveWsFrame {
    Auth { authenticated: bool },
    NewIds(Vec<String>),
    ApiError(String),
    Ignored,
}

/// Parses an incoming text frame from `wss://www.pathofexile.com/api/trade2/live/poe2/...`.
pub fn parse_live_ws_frame(raw_text: &str) -> LiveWsFrame {
    let Ok(val) = serde_json::from_str::<Value>(raw_text) else {
        return LiveWsFrame::Ignored;
    };
    if let Some(auth) = val.get("auth").and_then(Value::as_bool) {
        return LiveWsFrame::Auth {
            authenticated: auth,
        };
    }
    if let Some(arr) = val.get("new").and_then(Value::as_array) {
        let ids: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if !ids.is_empty() {
            return LiveWsFrame::NewIds(ids);
        }
    }
    if let Some(err_str) = val
        .get("error")
        .and_then(|e| e.as_str().or_else(|| e.get("message").and_then(Value::as_str)))
    {
        return LiveWsFrame::ApiError(err_str.to_string());
    }
    LiveWsFrame::Ignored
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeErrorKind {
    AuthRequired,
    CloudflareBlocked,
    RateLimited { retry_after_secs: u64 },
    Transient,
}

/// Classifies an HTTP status returned during WebSocket upgrade or search handshake.
/// Strictly guarantees HTTP `401` (`AuthRequired`) and `403` (`CloudflareBlocked`) halt with ZERO retries.
pub fn classify_ws_http_status(status: u16, retry_after_secs: Option<u64>) -> HandshakeErrorKind {
    match status {
        401 => HandshakeErrorKind::AuthRequired,
        403 => HandshakeErrorKind::CloudflareBlocked,
        429 => HandshakeErrorKind::RateLimited {
            retry_after_secs: retry_after_secs.unwrap_or(30).max(30),
        },
        _ => HandshakeErrorKind::Transient,
    }
}

/// Computes exponential backoff with deterministic jitter for transient WebSocket drops:
/// `min(60_000, 2_000 * 2^attempt) + jitter(0..=1_500)` ms.
pub fn compute_reconnect_backoff_ms(attempt: u32, jitter_seed: u64) -> u64 {
    let exp = attempt.min(6);
    let base = (2_000u64).saturating_mul(1u64 << exp).min(60_000);
    let jitter = (jitter_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407)
        >> 33)
        % 1_501;
    base.saturating_add(jitter)
}

fn current_jitter_seed(query_id: i64, attempt: u32) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos ^ ((query_id as u64).wrapping_mul(0x9E3779B97F4A7C15)) ^ (attempt as u64)
}

/// Builds a RFC 6455 WebSocket upgrade request preserving `Host` & `Sec-WebSocket-*` headers
/// via `IntoClientRequest::into_client_request()`, enforcing exact-origin `wss://www.pathofexile.com`
/// binding before attaching `Cookie`, `User-Agent`, and `Origin`.
pub fn build_live_ws_request(
    ws_url: &str,
    cookie_header: &str,
) -> AppResult<tokio_tungstenite::tungstenite::http::Request<()>> {
    let parsed = url::Url::parse(ws_url)
        .map_err(|e| AppError::InvalidInput(format!("Invalid WebSocket URL '{ws_url}': {e}")))?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if parsed.scheme() != "wss"
        || host != "www.pathofexile.com"
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !parsed.path().starts_with("/api/trade2/live/poe2/")
        || parsed.path().contains("..")
    {
        return Err(AppError::InvalidInput(format!(
            "Blocked unapproved WebSocket Live Search URL '{ws_url}'."
        )));
    }

    let mut req = ws_url
        .into_client_request()
        .map_err(|e| AppError::InvalidInput(format!("Invalid WebSocket URL '{ws_url}': {e}")))?;

    let cookie_val = HeaderValue::from_str(cookie_header)
        .map_err(|e| AppError::InvalidInput(format!("Invalid Cookie header for WebSocket: {e}")))?;
    let ua_val = HeaderValue::from_static(APP_USER_AGENT);
    let origin_val = HeaderValue::from_static(GGG_ORIGIN);

    let headers = req.headers_mut();
    headers.insert(COOKIE, cookie_val);
    headers.insert(USER_AGENT, ua_val);
    headers.insert(ORIGIN, origin_val);
    Ok(req)
}

fn is_active_status(status: LiveSearchStatusCode) -> bool {
    matches!(
        status,
        LiveSearchStatusCode::Connecting
            | LiveSearchStatusCode::Connected
            | LiveSearchStatusCode::Reconnecting
            | LiveSearchStatusCode::Polling
            | LiveSearchStatusCode::RateLimited
    )
}

struct RunningSubscription {
    cancel_tx: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

/// Maximum listing IDs retained in memory per active live search subscription (FIFO eviction)
/// so 8+ hour live searches never leak memory unboundedly.
const MAX_KNOWN_LIVE_IDS: usize = 2_000;

struct BoundedIdSet {
    set: HashSet<String>,
    order: VecDeque<String>,
    cap: usize,
}

impl BoundedIdSet {
    fn new(cap: usize) -> Self {
        Self {
            set: HashSet::with_capacity(cap.min(256)),
            order: VecDeque::with_capacity(cap.min(256)),
            cap: cap.max(1),
        }
    }

    fn insert(&mut self, id: String) -> bool {
        if !self.set.insert(id.clone()) {
            return false;
        }
        self.order.push_back(id);
        while self.order.len() > self.cap {
            if let Some(evicted) = self.order.pop_front() {
                self.set.remove(&evicted);
            }
        }
        true
    }
}

#[derive(Default)]
struct LiveSearchInner {
    running: HashMap<i64, RunningSubscription>,
    statuses: HashMap<i64, LiveSearchSubscriptionState>,
}

#[derive(Clone, Default)]
pub struct LiveSearchManager {
    inner: Arc<Mutex<LiveSearchInner>>,
}

impl LiveSearchManager {
    fn lock_inner(&self) -> std::sync::MutexGuard<'_, LiveSearchInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns all tracked live search statuses sorted by query ID.
    pub async fn get_statuses(&self) -> Vec<LiveSearchSubscriptionState> {
        let guard = self.lock_inner();
        let mut out: Vec<LiveSearchSubscriptionState> = guard.statuses.values().cloned().collect();
        out.sort_by_key(|s| s.query_id);
        out
    }

    /// Returns whether a saved query currently has an active running task.
    pub async fn is_running(&self, query_id: i64) -> bool {
        let guard = self.lock_inner();
        guard
            .running
            .get(&query_id)
            .map(|r| !r.handle.is_finished())
            .unwrap_or(false)
    }

    /// Starts (or restarts if already running) a live search subscription for `saved_query`.
    /// Enforces the hard `MAX_ACTIVE_LIVE_SEARCHES` (5) concurrency cap across all active tasks.
    pub async fn start_subscription(
        &self,
        app: AppHandle,
        saved_query: SavedQueryRecord,
    ) -> AppResult<LiveSearchSubscriptionState> {
        // Validate query JSON & origin envelope up front before allocating a slot.
        // Live WebSocket streams are only verified on exact `https://www.pathofexile.com` (`en`).
        let (doc, origin_meta) =
            crate::trade::query_builder::unwrap_local_query_envelope(&saved_query.query_json)?;
        let origin = crate::clipboard::locales::global_trade2_search_origin_for_locale(
            origin_meta.source_locale,
        );
        if origin_meta.source_locale != crate::clipboard::ClientLocale::En
            || !origin.is_some_and(crate::net::ggg_client::is_www_session_origin)
        {
            return Err(AppError::InvalidInput(
                "Live Search is currently available for English global trade queries only."
                    .to_string(),
            ));
        }
        crate::trade::query_builder::validate_complex_query_document(&doc, None)?;
        let query_id = saved_query.id;

        // Prune finished handles and stop existing task for this query_id if already running.
        {
            let mut guard = self.lock_inner();
            guard.running.retain(|_, sub| !sub.handle.is_finished());

            if let Some(prev) = guard.running.remove(&query_id) {
                let _ = prev.cancel_tx.send(true);
                prev.handle.abort();
            }

            if guard.running.len() >= MAX_ACTIVE_LIVE_SEARCHES {
                return Err(AppError::InvalidInput(format!(
                    "Maximum of {MAX_ACTIVE_LIVE_SEARCHES} simultaneous live searches reached. Stop an active live search before starting another."
                )));
            }
        }

        let initial_mode = if saved_query.poll_fallback_enabled {
            "polling"
        } else {
            "websocket"
        };
        let initial_state = LiveSearchSubscriptionState::new(
            &saved_query,
            initial_mode,
            LiveSearchStatusCode::Connecting,
        );

        let (cancel_tx, cancel_rx) = watch::channel(false);
        let manager_clone = self.clone();
        let app_clone = app.clone();
        let query_clone = saved_query.clone();

        {
            let mut guard = self.lock_inner();
            guard.statuses.insert(query_id, initial_state.clone());
        }
        let _ = app.emit("live-search-status", &initial_state);

        let handle = tokio::spawn(async move {
            run_subscription_task(manager_clone, app_clone, query_clone, doc, cancel_rx).await;
        });

        {
            let mut guard = self.lock_inner();
            guard
                .running
                .insert(query_id, RunningSubscription { cancel_tx, handle });
        }

        Ok(initial_state)
    }

    /// Stops a single live search cleanly and emits `Stopped`.
    pub async fn stop_subscription(
        &self,
        app: &AppHandle,
        query_id: i64,
    ) -> AppResult<Option<LiveSearchSubscriptionState>> {
        let maybe_state = {
            let mut guard = self.lock_inner();
            if let Some(sub) = guard.running.remove(&query_id) {
                let _ = sub.cancel_tx.send(true);
                sub.handle.abort();
            }
            if let Some(st) = guard.statuses.get_mut(&query_id) {
                st.status = LiveSearchStatusCode::Stopped;
                st.status_code_label = status_label(LiveSearchStatusCode::Stopped).to_string();
                st.message = None;
                st.reconnect_attempt = 0;
                st.updated_at = unix_timestamp();
                Some(st.clone())
            } else {
                None
            }
        };

        if let Some(ref st) = maybe_state {
            let _ = app.emit("live-search-status", st);
        }
        Ok(maybe_state)
    }

    /// Removes a deleted saved query's status entry from memory so deleted queries don't accumulate.
    pub fn remove_query_status(&self, query_id: i64) {
        let mut guard = self.lock_inner();
        if let Some(sub) = guard.running.remove(&query_id) {
            let _ = sub.cancel_tx.send(true);
            sub.handle.abort();
        }
        guard.statuses.remove(&query_id);
    }

    /// Aborts every active WebSocket/polling task cleanly (called on user Stop All & app shutdown).
    pub async fn stop_all(&self, app: Option<&AppHandle>) {
        let stopped_states: Vec<LiveSearchSubscriptionState> = {
            let mut guard = self.lock_inner();
            for (_, sub) in guard.running.drain() {
                let _ = sub.cancel_tx.send(true);
                sub.handle.abort();
            }
            let mut updated = Vec::new();
            for st in guard.statuses.values_mut() {
                if is_active_status(st.status) {
                    st.status = LiveSearchStatusCode::Stopped;
                    st.status_code_label = status_label(LiveSearchStatusCode::Stopped).to_string();
                    st.message = None;
                    st.reconnect_attempt = 0;
                    st.updated_at = unix_timestamp();
                    updated.push(st.clone());
                }
            }
            updated
        };

        if let Some(app_handle) = app {
            for st in stopped_states {
                let _ = app_handle.emit("live-search-status", &st);
            }
        }
    }

    /// Synchronous shutdown helper invoked from Tauri `RunEvent::Exit` to abort every task immediately.
    /// Uses `std::sync::Mutex` (never held across `.await`) so shutdown can never skip aborting tasks.
    pub fn abort_all_blocking(&self) {
        let mut guard = self.lock_inner();
        for (_, sub) in guard.running.drain() {
            let _ = sub.cancel_tx.send(true);
            sub.handle.abort();
        }
    }

    async fn update_status(
        &self,
        app: &AppHandle,
        query_id: i64,
        mutator: impl FnOnce(&mut LiveSearchSubscriptionState),
    ) {
        let updated = {
            let mut guard = self.lock_inner();
            if let Some(st) = guard.statuses.get_mut(&query_id) {
                mutator(st);
                st.status_code_label = status_label(st.status).to_string();
                st.updated_at = unix_timestamp();
                Some(st.clone())
            } else {
                None
            }
        };
        if let Some(st) = updated {
            let _ = app.emit("live-search-status", &st);
        }
    }

    async fn remove_running_handle(&self, query_id: i64) {
        let mut guard = self.lock_inner();
        guard.running.remove(&query_id);
    }
}

#[derive(Debug, Deserialize)]
struct TradeSearchIdResponse {
    id: String,
    #[serde(default)]
    result: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct TradeFetchResponse {
    #[serde(default)]
    result: Vec<Option<Value>>,
}

async fn run_subscription_task(
    manager: LiveSearchManager,
    app: AppHandle,
    saved_query: SavedQueryRecord,
    doc: ComplexQueryDocument,
    mut cancel_rx: watch::Receiver<bool>,
) {
    let query_id = saved_query.id;

    if saved_query.poll_fallback_enabled {
        run_polite_polling_loop(&manager, &app, &saved_query, &doc, &mut cancel_rx).await;
    } else {
        run_websocket_loop(&manager, &app, &saved_query, &doc, &mut cancel_rx).await;
    }

    manager.remove_running_handle(query_id).await;
}

async fn run_websocket_loop(
    manager: &LiveSearchManager,
    app: &AppHandle,
    saved_query: &SavedQueryRecord,
    doc: &ComplexQueryDocument,
    cancel_rx: &mut watch::Receiver<bool>,
) {
    let db = app.state::<Database>();
    let auth = app.state::<AuthService>();
    let ggg_client = app.state::<GggHttpClient>();
    let limiter = app.state::<GggRateLimiter>();

    let cookie_header = match auth.load_decrypted_session(&db) {
        Ok((_, secrets)) => secrets.to_cookie_header(),
        Err(_) => {
            manager
                .update_status(app, saved_query.id, |st| {
                    st.status = LiveSearchStatusCode::AuthRequired;
                    st.message = Some(
                        "Connect your GGG account (POESESSID) in Settings to use WebSocket Live Search, or enable Polite REST Poll (45s) for public queries."
                            .to_string(),
                    );
                })
                .await;
            return;
        }
    };

    let enc_league = encode_path_segment(&saved_query.league);
    let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");
    let payload = doc.to_trade2_payload();

    // Step 1: Execute initial POST /api/trade2/search/poe2/{league} to obtain server-side queryId
    // and seed `known_ids` so pre-existing listings do not flood alerts.
    let search_resp = match ggg_client
        .post_json(
            &limiter,
            "trade2:search",
            &search_url,
            Some(&cookie_header),
            &payload,
        )
        .await
    {
        Ok(r) => r,
        Err(AppError::Unauthorized(msg)) => {
            manager
                .update_status(app, saved_query.id, |st| {
                    st.status = LiveSearchStatusCode::AuthRequired;
                    st.message = Some(msg);
                })
                .await;
            return;
        }
        Err(AppError::CloudflareBlocked(msg)) => {
            manager
                .update_status(app, saved_query.id, |st| {
                    st.status = LiveSearchStatusCode::CloudflareBlocked;
                    st.message = Some(msg);
                })
                .await;
            return;
        }
        Err(AppError::RateLimited(msg)) => {
            manager
                .update_status(app, saved_query.id, |st| {
                    st.status = LiveSearchStatusCode::RateLimited;
                    st.message = Some(msg);
                })
                .await;
            return;
        }
        Err(err) => {
            manager
                .update_status(app, saved_query.id, |st| {
                    st.status = LiveSearchStatusCode::Error;
                    st.message = Some(err.to_string());
                })
                .await;
            return;
        }
    };

    let parsed_search: TradeSearchIdResponse = match serde_json::from_str(&search_resp.body) {
        Ok(s) => s,
        Err(err) => {
            manager
                .update_status(app, saved_query.id, |st| {
                    st.status = LiveSearchStatusCode::Error;
                    st.message = Some(format!("Invalid GGG trade2 search JSON: {err}"));
                })
                .await;
            return;
        }
    };

    let trade_query_id = parsed_search.id;
    let trade_url = build_trade2_public_url(&saved_query.league, &trade_query_id);
    let mut known_ids = BoundedIdSet::new(MAX_KNOWN_LIVE_IDS);
    for id in parsed_search.result.into_iter().take(200) {
        known_ids.insert(id);
    }

    manager
        .update_status(app, saved_query.id, |st| {
            st.trade_query_id = Some(trade_query_id.clone());
            st.trade_url = Some(trade_url.clone());
        })
        .await;

    let ws_url = format!(
        "wss://www.pathofexile.com/api/trade2/live/poe2/{enc_league}/{trade_query_id}"
    );
    let mut attempt: u32 = 0;

    loop {
        if *cancel_rx.borrow() {
            return;
        }

        let ws_req = match build_live_ws_request(&ws_url, &cookie_header) {
            Ok(r) => r,
            Err(err) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::Error;
                        st.message = Some(err.to_string());
                    })
                    .await;
                return;
            }
        };

        let connect_fut = tokio_tungstenite::connect_async(ws_req);
        let ws_stream = tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return;
                }
                continue;
            }
            res = connect_fut => {
                match res {
                    Ok((stream, _resp)) => stream,
                    Err(WsError::Http(resp)) => {
                        let code = resp.status().as_u16();
                        let retry_after = resp
                            .headers()
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.trim().parse::<u64>().ok());
                        match classify_ws_http_status(code, retry_after) {
                            HandshakeErrorKind::AuthRequired => {
                                warn!("Live search #{} WS rejected with HTTP 401 — halting (no retry)", saved_query.id);
                                manager.update_status(app, saved_query.id, |st| {
                                    st.status = LiveSearchStatusCode::AuthRequired;
                                    st.message = Some("GGG session rejected (HTTP 401). Reconnect your GGG account in Settings.".to_string());
                                }).await;
                                return;
                            }
                            HandshakeErrorKind::CloudflareBlocked => {
                                warn!("Live search #{} WS blocked with HTTP 403 — halting (no retry)", saved_query.id);
                                manager.update_status(app, saved_query.id, |st| {
                                    st.status = LiveSearchStatusCode::CloudflareBlocked;
                                    st.message = Some("WebSocket blocked by Cloudflare / HTTP 403. Refresh your GGG session in Settings or enable Polite REST Poll (45s).".to_string());
                                }).await;
                                return;
                            }
                            HandshakeErrorKind::RateLimited { retry_after_secs } => {
                                attempt += 1;
                                if attempt > 3 {
                                    manager.update_status(app, saved_query.id, |st| {
                                        st.status = LiveSearchStatusCode::RateLimited;
                                        st.message = Some("Repeated HTTP 429 from GGG live search. Stopped to protect rate limits.".to_string());
                                    }).await;
                                    return;
                                }
                                manager.update_status(app, saved_query.id, |st| {
                                    st.status = LiveSearchStatusCode::RateLimited;
                                    st.reconnect_attempt = attempt;
                                    st.message = Some(format!("Rate limited (HTTP 429). Waiting {retry_after_secs}s before retry…"));
                                }).await;
                                if !sleep_or_cancel(Duration::from_secs(retry_after_secs), cancel_rx).await {
                                    return;
                                }
                                continue;
                            }
                            HandshakeErrorKind::Transient => {
                                if !handle_transient_backoff(manager, app, saved_query.id, &mut attempt, format!("WebSocket handshake HTTP {code}"), cancel_rx).await {
                                    return;
                                }
                                continue;
                            }
                        }
                    }
                    Err(err) => {
                        if !handle_transient_backoff(manager, app, saved_query.id, &mut attempt, format!("WebSocket connection error: {err}"), cancel_rx).await {
                            return;
                        }
                        continue;
                    }
                }
            }
        };

        info!(
            "Connected PoE 2 live search #{} ('{}', league='{}', qid='{}')",
            saved_query.id, saved_query.name, saved_query.league, trade_query_id
        );
        attempt = 0;
        manager
            .update_status(app, saved_query.id, |st| {
                st.status = LiveSearchStatusCode::Connected;
                st.reconnect_attempt = 0;
                st.message = None;
            })
            .await;

        let (mut ws_sink, mut ws_reader) = ws_stream.split();
        let mut pending_ids: VecDeque<String> = VecDeque::new();
        let debounce_timer = tokio::time::sleep(Duration::from_secs(86_400));
        tokio::pin!(debounce_timer);
        let mut debounce_armed = false;

        let disconnect_reason: Option<String> = loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        let _ = ws_sink.close().await;
                        return;
                    }
                }
                _ = &mut debounce_timer, if debounce_armed => {
                    debounce_armed = false;
                    if !pending_ids.is_empty() {
                        let batch: Vec<String> = pending_ids.drain(..).collect();
                        if fetch_and_emit_live_ids(
                            manager,
                            app,
                            saved_query,
                            doc,
                            &trade_query_id,
                            Some(&cookie_header),
                            batch,
                        )
                        .await
                        .is_err()
                        {
                            let _ = ws_sink.close().await;
                            return;
                        }
                    }
                }
                next_msg = ws_reader.next() => {
                    match next_msg {
                        Some(Ok(Message::Text(txt))) => {
                            match parse_live_ws_frame(txt.as_str()) {
                                LiveWsFrame::Auth { authenticated } => {
                                    if !authenticated {
                                        warn!("Live search #{} received auth:false — halting", saved_query.id);
                                        manager.update_status(app, saved_query.id, |st| {
                                            st.status = LiveSearchStatusCode::AuthRequired;
                                            st.message = Some("GGG live stream reported unauthenticated session. Refresh your GGG login in Settings.".to_string());
                                        }).await;
                                        let _ = ws_sink.close().await;
                                        return;
                                    }
                                    debug!("Live search #{} authenticated frame confirmed", saved_query.id);
                                }
                                LiveWsFrame::NewIds(ids) => {
                                    let mut added = 0usize;
                                    for id in ids {
                                        if known_ids.insert(id.clone()) {
                                            pending_ids.push_back(id);
                                            added += 1;
                                        }
                                    }
                                    if added > 0 {
                                        // Flush immediately if we already have >= 10 IDs; otherwise
                                        // debounce ~600ms to batch bursty live search arrivals.
                                        if pending_ids.len() >= 10 {
                                            debounce_armed = false;
                                            let batch: Vec<String> = pending_ids.drain(..).collect();
                                            if fetch_and_emit_live_ids(
                                                manager,
                                                app,
                                                saved_query,
                                                doc,
                                                &trade_query_id,
                                                Some(&cookie_header),
                                                batch,
                                            )
                                            .await
                                            .is_err()
                                            {
                                                let _ = ws_sink.close().await;
                                                return;
                                            }
                                        } else {
                                            debounce_timer.as_mut().reset(
                                                tokio::time::Instant::now() + Duration::from_millis(FETCH_DEBOUNCE_MS)
                                            );
                                            debounce_armed = true;
                                        }
                                    }
                                }
                                LiveWsFrame::ApiError(msg) => {
                                    warn!("Live search #{} WS API error frame: {}", saved_query.id, msg);
                                    manager.update_status(app, saved_query.id, |st| {
                                        st.status = LiveSearchStatusCode::Error;
                                        st.message = Some(msg);
                                    }).await;
                                    let _ = ws_sink.close().await;
                                    return;
                                }
                                LiveWsFrame::Ignored => {}
                            }
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            // Explicitly respond with Pong to keep GGG WebSocket alive
                            if let Err(err) = ws_sink.send(Message::Pong(payload)).await {
                                break Some(format!("Failed sending WebSocket Pong: {err}"));
                            }
                        }
                        Some(Ok(Message::Pong(_))) | Some(Ok(Message::Binary(_))) | Some(Ok(Message::Frame(_))) => {}
                        Some(Ok(Message::Close(frame))) => {
                            let reason = frame
                                .map(|f| format!("WebSocket closed by server ({}): {}", f.code, f.reason))
                                .unwrap_or_else(|| "WebSocket closed by server".to_string());
                            break Some(reason);
                        }
                        Some(Err(err)) => {
                            break Some(format!("WebSocket stream error: {err}"));
                        }
                        None => {
                            break Some("WebSocket stream ended unexpectedly".to_string());
                        }
                    }
                }
            }
        };

        // Flush any buffered IDs before reconnecting
        if !pending_ids.is_empty() {
            let batch: Vec<String> = pending_ids.drain(..).collect();
            let _ = fetch_and_emit_live_ids(
                manager,
                app,
                saved_query,
                doc,
                &trade_query_id,
                Some(&cookie_header),
                batch,
            )
            .await;
        }

        if let Some(reason) = disconnect_reason {
            if !handle_transient_backoff(
                manager,
                app,
                saved_query.id,
                &mut attempt,
                reason,
                cancel_rx,
            )
            .await
            {
                return;
            }
        }
    }
}

/// Strictly opt-in polite REST polling fallback (`45s + 0..=5s jitter`, max 5 new items/tick,
/// hard stop on HTTP `401`, `403`/Cloudflare, or `429`).
async fn run_polite_polling_loop(
    manager: &LiveSearchManager,
    app: &AppHandle,
    saved_query: &SavedQueryRecord,
    doc: &ComplexQueryDocument,
    cancel_rx: &mut watch::Receiver<bool>,
) {
    let db = app.state::<Database>();
    let auth = app.state::<AuthService>();
    let ggg_client = app.state::<GggHttpClient>();
    let limiter = app.state::<GggRateLimiter>();

    let cookie_header = auth
        .load_decrypted_session(&db)
        .ok()
        .map(|(_, s)| s.to_cookie_header());

    if doc.has_active_weight_group() && cookie_header.is_none() {
        manager
            .update_status(app, saved_query.id, |st| {
                st.status = LiveSearchStatusCode::AuthRequired;
                st.message = Some(
                    "Connect your GGG account in Settings to poll Weighted Sum queries."
                        .to_string(),
                );
            })
            .await;
        return;
    }

    let enc_league = encode_path_segment(&saved_query.league);
    let search_url = format!("https://www.pathofexile.com/api/trade2/search/poe2/{enc_league}");

    // Clone doc and sort newest-first when polling so newly listed items appear at the top.
    let mut poll_doc = doc.clone();
    poll_doc.sort.clear();
    poll_doc
        .sort
        .insert("indexed".to_string(), "desc".to_string());
    let payload = poll_doc.to_trade2_payload();

    let mut known_ids = BoundedIdSet::new(MAX_KNOWN_LIVE_IDS);
    let mut seeded = false;
    let mut tick_idx: u32 = 0;

    loop {
        if *cancel_rx.borrow() {
            return;
        }

        match ggg_client
            .post_json(
                &limiter,
                "trade2:search",
                &search_url,
                cookie_header.as_deref(),
                &payload,
            )
            .await
        {
            Ok(resp) => {
                let parsed: TradeSearchIdResponse = match serde_json::from_str(&resp.body) {
                    Ok(s) => s,
                    Err(err) => {
                        manager
                            .update_status(app, saved_query.id, |st| {
                                st.status = LiveSearchStatusCode::Error;
                                st.message = Some(format!("Invalid poll search JSON: {err}"));
                            })
                            .await;
                        return;
                    }
                };
                let trade_url = build_trade2_public_url(&saved_query.league, &parsed.id);

                if !seeded {
                    for id in parsed.result.into_iter().take(200) {
                        known_ids.insert(id);
                    }
                    seeded = true;
                    manager
                        .update_status(app, saved_query.id, |st| {
                            st.mode = "polling".to_string();
                            st.status = LiveSearchStatusCode::Polling;
                            st.trade_query_id = Some(parsed.id.clone());
                            st.trade_url = Some(trade_url);
                            st.message = Some(format!(
                                "Polite REST polling active (every {POLITE_POLL_MIN_SECS}s)"
                            ));
                        })
                        .await;
                } else {
                    let mut newly_found = Vec::new();
                    for id in parsed.result {
                        if known_ids.insert(id.clone()) {
                            newly_found.push(id);
                            if newly_found.len() >= POLITE_POLL_MAX_NEW_PER_TICK {
                                break;
                            }
                        }
                    }

                    if !newly_found.is_empty()
                        && fetch_and_emit_live_ids(
                            manager,
                            app,
                            saved_query,
                            doc,
                            &parsed.id,
                            cookie_header.as_deref(),
                            newly_found,
                        )
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
            Err(AppError::Unauthorized(msg)) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::AuthRequired;
                        st.message = Some(msg);
                    })
                    .await;
                return;
            }
            Err(AppError::CloudflareBlocked(msg)) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::CloudflareBlocked;
                        st.message = Some(msg);
                    })
                    .await;
                return;
            }
            Err(AppError::RateLimited(msg)) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::RateLimited;
                        st.message = Some(format!(
                            "{msg} Polite polling halted automatically to respect GGG rate limits."
                        ));
                    })
                    .await;
                return;
            }
            Err(err) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::Error;
                        st.message = Some(err.to_string());
                    })
                    .await;
                return;
            }
        }

        tick_idx = tick_idx.wrapping_add(1);
        let jitter_ms = current_jitter_seed(saved_query.id, tick_idx) % 5_001;
        let wait = Duration::from_secs(POLITE_POLL_MIN_SECS) + Duration::from_millis(jitter_ms);
        if !sleep_or_cancel(wait, cancel_rx).await {
            return;
        }
    }
}

/// Fetches a debounced batch of new listing IDs in chunks of 10 via `GggHttpClient` (`trade2:fetch`),
/// persists deduplicated alerts to SQLite `live_search_alerts`, and emits `"live-search-alert"`
/// to both `main` and `hud` windows.
/// Returns `Err(())` only on hard fatal errors (`401`/`403`) that must halt the live stream.
#[allow(clippy::too_many_arguments)]
async fn fetch_and_emit_live_ids(
    manager: &LiveSearchManager,
    app: &AppHandle,
    saved_query: &SavedQueryRecord,
    doc: &ComplexQueryDocument,
    trade_query_id: &str,
    cookie_header: Option<&str>,
    ids: Vec<String>,
) -> Result<(), ()> {
    if ids.is_empty() {
        return Ok(());
    }

    let db = app.state::<Database>();
    let ggg_client = app.state::<GggHttpClient>();
    let limiter = app.state::<GggRateLimiter>();
    let economy = app.state::<EconomyService>();
    let origin_locale = crate::trade::query_builder::unwrap_local_query_envelope(
        &saved_query.query_json,
    )
    .map(|(_, m)| m.source_locale)
    .unwrap_or(crate::clipboard::ClientLocale::En);
    let decimal_comma =
        crate::clipboard::locales::get_locale_profile(origin_locale).clipboard.decimal_comma;
    let compiled_static = app
        .try_state::<crate::trade::TradeService>()
        .and_then(|trade| trade.cached_compiled_for_locale(&db, origin_locale));
    let matcher = compiled_static.as_ref().map(|c| &c.stat_matcher);

    let (rates, extra_map) = load_rates_and_currency_map(&db, &economy, &saved_query.league).await;
    let mut newly_emitted = 0u64;

    for chunk in ids.chunks(10) {
        let joined = chunk.join(",");
        let fetch_url = format!(
            "https://www.pathofexile.com/api/trade2/fetch/{joined}?query={trade_query_id}&realm=poe2"
        );
        let fetch_resp = match ggg_client
            .get_text(&limiter, "trade2:fetch", &fetch_url, cookie_header)
            .await
        {
            Ok(r) => r,
            Err(AppError::Unauthorized(msg)) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::AuthRequired;
                        st.message = Some(msg);
                    })
                    .await;
                return Err(());
            }
            Err(AppError::CloudflareBlocked(msg)) => {
                manager
                    .update_status(app, saved_query.id, |st| {
                        st.status = LiveSearchStatusCode::CloudflareBlocked;
                        st.message = Some(msg);
                    })
                    .await;
                return Err(());
            }
            Err(err) => {
                warn!("Live search #{} fetch chunk failed: {err}", saved_query.id);
                continue;
            }
        };

        let parsed: TradeFetchResponse = match serde_json::from_str(&fetch_resp.body) {
            Ok(p) => p,
            Err(err) => {
                warn!("Live search #{} invalid fetch JSON: {err}", saved_query.id);
                continue;
            }
        };

        let mut harvested_icons = Vec::new();
        for entry_opt in parsed.result {
            let Some(entry) = entry_opt else {
                continue;
            };
            if let Some(h) =
                crate::trade::unique_icons::extract_identified_unique_icon_from_trade_entry(&entry)
            {
                harvested_icons.push(h);
            }
            let Some(row) = parse_trade2_listing_row(&entry, &rates, &extra_map) else {
                continue;
            };
            let weighted_score =
                compute_listing_weighted_score(&entry, doc, matcher, decimal_comma);
            let alert_input = NewLiveSearchAlert {
                query_id: Some(saved_query.id),
                query_name: saved_query.name.clone(),
                league: saved_query.league.clone(),
                item_id: row.id.clone(),
                item_name: row.item_name.clone(),
                base_type: row.base_type.clone(),
                rarity: row.rarity.clone(),
                icon_url: row.icon_url.clone(),
                price_amount: row.price_amount,
                price_currency: row.price_currency.clone(),
                value_exalt: row.value_exalt,
                value_divine: row.value_divine,
                account_name: row.account_name.clone(),
                whisper: row.whisper.clone(),
                is_securable: row.is_merchant,
                weighted_score,
                item_json: row.item_json.clone(),
                received_at: None,
            };

            match db.insert_live_search_alert(&alert_input) {
                Ok(Some(record)) => {
                    newly_emitted += 1;
                    let _ = app.emit("live-search-alert", &record);
                }
                Ok(None) => {
                    debug!("Deduplicated live alert item_id={}", row.id);
                }
                Err(err) => {
                    warn!("Failed persisting live search alert: {err}");
                }
            }
        }
        if !harvested_icons.is_empty() {
            crate::trade::unique_icons::persist_unique_icon_observations(
                &db,
                "poe2",
                crate::clipboard::ClientLocale::En,
                &harvested_icons,
                "trade2_live_search",
            );
        }
    }

    if newly_emitted > 0 {
        manager
            .update_status(app, saved_query.id, |st| {
                st.alerts_count = st.alerts_count.saturating_add(newly_emitted);
            })
            .await;
    }

    Ok(())
}

async fn handle_transient_backoff(
    manager: &LiveSearchManager,
    app: &AppHandle,
    query_id: i64,
    attempt: &mut u32,
    reason: String,
    cancel_rx: &mut watch::Receiver<bool>,
) -> bool {
    *attempt += 1;
    if *attempt > MAX_TRANSIENT_RECONNECTS {
        manager
            .update_status(app, query_id, |st| {
                st.status = LiveSearchStatusCode::Error;
                st.reconnect_attempt = *attempt;
                st.message = Some(format!(
                    "Live search paused after {MAX_TRANSIENT_RECONNECTS} retries ({reason}). Click Start Live to retry."
                ));
            })
            .await;
        return false;
    }

    let delay_ms = compute_reconnect_backoff_ms(*attempt - 1, current_jitter_seed(query_id, *attempt));
    let secs = (delay_ms as f64 / 1000.0).ceil() as u64;
    manager
        .update_status(app, query_id, |st| {
            st.status = LiveSearchStatusCode::Reconnecting;
            st.reconnect_attempt = *attempt;
            st.message = Some(format!(
                "{reason}. Reconnecting in {secs}s (attempt {}/{MAX_TRANSIENT_RECONNECTS})…",
                *attempt
            ));
        })
        .await;

    sleep_or_cancel(Duration::from_millis(delay_ms), cancel_rx).await
}

async fn sleep_or_cancel(duration: Duration, cancel_rx: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        _ = cancel_rx.changed() => !*cancel_rx.borrow(),
        _ = tokio::time::sleep(duration) => !*cancel_rx.borrow(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_ws_frames_cleanly() {
        assert_eq!(
            parse_live_ws_frame(r#"{"auth":true}"#),
            LiveWsFrame::Auth {
                authenticated: true
            }
        );
        assert_eq!(
            parse_live_ws_frame(r#"{"new":["abc123","def456","  "]}"#),
            LiveWsFrame::NewIds(vec!["abc123".to_string(), "def456".to_string()])
        );
        assert_eq!(
            parse_live_ws_frame(r#"{"error":"Rate limit exceeded"}"#),
            LiveWsFrame::ApiError("Rate limit exceeded".to_string())
        );
        assert_eq!(parse_live_ws_frame("not json"), LiveWsFrame::Ignored);
    }

    #[test]
    fn classifies_401_403_429_and_transient_handshake_statuses() {
        assert_eq!(
            classify_ws_http_status(401, None),
            HandshakeErrorKind::AuthRequired
        );
        assert_eq!(
            classify_ws_http_status(403, None),
            HandshakeErrorKind::CloudflareBlocked
        );
        assert_eq!(
            classify_ws_http_status(429, Some(10)),
            HandshakeErrorKind::RateLimited {
                retry_after_secs: 30
            }
        );
        assert_eq!(
            classify_ws_http_status(429, Some(75)),
            HandshakeErrorKind::RateLimited {
                retry_after_secs: 75
            }
        );
        assert_eq!(
            classify_ws_http_status(502, None),
            HandshakeErrorKind::Transient
        );
    }

    #[test]
    fn backoff_scales_exponentially_with_bounded_jitter_and_cap() {
        let b0 = compute_reconnect_backoff_ms(0, 42);
        assert!((2_000..=3_500).contains(&b0));
        let b1 = compute_reconnect_backoff_ms(1, 42);
        assert!((4_000..=5_500).contains(&b1));
        let b2 = compute_reconnect_backoff_ms(2, 42);
        assert!((8_000..=9_500).contains(&b2));
        let b10 = compute_reconnect_backoff_ms(10, 42);
        assert!((60_000..=61_500).contains(&b10));
    }

    #[test]
    fn ws_request_preserves_host_and_upgrade_headers_with_cookie_ua_origin() {
        let req = build_live_ws_request(
            "wss://www.pathofexile.com/api/trade2/live/poe2/Standard/abc123",
            "POESESSID=deadbeef12345678; cf_clearance=token123",
        )
        .expect("build ws request");
        assert_eq!(
            req.headers().get("host").and_then(|v| v.to_str().ok()),
            Some("www.pathofexile.com")
        );
        assert!(req.headers().get("sec-websocket-key").is_some());
        assert_eq!(
            req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()),
            Some("https://www.pathofexile.com")
        );
        assert_eq!(
            req.headers().get(USER_AGENT).and_then(|v| v.to_str().ok()),
            Some(APP_USER_AGENT)
        );
        assert_eq!(
            req.headers().get(COOKIE).and_then(|v| v.to_str().ok()),
            Some("POESESSID=deadbeef12345678; cf_clearance=token123")
        );
    }
}
