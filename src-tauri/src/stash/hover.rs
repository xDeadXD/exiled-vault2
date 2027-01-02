//! Resolve a pointer to a real slot without making the transparent HUD interactive.
//! The webview receives only the hovered slot and the area to leave clear.
use serde::Serialize;

use super::overlay::{ProjectedSlotRect as Rect, StashOverlayPayload};
use crate::win32::GameRect;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StashHoverMask {
    tab_key: String,
    sub_tab_key: String,
    slot_id: String,
    description: Rect,
}

#[derive(PartialEq)]
struct Layout {
    tab: String,
    sub: String,
    // Both rectangles are relative to the game client. The capture omits tab nudges.
    capture: Rect,
    pane: Rect,
    slots: Vec<(String, Rect)>,
}

impl Layout {
    fn from_payload(payload: &StashOverlayPayload) -> Option<Self> {
        if !payload.visible || payload.calibration_mode {
            return None;
        }
        let key = payload.active_tab.as_ref()?;
        let tab = payload
            .tabs
            .iter()
            .find(|t| &t.tab_key == key && !t.suppress_overlay)?;
        let cal = &payload.calibration;
        let capture = Rect {
            left: cal.norm_x,
            top: cal.norm_y,
            width: cal.norm_width,
            height: cal.norm_height,
        };
        let mut pane = capture;
        if let Some(nudge) = payload.tab_micro_offsets.get(key) {
            pane.left = (pane.left + nudge.dx).clamp(0.0, 0.94);
            pane.top = (pane.top + nudge.dy).clamp(0.0, 0.94);
            pane.width = (pane.width + nudge.dw).clamp(0.1, 0.98);
            pane.height = (pane.height + nudge.dh).clamp(0.1, 0.98);
        }
        Some(Self {
            tab: key.clone(),
            sub: tab.active_sub_tab.clone(),
            capture,
            pane,
            slots: tab
                .slots
                .iter()
                .chain(&tab.hidden_slots)
                .map(|s| (s.slot_id.clone(), s.grid_rect))
                .collect(),
        })
    }

    fn hit(&self, game: GameRect, (x, y): (i32, i32)) -> Option<usize> {
        if game.width == 0 || game.height == 0 {
            return None;
        }
        let x = (f64::from(x) - f64::from(game.x)) / f64::from(game.width);
        let y = (f64::from(y) - f64::from(game.y)) / f64::from(game.height);
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        let x = (x - self.pane.left) / self.pane.width;
        let y = (y - self.pane.top) / self.pane.height;
        self.slots.iter().position(|(_, r)| {
            x >= r.left && x < r.left + r.width && y >= r.top && y < r.top + r.height
        })
    }

    fn to_pane(&self, r: Rect) -> Rect {
        Rect {
            left: (self.capture.left + r.left * self.capture.width - self.pane.left)
                / self.pane.width,
            top: (self.capture.top + r.top * self.capture.height - self.pane.top)
                / self.pane.height,
            width: r.width * self.capture.width / self.pane.width,
            height: r.height * self.capture.height / self.pane.height,
        }
    }
}

#[derive(Default)]
pub(crate) struct StashHover {
    layout: Option<Layout>,
    hovered: Option<usize>,
    clear_pane: Vec<f32>,
    measured: Option<Rect>,
}

impl StashHover {
    pub(crate) fn set_layout(&mut self, payload: &StashOverlayPayload) {
        let layout = Layout::from_payload(payload);
        if self.layout != layout {
            *self = Self {
                layout,
                ..Self::default()
            };
        }
    }

    pub(crate) fn pointer(&mut self, game: GameRect, cursor: (i32, i32)) -> Option<StashHoverMask> {
        let layout = self.layout.as_ref()?;
        let hit = layout.hit(game, cursor);
        if self.hovered != hit {
            self.hovered = hit;
            self.measured = None;
        }
        let (id, slot) = &layout.slots[hit?];
        // Clear space immediately, including in manual mode where there is no capture.
        // The game moves a description below items close to the top edge.
        let description = self.measured.unwrap_or_else(|| {
            let width = 0.60;
            let height = 0.34;
            let left = (slot.left + slot.width * 0.5 - width * 0.5)
                .max(-layout.pane.left / layout.pane.width);
            let above = layout.pane.top / layout.pane.height + slot.top >= height;
            let top = if above {
                slot.top - height
            } else {
                slot.top + slot.height
            };
            Rect {
                left,
                top,
                width,
                height,
            }
        });
        Some(StashHoverMask {
            tab_key: layout.tab.clone(),
            sub_tab_key: layout.sub.clone(),
            slot_id: id.clone(),
            description,
        })
    }

    /// Reuse the detector's small pane sample. No additional desktop captures.
    pub(crate) fn observe(&mut self, samples: &[f32], side: usize) {
        let Some(layout) = &self.layout else { return };
        let Some(index) = self.hovered else {
            self.clear_pane.clear();
            self.clear_pane.extend_from_slice(samples);
            return;
        };
        let slot = layout.slots[index].1;
        if let Some(area) = description_change(&self.clear_pane, samples, side) {
            let area = layout.to_pane(area);
            // A tooltip must be next to this item. Ignore stale changes elsewhere.
            if area.left <= slot.left + slot.width + 0.08
                && area.left + area.width >= slot.left - 0.08
                && area.top <= slot.top + slot.height + 0.08
                && area.top + area.height >= slot.top - 0.08
            {
                self.measured = Some(area);
            }
        }
    }
}

// Project changes along both axes. An isolated cursor, changing stack count or
// single highlighted cell is too small, a new tab changes almost the entire pane.
fn description_change(before: &[f32], after: &[f32], side: usize) -> Option<Rect> {
    if side == 0 || before.len() != side * side || after.len() != before.len() {
        return None;
    }
    let mut rows = vec![0usize; side];
    let mut cols = vec![0usize; side];
    for (i, (a, b)) in before.iter().zip(after).enumerate() {
        if (a - b).abs() > 7.0 {
            rows[i / side] += 1;
            cols[i % side] += 1;
        }
    }
    let extent = |counts: &[usize]| {
        let substantial = |&count: &usize| count >= 3;
        Some((
            counts.iter().position(substantial)?,
            counts.iter().rposition(substantial)? + 1,
        ))
    };
    let (x, right) = extent(&cols)?;
    let (y, bottom) = extent(&rows)?;
    let scale = 1.0 / side as f64;
    let width = (right - x) as f64 * scale;
    let height = (bottom - y) as f64 * scale;
    if !(0.16..=0.92).contains(&width) || !(0.07..=0.80).contains(&height) {
        return None;
    }
    Some(Rect {
        left: (x as f64 - 1.0) * scale,
        top: (y as f64 - 1.0) * scale,
        width: width + 2.0 * scale,
        height: height + 2.0 * scale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{StashOverlayCalibration, StashSetupConfig, StashTabMicroOffset};
    use crate::stash::overlay::build_unified_overlay_tabs;
    use crate::stash::valuation::StashPriceIndex;

    fn currency_payload() -> StashOverlayPayload {
        let prices = StashPriceIndex::from_maps(Default::default(), Default::default(), &[]);
        let setup = StashSetupConfig::default_for_league("Standard");
        StashOverlayPayload {
            visible: true,
            calibration_mode: false,
            resolution_key: "2000x1125".into(),
            calibration: StashOverlayCalibration::default_for_key("2000x1125"),
            is_calibrated: false,
            tab_micro_offsets: Default::default(),
            active_tab: Some("currency".into()),
            active_sub_tab: Some("default".into()),
            currency_mode: setup.overlay_currency_mode.clone(),
            price_basis: setup.overlay_price_basis.clone(),
            divine_to_exalt: prices.divine_to_exalt,
            economy_updated_at: None,
            auto_detect: Default::default(),
            tabs: build_unified_overlay_tabs(&prices, &[], &setup, &[], 12, None),
            snapshot_captured_at: None,
        }
    }

    #[test]
    fn hover_follows_physical_cursor_and_clears_on_exit_calibration_and_tab_switch() {
        let mut payload = currency_payload();
        let mut tracker = StashHover::default();
        tracker.set_layout(&payload);
        let game = GameRect {
            x: -2000,
            y: 20,
            width: 2000,
            height: 1125,
        };
        let top = tracker.pointer(game, (-1934, 208)).unwrap();
        assert_eq!(top.tab_key, "currency");
        assert!(top.description.top > 0.1);
        let lower = tracker.pointer(game, (-1934, 418)).unwrap();
        assert_ne!(top.slot_id, lower.slot_id);
        assert!(lower.description.top + lower.description.height <= 0.37);
        assert!(tracker.pointer(game, (-1680, 525)).is_none());
        assert!(tracker.pointer(game, (50, 208)).is_none());

        payload.tab_micro_offsets.insert(
            "currency".into(),
            StashTabMicroOffset {
                resolution_key: payload.resolution_key.clone(),
                tab_key: "currency".into(),
                dx: 0.04,
                dy: 0.02,
                dw: 0.0,
                dh: 0.0,
                updated_at: 1,
            },
        );
        tracker.set_layout(&payload);
        assert!(tracker.pointer(game, (-1934, 208)).is_none());
        let moved = tracker.pointer(game, (-1854, 231)).unwrap();
        assert_eq!(top.slot_id, moved.slot_id);
        payload.active_tab = Some("socketables".into());
        tracker.set_layout(&payload);
        assert!(tracker.hovered.is_none());
        payload.active_tab = Some("currency".into());
        payload.calibration_mode = true;
        tracker.set_layout(&payload);
        assert!(tracker.pointer(game, (-1854, 231)).is_none());
        payload.calibration_mode = false;
        payload.visible = false;
        tracker.set_layout(&payload);
        assert!(tracker.pointer(game, (-1854, 231)).is_none());
    }

    #[test]
    fn localized_description_replaces_estimate_without_masking_a_full_tab_change() {
        let mut tracker = StashHover::default();
        tracker.set_layout(&currency_payload());
        let game = GameRect {
            x: 0,
            y: 0,
            width: 2000,
            height: 1125,
        };
        let clear = vec![38.0; 48 * 48];
        tracker.observe(&clear, 48);
        let initial = tracker.pointer(game, (66, 188)).unwrap();
        let mut hovered = clear.clone();
        hovered[50] = 240.0;
        tracker.observe(&hovered, 48);
        assert_eq!(tracker.pointer(game, (66, 188)).unwrap(), initial);
        // Tooltip drawn to the right of the item, covering only a few neighbors.
        for y in 2..12 {
            hovered[y * 48 + 7..y * 48 + 24].fill(8.0);
        }
        tracker.observe(&hovered, 48);
        let actual = tracker.pointer(game, (66, 188)).unwrap();
        assert_eq!(actual.slot_id, initial.slot_id);
        assert!((actual.description.left - 6.0 / 48.0).abs() < 1e-6);
        assert!(actual.description.width < initial.description.width);
        assert!(description_change(&clear, &vec![8.0; 48 * 48], 48).is_none());
        assert!(tracker.pointer(game, (800, 188)).is_none());
        assert_eq!(tracker.pointer(game, (66, 188)).unwrap(), initial);
    }
}
