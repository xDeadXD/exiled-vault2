pub(crate) mod hover;
pub mod layouts;
pub mod overlay;
pub mod poe2scout;
pub mod provider;
pub mod tab_detector;
pub mod valuation;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::{debug, info, warn};

use crate::auth::AuthService;
use crate::client_log::parser::ClientLogEvent;
use crate::client_log::transitions::TransitionSource;
use crate::clipboard::parse_poe2_clipboard_item;
use crate::db::{
    normalize_preset_name, preset_allows_kind, unix_timestamp, Database, StashClipboardItemRecord,
    StashLayoutOverrideRecord, StashOverlayCalibration, StashSetupConfig, StashSnapshotItemRecord,
    StashSnapshotSummary, StashTabMicroOffset,
};
use crate::economy::{EconomyService, SNAPSHOT_TTL_SECS};
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;
use crate::stash::overlay::{
    build_unified_overlay_tabs, format_resolution_key, StashOverlayPayload,
};
use crate::stash::poe2scout::Poe2ScoutClient;
use crate::stash::provider::{
    ClipboardStashProvider, MerchantTradeTabProvider, PublicTradeTabProvider, RawStashItem,
    StashProvider, StashSyncContext, StashSyncProgress,
};
use crate::stash::valuation::{
    find_missing_or_stale_categories_for_tab, StashPriceIndex, VALUATION_EXCHANGE_CATEGORIES,
};
use crate::state::{emit_to_main_and_hud, OverlayRuntimeState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashCategoryBreakdown {
    pub category: String,
    pub total_value_exalt: f64,
    pub total_value_divine: f64,
    pub item_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashAvailableTabMeta {
    pub tab_name: String,
    pub stash_kind: String, // "player" | "merchant"
    pub specialty_tab_key: String,
    pub included: bool,
    pub item_count: usize,
    pub total_value_exalt: f64,
    pub total_value_divine: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashSnapshotDetail {
    pub summary: StashSnapshotSummary,
    pub items: Vec<StashSnapshotItemRecord>,
    pub category_breakdown: Vec<StashCategoryBreakdown>,
    pub tabs: Vec<String>,
    pub available_tabs: Vec<StashAvailableTabMeta>,
    pub has_merchant_items: bool,
    pub has_player_items: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashSessionDelta {
    pub league: String,
    pub baseline_snapshot_id: Option<i64>,
    pub baseline_captured_at: Option<i64>,
    pub baseline_value_exalt: f64,
    pub latest_snapshot_id: Option<i64>,
    pub latest_captured_at: Option<i64>,
    pub latest_value_exalt: f64,
    pub latest_value_divine: f64,
    pub delta_exalt: f64,
    pub delta_divine: f64,
    pub elapsed_secs: i64,
    pub exalt_per_hour: f64,
    pub divine_per_hour: f64,
}

/// Per-`(league, category)` anti-spam cooldown (seconds) for automatic background overlay economy
/// warming so transient network errors never trigger retry loops.
const OVERLAY_WARM_RETRY_COOLDOWN_SECS: i64 = 60;

/// Heavy inputs shared across tab switches. Selection, calibration, layout
/// overrides and visibility are always read fresh for the outgoing payload.
struct OverlayData {
    setup: StashSetupConfig,
    revision: (u64, Option<i64>),
    prices: StashPriceIndex,
    economy_updated_at: Option<i64>,
    items: Vec<StashSnapshotItemRecord>,
    snapshot_captured_at: Option<i64>,
}

pub struct StashService {
    scout_client: Poe2ScoutClient,
    overlay_warm_attempts: Mutex<HashMap<(String, String), i64>>,
    overlay_data: Mutex<Option<Arc<OverlayData>>>,
    pub(crate) hover: Mutex<hover::StashHover>,
}

impl StashService {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            scout_client: Poe2ScoutClient::new()?,
            overlay_warm_attempts: Mutex::new(HashMap::new()),
            overlay_data: Mutex::new(None),
            hover: Mutex::default(),
        })
    }

    /// Runs a live Stash Snapshot sync honoring the active Preset & per-tab configuration:
    /// - `Player Stash` (Default): runs ONLY Pass 1 (enabled `waystone-1`..`waystone-10` public tabs
    ///   + local Clipboard items) — zero Merchant queries!
    /// - `Player + Merchant Stash`: runs Pass 1 (`player`) + Pass 2 (`merchant` `status: "securable"`).
    /// - `Merchant Stash Only`: runs ONLY Pass 2 (`merchant` `status: "securable"`).
    ///
    /// Emits `"stash-sync-progress"` live progress notifications during rate-limited multi-tab scans.
    #[allow(clippy::too_many_arguments)]
    pub async fn sync_snapshot(
        &self,
        app: &AppHandle,
        db: &Database,
        auth: &AuthService,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        economy: &EconomyService,
        league: &str,
        mark_as_baseline: bool,
    ) -> AppResult<StashSnapshotDetail> {
        let setup = db.get_stash_setup_config(league)?;
        let preset = normalize_preset_name(&setup.preset_name);
        let wants_player = preset != "Merchant Stash Only";
        let wants_merchant = preset != "Player Stash";

        let session_opt = auth.load_decrypted_session(db).ok();
        let (account_name, cookie_header) = match &session_opt {
            Some((acct, secrets)) => (acct.clone(), Some(secrets.to_cookie_header())),
            None => (String::new(), None),
        };

        let progress_emitter = |prog: StashSyncProgress| {
            let _ = app.emit("stash-sync-progress", &prog);
        };

        let ctx = StashSyncContext {
            db,
            ggg_client,
            limiter,
            league,
            account_name: &account_name,
            cookie_header: cookie_header.as_deref(),
            setup: &setup,
            on_progress: Some(&progress_emitter),
        };

        let mut combined_raw: Vec<RawStashItem> = Vec::new();
        let mut seen_fp: HashSet<String> = HashSet::new();
        let mut provider_labels: Vec<String> = Vec::new();
        let mut fetched_count = 0usize;
        let mut total_matches = 0usize;
        let mut warning: Option<String> = None;

        // Pass 1: Player Stash Public Specialty Tabs (per-tab sentinel queries)
        if wants_player && session_opt.is_some() && setup.tracking_mode != "unit_prices_only" {
            let pub_provider = PublicTradeTabProvider;
            tracing::debug!("Executing stash provider '{}'", pub_provider.id());
            match pub_provider.fetch_items(&ctx).await {
                Ok(outcome) => {
                    fetched_count += outcome.fetched_count;
                    total_matches += outcome.total_matches;
                    provider_labels.push(outcome.provider_label);
                    for item in outcome.items {
                        if seen_fp.insert(item.item_fingerprint.clone()) {
                            combined_raw.push(item);
                        }
                    }
                }
                Err(err) => {
                    let clip_count = db.list_stash_clipboard_items(league)?.len();
                    if clip_count == 0 && !wants_merchant {
                        return Err(err);
                    }
                    warn!("Public Player Stash sync failed: {err}");
                    warning = Some(format!(
                        "Player Stash tab sync warning ({err}); continuing with available items."
                    ));
                }
            }
        }

        // Pass 1C: Local Clipboard Scan items (always merged in Player presets)
        if wants_player {
            let clip_provider = ClipboardStashProvider;
            let clip_outcome = clip_provider.fetch_items(&ctx).await?;
            if !clip_outcome.items.is_empty() {
                fetched_count += clip_outcome.fetched_count;
                total_matches += clip_outcome.total_matches;
                provider_labels.push(clip_outcome.provider_label);
                for item in clip_outcome.items {
                    if seen_fp.insert(item.item_fingerprint.clone()) {
                        combined_raw.push(item);
                    }
                }
            }
        }

        // Pass 2: Merchant Tabs (`status: "securable"`) — ONLY when preset includes Merchant Tabs!
        if wants_merchant {
            if session_opt.is_some() {
                let merch_provider = MerchantTradeTabProvider;
                tracing::debug!("Executing stash provider '{}'", merch_provider.id());
                match merch_provider.fetch_items(&ctx).await {
                    Ok(outcome) => {
                        fetched_count += outcome.fetched_count;
                        total_matches += outcome.total_matches;
                        provider_labels.push(outcome.provider_label);
                        for item in outcome.items {
                            if seen_fp.insert(item.item_fingerprint.clone()) {
                                combined_raw.push(item);
                            }
                        }
                    }
                    Err(err) => {
                        if combined_raw.is_empty() {
                            return Err(err);
                        }
                        warn!("Merchant tab sync failed, keeping Player Stash items: {err}");
                        warning = Some(format!(
                            "Merchant tab sync warning ({err}); showing Player Stash items."
                        ));
                    }
                }
            } else if !wants_player {
                return Err(AppError::Unauthorized(
                    "Connect your GGG account in Settings to sync Merchant Tabs.".to_string(),
                ));
            }
        }

        if wants_player
            && !wants_merchant
            && setup.tracking_mode == "unit_prices_only"
            && combined_raw.is_empty()
        {
            return Err(AppError::InvalidInput(
                "Unit-Price-Only mode is active (no public tabs queried). Use View In-Game for live specialty slot prices, scan private items via Ctrl+Shift+C, or enable Public Quantity Tracking in Setup."
                    .to_string(),
            ));
        }

        if session_opt.is_none() && combined_raw.is_empty() {
            return Err(AppError::Unauthorized(
                "Connect your GGG account in Settings (or scan private items with Ctrl+Shift+C) to capture a Stash Snapshot."
                    .to_string(),
            ));
        }

        ctx.emit_progress(
            1,
            1,
            "Valuation",
            "valuing",
            format!("Valuing {} items via poe.ninja…", combined_raw.len()),
        );

        // 3. Build valuation index (poe.ninja live cache + optional poe2scout Unique fallback)
        let has_uniques = combined_raw
            .iter()
            .any(|i| i.rarity.eq_ignore_ascii_case("Unique"));
        let scout_uniques = if setup.use_poe2scout_uniques && has_uniques {
            match self.scout_client.get_unique_prices(db, league, false).await {
                Ok(list) => list,
                Err(err) => {
                    warn!("poe2scout unique lookup unavailable: {err}");
                    if warning.is_none() {
                        warning = Some(format!(
                            "poe2scout unique pricing temporarily unavailable ({err}); uniques valued at 0 Ex."
                        ));
                    }
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };

        let price_index =
            StashPriceIndex::build_from_services(db, economy, league, &scout_uniques).await;

        if !price_index.has_live_rates() {
            return Err(AppError::Network("Exchange prices are unavailable. Try again later.".into()));
        }
        let mut priced_items: Vec<StashSnapshotItemRecord> = combined_raw
            .iter()
            .map(|r| price_index.value_item(r, setup.use_listed_price_fallback))
            .collect();

        priced_items.sort_by(|a, b| {
            b.total_value_exalt
                .partial_cmp(&a.total_value_exalt)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let total_value_exalt: f64 = priced_items.iter().map(|i| i.total_value_exalt).sum();
        let total_value_divine: f64 = priced_items.iter().map(|i| i.total_value_divine).sum();
        let distinct_tabs: HashSet<&str> =
            priced_items.iter().map(|i| i.tab_name.as_str()).collect();

        if total_matches > fetched_count && warning.is_none() {
            warning = Some(format!(
                "Showing {fetched_count} of {total_matches} indexed items (GGG caps per-query results at 100)."
            ));
        }

        let summary_draft = StashSnapshotSummary {
            id: 0,
            account_name: if account_name.is_empty() {
                "local".to_string()
            } else {
                account_name.clone()
            },
            league: league.to_string(),
            preset_name: preset.to_string(),
            captured_at: unix_timestamp(),
            total_value_exalt,
            total_value_divine,
            divine_to_exalt: price_index.divine_to_exalt,
            item_count: priced_items.len() as i64,
            tab_count: distinct_tabs.len() as i64,
            fetched_count: fetched_count as i64,
            total_matches: total_matches as i64,
            provider_summary: if provider_labels.is_empty() {
                preset.to_string()
            } else {
                provider_labels.join(" + ")
            },
            is_session_baseline: mark_as_baseline,
        };

        let saved_summary = db.insert_stash_snapshot(&summary_draft, &priced_items)?;
        let saved_items = db.get_stash_snapshot_items(saved_summary.id)?;
        let detail = build_filtered_snapshot_detail(saved_summary, saved_items, &setup, warning);

        ctx.emit_progress(1, 1, "Complete", "done", "Snapshot complete".to_string());
        let _ = app.emit("stash-snapshot-updated", &detail);
        let _ = self.emit_overlay_payload(app, db, league);
        if let Some(mapping) = app.try_state::<crate::mapping::MappingService>() {
            mapping.on_stash_snapshot_captured(app, db, league, detail.summary.id);
        }
        Ok(detail)
    }

    /// Returns a snapshot filtered instantaneously by the active Preset + per-tab checkboxes
    /// persisted in `stash_setup_config` (ZERO GGG requests!).
    pub fn get_snapshot_detail(
        &self,
        db: &Database,
        snapshot_id: i64,
    ) -> AppResult<StashSnapshotDetail> {
        let summary = db.get_stash_snapshot_by_id(snapshot_id)?.ok_or_else(|| {
            AppError::InvalidInput(format!("Stash snapshot #{snapshot_id} not found"))
        })?;
        let setup = db.get_stash_setup_config(&summary.league)?;
        let items = db.get_stash_snapshot_items(snapshot_id)?;
        let warning = if summary.total_matches > summary.fetched_count {
            Some(format!(
                "Showing {} of {} indexed items (GGG caps per-query results at 100).",
                summary.fetched_count, summary.total_matches
            ))
        } else {
            None
        };
        Ok(build_filtered_snapshot_detail(summary, items, &setup, warning))
    }

    pub fn list_snapshots_filtered(
        &self,
        db: &Database,
        league: &str,
        limit: usize,
    ) -> AppResult<Vec<StashSnapshotSummary>> {
        let setup = db.get_stash_setup_config(league)?;
        db.list_stash_snapshots_filtered(league, &setup.preset_name, &setup.excluded_tabs, limit)
    }

    /// Recomputes Session Currency Delta (`Ex/hr`, `Div/hr`) for the active Preset & included tabs
    /// directly from SQLite without re-querying GGG!
    pub fn get_session_delta(&self, db: &Database, league: &str) -> AppResult<StashSessionDelta> {
        let setup = db.get_stash_setup_config(league)?;
        let (latest, baseline) = db.get_session_latest_and_baseline_filtered(
            league,
            &setup.preset_name,
            &setup.excluded_tabs,
        )?;

        let Some(latest) = latest else {
            return Ok(StashSessionDelta {
                league: league.to_string(),
                baseline_snapshot_id: None,
                baseline_captured_at: None,
                baseline_value_exalt: 0.0,
                latest_snapshot_id: None,
                latest_captured_at: None,
                latest_value_exalt: 0.0,
                latest_value_divine: 0.0,
                delta_exalt: 0.0,
                delta_divine: 0.0,
                elapsed_secs: 0,
                exalt_per_hour: 0.0,
                divine_per_hour: 0.0,
            });
        };

        let base = baseline.as_ref().unwrap_or(&latest);
        let delta_exalt = latest.total_value_exalt - base.total_value_exalt;
        let d2e = latest.divine_to_exalt;
        if !d2e.is_finite() || d2e <= 0.0 {
            return Err(AppError::InvalidInput("Exchange prices are unavailable. Refresh your stash.".into()));
        }
        let delta_divine = delta_exalt / d2e;
        let elapsed_secs = latest.captured_at.saturating_sub(base.captured_at);

        let (exalt_per_hour, divine_per_hour) = if elapsed_secs >= 60 {
            let hours = elapsed_secs as f64 / 3600.0;
            (delta_exalt / hours, delta_divine / hours)
        } else {
            (0.0, 0.0)
        };

        Ok(StashSessionDelta {
            league: league.to_string(),
            baseline_snapshot_id: Some(base.id),
            baseline_captured_at: Some(base.captured_at),
            baseline_value_exalt: base.total_value_exalt,
            latest_snapshot_id: Some(latest.id),
            latest_captured_at: Some(latest.captured_at),
            latest_value_exalt: latest.total_value_exalt,
            latest_value_divine: latest.total_value_divine,
            delta_exalt,
            delta_divine,
            elapsed_secs,
            exalt_per_hour,
            divine_per_hour,
        })
    }

    /// Scans raw PoE 2 clipboard text (`Ctrl+Shift+C`), stores it in `stash_clipboard_items`,
    /// and returns the persisted item record.
    pub fn scan_clipboard_text(
        &self,
        db: &Database,
        league: &str,
        tab_name: Option<&str>,
        raw_text: &str,
    ) -> AppResult<StashClipboardItemRecord> {
        let parsed = parse_poe2_clipboard_item(raw_text)?;
        let item_json = serde_json::to_string(&parsed)?;
        let tab = tab_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Clipboard Scan")
            .to_string();

        db.insert_stash_clipboard_item(&StashClipboardItemRecord {
            id: 0,
            league: league.to_string(),
            tab_name: tab,
            name: parsed.name,
            base_type: parsed.base_type,
            rarity: parsed.rarity,
            category: parsed.category,
            stack_size: parsed.stack_size.max(1),
            icon_url: String::new(),
            item_json,
            captured_at: unix_timestamp(),
        })
    }

    fn overlay_data(&self, db: &Database, league: &str) -> AppResult<Arc<OverlayData>> {
        let mut cached = self
            .overlay_data
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let revision = db.stash_overlay_revision(league, unix_timestamp())?;
        if let Some(data) = cached
            .as_ref()
            .filter(|d| d.setup.league == league && d.revision == revision)
        {
            return Ok(Arc::clone(data));
        }
        let setup = db.get_stash_setup_config(league)?;
        let (prices, economy_updated_at) = StashPriceIndex::build_from_cached_db(db, league);
        let snaps = db.list_stash_snapshots(league, 1)?;
        let (items, snapshot_captured_at) = if let Some(latest) = snaps.first() {
            let excluded_lower: HashSet<String> = setup
                .excluded_tabs
                .iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .collect();
            let mut items = db.get_stash_snapshot_items(latest.id)?;
            items.retain(|it| {
                preset_allows_kind(&setup.preset_name, &it.stash_kind)
                    && !excluded_lower.contains(&it.tab_name.trim().to_ascii_lowercase())
            });
            (items, Some(latest.captured_at))
        } else {
            (Vec::new(), None)
        };
        let data = Arc::new(OverlayData {
            setup,
            revision,
            prices,
            economy_updated_at,
            items,
            snapshot_captured_at,
        });
        *cached = Some(Arc::clone(&data));
        Ok(data)
    }

    pub fn build_overlay_payload(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
    ) -> AppResult<StashOverlayPayload> {
        // Read selection after any slow price refresh so a late refresh can't
        // resurrect the tab that was active when it began.
        let data = self.overlay_data(db, league)?;
        let overlay_state = app.state::<OverlayRuntimeState>();
        let (
            visible,
            calibration_mode,
            active_tab_opt,
            active_sub_opt,
            auto_detect_raw,
            manual_until,
            game_window,
        ) = {
            let v = *overlay_state
                .stash_overlay_visible
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let c = *overlay_state
                .stash_calibration_mode
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let t = overlay_state
                .active_stash_overlay_tab
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?
                .clone();
            let st = overlay_state
                .active_stash_overlay_sub_tab
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?
                .clone();
            let ad = overlay_state
                .auto_detect_status
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?
                .clone();
            let m_until = *overlay_state
                .manual_override_until
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?;
            let gw = overlay_state
                .game_window
                .lock()
                .map_err(|e| AppError::StateLock(e.to_string()))?
                .clone();
            (v, c, t, st, ad, m_until, gw)
        };

        let resolution_key = resolve_current_resolution_key(app, &game_window);
        let calibration = db.get_stash_overlay_calibration(&resolution_key)?;
        let setup = &data.setup;
        let overrides = db.list_stash_layout_overrides(None).unwrap_or_default();

        let tabs = build_unified_overlay_tabs(
            &data.prices,
            &data.items,
            setup,
            &overrides,
            calibration.default_grid_size,
            active_sub_opt.as_deref(),
        );

        // Match `active_tab_opt` by either `tab_key` ("abyss") or `tab_name` ("Abyss")
        let matched_tab = active_tab_opt.as_deref().and_then(|req| {
            tabs.iter()
                .find(|t| t.tab_key.eq_ignore_ascii_case(req) || t.tab_name.eq_ignore_ascii_case(req))
        });
        let chosen = matched_tab.or_else(|| tabs.first());
        let active_tab = chosen.map(|t| t.tab_key.clone());
        let active_sub_tab = chosen.map(|t| t.active_sub_tab.clone());

        let mut auto_detect = auto_detect_raw;
        auto_detect.enabled = setup.stash_auto_detect;
        let is_calibrated = calibration.updated_at > 0;
        auto_detect.is_calibrated = is_calibrated;
        if auto_detect.frame_classification.is_empty() {
            auto_detect.frame_classification = "non_stash".to_string();
        }
        let now = unix_timestamp();
        auto_detect.manual_override_remaining_secs = (manual_until - now).max(0) as u32;
        if let Ok(fps) = db.list_stash_tab_fingerprints(&resolution_key) {
            let mut custom_tabs: Vec<String> = fps.into_iter().map(|r| r.tab_key).collect();
            custom_tabs.sort();
            auto_detect.custom_fingerprint_tabs = custom_tabs;
        }
        auto_detect.negative_sample_count = db
            .list_stash_negative_fingerprints(Some(&resolution_key))
            .map(|v| v.len())
            .unwrap_or(0);

        let tab_micro_offsets: HashMap<String, StashTabMicroOffset> = db
            .list_stash_tab_micro_offsets(&resolution_key)
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.tab_key.clone(), m))
            .collect();

        Ok(StashOverlayPayload {
            visible,
            calibration_mode,
            resolution_key,
            calibration,
            is_calibrated,
            tab_micro_offsets,
            active_tab,
            active_sub_tab,
            currency_mode: setup.overlay_currency_mode.clone(),
            price_basis: setup.overlay_price_basis.clone(),
            divine_to_exalt: if data.prices.has_live_rates() {
                data.prices.divine_to_exalt
            } else {
                0.0
            },
            economy_updated_at: data.economy_updated_at,
            auto_detect,
            tabs,
            snapshot_captured_at: data.snapshot_captured_at,
        })
    }

    /// Checks whether any `poe.ninja` exchange categories required for `tab_key` are missing or
    /// expired in SQLite `economy_snapshots`, and politely warms ONLY those categories in the
    /// background (reusing `EconomyService`'s 30-min SQLite TTL + singleflight lock + 60s retry
    /// cooldown) before re-emitting `"stash-overlay-updated"` immediately once fresh prices land.
    pub fn ensure_tab_economy_warm_async(
        &self,
        app: AppHandle,
        db: &Database,
        league: &str,
        tab_key: Option<&str>,
    ) {
        let trimmed_league = league.trim();
        if trimmed_league.is_empty() {
            return;
        }
        let now = unix_timestamp();
        let missing = find_missing_or_stale_categories_for_tab(
            db,
            trimmed_league,
            tab_key,
            SNAPSHOT_TTL_SECS,
            now,
        );
        if missing.is_empty() {
            return;
        }

        let mut to_fetch: Vec<&'static str> = Vec::with_capacity(missing.len());
        if let Ok(mut guard) = self.overlay_warm_attempts.lock() {
            for cat in missing {
                let key = (trimmed_league.to_string(), cat.to_string());
                let recently_tried = guard
                    .get(&key)
                    .is_some_and(|&ts| now.saturating_sub(ts) < OVERLAY_WARM_RETRY_COOLDOWN_SECS);
                if !recently_tried {
                    guard.insert(key, now);
                    to_fetch.push(cat);
                }
            }
        }
        if to_fetch.is_empty() {
            return;
        }

        let league_owned = trimmed_league.to_string();
        let tab_label = tab_key.unwrap_or("all").to_string();
        tauri::async_runtime::spawn(async move {
            let (Some(db), Some(economy), Some(stash)) = (
                app.try_state::<Database>(),
                app.try_state::<EconomyService>(),
                app.try_state::<StashService>(),
            ) else {
                return;
            };
            debug!(
                "Auto-warming missing/stale overlay economy categories for tab '{}': {:?}",
                tab_label, to_fetch
            );
            let mut hydrated_any = false;
            for cat in to_fetch {
                if let Ok(resp) = economy.get_category(&db, &league_owned, cat, false).await {
                    if !resp.from_cache && !resp.is_stale && !resp.items.is_empty() {
                        hydrated_any = true;
                    }
                }
            }
            if hydrated_any {
                let _ = stash.emit_overlay_payload(&app, &db, &league_owned);
            }
        });
    }

    /// Politely hydrates any uncached `poe.ninja` exchange categories in the background
    /// (respecting the 30-min SQLite TTL & singleflight dedup in `EconomyService`) and
    /// re-emits `"stash-overlay-updated"` once fresh live prices are in SQLite.
    pub fn warm_overlay_economy_async(app: AppHandle, league: String) {
        tauri::async_runtime::spawn(async move {
            let (Some(db), Some(economy), Some(stash)) = (
                app.try_state::<Database>(),
                app.try_state::<EconomyService>(),
                app.try_state::<StashService>(),
            ) else {
                return;
            };
            let mut hydrated_any = false;
            for cat in VALUATION_EXCHANGE_CATEGORIES {
                if let Ok(resp) = economy.get_category(&db, &league, cat, false).await {
                    if !resp.from_cache && !resp.is_stale && !resp.items.is_empty() {
                        hydrated_any = true;
                    }
                }
            }
            if hydrated_any {
                let _ = stash.emit_overlay_payload(&app, &db, &league);
            }
        });
    }

    pub fn emit_overlay_payload(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
    ) -> AppResult<StashOverlayPayload> {
        let payload = self.build_overlay_payload(app, db, league)?;
        if let Ok(mut hover) = self.hover.lock() {
            hover.set_layout(&payload);
        }
        emit_to_main_and_hud(app, "stash-overlay-updated", &payload);
        if payload.visible || payload.calibration_mode {
            // Even the freshness check parses exchange data. Keep that work
            // off the capture thread so rapid tab changes remain responsive.
            let app = app.clone();
            let league = league.to_owned();
            let tab = payload.active_tab.clone();
            tauri::async_runtime::spawn_blocking(move || {
                if let (Some(stash), Some(db)) =
                    (app.try_state::<StashService>(), app.try_state::<Database>())
                {
                    stash.ensure_tab_economy_warm_async(app.clone(), &db, &league, tab.as_deref());
                }
            });
        }
        Ok(payload)
    }

    pub fn save_calibration(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        cal: StashOverlayCalibration,
    ) -> AppResult<StashOverlayCalibration> {
        let saved = db.save_stash_overlay_calibration(&cal)?;
        let _ = self.emit_overlay_payload(app, db, league);
        Ok(saved)
    }

    pub fn save_setup(
        &self,
        app: &AppHandle,
        db: &Database,
        config: StashSetupConfig,
    ) -> AppResult<StashSetupConfig> {
        let saved = db.save_stash_setup_config(&config)?;
        let _ = self.emit_overlay_payload(app, db, &saved.league);
        Ok(saved)
    }

    pub fn save_layout_override(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        rec: StashLayoutOverrideRecord,
    ) -> AppResult<StashOverlayPayload> {
        db.upsert_stash_layout_override(&rec)?;
        self.emit_overlay_payload(app, db, league)
    }

    pub fn reset_layout_overrides(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        tab_key: &str,
    ) -> AppResult<StashOverlayPayload> {
        db.reset_stash_layout_overrides(tab_key)?;
        self.emit_overlay_payload(app, db, league)
    }

    pub fn save_tab_micro_offset(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        offset: StashTabMicroOffset,
    ) -> AppResult<StashOverlayPayload> {
        db.upsert_stash_tab_micro_offset(&offset)?;
        self.emit_overlay_payload(app, db, league)
    }

    pub fn reset_tab_micro_offset(
        &self,
        app: &AppHandle,
        db: &Database,
        league: &str,
        resolution_key: &str,
        tab_key: &str,
    ) -> AppResult<StashOverlayPayload> {
        db.delete_stash_tab_micro_offset(resolution_key, tab_key)?;
        self.emit_overlay_payload(app, db, league)
    }
}

fn build_filtered_snapshot_detail(
    mut summary: StashSnapshotSummary,
    all_items: Vec<StashSnapshotItemRecord>,
    setup: &StashSetupConfig,
    warning: Option<String>,
) -> StashSnapshotDetail {
    let preset = normalize_preset_name(&setup.preset_name);
    let excluded_lower: HashSet<String> = setup
        .excluded_tabs
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let has_merchant_items = all_items
        .iter()
        .any(|i| i.stash_kind.eq_ignore_ascii_case("merchant"));
    let has_player_items = all_items
        .iter()
        .any(|i| !i.stash_kind.eq_ignore_ascii_case("merchant"));

    // 1. Build `available_tabs` across all items allowed by the active Preset (even unchecked tabs!)
    let mut tab_meta_map: BTreeMap<String, StashAvailableTabMeta> = BTreeMap::new();
    let mut filtered_items: Vec<StashSnapshotItemRecord> = Vec::new();

    for item in all_items {
        if !preset_allows_kind(preset, &item.stash_kind) {
            continue;
        }
        let is_excluded = excluded_lower.contains(&item.tab_name.trim().to_ascii_lowercase());
        let entry = tab_meta_map
            .entry(item.tab_name.clone())
            .or_insert_with(|| StashAvailableTabMeta {
                tab_name: item.tab_name.clone(),
                stash_kind: item.stash_kind.clone(),
                specialty_tab_key: item.specialty_tab_key.clone(),
                included: !is_excluded,
                item_count: 0,
                total_value_exalt: 0.0,
                total_value_divine: 0.0,
            });
        entry.item_count += 1;
        entry.total_value_exalt += item.total_value_exalt;
        entry.total_value_divine += item.total_value_divine;

        if !is_excluded {
            filtered_items.push(item);
        }
    }

    let mut cat_map: BTreeMap<String, StashCategoryBreakdown> = BTreeMap::new();
    let mut active_tab_set: BTreeMap<String, ()> = BTreeMap::new();
    let mut total_ex = 0.0;
    let mut total_div = 0.0;

    for item in &filtered_items {
        active_tab_set.insert(item.tab_name.clone(), ());
        total_ex += item.total_value_exalt;
        total_div += item.total_value_divine;
        let key = if item.category.trim().is_empty() {
            "Other".to_string()
        } else {
            item.category.clone()
        };
        let entry = cat_map.entry(key.clone()).or_insert(StashCategoryBreakdown {
            category: key,
            total_value_exalt: 0.0,
            total_value_divine: 0.0,
            item_count: 0,
        });
        entry.total_value_exalt += item.total_value_exalt;
        entry.total_value_divine += item.total_value_divine;
        entry.item_count += 1;
    }

    summary.total_value_exalt = total_ex;
    summary.total_value_divine = total_div;
    summary.item_count = filtered_items.len() as i64;
    summary.tab_count = active_tab_set.len() as i64;

    let mut category_breakdown: Vec<StashCategoryBreakdown> = cat_map.into_values().collect();
    category_breakdown.sort_by(|a, b| {
        b.total_value_exalt
            .partial_cmp(&a.total_value_exalt)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut available_tabs: Vec<StashAvailableTabMeta> = tab_meta_map.into_values().collect();
    available_tabs.sort_by(|a, b| {
        b.total_value_exalt
            .partial_cmp(&a.total_value_exalt)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    StashSnapshotDetail {
        summary,
        items: filtered_items,
        category_breakdown,
        tabs: active_tab_set.into_keys().collect(),
        available_tabs,
        has_merchant_items,
        has_player_items,
        warning,
    }
}

fn resolve_current_resolution_key(
    app: &AppHandle,
    game_window: &crate::win32::GameWindowState,
) -> String {
    let hud = app.get_webview_window("hud");
    let scale = if game_window.detected && game_window.dpi_scale_pct > 0 {
        game_window.dpi_scale()
    } else {
        hud.as_ref()
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0)
    };

    if let Some(b) = game_window.bounds {
        return format_resolution_key(b.width, b.height, scale);
    }

    if let Some(mon) = hud.as_ref().and_then(|w| {
        w.current_monitor()
            .ok()
            .flatten()
            .or_else(|| w.primary_monitor().ok().flatten())
    }) {
        let size = mon.size();
        return format_resolution_key(size.width, size.height, mon.scale_factor());
    }

    "default".to_string()
}

/// Minimum interval between zone-change triggered stash refreshes (60s anti-spam).
const ZONE_REFRESH_MIN_INTERVAL: Duration = Duration::from_secs(60);

/// Delay after entering a new zone so GGG's trade indexer flushes stash changes before polling.
const ZONE_INDEXER_SETTLE_DELAY: Duration = Duration::from_secs(6);

/// Subscribes to the unified `ClientLogService` broadcast channel and triggers debounced
/// post-zone Stash Tracker refreshes (replaces legacy `stash/zone_watcher.rs`).
pub fn spawn_stash_zone_subscriber(
    app: AppHandle,
    mut rx: broadcast::Receiver<ClientLogEvent>,
) {
    tauri::async_runtime::spawn(async move {
        let mut last_refresh_at: Option<Instant> = None;

        loop {
            let event = match rx.recv().await {
                Ok(ev) => ev,
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    debug!("Stash zone subscriber lagged by {n} events");
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            };

            let zone_name = match event {
                ClientLogEvent::ZoneTransition(tr) => {
                    if tr.is_enrichment || tr.source == TransitionSource::SceneFallback {
                        continue;
                    }
                    tr.display_label
                }
                ClientLogEvent::ZoneEntered {
                    zone_name,
                    from_scene_fallback,
                    ..
                } => {
                    if from_scene_fallback {
                        continue;
                    }
                    zone_name
                }
                _ => continue,
            };

            let league = match app.try_state::<Database>().and_then(|db| db.get_settings().ok()) {
                Some(s) => s.league,
                None => continue,
            };

            let should_trigger = {
                let Some(db) = app.try_state::<Database>() else {
                    continue;
                };
                let setup_enabled = db
                    .get_stash_setup_config(&league)
                    .map(|c| c.auto_refresh_on_zone && c.setup_completed)
                    .unwrap_or(false);
                let has_session = db.get_ggg_session().ok().flatten().is_some();
                setup_enabled && has_session
            };

            if !should_trigger {
                continue;
            }

            if let Some(prev) = last_refresh_at {
                if prev.elapsed() < ZONE_REFRESH_MIN_INTERVAL {
                    debug!("Skipping zone-triggered stash refresh (debounce active)");
                    continue;
                }
            }

            last_refresh_at = Some(Instant::now());
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                info!(
                    "Zone transition '{}' detected — waiting {}s for GGG indexer flush before Stash refresh",
                    zone_name,
                    ZONE_INDEXER_SETTLE_DELAY.as_secs()
                );
                tokio::time::sleep(ZONE_INDEXER_SETTLE_DELAY).await;
                if let (
                    Some(db),
                    Some(auth),
                    Some(ggg),
                    Some(lim),
                    Some(eco),
                    Some(stash),
                ) = (
                    app_clone.try_state::<Database>(),
                    app_clone.try_state::<AuthService>(),
                    app_clone.try_state::<GggHttpClient>(),
                    app_clone.try_state::<GggRateLimiter>(),
                    app_clone.try_state::<EconomyService>(),
                    app_clone.try_state::<StashService>(),
                ) {
                    match stash
                        .sync_snapshot(&app_clone, &db, &auth, &ggg, &lim, &eco, &league, false)
                        .await
                    {
                        Ok(detail) => {
                            info!(
                                "Zone-triggered stash snapshot captured ({:.1} Ex / {:.2} Div)",
                                detail.summary.total_value_exalt,
                                detail.summary.total_value_divine
                            );
                        }
                        Err(err) => {
                            warn!("Zone-triggered stash sync skipped: {err}");
                        }
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_reuses_data_until_a_write_price_expiry_or_league_change() {
        let db = Database::open_in_memory().unwrap();
        let stash = StashService::new().unwrap();
        let one = stash.overlay_data(&db, "Standard").unwrap();
        assert!(Arc::ptr_eq(
            &one,
            &stash.overlay_data(&db, "Standard").unwrap()
        ));
        let mut setup = one.setup.clone();
        setup.overlay_price_basis = "stack".into();
        db.save_stash_setup_config(&setup).unwrap();
        let two = stash.overlay_data(&db, "Standard").unwrap();
        assert!(!Arc::ptr_eq(&one, &two));
        assert_eq!(two.setup.overlay_price_basis, "stack");
        let other = stash.overlay_data(&db, "Hardcore").unwrap();
        assert_eq!(other.setup.league, "Hardcore");

        let now = unix_timestamp();
        let snap = crate::db::CachedEconomySnapshot {
            league: "Hardcore".into(),
            category: "exchange:Currency".into(),
            fetched_at: now,
            primary_currency: "divine".into(),
            secondary_currency: "chaos".into(),
            divine_to_exalt: None,
            divine_to_chaos: None,
            divine_to_annul: None,
            payload_json: "{}".into(),
        };
        db.upsert_economy_snapshot(&snap).unwrap();
        let fresh = stash.overlay_data(&db, "Hardcore").unwrap();
        assert!(!Arc::ptr_eq(&other, &fresh));
        assert_eq!(fresh.revision.1, Some(now));
        let expired = db
            .stash_overlay_revision("Hardcore", now + SNAPSHOT_TTL_SECS)
            .unwrap();
        assert_eq!(expired.0, fresh.revision.0);
        assert_eq!(expired.1, None);
    }
}
