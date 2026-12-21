use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::{debug, warn};

use crate::client_log::parser::ClientLogEvent;
use crate::client_log::transitions::{TransitionIdentity, ZoneTransition};
use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

const BUILTIN_CAMPAIGN_JSON: &str = include_str!("../../../data/campaign_poe2.json");
const MAX_CUSTOM_ROUTE_BYTES: usize = 2 * 1024 * 1024;

pub const ROUTE_RECOMMENDED: &str = "builtin:recommended";
pub const ROUTE_SPEEDRUN: &str = "builtin:speedrun";
pub const ROUTE_FULL_CLEAR: &str = "builtin:full_clear";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignStep {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub optional: Option<bool>,
    #[serde(default)]
    pub permanent: Option<bool>,
    #[serde(default)]
    pub reward_label: Option<String>,
    #[serde(default)]
    pub reward_category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_icon_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_icon_url: Option<String>,
    #[serde(default)]
    pub target_zone_id: Option<String>,
    #[serde(default)]
    pub section_divider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignZone {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub zone_aliases: Vec<String>,
    #[serde(default)]
    pub area_codes: Vec<String>,
    pub area_level: u32,
    pub x: f64,
    pub y: f64,
    pub has_waypoint: bool,
    #[serde(default)]
    pub has_boss: Option<bool>,
    #[serde(default)]
    pub has_upgrade_boss: Option<bool>,
    #[serde(default)]
    pub is_act_boss: Option<bool>,
    #[serde(default)]
    pub has_chest: Option<bool>,
    #[serde(default)]
    pub landmark_icon: Option<String>,
    #[serde(default)]
    pub is_town: Option<bool>,
    #[serde(default)]
    pub is_side_area: Option<bool>,
    pub connected_to: Vec<String>,
    pub steps: Vec<CampaignStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignAct {
    pub id: String,
    pub act_number: u32,
    pub name: String,
    pub subtitle: String,
    pub zones: Vec<CampaignZone>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignGuideData {
    pub version: String,
    pub game: String,
    pub preset_name: String,
    pub acts: Vec<CampaignAct>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignRouteMeta {
    pub id: String,
    pub name: String,
    pub is_builtin: bool,
    pub act_count: usize,
    pub zone_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignStatePayload {
    pub route_id: String,
    pub routes: Vec<CampaignRouteMeta>,
    pub data: CampaignGuideData,
    pub selected_act_id: String,
    pub selected_zone_id: String,
    pub live_zone_id: Option<String>,
    pub sticky_act_id: Option<String>,
    pub sticky_zone_id: Option<String>,
    pub in_town_zone_id: Option<String>,
    pub in_town_zone_name: Option<String>,
    pub last_auto_advanced_zone: Option<String>,
    pub last_auto_advanced_at: Option<i64>,
    pub visited_zone_ids: Vec<String>,
    pub completed_step_ids: HashMap<String, bool>,
    pub auto_advance_enabled: bool,
}

#[derive(Debug, Default)]
struct CampaignRuntimeState {
    selected_act_id: Option<String>,
    selected_zone_id: Option<String>,
    live_zone_id: Option<String>,
    sticky_act_id: Option<String>,
    sticky_zone_id: Option<String>,
    in_town_zone_id: Option<String>,
    in_town_zone_name: Option<String>,
    last_auto_advanced_zone: Option<String>,
    last_auto_advanced_at: Option<i64>,
    visited_zone_ids: HashSet<String>,
    pending_area_code: Option<(String, i64)>,
    last_advanced_transition: Option<TransitionIdentity>,
}

pub struct CampaignService {
    routes_dir: PathBuf,
    builtin_data: CampaignGuideData,
    runtime: Mutex<CampaignRuntimeState>,
}

impl CampaignService {
    pub fn new(routes_dir: PathBuf) -> AppResult<Self> {
        std::fs::create_dir_all(&routes_dir)?;
        let builtin_data = validate_campaign_route_json(BUILTIN_CAMPAIGN_JSON)?;
        Ok(Self {
            routes_dir,
            builtin_data,
            runtime: Mutex::new(CampaignRuntimeState::default()),
        })
    }

    #[cfg(test)]
    pub fn new_for_test(routes_dir: PathBuf) -> AppResult<Self> {
        Self::new(routes_dir)
    }

    pub fn spawn_subscriber(app: AppHandle, mut rx: broadcast::Receiver<ClientLogEvent>) {
        tauri::async_runtime::spawn(async move {
            loop {
                let event = match rx.recv().await {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        debug!("CampaignService subscriber lagged by {n} events");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };

                let (Some(db), Some(camp)) = (
                    app.try_state::<Database>(),
                    app.try_state::<CampaignService>(),
                ) else {
                    continue;
                };

                let updated = match event {
                    ClientLogEvent::Hydrated(state) => camp.on_hydrated(
                        &db,
                        state.current_area_code.as_deref(),
                        state.current_zone_name.as_deref(),
                        state.last_event_timestamp.unwrap_or_else(unix_timestamp),
                    ),
                    ClientLogEvent::ZoneTransition(tr) => camp.on_zone_transition(&db, &tr),
                    ClientLogEvent::AreaGenerated {
                        area_code,
                        timestamp,
                        ..
                    } => camp.on_area_generated(&db, &area_code, timestamp),
                    ClientLogEvent::ZoneEntered {
                        zone_name,
                        timestamp,
                        ..
                    } => camp.on_zone_entered(&db, &zone_name, timestamp),
                    _ => Ok(false),
                };

                match updated {
                    Ok(true) => {
                        if let Ok(payload) = camp.get_state(&db) {
                            let _ = app.emit("campaign-state-updated", &payload);
                        }
                    }
                    Ok(false) => {}
                    Err(err) => warn!("Campaign auto-advance error: {err}"),
                }
            }
        });
    }

    /// Silent startup tail hydration: positions Act Tracker on the player's current Campaign Act/Zone
    /// immediately without needing a zone transition.
    pub fn on_hydrated(
        &self,
        db: &Database,
        area_code: Option<&str>,
        zone_name: Option<&str>,
        timestamp: i64,
    ) -> AppResult<bool> {
        let settings = db.get_settings()?;
        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        let data = self.load_route_data(&route_id)?;

        let matched = area_code
            .and_then(|c| match_zone_by_area_code(&data, c))
            .or_else(|| zone_name.and_then(|z| match_zone_in_route(&data, z)));

        let Some((matched_act_id, matched_zone_id, matched_zone_name)) = matched else {
            return Ok(false);
        };

        let is_town = find_zone_by_id(&data, &matched_zone_id)
            .and_then(|z| z.is_town)
            .unwrap_or(false);

        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        rt.selected_act_id = Some(matched_act_id.clone());
        rt.selected_zone_id = Some(matched_zone_id.clone());
        rt.live_zone_id = Some(matched_zone_id.clone());
        if is_town {
            rt.in_town_zone_id = Some(matched_zone_id.clone());
            rt.in_town_zone_name = Some(matched_zone_name.clone());
        } else {
            rt.sticky_act_id = Some(matched_act_id);
            rt.sticky_zone_id = Some(matched_zone_id.clone());
            rt.in_town_zone_id = None;
            rt.in_town_zone_name = None;
        }
        rt.last_auto_advanced_zone = Some(matched_zone_name);
        rt.last_auto_advanced_at = Some(timestamp);
        rt.visited_zone_ids.insert(matched_zone_id);
        Ok(true)
    }

    /// Tracks `[DEBUG Client] Generating level <N> area "<Code>"` so Act Tracker matches
    /// immediately by `area_code` even when `: You have entered` is delayed or localized.
    pub fn on_area_generated(
        &self,
        db: &Database,
        area_code: &str,
        timestamp: i64,
    ) -> AppResult<bool> {
        let settings = db.get_settings()?;
        if !settings.campaign_auto_advance {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.pending_area_code = Some((area_code.trim().to_string(), timestamp));
            return Ok(false);
        }

        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        let data = self.load_route_data(&route_id)?;
        let Some((matched_act_id, matched_zone_id, matched_zone_name)) =
            match_zone_by_area_code(&data, area_code)
        else {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.pending_area_code = Some((area_code.trim().to_string(), timestamp));
            return Ok(false);
        };

        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            // Already matched this area code immediately; clear pending_area_code so a subsequent
            // unpaired `on_zone_entered` does not get overwritten by this already-applied code.
            rt.pending_area_code = None;
        }

        self.apply_zone_match(
            db,
            &route_id,
            &data,
            matched_act_id,
            matched_zone_id,
            matched_zone_name,
            timestamp,
        )
    }

    /// Handles a canonical `ZoneTransition` code-first (`area_code` before `display_label`),
    /// deduplicating by `tr.identity` so label enrichment never advances twice while still
    /// matching fallback zones without `areaCodes` (e.g., Lost Catacombs) when their label arrives.
    pub fn on_zone_transition(
        &self,
        db: &Database,
        tr: &ZoneTransition,
    ) -> AppResult<bool> {
        let settings = db.get_settings()?;
        if !settings.campaign_auto_advance {
            return Ok(false);
        }

        if tr.is_enrichment {
            let already_handled = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?
                .last_advanced_transition
                == Some(tr.identity);
            if already_handled {
                return Ok(false);
            }
        }

        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        let data = self.load_route_data(&route_id)?;
        let matched = tr
            .area_code
            .as_deref()
            .and_then(|c| match_zone_by_area_code(&data, c))
            .or_else(|| match_zone_in_route(&data, &tr.display_label));

        let Some((matched_act_id, matched_zone_id, matched_zone_name)) = matched else {
            return Ok(false);
        };

        let advanced = self.apply_zone_match(
            db,
            &route_id,
            &data,
            matched_act_id,
            matched_zone_id,
            matched_zone_name,
            tr.timestamp,
        )?;
        if advanced {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.last_advanced_transition = Some(tr.identity);
        }
        Ok(advanced)
    }

    /// Safeguard 2: Silent historical replay for "Import Today's Log".
    /// Advances visited zones & latest campaign location without per-line event spam.
    pub fn replay_historical_events(
        &self,
        db: &Database,
        events: &[ClientLogEvent],
    ) -> AppResult<Option<CampaignStatePayload>> {
        let mut matched_any = false;
        for ev in events {
            let matched = match ev {
                ClientLogEvent::ZoneTransition(tr) => self.on_zone_transition(db, tr)?,
                ClientLogEvent::AreaGenerated {
                    area_code,
                    timestamp,
                    ..
                } => self.on_area_generated(db, area_code, *timestamp)?,
                ClientLogEvent::ZoneEntered {
                    zone_name,
                    timestamp,
                    ..
                } => self.on_zone_entered(db, zone_name, *timestamp)?,
                _ => false,
            };
            if matched {
                matched_any = true;
            }
        }
        if matched_any {
            Ok(Some(self.get_state(db)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_state(&self, db: &Database) -> AppResult<CampaignStatePayload> {
        let settings = db.get_settings()?;
        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        let data = self.load_route_data(&route_id)?;
        let routes = self.list_routes();
        let completed_step_ids = db.list_campaign_progress(&route_id)?;

        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        // Validate selected act/zone against active route data
        let (selected_act_id, selected_zone_id) =
            resolve_selected_act_and_zone(&data, rt.selected_act_id.as_deref(), rt.selected_zone_id.as_deref());
        rt.selected_act_id = Some(selected_act_id.clone());
        rt.selected_zone_id = Some(selected_zone_id.clone());

        let mut visited: Vec<String> = rt.visited_zone_ids.iter().cloned().collect();
        visited.sort();

        let valid_sticky_zone = rt
            .sticky_zone_id
            .as_deref()
            .filter(|zid| find_zone_by_id(&data, zid).is_some())
            .map(str::to_string);
        let valid_sticky_act = valid_sticky_zone
            .as_deref()
            .and_then(|_| rt.sticky_act_id.clone());
        let valid_in_town_id = rt
            .in_town_zone_id
            .as_deref()
            .filter(|zid| find_zone_by_id(&data, zid).is_some())
            .map(str::to_string);
        let valid_in_town_name = valid_in_town_id
            .as_deref()
            .and_then(|_| rt.in_town_zone_name.clone());

        Ok(CampaignStatePayload {
            route_id,
            routes,
            data,
            selected_act_id,
            selected_zone_id,
            live_zone_id: rt.live_zone_id.clone(),
            sticky_act_id: valid_sticky_act,
            sticky_zone_id: valid_sticky_zone,
            in_town_zone_id: valid_in_town_id,
            in_town_zone_name: valid_in_town_name,
            last_auto_advanced_zone: rt.last_auto_advanced_zone.clone(),
            last_auto_advanced_at: rt.last_auto_advanced_at,
            visited_zone_ids: visited,
            completed_step_ids,
            auto_advance_enabled: settings.campaign_auto_advance,
        })
    }

    pub fn select_route(&self, db: &Database, route_id: &str) -> AppResult<CampaignStatePayload> {
        let resolved = self.resolve_route_id(route_id);
        let mut settings = db.get_settings()?;
        settings.active_campaign_route_id = resolved;
        db.save_settings(&settings)?;
        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.selected_act_id = None;
            rt.selected_zone_id = None;
        }
        self.get_state(db)
    }

    pub fn select_zone(
        &self,
        db: &Database,
        act_id: Option<&str>,
        zone_id: Option<&str>,
    ) -> AppResult<CampaignStatePayload> {
        let settings = db.get_settings()?;
        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        let data = self.load_route_data(&route_id)?;

        let mut rt = self
            .runtime
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        if let Some(zid) = zone_id.filter(|s| !s.trim().is_empty()) {
            for act in &data.acts {
                if act.zones.iter().any(|z| z.id == zid) {
                    rt.selected_act_id = Some(act.id.clone());
                    rt.selected_zone_id = Some(zid.to_string());
                    drop(rt);
                    return self.get_state(db);
                }
            }
        }
        if let Some(aid) = act_id.filter(|s| !s.trim().is_empty()) {
            if let Some(act) = data.acts.iter().find(|a| a.id == aid) {
                rt.selected_act_id = Some(act.id.clone());
                rt.selected_zone_id = act.zones.first().map(|z| z.id.clone());
            }
        }
        drop(rt);
        self.get_state(db)
    }

    pub fn toggle_step(
        &self,
        db: &Database,
        step_id: &str,
        completed: bool,
    ) -> AppResult<CampaignStatePayload> {
        let settings = db.get_settings()?;
        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        db.set_campaign_step_completed(&route_id, step_id, completed)?;
        self.get_state(db)
    }

    pub fn reset_progress(&self, db: &Database) -> AppResult<CampaignStatePayload> {
        let settings = db.get_settings()?;
        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        db.reset_campaign_progress(&route_id)?;
        {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.visited_zone_ids.clear();
        }
        self.get_state(db)
    }

    /// Validates and persists a user-imported custom route JSON under `app_data_dir/routes/`.
    pub fn import_custom_route(
        &self,
        db: &Database,
        raw_json: &str,
        route_name_override: Option<&str>,
    ) -> AppResult<CampaignStatePayload> {
        if raw_json.len() > MAX_CUSTOM_ROUTE_BYTES {
            return Err(AppError::InvalidInput(
                "Campaign route JSON exceeds 2 MB safety limit.".to_string(),
            ));
        }

        let mut parsed = validate_campaign_route_json(raw_json)?;
        if let Some(name) = route_name_override.map(str::trim).filter(|s| !s.is_empty()) {
            parsed.preset_name = name.to_string();
        } else if parsed.preset_name.trim().is_empty() {
            parsed.preset_name = "Custom Route".to_string();
        }

        let slug = sanitize_route_slug(&parsed.preset_name);
        let route_id = format!("custom:{slug}");
        let file_path = self.routes_dir.join(format!("{slug}.json"));
        let serialized = serde_json::to_string_pretty(&parsed)?;
        std::fs::write(&file_path, serialized)?;

        self.select_route(db, &route_id)
    }

    pub fn delete_custom_route(
        &self,
        db: &Database,
        route_id: &str,
    ) -> AppResult<CampaignStatePayload> {
        let Some(slug) = route_id.strip_prefix("custom:") else {
            return Err(AppError::InvalidInput(
                "Built-in campaign routes cannot be deleted.".to_string(),
            ));
        };
        let safe_slug = sanitize_route_slug(slug);
        let file_path = self.routes_dir.join(format!("{safe_slug}.json"));
        if file_path.is_file() {
            let _ = std::fs::remove_file(&file_path);
        }
        let _ = db.reset_campaign_progress(route_id);

        let settings = db.get_settings()?;
        if settings.active_campaign_route_id == route_id {
            self.select_route(db, ROUTE_RECOMMENDED)
        } else {
            self.get_state(db)
        }
    }

    /// Matches an incoming `ZoneEntered` event against the active route's `areaCodes`, zones,
    /// and aliases, highlights/advances the active Act & Zone, marks visited zones, and auto-checks
    /// explicit navigation steps (`targetZoneId == matched_zone.id`) from the previous zone.
    pub fn on_zone_entered(
        &self,
        db: &Database,
        zone_name: &str,
        timestamp: i64,
    ) -> AppResult<bool> {
        let settings = db.get_settings()?;
        if !settings.campaign_auto_advance {
            return Ok(false);
        }

        let pending_code = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            rt.pending_area_code
                .take()
                .filter(|(_, area_ts)| (-2..=20).contains(&(timestamp - *area_ts)))
                .map(|(code, _)| code)
        };

        let route_id = self.resolve_route_id(&settings.active_campaign_route_id);
        let data = self.load_route_data(&route_id)?;
        // Code-first: prefer verified `pending_code` before falling back to localized/English zone name.
        let Some((matched_act_id, matched_zone_id, matched_zone_name)) = pending_code
            .as_deref()
            .and_then(|c| match_zone_by_area_code(&data, c))
            .or_else(|| match_zone_in_route(&data, zone_name))
        else {
            return Ok(false);
        };

        self.apply_zone_match(
            db,
            &route_id,
            &data,
            matched_act_id,
            matched_zone_id,
            matched_zone_name,
            timestamp,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_zone_match(
        &self,
        db: &Database,
        route_id: &str,
        data: &CampaignGuideData,
        matched_act_id: String,
        matched_zone_id: String,
        matched_zone_name: String,
        timestamp: i64,
    ) -> AppResult<bool> {
        let is_town = find_zone_by_id(data, &matched_zone_id)
            .and_then(|z| z.is_town)
            .unwrap_or(false);

        let prev_candidates = {
            let mut rt = self
                .runtime
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let prev_selected = rt.selected_zone_id.clone();
            let prev_sticky = rt.sticky_zone_id.clone();

            rt.live_zone_id = Some(matched_zone_id.clone());
            rt.last_auto_advanced_zone = Some(matched_zone_name.clone());
            rt.last_auto_advanced_at = Some(timestamp);
            rt.visited_zone_ids.insert(matched_zone_id.clone());

            if is_town {
                let same_act_as_sticky = rt.sticky_act_id.as_deref()
                    == Some(matched_act_id.as_str())
                    && rt.sticky_zone_id.is_some();
                rt.in_town_zone_id = Some(matched_zone_id.clone());
                rt.in_town_zone_name = Some(matched_zone_name);
                if same_act_as_sticky {
                    // Keep the active progression zone sticky while briefly visiting town in the same act
                    if let (Some(sa), Some(sz)) =
                        (rt.sticky_act_id.clone(), rt.sticky_zone_id.clone())
                    {
                        rt.selected_act_id = Some(sa);
                        rt.selected_zone_id = Some(sz);
                    }
                } else {
                    // First zone entered or entered a new Act's town hub
                    rt.selected_act_id = Some(matched_act_id);
                    rt.selected_zone_id = Some(matched_zone_id.clone());
                    rt.sticky_act_id = None;
                    rt.sticky_zone_id = None;
                }
            } else {
                // Entering a campaign progression zone locks sticky tracking onto it and resumes live mode
                rt.sticky_act_id = Some(matched_act_id.clone());
                rt.sticky_zone_id = Some(matched_zone_id.clone());
                rt.selected_act_id = Some(matched_act_id);
                rt.selected_zone_id = Some(matched_zone_id.clone());
                rt.in_town_zone_id = None;
                rt.in_town_zone_name = None;
            }
            (prev_selected, prev_sticky)
        };

        // Auto-complete explicit "Go to <This Zone>" navigation step on the previous zone
        // (never auto-checks boss kills or side quests since PoE 2 doesn't log boss kills!)
        let mut checked_prev = HashSet::new();
        for prev_id in [prev_candidates.0, prev_candidates.1].into_iter().flatten() {
            if prev_id != matched_zone_id && checked_prev.insert(prev_id.clone()) {
                if let Some(prev_zone) = find_zone_by_id(data, &prev_id) {
                    for step in &prev_zone.steps {
                        if step.target_zone_id.as_deref() == Some(matched_zone_id.as_str()) {
                            let _ = db.set_campaign_step_completed(route_id, &step.id, true);
                        }
                    }
                }
            }
        }

        Ok(true)
    }

    fn resolve_route_id(&self, requested: &str) -> String {
        if requested == ROUTE_RECOMMENDED
            || requested == ROUTE_SPEEDRUN
            || requested == ROUTE_FULL_CLEAR
        {
            return requested.to_string();
        }
        if let Some(slug) = requested.strip_prefix("custom:") {
            let safe = sanitize_route_slug(slug);
            let p = self.routes_dir.join(format!("{safe}.json"));
            if p.is_file() {
                return format!("custom:{safe}");
            }
        }
        ROUTE_RECOMMENDED.to_string()
    }

    fn list_routes(&self) -> Vec<CampaignRouteMeta> {
        let act_count = self.builtin_data.acts.len();
        let zone_count: usize = self.builtin_data.acts.iter().map(|a| a.zones.len()).sum();

        let mut list = vec![
            CampaignRouteMeta {
                id: ROUTE_RECOMMENDED.to_string(),
                name: "Recommended".to_string(),
                is_builtin: true,
                act_count,
                zone_count,
            },
            CampaignRouteMeta {
                id: ROUTE_SPEEDRUN.to_string(),
                name: "Speedrun (Required + Upgrades)".to_string(),
                is_builtin: true,
                act_count,
                zone_count,
            },
            CampaignRouteMeta {
                id: ROUTE_FULL_CLEAR.to_string(),
                name: "Full Clear (All Bosses)".to_string(),
                is_builtin: true,
                act_count,
                zone_count,
            },
        ];

        if let Ok(entries) = std::fs::read_dir(&self.routes_dir) {
            let mut custom_entries: Vec<(String, CampaignGuideData)> = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(raw) = std::fs::read_to_string(&path) {
                        if let Ok(parsed) = validate_campaign_route_json(&raw) {
                            custom_entries.push((format!("custom:{stem}"), parsed));
                        }
                    }
                }
            }
            custom_entries.sort_by(|a, b| a.1.preset_name.cmp(&b.1.preset_name));
            for (id, data) in custom_entries {
                let zc: usize = data.acts.iter().map(|a| a.zones.len()).sum();
                list.push(CampaignRouteMeta {
                    id,
                    name: data.preset_name,
                    is_builtin: false,
                    act_count: data.acts.len(),
                    zone_count: zc,
                });
            }
        }

        list
    }

    fn load_route_data(&self, route_id: &str) -> AppResult<CampaignGuideData> {
        if let Some(slug) = route_id.strip_prefix("custom:") {
            let safe = sanitize_route_slug(slug);
            let path = self.routes_dir.join(format!("{safe}.json"));
            let raw = std::fs::read_to_string(&path)?;
            return validate_campaign_route_json(&raw);
        }

        let mut data = self.builtin_data.clone();
        match route_id {
            ROUTE_SPEEDRUN => {
                data.preset_name = "Speedrun (Required + Upgrades)".to_string();
                // Keep required steps + permanent upgrades, crafting benches, and runeforging unlocks;
                // hide pure gem/throwaway-rune/fluff optionals
                for act in &mut data.acts {
                    for zone in &mut act.zones {
                        zone.steps.retain(|st| {
                            if !st.optional.unwrap_or(false) || st.permanent == Some(true) {
                                return true;
                            }
                            matches!(
                                st.reward_category.as_deref(),
                                Some(
                                    "passive"
                                        | "spirit"
                                        | "resistance"
                                        | "life"
                                        | "stat"
                                        | "charm"
                                        | "ascendancy"
                                        | "bench"
                                )
                            )
                        });
                    }
                }
            }
            ROUTE_FULL_CLEAR => {
                data.preset_name = "Full Clear (All Bosses)".to_string();
            }
            _ => {
                data.preset_name = "Recommended".to_string();
            }
        }
        Ok(data)
    }
}

/// Validates a campaign route JSON document strictly so malformed imports never corrupt state.
pub fn validate_campaign_route_json(raw_json: &str) -> AppResult<CampaignGuideData> {
    let parsed: CampaignGuideData = serde_json::from_str(raw_json)
        .map_err(|e| AppError::InvalidInput(format!("Invalid campaign route JSON: {e}")))?;

    if parsed.acts.is_empty() {
        return Err(AppError::InvalidInput(
            "Campaign route must include at least one act.".to_string(),
        ));
    }

    let mut seen_act_ids = HashSet::new();
    let mut seen_step_ids = HashSet::new();

    for act in &parsed.acts {
        if act.id.trim().is_empty() || act.name.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "Every act must have a non-empty 'id' and 'name'.".to_string(),
            ));
        }
        if !seen_act_ids.insert(act.id.clone()) {
            return Err(AppError::InvalidInput(format!(
                "Duplicate act id '{}'.",
                act.id
            )));
        }
        if act.zones.is_empty() {
            return Err(AppError::InvalidInput(format!(
                "Act '{}' must contain at least one zone.",
                act.name
            )));
        }

        let mut seen_zone_ids = HashSet::new();
        for zone in &act.zones {
            if zone.id.trim().is_empty() || zone.name.trim().is_empty() {
                return Err(AppError::InvalidInput(format!(
                    "Act '{}' contains a zone with an empty id or name.",
                    act.name
                )));
            }
            if !seen_zone_ids.insert(zone.id.clone()) {
                return Err(AppError::InvalidInput(format!(
                    "Duplicate zone id '{}' in '{}'.",
                    zone.id, act.name
                )));
            }
            if !zone.x.is_finite() || !zone.y.is_finite() {
                return Err(AppError::InvalidInput(format!(
                    "Zone '{}' has invalid coordinates.",
                    zone.name
                )));
            }
            for step in &zone.steps {
                if step.id.trim().is_empty() || step.text.trim().is_empty() {
                    return Err(AppError::InvalidInput(format!(
                        "Zone '{}' has a step with empty id or text.",
                        zone.name
                    )));
                }
                if !seen_step_ids.insert(step.id.clone()) {
                    return Err(AppError::InvalidInput(format!(
                        "Duplicate step id '{}'.",
                        step.id
                    )));
                }
            }
        }
    }

    Ok(parsed)
}

pub fn normalize_zone_key(name: &str) -> String {
    let cleaned = name
        .trim()
        .replace(['’', '‘', '`', '\''], "")
        .replace(['–', '—', '-', '_', ':'], " ")
        .to_ascii_lowercase();
    let stripped = cleaned.strip_prefix("the ").unwrap_or(&cleaned);
    let mut out = String::with_capacity(stripped.len());
    let mut prev_space = false;
    for ch in stripped.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if ch.is_whitespace() && !prev_space && !out.is_empty() {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// Matches a PoE 2 `Client.txt` area code (e.g. `G1_2`, `C_G1_2`, `P1_Town`) against campaign zones.
pub fn match_zone_by_area_code(
    data: &CampaignGuideData,
    raw_area_code: &str,
) -> Option<(String, String, String)> {
    let trimmed = raw_area_code.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Strip legacy Cruel prefix `c_` so `C_G1_2` also matches `G1_2` cleanly
    let base_lower = lower.strip_prefix("c_").unwrap_or(&lower);

    for act in &data.acts {
        for zone in &act.zones {
            if zone.area_codes.iter().any(|code| {
                let c_low = code.trim().to_ascii_lowercase();
                c_low == lower || c_low == base_lower
            }) {
                return Some((act.id.clone(), zone.id.clone(), zone.name.clone()));
            }
        }
    }
    None
}

pub fn match_zone_in_route(
    data: &CampaignGuideData,
    raw_zone_name: &str,
) -> Option<(String, String, String)> {
    let exact_lower = raw_zone_name.trim().to_ascii_lowercase();
    if exact_lower.is_empty() {
        return None;
    }
    let norm_key = normalize_zone_key(raw_zone_name);

    // Pass 1: exact case-insensitive match on zone name or zoneAliases
    for act in &data.acts {
        for zone in &act.zones {
            if zone.name.eq_ignore_ascii_case(raw_zone_name.trim())
                || zone
                    .zone_aliases
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(raw_zone_name.trim()))
            {
                return Some((act.id.clone(), zone.id.clone(), zone.name.clone()));
            }
        }
    }

    // Pass 2: normalized match ignoring leading "The "
    for act in &data.acts {
        for zone in &act.zones {
            if normalize_zone_key(&zone.name) == norm_key
                || zone
                    .zone_aliases
                    .iter()
                    .any(|a| normalize_zone_key(a) == norm_key)
            {
                return Some((act.id.clone(), zone.id.clone(), zone.name.clone()));
            }
        }
    }

    None
}

fn find_zone_by_id<'a>(data: &'a CampaignGuideData, zone_id: &str) -> Option<&'a CampaignZone> {
    for act in &data.acts {
        if let Some(z) = act.zones.iter().find(|z| z.id == zone_id) {
            return Some(z);
        }
    }
    None
}

fn resolve_selected_act_and_zone(
    data: &CampaignGuideData,
    sel_act: Option<&str>,
    sel_zone: Option<&str>,
) -> (String, String) {
    if let (Some(aid), Some(zid)) = (sel_act, sel_zone) {
        if let Some(act) = data.acts.iter().find(|a| a.id == aid) {
            if act.zones.iter().any(|z| z.id == zid) {
                return (aid.to_string(), zid.to_string());
            }
        }
    }

    // Default to Act 1 -> The Grelwood (matches 05_campaign_guide.png) or first zone
    if let Some(first_act) = data.acts.first() {
        let default_zone = first_act
            .zones
            .iter()
            .find(|z| z.id == "the-grelwood")
            .or_else(|| first_act.zones.first())
            .map(|z| z.id.clone())
            .unwrap_or_default();
        (first_act.id.clone(), default_zone)
    } else {
        (String::new(), String::new())
    }
}

fn sanitize_route_slug(raw: &str) -> String {
    let mut slug = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if (ch == '-' || ch == '_' || ch == ' ') && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        format!("custom-route-{}", unix_timestamp())
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub fn ensure_routes_dir(base_data_dir: &Path) -> PathBuf {
    base_data_dir.join("routes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_campaign_poe2_covers_acts_1_to_6_validly() {
        let data = validate_campaign_route_json(BUILTIN_CAMPAIGN_JSON)
            .expect("built-in campaign_poe2.json must validate cleanly");
        assert_eq!(data.acts.len(), 6);
        assert_eq!(data.acts[0].id, "act-1");
        assert_eq!(data.acts[3].id, "act-4");
        assert_eq!(data.acts[4].id, "act-5");
        assert_eq!(data.acts[5].id, "act-6");

        // Every connectedTo edge must point to an existing zone inside the same act AND be symmetric
        for act in &data.acts {
            let zone_map: HashMap<&str, &CampaignZone> =
                act.zones.iter().map(|z| (z.id.as_str(), z)).collect();
            for zone in &act.zones {
                for target in &zone.connected_to {
                    let target_zone = zone_map.get(target.as_str()).unwrap_or_else(|| {
                        panic!(
                            "Act '{}' zone '{}' references missing connectedTo '{}'",
                            act.id, zone.id, target
                        )
                    });
                    assert!(
                        target_zone.connected_to.iter().any(|back| back == &zone.id),
                        "Act '{}' edge '{}' -> '{}' is not symmetric",
                        act.id,
                        zone.id,
                        target
                    );
                }
            }
        }

        // Verify PoE 2 1.0 Act 5 & Act 6 permanent upgrades + Acts 1-4 benches & runeforging
        let act5 = &data.acts[4];
        let slums = act5.zones.iter().find(|z| z.id == "slums-of-theopolis").unwrap();
        assert!(!slums.has_waypoint, "Slums of Theopolis has no waypoint in 1.0");
        let cisterns = act5.zones.iter().find(|z| z.id == "the-cisterns").unwrap();
        assert!(!cisterns.connected_to.contains(&"den-of-pleasure".to_string()));
        assert!(cisterns.steps.iter().any(|s| s.reward_category.as_deref() == Some("life") && s.permanent == Some(true)));
        let arena = act5.zones.iter().find(|z| z.id == "the-grand-arena").unwrap();
        assert!(arena.steps.iter().any(|s| s.text.contains("Dear Veronica") && s.reward_category.as_deref() == Some("passive")));
        let estate = act5.zones.iter().find(|z| z.id == "estate-of-the-high-templar").unwrap();
        assert!(!estate.steps.iter().any(|s| s.text.contains("Dear Veronica")));
        let crypt = act5.zones.iter().find(|z| z.id == "blighted-crypt").unwrap();
        assert!(crypt.steps.iter().any(|s| s.reward_category.as_deref() == Some("spirit") && s.permanent == Some(true)));
        let undercroft = act5.zones.iter().find(|z| z.id == "the-undercroft").unwrap();
        assert_eq!(undercroft.is_side_area, Some(false));
        let den = act5.zones.iter().find(|z| z.id == "den-of-pleasure").unwrap();
        assert!(den.connected_to.contains(&"fallen-estates".to_string()));
        assert!(den.connected_to.contains(&"the-undercroft".to_string()));
        assert!(den.steps.iter().any(|s| s.reward_category.as_deref() == Some("passive") && s.permanent == Some(true)));

        let act6 = &data.acts[5];
        let oriana = act6.zones.iter().find(|z| z.id == "orianas-dream").unwrap();
        assert!(oriana.steps.iter().any(|s| s.reward_category.as_deref() == Some("passive") && s.permanent == Some(true)));
        let nexus = act6.zones.iter().find(|z| z.id == "nexus-of-nightmare").unwrap();
        assert!(nexus.steps.iter().any(|s| s.reward_category.as_deref() == Some("passive") && s.permanent == Some(true)));

        // Verify Acts 1-4 benches and permanent runeforging exist
        let all_steps: Vec<&CampaignStep> = data
            .acts
            .iter()
            .flat_map(|a| a.zones.iter().flat_map(|z| z.steps.iter()))
            .collect();
        assert!(all_steps.iter().any(|s| s.id == "a1-ce-bench" && s.reward_category.as_deref() == Some("bench")));
        assert!(all_steps.iter().any(|s| s.id == "a1-ov-1" && s.reward_category.as_deref() == Some("bench")));
        assert!(all_steps.iter().any(|s| s.id == "a3-dc-1" && s.reward_category.as_deref() == Some("bench")));
        assert!(all_steps.iter().any(|s| s.id == "a3-ib-rune" && s.reward_category.as_deref() == Some("rune") && s.permanent == Some(true)));
    }

    #[test]
    fn sticky_zone_preserves_progression_on_same_act_town_portal_and_resumes_live() {
        let db = Database::open_in_memory().expect("open db");
        let tmp = std::env::temp_dir().join(format!("ev_routes_sticky_{}", std::process::id()));
        let svc = CampaignService::new_for_test(tmp.clone()).expect("campaign service");

        // Enter Act 5 progression zone: The Cisterns
        assert!(svc
            .on_area_generated(&db, "G5_3_1", 1_760_001_000)
            .expect("cisterns"));
        let st1 = svc.get_state(&db).unwrap();
        assert_eq!(st1.selected_zone_id, "the-cisterns");
        assert_eq!(st1.sticky_zone_id.as_deref(), Some("the-cisterns"));
        assert_eq!(st1.in_town_zone_id, None);

        // Portal back to Act 5 town hub (The Hideaway) -> stays locked on The Cisterns + shows In Town pill!
        assert!(svc
            .on_area_generated(&db, "G5_town", 1_760_001_050)
            .expect("hideaway"));
        let st2 = svc.get_state(&db).unwrap();
        assert_eq!(st2.selected_zone_id, "the-cisterns");
        assert_eq!(st2.sticky_zone_id.as_deref(), Some("the-cisterns"));
        assert_eq!(st2.live_zone_id.as_deref(), Some("the-hideaway"));
        assert_eq!(st2.in_town_zone_id.as_deref(), Some("the-hideaway"));
        assert_eq!(st2.in_town_zone_name.as_deref(), Some("The Hideaway"));

        // Manual step forward to preview Plaza of Patrons preserves sticky zone
        let st3 = svc
            .select_zone(&db, None, Some("plaza-of-patrons"))
            .expect("manual preview");
        assert_eq!(st3.selected_zone_id, "plaza-of-patrons");
        assert_eq!(st3.sticky_zone_id.as_deref(), Some("the-cisterns"));

        // Entering the next progression zone (Plaza of Patrons) updates sticky & clears In Town + completes nav step!
        assert!(svc
            .on_area_generated(&db, "G5_5", 1_760_001_120)
            .expect("plaza"));
        let st4 = svc.get_state(&db).unwrap();
        assert_eq!(st4.selected_zone_id, "plaza-of-patrons");
        assert_eq!(st4.sticky_zone_id.as_deref(), Some("plaza-of-patrons"));
        assert_eq!(st4.in_town_zone_id, None);
        assert_eq!(st4.completed_step_ids.get("a5-ci-3"), Some(&true));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn auto_advance_matches_zones_aliases_and_checks_navigation_step_only() {
        let db = Database::open_in_memory().expect("open db");
        let tmp = std::env::temp_dir().join(format!("ev_routes_test_{}", std::process::id()));
        let svc = CampaignService::new_for_test(tmp.clone()).expect("campaign service");

        // Start in The Grelwood
        let initial = svc
            .select_zone(&db, Some("act-1"), Some("the-grelwood"))
            .expect("select grelwood");
        assert_eq!(initial.selected_zone_id, "the-grelwood");

        // Entering The Red Vale auto-advances and marks `a1-gw-4` ("Go to The Red Vale") done,
        // while keeping optional boss steps untouched!
        assert!(svc
            .on_zone_entered(&db, "The Red Vale", 1_760_000_100)
            .expect("advance"));
        let advanced = svc.get_state(&db).expect("state after red vale");
        assert_eq!(advanced.selected_act_id, "act-1");
        assert_eq!(advanced.selected_zone_id, "the-red-vale");
        assert_eq!(advanced.completed_step_ids.get("a1-gw-4"), Some(&true));
        assert_eq!(advanced.completed_step_ids.get("a1-gw-2"), None);

        // Alias match: entering "Halls of the Dead" jumps straight to Act 4 -> Eye of Hinekora
        assert!(svc
            .on_zone_entered(&db, "Halls of the Dead", 1_760_000_200)
            .expect("advance act4"));
        let act4 = svc.get_state(&db).expect("state after act4");
        assert_eq!(act4.selected_act_id, "act-4");
        assert_eq!(act4.selected_zone_id, "eye-of-hinekora");

        // Invalid custom route must be rejected cleanly
        assert!(validate_campaign_route_json(r#"{"version":"1","game":"PoE2","presetName":"Bad","acts":[]}"#).is_err());

        // Area code matching (including legacy Cruel prefix) + punctuation-insensitive zone name
        assert!(svc
            .on_area_generated(&db, "G1_2", 1_760_000_250)
            .expect("area code match G1_2"));
        assert_eq!(svc.get_state(&db).unwrap().selected_zone_id, "clearfell");

        assert!(svc
            .on_area_generated(&db, "G5_town", 1_760_000_260)
            .expect("area code match G5_town"));
        assert_eq!(svc.get_state(&db).unwrap().selected_zone_id, "the-hideaway");

        assert!(svc
            .on_area_generated(&db, "G6_6_2", 1_760_000_265)
            .expect("area code match G6_6_2"));
        assert_eq!(
            svc.get_state(&db).unwrap().selected_zone_id,
            "nexus-of-nightmare"
        );

        assert!(svc
            .on_zone_entered(&db, "Traitors Passage", 1_760_000_270)
            .expect("punctuation-insensitive match"));
        assert_eq!(
            svc.get_state(&db).unwrap().selected_zone_id,
            "traitors-passage"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
