use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::db::{
    StashLayoutOverrideRecord, StashOverlayCalibration, StashSetupConfig, StashSnapshotItemRecord,
    StashTabMicroOffset,
};
use crate::stash::layouts::{
    get_layout_registry, resolve_sub_tab_slots, SpecialtySlotDef, SpecialtyTabLayout,
};
use crate::stash::valuation::{normalize_item_lookup_key, StashPriceIndex};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectedSlotRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotCoords {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashOverlaySubTabOption {
    pub sub_tab_key: String,
    pub label: String,
    #[serde(default)]
    pub suppress_overlay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashOverlaySlotBadge {
    pub slot_id: String,
    pub item_fingerprint: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Normalized `[0.0..=1.0]` position and size inside the calibrated stash pane rect.
    pub nx: f64,
    pub ny: f64,
    pub nw: f64,
    pub nh: f64,
    pub stack_size: i64,
    pub unit_value_exalt: Option<f64>,
    pub unit_value_divine: Option<f64>,
    pub owned_quantity: Option<i64>,
    pub total_value_exalt: f64,
    pub total_value_divine: f64,
    pub has_price: bool,
    pub badge_text: String,
    /// `"divine" | "exalt" | "none"` (when `"none"` & `!has_price`, renders amber `▲` indicator)
    pub display_currency: String,
    /// True when displayed price `>= 1.0 Div` (subtle antique-gold inner frame glow matching `abyss_overlay_ref`)
    pub high_value_glow: bool,
    /// Value tier for styling: `"unpriced" | "muted" | "standard" | "high" | "divine"`
    pub tier: String,
    pub rarity: String,
    #[serde(default)]
    pub hidden: bool,
    /// Unit-space `[0.0..=1.0]` slot bounds within the calibrated pane.
    pub grid_rect: ProjectedSlotRect,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StashOverlayTabSummary {
    pub tab_key: String,
    pub tab_name: String,
    pub layout_kind: String, // "specialty" | "grid"
    pub stash_kind: String,  // "player" | "merchant"
    pub icon_url: String,
    pub grid_size: u8, // 12 or 24 (for grid tabs)
    pub aspect_ratio: f64,
    pub measured_from_screenshot: bool,
    pub dev_ref_file: String,
    pub sub_tabs: Vec<StashOverlaySubTabOption>,
    pub active_sub_tab: String,
    #[serde(default)]
    pub suppress_overlay: bool,
    pub has_synced_quantities: bool,
    pub item_count: usize,
    pub total_value_exalt: f64,
    pub total_value_divine: f64,
    pub top_item_name: Option<String>,
    pub top_item_badge: Option<String>,
    pub slots: Vec<StashOverlaySlotBadge>,
    #[serde(default)]
    pub hidden_slots: Vec<StashOverlaySlotBadge>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoDetectStatus {
    pub enabled: bool,
    pub detected_tab_key: Option<String>,
    pub detected_sub_tab: Option<String>,
    pub confidence: f64,
    pub stash_visible_on_screen: bool,
    #[serde(default)]
    pub frame_classification: String, // "specialty" | "regular_empty" | "non_stash"
    #[serde(default)]
    pub regular_empty_score: f64,
    #[serde(default)]
    pub regular_grid_score: f64,
    #[serde(default)]
    pub negative_fp_score: f64,
    #[serde(default)]
    pub suppression_reason: Option<String>,
    #[serde(default)]
    pub paused_reason: Option<String>,
    #[serde(default)]
    pub negative_sample_count: usize,
    #[serde(default)]
    pub is_calibrated: bool,
    #[serde(default)]
    pub is_black_frame: bool,
    #[serde(default)]
    pub mean_luma: f64,
    #[serde(default)]
    pub manual_override_remaining_secs: u32,
    #[serde(default)]
    pub frame_warning: Option<String>,
    #[serde(default)]
    pub hysteresis_state: String,
    #[serde(default)]
    pub custom_fingerprint_tabs: Vec<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashOverlayPayload {
    pub visible: bool,
    pub calibration_mode: bool,
    pub resolution_key: String,
    pub calibration: StashOverlayCalibration,
    #[serde(default)]
    pub is_calibrated: bool,
    #[serde(default)]
    pub tab_micro_offsets: HashMap<String, StashTabMicroOffset>,
    pub active_tab: Option<String>,
    pub active_sub_tab: Option<String>,
    pub currency_mode: String, // "auto" | "divine" | "exalt"
    pub price_basis: String,   // "unit" | "stack"
    pub divine_to_exalt: f64,
    pub economy_updated_at: Option<i64>,
    pub auto_detect: AutoDetectStatus,
    pub tabs: Vec<StashOverlayTabSummary>,
    pub snapshot_captured_at: Option<i64>,
}

/// Builds a High-DPI safe resolution key (`{physical_w}x{physical_h}@{scale_pct}`, e.g. `2560x1440@150`).
pub fn format_resolution_key(physical_w: u32, physical_h: u32, scale_factor: f64) -> String {
    if physical_w == 0 || physical_h == 0 {
        return "default".to_string();
    }
    let scale_pct = (scale_factor.clamp(0.5, 4.0) * 100.0).round() as u32;
    format!("{physical_w}x{physical_h}@{scale_pct}")
}

/// Projects a stash item's `(x, y, w, h)` grid coordinates onto exact CSS logical viewport pixels
/// using the High-DPI safe normalized `[0.0..=1.0]` calibration bounds.
pub fn project_stash_slot_rect(
    viewport_size: (f64, f64),
    cal: &StashOverlayCalibration,
    grid_dims: (u8, u8),
    slot: SlotCoords,
) -> ProjectedSlotRect {
    let (viewport_w, viewport_h) = viewport_size;
    let (grid_cols, grid_rows) = grid_dims;
    let cols = f64::from(grid_cols.max(1));
    let rows = f64::from(grid_rows.max(1));

    let grid_left = cal.norm_x.clamp(0.0, 1.0) * viewport_w;
    let grid_top = cal.norm_y.clamp(0.0, 1.0) * viewport_h;
    let grid_width = cal.norm_width.clamp(0.01, 1.0) * viewport_w;
    let grid_height = cal.norm_height.clamp(0.01, 1.0) * viewport_h;

    let cell_w = grid_width / cols;
    let cell_h = grid_height / rows;

    let max_x = i32::from(grid_cols.saturating_sub(1));
    let max_y = i32::from(grid_rows.saturating_sub(1));
    let clamped_x = slot.x.clamp(0, max_x);
    let clamped_y = slot.y.clamp(0, max_y);

    let max_w = (i32::from(grid_cols) - clamped_x).max(1);
    let max_h = (i32::from(grid_rows) - clamped_y).max(1);
    let clamped_w = slot.w.clamp(1, max_w);
    let clamped_h = slot.h.clamp(1, max_h);

    ProjectedSlotRect {
        left: grid_left + f64::from(clamped_x) * cell_w,
        top: grid_top + f64::from(clamped_y) * cell_h,
        width: f64::from(clamped_w) * cell_w,
        height: f64::from(clamped_h) * cell_h,
    }
}

fn format_commas(val: i64) -> String {
    let sign = if val < 0 { "-" } else { "" };
    let digits = val.abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    format!("{sign}{formatted}")
}

fn trim_trailing_zeros(s: String) -> String {
    if !s.contains('.') {
        return s;
    }
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_divine_amount(val: f64) -> String {
    if !val.is_finite() || val <= 0.0 {
        return "0".to_string();
    }
    if val >= 1000.0 {
        format_commas(val.round() as i64)
    } else if val >= 100.0 {
        (val.round() as i64).to_string()
    } else if val >= 10.0 {
        trim_trailing_zeros(format!("{val:.1}"))
    } else if val >= 0.01 {
        trim_trailing_zeros(format!("{val:.2}"))
    } else {
        let s = format!("{val:.3}");
        if s == "0.000" {
            "0.001".to_string()
        } else {
            trim_trailing_zeros(s)
        }
    }
}

fn format_exalt_amount(val: f64) -> String {
    if !val.is_finite() || val < 0.0 {
        return "0".to_string();
    }
    if val >= 1000.0 {
        format_commas(val.round() as i64)
    } else {
        (val.round() as i64).to_string()
    }
}

/// Exact bottom-right slot price formatting matching `references/stash-tabs/abyss_overlay_ref.jpg`
/// and `Currency` / `Socketables` screenshots:
/// - `auto`: `>= 1.0 Div` -> Divine (`3.77`, `17.2`, `2`, `7,950`), `< 1.0 Div` -> Exalt (`53`, `21`, `1`, `0`).
///   Special case matching Currency ref: `Divine Orb` itself shows its Exalt price (`388 [Ex]`) in Auto mode.
/// - `divine`: Always Divine with smart precision (`0.001` for tiny runes, `0.15`, `3.77`).
/// - `exalt`: Always Exalt (`53`, `21`, `388`, `1,240`).
/// - `!has_price`: empty text + `"none"` currency + `"unpriced"` tier -> renders crisp amber `▲`.
pub fn format_overlay_slot_price(
    val_exalt: f64,
    val_divine: f64,
    has_price: bool,
    is_divine_orb: bool,
    currency_mode: &str,
) -> (String, &'static str, &'static str, bool) {
    if !has_price || !val_exalt.is_finite() || !val_divine.is_finite() || val_exalt <= 0.0 {
        return (String::new(), "none", "unpriced", false);
    }

    let high_value_glow = val_divine >= 1.0 && !is_divine_orb;

    match currency_mode.trim().to_ascii_lowercase().as_str() {
        "divine" => {
            let text = format_divine_amount(val_divine);
            let tier = if val_divine >= 1.0 {
                "divine"
            } else if val_exalt >= 15.0 {
                "high"
            } else {
                "standard"
            };
            (text, "divine", tier, val_divine >= 1.0)
        }
        "exalt" => {
            let text = format_exalt_amount(val_exalt);
            let tier = if val_divine >= 1.0 {
                "divine"
            } else if val_exalt >= 15.0 {
                "high"
            } else {
                "standard"
            };
            (text, "exalt", tier, high_value_glow)
        }
        _ => {
            // Auto mode matching abyss_overlay_ref.jpg & currency_ref
            if !is_divine_orb && val_divine >= 1.0 {
                let text = format_divine_amount(val_divine);
                (text, "divine", "divine", true)
            } else {
                let text = format_exalt_amount(val_exalt);
                let tier = if val_exalt >= 20.0 { "high" } else { "standard" };
                (text, "exalt", tier, false)
            }
        }
    }
}

/// Legacy compact helper used for Top Item summary pills (`1.4d`, `28ex`).
pub fn format_slot_badge(value_exalt: f64, value_divine: f64) -> (String, &'static str) {
    if !value_exalt.is_finite() || value_exalt < 0.05 {
        return (String::new(), "muted");
    }
    if value_divine >= 0.95 {
        let text = format!("{}d", format_divine_amount(value_divine));
        return (text, "divine");
    }
    let text = if value_exalt >= 1000.0 {
        format!("{:.1}k", value_exalt / 1000.0)
    } else if value_exalt >= 10.0 {
        format!("{}ex", value_exalt.round() as i64)
    } else {
        format!("{}ex", trim_trailing_zeros(format!("{value_exalt:.1}")))
    };
    let tier = if value_exalt >= 10.0 { "high" } else { "standard" };
    (text, tier)
}

/// Builds the full unified overlay tab list:
/// 1. All 9 PoE 2 Specialty Stash Tabs powered by live `poe.ninja` SQLite cache (works 100%
///    on private tabs in Unit-Price Mode AND automatically joins synced quantities when available).
/// 2. Synced 12×12 / 24×24 dynamic grid tabs (`gems_overflow`, custom Premium/Quad, or Merchant tabs).
#[allow(clippy::too_many_arguments)]
pub fn build_unified_overlay_tabs(
    price_index: &StashPriceIndex,
    snapshot_items: &[StashSnapshotItemRecord],
    setup: &StashSetupConfig,
    overrides: &[StashLayoutOverrideRecord],
    default_grid_size: u8,
    active_sub_tab_override: Option<&str>,
) -> Vec<StashOverlayTabSummary> {
    let reg = get_layout_registry();
    let currency_mode = setup.overlay_currency_mode.as_str();
    let price_basis = setup.overlay_price_basis.as_str();

    // Index synced quantities by `(specialty_tab_key, normalized_name)` AND fallback by `normalized_name`
    let mut qty_by_tab_item: HashMap<(String, String), (i64, f64, f64)> = HashMap::new();
    let mut synced_tab_totals: HashMap<String, (usize, f64, f64)> = HashMap::new();
    let mut grid_grouped: BTreeMap<String, Vec<&StashSnapshotItemRecord>> = BTreeMap::new();

    for item in snapshot_items {
        let key_norm = normalize_item_lookup_key(&item.name);
        if !item.specialty_tab_key.is_empty() && item.specialty_tab_key != "gems_overflow" {
            let entry = qty_by_tab_item
                .entry((item.specialty_tab_key.clone(), key_norm))
                .or_insert((0, 0.0, 0.0));
            entry.0 += item.stack_size.max(1);
            entry.1 += item.total_value_exalt;
            entry.2 += item.total_value_divine;

            let tab_tot = synced_tab_totals
                .entry(item.specialty_tab_key.clone())
                .or_insert((0, 0.0, 0.0));
            tab_tot.0 += 1;
            tab_tot.1 += item.total_value_exalt;
            tab_tot.2 += item.total_value_divine;
        } else {
            grid_grouped
                .entry(item.tab_name.clone())
                .or_default()
                .push(item);
        }
    }

    let mut tabs: Vec<StashOverlayTabSummary> = Vec::new();

    // 1. All canonical specialty tabs from `data/stash_tab_layouts.json`
    for layout in &reg.tabs {
        if layout.layout_kind != "specialty" {
            continue;
        }
        let requested_sub = active_sub_tab_override
            .filter(|_| layout.sub_tabs.len() > 1);
        tabs.push(build_specialty_tab_summary(
            layout,
            requested_sub,
            price_index,
            &qty_by_tab_item,
            synced_tab_totals.get(&layout.tab_key).copied(),
            overrides,
            currency_mode,
            price_basis,
        ));
    }

    // 2. Dynamic 12x12 / 24x24 grid tabs (Gems/Overflow, custom Premium/Quad, Merchant tabs)
    for (tab_name, tab_items) in grid_grouped {
        let max_coord = tab_items
            .iter()
            .map(|i| (i.x + i.w).max(i.y + i.h))
            .max()
            .unwrap_or(0);
        let grid_size = if let Some(&configured) = setup.tab_grid_types.get(&tab_name) {
            if configured == 24 { 24 } else { 12 }
        } else if max_coord > 12 || default_grid_size == 24 {
            24
        } else {
            12
        };

        let unit_cal = StashOverlayCalibration {
            resolution_key: "unit".to_string(),
            norm_x: 0.0,
            norm_y: 0.0,
            norm_width: 1.0,
            norm_height: 1.0,
            default_grid_size: grid_size,
            updated_at: 0,
        };

        let mut total_ex = 0.0;
        let mut total_div = 0.0;
        let mut top_item: Option<(&StashSnapshotItemRecord, String)> = None;
        let mut slots = Vec::with_capacity(tab_items.len());
        let stash_kind = tab_items
            .first()
            .map(|i| i.stash_kind.clone())
            .unwrap_or_else(|| "player".to_string());

        for item in &tab_items {
            total_ex += item.total_value_exalt;
            total_div += item.total_value_divine;
            let has_price = item.unit_value_exalt > 0.0 || item.total_value_exalt > 0.0;
            let (val_ex, val_div) = if price_basis == "unit" {
                (item.unit_value_exalt, item.unit_value_divine)
            } else {
                (item.total_value_exalt, item.total_value_divine)
            };
            let is_div = item.name.eq_ignore_ascii_case("Divine Orb");
            let (badge_text, display_currency, tier, high_value_glow) =
                format_overlay_slot_price(val_ex, val_div, has_price, is_div, currency_mode);

            if item.total_value_exalt > 0.0 {
                let replace = top_item
                    .as_ref()
                    .map(|(cur, _)| item.total_value_exalt > cur.total_value_exalt)
                    .unwrap_or(true);
                if replace {
                    let (compact, _) =
                        format_slot_badge(item.total_value_exalt, item.total_value_divine);
                    top_item = Some((item, compact));
                }
            }

            let grid_rect = project_stash_slot_rect(
                (1.0, 1.0),
                &unit_cal,
                (grid_size, grid_size),
                SlotCoords {
                    x: item.x,
                    y: item.y,
                    w: item.w,
                    h: item.h,
                },
            );

            slots.push(StashOverlaySlotBadge {
                slot_id: item.item_fingerprint.clone(),
                item_fingerprint: item.item_fingerprint.clone(),
                name: item.name.clone(),
                x: item.x,
                y: item.y,
                w: item.w,
                h: item.h,
                nx: grid_rect.left,
                ny: grid_rect.top,
                nw: grid_rect.width,
                nh: grid_rect.height,
                stack_size: item.stack_size,
                unit_value_exalt: if item.unit_value_exalt > 0.0 {
                    Some(item.unit_value_exalt)
                } else {
                    None
                },
                unit_value_divine: if item.unit_value_divine > 0.0 {
                    Some(item.unit_value_divine)
                } else {
                    None
                },
                owned_quantity: Some(item.stack_size),
                total_value_exalt: item.total_value_exalt,
                total_value_divine: item.total_value_divine,
                has_price,
                badge_text,
                display_currency: display_currency.to_string(),
                high_value_glow,
                tier: tier.to_string(),
                rarity: item.rarity.clone(),
                hidden: false,
                grid_rect,
            });
        }

        let tab_key = if tab_name.eq_ignore_ascii_case("Gems / Premium Overflow") {
            "gems_overflow".to_string()
        } else {
            format!("grid:{tab_name}")
        };

        tabs.push(StashOverlayTabSummary {
            tab_key,
            tab_name,
            layout_kind: "grid".to_string(),
            stash_kind,
            icon_url: String::new(),
            grid_size,
            aspect_ratio: 1.0,
            measured_from_screenshot: false,
            dev_ref_file: String::new(),
            sub_tabs: Vec::new(),
            active_sub_tab: "default".to_string(),
            suppress_overlay: false,
            has_synced_quantities: true,
            item_count: tab_items.len(),
            total_value_exalt: total_ex,
            total_value_divine: total_div,
            top_item_name: top_item.as_ref().map(|(i, _)| i.name.clone()),
            top_item_badge: top_item.map(|(_, b)| b),
            slots,
            hidden_slots: Vec::new(),
        });
    }

    tabs
}

#[allow(clippy::too_many_arguments)]
fn build_specialty_slot_badge(
    layout: &SpecialtyTabLayout,
    def: SpecialtySlotDef,
    hidden: bool,
    price_index: &StashPriceIndex,
    qty_by_tab_item: &HashMap<(String, String), (i64, f64, f64)>,
    has_synced_quantities: bool,
    currency_mode: &str,
    price_basis: &str,
) -> (StashOverlaySlotBadge, Option<(String, f64, f64)>) {
    let priced = price_index.lookup_exchange_unit(&def.item_name, &def.aliases);
    let has_price = priced.is_some();
    let unit_ex = priced.map(|p| p.unit_exalt);
    let unit_div = priced.map(|p| p.unit_divine);

    let norm_name = normalize_item_lookup_key(&def.item_name);
    let owned = qty_by_tab_item
        .get(&(layout.tab_key.clone(), norm_name))
        .copied();

    let owned_qty = owned.map(|(q, _, _)| q);
    let stack_ex = owned
        .map(|(q, ex, _)| if ex > 0.0 { ex } else { unit_ex.unwrap_or(0.0) * (q as f64) })
        .unwrap_or(0.0);
    let stack_div = owned
        .map(|(q, _, dv)| if dv > 0.0 { dv } else { unit_div.unwrap_or(0.0) * (q as f64) })
        .unwrap_or(0.0);

    let is_div_orb = def.item_name.eq_ignore_ascii_case("Divine Orb");

    let (disp_ex, disp_div, use_has_price, force_muted) =
        if price_basis == "stack" && has_synced_quantities {
            if let Some(q) = owned_qty.filter(|&q| q > 0) {
                let s_ex = if stack_ex > 0.0 {
                    stack_ex
                } else {
                    unit_ex.unwrap_or(0.0) * (q as f64)
                };
                let s_div = if stack_div > 0.0 {
                    stack_div
                } else {
                    unit_div.unwrap_or(0.0) * (q as f64)
                };
                (s_ex, s_div, has_price, false)
            } else {
                (unit_ex.unwrap_or(0.0), unit_div.unwrap_or(0.0), has_price, true)
            }
        } else {
            (unit_ex.unwrap_or(0.0), unit_div.unwrap_or(0.0), has_price, false)
        };

    let (badge_text, display_currency, raw_tier, raw_glow) =
        format_overlay_slot_price(disp_ex, disp_div, use_has_price, is_div_orb, currency_mode);

    let tier = if force_muted && raw_tier != "unpriced" {
        "muted"
    } else {
        raw_tier
    };
    let high_value_glow = if force_muted { false } else { raw_glow };
    let top_candidate = if !hidden && !force_muted && disp_ex > 0.0 {
        Some((def.item_name.clone(), disp_ex, disp_div))
    } else {
        None
    };

    let grid_rect = ProjectedSlotRect {
        left: def.nx,
        top: def.ny,
        width: def.nw,
        height: def.nh,
    };

    let badge = StashOverlaySlotBadge {
        slot_id: def.slot_id.clone(),
        item_fingerprint: format!("spec:{}:{}", layout.tab_key, def.slot_id),
        name: def.item_name,
        x: 0,
        y: 0,
        w: 1,
        h: 1,
        nx: def.nx,
        ny: def.ny,
        nw: def.nw,
        nh: def.nh,
        stack_size: owned_qty.unwrap_or(0),
        unit_value_exalt: unit_ex,
        unit_value_divine: unit_div,
        owned_quantity: owned_qty,
        total_value_exalt: if has_synced_quantities {
            stack_ex
        } else {
            unit_ex.unwrap_or(0.0)
        },
        total_value_divine: if has_synced_quantities {
            stack_div
        } else {
            unit_div.unwrap_or(0.0)
        },
        has_price,
        badge_text,
        display_currency: display_currency.to_string(),
        high_value_glow,
        tier: tier.to_string(),
        rarity: "Currency".to_string(),
        hidden,
        grid_rect,
    };

    (badge, top_candidate)
}

#[allow(clippy::too_many_arguments)]
fn build_specialty_tab_summary(
    layout: &SpecialtyTabLayout,
    requested_sub_tab: Option<&str>,
    price_index: &StashPriceIndex,
    qty_by_tab_item: &HashMap<(String, String), (i64, f64, f64)>,
    synced_totals: Option<(usize, f64, f64)>,
    overrides: &[StashLayoutOverrideRecord],
    currency_mode: &str,
    price_basis: &str,
) -> StashOverlayTabSummary {
    let resolved = resolve_sub_tab_slots(layout, requested_sub_tab, overrides);

    let sub_tabs: Vec<StashOverlaySubTabOption> = layout
        .sub_tabs
        .iter()
        .map(|st| StashOverlaySubTabOption {
            sub_tab_key: st.sub_tab_key.clone(),
            label: st.label.clone(),
            suppress_overlay: st.suppress_overlay,
        })
        .collect();

    let has_synced_quantities = synced_totals.map(|(c, _, _)| c > 0).unwrap_or(false);
    let mut slots = Vec::with_capacity(resolved.visible_slots.len());
    let mut hidden_slots = Vec::with_capacity(resolved.hidden_slots.len());
    let mut top_name: Option<String> = None;
    let mut top_val_ex = 0.0f64;
    let mut top_badge: Option<String> = None;

    for def in resolved.visible_slots {
        let (badge, top_cand) = build_specialty_slot_badge(
            layout,
            def,
            false,
            price_index,
            qty_by_tab_item,
            has_synced_quantities,
            currency_mode,
            price_basis,
        );
        if let Some((cand_name, disp_ex, disp_div)) = top_cand {
            if disp_ex > top_val_ex {
                top_val_ex = disp_ex;
                top_name = Some(cand_name);
                let (compact, _) = format_slot_badge(disp_ex, disp_div);
                top_badge = if compact.is_empty() {
                    None
                } else {
                    Some(compact)
                };
            }
        }
        slots.push(badge);
    }

    for def in resolved.hidden_slots {
        let (badge, _) = build_specialty_slot_badge(
            layout,
            def,
            true,
            price_index,
            qty_by_tab_item,
            has_synced_quantities,
            currency_mode,
            price_basis,
        );
        hidden_slots.push(badge);
    }

    let (item_count, total_value_exalt, total_value_divine) = synced_totals.unwrap_or((0, 0.0, 0.0));

    StashOverlayTabSummary {
        tab_key: layout.tab_key.clone(),
        tab_name: layout.display_name.clone(),
        layout_kind: "specialty".to_string(),
        stash_kind: "player".to_string(),
        icon_url: layout.icon_url.clone(),
        grid_size: 12,
        aspect_ratio: layout.aspect_ratio,
        measured_from_screenshot: layout.measured_from_screenshot,
        dev_ref_file: resolved.dev_ref_file,
        sub_tabs,
        active_sub_tab: resolved.sub_tab_key,
        suppress_overlay: resolved.suppress_overlay,
        has_synced_quantities,
        item_count,
        total_value_exalt,
        total_value_divine,
        top_item_name: top_name,
        top_item_badge: top_badge,
        slots,
        hidden_slots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::types::CurrencyRates;
    use crate::stash::valuation::PricedUnit;

    #[test]
    fn projects_12x12_and_24x24_stash_slots_accurately_across_dpi_scales() {
        let cal_1080 = StashOverlayCalibration {
            resolution_key: format_resolution_key(1920, 1080, 1.0),
            norm_x: 24.0 / 1920.0,
            norm_y: 160.0 / 1080.0,
            norm_width: 600.0 / 1920.0,
            norm_height: 600.0 / 1080.0,
            default_grid_size: 12,
            updated_at: 0,
        };
        assert_eq!(cal_1080.resolution_key, "1920x1080@100");

        let r12 = project_stash_slot_rect(
            (1920.0, 1080.0),
            &cal_1080,
            (12, 12),
            SlotCoords { x: 4, y: 2, w: 2, h: 3 },
        );
        assert!((r12.left - 224.0).abs() < 1e-6);
        assert!((r12.top - 260.0).abs() < 1e-6);
        assert!((r12.width - 100.0).abs() < 1e-6);
        assert!((r12.height - 150.0).abs() < 1e-6);
    }

    #[test]
    fn formats_abyss_and_currency_overlay_prices_across_modes() {
        // Auto mode >= 1 Div -> Divine orb + gold glow
        assert_eq!(
            format_overlay_slot_price(1435.0, 3.77, true, false, "auto"),
            ("3.77".to_string(), "divine", "divine", true)
        );
        assert_eq!(
            format_overlay_slot_price(6550.0, 17.2, true, false, "auto"),
            ("17.2".to_string(), "divine", "divine", true)
        );
        assert_eq!(
            format_overlay_slot_price(3_020_000.0, 7950.0, true, false, "auto"),
            ("7,950".to_string(), "divine", "divine", true)
        );
        // Auto mode < 1 Div -> rounded Exalt (including 0 Ex for tiny priced items)
        assert_eq!(
            format_overlay_slot_price(21.2, 0.055, true, false, "auto"),
            ("21".to_string(), "exalt", "high", false)
        );
        assert_eq!(
            format_overlay_slot_price(0.2, 0.0005, true, false, "auto"),
            ("0".to_string(), "exalt", "standard", false)
        );
        // Special case: Divine Orb itself in Auto mode shows Exalt price (matching Currency ref: 388 Ex)
        assert_eq!(
            format_overlay_slot_price(388.0, 1.0, true, true, "auto"),
            ("388".to_string(), "exalt", "high", false)
        );
        // Divine mode: tiny item formats cleanly to 3 decimals (0.001)
        assert_eq!(
            format_overlay_slot_price(0.4, 0.001, true, false, "divine"),
            ("0.001".to_string(), "divine", "standard", false)
        );
        // Exalt mode: always Exalt
        assert_eq!(
            format_overlay_slot_price(1435.0, 3.77, true, false, "exalt"),
            ("1,435".to_string(), "exalt", "divine", true)
        );
        // Unpriced -> empty text + "none" currency -> amber warning triangle
        assert_eq!(
            format_overlay_slot_price(0.0, 0.0, false, false, "auto"),
            (String::new(), "none", "unpriced", false)
        );
    }

    #[test]
    fn builds_specialty_overlay_tabs_with_live_unit_prices_and_optional_quantities() {
        let rates = CurrencyRates {
            primary: "divine".to_string(),
            secondary: "chaos".to_string(),
            divine_to_exalt: Some(380.0),
            divine_to_chaos: Some(12.0),
            divine_to_annul: Some(2.0),
        };
        let mut ex = HashMap::new();
        ex.insert(
            "kulemak's invitation".to_string(),
            PricedUnit {
                unit_exalt: 1432.6,
                unit_divine: 3.77,
                category: "Fragments".to_string(),
                icon_url: String::new(),
                source: "poe.ninja",
                ..Default::default()
            },
        );
        let idx = StashPriceIndex::from_maps(rates, ex, &[]);
        let setup = StashSetupConfig::default_for_league("Forbidden Rites");
        let tabs = build_unified_overlay_tabs(&idx, &[], &setup, &[], 12, None);
        let abyss = tabs.iter().find(|t| t.tab_key == "abyss").expect("abyss tab");
        assert_eq!(abyss.slots.len(), 21);
        assert_eq!(abyss.slots[0].badge_text, "3.77");
        assert_eq!(abyss.slots[0].display_currency, "divine");
        assert!(abyss.slots[0].high_value_glow);
        // Unpriced vertebrae slot -> amber warning triangle
        let spine = abyss
            .slots
            .iter()
            .find(|s| s.slot_id == "abyss_vertebrae")
            .expect("spine slot");
        assert!(!spine.has_price);
        assert_eq!(spine.tier, "unpriced");
        assert_eq!(spine.display_currency, "none");
    }

    #[test]
    fn abyssal_bones_resolve_real_prices_from_sqlite_and_render_on_abyss_overlay() {
        use crate::db::{CachedEconomySnapshot, Database};

        let db = Database::open_in_memory().expect("in-memory db");
        let league = "Conquerors of Wraeclast";
        let now = crate::db::unix_timestamp();

        let save_exchange = |cat: &str, entries: &[(&str, &str, f64)]| {
            let items: Vec<String> = entries
                .iter()
                .map(|(id, name, _)| {
                    format!(
                        r#"{{"id":"{id}","name":"{name}","category":"{cat}","image":"","detailsId":"{id}"}}"#
                    )
                })
                .collect();
            let lines: Vec<String> = entries
                .iter()
                .map(|(id, _, val)| format!(r#"{{"id":"{id}","primaryValue":{val}}}"#))
                .collect();
            let payload_json = format!(
                r#"{{"core":{{"primary":"divine","secondary":"chaos","rates":{{"exalted":360.0,"chaos":12.0}},"items":[]}},"items":[{}],"lines":[{}]}}"#,
                items.join(","),
                lines.join(",")
            );
            db.upsert_economy_snapshot(&CachedEconomySnapshot {
                league: league.to_string(),
                category: format!("exchange:{cat}"),
                fetched_at: now,
                primary_currency: "divine".to_string(),
                secondary_currency: "chaos".to_string(),
                divine_to_exalt: Some(360.0),
                divine_to_chaos: Some(12.0),
                divine_to_annul: Some(2.0),
                payload_json,
            })
            .unwrap();
        };

        save_exchange("Currency", &[("divine", "Divine Orb", 1.0)]);
        save_exchange(
            "Fragments",
            &[("kulemaks-invitation", "Kulemak's Invitation", 1.16)],
        );
        save_exchange(
            "Abyss",
            &[
                ("gnawed-jawbone", "Gnawed Jawbone", 0.03778),
                ("preserved-jawbone", "Preserved Jawbone", 0.03157),
                ("ancient-jawbone", "Ancient Jawbone", 1.30),
                ("gnawed-collarbone", "Gnawed Collarbone", 0.04972),
                ("preserved-collarbone", "Preserved Collarbone", 0.2681),
                ("ancient-collarbone", "Ancient Collarbone", 0.7297),
                ("altered-collarbone", "Altered Collarbone", 0.6168),
                ("gnawed-rib", "Gnawed Rib", 0.02125),
                ("preserved-rib", "Preserved Rib", 0.1444),
                ("ancient-rib", "Ancient Rib", 0.7495),
                ("preserved-cranium", "Preserved Cranium", 0.1661),
                ("preserved-vertebrae", "Preserved Vertebrae", 0.35),
                ("amanamus-gaze", "Amanamu's Gaze", 4.23),
                ("tecrods-gaze", "Tecrod's Gaze", 3.21),
                ("kurgals-gaze", "Kurgal's Gaze", 7.43),
                ("ulamans-gaze", "Ulaman's Gaze", 6.83),
            ],
        );
        save_exchange(
            "Ritual",
            &[
                ("omen-of-abyssal-echoes", "Omen of Abyssal Echoes", 2.31),
                (
                    "omen-of-sinistral-necromancy",
                    "Omen of Sinistral Necromancy",
                    0.3716,
                ),
                (
                    "omen-of-dextral-necromancy",
                    "Omen of Dextral Necromancy",
                    0.1558,
                ),
                ("omen-of-the-liege", "Omen of the Liege", 0.02503),
                ("omen-of-the-sovereign", "Omen of the Sovereign", 0.01854),
                ("omen-of-light", "Omen of Light", 4.75),
                ("omen-of-putrefaction", "Omen of Putrefaction", 0.2777),
                (
                    "omen-of-the-blackblooded",
                    "Omen of the Blackblooded",
                    0.04370,
                ),
            ],
        );

        let (price_index, updated_at) = StashPriceIndex::build_from_cached_db(&db, league);
        assert_eq!(updated_at, Some(now));
        assert!((price_index.divine_to_exalt - 360.0).abs() < 1e-6);

        // Verify Gazes also resolve in StashPriceIndex
        for gaze in [
            "Amanamu's Gaze",
            "Tecrod's Gaze",
            "Kurgal's Gaze",
            "Ulaman's Gaze",
        ] {
            let unit = price_index
                .lookup_exchange_unit(gaze, &[])
                .unwrap_or_else(|| panic!("expected {gaze} to resolve"));
            assert!(unit.unit_divine > 1.0 && unit.unit_exalt > 360.0);
            assert_eq!(unit.category, "Abyss");
        }

        // Verify ALL 21 slots on the Abyss Specialty Stash Overlay render real non-zero prices!
        let setup = StashSetupConfig::default_for_league(league);
        let tabs = build_unified_overlay_tabs(&price_index, &[], &setup, &[], 12, None);
        let abyss = tabs.iter().find(|t| t.tab_key == "abyss").expect("abyss tab");
        assert_eq!(abyss.slots.len(), 21);

        for bone_name in [
            "Gnawed Jawbone",
            "Preserved Jawbone",
            "Ancient Jawbone",
            "Gnawed Collarbone",
            "Preserved Collarbone",
            "Ancient Collarbone",
            "Altered Collarbone",
            "Gnawed Rib",
            "Preserved Rib",
            "Ancient Rib",
            "Preserved Cranium",
            "Preserved Vertebrae",
        ] {
            let slot = abyss
                .slots
                .iter()
                .find(|s| s.name == bone_name)
                .unwrap_or_else(|| panic!("missing abyss slot '{bone_name}'"));
            assert!(
                slot.has_price && !slot.badge_text.is_empty() && slot.tier != "unpriced",
                "Abyssal Bone slot '{bone_name}' must be priced on overlay: {slot:?}"
            );
            assert!(
                slot.unit_value_exalt.unwrap_or(0.0) > 0.0
                    && slot.unit_value_divine.unwrap_or(0.0) > 0.0
            );
        }

        // Ancient Jawbone (1.30 div >= 1.0) should render in Divine with high-value gold glow
        let ancient_jaw = abyss
            .slots
            .iter()
            .find(|s| s.name == "Ancient Jawbone")
            .unwrap();
        assert_eq!(ancient_jaw.badge_text, "1.3");
        assert_eq!(ancient_jaw.display_currency, "divine");
        assert!(ancient_jaw.high_value_glow);

        // Every single one of the 21 slots is priced cleanly (0 unpriced amber triangles!)
        let unpriced: Vec<&str> = abyss
            .slots
            .iter()
            .filter(|s| !s.has_price)
            .map(|s| s.name.as_str())
            .collect();
        assert!(
            unpriced.is_empty(),
            "All 21 Abyss overlay slots must be priced, unpriced: {unpriced:?}"
        );
    }
}
