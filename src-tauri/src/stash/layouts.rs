use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::db::StashLayoutOverrideRecord;

const RAW_LAYOUTS_JSON: &str = include_str!("../../../data/stash_tab_layouts.json");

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

static REGISTRY: OnceLock<StashTabLayoutRegistry> = OnceLock::new();

pub fn get_layout_registry() -> &'static StashTabLayoutRegistry {
    REGISTRY.get_or_init(|| {
        serde_json::from_str::<StashTabLayoutRegistry>(RAW_LAYOUTS_JSON)
            .expect("embedded data/stash_tab_layouts.json must be valid JSON")
    })
}

#[cfg(test)]
pub fn find_specialty_layout(tab_key: &str) -> Option<&'static SpecialtyTabLayout> {
    let key = tab_key.trim().to_ascii_lowercase();
    get_layout_registry()
        .tabs
        .iter()
        .find(|t| t.tab_key.eq_ignore_ascii_case(&key))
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
    fn embedded_stash_layouts_validate_canonical_v2_bounds_ascii_ids_and_non_slot_fingerprints() {
        let reg = get_layout_registry();
        assert_eq!(reg.version, "2.0");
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

        // Exact pixel-verified counts across all specialty tabs & sub-tabs
        assert_eq!(find_specialty_layout("abyss").unwrap().sub_tabs[0].slots.len(), 21);
        assert_eq!(find_specialty_layout("currency").unwrap().sub_tabs[0].slots.len(), 37);
        assert_eq!(find_specialty_layout("essence").unwrap().sub_tabs[0].slots.len(), 82);
        assert_eq!(find_specialty_layout("delirium").unwrap().sub_tabs[0].slots.len(), 29);
        assert_eq!(find_specialty_layout("expedition").unwrap().sub_tabs[0].slots.len(), 32);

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

        // Socketables: all 5 real sub-tabs with zero placeholder counts
        let sock = find_specialty_layout("socketables").expect("socketables layout");
        assert_eq!(sock.sub_tabs.len(), 5);
        assert_eq!(sock.sub_tab_buttons.len(), 5);
        let sock_counts: Vec<usize> = sock.sub_tabs.iter().map(|st| st.slots.len()).collect();
        assert_eq!(sock_counts, vec![70, 58, 47, 31, 17]);
        for st in &sock.sub_tabs {
            assert!(
                st.fingerprint_patches.len() >= 20,
                "socketables sub-tab {} needs >= 20 patches",
                st.sub_tab_key
            );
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
        let resolved = resolve_sub_tab_slots(ritual, Some("default"), &ov);
        assert!((resolved.visible_slots[0].nx - 0.42).abs() < 1e-6);
        assert!((resolved.visible_slots[0].ny - 0.11).abs() < 1e-6);
        assert_eq!(resolved.visible_slots.len(), 32);
        assert_eq!(resolved.hidden_slots.len(), 1);
        assert_eq!(resolved.hidden_slots[0].slot_id, second_ritual_id);
    }
}
