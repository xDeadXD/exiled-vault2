pub mod protocol;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Listener, Manager};
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};

use crate::auth::dpapi;
use crate::client_log::PlayerDiedEvent;
use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};
use crate::obs::protocol::{
    build_identify_frame, build_request_frame, compute_obs_v5_auth, parse_hello_frame,
    parse_request_response, should_trigger_with_cooldown, ObsEnvelope, OBS_CLOSE_AUTH_FAILED,
};

const OBS_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const OBS_IO_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsRuntimeStatus {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub cooldown_secs: u32,
    pub has_password: bool,
    /// `"disabled" | "ready" | "saved" | "offline" | "auth_failed" | "buffer_inactive" | "error"`
    pub state: String,
    pub obs_version: Option<String>,
    pub replay_buffer_active: Option<bool>,
    pub last_trigger_at: Option<i64>,
    pub last_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsTestResult {
    pub ok: bool,
    pub state: String,
    pub obs_version: Option<String>,
    pub replay_buffer_active: Option<bool>,
    pub replay_saved: bool,
    pub message: String,
}

#[derive(Debug, Default)]
struct ObsInternalState {
    last_triggered_at: Option<i64>,
    last_state: Option<String>,
    obs_version: Option<String>,
    replay_buffer_active: Option<bool>,
    last_message: Option<String>,
}

pub struct ObsService {
    state: Mutex<ObsInternalState>,
    shutdown: Arc<AtomicBool>,
}

impl Default for ObsService {
    fn default() -> Self {
        Self {
            state: Mutex::new(ObsInternalState::default()),
            shutdown: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl ObsService {
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }

    pub fn get_status(&self, db: &Database) -> AppResult<ObsRuntimeStatus> {
        let settings = db.get_settings()?;
        let has_password = db.has_obs_encrypted_password()?;
        let st = self
            .state
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let state_label = if !settings.obs_enabled {
            "disabled".to_string()
        } else {
            st.last_state.clone().unwrap_or_else(|| "ready".to_string())
        };

        Ok(ObsRuntimeStatus {
            enabled: settings.obs_enabled,
            host: settings.obs_host,
            port: settings.obs_port,
            cooldown_secs: settings.obs_cooldown_secs,
            has_password,
            state: state_label,
            obs_version: st.obs_version.clone(),
            replay_buffer_active: st.replay_buffer_active,
            last_trigger_at: st.last_triggered_at,
            last_message: st.last_message.clone(),
        })
    }

    /// Encrypts the OBS WebSocket v5 password with Windows DPAPI and stores ONLY ciphertext in SQLite.
    pub fn save_password(&self, db: &Database, plaintext: &str) -> AppResult<ObsRuntimeStatus> {
        let trimmed = plaintext.trim();
        if trimmed.is_empty() {
            db.clear_obs_encrypted_password()?;
        } else {
            let encrypted_b64 = dpapi::protect_string_b64(trimmed)?;
            db.save_obs_encrypted_password(&encrypted_b64)?;
        }
        self.get_status(db)
    }

    pub fn clear_password(&self, db: &Database) -> AppResult<ObsRuntimeStatus> {
        db.clear_obs_encrypted_password()?;
        self.get_status(db)
    }

    fn load_decrypted_password(&self, db: &Database) -> AppResult<Option<String>> {
        let Some(enc) = db.load_obs_encrypted_password()? else {
            return Ok(None);
        };
        let plain = dpapi::unprotect_string_b64(&enc)?;
        Ok(Some(plain))
    }

    /// Subscribes cleanly to Slice 5's live `"player-died"` event from `MappingService` / `ClientLogService`.
    /// Never blocks game input and fails silently with a non-blocking status log if OBS is closed.
    pub fn attach_death_listener(&self, app: AppHandle) {
        let shutdown = self.shutdown.clone();
        let listen_app = app.clone();
        app.listen("player-died", move |event| {
            if shutdown.load(Ordering::SeqCst) {
                return;
            }
            let died: Option<PlayerDiedEvent> = serde_json::from_str(event.payload()).ok();
            let handle = listen_app.clone();
            tauri::async_runtime::spawn(async move {
                let (Some(db), Some(obs)) = (
                    handle.try_state::<Database>(),
                    handle.try_state::<ObsService>(),
                ) else {
                    return;
                };
                obs.handle_player_died(&handle, &db, died.as_ref()).await;
            });
        });
    }

    async fn handle_player_died(
        &self,
        app: &AppHandle,
        db: &Database,
        died: Option<&PlayerDiedEvent>,
    ) {
        let Ok(settings) = db.get_settings() else {
            return;
        };
        if !settings.obs_enabled {
            return;
        }

        let now = unix_timestamp();
        {
            let Ok(mut st) = self.state.lock() else {
                return;
            };
            if !should_trigger_with_cooldown(st.last_triggered_at, now, settings.obs_cooldown_secs) {
                return;
            }
            // Stamp cooldown immediately so rapid duplicate death lines never spam OBS
            st.last_triggered_at = Some(now);
        }

        let password = self.load_decrypted_password(db).ok().flatten();
        let res = execute_save_replay_buffer(
            &settings.obs_host,
            settings.obs_port,
            password.as_deref(),
        )
        .await;

        let zone_label = died
            .and_then(|d| d.zone_name.as_deref())
            .unwrap_or("PoE 2");

        if let Ok(mut st) = self.state.lock() {
            st.obs_version = res.obs_version.clone().or_else(|| st.obs_version.clone());
            st.replay_buffer_active = res.replay_buffer_active;
            st.last_state = Some(res.state.clone());
            st.last_message = Some(if res.replay_saved {
                format!("Saved death replay ({zone_label})")
            } else {
                res.message.clone()
            });
        }

        if res.replay_saved {
            info!("OBS WebSocket v5 saved death replay clip ({zone_label})");
        } else {
            warn!("OBS death replay skipped ({}): {}", res.state, res.message);
        }

        if let Ok(status) = self.get_status(db) {
            let _ = app.emit("obs-status-updated", &status);
        }
    }

    /// Interactive test triggered from Settings → OBS Death Replay card.
    pub async fn test_connection_and_save_replay(
        &self,
        app: &AppHandle,
        db: &Database,
        host_override: Option<String>,
        port_override: Option<u16>,
        password_override: Option<String>,
    ) -> AppResult<ObsTestResult> {
        let settings = db.get_settings()?;
        let saved_host = settings.obs_host.trim().to_string();
        let host = host_override
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| saved_host.clone());
        let port = port_override.filter(|&p| p > 0).unwrap_or(settings.obs_port);
        // Never send the stored DPAPI OBS password to a different unsaved host override!
        let is_same_saved_host = host.eq_ignore_ascii_case(&saved_host);
        let password = match password_override
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
        {
            Some(p) => Some(p),
            None if is_same_saved_host => self.load_decrypted_password(db)?,
            None => None,
        };

        let res = execute_save_replay_buffer(&host, port, password.as_deref()).await;

        if let Ok(mut st) = self.state.lock() {
            st.obs_version = res.obs_version.clone();
            st.replay_buffer_active = res.replay_buffer_active;
            st.last_state = Some(res.state.clone());
            st.last_message = Some(res.message.clone());
            if res.replay_saved {
                st.last_triggered_at = Some(unix_timestamp());
            }
        }

        if let Ok(status) = self.get_status(db) {
            let _ = app.emit("obs-status-updated", &status);
        }

        Ok(res)
    }
}

/// Validates that an OBS WebSocket host is strictly local loopback or an RFC1918 / ULA private
/// LAN address (plaintext `ws://` must never send OBS auth challenges to public internet hosts).
pub fn is_allowed_obs_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
        || trimmed.contains(['/', '\\', '@', '?', '#'])
    {
        return false;
    }
    if trimmed.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    match unbracketed.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00
        }
        Err(_) => false,
    }
}

/// Executes one self-contained OBS WebSocket v5 session:
/// `Hello` (op 0) -> optional SHA-256 salted auth -> `Identify` (op 1) -> `Identified` (op 2)
/// -> `GetReplayBufferStatus` (op 6) -> `SaveReplayBuffer` (op 6) -> `RequestResponse` (op 7).
pub async fn execute_save_replay_buffer(
    host: &str,
    port: u16,
    password: Option<&str>,
) -> ObsTestResult {
    let clean_host = host.trim();
    if !is_allowed_obs_host(clean_host) {
        return ObsTestResult {
            ok: false,
            state: "error".to_string(),
            obs_version: None,
            replay_buffer_active: None,
            replay_saved: false,
            message: "OBS host must be localhost (127.0.0.1) or a local private network IP."
                .to_string(),
        };
    }

    let formatted_host = if clean_host.contains(':') && !clean_host.starts_with('[') {
        format!("[{clean_host}]")
    } else {
        clean_host.to_string()
    };
    let ws_url = format!("ws://{formatted_host}:{port}");
    let (mut ws, _) = match timeout(OBS_CONNECT_TIMEOUT, connect_async(&ws_url)).await {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => {
            return ObsTestResult {
                ok: false,
                state: "offline".to_string(),
                obs_version: None,
                replay_buffer_active: None,
                replay_saved: false,
                message: format!(
                    "Could not reach OBS at {ws_url} ({err}). Ensure OBS Studio is running with Tools → WebSocket Server enabled."
                ),
            };
        }
        Err(_) => {
            return ObsTestResult {
                ok: false,
                state: "offline".to_string(),
                obs_version: None,
                replay_buffer_active: None,
                replay_saved: false,
                message: format!("Timed out connecting to OBS WebSocket at {ws_url}."),
            };
        }
    };

    // 1. Read Hello (op: 0)
    let hello_text = match read_next_text_frame(&mut ws).await {
        Ok(t) => t,
        Err(msg) => {
            return ObsTestResult {
                ok: false,
                state: "error".to_string(),
                obs_version: None,
                replay_buffer_active: None,
                replay_saved: false,
                message: msg,
            };
        }
    };
    let hello = match parse_hello_frame(&hello_text) {
        Ok(h) => h,
        Err(msg) => {
            return ObsTestResult {
                ok: false,
                state: "error".to_string(),
                obs_version: None,
                replay_buffer_active: None,
                replay_saved: false,
                message: msg,
            };
        }
    };
    let obs_ver = if hello.obs_web_socket_version.is_empty() {
        None
    } else {
        Some(hello.obs_web_socket_version.clone())
    };

    // 2. Compute optional SHA-256 auth & send Identify (op: 1)
    let auth_token = if let Some(ref auth_req) = hello.authentication {
        let Some(pw) = password.filter(|s| !s.is_empty()) else {
            let _ = ws.close(None).await;
            return ObsTestResult {
                ok: false,
                state: "auth_failed".to_string(),
                obs_version: obs_ver,
                replay_buffer_active: None,
                replay_saved: false,
                message: "OBS WebSocket requires a password — save your Server Password first."
                    .to_string(),
            };
        };
        Some(compute_obs_v5_auth(pw, &auth_req.salt, &auth_req.challenge))
    } else {
        None
    };

    let identify = build_identify_frame(hello.rpc_version, auth_token.as_deref());
    if let Err(err) = timeout(OBS_IO_TIMEOUT, ws.send(Message::Text(identify.to_string().into()))).await {
        return ObsTestResult {
            ok: false,
            state: "error".to_string(),
            obs_version: obs_ver,
            replay_buffer_active: None,
            replay_saved: false,
            message: format!("Failed sending OBS Identify frame: {err}"),
        };
    }

    // 3. Await Identified (op: 2) or detect Close(4009) Authentication Failed
    match await_identified(&mut ws).await {
        Ok(()) => {}
        Err((state, msg)) => {
            return ObsTestResult {
                ok: false,
                state,
                obs_version: obs_ver,
                replay_buffer_active: None,
                replay_saved: false,
                message: msg,
            };
        }
    }

    // 4. Check Replay Buffer status first so we can report cleanly if inactive
    let status_req_id = format!("ev2-status-{}", unix_timestamp());
    let status_req = build_request_frame("GetReplayBufferStatus", &status_req_id);
    let mut buffer_active: Option<bool> = None;
    if timeout(
        OBS_IO_TIMEOUT,
        ws.send(Message::Text(status_req.to_string().into())),
    )
    .await
    .is_ok()
    {
        if let Ok(resp) = await_request_response(&mut ws, &status_req_id).await {
            if resp.request_status.result {
                buffer_active = resp
                    .response_data
                    .as_ref()
                    .and_then(|d| d.get("outputActive"))
                    .and_then(|v| v.as_bool());
            }
        }
    }

    if buffer_active == Some(false) {
        let _ = ws.close(None).await;
        return ObsTestResult {
            ok: true,
            state: "buffer_inactive".to_string(),
            obs_version: obs_ver,
            replay_buffer_active: Some(false),
            replay_saved: false,
            message: "Connected to OBS WebSocket v5, but Replay Buffer is not running. Click 'Start Replay Buffer' in OBS.".to_string(),
        };
    }

    // 5. Send SaveReplayBuffer (op: 6) & read RequestResponse (op: 7)
    let save_req_id = format!("ev2-replay-{}", unix_timestamp());
    let save_req = build_request_frame("SaveReplayBuffer", &save_req_id);
    if let Err(err) = timeout(
        OBS_IO_TIMEOUT,
        ws.send(Message::Text(save_req.to_string().into())),
    )
    .await
    {
        return ObsTestResult {
            ok: false,
            state: "error".to_string(),
            obs_version: obs_ver,
            replay_buffer_active: buffer_active,
            replay_saved: false,
            message: format!("Failed sending SaveReplayBuffer request: {err}"),
        };
    }

    let result = match await_request_response(&mut ws, &save_req_id).await {
        Ok(resp) => {
            if resp.request_status.result {
                ObsTestResult {
                    ok: true,
                    state: "saved".to_string(),
                    obs_version: obs_ver,
                    replay_buffer_active: Some(true),
                    replay_saved: true,
                    message: "Connected to OBS WebSocket v5 and saved Replay Buffer clip!"
                        .to_string(),
                }
            } else {
                let comment = resp
                    .request_status
                    .comment
                    .unwrap_or_else(|| format!("OBS status code {}", resp.request_status.code));
                let is_inactive = resp.request_status.code == 500 || resp.request_status.code == 501;
                ObsTestResult {
                    ok: is_inactive,
                    state: if is_inactive {
                        "buffer_inactive".to_string()
                    } else {
                        "error".to_string()
                    },
                    obs_version: obs_ver,
                    replay_buffer_active: if is_inactive { Some(false) } else { buffer_active },
                    replay_saved: false,
                    message: format!("OBS rejected SaveReplayBuffer: {comment}"),
                }
            }
        }
        Err(msg) => ObsTestResult {
            ok: false,
            state: "error".to_string(),
            obs_version: obs_ver,
            replay_buffer_active: buffer_active,
            replay_saved: false,
            message: msg,
        },
    };

    let _ = ws.close(None).await;
    result
}

async fn read_next_text_frame<S>(ws: &mut S) -> Result<String, String>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match timeout(OBS_IO_TIMEOUT, ws.next()).await {
            Ok(Some(Ok(Message::Text(txt)))) => return Ok(txt.to_string()),
            Ok(Some(Ok(Message::Ping(_)))) => continue,
            Ok(Some(Ok(Message::Close(frame)))) => {
                if let Some(cf) = frame {
                    let code: u16 = cf.code.into();
                    return Err(format!("OBS closed connection (code {code}: {})", cf.reason));
                }
                return Err("OBS closed connection unexpectedly.".to_string());
            }
            Ok(Some(Err(err))) => return Err(format!("OBS WebSocket read error: {err}")),
            Ok(None) => return Err("OBS WebSocket stream ended unexpectedly.".to_string()),
            Err(_) => return Err("Timed out waiting for OBS WebSocket response.".to_string()),
            _ => continue,
        }
    }
}

async fn await_identified<S>(ws: &mut S) -> Result<(), (String, String)>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match timeout(OBS_IO_TIMEOUT, ws.next()).await {
            Ok(Some(Ok(Message::Text(txt)))) => {
                if let Ok(env) = serde_json::from_str::<ObsEnvelope>(&txt) {
                    if env.op == 2 {
                        return Ok(());
                    }
                }
            }
            Ok(Some(Ok(Message::Close(frame)))) => {
                if let Some(cf) = frame {
                    let code: u16 = cf.code.into();
                    if code == OBS_CLOSE_AUTH_FAILED {
                        return Err((
                            "auth_failed".to_string(),
                            "OBS authentication failed (code 4009) — verify your WebSocket Server Password.".to_string(),
                        ));
                    }
                    return Err((
                        "error".to_string(),
                        format!("OBS rejected Identify (code {code}: {})", cf.reason),
                    ));
                }
                return Err((
                    "auth_failed".to_string(),
                    "OBS closed connection during Identify — check your WebSocket password.".to_string(),
                ));
            }
            Ok(Some(Ok(Message::Ping(_)))) => continue,
            Ok(Some(Err(err))) => return Err(("error".to_string(), format!("OBS error: {err}"))),
            Ok(None) => {
                return Err((
                    "auth_failed".to_string(),
                    "OBS disconnected before Identified.".to_string(),
                ))
            }
            Err(_) => {
                return Err((
                    "offline".to_string(),
                    "Timed out waiting for OBS Identified handshake.".to_string(),
                ))
            }
            _ => continue,
        }
    }
}

async fn await_request_response<S>(
    ws: &mut S,
    expected_id: &str,
) -> Result<protocol::ObsRequestResponseData, String>
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    for _ in 0..8 {
        let text = read_next_text_frame(ws).await?;
        if let Some(resp) = parse_request_response(&text)? {
            if resp.request_id == expected_id {
                return Ok(resp);
            }
        }
    }
    Err("Did not receive matching OBS RequestResponse frame.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obs_host_validation_allows_local_and_lan_only() {
        assert!(is_allowed_obs_host("127.0.0.1"));
        assert!(is_allowed_obs_host("localhost"));
        assert!(is_allowed_obs_host("::1"));
        assert!(is_allowed_obs_host("192.168.1.42"));
        assert!(is_allowed_obs_host("10.0.0.5"));
        assert!(is_allowed_obs_host("172.16.0.10"));

        assert!(!is_allowed_obs_host(""));
        assert!(!is_allowed_obs_host("attacker.example.com"));
        assert!(!is_allowed_obs_host("8.8.8.8"));
        assert!(!is_allowed_obs_host("127.0.0.1:4455"));
        assert!(!is_allowed_obs_host("127.0.0.1/path"));
    }
}
