pub mod detect;
pub mod locales;
pub mod parser;
pub mod transitions;
pub mod whispers;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::{debug, info};

use crate::client_log::parser::{
    compile_custom_whisper_regexes, extract_log_date_prefix,
    hydrate_state_from_tail_bytes_with_regexes, parse_client_log_line,
    parse_ui_scene_overlay_transition, ClientLogEvent, HydratedLogState,
};
use crate::client_log::transitions::ZoneTransitionReducer;
use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

/// Live poll interval (400 ms keeps Trade Whispers & Act Tracker crisp with minimal idle I/O).
const LIVE_POLL_INTERVAL: Duration = Duration::from_millis(400);
/// Cap single live tick read so sudden massive log bursts cannot spike memory.
const MAX_LIVE_READ_BYTES: usize = 1024 * 1024;
/// Initial silent startup tail hydration window (128 KB).
pub const STARTUP_HYDRATE_INITIAL_BYTES: usize = 128 * 1024;
/// Maximum widening scan window (1 MB) if heavy chat spam pushed zone lines past the last 128 KB.
pub const STARTUP_HYDRATE_MAX_BYTES: usize = 1024 * 1024;
/// Bounded reverse chunk size for "Import Today's Log".
pub const TODAY_IMPORT_CHUNK_BYTES: usize = 256 * 1024;
/// Hard cap for "Import Today's Log" backward scan (16 MB max — never loads multi-GB logs).
pub const TODAY_IMPORT_MAX_SCAN_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientLogStatus {
    pub configured_path: String,
    pub file_exists: bool,
    pub file_size_bytes: u64,
    pub watching: bool,
    pub last_event_at: Option<i64>,
    pub events_processed: u64,
    pub last_zone_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneEnteredCompatEvent {
    pub zone_name: String,
    pub detected_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerDiedEvent {
    pub character_name: String,
    pub zone_name: Option<String>,
    pub area_level: Option<u32>,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportTodayResult {
    pub today_date: String,
    pub lines_scanned: usize,
    pub events_parsed: usize,
    pub map_runs_imported: usize,
    pub campaign_splits_imported: usize,
    pub leveling_events_imported: usize,
    pub whispers_imported: usize,
    pub detected_character: Option<String>,
    pub truncated_by_cap: bool,
}

pub struct ClientLogService {
    tx: broadcast::Sender<ClientLogEvent>,
    status: Mutex<ClientLogStatus>,
    shutdown: Arc<AtomicBool>,
}

impl Default for ClientLogService {
    fn default() -> Self {
        let (tx, _rx) = broadcast::channel(256);
        Self {
            tx,
            status: Mutex::new(ClientLogStatus::default()),
            shutdown: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl ClientLogService {
    pub fn subscribe(&self) -> broadcast::Receiver<ClientLogEvent> {
        self.tx.subscribe()
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }

    pub fn get_status(&self, db: &Database) -> AppResult<ClientLogStatus> {
        let settings = db.get_settings()?;
        let raw_path = settings.client_txt_path.trim().to_string();
        let (exists, size) = if raw_path.is_empty() {
            (false, 0)
        } else {
            let p = PathBuf::from(&raw_path);
            match std::fs::metadata(&p) {
                Ok(meta) if meta.is_file() => (true, meta.len()),
                _ => (false, 0),
            }
        };

        let mut st = self
            .status
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?
            .clone();
        st.configured_path = raw_path;
        st.file_exists = exists;
        st.file_size_bytes = size;
        if !exists {
            st.watching = false;
        }
        Ok(st)
    }

    /// Spawns the ONE unified async `Client.txt` tailer for the entire application.
    /// Seeks to EOF on live start, recovers cleanly from Windows file truncation/rotation,
    /// preserves partial trailing lines across ticks, and broadcasts typed `ClientLogEvent`s.
    pub fn spawn_watcher(&self, app: AppHandle) {
        let shutdown = self.shutdown.clone();
        tauri::async_runtime::spawn(async move {
            let mut tracked_path: Option<PathBuf> = None;
            let mut offset: u64 = 0;
            let mut pending_line_bytes: Vec<u8> = Vec::new();
            let mut cached_regex_sources: Vec<String> = Vec::new();
            let mut compiled_regexes = Vec::new();
            let mut reducer = ZoneTransitionReducer::new();
            let mut last_auto_detect_attempt: Option<std::time::Instant> = None;

            let dispatch_live_event = |app: &AppHandle,
                                       svc: &ClientLogService,
                                       event: ClientLogEvent| {
                if let ClientLogEvent::ZoneTransition(ref tr) = event {
                    if !tr.is_enrichment {
                        let _ = app.emit(
                            "client-zone-entered",
                            &ZoneEnteredCompatEvent {
                                zone_name: tr.display_label.clone(),
                                detected_at: tr.timestamp,
                            },
                        );
                    }
                    if let Ok(mut st) = svc.status.lock() {
                        st.last_event_at = Some(unix_timestamp());
                        st.events_processed = st.events_processed.saturating_add(1);
                        st.last_zone_name = Some(tr.display_label.clone());
                    }
                } else if let Ok(mut st) = svc.status.lock() {
                    st.last_event_at = Some(unix_timestamp());
                    st.events_processed = st.events_processed.saturating_add(1);
                }

                // Never log full DMs, player names, or raw clipboard/whisper bodies even in debug mode.
                debug!(
                    "ClientLogService live event kind={}",
                    redacted_event_summary(&event)
                );
                let _ = svc.tx.send(event);
            };

            loop {
                let game_detected = app
                    .try_state::<crate::state::OverlayRuntimeState>()
                    .and_then(|st| st.game_window.lock().ok().map(|gw| gw.detected))
                    .unwrap_or(false);
                let poll_delay = if game_detected {
                    LIVE_POLL_INTERVAL
                } else {
                    Duration::from_millis(2000)
                };
                tokio::time::sleep(poll_delay).await;
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }

                let (settings, svc) = match (
                    app.try_state::<Database>().and_then(|db| db.get_settings().ok()),
                    app.try_state::<ClientLogService>(),
                ) {
                    (Some(s), Some(svc)) => (s, svc),
                    _ => continue,
                };

                if settings.custom_whisper_regexes != cached_regex_sources {
                    cached_regex_sources = settings.custom_whisper_regexes.clone();
                    compiled_regexes = compile_custom_whisper_regexes(&cached_regex_sources);
                }

                let mut raw_path = settings.client_txt_path.trim().to_string();
                if raw_path.is_empty() {
                    let should_probe = last_auto_detect_attempt
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
                    if should_probe {
                        last_auto_detect_attempt = Some(std::time::Instant::now());
                        if let Ok(Some(detected)) =
                            tokio::task::spawn_blocking(detect::detect_client_txt_path).await
                        {
                            raw_path = detected.clone();
                            if let Some(db) = app.try_state::<Database>() {
                                let mut next = settings.clone();
                                next.client_txt_path = detected;
                                if let Ok(saved) = db.save_settings(&next) {
                                    let _ = app.emit("settings-updated", &saved);
                                }
                            }
                        }
                    }
                }
                if raw_path.is_empty() {
                    tracked_path = None;
                    offset = 0;
                    pending_line_bytes.clear();
                    if let Ok(mut st) = svc.status.lock() {
                        st.watching = false;
                        st.file_exists = false;
                        st.file_size_bytes = 0;
                    }
                    continue;
                }

                let path = PathBuf::from(&raw_path);
                let path_for_meta = path.clone();
                let meta_len = match tokio::task::spawn_blocking(move || {
                    std::fs::metadata(&path_for_meta)
                        .ok()
                        .filter(|m| m.is_file())
                        .map(|m| m.len())
                })
                .await
                {
                    Ok(Some(len)) => len,
                    _ => {
                        if let Ok(mut st) = svc.status.lock() {
                            st.watching = false;
                            st.file_exists = false;
                            st.file_size_bytes = 0;
                        }
                        continue;
                    }
                };

                // On first attach or path change: silently hydrate current zone / GamePhase /
                // party evidence from tail using ONE coherent EOF cutoff for both scan and live
                // tail offset, then seek to that exact EOF so historical events never fire live alerts!
                if tracked_path.as_ref() != Some(&path) {
                    pending_line_bytes.clear();
                    reducer.reset_stream();
                    tracked_path = Some(path.clone());

                    let path_for_hydrate = path.clone();
                    let regexes_for_hydrate = compiled_regexes.clone();
                    let (mut hydrated, scanned_eof) = tokio::task::spawn_blocking(move || {
                        hydrate_state_from_file_with_regexes(&path_for_hydrate, &regexes_for_hydrate)
                            .unwrap_or_else(|_| (HydratedLogState::default(), meta_len))
                    })
                    .await
                    .unwrap_or_else(|_| (HydratedLogState::default(), meta_len));
                    offset = scanned_eof;
                    hydrated.stream_reset = true;

                    if let Ok(mut st) = svc.status.lock() {
                        st.configured_path = raw_path.clone();
                        st.file_exists = true;
                        st.file_size_bytes = offset;
                        st.watching = true;
                        st.last_zone_name = hydrated.current_zone_name.clone();
                        if let Some(ts) = hydrated.last_event_timestamp {
                            st.last_event_at = Some(ts);
                        }
                    }

                    info!(
                        "ClientLogService silent startup hydration resolved zone={:?} code={:?} lvl={:?} kind={:?} evidence_count={}",
                        hydrated.current_zone_name,
                        hydrated.current_area_code,
                        hydrated.current_area_level,
                        hydrated.zone_kind,
                        hydrated.evidence.len()
                    );
                    // Always notify subscribers on attach/path-switch (including presence-only,
                    // whisper-only, or empty stream reset!)
                    let _ = svc.tx.send(ClientLogEvent::Hydrated(hydrated));

                    info!(
                        "Unified ClientLogService attached at EOF offset {} ({:?})",
                        offset, path
                    );
                    continue;
                }

                if let Ok(mut st) = svc.status.lock() {
                    st.file_exists = true;
                    st.file_size_bytes = meta_len;
                    st.watching = true;
                }

                // Check truncation/rotation BEFORE flushing expired provisional entries so stale
                // state from the previous log stream is reset and never leaks into the new stream!
                let truncated = meta_len < offset;
                if truncated {
                    reducer.reset_stream();
                    pending_line_bytes.clear();
                    let reset_state = HydratedLogState {
                        stream_reset: true,
                        ..Default::default()
                    };
                    let _ = svc.tx.send(ClientLogEvent::Hydrated(reset_state));
                } else {
                    // Flush any expired 2s provisional zone transition + buffered presence even when idle.
                    for ev in reducer.flush_expired_events(unix_timestamp()) {
                        dispatch_live_event(&app, &svc, ev);
                    }
                }

                // Short-circuit without opening the file when nothing has been appended or truncated
                if meta_len == offset {
                    continue;
                }

                let path_for_read = path.clone();
                let mut offset_copy = offset;
                let mut pending_copy = std::mem::take(&mut pending_line_bytes);
                let read_res = tokio::task::spawn_blocking(move || {
                    let res = read_appended_complete_lines(
                        &path_for_read,
                        &mut offset_copy,
                        &mut pending_copy,
                        MAX_LIVE_READ_BYTES,
                    );
                    (res, offset_copy, pending_copy)
                })
                .await;
                let new_lines = match read_res {
                    Ok((Ok(lines), next_offset, next_pending)) => {
                        offset = next_offset;
                        pending_line_bytes = next_pending;
                        if lines.is_empty() {
                            continue;
                        }
                        lines
                    }
                    Ok((Err(_), next_offset, next_pending)) => {
                        offset = next_offset;
                        pending_line_bytes = next_pending;
                        continue;
                    }
                    Err(_) => continue,
                };

                for line in new_lines {
                    // Track full-screen UI-scene overlays (`[SCENE] Set Source [Atlas]`, `[Act N]`,
                    // `[WorldMap]`) BEFORE `parse_client_log_line` / same-zone dedup so opening Atlas
                    // immediately hides any open Stash overlay and closing Atlas restores Hideout polling.
                    if let Some(ui_active) = parse_ui_scene_overlay_transition(&line) {
                        if let Some(mapping) = app.try_state::<crate::mapping::MappingService>() {
                            let changed = mapping.set_ui_scene_overlay_active(ui_active);
                            if ui_active {
                                if let Some(db) = app.try_state::<Database>() {
                                    crate::stash::tab_detector::force_hide_stash_overlay_for_ui_scene(
                                        &app,
                                        &db,
                                        &settings.league,
                                    );
                                }
                            } else if changed {
                                debug!("ClientLogService cleared UI scene overlay suppression");
                            }
                        }
                    }

                    let Some(raw_event) = parse_client_log_line(&line, &compiled_regexes) else {
                        continue;
                    };

                    for reduced in reducer.push_event(raw_event) {
                        dispatch_live_event(&app, &svc, reduced);
                    }
                }
            }
        });
    }

    /// Reads today's lines from `Client.txt` via a bounded UTF-8-safe reverse chunk reader
    /// (max 16 MB) and parses them chronologically WITHOUT broadcasting onto the live channel.
    pub fn read_and_parse_today_events(
        &self,
        db: &Database,
    ) -> AppResult<(String, usize, Vec<ClientLogEvent>, bool)> {
        let settings = db.get_settings()?;
        let raw_path = settings.client_txt_path.trim();
        if raw_path.is_empty() {
            return Err(AppError::InvalidInput(
                "Configure your Path of Exile 2 Client.txt path in Settings first.".to_string(),
            ));
        }

        let path = PathBuf::from(raw_path);
        if !path.is_file() {
            return Err(AppError::InvalidInput(format!(
                "Client.txt file not found at '{}'.",
                raw_path
            )));
        }

        let today_prefix = Local::now().format("%Y/%m/%d").to_string();
        let compiled_regexes = compile_custom_whisper_regexes(&settings.custom_whisper_regexes);

        let (lines, truncated_by_cap) = read_today_lines_bounded(
            &path,
            &today_prefix,
            TODAY_IMPORT_CHUNK_BYTES,
            TODAY_IMPORT_MAX_SCAN_BYTES,
        )?;
        let lines_scanned = lines.len();

        let mut reducer = ZoneTransitionReducer::new();
        let mut events = Vec::new();

        for line in &lines {
            if let Some(ev) = parse_client_log_line(line, &compiled_regexes) {
                events.extend(reducer.push_event(ev));
            }
        }
        events.extend(reducer.flush_all_events());

        Ok((today_prefix, lines_scanned, events, truncated_by_cap))
    }
}

/// Returns a redacted structural summary of a `ClientLogEvent` safe for diagnostic logs
/// (never includes whisper body, player names, guild tags, or account identifiers).
pub fn redacted_event_summary(event: &ClientLogEvent) -> String {
    match event {
        ClientLogEvent::Hydrated(st) => format!(
            "hydrated(kind={:?},has_code={},has_lvl={})",
            st.zone_kind,
            st.current_area_code.is_some(),
            st.detected_level.is_some()
        ),
        ClientLogEvent::AreaGenerated {
            area_level,
            zone_kind,
            ..
        } => format!("area_generated(kind={:?},lvl={area_level})", zone_kind),
        ClientLogEvent::ZoneEntered {
            from_scene_fallback,
            ..
        } => format!("zone_entered(scene={from_scene_fallback})"),
        ClientLogEvent::ZoneTransition(tr) => format!(
            "zone_transition(id={}:{},kind={:?},src={:?},enrich={})",
            tr.identity.stream_epoch,
            tr.identity.sequence,
            tr.zone_kind,
            tr.source,
            tr.is_enrichment
        ),
        ClientLogEvent::LevelUp { level, .. } => format!("level_up(lvl={level})"),
        ClientLogEvent::PlayerDeath { .. } => "player_death".to_string(),
        ClientLogEvent::PlayerAreaPresence { joined, .. } => {
            format!("player_presence(joined={joined})")
        }
        ClientLogEvent::TradeWhisper {
            direction,
            price_currency,
            stash_x,
            ..
        } => format!(
            "trade_whisper(dir={},has_cur={},has_pos={})",
            direction.as_str(),
            price_currency.is_some(),
            stash_x.is_some()
        ),
    }
}

/// Silently reads the last 128 KB of `Client.txt` (widening up to 1 MB if heavy chat spam pushed
/// the latest zone line further back) and returns both the hydrated state and the exact EOF
/// byte cutoff scanned so live tailing attaches at that same boundary without race gaps.
pub fn hydrate_state_from_file_with_regexes(
    path: &Path,
    custom_regexes: &[regex::Regex],
) -> std::io::Result<(HydratedLogState, u64)> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    if file_len == 0 {
        return Ok((HydratedLogState::default(), 0));
    }

    let windows: [usize; 3] = [
        STARTUP_HYDRATE_INITIAL_BYTES,
        512 * 1024,
        STARTUP_HYDRATE_MAX_BYTES,
    ];

    let mut last_state = HydratedLogState::default();
    for window_bytes in windows {
        let to_read = (file_len as usize).min(window_bytes);
        let start_offset = file_len - to_read as u64;
        file.seek(SeekFrom::Start(start_offset))?;
        let mut buf = vec![0u8; to_read];
        file.read_exact(&mut buf)?;

        let state =
            hydrate_state_from_tail_bytes_with_regexes(&buf, start_offset > 0, custom_regexes);
        let found_zone = state.has_zone();
        last_state = state;
        if found_zone || start_offset == 0 {
            break;
        }
    }

    Ok((last_state, file_len))
}

/// Legacy compatibility helper: hydrates state from file with default whisper templates.
pub fn hydrate_state_from_file(path: &Path) -> std::io::Result<HydratedLogState> {
    hydrate_state_from_file_with_regexes(path, &[]).map(|(st, _)| st)
}

/// Reads newly appended bytes from `path`, handling file truncation/rotation (`len < offset`)
/// and buffering any incomplete trailing line bytes across ticks so UTF-8 characters and partial
/// log writes are never split or corrupted.
pub fn read_appended_complete_lines(
    path: &Path,
    offset: &mut u64,
    pending_line_bytes: &mut Vec<u8>,
    max_read_bytes: usize,
) -> std::io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();

    if len < *offset {
        // File truncated or rotated (e.g. fresh Client.txt)
        *offset = 0;
        pending_line_bytes.clear();
    }

    if len == *offset {
        return Ok(Vec::new());
    }

    let delta = len - *offset;
    let to_read = delta.min(max_read_bytes as u64) as usize;
    // If delta exceeded max_read_bytes, advance to tail window and clear stale partial fragment
    if delta > max_read_bytes as u64 {
        pending_line_bytes.clear();
        file.seek(SeekFrom::Start(len - to_read as u64))?;
    } else {
        file.seek(SeekFrom::Start(*offset))?;
    }

    let mut buf = vec![0u8; to_read];
    file.read_exact(&mut buf)?;
    *offset = len;

    let mut combined = Vec::with_capacity(pending_line_bytes.len() + buf.len());
    combined.extend_from_slice(pending_line_bytes);
    combined.extend_from_slice(&buf);
    pending_line_bytes.clear();

    let mut lines = Vec::new();
    let mut start = 0usize;
    for (idx, &b) in combined.iter().enumerate() {
        if b == b'\n' {
            let mut slice = &combined[start..idx];
            if slice.ends_with(b"\r") {
                slice = &slice[..slice.len() - 1];
            }
            if !slice.is_empty() {
                let decoded = String::from_utf8_lossy(slice)
                    .trim_start_matches('\u{feff}')
                    .to_string();
                if !decoded.is_empty() {
                    lines.push(decoded);
                }
            }
            start = idx + 1;
        }
    }

    if start < combined.len() {
        const MAX_PENDING_LINE_BYTES: usize = 64 * 1024;
        let tail = &combined[start..];
        if tail.len() <= MAX_PENDING_LINE_BYTES {
            pending_line_bytes.extend_from_slice(tail);
        } else {
            // Bound partial-line memory if a corrupted file lacks newlines
            pending_line_bytes.extend_from_slice(&tail[tail.len() - MAX_PENDING_LINE_BYTES..]);
        }
    }

    Ok(lines)
}

/// Safeguard 4: UTF-8 safe bounded backward chunk reader for "Import Today's Log".
/// Assembles raw `Vec<u8>` slices on `b'\n'` boundaries BEFORE decoding via `String::from_utf8_lossy`
/// so multi-byte UTF-8 player or item names never corrupt across a chunk boundary.
pub fn read_today_lines_bounded(
    path: &Path,
    today_prefix: &str,
    chunk_size: usize,
    max_scan_bytes: usize,
) -> std::io::Result<(Vec<String>, bool)> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    if file_len == 0 {
        return Ok((Vec::new(), false));
    }

    let effective_chunk = chunk_size.max(64);
    let mut cursor = file_len;
    let mut bytes_scanned = 0usize;
    let mut carry_suffix: Vec<u8> = Vec::new();
    let mut collected_rev: Vec<String> = Vec::new();
    let mut reached_earlier_day = false;
    let mut truncated_by_cap = false;

    while cursor > 0 {
        if bytes_scanned >= max_scan_bytes {
            truncated_by_cap = true;
            break;
        }

        let remaining_cap = (max_scan_bytes - bytes_scanned) as u64;
        let read_len = cursor.min(effective_chunk as u64).min(remaining_cap) as usize;
        let new_cursor = cursor - read_len as u64;

        file.seek(SeekFrom::Start(new_cursor))?;
        let mut chunk = vec![0u8; read_len];
        file.read_exact(&mut chunk)?;
        bytes_scanned += read_len;

        // Join raw bytes BEFORE splitting on b'\n' and decoding UTF-8
        let mut combined = Vec::with_capacity(chunk.len() + carry_suffix.len());
        combined.extend_from_slice(&chunk);
        combined.extend_from_slice(&carry_suffix);
        carry_suffix.clear();

        let slices: Vec<&[u8]> = combined.split(|&b| b == b'\n').collect();
        let complete_start = if new_cursor > 0 {
            carry_suffix.extend_from_slice(slices[0]);
            1
        } else {
            0
        };

        for raw_line in slices[complete_start..].iter().rev() {
            let mut trimmed = *raw_line;
            if trimmed.ends_with(b"\r") {
                trimmed = &trimmed[..trimmed.len() - 1];
            }
            if trimmed.is_empty() {
                continue;
            }
            let decoded = String::from_utf8_lossy(trimmed);
            let line = decoded.trim_start_matches('\u{feff}');
            if let Some(date_prefix) = extract_log_date_prefix(line) {
                if date_prefix == today_prefix {
                    collected_rev.push(line.to_string());
                } else if date_prefix < today_prefix {
                    reached_earlier_day = true;
                    break;
                }
            }
        }

        cursor = new_cursor;
        if reached_earlier_day {
            break;
        }
    }

    collected_rev.reverse();
    Ok((collected_rev, truncated_by_cap && !reached_earlier_day))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_log_path(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "exilevault_client_log_{tag}_{}.txt",
            std::process::id()
        ));
        p
    }

    #[test]
    fn live_reader_handles_partial_utf8_writes_and_file_truncation() {
        let path = temp_log_path("trunc_partial");
        {
            let mut f = File::create(&path).expect("create temp log");
            let full_line = "2026/12/07 10:00:00 100 abc [INFO Client 1] : You have entered Clearfell.\n";
            let partial = "2026/12/07 10:01:00 200 abc [INFO Client 1] : You have entered ";
            f.write_all(full_line.as_bytes()).unwrap();
            f.write_all(partial.as_bytes()).unwrap();
        }

        let mut offset = 0u64;
        let mut pending = Vec::new();
        let first = read_appended_complete_lines(&path, &mut offset, &mut pending, 64 * 1024)
            .expect("first read");
        assert_eq!(first.len(), 1);
        assert!(first[0].contains("Clearfell"));
        assert!(!pending.is_empty());

        // Append the rest of the split line
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .expect("append");
            f.write_all(b"The Grelwood.\r\n").unwrap();
        }

        let second = read_appended_complete_lines(&path, &mut offset, &mut pending, 64 * 1024)
            .expect("second read");
        assert_eq!(second.len(), 1);
        assert!(second[0].contains("The Grelwood."));
        assert!(pending.is_empty());

        // Truncate/rotate file (shorter than current offset!)
        {
            let mut f = File::create(&path).expect("truncate file");
            f.write_all(
                "\u{feff}2026/12/07 10:05:00 50 abc [INFO Client 2] : You have entered Kingsmarch.\n"
                    .as_bytes(),
            )
            .unwrap();
        }

        let third = read_appended_complete_lines(&path, &mut offset, &mut pending, 64 * 1024)
            .expect("after truncation");
        assert_eq!(third.len(), 1);
        assert!(third[0].starts_with("2026/12/07"));
        assert!(third[0].contains("Kingsmarch"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reverse_chunk_today_reader_preserves_multibyte_utf8_across_chunk_boundary() {
        let path = temp_log_path("utf8_chunk");
        let yesterday = "2026/12/06 23:59:59 100 abc [INFO Client 1] : You have entered Old Zone.\n";
        // Include 3-byte & 4-byte UTF-8 characters (Japanese + Cyrillic + accented) positioned so a 64-byte chunk cuts right through them
        let today_1 = "2026/12/07 00:01:10 100 abc [INFO Client 1] @From 龍神_Игорь_Éclair: Hi, I would like to buy your 蒼穹의Ring listed for 5 divine in Forbidden Rites\n";
        let today_2 = "2026/12/07 00:02:15 200 abc [INFO Client 1] : You have entered Exhumed Ruins.\n";

        {
            let mut f = File::create(&path).expect("create utf8 test file");
            f.write_all(yesterday.as_bytes()).unwrap();
            f.write_all(today_1.as_bytes()).unwrap();
            f.write_all(today_2.as_bytes()).unwrap();
        }

        // Tiny 64-byte chunk size forces multi-byte UTF-8 sequence split mid-line!
        let (lines, truncated) =
            read_today_lines_bounded(&path, "2026/12/07", 64, 1024 * 1024).expect("read today");
        assert!(!truncated);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("龍神_Игорь_Éclair"));
        assert!(lines[0].contains("蒼穹의Ring"));
        assert!(!lines[0].contains('\u{fffd}')); // zero UTF-8 replacement corruption!
        assert!(lines[1].contains("Exhumed Ruins"));

        let _ = std::fs::remove_file(&path);
    }
}
