pub mod dpapi;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tracing::{debug, info, warn};
use url::Url;

use crate::auth::dpapi::{protect_string_b64, unprotect_string_b64};
use crate::db::{unix_timestamp, Database, StoredGggSession};
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;

pub const GGG_LOGIN_WINDOW_LABEL: &str = "ggg_login";
const GGG_LOGIN_URL: &str = "https://www.pathofexile.com/login";
const GGG_ORIGIN_URL: &str = "https://www.pathofexile.com/";

/// Read-only DOM observer injected strictly into the `"ggg_login"` WebView2 window.
/// Never touches credential inputs; solely locates the post-login `/account/view-profile/<name>`
/// navigation link on `pathofexile.com` so `accountName` is captured natively inside WebView2
/// without triggering Cloudflare 403 on a separate `reqwest` HTML fetch.
const ACCOUNT_OBSERVER_INIT_SCRIPT: &str = r#"
(function () {
  try {
    var host = (window.location.hostname || "").toLowerCase();
    if (host !== "www.pathofexile.com" && host !== "pathofexile.com") return;
    function detectProfile() {
      try {
        var path = (window.location.pathname || "").toLowerCase();
        if (path.indexOf("/login") === 0) return;
        var raw = null;
        var pathMatch = window.location.pathname.match(/\/account\/view-profile\/([^/?#]+)/i);
        if (pathMatch && pathMatch[1]) {
          raw = decodeURIComponent(pathMatch[1]);
        }
        if (!raw) {
          var link = document.querySelector('a[href*="/account/view-profile/"]');
          if (link) {
            var href = link.getAttribute("href") || "";
            var m = href.match(/\/account\/view-profile\/([^/?#]+)/i);
            if (m && m[1]) raw = decodeURIComponent(m[1]);
          }
        }
        if (raw && document.title.indexOf("[EV2ACCT:") === -1) {
          document.title = (document.title || "Path of Exile") + " [EV2ACCT:" + raw + "]";
        }
      } catch (_) {}
    }
    window.addEventListener("DOMContentLoaded", detectProfile);
    window.addEventListener("load", detectProfile);
    window.setInterval(detectProfile, 900);
  } catch (_) {}
})();
"#;

/// Encrypted session secret bundle persisted via Windows DPAPI (never returned to frontend).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GggSessionSecrets {
    pub poesessid: String,
    pub cf_clearance: Option<String>,
    #[serde(default)]
    pub extra_cookies: Vec<(String, String)>,
}

impl GggSessionSecrets {
    /// Formats the `Cookie` HTTP header sent to authenticated `pathofexile.com` endpoints.
    pub fn to_cookie_header(&self) -> String {
        let mut parts = Vec::with_capacity(2 + self.extra_cookies.len());
        parts.push(format!("POESESSID={}", self.poesessid));
        if let Some(cf) = self.cf_clearance.as_deref().filter(|s| !s.is_empty()) {
            parts.push(format!("cf_clearance={cf}"));
        }
        for (k, v) in &self.extra_cookies {
            if !k.is_empty() && !v.is_empty() {
                parts.push(format!("{k}={v}"));
            }
        }
        parts.join("; ")
    }
}

/// Input payload for importing a `POESESSID` captured from the user's default browser.
#[derive(Debug, Clone)]
pub struct ManualSessionInput<'a> {
    pub account_name: &'a str,
    pub poesessid: &'a str,
    pub cf_clearance: Option<&'a str>,
}

/// Validates and normalizes manual `POESESSID` + optional `cf_clearance` values
/// copied from a user's default browser cookie store.
pub fn validate_manual_session_secrets(
    poesessid: &str,
    cf_clearance: Option<&str>,
) -> AppResult<GggSessionSecrets> {
    let sess = poesessid.trim();
    if sess.len() < 16
        || sess.contains(';')
        || sess.contains('\n')
        || sess.contains('\r')
        || sess.chars().any(char::is_whitespace)
    {
        return Err(AppError::InvalidInput(
            "POESESSID looks invalid. Paste only the cookie value from pathofexile.com (e.g. 32 hex characters)."
                .to_string(),
        ));
    }

    let cf = cf_clearance
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(';') && !s.contains('\n') && !s.contains('\r'))
        .map(str::to_string);

    Ok(GggSessionSecrets {
        poesessid: sess.to_string(),
        cf_clearance: cf,
        extra_cookies: Vec::new(),
    })
}

/// Safe public status returned to the React frontend (never includes cookies or secrets).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GggAuthStatus {
    pub connected: bool,
    pub account_name: Option<String>,
    pub detected_account_name: Option<String>,
    pub account_name_override: String,
    pub realm: String,
    pub has_cf_clearance: bool,
    pub connected_at: Option<i64>,
    pub last_verified_at: Option<i64>,
    pub login_window_open: bool,
    pub last_error: Option<String>,
}

pub struct AuthService {
    watcher_running: AtomicBool,
    last_error: Mutex<Option<String>>,
}

impl Default for AuthService {
    fn default() -> Self {
        Self {
            watcher_running: AtomicBool::new(false),
            last_error: Mutex::new(None),
        }
    }
}

impl AuthService {
    pub fn get_status(&self, app: &AppHandle, db: &Database) -> AppResult<GggAuthStatus> {
        let stored = db.get_ggg_session()?;
        let login_window_open = app.get_webview_window(GGG_LOGIN_WINDOW_LABEL).is_some();
        let last_error = self.last_error.lock().ok().and_then(|g| g.clone());

        if let Some(sess) = stored {
            let effective = sess.effective_account_name();
            Ok(GggAuthStatus {
                connected: true,
                account_name: Some(effective),
                detected_account_name: Some(sess.account_name),
                account_name_override: sess.account_name_override,
                realm: sess.realm,
                has_cf_clearance: sess.has_cf_clearance,
                connected_at: Some(sess.connected_at),
                last_verified_at: Some(sess.last_verified_at),
                login_window_open,
                last_error,
            })
        } else {
            Ok(GggAuthStatus {
                connected: false,
                account_name: None,
                detected_account_name: None,
                account_name_override: String::new(),
                realm: "poe2".to_string(),
                has_cf_clearance: false,
                connected_at: None,
                last_verified_at: None,
                login_window_open,
                last_error,
            })
        }
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = err;
        }
    }

    /// Decrypts stored DPAPI session secrets and returns `(effective_account_name, secrets)`.
    pub fn load_decrypted_session(&self, db: &Database) -> AppResult<(String, GggSessionSecrets)> {
        let stored = db.get_ggg_session()?.ok_or_else(|| {
            AppError::Unauthorized(
                "No GGG account connected. Sign in via Settings -> Connect GGG Account."
                    .to_string(),
            )
        })?;
        let json = unprotect_string_b64(&stored.encrypted_cookies_b64).map_err(|e| {
            AppError::Unauthorized(format!(
                "Stored GGG session could not be decrypted ({e}). Please reconnect your account."
            ))
        })?;
        let secrets: GggSessionSecrets = serde_json::from_str(&json)?;
        if secrets.poesessid.trim().is_empty() {
            return Err(AppError::Unauthorized(
                "Stored GGG session is missing POESESSID. Please reconnect your account."
                    .to_string(),
            ));
        }
        Ok((stored.effective_account_name(), secrets))
    }

    /// Opens the embedded WebView2 login window at `https://www.pathofexile.com/login`
    /// and starts an asynchronous background watcher that extracts `accountName` directly
    /// from WebView2 + `POESESSID`/`cf_clearance` via `cookies_for_url`.
    ///
    /// IMPORTANT: Must be called from an `async` Tauri command (off the main Win32 UI thread)
    /// so Windows WebView2 controller initialization never deadlocks into a blank white window.
    pub async fn open_login_window(&self, app: &AppHandle) -> AppResult<GggAuthStatus> {
        self.set_last_error(None);

        if let Some(existing) = app.get_webview_window(GGG_LOGIN_WINDOW_LABEL) {
            let _ = existing.unminimize();
            let _ = existing.show();
            let _ = existing.set_focus();
        } else {
            let app_for_build = app.clone();
            tokio::task::spawn_blocking(move || -> AppResult<()> {
                let login_url = Url::parse(GGG_LOGIN_URL)
                    .map_err(|e| AppError::InvalidInput(format!("Invalid GGG login URL: {e}")))?;

                let win = WebviewWindowBuilder::new(
                    &app_for_build,
                    GGG_LOGIN_WINDOW_LABEL,
                    WebviewUrl::External(login_url),
                )
                .title("Sign in to Path of Exile 2 — ExileVault II")
                .inner_size(560.0, 760.0)
                .min_inner_size(440.0, 600.0)
                .background_color(tauri::window::Color(13, 12, 10, 255))
                .center()
                .focused(true)
                .resizable(true)
                .decorations(true)
                .initialization_script(ACCOUNT_OBSERVER_INIT_SCRIPT)
                .on_page_load(|_win, payload| {
                    debug!(
                        "GGG login WebView2 page {:?}: {}",
                        payload.event(),
                        payload.url()
                    );
                })
                .build()
                .map_err(|e| AppError::Window(format!("Failed to open GGG login window: {e}")))?;

                let app_on_close = app_for_build.clone();
                win.on_window_event(move |event| {
                    if matches!(event, tauri::WindowEvent::Destroyed) {
                        if let (Some(auth), Some(db)) = (
                            app_on_close.try_state::<AuthService>(),
                            app_on_close.try_state::<Database>(),
                        ) {
                            auth.watcher_running.store(false, Ordering::SeqCst);
                            if let Ok(st) = auth.get_status(&app_on_close, &db) {
                                let _ = app_on_close.emit("ggg-auth-updated", &st);
                            }
                        }
                    }
                });
                Ok(())
            })
            .await
            .map_err(|e| AppError::Window(format!("Login window worker join error: {e}")))??;
        }

        // Start async background watcher if not already active (never calls cookies_for_url on UI thread)
        if !self.watcher_running.swap(true, Ordering::SeqCst) {
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                monitor_login_window(app_clone).await;
            });
        }

        let db = app.state::<Database>();
        let status = self.get_status(app, &db)?;
        let _ = app.emit("ggg-auth-updated", &status);
        Ok(status)
    }

    /// Launches `https://www.pathofexile.com/login` in the user's system default browser
    /// (zero console flash on Windows via `explorer.exe`).
    pub fn open_in_default_browser(&self) -> AppResult<()> {
        #[cfg(windows)]
        {
            std::process::Command::new("explorer")
                .arg(GGG_LOGIN_URL)
                .spawn()
                .map_err(|e| {
                    AppError::Io(std::io::Error::other(format!(
                        "Failed to open default browser: {e}"
                    )))
                })?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err(AppError::Window(
                "Default browser launch is configured for Windows.".to_string(),
            ))
        }
    }

    /// Connects using a `POESESSID` (and optional `cf_clearance`) copied from the user's
    /// default browser after logging in on `pathofexile.com`. Immediately encrypts via Windows
    /// DPAPI and persists to SQLite (never stored or logged in plaintext).
    pub async fn connect_manual_session(
        &self,
        app: &AppHandle,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        input: ManualSessionInput<'_>,
    ) -> AppResult<GggAuthStatus> {
        let secrets = validate_manual_session_secrets(input.poesessid, input.cf_clearance)?;

        let mut resolved_name = input.account_name.trim().to_string();
        if resolved_name.is_empty() {
            match resolve_account_name_via_http(ggg_client, limiter, &secrets).await {
                Ok(found) if !found.trim().is_empty() => resolved_name = found,
                Ok(_) => {
                    return Err(AppError::InvalidInput(
                        "Enter your PoE 2 Account Name with discriminator (e.g. ExileName#1234) so Trade & Stash API queries match your account."
                            .to_string(),
                    ));
                }
                Err(AppError::CloudflareBlocked(_)) => {
                    return Err(AppError::InvalidInput(
                        "Cloudflare blocked auto-detecting your account name. Please fill in your Account Name (e.g. ExileName#1234) and retry."
                            .to_string(),
                    ));
                }
                Err(err) => return Err(err),
            }
        }

        self.persist_captured_session(db, &resolved_name, &secrets)?;
        let status = self.get_status(app, db)?;
        let _ = app.emit("ggg-auth-updated", &status);
        Ok(status)
    }

    /// Manually captures session cookies & accountName from an open `"ggg_login"` window.
    pub async fn capture_from_login_window_now(
        &self,
        app: &AppHandle,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
    ) -> AppResult<GggAuthStatus> {
        let win = app.get_webview_window(GGG_LOGIN_WINDOW_LABEL).ok_or_else(|| {
            AppError::Window(
                "GGG Login window is not open. Click 'Connect GGG Account' first.".to_string(),
            )
        })?;

        let captured = extract_session_from_window(&win).await?;
        let Some((secrets, detected_name)) = captured else {
            return Err(AppError::Unauthorized(
                "No signed-in Path of Exile session detected yet. Complete login in the GGG window first."
                    .to_string(),
            ));
        };

        let account_name = match detected_name {
            Some(name) if !name.trim().is_empty() => name,
            _ => resolve_account_name_via_http(ggg_client, limiter, &secrets)
                .await
                .unwrap_or_else(|_| "ExileAccount".to_string()),
        };

        self.persist_captured_session(db, &account_name, &secrets)?;
        let _ = win.close();
        self.watcher_running.store(false, Ordering::SeqCst);

        let status = self.get_status(app, db)?;
        let _ = app.emit("ggg-auth-updated", &status);
        Ok(status)
    }

    /// Persists DPAPI-encrypted session cookies into SQLite.
    pub fn persist_captured_session(
        &self,
        db: &Database,
        account_name: &str,
        secrets: &GggSessionSecrets,
    ) -> AppResult<()> {
        let secrets_json = serde_json::to_string(secrets)?;
        let encrypted_cookies_b64 = protect_string_b64(&secrets_json)?;
        let now = unix_timestamp();

        let existing_override = db
            .get_ggg_session()?
            .map(|s| s.account_name_override)
            .unwrap_or_default();

        let record = StoredGggSession {
            account_name: account_name.trim().to_string(),
            account_name_override: existing_override,
            realm: "poe2".to_string(),
            encrypted_cookies_b64,
            has_cf_clearance: secrets
                .cf_clearance
                .as_deref()
                .map(|s| !s.is_empty())
                .unwrap_or(false),
            connected_at: now,
            last_verified_at: now,
        };

        db.save_ggg_session(&record)?;
        self.set_last_error(None);
        info!(
            "Persisted DPAPI-encrypted GGG session for '{}' (cf_clearance={})",
            record.account_name, record.has_cf_clearance
        );
        Ok(())
    }

    /// Verifies the currently stored DPAPI session against `pathofexile.com` via `GggRateLimiter`.
    /// Note: if Cloudflare blocks the HTML `/my-account` page with 403, we report a helpful message
    /// without clearing the stored session (trade2 API endpoints often remain accessible).
    pub async fn verify_session(
        &self,
        app: &AppHandle,
        db: &Database,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
    ) -> AppResult<GggAuthStatus> {
        let (_acct, secrets) = self.load_decrypted_session(db)?;
        match resolve_account_name_via_http(ggg_client, limiter, &secrets).await {
            Ok(resolved_name) => {
                let name_opt = if resolved_name.is_empty() {
                    None
                } else {
                    Some(resolved_name.as_str())
                };
                db.update_ggg_last_verified(name_opt, unix_timestamp())?;
                self.set_last_error(None);
            }
            Err(AppError::CloudflareBlocked(msg)) => {
                self.set_last_error(Some(msg.clone()));
                return Err(AppError::CloudflareBlocked(msg));
            }
            Err(err) => {
                self.set_last_error(Some(err.to_string()));
                return Err(err);
            }
        }

        let status = self.get_status(app, db)?;
        let _ = app.emit("ggg-auth-updated", &status);
        Ok(status)
    }

    pub fn update_account_name_override(
        &self,
        app: &AppHandle,
        db: &Database,
        account_name: &str,
    ) -> AppResult<GggAuthStatus> {
        if db.get_ggg_session()?.is_none() {
            return Err(AppError::Unauthorized(
                "Connect your GGG account before setting an account name override.".to_string(),
            ));
        }
        db.update_ggg_account_name_override(account_name)?;
        let status = self.get_status(app, db)?;
        let _ = app.emit("ggg-auth-updated", &status);
        Ok(status)
    }

    /// Disconnects and completely clears the DPAPI-encrypted GGG session from SQLite.
    pub fn disconnect(&self, app: &AppHandle, db: &Database) -> AppResult<GggAuthStatus> {
        db.clear_ggg_session()?;
        self.set_last_error(None);
        self.watcher_running.store(false, Ordering::SeqCst);

        if let Some(win) = app.get_webview_window(GGG_LOGIN_WINDOW_LABEL) {
            let _ = win.clear_all_browsing_data();
            let _ = win.close();
        }

        info!("Disconnected GGG account and wiped DPAPI session");
        let status = self.get_status(app, db)?;
        let _ = app.emit("ggg-auth-updated", &status);
        Ok(status)
    }
}

async fn monitor_login_window(app: AppHandle) {
    // Allow initial navigation to settle before polling
    tokio::time::sleep(Duration::from_millis(1200)).await;

    loop {
        let Some(win) = app.get_webview_window(GGG_LOGIN_WINDOW_LABEL) else {
            break;
        };

        let url_str = win.url().map(|u| u.to_string()).unwrap_or_default();
        let title_str = win.title().unwrap_or_default();
        let on_login_page = is_login_or_oauth_page(&url_str);
        let detected_name = extract_account_name_from_title(&title_str)
            .or_else(|| extract_account_name_from_url(&url_str));

        // Capture automatically once user has navigated past `/login` AND either:
        //  (a) our WebView2 observer extracted the profile accountName directly, OR
        //  (b) user landed on `/my-account` or `/account/view-profile/...`
        let ready_to_capture = !on_login_page
            && (detected_name.is_some()
                || url_str.contains("/my-account")
                || url_str.contains("/account/view-profile/"));

        if ready_to_capture {
            match extract_session_from_window(&win).await {
                Ok(Some((secrets, name_opt))) => {
                    let final_name = if let Some(name) = name_opt.or(detected_name) {
                        name
                    } else if let (Some(ggg), Some(lim)) = (
                        app.try_state::<GggHttpClient>(),
                        app.try_state::<GggRateLimiter>(),
                    ) {
                        resolve_account_name_via_http(&ggg, &lim, &secrets)
                            .await
                            .unwrap_or_else(|_| "ExileAccount".to_string())
                    } else {
                        "ExileAccount".to_string()
                    };

                    if let (Some(auth), Some(db)) =
                        (app.try_state::<AuthService>(), app.try_state::<Database>())
                    {
                        if let Err(err) = auth.persist_captured_session(&db, &final_name, &secrets) {
                            warn!("Failed persisting captured GGG session: {err}");
                            auth.set_last_error(Some(err.to_string()));
                        } else {
                            let _ = win.close();
                            auth.watcher_running.store(false, Ordering::SeqCst);
                            if let Ok(st) = auth.get_status(&app, &db) {
                                let _ = app.emit("ggg-auth-updated", &st);
                            }
                            return;
                        }
                    }
                }
                Ok(None) => {
                    debug!("Waiting for POESESSID in GGG login WebView2...");
                }
                Err(err) => {
                    debug!("Cookie poll retry: {err}");
                }
            }
        }

        tokio::time::sleep(Duration::from_millis(1200)).await;
    }

    if let Some(auth) = app.try_state::<AuthService>() {
        auth.watcher_running.store(false, Ordering::SeqCst);
    }
}

async fn extract_session_from_window(
    win: &tauri::WebviewWindow,
) -> AppResult<Option<(GggSessionSecrets, Option<String>)>> {
    let origin = Url::parse(GGG_ORIGIN_URL)
        .map_err(|e| AppError::InvalidInput(format!("Invalid origin URL: {e}")))?;

    let url_str = win.url().map(|u| u.to_string()).unwrap_or_default();
    let title_str = win.title().unwrap_or_default();
    let detected_name = extract_account_name_from_title(&title_str)
        .or_else(|| extract_account_name_from_url(&url_str));

    // Execute cookies_for_url off the synchronous main thread (WebView2 deadlock guard)
    let win_clone = win.clone();
    let cookies = tokio::task::spawn_blocking(move || win_clone.cookies_for_url(origin))
        .await
        .map_err(|e| AppError::Window(format!("Cookie worker join error: {e}")))?
        .map_err(|e| AppError::Window(format!("WebView2 cookies_for_url error: {e}")))?;

    let mut poesessid: Option<String> = None;
    let mut cf_clearance: Option<String> = None;
    let mut extra_cookies: Vec<(String, String)> = Vec::new();

    for c in cookies {
        let name = c.name().to_string();
        let val = c.value().to_string();
        if val.is_empty() {
            continue;
        }
        if name.eq_ignore_ascii_case("POESESSID") {
            poesessid = Some(val);
        } else if name.eq_ignore_ascii_case("cf_clearance") {
            cf_clearance = Some(val);
        } else if name.starts_with("__cf") {
            extra_cookies.push((name, val));
        }
    }

    let Some(sess) = poesessid else {
        return Ok(None);
    };

    Ok(Some((
        GggSessionSecrets {
            poesessid: sess,
            cf_clearance,
            extra_cookies,
        },
        detected_name,
    )))
}

/// Fallback HTTP verification against `https://www.pathofexile.com/my-account` via `GggRateLimiter`.
async fn resolve_account_name_via_http(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    secrets: &GggSessionSecrets,
) -> AppResult<String> {
    let cookie_hdr = secrets.to_cookie_header();
    let resp = ggg_client
        .get_text(
            limiter,
            "web:profile",
            "https://www.pathofexile.com/my-account",
            Some(&cookie_hdr),
        )
        .await?;

    if let Some(name) = extract_account_name_from_html(&resp.body) {
        return Ok(name);
    }

    if resp.body.contains("login-form") || resp.body.contains("/login") {
        return Err(AppError::Unauthorized(
            "GGG session expired or not signed in. Please reconnect your account.".to_string(),
        ));
    }

    Ok(String::new())
}

fn is_login_or_oauth_page(url_str: &str) -> bool {
    let lower = url_str.to_ascii_lowercase();
    lower.is_empty()
        || lower.contains("/login")
        || lower.contains("oauth")
        || lower.contains("steamcommunity.com")
        || lower.contains("epicgames.com")
        || lower.contains("challenges.cloudflare.com")
}

/// Normalizes a PoE 2 profile URL handle (e.g. `xDeadGEM-1234` or `xDeadGEM%231234`)
/// into the canonical `AccountName#1234` discriminator format.
pub fn normalize_profile_handle(raw: &str) -> String {
    let decoded = raw
        .trim()
        .replace("%23", "#")
        .replace("%20", " ")
        .replace('+', " ");

    if decoded.contains('#') {
        return decoded;
    }

    // GGG profile URLs replace `#1234` with `-1234` (4 trailing digits)
    if let Some(idx) = decoded.rfind('-') {
        let suffix = &decoded[idx + 1..];
        if suffix.len() == 4 && suffix.chars().all(|c| c.is_ascii_digit()) && idx > 0 {
            return format!("{}#{}", &decoded[..idx], suffix);
        }
    }

    decoded
}

pub fn extract_account_name_from_title(title: &str) -> Option<String> {
    let marker = "[EV2ACCT:";
    let start = title.find(marker)? + marker.len();
    let rest = &title[start..];
    let end = rest.find(']')?;
    let raw = rest[..end].trim();
    if raw.is_empty() {
        None
    } else {
        Some(normalize_profile_handle(raw))
    }
}

pub fn extract_account_name_from_url(url_str: &str) -> Option<String> {
    let marker = "/account/view-profile/";
    let idx = url_str.find(marker)? + marker.len();
    let rest = &url_str[idx..];
    let segment = rest
        .split(&['/', '?', '#'][..])
        .next()
        .unwrap_or("")
        .trim();
    if segment.is_empty() {
        None
    } else {
        Some(normalize_profile_handle(segment))
    }
}

pub fn extract_account_name_from_html(html: &str) -> Option<String> {
    let marker = "/account/view-profile/";
    let idx = html.find(marker)? + marker.len();
    let rest = &html[idx..];
    let segment = rest
        .split(&['"', '\'', '/', '?', '#', '<', '>'][..])
        .next()
        .unwrap_or("")
        .trim();
    if segment.is_empty() {
        None
    } else {
        Some(normalize_profile_handle(segment))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_poe2_discriminator_from_title_url_and_html() {
        assert_eq!(
            extract_account_name_from_title("Account - Path of Exile [EV2ACCT:xDeadGEM-4821]"),
            Some("xDeadGEM#4821".to_string())
        );
        assert_eq!(
            extract_account_name_from_url("https://www.pathofexile.com/account/view-profile/Exile_Hero-0099/characters"),
            Some("Exile_Hero#0099".to_string())
        );
        assert_eq!(
            extract_account_name_from_html(r#"<div class="profile-link"><a href="/account/view-profile/My-Name-7712">Profile</a></div>"#),
            Some("My-Name#7712".to_string())
        );
        assert_eq!(
            normalize_profile_handle("PlainName"),
            "PlainName".to_string()
        );
    }

    #[test]
    fn validates_manual_poesessid_and_rejects_malformed_cookie_headers() {
        let ok = validate_manual_session_secrets(
            "  0123456789abcdef0123456789abcdef  ",
            Some("  cf_token_abc123  "),
        )
        .expect("valid hex POESESSID should succeed");
        assert_eq!(ok.poesessid, "0123456789abcdef0123456789abcdef");
        assert_eq!(ok.cf_clearance.as_deref(), Some("cf_token_abc123"));

        assert!(validate_manual_session_secrets("short", None).is_err());
        assert!(
            validate_manual_session_secrets("POESESSID=0123456789abcdef; other=1", None).is_err()
        );
        assert!(
            validate_manual_session_secrets("0123456789abcdef 0123456789abcdef", None).is_err()
        );
    }
}
