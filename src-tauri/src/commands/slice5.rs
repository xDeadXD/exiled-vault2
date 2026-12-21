use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::campaign::{CampaignService, CampaignStatePayload};
use crate::client_log::parser::validate_custom_whisper_regex;
use crate::client_log::{ClientLogService, ClientLogStatus, ImportTodayResult};
use crate::clipboard::ClipboardOwner;
use crate::db::{unix_timestamp, Database, TradeWhisperFilter, TradeWhisperRecord};
use crate::error::AppResult;
use crate::mapping::{MappingDashboardPayload, MappingService};
use crate::state::OverlayRuntimeState;
use crate::trade_companion::{TradeActionCopyResult, TradeCompanionService, TradeWhisperAction};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexTestResult {
    pub valid: bool,
    pub matched: bool,
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Unified Client.txt Engine Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn client_log_get_status(
    db: State<'_, Database>,
    client_log: State<'_, ClientLogService>,
) -> AppResult<ClientLogStatus> {
    client_log.get_status(&db)
}

/// Safeguard 2: Silent historical replay of today's `Client.txt` lines.
/// Never broadcasts onto the live channel, never triggers Stash sync, never emits `"player-died"`,
/// never plays whisper chimes, and marks whispers >10 minutes old as `"done"`.
#[tauri::command]
pub fn client_log_import_today(
    app: AppHandle,
    db: State<'_, Database>,
    client_log: State<'_, ClientLogService>,
    mapping: State<'_, MappingService>,
    campaign: State<'_, CampaignService>,
    trade_companion: State<'_, TradeCompanionService>,
    league: Option<String>,
) -> AppResult<ImportTodayResult> {
    let active_league = match league.filter(|s| !s.trim().is_empty()) {
        Some(lg) => lg,
        None => db.get_settings()?.league,
    };

    let (today_date, lines_scanned, events, truncated_by_cap) =
        client_log.read_and_parse_today_events(&db)?;
    let events_parsed = events.len();
    let now = unix_timestamp();

    let map_stats = mapping.replay_historical_events(&db, &active_league, &events, now)?;
    let camp_updated = campaign.replay_historical_events(&db, &events)?;
    let whispers_imported = trade_companion.replay_historical_events(&db, &events, now)?;

    // Emit single silent state refresh payloads to main + hud (never live alert/death/chime events)
    if let Ok(dash) = mapping.get_dashboard(&db, &active_league, None) {
        let _ = app.emit("mapping-state-updated", &dash);
    }
    if let Some(camp_state) = camp_updated {
        let _ = app.emit("campaign-state-updated", &camp_state);
    }
    if let Ok(all_whispers) = db.list_trade_whispers(&TradeWhisperFilter {
        limit: Some(200),
        ..Default::default()
    }) {
        let _ = app.emit("trade-whisper-updated", &all_whispers);
    }

    Ok(ImportTodayResult {
        today_date,
        lines_scanned,
        events_parsed,
        map_runs_imported: map_stats.map_runs_imported,
        campaign_splits_imported: map_stats.campaign_splits_imported,
        leveling_events_imported: map_stats.leveling_events_imported,
        whispers_imported,
        detected_character: map_stats.detected_character,
        truncated_by_cap,
    })
}

#[tauri::command]
pub fn client_log_test_custom_regex(pattern: String, sample: Option<String>) -> RegexTestResult {
    match validate_custom_whisper_regex(&pattern, sample.as_deref()) {
        Ok(matched) => RegexTestResult {
            valid: true,
            matched,
            error: None,
        },
        Err(err) => RegexTestResult {
            valid: false,
            matched: false,
            error: Some(err),
        },
    }
}

// ---------------------------------------------------------------------------
// Mapping & Character Analytics Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn mapping_get_dashboard(
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    overlay_state: State<'_, OverlayRuntimeState>,
    league: String,
    session_id: Option<i64>,
) -> AppResult<MappingDashboardPayload> {
    let (poe2_running, poe2_focused) = overlay_state
        .game_window
        .lock()
        .map(|gw| (gw.detected, gw.focused && !gw.minimized))
        .unwrap_or((false, false));
    let _ = mapping.sync_activity_tick(&db, &league, poe2_running, poe2_focused, unix_timestamp());
    mapping.get_dashboard(&db, &league, session_id)
}

#[tauri::command]
pub fn mapping_start_session(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
    notes: Option<String>,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.start_new_session(&db, &league, notes.as_deref())?;
    let _ = app.emit("mapping-state-updated", &dash);
    Ok(dash)
}

#[tauri::command]
pub fn mapping_reset_session(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.reset_current_session(&db, &league)?;
    let _ = app.emit("mapping-state-updated", &dash);
    Ok(dash)
}

#[tauri::command]
pub fn mapping_end_session(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
    session_id: i64,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.end_session(&db, &league, session_id)?;
    let _ = app.emit("mapping-state-updated", &dash);
    Ok(dash)
}

#[tauri::command]
pub fn mapping_delete_run(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
    run_id: i64,
    session_id: Option<i64>,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.delete_run(&db, &league, run_id, session_id)?;
    let _ = app.emit("mapping-state-updated", &dash);
    Ok(dash)
}

#[tauri::command]
pub fn mapping_set_pinned_character(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
    character_name: Option<String>,
    session_id: Option<i64>,
    identity_revision: Option<u64>,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.set_pinned_character(
        &db,
        &league,
        character_name.as_deref(),
        session_id,
        identity_revision,
    )?;
    if let Ok(default_dash) = mapping.get_dashboard(&db, &league, None) {
        let _ = app.emit("mapping-state-updated", &default_dash);
    }
    Ok(dash)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn mapping_remove_character_history(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
    character_name: String,
    expected_row_count: usize,
    session_id: Option<i64>,
    identity_revision: Option<u64>,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.remove_character_history(
        &db,
        &league,
        &character_name,
        expected_row_count,
        session_id,
        identity_revision,
    )?;
    if let Ok(default_dash) = mapping.get_dashboard(&db, &league, None) {
        let _ = app.emit("mapping-state-updated", &default_dash);
    }
    Ok(dash)
}

#[tauri::command]
pub fn mapping_allow_character_detection(
    app: AppHandle,
    db: State<'_, Database>,
    mapping: State<'_, MappingService>,
    league: String,
    character_name: String,
    session_id: Option<i64>,
    identity_revision: Option<u64>,
) -> AppResult<MappingDashboardPayload> {
    let dash = mapping.allow_character_detection(
        &db,
        &league,
        &character_name,
        session_id,
        identity_revision,
    )?;
    if let Ok(default_dash) = mapping.get_dashboard(&db, &league, None) {
        let _ = app.emit("mapping-state-updated", &default_dash);
    }
    Ok(dash)
}

// ---------------------------------------------------------------------------
// Auto-Advancing Campaign Guide & Act Tracker HUD Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn campaign_get_state(
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
) -> AppResult<CampaignStatePayload> {
    campaign.get_state(&db)
}

#[tauri::command]
pub fn campaign_select_route(
    app: AppHandle,
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
    route_id: String,
) -> AppResult<CampaignStatePayload> {
    let state = campaign.select_route(&db, &route_id)?;
    let _ = app.emit("campaign-state-updated", &state);
    Ok(state)
}

#[tauri::command]
pub fn campaign_select_zone(
    app: AppHandle,
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
    act_id: Option<String>,
    zone_id: Option<String>,
) -> AppResult<CampaignStatePayload> {
    let state = campaign.select_zone(&db, act_id.as_deref(), zone_id.as_deref())?;
    let _ = app.emit("campaign-state-updated", &state);
    Ok(state)
}

#[tauri::command]
pub fn campaign_toggle_step(
    app: AppHandle,
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
    step_id: String,
    completed: bool,
) -> AppResult<CampaignStatePayload> {
    let state = campaign.toggle_step(&db, &step_id, completed)?;
    let _ = app.emit("campaign-state-updated", &state);
    Ok(state)
}

#[tauri::command]
pub fn campaign_reset_progress(
    app: AppHandle,
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
) -> AppResult<CampaignStatePayload> {
    let state = campaign.reset_progress(&db)?;
    let _ = app.emit("campaign-state-updated", &state);
    Ok(state)
}

#[tauri::command]
pub fn campaign_import_route(
    app: AppHandle,
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
    raw_json: String,
    route_name: Option<String>,
) -> AppResult<CampaignStatePayload> {
    let state = campaign.import_custom_route(&db, &raw_json, route_name.as_deref())?;
    let _ = app.emit("campaign-state-updated", &state);
    Ok(state)
}

#[tauri::command]
pub fn campaign_delete_route(
    app: AppHandle,
    db: State<'_, Database>,
    campaign: State<'_, CampaignService>,
    route_id: String,
) -> AppResult<CampaignStatePayload> {
    let state = campaign.delete_custom_route(&db, &route_id)?;
    let _ = app.emit("campaign-state-updated", &state);
    Ok(state)
}

// ---------------------------------------------------------------------------
// ToS-Safe Trade Companion Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn trade_companion_list_whispers(
    db: State<'_, Database>,
    filter: Option<TradeWhisperFilter>,
) -> AppResult<Vec<TradeWhisperRecord>> {
    db.list_trade_whispers(&filter.unwrap_or_default())
}

#[tauri::command]
pub fn trade_companion_copy_action(
    window: tauri::Window,
    db: State<'_, Database>,
    trade_companion: State<'_, TradeCompanionService>,
    whisper_id: i64,
    action: TradeWhisperAction,
) -> AppResult<TradeActionCopyResult> {
    trade_companion.copy_single_action(&db, ClipboardOwner::from_window(&window)?, whisper_id, action)
}

#[tauri::command]
pub fn trade_companion_set_status(
    app: AppHandle,
    db: State<'_, Database>,
    id: i64,
    status: String,
) -> AppResult<Vec<TradeWhisperRecord>> {
    db.set_trade_whisper_status(id, &status)?;
    let all = db.list_trade_whispers(&TradeWhisperFilter {
        limit: Some(200),
        ..Default::default()
    })?;
    let _ = app.emit("trade-whisper-updated", &all);
    Ok(all)
}

#[tauri::command]
pub fn trade_companion_clear(
    app: AppHandle,
    db: State<'_, Database>,
    status: Option<String>,
) -> AppResult<Vec<TradeWhisperRecord>> {
    db.clear_trade_whispers(status.as_deref())?;
    let all = db.list_trade_whispers(&TradeWhisperFilter {
        limit: Some(200),
        ..Default::default()
    })?;
    let _ = app.emit("trade-whisper-updated", &all);
    Ok(all)
}
