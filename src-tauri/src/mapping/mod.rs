pub mod analytics;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::debug;

use crate::client_log::parser::{
    classify_zone_name, humanize_area_code, is_confirmed_campaign_area_code, is_endgame_town,
    is_ignored_scene_name, ClientLogEvent, ZoneKind,
};
use crate::client_log::transitions::{
    TransitionIdentity, TransitionSource, ZoneTransition, ZoneTransitionReducer,
};
use crate::client_log::PlayerDiedEvent;
use crate::db::{
    unix_timestamp, Database, DetectedCharacterProfile, MapRunRecord, MapRunUpdate,
    MappingSessionRecord, NewMapRun,
};
use crate::error::{AppError, AppResult};
use crate::mapping::analytics::{
    compute_campaign_summary, compute_leveling_splits, compute_mapping_summary,
    CampaignSplitsSummary, LevelingSplitRow, LevelingSummaryMetrics, MappingSummaryMetrics,
};
use crate::state::OverlayRuntimeState;

/// Maximum pause window (15 min) for Safeguard 1: resuming an open map portal
/// when PoE 2 logs `: You have entered <Map>.` without a fresh `Generating level` line.
const NO_SEED_PORTAL_REENTRY_WINDOW_SECS: i64 = 15 * 60;

/// Cap single inter-map hideout gap attributed to a closing run (30 min) so overnight AFK
/// never distorts Hideout %.
const MAX_SINGLE_HIDEOUT_GAP_SECS: i64 = 30 * 60;

/// Unfocused PoE 2 inactivity threshold (10 min without `Client.txt` gameplay heartbeat)
/// before automatically pausing session accumulation. Focused PoE 2 stays active.
const SESSION_INACTIVITY_PAUSE_SECS: i64 = 10 * 60;

/// Maximum seconds a single 5s background tick can add (protects against OS sleep/hibernate jumps).
const MAX_SINGLE_TICK_DELTA_SECS: i64 = 15;

/// Minimum active map/zone duration before closing a zero-death, zero-hideout run (filters loading flickers).
const MIN_VALID_RUN_DURATION_SECS: i64 = 2;

#[derive(Debug, Clone)]
struct ActiveRunState {
    run_id: i64,
    session_id: i64,
    transition_identity: Option<TransitionIdentity>,
    map_name: String,
    area_code: String,
    area_level: u32,
    seed: Option<u64>,
    zone_kind: ZoneKind,
    started_at: i64,
    last_resumed_at: i64,
    accumulated_map_secs: i64,
    accumulated_hideout_secs: i64,
    paused_in_hideout_at: Option<i64>,
    /// Set when PoE 2 closes or goes unfocused-idle so offline gaps never inflate map/hideout timers.
    paused_offline_at: Option<i64>,
    deaths: u32,
    stash_start_snapshot_id: Option<i64>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GamePhase {
    Campaign,
    Endgame,
    #[default]
    Unknown,
}

/// Resolves whether the player is currently in PoE 2's Campaign Acts 1-6 or Endgame.
///
/// Key PoE 2 `1.0` rules:
/// - Hideouts log `level 60` or `level 65` (`Generating level 65 area "Hideout..."`). When briefly
///   visiting a Hideout mid-campaign (`prev == Campaign` and character level `< 65`), keep `Campaign`
///   sticky so Act Tracker HUD stays visible; otherwise (Endgame / unknown / `Lv 65+`) Hideouts
///   resolve to `Endgame`.
/// - Maps, Pinnacles, Endgame Towns (`The Ziggurat Refuge`), and `area_level >= 65` zones resolve
///   immediately to `Endgame`.
/// - **NEVER** revert a `Lv >= 65` player or active `Endgame` session back to `Campaign` on Hideout,
///   generic `[SCENE]` lines with `area_level == None`, or Town visits — ONLY switch back to `Campaign`
///   when entering a confirmed low-level Campaign zone (`G1_..G6_` / `C_G*` / `I1_..I3_` / `P1_..P3_`
///   with confirmed `area_level < 65`, e.g., logging into a low-level leveling alt).
pub fn classify_game_phase(
    prev: GamePhase,
    zone_kind: Option<ZoneKind>,
    area_level: Option<u32>,
    zone_name: Option<&str>,
    area_code: Option<&str>,
    detected_char_level: Option<u32>,
) -> GamePhase {
    let is_high_level_char = detected_char_level.is_some_and(|lvl| lvl >= 65);
    if is_endgame_town(zone_name, area_code) {
        return GamePhase::Endgame;
    }

    match zone_kind {
        Some(ZoneKind::Map | ZoneKind::Pinnacle) => GamePhase::Endgame,
        Some(ZoneKind::Hideout) => {
            if prev == GamePhase::Campaign && !is_high_level_char {
                GamePhase::Campaign
            } else {
                GamePhase::Endgame
            }
        }
        Some(ZoneKind::Campaign) => {
            if area_level.is_some_and(|lvl| lvl >= 65) {
                return GamePhase::Endgame;
            }
            if is_high_level_char || prev == GamePhase::Endgame {
                let confirmed_low_campaign = area_level.is_some_and(|lvl| lvl < 65)
                    && area_code.is_some_and(is_confirmed_campaign_area_code);
                if confirmed_low_campaign {
                    GamePhase::Campaign
                } else {
                    GamePhase::Endgame
                }
            } else {
                GamePhase::Campaign
            }
        }
        Some(ZoneKind::Town) => {
            if area_level.is_some_and(|lvl| lvl >= 65)
                || is_high_level_char
                || prev == GamePhase::Endgame
            {
                GamePhase::Endgame
            } else {
                GamePhase::Campaign
            }
        }
        None => {
            if is_high_level_char {
                GamePhase::Endgame
            } else {
                prev
            }
        }
    }
}

#[derive(Debug)]
struct LiveMappingRuntime {
    transition_reducer: ZoneTransitionReducer,
    last_transition_identity: Option<TransitionIdentity>,
    location_kind: Option<ZoneKind>,
    game_phase: GamePhase,
    current_zone_name: Option<String>,
    current_area_code: Option<String>,
    current_area_level: Option<u32>,
    zone_entered_at: Option<i64>,
    active_run: Option<ActiveRunState>,
    awaiting_identity: bool,
    detected_character_name: Option<String>,
    detected_class_name: Option<String>,
    detected_level: Option<u32>,
    is_poe2_running: bool,
    is_poe2_focused: bool,
    last_activity_at: Option<i64>,
    last_tick_at: Option<i64>,
    session_paused: bool,
    session_pause_reason: Option<String>,
}

impl LiveMappingRuntime {
    fn accepts_profile(&self, name: &str) -> bool {
        !self.awaiting_identity
            && self
                .detected_character_name
                .as_deref()
                .is_none_or(|n| n == name)
    }

    fn check_campaign_transition(&mut self, confirmed_in_tail: bool) {
        if confirmed_in_tail
            || (self.location_kind == Some(ZoneKind::Campaign)
                && self.current_area_level.is_some_and(|level| level < 65)
                && self
                    .current_area_code
                    .as_deref()
                    .is_some_and(is_confirmed_campaign_area_code))
        {
            self.game_phase = GamePhase::Campaign;
            if self.detected_level.is_some_and(|level| level < 65) {
                return;
            }
            self.detected_character_name = None;
            self.detected_class_name = None;
            self.detected_level = None;
            self.awaiting_identity = true;
        }
    }
}

impl Default for LiveMappingRuntime {
    fn default() -> Self {
        Self {
            transition_reducer: ZoneTransitionReducer::new(),
            last_transition_identity: None,
            location_kind: None,
            game_phase: GamePhase::Unknown,
            current_zone_name: None,
            current_area_code: None,
            current_area_level: None,
            zone_entered_at: None,
            active_run: None,
            awaiting_identity: false,
            detected_character_name: None,
            detected_class_name: None,
            detected_level: None,
            is_poe2_running: false,
            is_poe2_focused: false,
            last_activity_at: None,
            last_tick_at: None,
            session_paused: true,
            session_pause_reason: Some("offline".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveMappingStateSnapshot {
    pub location_kind: String, // "idle" | "hideout" | "town" | "campaign" | "map" | "pinnacle"
    pub game_phase: GamePhase, // "campaign" | "endgame" | "unknown"
    pub current_zone_name: Option<String>,
    pub current_area_code: Option<String>,
    pub current_area_level: Option<u32>,
    pub zone_entered_at: Option<i64>,
    pub active_run_id: Option<i64>,
    pub active_run_map_name: Option<String>,
    pub active_run_started_at: Option<i64>,
    pub active_run_elapsed_secs: i64,
    pub active_run_hideout_secs: i64,
    pub active_run_deaths: u32,
    pub active_run_in_hideout: bool,
    pub active_session_id: Option<i64>,
    pub is_poe2_running: bool,
    pub session_paused: bool,
    pub session_pause_reason: Option<String>,
    pub active_session_elapsed_secs: i64,
    pub snapshot_generated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingDashboardPayload {
    pub league: String,
    pub live_state: LiveMappingStateSnapshot,
    pub character_profile: Option<DetectedCharacterProfile>,
    pub sessions: Vec<MappingSessionRecord>,
    pub selected_session: Option<MappingSessionRecord>,
    pub mapping_summary: MappingSummaryMetrics,
    pub map_runs: Vec<MapRunRecord>,
    pub campaign_summary: CampaignSplitsSummary,
    pub campaign_runs: Vec<MapRunRecord>,
    pub leveling_summary: LevelingSummaryMetrics,
    pub leveling_splits: Vec<LevelingSplitRow>,
}

#[derive(Debug, Default)]
pub struct ReplayMappingStats {
    pub map_runs_imported: usize,
    pub campaign_splits_imported: usize,
    pub leveling_events_imported: usize,
    pub detected_character: Option<String>,
}

#[derive(Default)]
pub struct MappingService {
    runtime: Mutex<LiveMappingRuntime>,
    /// True while `Client.txt` reports a full-screen UI scene (`[SCENE] Set Source [Atlas]`,
    /// `[Act 1..6]`, `[WorldMap]`, etc.) so stash overlay polling pauses immediately (`0% CPU`).
    ui_scene_overlay_active: AtomicBool,
}

impl MappingService {
    /// Hydrates `detected_character_name`, `detected_class_name`, `detected_level`, and initial
    /// `game_phase` from SQLite `leveling_events` on startup so high-level mappers (e.g. Lv 92)
    /// whose last `LevelUp` line fell outside the 128 KB `Client.txt` startup tail never boot into
    /// `Campaign` / `Unknown` phase.
    pub fn hydrate_character_from_db(&self, db: &Database, league: &str) {
        let Ok(Some(profile)) = db.get_latest_detected_character(league) else {
            return;
        };
        let Ok(mut rt) = self.runtime.lock() else {
            return;
        };
        if !rt.accepts_profile(&profile.character_name) {
            return;
        }
        if rt.detected_character_name.is_none() && !profile.character_name.trim().is_empty() {
            rt.detected_character_name = Some(profile.character_name);
        }
        if rt.detected_class_name.is_none() {
            rt.detected_class_name = profile.class_name;
        }
        if rt.detected_level.is_none() {
            rt.detected_level = profile.level;
        }
        rt.game_phase = classify_game_phase(
            rt.game_phase,
            rt.location_kind,
            rt.current_area_level,
            rt.current_zone_name.as_deref(),
            rt.current_area_code.as_deref(),
            rt.detected_level,
        );
    }

    /// Lightweight synchronous snapshot for `tab_detector.rs` Hideout-only gating.
    pub fn current_zone_snapshot(&self) -> (Option<ZoneKind>, GamePhase, Option<String>) {
        match self.runtime.lock() {
            Ok(rt) => (rt.location_kind, rt.game_phase, rt.current_zone_name.clone()),
            Err(_) => (None, GamePhase::Unknown, None),
        }
    }

    /// Updates the lock-free full-screen UI-scene overlay flag (`Atlas`, `Act 1..6`, `WorldMap`).
    /// Returns `true` when the flag transitioned.
    pub fn set_ui_scene_overlay_active(&self, active: bool) -> bool {
        self.ui_scene_overlay_active.swap(active, Ordering::SeqCst) != active
    }

    /// Lock-free check used by `tab_detector.rs` to suspend `BitBlt` polling while Atlas/WorldMap is open.
    pub fn is_ui_scene_overlay_active(&self) -> bool {
        self.ui_scene_overlay_active.load(Ordering::SeqCst)
    }

    /// Subscribes to the live `ClientLogService` broadcast channel.
    pub fn spawn_subscriber(app: AppHandle, mut rx: broadcast::Receiver<ClientLogEvent>) {
        tauri::async_runtime::spawn(async move {
            loop {
                let event = match rx.recv().await {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        debug!("MappingService subscriber lagged by {n} events");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };

                let (Some(db), Some(mapping)) = (
                    app.try_state::<Database>(),
                    app.try_state::<MappingService>(),
                ) else {
                    continue;
                };
                let settings = db.get_settings().unwrap_or_default();
                let league = settings.league.clone();

                match mapping.handle_event(&db, &league, &event, false) {
                    Ok(outcome) => {
                        if let Some(died_evt) = outcome.player_died {
                            let _ = app.emit("player-died", &died_evt);
                        }
                        if outcome.state_changed {
                            // Immediately auto-hide Stash Overlay when leaving Hideout!
                            let (zone_kind, _, _) = mapping.current_zone_snapshot();
                            if !crate::stash::tab_detector::is_stash_auto_detect_allowed(
                                zone_kind,
                                settings.stash_auto_detect_in_towns,
                            ) {
                                crate::stash::tab_detector::force_hide_stash_overlay_outside_hideout(
                                    &app,
                                    &db,
                                    &league,
                                );
                            }
                            if let Ok(dash) = mapping.get_dashboard(&db, &league, None) {
                                let _ = app.emit("mapping-state-updated", &dash);
                            }
                        }
                    }
                    Err(err) => {
                        debug!("MappingService event handling error: {err}");
                    }
                }
            }
        });
    }

    /// Lightweight 5-second background ticker that accumulates active in-game session seconds
    /// ONLY while PoE 2 is running (and focused or recently active via `Client.txt`), freezing
    /// both session duration and any open map/hideout timer during offline/idle periods.
    pub fn spawn_session_ticker(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            let mut ticks_since_emit: u32 = 0;
            loop {
                interval.tick().await;
                let (Some(db), Some(mapping), Some(overlay)) = (
                    app.try_state::<Database>(),
                    app.try_state::<MappingService>(),
                    app.try_state::<OverlayRuntimeState>(),
                ) else {
                    continue;
                };
                if overlay.is_quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                let league = db.get_settings().map(|s| s.league).unwrap_or_default();
                let (poe2_running, poe2_focused) = overlay
                    .game_window
                    .lock()
                    .map(|gw| (gw.detected, gw.focused && !gw.minimized))
                    .unwrap_or((false, false));
                let now = unix_timestamp();

                match mapping.sync_activity_tick(&db, &league, poe2_running, poe2_focused, now) {
                    Ok(pause_state_changed) => {
                        ticks_since_emit = ticks_since_emit.saturating_add(1);
                        let should_emit = pause_state_changed
                            || (poe2_running && ticks_since_emit >= 3);
                        if should_emit {
                            ticks_since_emit = 0;
                            if let Ok(dash) = mapping.get_dashboard(&db, &league, None) {
                                let _ = app.emit("mapping-state-updated", &dash);
                            }
                        }
                    }
                    Err(err) => {
                        debug!("MappingService session ticker error: {err}");
                    }
                }
            }
        });
    }

    /// Synchronizes PoE 2 running/focus state, freezes/unfreezes any open `active_run` during
    /// offline or unfocused-idle gaps, and persists active session seconds to SQLite.
    /// Returns `true` when `session_paused` or `session_pause_reason` transitioned.
    pub fn sync_activity_tick(
        &self,
        db: &Database,
        league: &str,
        poe2_running: bool,
        poe2_focused: bool,
        now_ts: i64,
    ) -> AppResult<bool> {
        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let was_running = rt.is_poe2_running;
        let prev_paused = rt.session_paused;
        let prev_reason = rt.session_pause_reason.clone();

        rt.is_poe2_running = poe2_running;
        rt.is_poe2_focused = poe2_running && poe2_focused;

        // While PoE 2 is actively focused (e.g. Hideout crafting or long Pinnacle boss fight),
        // or on the exact transition when PoE 2 launches, refresh the activity heartbeat.
        if poe2_running && (!was_running || poe2_focused) {
            rt.last_activity_at = Some(now_ts);
        }

        let (next_paused, next_reason) = if !poe2_running {
            (true, Some("offline".to_string()))
        } else if !poe2_focused
            && rt
                .last_activity_at
                .is_none_or(|last| now_ts.saturating_sub(last) > SESSION_INACTIVITY_PAUSE_SECS)
        {
            (true, Some("idle".to_string()))
        } else {
            (false, None)
        };

        rt.session_paused = next_paused;
        rt.session_pause_reason = next_reason.clone();

        if next_paused {
            // Freeze any open active_run cleanly so offline/idle hours are never attributed to it
            if let Some(ref mut run) = rt.active_run {
                if run.paused_offline_at.is_none() {
                    if let Some(ho_ts) = run.paused_in_hideout_at {
                        run.accumulated_hideout_secs +=
                            (now_ts - ho_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
                        run.paused_in_hideout_at = Some(now_ts);
                    } else {
                        run.accumulated_map_secs += (now_ts - run.last_resumed_at).max(0);
                        run.last_resumed_at = now_ts;
                    }
                    run.paused_offline_at = Some(now_ts);
                    let _ = db.update_map_run(
                        run.run_id,
                        &MapRunUpdate {
                            ended_at: None,
                            duration_secs: run.accumulated_map_secs,
                            hideout_secs: run.accumulated_hideout_secs,
                            deaths: run.deaths,
                            net_currency_exalt: None,
                            net_currency_divine: None,
                            stash_end_snapshot_id: None,
                        },
                    );
                }
            }
            rt.last_tick_at = None;
        } else {
            // Unfreeze open active_run without adding the paused/offline gap
            if let Some(ref mut run) = rt.active_run {
                if run.paused_offline_at.take().is_some() {
                    run.last_resumed_at = now_ts;
                    if run.paused_in_hideout_at.is_some() {
                        run.paused_in_hideout_at = Some(now_ts);
                    }
                }
            }

            let delta = rt
                .last_tick_at
                .map(|prev| (now_ts - prev).clamp(0, MAX_SINGLE_TICK_DELTA_SECS))
                .unwrap_or(0);
            rt.last_tick_at = Some(now_ts);

            if delta > 0 {
                if let Ok(Some(sess)) = db.get_active_mapping_session(league) {
                    let _ = db.add_mapping_session_active_secs(sess.id, delta, now_ts);
                }
            }
        }

        Ok(prev_paused != next_paused || prev_reason != next_reason)
    }

    /// Safeguard 2: Silent historical replay for "Import Today's Log".
    /// Never broadcasts to live channel, never emits `"player-died"`, never triggers stash sync.
    pub fn replay_historical_events(
        &self,
        db: &Database,
        league: &str,
        events: &[ClientLogEvent],
        now_ts: i64,
    ) -> AppResult<ReplayMappingStats> {
        let mut stats = ReplayMappingStats::default();
        let mut last_event_ts: Option<i64> = None;

        for event in events {
            let ev_ts = event_timestamp(event);
            last_event_ts = Some(ev_ts);

            let outcome = self.handle_event(db, league, event, true)?;
            if outcome.inserted_map_run {
                stats.map_runs_imported += 1;
            }
            if outcome.inserted_campaign_run {
                stats.campaign_splits_imported += 1;
            }
            if outcome.inserted_leveling_event {
                stats.leveling_events_imported += 1;
            }
        }

        // Flush any trailing provisional zone transition from raw-event replay callers.
        let trailing = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.transition_reducer.flush_all()
        };
        for tr in trailing {
            last_event_ts = Some(tr.timestamp);
            let outcome = self.handle_event(db, league, &ClientLogEvent::ZoneTransition(tr), true)?;
            if outcome.inserted_map_run {
                stats.map_runs_imported += 1;
            }
            if outcome.inserted_campaign_run {
                stats.campaign_splits_imported += 1;
            }
        }

        // If replay left a historical map/campaign run open from >15 min ago, close it cleanly
        if let Some(last_ts) = last_event_ts {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            if let Some(run) = rt.active_run.as_ref() {
                let stale = now_ts.saturating_sub(last_ts) > NO_SEED_PORTAL_REENTRY_WINDOW_SECS;
                let ended_in_ho_or_town = matches!(
                    rt.location_kind,
                    Some(ZoneKind::Hideout | ZoneKind::Town)
                );
                if stale || (ended_in_ho_or_town && run.zone_kind == ZoneKind::Campaign) {
                    if let Some(open_run) = rt.active_run.take() {
                        close_active_run_in_db(db, &open_run, last_ts, true)?;
                    }
                }
            }
            stats.detected_character = rt.detected_character_name.clone();
        }

        // Sync active_elapsed_secs floor on the active session from replayed map/hideout time
        if let Some(last_ts) = last_event_ts {
            if let Ok(Some(sess)) = db.get_active_mapping_session(league) {
                if let Ok(runs) = db.list_map_runs_for_session(sess.id, 300) {
                    let play_secs: i64 = runs
                        .iter()
                        .filter(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
                        .map(|r| r.duration_secs.max(0) + r.hideout_secs.max(0))
                        .sum();
                    let _ = db.ensure_mapping_session_active_floor(sess.id, play_secs, last_ts);
                }
            }
        }

        Ok(stats)
    }

    /// Called by `StashService::sync_snapshot` when a real stash snapshot is saved.
    /// Correlates session & recent map run currency deltas strictly from SQLite snapshots.
    pub fn on_stash_snapshot_captured(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        snapshot_id: i64,
    ) {
        if let Ok(Some(sess)) = db.get_active_mapping_session(league) {
            let _ = db.update_mapping_session_snapshots(sess.id, Some(snapshot_id), Some(snapshot_id));
            if let Ok(runs) = db.list_map_runs_for_session(sess.id, 2) {
                if let Some(latest_run) = runs
                    .iter()
                    .find(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
                {
                    if let Some(start_id) = latest_run.stash_start_snapshot_id {
                        if start_id != snapshot_id {
                            if let Some((dex, ddiv)) =
                                compute_snapshot_pair_delta(db, start_id, snapshot_id)
                            {
                                let _ = db.update_map_run(
                                    latest_run.id,
                                    &MapRunUpdate {
                                        ended_at: latest_run.ended_at,
                                        duration_secs: latest_run.duration_secs,
                                        hideout_secs: latest_run.hideout_secs,
                                        deaths: latest_run.deaths,
                                        net_currency_exalt: Some(dex),
                                        net_currency_divine: Some(ddiv),
                                        stash_end_snapshot_id: Some(snapshot_id),
                                    },
                                );
                            }
                        }
                    }
                }
            }
            if let Ok(dash) = self.get_dashboard(db, league, None) {
                let _ = app.emit("mapping-state-updated", &dash);
            }
        }
    }

    pub fn start_new_session(
        &self,
        db: &Database,
        league: &str,
        notes: Option<&str>,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        let latest_snap_id = db
            .list_stash_snapshots(league, 1)?
            .first()
            .map(|s| s.id);

        let char_name = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            if let Some(open) = rt.active_run.take() {
                close_active_run_in_db(db, &open, now, false)?;
            }
            rt.detected_character_name.clone().unwrap_or_default()
        };

        let sess = db.create_mapping_session(
            league,
            &char_name,
            now,
            latest_snap_id,
            notes.unwrap_or(""),
        )?;
        self.get_dashboard(db, league, Some(sess.id))
    }

    pub fn reset_current_session(
        &self,
        db: &Database,
        league: &str,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.active_run = None;
        }
        if let Some(active) = db.get_active_mapping_session(league)? {
            db.clear_runs_for_session(active.id)?;
            db.end_mapping_session(active.id, now)?;
        }
        self.start_new_session(db, league, Some("Reset session"))
    }

    pub fn end_session(
        &self,
        db: &Database,
        league: &str,
        session_id: i64,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            if let Some(open) = rt.active_run.as_ref() {
                if open.session_id == session_id {
                    let open = rt.active_run.take().unwrap();
                    close_active_run_in_db(db, &open, now, false)?;
                }
            }
        }
        db.end_mapping_session(session_id, now)?;
        self.get_dashboard(db, league, Some(session_id))
    }

    pub fn delete_run(
        &self,
        db: &Database,
        league: &str,
        run_id: i64,
        selected_session_id: Option<i64>,
    ) -> AppResult<MappingDashboardPayload> {
        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            if rt.active_run.as_ref().map(|r| r.run_id) == Some(run_id) {
                rt.active_run = None;
            }
        }
        db.delete_map_run(run_id)?;
        self.get_dashboard(db, league, selected_session_id)
    }

    pub fn get_dashboard(
        &self,
        db: &Database,
        league: &str,
        requested_session_id: Option<i64>,
    ) -> AppResult<MappingDashboardPayload> {
        let now = unix_timestamp();
        let sessions = db.list_mapping_sessions(league, 30)?;
        let selected_session = match requested_session_id {
            Some(id) => sessions
                .iter()
                .find(|s| s.id == id)
                .cloned()
                .or_else(|| db.get_mapping_session_by_id(id).ok().flatten()),
            None => sessions
                .iter()
                .find(|s| s.active)
                .cloned()
                .or_else(|| sessions.first().cloned()),
        };

        let all_session_runs = match &selected_session {
            Some(s) => db.list_map_runs_for_session(s.id, 300)?,
            None => Vec::new(),
        };

        // Compute real session stash delta strictly from SQLite snapshots (None if unavailable)
        let session_stash_delta = selected_session.as_ref().and_then(|sess| {
            let start_id = sess.start_stash_snapshot_id?;
            let end_id = sess.latest_stash_snapshot_id?;
            if start_id == end_id {
                return None;
            }
            compute_snapshot_pair_delta(db, start_id, end_id)
        });

        let mapping_summary = compute_mapping_summary(
            selected_session.as_ref(),
            &all_session_runs,
            now,
            session_stash_delta,
        );

        let map_runs: Vec<MapRunRecord> = all_session_runs
            .iter()
            .filter(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
            .cloned()
            .collect();

        let campaign_runs: Vec<MapRunRecord> = all_session_runs
            .iter()
            .filter(|r| r.zone_kind == "campaign")
            .cloned()
            .collect();
        let campaign_summary = compute_campaign_summary(&campaign_runs);

        let db_char = db.get_latest_detected_character(league)?;
        let (live_state, character_profile) = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;

            let db_char = db_char.filter(|p| rt.accepts_profile(&p.character_name));
            if let Some(ref existing) = db_char {
                if rt.detected_character_name.is_none() && !existing.character_name.trim().is_empty()
                {
                    rt.detected_character_name = Some(existing.character_name.clone());
                }
                if rt.detected_class_name.is_none() {
                    rt.detected_class_name = existing.class_name.clone();
                }
                if rt.detected_level.is_none() && existing.level.is_some() {
                    rt.detected_level = existing.level;
                    rt.game_phase = classify_game_phase(
                        rt.game_phase,
                        rt.location_kind,
                        rt.current_area_level,
                        rt.current_zone_name.as_deref(),
                        rt.current_area_code.as_deref(),
                        rt.detected_level,
                    );
                }
            }

            let profile = match (&rt.detected_character_name, db_char) {
                (Some(name), existing) => Some(DetectedCharacterProfile {
                    character_name: name.clone(),
                    class_name: rt
                        .detected_class_name
                        .clone()
                        .or_else(|| existing.as_ref().and_then(|p| p.class_name.clone())),
                    level: rt
                        .detected_level
                        .or_else(|| existing.as_ref().and_then(|p| p.level)),
                    last_zone_name: rt
                        .current_zone_name
                        .clone()
                        .or_else(|| existing.as_ref().and_then(|p| p.last_zone_name.clone())),
                    updated_at: now,
                }),
                (None, Some(existing)) => Some(existing),
                (None, None) => None,
            };

            let (
                active_run_id,
                active_run_map_name,
                active_run_started_at,
                active_run_elapsed_secs,
                active_run_hideout_secs,
                active_run_deaths,
                active_run_in_hideout,
                active_session_id,
            ) = if let Some(ref run) = rt.active_run {
                let (live_map, live_ho, in_ho) = if run.paused_offline_at.is_some() {
                    (
                        run.accumulated_map_secs,
                        run.accumulated_hideout_secs,
                        run.paused_in_hideout_at.is_some(),
                    )
                } else if let Some(paused) = run.paused_in_hideout_at {
                    (
                        run.accumulated_map_secs,
                        run.accumulated_hideout_secs + (now - paused).max(0),
                        true,
                    )
                } else {
                    (
                        run.accumulated_map_secs + (now - run.last_resumed_at).max(0),
                        run.accumulated_hideout_secs,
                        false,
                    )
                };
                (
                    Some(run.run_id),
                    Some(run.map_name.clone()),
                    Some(run.started_at),
                    live_map,
                    live_ho,
                    run.deaths,
                    in_ho,
                    Some(run.session_id),
                )
            } else {
                (
                    None,
                    None,
                    None,
                    0,
                    0,
                    0,
                    false,
                    sessions.iter().find(|s| s.active).map(|s| s.id),
                )
            };

            let sub_tick_delta = if !rt.session_paused {
                rt.last_tick_at
                    .map(|prev| (now - prev).clamp(0, MAX_SINGLE_TICK_DELTA_SECS))
                    .unwrap_or(0)
            } else {
                0
            };
            let active_session_elapsed_secs = selected_session
                .as_ref()
                .map(|s| {
                    let base = s
                        .active_elapsed_secs
                        .max(mapping_summary.session_elapsed_secs);
                    if s.active && !rt.session_paused {
                        base + sub_tick_delta
                    } else {
                        base
                    }
                })
                .unwrap_or(mapping_summary.session_elapsed_secs);

            let live_state = LiveMappingStateSnapshot {
                location_kind: rt
                    .location_kind
                    .map(|k| k.as_str().to_string())
                    .unwrap_or_else(|| "idle".to_string()),
                game_phase: rt.game_phase,
                current_zone_name: rt.current_zone_name.clone(),
                current_area_code: rt.current_area_code.clone(),
                current_area_level: rt.current_area_level,
                zone_entered_at: rt.zone_entered_at,
                active_run_id,
                active_run_map_name,
                active_run_started_at,
                active_run_elapsed_secs,
                active_run_hideout_secs,
                active_run_deaths,
                active_run_in_hideout,
                active_session_id,
                is_poe2_running: rt.is_poe2_running,
                session_paused: rt.session_paused,
                session_pause_reason: rt.session_pause_reason.clone(),
                active_session_elapsed_secs,
                snapshot_generated_at: now,
            };

            (live_state, profile)
        };

        let char_filter = character_profile
            .as_ref()
            .map(|p| p.character_name.as_str());
        let raw_leveling = db.list_leveling_events(league, char_filter)?;
        let (leveling_summary, leveling_splits) = compute_leveling_splits(&raw_leveling);

        Ok(MappingDashboardPayload {
            league: league.to_string(),
            live_state,
            character_profile,
            sessions,
            selected_session,
            mapping_summary,
            map_runs,
            campaign_summary,
            campaign_runs,
            leveling_summary,
            leveling_splits,
        })
    }

    pub(crate) fn handle_event(
        &self,
        db: &Database,
        league: &str,
        event: &ClientLogEvent,
        is_historical_replay: bool,
    ) -> AppResult<HandleEventOutcome> {
        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        // Any live gameplay Client.txt event counts as a real activity heartbeat
        if !is_historical_replay && !matches!(event, ClientLogEvent::Hydrated(_)) {
            rt.last_activity_at = Some(event_timestamp(event));
        }

        match event {
            ClientLogEvent::Hydrated(state) => {
                if let Some(level) = state.detected_level {
                    if !rt.awaiting_identity || level < 65 {
                        rt.awaiting_identity = false;
                        rt.detected_character_name.clone_from(&state.detected_character_name);
                        rt.detected_class_name.clone_from(&state.detected_class_name);
                        rt.detected_level = Some(level);
                    }
                } else if !rt.awaiting_identity && rt.detected_level.is_none() {
                    if let Ok(Some(profile)) = db.get_latest_detected_character(league) {
                        if rt.accepts_profile(&profile.character_name) {
                            rt.detected_character_name = Some(profile.character_name);
                            rt.detected_class_name = profile.class_name;
                            rt.detected_level = profile.level;
                        }
                    }
                }
                if state.has_zone() {
                    rt.location_kind = state.zone_kind;
                    rt.current_zone_name = state.current_zone_name.clone();
                    rt.current_area_code = state.current_area_code.clone();
                    rt.current_area_level = state.current_area_level;
                    rt.zone_entered_at = state.last_event_timestamp;
                    rt.check_campaign_transition(state.confirmed_campaign);
                }
                rt.game_phase = classify_game_phase(
                    rt.game_phase,
                    rt.location_kind,
                    rt.current_area_level,
                    rt.current_zone_name.as_deref(),
                    rt.current_area_code.as_deref(),
                    rt.detected_level,
                );
                Ok(HandleEventOutcome {
                    state_changed: true,
                    ..Default::default()
                })
            }

            ClientLogEvent::ZoneTransition(tr) => {
                self.apply_zone_transition_locked(db, league, &mut rt, tr, is_historical_replay)
            }

            ClientLogEvent::AreaGenerated {
                area_level,
                area_code,
                seed,
                zone_kind,
                timestamp,
            } => {
                if !is_historical_replay {
                    self.ui_scene_overlay_active.store(false, Ordering::SeqCst);
                }
                let transitions = rt.transition_reducer.push_area_generated(
                    *area_level,
                    area_code.clone(),
                    *seed,
                    *zone_kind,
                    *timestamp,
                );
                let mut combined = HandleEventOutcome::default();
                for tr in &transitions {
                    let part = self.apply_zone_transition_locked(
                        db,
                        league,
                        &mut rt,
                        tr,
                        is_historical_replay,
                    )?;
                    combined.merge(part);
                }
                Ok(combined)
            }

            ClientLogEvent::ZoneEntered {
                zone_name,
                from_scene_fallback,
                timestamp,
            } => {
                if is_ignored_scene_name(zone_name) {
                    return Ok(HandleEventOutcome::default());
                }
                if !is_historical_replay {
                    self.ui_scene_overlay_active.store(false, Ordering::SeqCst);
                }
                let transitions = rt.transition_reducer.push_zone_entered(
                    zone_name.clone(),
                    *from_scene_fallback,
                    *timestamp,
                );
                let mut combined = HandleEventOutcome::default();
                for tr in &transitions {
                    let part = self.apply_zone_transition_locked(
                        db,
                        league,
                        &mut rt,
                        tr,
                        is_historical_replay,
                    )?;
                    combined.merge(part);
                }
                Ok(combined)
            }

            ClientLogEvent::PlayerDeath {
                character_name,
                timestamp,
                ..
            } => {
                let flushed = rt.transition_reducer.flush_all();
                for tr in &flushed {
                    let _ = self.apply_zone_transition_locked(
                        db,
                        league,
                        &mut rt,
                        tr,
                        is_historical_replay,
                    )?;
                }
                if !character_name.trim().is_empty() {
                    rt.detected_character_name = Some(character_name.clone());
                }
                if let Some(ref mut active) = rt.active_run {
                    active.deaths = active.deaths.saturating_add(1);
                    let dur = if active.paused_in_hideout_at.is_some() {
                        active.accumulated_map_secs
                    } else {
                        active.accumulated_map_secs + (*timestamp - active.last_resumed_at).max(0)
                    };
                    db.update_map_run(
                        active.run_id,
                        &MapRunUpdate {
                            ended_at: None,
                            duration_secs: dur,
                            hideout_secs: active.accumulated_hideout_secs,
                            deaths: active.deaths,
                            net_currency_exalt: None,
                            net_currency_divine: None,
                            stash_end_snapshot_id: None,
                        },
                    )?;
                }

                // Safeguard 2: Never emit `"player-died"` during historical log import!
                let player_died = if is_historical_replay {
                    None
                } else {
                    Some(PlayerDiedEvent {
                        character_name: character_name.clone(),
                        zone_name: rt.current_zone_name.clone(),
                        area_level: rt.current_area_level,
                        timestamp: *timestamp,
                    })
                };

                Ok(HandleEventOutcome {
                    state_changed: true,
                    player_died,
                    ..Default::default()
                })
            }

            ClientLogEvent::LevelUp {
                character_name,
                class_name,
                level,
                timestamp,
            } => {
                let flushed = rt.transition_reducer.flush_all();
                for tr in &flushed {
                    let _ = self.apply_zone_transition_locked(
                        db,
                        league,
                        &mut rt,
                        tr,
                        is_historical_replay,
                    )?;
                }
                rt.awaiting_identity = false;
                rt.detected_character_name = Some(character_name.clone());
                if let Some(cls) = class_name {
                    rt.detected_class_name = Some(cls.clone());
                }
                rt.detected_level = Some(*level);
                rt.game_phase = classify_game_phase(
                    rt.game_phase,
                    rt.location_kind,
                    rt.current_area_level,
                    rt.current_zone_name.as_deref(),
                    rt.current_area_code.as_deref(),
                    rt.detected_level,
                );

                let existing = db.list_leveling_events(league, Some(character_name))?;
                let earliest_ts = existing
                    .iter()
                    .map(|e| e.recorded_at)
                    .min()
                    .unwrap_or(*timestamp);
                let elapsed_secs = (*timestamp - earliest_ts).max(0);
                let zone = rt.current_zone_name.clone().unwrap_or_default();

                db.upsert_leveling_event(
                    league,
                    character_name,
                    class_name.as_deref().unwrap_or(""),
                    *level,
                    &zone,
                    elapsed_secs,
                    *timestamp,
                )?;

                if let Some(active_sess) = db.get_active_mapping_session(league)? {
                    db.update_mapping_session_character(active_sess.id, character_name)?;
                }

                Ok(HandleEventOutcome {
                    state_changed: true,
                    inserted_leveling_event: true,
                    ..Default::default()
                })
            }

            ClientLogEvent::PlayerAreaPresence { .. } | ClientLogEvent::TradeWhisper { .. } => {
                Ok(HandleEventOutcome::default())
            }
        }
    }

    fn apply_zone_transition_locked(
        &self,
        db: &Database,
        league: &str,
        rt: &mut LiveMappingRuntime,
        tr: &ZoneTransition,
        is_historical_replay: bool,
    ) -> AppResult<HandleEventOutcome> {
        let timestamp = tr.timestamp;
        let resolved_zone_name = if !is_ignored_scene_name(&tr.display_label) {
            tr.display_label.trim().to_string()
        } else if let Some(ref code) = tr.area_code {
            humanize_area_code(code)
        } else {
            return Ok(HandleEventOutcome::default());
        };
        if resolved_zone_name.is_empty() {
            return Ok(HandleEventOutcome::default());
        }

        if !is_historical_replay {
            self.ui_scene_overlay_active.store(false, Ordering::SeqCst);
        }

        // Enrichment of an already-applied transition identity: update display name ONLY,
        // never open/close another run and never undo a proven `area_code` zone_kind!
        if tr.is_enrichment {
            if rt.last_transition_identity != Some(tr.identity) {
                return Ok(HandleEventOutcome::default());
            }
            let name_changed = rt.current_zone_name.as_deref() != Some(resolved_zone_name.as_str());
            rt.current_zone_name = Some(resolved_zone_name.clone());
            if let Some(ref mut active) = rt.active_run {
                if active.transition_identity == Some(tr.identity)
                    && active.map_name != resolved_zone_name
                {
                    active.map_name = resolved_zone_name.clone();
                    let _ = db.update_map_run_name(active.run_id, &resolved_zone_name);
                }
            }
            rt.game_phase = classify_game_phase(
                rt.game_phase,
                rt.location_kind,
                rt.current_area_level,
                rt.current_zone_name.as_deref(),
                rt.current_area_code.as_deref(),
                rt.detected_level,
            );
            return Ok(HandleEventOutcome {
                state_changed: name_changed,
                ..Default::default()
            });
        }

        // Skip duplicate unpaired `[SCENE]` fallback for the exact zone we are already standing in
        if tr.source == TransitionSource::SceneFallback && tr.area_code.is_none() {
            if let Some(ref cur) = rt.current_zone_name {
                if cur.eq_ignore_ascii_case(&resolved_zone_name) {
                    return Ok(HandleEventOutcome::default());
                }
            }
        }

        // ---------------------------------------------------------------
        // SAFEGUARD 1: Portal Re-Entry & PoE 2 1.0 Checkpoint Respawn
        // ---------------------------------------------------------------
        if let Some(ref mut active) = rt.active_run {
            if matches!(active.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle) {
                let same_name = active.map_name.eq_ignore_ascii_case(&resolved_zone_name);
                let same_code = tr.area_code.as_deref().is_some_and(|c| {
                    !active.area_code.is_empty() && active.area_code.eq_ignore_ascii_case(c)
                });
                let same_seed = match (tr.seed, active.seed) {
                    (Some(s1), Some(s2)) => s1 == s2 && (same_name || same_code),
                    _ => false,
                };

                if let Some(paused_ts) = active.paused_in_hideout_at {
                    let no_seed_portal_reentry = tr.area_code.is_none()
                        && same_name
                        && (timestamp - paused_ts) >= 0
                        && (timestamp - paused_ts) <= NO_SEED_PORTAL_REENTRY_WINDOW_SECS;

                    if same_seed || no_seed_portal_reentry {
                        if active.paused_offline_at.take().is_none() {
                            let interim_ho =
                                (timestamp - paused_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
                            active.accumulated_hideout_secs += interim_ho;
                        }
                        active.paused_in_hideout_at = None;
                        active.last_resumed_at = timestamp;
                        active.transition_identity = Some(tr.identity);

                        let run_id = active.run_id;
                        let dur = active.accumulated_map_secs;
                        let ho = active.accumulated_hideout_secs;
                        let deaths = active.deaths;
                        let kind = active.zone_kind;
                        let name = active.map_name.clone();
                        let code = active.area_code.clone();
                        let lvl = active.area_level;

                        db.update_map_run(
                            run_id,
                            &MapRunUpdate {
                                ended_at: None,
                                duration_secs: dur,
                                hideout_secs: ho,
                                deaths,
                                net_currency_exalt: None,
                                net_currency_divine: None,
                                stash_end_snapshot_id: None,
                            },
                        )?;

                        rt.last_transition_identity = Some(tr.identity);
                        rt.location_kind = Some(kind);
                        rt.current_zone_name = Some(name);
                        rt.current_area_code = Some(code);
                        rt.current_area_level = Some(lvl);
                        rt.zone_entered_at = Some(timestamp);
                        rt.game_phase = classify_game_phase(
                            rt.game_phase,
                            rt.location_kind,
                            rt.current_area_level,
                            rt.current_zone_name.as_deref(),
                            rt.current_area_code.as_deref(),
                            rt.detected_level,
                        );

                        return Ok(HandleEventOutcome {
                            state_changed: true,
                            ..Default::default()
                        });
                    }
                } else if same_seed {
                    if active.paused_offline_at.take().is_some() {
                        active.last_resumed_at = timestamp;
                    }
                    let dur = active.accumulated_map_secs
                        + (timestamp - active.last_resumed_at).max(0);
                    active.accumulated_map_secs = dur;
                    active.last_resumed_at = timestamp;
                    active.transition_identity = Some(tr.identity);
                    let run_id = active.run_id;
                    let ho = active.accumulated_hideout_secs;
                    let deaths = active.deaths;
                    db.update_map_run(
                        run_id,
                        &MapRunUpdate {
                            ended_at: None,
                            duration_secs: dur,
                            hideout_secs: ho,
                            deaths,
                            net_currency_exalt: None,
                            net_currency_divine: None,
                            stash_end_snapshot_id: None,
                        },
                    )?;
                    rt.last_transition_identity = Some(tr.identity);
                    rt.zone_entered_at = Some(timestamp);
                    return Ok(HandleEventOutcome {
                        state_changed: true,
                        ..Default::default()
                    });
                }
            }
        }

        // Resolve zone kind & metadata strictly code-first when `area_code` is present.
        let (zone_kind, area_code, area_level, seed) = if let Some(ref code) = tr.area_code {
            (
                tr.zone_kind,
                code.clone(),
                tr.area_level.unwrap_or(0),
                tr.seed,
            )
        } else {
            let mut k = classify_zone_name(&resolved_zone_name, None);
            // Unpaired unknown `[SCENE]` line cannot create a campaign run or demote Endgame!
            if tr.source == TransitionSource::SceneFallback && k == ZoneKind::Campaign {
                return Ok(HandleEventOutcome::default());
            }
            if k == ZoneKind::Campaign
                && (rt.game_phase == GamePhase::Endgame
                    || rt.detected_level.is_some_and(|lvl| lvl >= 65))
            {
                k = ZoneKind::Map;
            }
            (k, String::new(), 0, None)
        };

        rt.last_transition_identity = Some(tr.identity);

        // Entering Hideout or Town
        if matches!(zone_kind, ZoneKind::Hideout | ZoneKind::Town) {
            if let Some(ref mut active) = rt.active_run {
                if matches!(active.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle) {
                    if active.paused_in_hideout_at.is_none() {
                        if active.paused_offline_at.is_none() {
                            active.accumulated_map_secs +=
                                (timestamp - active.last_resumed_at).max(0);
                        }
                        active.paused_in_hideout_at = Some(timestamp);
                        db.update_map_run(
                            active.run_id,
                            &MapRunUpdate {
                                ended_at: None,
                                duration_secs: active.accumulated_map_secs,
                                hideout_secs: active.accumulated_hideout_secs,
                                deaths: active.deaths,
                                net_currency_exalt: None,
                                net_currency_divine: None,
                                stash_end_snapshot_id: None,
                            },
                        )?;
                    }
                } else {
                    let open = rt.active_run.take().unwrap();
                    close_active_run_in_db(db, &open, timestamp, is_historical_replay)?;
                }
            }

            rt.location_kind = Some(zone_kind);
            rt.current_zone_name = Some(resolved_zone_name);
            rt.current_area_code = if area_code.is_empty() {
                None
            } else {
                Some(area_code)
            };
            rt.current_area_level = if area_level > 0 { Some(area_level) } else { None };
            rt.zone_entered_at = Some(timestamp);
            rt.game_phase = classify_game_phase(
                rt.game_phase,
                rt.location_kind,
                rt.current_area_level,
                rt.current_zone_name.as_deref(),
                rt.current_area_code.as_deref(),
                rt.detected_level,
            );

            return Ok(HandleEventOutcome {
                state_changed: true,
                ..Default::default()
            });
        }

        // Entering a NEW Map, Pinnacle, or Campaign combat zone:
        // Close any previously active run first.
        if let Some(prev) = rt.active_run.take() {
            close_active_run_in_db(db, &prev, timestamp, is_historical_replay)?;
        }

        let latest_snap_id = if is_historical_replay {
            None
        } else {
            db.list_stash_snapshots(league, 1)?.first().map(|s| s.id)
        };

        let char_name = rt.detected_character_name.clone().unwrap_or_default();
        let session = db.get_or_create_active_mapping_session(
            league,
            &char_name,
            timestamp,
            latest_snap_id,
        )?;
        if is_historical_replay {
            db.update_mapping_session_started_at(session.id, timestamp)?;
        }

        let mut inserted_map_run = false;
        let mut inserted_campaign_run = false;

        let run_id = if is_historical_replay {
            if let Some(existing_id) = db.find_duplicate_map_run_by_code_or_name(
                league,
                &area_code,
                &resolved_zone_name,
                timestamp,
            )? {
                existing_id
            } else {
                let created = db.insert_map_run(&NewMapRun {
                    session_id: session.id,
                    league: league.to_string(),
                    character_name: char_name.clone(),
                    map_name: resolved_zone_name.clone(),
                    area_code: area_code.clone(),
                    area_level,
                    zone_kind: zone_kind.as_str().to_string(),
                    started_at: timestamp,
                    ended_at: None,
                    duration_secs: 0,
                    hideout_secs: 0,
                    deaths: 0,
                    net_currency_exalt: None,
                    net_currency_divine: None,
                    stash_start_snapshot_id: None,
                    stash_end_snapshot_id: None,
                })?;
                if zone_kind == ZoneKind::Campaign {
                    inserted_campaign_run = true;
                } else {
                    inserted_map_run = true;
                }
                created.id
            }
        } else {
            let created = db.insert_map_run(&NewMapRun {
                session_id: session.id,
                league: league.to_string(),
                character_name: char_name.clone(),
                map_name: resolved_zone_name.clone(),
                area_code: area_code.clone(),
                area_level,
                zone_kind: zone_kind.as_str().to_string(),
                started_at: timestamp,
                ended_at: None,
                duration_secs: 0,
                hideout_secs: 0,
                deaths: 0,
                net_currency_exalt: None,
                net_currency_divine: None,
                stash_start_snapshot_id: latest_snap_id,
                stash_end_snapshot_id: None,
            })?;
            if zone_kind == ZoneKind::Campaign {
                inserted_campaign_run = true;
            } else {
                inserted_map_run = true;
            }
            created.id
        };

        rt.active_run = Some(ActiveRunState {
            run_id,
            session_id: session.id,
            transition_identity: Some(tr.identity),
            map_name: resolved_zone_name.clone(),
            area_code: area_code.clone(),
            area_level,
            seed,
            zone_kind,
            started_at: timestamp,
            last_resumed_at: timestamp,
            accumulated_map_secs: 0,
            accumulated_hideout_secs: 0,
            paused_in_hideout_at: None,
            paused_offline_at: None,
            deaths: 0,
            stash_start_snapshot_id: latest_snap_id,
        });

        rt.location_kind = Some(zone_kind);
        rt.current_zone_name = Some(resolved_zone_name);
        rt.current_area_code = if area_code.is_empty() {
            None
        } else {
            Some(area_code)
        };
        rt.current_area_level = if area_level > 0 { Some(area_level) } else { None };
        rt.zone_entered_at = Some(timestamp);
        rt.check_campaign_transition(false);
        rt.game_phase = classify_game_phase(
            rt.game_phase,
            rt.location_kind,
            rt.current_area_level,
            rt.current_zone_name.as_deref(),
            rt.current_area_code.as_deref(),
            rt.detected_level,
        );

        Ok(HandleEventOutcome {
            state_changed: true,
            inserted_map_run,
            inserted_campaign_run,
            ..Default::default()
        })
    }
}

#[derive(Default)]
pub(crate) struct HandleEventOutcome {
    pub state_changed: bool,
    pub inserted_map_run: bool,
    pub inserted_campaign_run: bool,
    pub inserted_leveling_event: bool,
    pub player_died: Option<PlayerDiedEvent>,
}

impl HandleEventOutcome {
    fn merge(&mut self, other: Self) {
        self.state_changed |= other.state_changed;
        self.inserted_map_run |= other.inserted_map_run;
        self.inserted_campaign_run |= other.inserted_campaign_run;
        self.inserted_leveling_event |= other.inserted_leveling_event;
        if other.player_died.is_some() {
            self.player_died = other.player_died;
        }
    }
}

fn close_active_run_in_db(
    db: &Database,
    run: &ActiveRunState,
    end_ts: i64,
    is_historical_replay: bool,
) -> AppResult<()> {
    let mut final_map_secs = run.accumulated_map_secs;
    let mut final_ho_secs = run.accumulated_hideout_secs;

    // If the run was already frozen while offline/idle, preserve its exact snapshotted
    // active duration without adding the offline gap!
    if run.paused_offline_at.is_none() {
        if let Some(paused_ts) = run.paused_in_hideout_at {
            final_ho_secs += (end_ts - paused_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
        } else {
            final_map_secs += (end_ts - run.last_resumed_at).max(0);
        }
    }

    // Minimum valid run guard: discard <2s zero-death zero-hideout loading-screen flickers
    if final_map_secs < MIN_VALID_RUN_DURATION_SECS && final_ho_secs == 0 && run.deaths == 0 {
        return db.delete_map_run(run.run_id);
    }

    let (end_snap_id, net_ex, net_div) = if is_historical_replay {
        (None, None, None)
    } else if let Some(start_id) = run.stash_start_snapshot_id {
        if let Some(sess) = db.get_mapping_session_by_id(run.session_id)? {
            let latest_id = db
                .list_stash_snapshots(&sess.league, 1)?
                .first()
                .map(|s| s.id);
            match latest_id {
                Some(eid) if eid != start_id => {
                    if let Some((dex, ddiv)) = compute_snapshot_pair_delta(db, start_id, eid) {
                        (Some(eid), Some(dex), Some(ddiv))
                    } else {
                        (Some(eid), None, None)
                    }
                }
                _ => (None, None, None),
            }
        } else {
            (None, None, None)
        }
    } else {
        (None, None, None)
    };

    db.update_map_run(
        run.run_id,
        &MapRunUpdate {
            ended_at: Some(end_ts.max(run.started_at)),
            duration_secs: final_map_secs,
            hideout_secs: final_ho_secs,
            deaths: run.deaths,
            net_currency_exalt: net_ex,
            net_currency_divine: net_div,
            stash_end_snapshot_id: end_snap_id,
        },
    )
}

fn compute_snapshot_pair_delta(db: &Database, start_id: i64, end_id: i64) -> Option<(f64, f64)> {
    let start = db.get_stash_snapshot_by_id(start_id).ok().flatten()?;
    let end = db.get_stash_snapshot_by_id(end_id).ok().flatten()?;
    let delta_ex = end.total_value_exalt - start.total_value_exalt;
    let d2e = [end.divine_to_exalt, start.divine_to_exalt]
        .into_iter()
        .find(|rate| rate.is_finite() && *rate > 0.0)?;
    let delta_div = delta_ex / d2e;
    Some((delta_ex, delta_div))
}

fn event_timestamp(ev: &ClientLogEvent) -> i64 {
    match ev {
        ClientLogEvent::Hydrated(st) => st.last_event_timestamp.unwrap_or_else(unix_timestamp),
        ClientLogEvent::ZoneTransition(tr) => tr.timestamp,
        ClientLogEvent::AreaGenerated { timestamp, .. }
        | ClientLogEvent::ZoneEntered { timestamp, .. }
        | ClientLogEvent::LevelUp { timestamp, .. }
        | ClientLogEvent::PlayerDeath { timestamp, .. }
        | ClientLogEvent::PlayerAreaPresence { timestamp, .. }
        | ClientLogEvent::TradeWhisper { timestamp, .. } => *timestamp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_seed_map_portal_reentry_resumes_single_run_and_tracks_hideout_time() {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Forbidden Rites";

        // 1. Open map instance (level 81, seed 4242)
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 81,
                area_code: "MapExhumedRuins".to_string(),
                seed: Some(4242),
                zone_kind: ZoneKind::Map,
                timestamp: 1_760_000_000,
            },
            false,
        )
        .unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Exhumed Ruins".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_002,
            },
            false,
        )
        .unwrap();

        // 2. Spend 100s in map, then portal back to Hideout to dump loot/trade
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Limestone Hideout".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_102,
            },
            false,
        )
        .unwrap();

        // 3. Spend 45s in Hideout, then re-enter the SAME map portal WITHOUT a fresh AreaGenerated!
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Exhumed Ruins".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_147,
            },
            false,
        )
        .unwrap();

        // 4. Die once, spend 80 more seconds, then open a brand-new map (Razed Fields)
        let death_out = svc
            .handle_event(
                &db,
                league,
                &ClientLogEvent::PlayerDeath {
                    character_name: "xDeadGEM".to_string(),
                    zone_name: None,
                    timestamp: 1_760_000_190,
                },
                false,
            )
            .unwrap();
        assert!(death_out.player_died.is_some());
        assert_eq!(
            death_out.player_died.unwrap().zone_name.as_deref(),
            Some("Exhumed Ruins")
        );

        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 80,
                area_code: "MapRazedFields".to_string(),
                seed: Some(9999),
                zone_kind: ZoneKind::Map,
                timestamp: 1_760_000_226,
            },
            false,
        )
        .unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Razed Fields".to_string(),
                from_scene_fallback: false,
                timestamp: 1_760_000_227,
            },
            false,
        )
        .unwrap();

        let dash = svc.get_dashboard(&db, league, None).expect("dashboard");
        // Must have ONLY 2 map runs total (Exhumed Ruins NOT duplicated on portal re-entry!)
        assert_eq!(dash.map_runs.len(), 2);
        let exhumed = dash
            .map_runs
            .iter()
            .find(|r| r.map_name == "Exhumed Ruins")
            .expect("exhumed ruins");
        assert_eq!(exhumed.area_level, 81); // preserved!
        // Run opens immediately on AreaGenerated (t=0..102 = 102s) and closes on next AreaGenerated (147..226 = 79s)
        assert_eq!(exhumed.duration_secs, 181);
        assert_eq!(exhumed.hideout_secs, 45); // interim hideout accumulated!
        assert_eq!(exhumed.deaths, 1);
        assert!(exhumed.ended_at.is_some());
    }

    #[test]
    fn historical_replay_is_silent_and_never_emits_player_died() {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let outcome = svc
            .handle_event(
                &db,
                "Forbidden Rites",
                &ClientLogEvent::PlayerDeath {
                    character_name: "xDeadGEM".to_string(),
                    zone_name: None,
                    timestamp: 1_760_000_500,
                },
                true,
            )
            .unwrap();
        assert!(outcome.player_died.is_none());
    }

    #[test]
    fn game_phase_transitions_handle_campaign_towns_hideout_lv60_endgame_and_alts() {
        // Sitting in Clearfell Encampment (Campaign Town lv 1) => Campaign
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Town),
                Some(1),
                Some("Clearfell Encampment"),
                Some("G1_town"),
                None,
            ),
            GamePhase::Campaign
        );

        // PoE 2 Hideout (level 60): mid-campaign (< Lv 65) keeps Campaign sticky; Endgame / Lv 65+ => Endgame!
        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
                Some(ZoneKind::Hideout),
                Some(60),
                Some("Limestone Hideout"),
                Some("HideoutLimestone"),
                Some(56),
            ),
            GamePhase::Campaign
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
                Some(ZoneKind::Hideout),
                Some(60),
                Some("Limestone Hideout"),
                Some("HideoutLimestone"),
                Some(65),
            ),
            GamePhase::Endgame
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Hideout),
                Some(60),
                Some("Limestone Hideout"),
                Some("HideoutLimestone"),
                None,
            ),
            GamePhase::Endgame
        );

        // Entering an Endgame Map => Endgame
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Map),
                Some(79),
                Some("Exhumed Ruins"),
                Some("MapExhumedRuins"),
                None,
            ),
            GamePhase::Endgame
        );

        // Switching to a leveling alt entering Act 1 Clearfell => returns cleanly to Campaign!
        assert_eq!(
            classify_game_phase(
                GamePhase::Endgame,
                Some(ZoneKind::Campaign),
                Some(2),
                Some("Clearfell"),
                Some("G1_2"),
                Some(88),
            ),
            GamePhase::Campaign
        );

        // The Ziggurat Refuge (Endgame Town) => Endgame, while Act 5/6 towns (< lv65) => Campaign
        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
                Some(ZoneKind::Town),
                Some(65),
                Some("The Ziggurat Refuge"),
                Some("G_Endgame_Town"),
                None,
            ),
            GamePhase::Endgame
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Town),
                Some(60),
                Some("The Hideaway"),
                Some("G5_town"),
                None,
            ),
            GamePhase::Campaign
        );
        assert_eq!(
            classify_game_phase(
                GamePhase::Unknown,
                Some(ZoneKind::Town),
                Some(64),
                Some("All That Remains"),
                Some("G6_town"),
                None,
            ),
            GamePhase::Campaign
        );

        // Character level >= 65 with no active low-level zone => Endgame
        assert_eq!(
            classify_game_phase(GamePhase::Unknown, None, None, None, None, Some(65)),
            GamePhase::Endgame
        );
    }

    #[test]
    fn poe2_v1_scene_null_atlas_and_checkpoint_respawn_produces_single_clean_run() {
        use crate::client_log::parser::parse_client_log_line;

        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";

        // Exact real PoE 2 1.0 Client.txt sequence including `(null)`, death + same-seed
        // checkpoint respawn, Hideout return, and opening/closing Atlas UI!
        let lines = [
            r#"2026/12/13 15:46:52 45942125 2caa05ff [DEBUG Client 4616] Generating level 79 area "MapMothersoul_Male_Quest" with seed 1914887549"#,
            r#"2026/12/13 15:46:52 45942203 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:46:52 45942218 775ae813 [INFO Client 4616] [SCENE] Set Source [The Patriarch Halls]"#,
            r#"2026/12/13 15:50:05 46135000 3ef23181 [INFO Client 4616] : xDeadonuyom has been slain."#,
            r#"2026/12/13 15:50:07 46137562 2caa05ff [DEBUG Client 4616] Generating level 79 area "MapMothersoul_Male_Quest" with seed 1914887549"#,
            r#"2026/12/13 15:50:08 46137640 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:50:08 46137656 775ae813 [INFO Client 4616] [SCENE] Set Source [The Patriarch Halls]"#,
            r#"2026/12/13 15:54:14 46384593 2caa05ff [DEBUG Client 4616] Generating level 65 area "HideoutMaze" with seed 1"#,
            r#"2026/12/13 15:54:15 46384687 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:54:15 46384703 775ae813 [INFO Client 4616] [SCENE] Set Source [Labyrinth Hideout]"#,
            r#"2026/12/13 15:54:30 46400000 775ae813 [INFO Client 4616] [SCENE] Set Source [Atlas]"#,
            r#"2026/12/13 15:54:45 46415000 775ae813 [INFO Client 4616] [SCENE] Set Source [(null)]"#,
            r#"2026/12/13 15:54:45 46415015 775ae813 [INFO Client 4616] [SCENE] Set Source [Labyrinth Hideout]"#,
        ];

        for line in lines {
            if let Some(ev) = parse_client_log_line(line, &[]) {
                svc.handle_event(&db, league, &ev, false).unwrap();
            }
        }

        let dash = svc.get_dashboard(&db, league, None).expect("dashboard");
        assert_eq!(dash.map_runs.len(), 1, "must produce 1 clean map run");
        assert_eq!(dash.campaign_runs.len(), 0, "Atlas/(null) must never spawn campaign runs");
        let run = &dash.map_runs[0];
        assert_eq!(run.map_name, "The Patriarch Halls");
        assert_eq!(run.area_level, 79);
        assert_eq!(run.deaths, 1);
        assert_eq!(run.duration_secs, 442); // 15:46:52 -> 15:54:14 Hideout AreaGenerated = 7m22s
    }

    #[test]
    fn session_timer_and_active_run_pause_when_offline_or_unfocused_idle_and_keep_ticking_when_focused()
    {
        let db = Database::open_in_memory().expect("open db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";
        let t0 = 1_760_000_000i64;

        // Launch PoE 2 focused and start a map at t0
        svc.sync_activity_tick(&db, league, true, true, t0).unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 79,
                area_code: "MapSanctuary".to_string(),
                seed: Some(777),
                zone_kind: ZoneKind::Map,
                timestamp: t0,
            },
            false,
        )
        .unwrap();
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Sanctuary".to_string(),
                from_scene_fallback: true,
                timestamp: t0,
            },
            false,
        )
        .unwrap();

        // Focused for 12 minutes (720s > 10m idle threshold) with NO Client.txt events:
        // Must STAY active because PoE 2 is focused!
        for step in 1..=144 {
            svc.sync_activity_tick(&db, league, true, true, t0 + step * 5)
                .unwrap();
        }
        let d_focused = svc.get_dashboard(&db, league, None).unwrap();
        assert!(!d_focused.live_state.session_paused);
        assert_eq!(d_focused.selected_session.as_ref().unwrap().active_elapsed_secs, 720);

        // Alt-Tab away (unfocused) for >10 minutes -> must auto-pause as "idle"
        let t_unfocus = t0 + 720;
        svc.sync_activity_tick(&db, league, true, false, t_unfocus + 605)
            .unwrap();
        let d_idle = svc.get_dashboard(&db, league, None).unwrap();
        assert!(d_idle.live_state.session_paused);
        assert_eq!(d_idle.live_state.session_pause_reason.as_deref(), Some("idle"));

        // Close PoE 2 overnight (12 hours offline) -> must pause as "offline" and add 0s
        let t_close = t_unfocus + 610;
        svc.sync_activity_tick(&db, league, false, false, t_close)
            .unwrap();
        let t_next_day = t_close + 12 * 3600;
        svc.sync_activity_tick(&db, league, false, false, t_next_day)
            .unwrap();

        let d_offline = svc.get_dashboard(&db, league, None).unwrap();
        assert!(d_offline.live_state.session_paused);
        assert_eq!(
            d_offline.live_state.session_pause_reason.as_deref(),
            Some("offline")
        );
        // Must NOT have accumulated the 12-hour offline gap on session OR active run!
        assert_eq!(
            d_offline.selected_session.as_ref().unwrap().active_elapsed_secs,
            720
        );
        // Active run duration frozen before idle/offline gap (720 + 605 = 1325s, NOT +43200s!)
        assert!(
            d_offline.live_state.active_run_elapsed_secs <= 1400,
            "active run must exclude 12h offline gap, got {}",
            d_offline.live_state.active_run_elapsed_secs
        );

        // Reopen PoE 2 next day -> resumes cleanly without jumping 12h
        svc.sync_activity_tick(&db, league, true, true, t_next_day + 5)
            .unwrap();
        svc.sync_activity_tick(&db, league, true, true, t_next_day + 10)
            .unwrap();
        let d_resumed = svc.get_dashboard(&db, league, None).unwrap();
        assert!(!d_resumed.live_state.session_paused);
        assert_eq!(
            d_resumed.selected_session.as_ref().unwrap().active_elapsed_secs,
            725
        );
    }

    #[test]
    fn ui_scene_overlay_flag_toggles_and_clears_on_live_zone_events() {
        let db = Database::open_in_memory().expect("in-memory db");
        let svc = MappingService::default();
        let league = "Conquerors of Wraeclast";

        assert!(!svc.is_ui_scene_overlay_active());
        assert!(svc.set_ui_scene_overlay_active(true));
        assert!(svc.is_ui_scene_overlay_active());
        assert!(!svc.set_ui_scene_overlay_active(true));

        // Historical replay must NOT clear live UI-scene suppression
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Limestone Hideout".to_string(),
                from_scene_fallback: false,
                timestamp: 1_700_000_000,
            },
            true,
        )
        .unwrap();
        assert!(svc.is_ui_scene_overlay_active());

        // Live ZoneEntered clears UI-scene suppression cleanly
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::ZoneEntered {
                zone_name: "Limestone Hideout".to_string(),
                from_scene_fallback: false,
                timestamp: 1_700_000_010,
            },
            false,
        )
        .unwrap();
        assert!(!svc.is_ui_scene_overlay_active());

        // Re-activating and receiving live AreaGenerated also clears it cleanly
        assert!(svc.set_ui_scene_overlay_active(true));
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 60,
                area_code: "HideoutLimestone".to_string(),
                seed: Some(99),
                zone_kind: ZoneKind::Hideout,
                timestamp: 1_700_000_020,
            },
            false,
        )
        .unwrap();
        assert!(!svc.is_ui_scene_overlay_active());
    }

    #[test]
    fn lv92_mapper_hydrates_from_sqlite_and_stays_endgame_across_hideout_1_0_maps_towns_and_scene_lines() {
        use crate::client_log::parser::{
            classify_area_code, parse_client_log_line, HydratedLogState,
        };

        let db = Database::open_in_memory().expect("in-memory db");
        let league = "Conquerors of Wraeclast";

        // Seed SQLite `leveling_events` with historical Lv 92 level-up (hours before Client.txt tail)
        db.upsert_leveling_event(
            league,
            "xDeadonuyom",
            "Master at Arms",
            92,
            "Quarry Camp",
            0,
            1_760_000_000,
        )
        .expect("seed lv92 event");

        // Verify PoE 2 1.0 endgame area codes never fall through to Campaign
        assert_eq!(
            classify_area_code("Conquerors_QuarryCamp_Endgame", 80),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("Conquerors_FaridunGates_Endgame", 79),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("Conquerors_Castle_Vampire", 82),
            ZoneKind::Pinnacle
        );
        assert_eq!(
            classify_area_code("Conquerors_Castle_Vampire_Arena", 82),
            ZoneKind::Pinnacle
        );
        assert_eq!(
            classify_area_code("ExpeditionLogBook_Tundra", 81),
            ZoneKind::Map
        );
        assert_eq!(
            classify_area_code("IncursionHubEndgame", 65),
            ZoneKind::Map
        );
        // Low-level campaign Conquerors zone (no `_Endgame`, lv 55) stays Campaign
        assert_eq!(
            classify_area_code("Conquerors_QuarryCamp", 55),
            ZoneKind::Campaign
        );

        let svc = MappingService::default();
        // 1. Startup hydration from SQLite sets Endgame immediately even before Client.txt events!
        svc.hydrate_character_from_db(&db, league);
        assert_eq!(svc.current_zone_snapshot().1, GamePhase::Endgame);

        // 2. Client.txt 128 KB tail hydration with NO LevelUp line & Hideout lv 65 (or lv 60) stays Endgame
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::Hydrated(HydratedLogState {
                current_zone_name: Some("Maze Hideout".to_string()),
                current_area_code: Some("HideoutMaze".to_string()),
                current_area_level: Some(65),
                zone_kind: Some(ZoneKind::Hideout),
                detected_character_name: None,
                detected_class_name: None,
                detected_level: None,
                confirmed_campaign: false,
                last_event_timestamp: Some(1_760_010_000),
            }),
            false,
        )
        .unwrap();
        assert_eq!(svc.current_zone_snapshot().1, GamePhase::Endgame);

        // 3. Real PoE 2 1.0 mapping sequence: Conquerors Endgame map -> unpaired [SCENE] ->
        //    Castle Pinnacle -> Hideout lv 60 -> Act 6 Town visit -> Expedition Logbook -> stays Endgame 100%!
        let lines = [
            r#"2026/12/16 03:10:00 1000 2caa [DEBUG Client 4616] Generating level 80 area "Conquerors_QuarryCamp_Endgame" with seed 777"#,
            r#"2026/12/16 03:10:01 1001 775a [INFO Client 4616] [SCENE] Set Source [Quarry Camp]"#,
            // Unpaired `[SCENE]` line >20s later with NO AreaGenerated (`area_level == None`)
            r#"2026/12/16 03:12:30 1002 775a [INFO Client 4616] [SCENE] Set Source [Noble Cemetery]"#,
            r#"2026/12/16 03:15:00 1003 2caa [DEBUG Client 4616] Generating level 82 area "Conquerors_Castle_Vampire" with seed 888"#,
            r#"2026/12/16 03:15:01 1004 775a [INFO Client 4616] [SCENE] Set Source [Vampire Castle]"#,
            r#"2026/12/16 03:18:00 1005 2caa [DEBUG Client 4616] Generating level 60 area "HideoutLimestone" with seed 1"#,
            r#"2026/12/16 03:18:01 1006 775a [INFO Client 4616] [SCENE] Set Source [Limestone Hideout]"#,
            // Visiting Act 6 Town (`G6_town`, lv 64) as Lv 92 must NEVER revert to Campaign!
            r#"2026/12/16 03:19:00 1007 2caa [DEBUG Client 4616] Generating level 64 area "G6_town" with seed 1"#,
            r#"2026/12/16 03:19:01 1008 775a [INFO Client 4616] [SCENE] Set Source [All That Remains]"#,
            r#"2026/12/16 03:20:00 1009 2caa [DEBUG Client 4616] Generating level 81 area "ExpeditionLogBook_Tundra" with seed 999"#,
            r#"2026/12/16 03:20:01 1010 775a [INFO Client 4616] [SCENE] Set Source [Tundra]"#,
        ];

        for line in lines {
            if let Some(ev) = parse_client_log_line(line, &[]) {
                svc.handle_event(&db, league, &ev, false).unwrap();
                assert_eq!(
                    svc.current_zone_snapshot().1,
                    GamePhase::Endgame,
                    "Lv 92 mapper unexpectedly left Endgame after line: {line}"
                );
            }
        }

        // 4. Logging into a low-level alt entering confirmed Campaign Act 1 (`G1_2`, lv 2)
        //    cleanly switches back to Campaign!
        let alt_lines = [
            r#"2026/12/16 03:30:00 1011 2caa [DEBUG Client 4616] Generating level 2 area "G1_2" with seed 1234"#,
            r#"2026/12/16 03:30:01 1012 775a [INFO Client 4616] [SCENE] Set Source [Clearfell]"#,
        ];
        for line in alt_lines.into_iter().chain([
            r#"2026/12/16 03:31:00 1013 2caa [DEBUG Client 4616] Generating level 1 area "G1_town" with seed 1"#,
            r#"2026/12/16 03:31:01 1014 775a [INFO Client 4616] [SCENE] Set Source [Clearfell Encampment]"#,
        ]) {
            let ev = parse_client_log_line(line, &[]).unwrap();
            svc.handle_event(&db, league, &ev, false).unwrap();
            svc.hydrate_character_from_db(&db, league);
            let dashboard = svc.get_dashboard(&db, league, None).unwrap();
            assert!(dashboard.character_profile.is_none());
            assert_eq!(svc.current_zone_snapshot().1, GamePhase::Campaign);
        }
        let restart = MappingService::default();
        restart.hydrate_character_from_db(&db, league);
        let tail = format!("{}\n2026/12/16 03:31:00 1013 2caa [DEBUG Client 4616] Generating level 1 area \"G1_town\" with seed 1\n", alt_lines.join("\n"));
        let hydrated =
            crate::client_log::parser::hydrate_state_from_tail_bytes(tail.as_bytes(), false);
        restart
            .handle_event(&db, league, &ClientLogEvent::Hydrated(hydrated), false)
            .unwrap();
        assert!(restart
            .get_dashboard(&db, league, None)
            .unwrap()
            .character_profile
            .is_none());
        assert_eq!(restart.current_zone_snapshot().1, GamePhase::Campaign);
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::LevelUp {
                character_name: "Alt".into(),
                class_name: None,
                level: 3,
                timestamp: 1_800_000_000,
            },
            false,
        )
        .unwrap();
        assert_eq!(
            svc.get_dashboard(&db, league, None)
                .unwrap()
                .character_profile
                .unwrap()
                .level,
            Some(3)
        );
        assert_eq!(svc.current_zone_snapshot().1, GamePhase::Campaign);
    }
}
