use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::db::{unix_timestamp, Database, StashLayoutOverrideRecord, TradeStaticCacheRecord};

const RAW_LAYOUTS_JSON: &str = include_str!("../../../data/stash_tab_layouts.json");

/// Polite remote layout manifest URL so future league stash tweaks can ship without an `.exe` rebuild.
pub const REMOTE_STASH_LAYOUTS_URL: &str =
    "https://raw.githubusercontent.com/xDeadXD/exiled-vault2/main/data/stash_tab_layouts.json";
/// SQLite `trade_static_cache` key (keeps schema cleanly at v11 with zero migration risk).
pub const REMOTE_STASH_LAYOUTS_CACHE_KEY: &str = "remote_stash_tab_layouts";
/// 24-hour refresh TTL for remote stash tab layouts.
pub const REMOTE_STASH_LAYOUTS_TTL_SECS: i64 = 24 * 60 * 60;
/// Hard response size cap (2 MB) to protect memory against malformed remote payloads.
const REMOTE_STASH_LAYOUTS_MAX_BYTES: usize = 2 * 1024 * 1024;
const REMOTE_LAYOUTS_USER_AGENT: &str = concat!(
    "ExileVaultII/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/xDeadXD/exiled-vault2; stash-layouts-sync)"
);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialtySlotDef {
    pub slot_id: String,
    pub item_name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub nx: f64,
    pub ny: f64,
    pub nw: f64,
    pub nh: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialtySubTabLayout {
    pub sub_tab_key: String,
    pub label: String,
    #[serde(default)]
    pub dev_ref_file: String,
    #[serde(default)]
    pub suppress_overlay: bool,
    #[serde(default)]
    pub fingerprint_patches: Vec<BackgroundPatchSig>,
    #[serde(default)]
    pub slots: Vec<SpecialtySlotDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundPatchSig {
    pub nx: f64,
    pub ny: f64,
    pub nw: f64,
    pub nh: f64,
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub luma: f64,
    pub std: f64,
    pub grad: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubTabButtonRect {
    pub sub_tab_key: String,
    pub label: String,
    pub nx: f64,
    pub ny: f64,
    pub nw: f64,
    pub nh: f64,
    #[serde(default)]
    pub suppress_overlay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalFrameDef {
    pub reference_width: u32,
    pub reference_height: u32,
    pub pane_x: u32,
    pub pane_y: u32,
    pub pane_width: u32,
    pub pane_height: u32,
    pub norm_x_by_h: f64,
    pub norm_y_by_h: f64,
    pub norm_w_by_h: f64,
    pub norm_h_by_h: f64,
    pub aspect_ratio: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NegativeFingerprintDef {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub ref_file: String,
    #[serde(default)]
    pub patches: Vec<BackgroundPatchSig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialtyTabLayout {
    pub tab_key: String,
    pub display_name: String,
    pub default_sentinel_tag: String,
    pub icon_url: String,
    pub layout_kind: String, // "specialty" | "grid"
    pub aspect_ratio: f64,
    pub measured_from_screenshot: bool,
    #[serde(default)]
    pub dev_ref_file: String,
    #[serde(default)]
    pub fingerprint_patches: Vec<BackgroundPatchSig>,
    #[serde(default)]
    pub sub_tab_buttons: Vec<SubTabButtonRect>,
    #[serde(default)]
    pub sub_tabs: Vec<SpecialtySubTabLayout>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashTabLayoutRegistry {
    pub version: String,
    #[serde(default)]
    pub canonical_frame: Option<CanonicalFrameDef>,
    #[serde(default)]
    pub negative_fingerprints: Vec<NegativeFingerprintDef>,
    pub tabs: Vec<SpecialtyTabLayout>,
}

static BUNDLED_REGISTRY: OnceLock<Arc<StashTabLayoutRegistry>> = OnceLock::new();
static ACTIVE_REGISTRY: OnceLock<RwLock<Arc<StashTabLayoutRegistry>>> = OnceLock::new();

pub fn get_bundled_layout_registry() -> Arc<StashTabLayoutRegistry> {
    Arc::clone(BUNDLED_REGISTRY.get_or_init(|| {
        Arc::new(
            serde_json::from_str::<StashTabLayoutRegistry>(RAW_LAYOUTS_JSON)
                .expect("embedded data/stash_tab_layouts.json must be valid JSON"),
        )
    }))
}

fn active_registry_lock() -> &'static RwLock<Arc<StashTabLayoutRegistry>> {
    ACTIVE_REGISTRY.get_or_init(|| RwLock::new(get_bundled_layout_registry()))
}

pub fn get_layout_registry() -> Arc<StashTabLayoutRegistry> {
    match active_registry_lock().read() {
        Ok(guard) => Arc::clone(&guard),
        Err(poisoned) => Arc::clone(&poisoned.into_inner()),
    }
}

/// Parses a `major.minor` or `major.minor.patch` version string into a comparable tuple.
pub fn parse_semver_tuple(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    if trimmed.is_empty() {
        return None;
    }
    let core = trimmed.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse::<u32>().ok()?;
    let minor = parts.get(1).copied().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.get(2).copied().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

/// Strict version monotonicity check: returns `true` ONLY when `candidate > baseline`.
/// Prevents older GitHub `main` files or stale SQLite caches from ever downgrading a newer bundled layout.
pub fn is_strictly_newer_layout_version(candidate: &str, baseline: &str) -> bool {
    match (parse_semver_tuple(candidate), parse_semver_tuple(baseline)) {
        (Some(cand), Some(base)) => cand > base,
        _ => false,
    }
}

/// Strict schema validator applied to every cached/remote `stash_tab_layouts.json` before persisting
/// or hot-swapping into memory.
pub fn validate_layout_registry(reg: &StashTabLayoutRegistry) -> Result<(), String> {
    if parse_semver_tuple(&reg.version).is_none() {
        return Err(format!("invalid layout semver '{}'", reg.version));
    }
    let frame = reg
        .canonical_frame
        .as_ref()
        .ok_or_else(|| "missing canonicalFrame".to_string())?;
    if frame.reference_width == 0
        || frame.reference_height == 0
        || frame.pane_width == 0
        || frame.pane_height == 0
        || (frame.aspect_ratio - 1.0).abs() > 0.05
    {
        return Err("invalid canonicalFrame geometry".to_string());
    }
    if reg.tabs.is_empty() {
        return Err("tabs list must not be empty".to_string());
    }

    let required_core = ["currency", "socketables", "expedition"];
    for req in required_core {
        if !reg
            .tabs
            .iter()
            .any(|t| t.tab_key.eq_ignore_ascii_case(req))
        {
            return Err(format!("missing required specialty tab '{req}'"));
        }
    }

    for tab in &reg.tabs {
        if tab.tab_key.trim().is_empty() || tab.display_name.trim().is_empty() {
            return Err("tab_key and display_name must be non-empty".to_string());
        }
        if !tab.aspect_ratio.is_finite() || tab.aspect_ratio <= 0.1 {
            return Err(format!("invalid aspectRatio on tab '{}'", tab.tab_key));
        }

        for sub in &tab.sub_tabs {
            let mut seen_ids = HashSet::new();
            for slot in &sub.slots {
                if slot.slot_id.is_empty()
                    || !slot
                        .slot_id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                {
                    return Err(format!(
                        "invalid slotId '{}' in {}:{}",
                        slot.slot_id, tab.tab_key, sub.sub_tab_key
                    ));
                }
                if !seen_ids.insert(slot.slot_id.as_str()) {
                    return Err(format!(
                        "duplicate slotId '{}' in {}:{}",
                        slot.slot_id, tab.tab_key, sub.sub_tab_key
                    ));
                }
                if !(slot.nx.is_finite()
                    && slot.ny.is_finite()
                    && slot.nw.is_finite()
                    && slot.nh.is_finite()
                    && slot.nx >= 0.0
                    && slot.ny >= 0.0
                    && slot.nw > 0.0
                    && slot.nh > 0.0
                    && slot.nx + slot.nw <= 1.005
                    && slot.ny + slot.nh <= 1.005)
                {
                    return Err(format!(
                        "slot '{}' out of [0..1] pane bounds in {}:{}",
                        slot.slot_id, tab.tab_key, sub.sub_tab_key
                    ));
                }
            }

            for patch in &sub.fingerprint_patches {
                if !(patch.nx.is_finite()
                    && patch.ny.is_finite()
                    && patch.nw.is_finite()
                    && patch.nh.is_finite()
                    && patch.nx >= 0.0
                    && patch.ny >= 0.0
                    && patch.nw > 0.0
                    && patch.nh > 0.0
                    && patch.nx + patch.nw <= 1.005
                    && patch.ny + patch.nh <= 1.005)
                {
                    return Err(format!(
                        "sub-tab patch out of bounds in {}:{}",
                        tab.tab_key, sub.sub_tab_key
                    ));
                }
                for slot in &sub.slots {
                    let overlap = patch.nx < (slot.nx + slot.nw)
                        && (patch.nx + patch.nw) > slot.nx
                        && patch.ny < (slot.ny + slot.nh)
                        && (patch.ny + patch.nh) > slot.ny;
                    if overlap {
                        return Err(format!(
                            "sub-tab patch overlaps slot '{}' in {}:{}",
                            slot.slot_id, tab.tab_key, sub.sub_tab_key
                        ));
                    }
                }
            }
        }

        if let Some(primary) = tab.sub_tabs.first() {
            for patch in &tab.fingerprint_patches {
                for slot in &primary.slots {
                    let overlap = patch.nx < (slot.nx + slot.nw)
                        && (patch.nx + patch.nw) > slot.nx
                        && patch.ny < (slot.ny + slot.nh)
                        && (patch.ny + patch.nh) > slot.ny;
                    if overlap {
                        return Err(format!(
                            "tab patch overlaps primary slot '{}' in {}",
                            slot.slot_id, tab.tab_key
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

/// Attempts to parse, schema-validate, and strictly-monotonically apply a candidate JSON layout
/// against the bundled layout version. Returns `Ok(Some(reg))` if strictly newer than bundled,
/// `Ok(None)` if valid but `<= bundled.version` (bundled wins cleanly), or `Err(...)` if invalid.
pub fn parse_and_validate_remote_layout_json(
    raw_json: &str,
) -> Result<Option<StashTabLayoutRegistry>, String> {
    if raw_json.len() > REMOTE_STASH_LAYOUTS_MAX_BYTES {
        return Err("remote stash_tab_layouts.json exceeds 2 MB cap".to_string());
    }
    let parsed: StashTabLayoutRegistry = serde_json::from_str(raw_json)
        .map_err(|e| format!("invalid stash_tab_layouts.json syntax: {e}"))?;
    validate_layout_registry(&parsed)?;

    let bundled = get_bundled_layout_registry();
    if !is_strictly_newer_layout_version(&parsed.version, &bundled.version) {
        return Ok(None);
    }
    Ok(Some(parsed))
}

fn swap_active_registry_if_newer(candidate: StashTabLayoutRegistry) -> bool {
    let bundled = get_bundled_layout_registry();
    if !is_strictly_newer_layout_version(&candidate.version, &bundled.version) {
        return false;
    }
    let mut guard = match active_registry_lock().write() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if !is_strictly_newer_layout_version(&candidate.version, &guard.version) {
        return false;
    }
    *guard = Arc::new(candidate);
    true
}

/// Synchronously hydrates a validated, strictly-newer cached remote layout from SQLite
/// `trade_static_cache` on startup. Never downgrades bundled layouts.
pub fn load_cached_remote_layouts_from_db(db: &Database) -> bool {
    let Ok(Some(rec)) = db.get_trade_static_cache(REMOTE_STASH_LAYOUTS_CACHE_KEY) else {
        return false;
    };
    match parse_and_validate_remote_layout_json(&rec.payload_json) {
        Ok(Some(valid_newer)) => {
            let ver = valid_newer.version.clone();
            if swap_active_registry_if_newer(valid_newer) {
                info!("Loaded cached remote stash_tab_layouts.json v{ver} from SQLite");
                return true;
            }
            false
        }
        Ok(None) => false,
        Err(err) => {
            warn!("Ignoring invalid cached remote stash_tab_layouts.json: {err}");
            false
        }
    }
}

pub fn is_remote_layout_cache_fresh(db: &Database, now_ts: i64) -> bool {
    db.get_trade_static_cache(REMOTE_STASH_LAYOUTS_CACHE_KEY)
        .ok()
        .flatten()
        .is_some_and(|rec| now_ts.saturating_sub(rec.fetched_at) < REMOTE_STASH_LAYOUTS_TTL_SECS)
}

/// Politely fetches `stash_tab_layouts.json` from GitHub `main` at most once per 24h (SQLite TTL),
/// validates schema & strict semver monotonicity (`remote.version > bundled.version`), persists to
/// `trade_static_cache`, and hot-swaps the active registry. Returns `Ok(true)` if active layouts changed.
pub async fn sync_remote_layouts_if_stale(db: &Database) -> Result<bool, String> {
    let now = unix_timestamp();
    if is_remote_layout_cache_fresh(db, now) {
        return Ok(false);
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(REMOTE_LAYOUTS_USER_AGENT)
        .build()
        .map_err(|e| format!("http client build failed: {e}"))?;

    let resp = client
        .get(REMOTE_STASH_LAYOUTS_URL)
        .send()
        .await
        .map_err(|e| format!("remote layout fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("remote layout HTTP {}", resp.status()));
    }
    let body = resp
        .text()
        .await
        .map_err(|e| format!("remote layout read failed: {e}"))?;

    persist_layout_check(db, active_registry_lock(), body, now)
}

fn persist_layout_check(
    db: &Database,
    active: &RwLock<Arc<StashTabLayoutRegistry>>,
    body: String,
    now: i64,
) -> Result<bool, String> {
    let incoming = parse_and_validate_remote_layout_json(&body)?;
    // Serialize the read/compare/write so a slower download cannot replace a newer winner.
    let mut guard = active.write().unwrap_or_else(|err| err.into_inner());
    let mut winner = get_bundled_layout_registry();
    let mut payload = RAW_LAYOUTS_JSON.to_owned();
    if let Some(record) = db
        .get_trade_static_cache(REMOTE_STASH_LAYOUTS_CACHE_KEY)
        .map_err(|e| e.to_string())?
    {
        if let Ok(Some(cached)) = parse_and_validate_remote_layout_json(&record.payload_json) {
            winner = Arc::new(cached);
            payload = record.payload_json;
        }
    }
    if is_strictly_newer_layout_version(&guard.version, &winner.version) {
        winner = Arc::clone(&guard);
        payload = serde_json::to_string(&*winner).map_err(|e| e.to_string())?;
    }
    if let Some(remote) = incoming {
        if is_strictly_newer_layout_version(&remote.version, &winner.version) {
            winner = Arc::new(remote);
            payload = body;
        }
    }
    db.upsert_trade_static_cache(&TradeStaticCacheRecord {
        endpoint_key: REMOTE_STASH_LAYOUTS_CACHE_KEY.to_string(),
        league: String::new(),
        fetched_at: now,
        payload_json: payload,
    })
    .map_err(|e| e.to_string())?;
    let changed = is_strictly_newer_layout_version(&winner.version, &guard.version);
    if changed {
        *guard = winner;
    }
    Ok(changed)
}

#[cfg(test)]
pub fn find_specialty_layout(tab_key: &str) -> Option<SpecialtyTabLayout> {
    let key = tab_key.trim().to_ascii_lowercase();
    get_layout_registry()
        .tabs
        .iter()
        .find(|t| t.tab_key.eq_ignore_ascii_case(&key))
        .cloned()
}

#[derive(Debug, Clone)]
pub struct ResolvedSubTab {
    pub sub_tab_key: String,
    pub dev_ref_file: String,
    pub suppress_overlay: bool,
    pub visible_slots: Vec<SpecialtySlotDef>,
    pub hidden_slots: Vec<SpecialtySlotDef>,
}

/// Resolves a specialty tab's sub-tab slots, applying any persisted SQLite user overrides
/// cleanly on top of the embedded layout coordinates and separating user-hidden slots.
pub fn resolve_sub_tab_slots(
    tab: &SpecialtyTabLayout,
    requested_sub_tab: Option<&str>,
    overrides: &[StashLayoutOverrideRecord],
) -> ResolvedSubTab {
    let chosen = requested_sub_tab
        .and_then(|req| {
            tab.sub_tabs
                .iter()
                .find(|st| st.sub_tab_key.eq_ignore_ascii_case(req))
        })
        .or_else(|| tab.sub_tabs.first());

    let Some(sub) = chosen else {
        return ResolvedSubTab {
            sub_tab_key: "default".to_string(),
            dev_ref_file: tab.dev_ref_file.clone(),
            suppress_overlay: false,
            visible_slots: Vec::new(),
            hidden_slots: Vec::new(),
        };
    };

    let mut override_map: HashMap<&str, &StashLayoutOverrideRecord> = HashMap::new();
    for ov in overrides {
        if ov.tab_key.eq_ignore_ascii_case(&tab.tab_key)
            && ov.sub_tab.eq_ignore_ascii_case(&sub.sub_tab_key)
        {
            override_map.insert(ov.slot_id.as_str(), ov);
        }
    }

    let mut visible_slots = Vec::with_capacity(sub.slots.len());
    let mut hidden_slots = Vec::new();

    for slot in &sub.slots {
        if let Some(ov) = override_map.get(slot.slot_id.as_str()) {
            let merged = SpecialtySlotDef {
                slot_id: slot.slot_id.clone(),
                item_name: if ov.item_name.trim().is_empty() {
                    slot.item_name.clone()
                } else {
                    ov.item_name.clone()
                },
                aliases: slot.aliases.clone(),
                nx: ov.nx.clamp(0.0, 0.98),
                ny: ov.ny.clamp(0.0, 0.98),
                nw: ov.nw.clamp(0.02, 0.50),
                nh: ov.nh.clamp(0.02, 0.50),
            };
            if ov.hidden {
                hidden_slots.push(merged);
            } else {
                visible_slots.push(merged);
            }
        } else {
            visible_slots.push(slot.clone());
        }
    }

    let dev_ref_file = if !sub.dev_ref_file.trim().is_empty() {
        sub.dev_ref_file.clone()
    } else {
        tab.dev_ref_file.clone()
    };

    ResolvedSubTab {
        sub_tab_key: sub.sub_tab_key.clone(),
        dev_ref_file,
        suppress_overlay: sub.suppress_overlay,
        visible_slots,
        hidden_slots,
    }
}

/// Infers a canonical specialty tab key from a user tab name (e.g. "Abyss", "Currency", "Essences").
pub fn infer_specialty_tab_key(tab_name: &str) -> Option<&'static str> {
    let lower = tab_name.trim().to_ascii_lowercase();
    if lower.contains("waystone-10") || lower.contains("gem") || lower.contains("overflow") {
        return Some("gems_overflow");
    }
    if lower.contains("waystone-1") || lower.contains("abyss") {
        return Some("abyss");
    }
    if lower.contains("waystone-2") || lower.contains("currency") {
        return Some("currency");
    }
    if lower.contains("waystone-3")
        || lower.contains("socket")
        || lower.contains("augment")
        || lower.contains("rune")
    {
        return Some("socketables");
    }
    if lower.contains("waystone-4") || lower.contains("essence") {
        return Some("essence");
    }
    if lower.contains("waystone-5") || lower.contains("breach") {
        return Some("breach");
    }
    if lower.contains("waystone-6") || lower.contains("delirium") {
        return Some("delirium");
    }
    if lower.contains("waystone-7") || lower.contains("ritual") || lower.contains("omen") {
        return Some("ritual");
    }
    if lower.contains("waystone-8") || lower.contains("fragment") || lower.contains("tablet") {
        return Some("fragments");
    }
    if lower.contains("waystone-9") || lower.contains("expedition") {
        return Some("expedition");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn restart_keeps_newest_cached_payload_when_remote_regresses() {
        let db = Database::open_in_memory().unwrap();
        let layout = |version: &str| {
            let mut registry = (*get_bundled_layout_registry()).clone();
            registry.version = version.into();
            serde_json::to_string(&registry).unwrap()
        };
        let active = RwLock::new(get_bundled_layout_registry());
        let best = format!("{}\n", layout("3.2.2"));
        assert!(persist_layout_check(&db, &active, best.clone(), 1).unwrap());
        for (i, version) in ["3.2.1", "3.2.0", "3.1.0", "3.2.2"].iter().enumerate() {
            let restart = RwLock::new(get_bundled_layout_registry());
            let now = i as i64 + 2;
            assert!(persist_layout_check(&db, &restart, layout(version), now).unwrap());
            let rec = db
                .get_trade_static_cache(REMOTE_STASH_LAYOUTS_CACHE_KEY)
                .unwrap()
                .unwrap();
            assert_eq!(rec.fetched_at, now);
            assert_eq!(rec.payload_json, best);
            assert_eq!(restart.read().unwrap().version, "3.2.2");
        }
        let active = RwLock::new(Arc::new(
            parse_and_validate_remote_layout_json(&layout("3.3.0"))
                .unwrap()
                .unwrap(),
        ));
        assert!(!persist_layout_check(&db, &active, layout("3.2.2"), 10).unwrap());
        let rec = db
            .get_trade_static_cache(REMOTE_STASH_LAYOUTS_CACHE_KEY)
            .unwrap()
            .unwrap();
        assert_eq!(
            parse_and_validate_remote_layout_json(&rec.payload_json)
                .unwrap()
                .unwrap()
                .version,
            "3.3.0"
        );
    }

    #[test]
    fn embedded_stash_layouts_validate_canonical_v2_bounds_ascii_ids_and_non_slot_fingerprints() {
        let reg = get_layout_registry();
        assert_eq!(reg.version, "3.2.1");
        assert!(validate_layout_registry(&reg).is_ok());
        assert_eq!(reg.tabs.len(), 10, "expected 10 canonical PoE 2 specialty tabs");

        let frame = reg
            .canonical_frame
            .as_ref()
            .expect("v2.0 must define canonicalFrame");
        assert_eq!(frame.reference_width, 3840);
        assert_eq!(frame.reference_height, 2160);
        assert_eq!(frame.pane_x, 35);
        assert_eq!(frame.pane_y, 254);
        assert_eq!(frame.pane_width, 1260);
        assert_eq!(frame.pane_height, 1260);
        assert!((frame.aspect_ratio - 1.0).abs() < 1e-6);

        assert_eq!(
            reg.negative_fingerprints.len(),
            6,
            "expected 6 built-in negative fingerprints from empty-examples/"
        );
        for neg in &reg.negative_fingerprints {
            assert!(
                neg.patches.len() >= 20,
                "negative fingerprint {} should have >= 20 patches",
                neg.key
            );
            if neg.key == "gem_tab" {
                assert!(neg.patches.iter().any(|p| p.ny >= 0.98));
                assert!(neg
                    .patches
                    .iter()
                    .all(|p| p.ny + p.nh <= 0.10 || p.ny >= 0.98));
            }
        }

        let measured_keys = [
            "abyss",
            "currency",
            "socketables",
            "essence",
            "breach",
            "delirium",
            "ritual",
            "fragments",
            "expedition",
        ];

        for tab in &reg.tabs {
            assert!(!tab.tab_key.is_empty());
            assert!(!tab.display_name.is_empty());
            assert!(!tab.default_sentinel_tag.is_empty());
            assert!(
                (tab.aspect_ratio - 1.0).abs() < 1e-6,
                "tab {} must share canonical 1.0 aspect ratio",
                tab.tab_key
            );

            for sub in &tab.sub_tabs {
                let mut seen_ids = HashSet::new();
                for slot in &sub.slots {
                    assert!(
                        slot.slot_id
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                        "slot_id '{}' in {}:{} must be plain lowercase ASCII",
                        slot.slot_id,
                        tab.tab_key,
                        sub.sub_tab_key
                    );
                    assert!(
                        seen_ids.insert(slot.slot_id.as_str()),
                        "duplicate slot_id '{}' in {}:{}",
                        slot.slot_id,
                        tab.tab_key,
                        sub.sub_tab_key
                    );
                    assert!(
                        slot.nx >= 0.0 && slot.ny >= 0.0 && slot.nw > 0.0 && slot.nh > 0.0,
                        "invalid slot {} in {}",
                        slot.slot_id,
                        tab.tab_key
                    );
                    assert!(
                        slot.nx + slot.nw <= 1.005 && slot.ny + slot.nh <= 1.005,
                        "slot {} overflows unit pane in {}",
                        slot.slot_id,
                        tab.tab_key
                    );
                }
                // Check sub-tab-level fingerprint patches do not overlap any slot in that sub-tab
                for patch in &sub.fingerprint_patches {
                    for slot in &sub.slots {
                        let overlap = patch.nx < (slot.nx + slot.nw)
                            && (patch.nx + patch.nw) > slot.nx
                            && patch.ny < (slot.ny + slot.nh)
                            && (patch.ny + patch.nh) > slot.ny;
                        assert!(
                            !overlap,
                            "sub-tab patch ({},{}) overlaps slot {} in {}:{}",
                            patch.nx,
                            patch.ny,
                            slot.slot_id,
                            tab.tab_key,
                            sub.sub_tab_key
                        );
                    }
                }
            }

            if measured_keys.contains(&tab.tab_key.as_str()) {
                assert!(
                    tab.measured_from_screenshot,
                    "tab {} must be measured from screenshot in v2.0",
                    tab.tab_key
                );
                assert!(
                    tab.fingerprint_patches.len() >= 20,
                    "tab {} should have >= 20 non-slot background patches, got {}",
                    tab.tab_key,
                    tab.fingerprint_patches.len()
                );

                // Verify EVERY tab-level fingerprint patch is strictly outside every primary sub-tab slot box
                if let Some(primary) = tab.sub_tabs.first() {
                    for patch in &tab.fingerprint_patches {
                        for slot in &primary.slots {
                            let overlap = patch.nx < (slot.nx + slot.nw)
                                && (patch.nx + patch.nw) > slot.nx
                                && patch.ny < (slot.ny + slot.nh)
                                && (patch.ny + patch.nh) > slot.ny;
                            assert!(
                                !overlap,
                                "patch ({},{}) overlaps slot {} in {}",
                                patch.nx,
                                patch.ny,
                                slot.slot_id,
                                tab.tab_key
                            );
                        }
                    }
                }
            }
        }

        // Exact pixel-verified counts across all specialty tabs & sub-tabs (PoE 2 1.0)
        assert_eq!(find_specialty_layout("abyss").unwrap().sub_tabs[0].slots.len(), 21);
        assert_eq!(find_specialty_layout("currency").unwrap().sub_tabs[0].slots.len(), 37);
        assert_eq!(find_specialty_layout("essence").unwrap().sub_tabs[0].slots.len(), 82);
        assert_eq!(find_specialty_layout("delirium").unwrap().sub_tabs[0].slots.len(), 29);
        assert_eq!(find_specialty_layout("expedition").unwrap().sub_tabs[0].slots.len(), 31);

        // Expedition 1.0 holds Verisium, Crests, and Alloys cleanly
        let exp = find_specialty_layout("expedition").expect("expedition layout");
        assert!(exp.sub_tabs[0].slots.iter().any(|s| s.item_name == "Verisium"));
        assert!(exp.sub_tabs[0].slots.iter().any(|s| s.item_name == "Runic Alloy"));
        assert!(exp.sub_tabs[0]
            .slots
            .iter()
            .any(|s| s.item_name == "Medved's Crest of the Circle"));

        // Ritual: 33 measured slots
        let ritual = find_specialty_layout("ritual").expect("ritual layout");
        assert_eq!(ritual.sub_tabs[0].slots.len(), 33);
        assert_eq!(ritual.sub_tabs[0].slots[0].item_name, "An Audience with the King");
        assert_eq!(ritual.sub_tabs[0].slots[1].item_name, "Head of the King");

        // Fragments: 20 slots + 3 sub-tab buttons with Tablets/Trials suppressed
        let frag = find_specialty_layout("fragments").expect("fragments layout");
        assert_eq!(frag.sub_tabs[0].slots.len(), 20);
        assert_eq!(frag.sub_tab_buttons.len(), 3);
        assert!(!frag.sub_tab_buttons[0].suppress_overlay);
        assert!(frag.sub_tab_buttons[1].suppress_overlay);
        assert!(frag.sub_tab_buttons[2].suppress_overlay);

        // Breach: 29 slots + 2 sub-tab buttons with Wombgifts suppressed
        let breach = find_specialty_layout("breach").expect("breach layout");
        assert_eq!(breach.sub_tabs[0].slots.len(), 29);
        assert_eq!(breach.sub_tab_buttons.len(), 2);
        assert!(!breach.sub_tab_buttons[0].suppress_overlay);
        assert!(breach.sub_tab_buttons[1].suppress_overlay);

        // Socketables: all 5 real PoE 2 1.0 sub-tabs with zero placeholder counts
        let sock = find_specialty_layout("socketables").expect("socketables layout");
        assert_eq!(sock.sub_tabs.len(), 5);
        assert_eq!(sock.sub_tab_buttons.len(), 5);
        let sock_counts: Vec<usize> = sock.sub_tabs.iter().map(|st| st.slots.len()).collect();
        assert_eq!(sock_counts, vec![67, 61, 48, 32, 17]);
        for st in &sock.sub_tabs {
            assert!(
                st.fingerprint_patches.len() >= 20,
                "socketables sub-tab {} needs >= 20 patches",
                st.sub_tab_key
            );
            for patch in &st.fingerprint_patches {
                assert!(
                    st.slots.iter().all(|s| {
                        patch.nx >= s.nx + s.nw
                            || s.nx >= patch.nx + patch.nw
                            || patch.ny >= s.ny + s.nh
                            || s.ny >= patch.ny + patch.nh
                    }),
                    "socketables/{} fingerprint intersects an item slot",
                    st.sub_tab_key
                );
            }
        }

        // Verify user override merges cleanly & hidden override moves slot out of visible_slots
        let first_ritual_id = ritual.sub_tabs[0].slots[0].slot_id.clone();
        let second_ritual_id = ritual.sub_tabs[0].slots[1].slot_id.clone();
        let ov = vec![
            StashLayoutOverrideRecord {
                tab_key: "ritual".to_string(),
                sub_tab: "default".to_string(),
                slot_id: first_ritual_id,
                nx: 0.42,
                ny: 0.11,
                nw: 0.095,
                nh: 0.095,
                item_name: "An Audience with the King".to_string(),
                hidden: false,
                updated_at: 100,
            },
            StashLayoutOverrideRecord {
                tab_key: "ritual".to_string(),
                sub_tab: "default".to_string(),
                slot_id: second_ritual_id.clone(),
                nx: 0.41,
                ny: 0.04,
                nw: 0.17,
                nh: 0.09,
                item_name: "Head of the King".to_string(),
                hidden: true,
                updated_at: 100,
            },
        ];
        let resolved = resolve_sub_tab_slots(&ritual, Some("default"), &ov);
        assert!((resolved.visible_slots[0].nx - 0.42).abs() < 1e-6);
        assert!((resolved.visible_slots[0].ny - 0.11).abs() < 1e-6);
        assert_eq!(resolved.visible_slots.len(), 32);
        assert_eq!(resolved.hidden_slots.len(), 1);
        assert_eq!(resolved.hidden_slots[0].slot_id, second_ritual_id);
    }

    #[test]
    fn remote_layout_enforces_strict_semver_monotonicity_validation_and_24h_sqlite_ttl() {
        assert_eq!(parse_semver_tuple("2.0"), Some((2, 0, 0)));
        assert_eq!(parse_semver_tuple("3.0.0"), Some((3, 0, 0)));
        assert_eq!(parse_semver_tuple("v3.1.2"), Some((3, 1, 2)));
        assert!(parse_semver_tuple("not-a-version").is_none());

        let bundled = get_bundled_layout_registry();
        assert!(is_strictly_newer_layout_version("3.2.2", &bundled.version));
        assert!(is_strictly_newer_layout_version("3.3.0", &bundled.version));
        for version in ["2.0", "2.9.9", "3.0.0", "3.1.0", "3.2.0", "3.2.1"] {
            assert!(!is_strictly_newer_layout_version(version, &bundled.version));
        }

        let mut older = (*bundled).clone();
        older.version = "3.1.0".to_string();
        let older_json = serde_json::to_string(&older).unwrap();
        assert!(parse_and_validate_remote_layout_json(&older_json)
            .expect("valid older json")
            .is_none());

        // Equal version also returns None (no redundant swap)
        assert!(parse_and_validate_remote_layout_json(RAW_LAYOUTS_JSON)
            .expect("equal bundled json")
            .is_none());

        // Strictly newer valid JSON passes validation.
        let mut newer = (*bundled).clone();
        newer.version = "3.2.2".to_string();
        let newer_json = serde_json::to_string(&newer).unwrap();
        let accepted = parse_and_validate_remote_layout_json(&newer_json)
            .expect("valid newer json")
            .expect("should accept strictly newer layout");
        assert_eq!(accepted.version, newer.version);

        // Malformed / invalid-bounds / empty-tabs JSON is rejected cleanly
        assert!(parse_and_validate_remote_layout_json("{not json").is_err());
        let mut bad_bounds = newer.clone();
        bad_bounds.tabs[0].sub_tabs[0].slots[0].nx = 1.5;
        assert!(
            parse_and_validate_remote_layout_json(&serde_json::to_string(&bad_bounds).unwrap())
                .is_err()
        );
        let mut empty_tabs = newer.clone();
        empty_tabs.tabs.clear();
        assert!(
            parse_and_validate_remote_layout_json(&serde_json::to_string(&empty_tabs).unwrap())
                .is_err()
        );

        // SQLite trade_static_cache 24h TTL check + older cache never downgrades bundled
        let db = Database::open_in_memory().expect("open db");
        let now = 1_760_100_000i64;
        assert!(!is_remote_layout_cache_fresh(&db, now));

        db.upsert_trade_static_cache(&TradeStaticCacheRecord {
            endpoint_key: REMOTE_STASH_LAYOUTS_CACHE_KEY.to_string(),
            league: String::new(),
            fetched_at: now - 3600,
            payload_json: older_json,
        })
        .unwrap();
        assert!(is_remote_layout_cache_fresh(&db, now));
        assert!(!is_remote_layout_cache_fresh(
            &db,
            now + REMOTE_STASH_LAYOUTS_TTL_SECS
        ));
        assert!(
            !load_cached_remote_layouts_from_db(&db),
            "Older SQLite cache must never downgrade the bundled registry"
        );
        assert_eq!(get_layout_registry().version, bundled.version);
    }
}
