pub mod analytics;

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::debug;

use crate::client_log::parser::{
    classify_zone_name, is_endgame_town, ClientLogEvent, ZoneKind,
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

/// Maximum pause window (15 min) for Safeguard 1: resuming an open map portal
/// when PoE 2 logs `: You have entered <Map>.` without a fresh `Generating level` line.
const NO_SEED_PORTAL_REENTRY_WINDOW_SECS: i64 = 15 * 60;

/// Cap single inter-map hideout gap attributed to a closing run (30 min) so overnight AFK
/// never distorts Hideout %.
const MAX_SINGLE_HIDEOUT_GAP_SECS: i64 = 30 * 60;

#[derive(Debug, Clone)]
struct PendingAreaGenerated {
    area_level: u32,
    area_code: String,
    seed: Option<u64>,
    zone_kind: ZoneKind,
    timestamp: i64,
}

#[derive(Debug, Clone)]
struct ActiveRunState {
    run_id: i64,
    session_id: i64,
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
/// Key PoE 2 rules:
/// - Hideouts log `level 60` (`Generating level 60 area "Hideout..."`) and are ALWAYS `Endgame`.
/// - Maps, Pinnacles, and Endgame Towns (`The Ziggurat Refuge` / `area_level >= 65`) are `Endgame`.
/// - Campaign zones (`ZoneKind::Campaign` with `area_level < 65`) AND Campaign Towns (`ZoneKind::Town`
///   with `area_level < 65` and not an Endgame Town) are `Campaign` (cleanly returning to `Campaign`
///   when switching to a leveling alt!).
/// - Detected character level `>= 65` resolves to `Endgame` unless actively inside a `< 65` Campaign zone/town.
pub fn classify_game_phase(
    prev: GamePhase,
    zone_kind: Option<ZoneKind>,
    area_level: Option<u32>,
    zone_name: Option<&str>,
    area_code: Option<&str>,
    detected_char_level: Option<u32>,
) -> GamePhase {
    if is_endgame_town(zone_name, area_code) {
        return GamePhase::Endgame;
    }

    match zone_kind {
        Some(ZoneKind::Hideout | ZoneKind::Map | ZoneKind::Pinnacle) => GamePhase::Endgame,
        Some(ZoneKind::Campaign) => {
            if area_level.is_some_and(|lvl| lvl >= 65) {
                GamePhase::Endgame
            } else {
                GamePhase::Campaign
            }
        }
        Some(ZoneKind::Town) => {
            if area_level.is_some_and(|lvl| lvl >= 65) {
                GamePhase::Endgame
            } else {
                // Sitting in Clearfell Encampment / Ardura Caravan / Ziggurat Encampment / Kingsmarch
                // / The Hideaway / All That Remains activates Campaign phase unless char is lv>=65 with no low area level
                if area_level.is_none() && detected_char_level.is_some_and(|lvl| lvl >= 65) {
                    GamePhase::Endgame
                } else {
                    GamePhase::Campaign
                }
            }
        }
        None => {
            if detected_char_level.is_some_and(|lvl| lvl >= 65) {
                GamePhase::Endgame
            } else {
                prev
            }
        }
    }
}

#[derive(Debug, Default)]
struct LiveMappingRuntime {
    pending_area: Option<PendingAreaGenerated>,
    location_kind: Option<ZoneKind>,
    game_phase: GamePhase,
    current_zone_name: Option<String>,
    current_area_code: Option<String>,
    current_area_level: Option<u32>,
    zone_entered_at: Option<i64>,
    active_run: Option<ActiveRunState>,
    detected_character_name: Option<String>,
    detected_class_name: Option<String>,
    detected_level: Option<u32>,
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
}

impl MappingService {
    /// Lightweight synchronous snapshot for `tab_detector.rs` Hideout-only gating.
    pub fn current_zone_snapshot(&self) -> (Option<ZoneKind>, GamePhase, Option<String>) {
        match self.runtime.lock() {
            Ok(rt) => (rt.location_kind, rt.game_phase, rt.current_zone_name.clone()),
            Err(_) => (None, GamePhase::Unknown, None),
        }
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
            let rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;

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
                let (live_map, live_ho, in_ho) = if let Some(paused) = run.paused_in_hideout_at {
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

        match event {
            ClientLogEvent::Hydrated(state) => {
                if let Some(ref ch) = state.detected_character_name {
                    rt.detected_character_name = Some(ch.clone());
                }
                if let Some(ref cls) = state.detected_class_name {
                    rt.detected_class_name = Some(cls.clone());
                }
                if let Some(lvl) = state.detected_level {
                    rt.detected_level = Some(lvl);
                }
                if state.has_zone() {
                    rt.location_kind = state.zone_kind;
                    rt.current_zone_name = state.current_zone_name.clone();
                    rt.current_area_code = state.current_area_code.clone();
                    rt.current_area_level = state.current_area_level;
                    rt.zone_entered_at = state.last_event_timestamp;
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

            ClientLogEvent::AreaGenerated {
                area_level,
                area_code,
                seed,
                zone_kind,
                timestamp,
            } => {
                rt.pending_area = Some(PendingAreaGenerated {
                    area_level: *area_level,
                    area_code: area_code.clone(),
                    seed: *seed,
                    zone_kind: *zone_kind,
                    timestamp: *timestamp,
                });
                let next_phase = classify_game_phase(
                    rt.game_phase,
                    Some(*zone_kind),
                    Some(*area_level),
                    None,
                    Some(area_code.as_str()),
                    rt.detected_level,
                );
                let phase_or_kind_changed =
                    next_phase != rt.game_phase || rt.location_kind != Some(*zone_kind);
                rt.location_kind = Some(*zone_kind);
                rt.current_area_code = Some(area_code.clone());
                rt.current_area_level = Some(*area_level);
                rt.game_phase = next_phase;
                Ok(HandleEventOutcome {
                    state_changed: phase_or_kind_changed,
                    ..Default::default()
                })
            }

            ClientLogEvent::ZoneEntered {
                zone_name,
                from_scene_fallback,
                timestamp,
            } => {
                // Consume fresh AreaGenerated if it occurred within 20s before ZoneEntered
                let fresh_area = rt.pending_area.take().filter(|p| {
                    let dt = *timestamp - p.timestamp;
                    (-2..=20).contains(&dt)
                });

                // Skip duplicate `[SCENE]` fallback for the exact zone we are already standing in
                if *from_scene_fallback {
                    if let (Some(ref cur), Some(prev_ts)) =
                        (&rt.current_zone_name, rt.zone_entered_at)
                    {
                        if cur.eq_ignore_ascii_case(zone_name) && (*timestamp - prev_ts).abs() <= 5 {
                            return Ok(HandleEventOutcome::default());
                        }
                    }
                }

                // ---------------------------------------------------------------
                // SAFEGUARD 1: No-Seed Map Portal Re-Entry & Same-Seed Re-Entry
                // Returning from Hideout into an already-open map portal often emits
                // `: You have entered <Map>.` WITHOUT a fresh `Generating level` line.
                // Resume the paused active map run & accumulate interim hideout_secs!
                // ---------------------------------------------------------------
                if let Some(ref mut active) = rt.active_run {
                    if matches!(active.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle) {
                        if let Some(paused_ts) = active.paused_in_hideout_at {
                            let same_name = active.map_name.eq_ignore_ascii_case(zone_name);
                            let same_seed_reentry = match (&fresh_area, active.seed) {
                                (Some(a), Some(prev_seed)) => {
                                    same_name && a.seed == Some(prev_seed)
                                }
                                _ => false,
                            };
                            let no_seed_portal_reentry = fresh_area.is_none()
                                && same_name
                                && (*timestamp - paused_ts) >= 0
                                && (*timestamp - paused_ts) <= NO_SEED_PORTAL_REENTRY_WINDOW_SECS;

                            if same_seed_reentry || no_seed_portal_reentry {
                                let interim_ho = (*timestamp - paused_ts).max(0);
                                active.accumulated_hideout_secs += interim_ho;
                                active.paused_in_hideout_at = None;
                                active.last_resumed_at = *timestamp;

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

                                rt.location_kind = Some(kind);
                                rt.current_zone_name = Some(name);
                                rt.current_area_code = Some(code);
                                rt.current_area_level = Some(lvl);
                                rt.zone_entered_at = Some(*timestamp);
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
                        }
                    }
                }

                // Resolve zone kind & metadata
                let (zone_kind, area_code, area_level, seed) = if let Some(a) = fresh_area {
                    let name_kind = classify_zone_name(zone_name, Some(a.area_level));
                    let resolved_kind = match name_kind {
                        ZoneKind::Hideout | ZoneKind::Town => name_kind,
                        _ => a.zone_kind,
                    };
                    (resolved_kind, a.area_code, a.area_level, a.seed)
                } else {
                    let k = classify_zone_name(zone_name, None);
                    (k, String::new(), 0, None)
                };

                // Entering Hideout or Town
                if matches!(zone_kind, ZoneKind::Hideout | ZoneKind::Town) {
                    if let Some(ref mut active) = rt.active_run {
                        if matches!(active.zone_kind, ZoneKind::Map | ZoneKind::Pinnacle) {
                            // Pause active map run while player visits Hideout/Town
                            if active.paused_in_hideout_at.is_none() {
                                active.accumulated_map_secs +=
                                    (*timestamp - active.last_resumed_at).max(0);
                                active.paused_in_hideout_at = Some(*timestamp);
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
                            // Entering Town closes any active Campaign zone split cleanly
                            let open = rt.active_run.take().unwrap();
                            close_active_run_in_db(db, &open, *timestamp, is_historical_replay)?;
                        }
                    }

                    rt.location_kind = Some(zone_kind);
                    rt.current_zone_name = Some(zone_name.clone());
                    rt.current_area_code = if area_code.is_empty() {
                        None
                    } else {
                        Some(area_code)
                    };
                    rt.current_area_level = if area_level > 0 { Some(area_level) } else { None };
                    rt.zone_entered_at = Some(*timestamp);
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
                    close_active_run_in_db(db, &prev, *timestamp, is_historical_replay)?;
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
                    *timestamp,
                    latest_snap_id,
                )?;
                if is_historical_replay {
                    db.update_mapping_session_started_at(session.id, *timestamp)?;
                }

                let mut inserted_map_run = false;
                let mut inserted_campaign_run = false;

                let run_id = if is_historical_replay {
                    if let Some(existing_id) =
                        db.find_duplicate_map_run(league, zone_name, *timestamp)?
                    {
                        existing_id
                    } else {
                        let created = db.insert_map_run(&NewMapRun {
                            session_id: session.id,
                            league: league.to_string(),
                            character_name: char_name.clone(),
                            map_name: zone_name.clone(),
                            area_code: area_code.clone(),
                            area_level,
                            zone_kind: zone_kind.as_str().to_string(),
                            started_at: *timestamp,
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
                        map_name: zone_name.clone(),
                        area_code: area_code.clone(),
                        area_level,
                        zone_kind: zone_kind.as_str().to_string(),
                        started_at: *timestamp,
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
                    map_name: zone_name.clone(),
                    area_code: area_code.clone(),
                    area_level,
                    seed,
                    zone_kind,
                    started_at: *timestamp,
                    last_resumed_at: *timestamp,
                    accumulated_map_secs: 0,
                    accumulated_hideout_secs: 0,
                    paused_in_hideout_at: None,
                    deaths: 0,
                    stash_start_snapshot_id: latest_snap_id,
                });

                rt.location_kind = Some(zone_kind);
                rt.current_zone_name = Some(zone_name.clone());
                rt.current_area_code = if area_code.is_empty() {
                    None
                } else {
                    Some(area_code)
                };
                rt.current_area_level = if area_level > 0 { Some(area_level) } else { None };
                rt.zone_entered_at = Some(*timestamp);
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

            ClientLogEvent::PlayerDeath {
                character_name,
                timestamp,
                ..
            } => {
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
}

#[derive(Default)]
pub(crate) struct HandleEventOutcome {
    pub state_changed: bool,
    pub inserted_map_run: bool,
    pub inserted_campaign_run: bool,
    pub inserted_leveling_event: bool,
    pub player_died: Option<PlayerDiedEvent>,
}

fn close_active_run_in_db(
    db: &Database,
    run: &ActiveRunState,
    end_ts: i64,
    is_historical_replay: bool,
) -> AppResult<()> {
    let mut final_map_secs = run.accumulated_map_secs;
    let mut final_ho_secs = run.accumulated_hideout_secs;

    if let Some(paused_ts) = run.paused_in_hideout_at {
        final_ho_secs += (end_ts - paused_ts).clamp(0, MAX_SINGLE_HIDEOUT_GAP_SECS);
    } else {
        final_map_secs += (end_ts - run.last_resumed_at).max(0);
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
    let d2e = end.divine_to_exalt.max(start.divine_to_exalt).max(1.0);
    let delta_div = delta_ex / d2e;
    Some((delta_ex, delta_div))
}

fn event_timestamp(ev: &ClientLogEvent) -> i64 {
    match ev {
        ClientLogEvent::Hydrated(st) => st.last_event_timestamp.unwrap_or_else(unix_timestamp),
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
        assert_eq!(exhumed.duration_secs, 180); // 100s + 80s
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

        // PoE 2 Hideout logs level 60 => Endgame!
        assert_eq!(
            classify_game_phase(
                GamePhase::Campaign,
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
}
