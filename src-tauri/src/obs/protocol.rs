use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Official OBS WebSocket v5 close code when password authentication fails.
pub const OBS_CLOSE_AUTH_FAILED: u16 = 4009;

/// Official OBS WebSocket v5 authentication hash:
/// `base64_secret = base64(sha256(password + salt))`
/// `authentication = base64(sha256(base64_secret + challenge))`
pub fn compute_obs_v5_auth(password: &str, salt: &str, challenge: &str) -> String {
    let mut h1 = Sha256::new();
    h1.update(password.as_bytes());
    h1.update(salt.as_bytes());
    let base64_secret = BASE64.encode(h1.finalize());

    let mut h2 = Sha256::new();
    h2.update(base64_secret.as_bytes());
    h2.update(challenge.as_bytes());
    BASE64.encode(h2.finalize())
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ObsHelloAuth {
    pub challenge: String,
    pub salt: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ObsHelloData {
    #[serde(default)]
    pub obs_web_socket_version: String,
    #[serde(default = "default_rpc_version")]
    pub rpc_version: u32,
    #[serde(default)]
    pub authentication: Option<ObsHelloAuth>,
}

fn default_rpc_version() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct ObsEnvelope {
    pub op: u8,
    #[serde(default)]
    pub d: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ObsRequestStatus {
    pub result: bool,
    pub code: i64,
    #[serde(default)]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ObsRequestResponseData {
    pub request_type: String,
    pub request_id: String,
    pub request_status: ObsRequestStatus,
    #[serde(default)]
    pub response_data: Option<Value>,
}

/// Builds an OBS WebSocket v5 `Identify` (`op: 1`) JSON frame.
/// Omits `authentication` cleanly when OBS does not require a password.
pub fn build_identify_frame(
    rpc_version: u32,
    auth_payload: Option<&str>,
) -> Value {
    let mut d = serde_json::Map::new();
    d.insert("rpcVersion".to_string(), json!(rpc_version.max(1)));
    if let Some(auth) = auth_payload {
        d.insert("authentication".to_string(), json!(auth));
    }
    // Subscribe to 0 events — ExileVault II only executes one-shot replay buffer commands.
    d.insert("eventSubscriptions".to_string(), json!(0));
    json!({
        "op": 1,
        "d": Value::Object(d)
    })
}

/// Builds an OBS WebSocket v5 `Request` (`op: 6`) JSON frame.
pub fn build_request_frame(request_type: &str, request_id: &str) -> Value {
    json!({
        "op": 6,
        "d": {
            "requestType": request_type,
            "requestId": request_id
        }
    })
}

/// Parses an OBS WebSocket v5 `Hello` (`op: 0`) message.
pub fn parse_hello_frame(text: &str) -> Result<ObsHelloData, String> {
    let env: ObsEnvelope =
        serde_json::from_str(text).map_err(|e| format!("Invalid OBS JSON frame: {e}"))?;
    if env.op != 0 {
        return Err(format!("Expected OBS Hello (op 0), got op {}", env.op));
    }
    serde_json::from_value(env.d).map_err(|e| format!("Invalid OBS Hello payload: {e}"))
}

/// Parses an OBS WebSocket v5 `RequestResponse` (`op: 7`) message.
pub fn parse_request_response(text: &str) -> Result<Option<ObsRequestResponseData>, String> {
    let env: ObsEnvelope =
        serde_json::from_str(text).map_err(|e| format!("Invalid OBS JSON frame: {e}"))?;
    if env.op != 7 {
        return Ok(None);
    }
    let parsed: ObsRequestResponseData = serde_json::from_value(env.d)
        .map_err(|e| format!("Invalid OBS RequestResponse payload: {e}"))?;
    Ok(Some(parsed))
}

/// Returns `true` when enough cooldown seconds have elapsed since the previous death replay trigger.
pub fn should_trigger_with_cooldown(
    last_triggered_at: Option<i64>,
    now_secs: i64,
    cooldown_secs: u32,
) -> bool {
    match last_triggered_at {
        None => true,
        Some(prev) => now_secs.saturating_sub(prev) >= i64::from(cooldown_secs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obs_v5_sha256_auth_matches_official_spec_test_vector() {
        // Official OBS WebSocket v5 protocol.md test vector
        let password = "supersecretpassword";
        let salt = "lM1GncleQOaCu9lT1yeUZhFYVE8STRh1GChV623718M=";
        let challenge = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeagFZoGbergM=";

        let auth = compute_obs_v5_auth(password, salt, challenge);
        assert_eq!(auth, "tCaMFwn0eUuG+inP6HDOf48sWjv4otcW5DcoDSNvKjQ=");
    }

    #[test]
    fn builds_and_parses_obs_v5_hello_identify_and_request_frames() {
        let hello_raw = r#"{
            "op": 0,
            "d": {
                "obsWebSocketVersion": "5.5.4",
                "rpcVersion": 1,
                "authentication": {
                    "challenge": "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeagFZoGbergM=",
                    "salt": "lM1GncleQOaCu9lT1yeUZhFYVE8STRh1GChV623718M="
                }
            }
        }"#;
        let hello = parse_hello_frame(hello_raw).expect("parse hello");
        assert_eq!(hello.obs_web_socket_version, "5.5.4");
        assert_eq!(hello.rpc_version, 1);
        let auth_cfg = hello.authentication.expect("auth present");
        let token = compute_obs_v5_auth("supersecretpassword", &auth_cfg.salt, &auth_cfg.challenge);

        let identify_auth = build_identify_frame(hello.rpc_version, Some(&token));
        assert_eq!(identify_auth["op"], 1);
        assert_eq!(identify_auth["d"]["authentication"], token);

        let identify_no_auth = build_identify_frame(1, None);
        assert!(identify_no_auth["d"].get("authentication").is_none());

        let req = build_request_frame("SaveReplayBuffer", "ev2-123");
        assert_eq!(req["op"], 6);
        assert_eq!(req["d"]["requestType"], "SaveReplayBuffer");

        let resp_raw = r#"{
            "op": 7,
            "d": {
                "requestType": "SaveReplayBuffer",
                "requestId": "ev2-123",
                "requestStatus": { "result": true, "code": 100 }
            }
        }"#;
        let resp = parse_request_response(resp_raw)
            .expect("parse response")
            .expect("op 7");
        assert!(resp.request_status.result);
        assert_eq!(resp.request_status.code, 100);
    }

    #[test]
    fn cooldown_debounce_prevents_multi_death_spam() {
        assert!(should_trigger_with_cooldown(None, 1000, 20));
        assert!(!should_trigger_with_cooldown(Some(1000), 1005, 20));
        assert!(!should_trigger_with_cooldown(Some(1000), 1019, 20));
        assert!(should_trigger_with_cooldown(Some(1000), 1020, 20));
        assert!(should_trigger_with_cooldown(Some(1000), 1050, 20));
    }
}
