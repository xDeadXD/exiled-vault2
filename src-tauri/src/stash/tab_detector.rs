use std::collections::HashMap;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tracing::{debug, info};

use crate::client_log::parser::ZoneKind;
use crate::db::{
    unix_timestamp, Database, StashOverlayCalibration, StoredStashTabFingerprint,
    CANONICAL_NORM_H_BY_H, CANONICAL_NORM_W_BY_H, CANONICAL_NORM_X_BY_H, CANONICAL_NORM_Y_BY_H,
};
use crate::error::{AppError, AppResult};
use crate::mapping::MappingService;
use crate::stash::layouts::{
    get_layout_registry, BackgroundPatchSig, SpecialtySlotDef, SpecialtyTabLayout,
};
use crate::stash::overlay::{format_resolution_key, AutoDetectStatus};
use crate::stash::StashService;
use crate::state::{emit_overlay_status, sync_hud_interactivity, OverlayRuntimeState};
use crate::win32::{
    align_hud_to_physical_rect, compute_capture_physical_rect, exclude_window_from_capture,
    focus_bound_game_window, is_current_process_foreground, is_overlay_screenshot_mode,
    query_game_window_state, verify_foreground_game_binding, ForegroundGameBinding, GameRect,
    GameWindowState,
};

/// Active normalized similarity threshold (`0.0..=1.0`) displayed in Live Diagnostics.
pub const ACTIVE_SIMILARITY_THRESHOLD: f64 = 0.70;

// A partly covered pane may still have a quarter of its borders visible on both axes.
// Switching immediately requires a much clearer view.
const MIN_SLOT_SUPPORT: f64 = 0.26;
const INSTANT_SLOT_SUPPORT: f64 = 0.48;
const INSTANT_CONFIDENCE: f64 = 0.82;
const INSTANT_REGULAR_SCORE: f64 = 0.74;
const MIN_TAB_MARGIN: f64 = 0.035;

/// Minimum confidence required for Auto-Calibration to lock & save a canonical rect.
pub const AUTO_CALIBRATE_MIN_CONFIDENCE: f64 = 0.72;
/// Calibration searches many candidate crops, so require a stronger fit across 88% of patches.
const AUTO_CALIBRATE_MIN_CROP_SCORE: f64 = 0.82;

/// Minimum margin a specialty tab match must beat the Regular/Empty class score by.
pub const REGULAR_MARGIN_THRESHOLD: f64 = 0.05;

/// Regular grid periodicity threshold above which any frame is hard-rejected as a regular/dynamic grid.
const REGULAR_GRID_HARD_REJECT: f64 = 0.78;
const GEM_CONTROLS_HARD_REJECT: f64 = 0.74;

/// Regular/Empty score threshold for classifying a non-matching frame as `regular_empty` vs `non_stash`.
const REGULAR_EMPTY_CLASSIFY_THRESHOLD: f64 = 0.52;

/// Pause duration (seconds) after any manual tab/sub-tab cycle hotkey so auto-sync
/// never fights manual selection.
pub const MANUAL_OVERRIDE_PAUSE_SECS: i64 = 8;

/// Maximum exposure-normalized trimmed patch error (`0..255` scale) to accept a match.
const MAX_TRIMMED_MATCH_ERROR: f64 = 15.5;

/// Minimum affine-invariant cross-patch spatial Pearson correlation (`luma` + `std`)
/// so flat dark modals, loading screens, and unrelated scenes never false-positive.
const MIN_SPATIAL_CORRELATION: f64 = 0.48;

/// Strict exposure-alignment bounds for the 3-hypothesis brightness/gamma matcher so dark
/// non-stash UI screens (Trade, Atlas, Vendor, dialogs) cannot be wildly stretched to mimic
/// a specialty tab background while still tolerating ±20 brightness & 1.28× gamma shifts.
const EXPOSURE_GAIN_MIN: f64 = 0.75;
const EXPOSURE_GAIN_MAX: f64 = 1.35;
const EXPOSURE_OFFSET_MIN: f64 = -30.0;
const EXPOSURE_OFFSET_MAX: f64 = 30.0;

/// Minimum positive structural edge/gradient correlation across non-slot background patches
/// so smooth dark UI boxes (Trade grid, Vendor inventory, dialogs) can never pass.
const MIN_GRAD_CORRELATION: f64 = 0.20;

/// Stricter structural edge/gradient correlation required on cold-open (transitioning from
/// closed/hidden to visible) so dark static UI panels never falsely open the overlay.
pub const COLD_OPEN_MIN_GRAD_CORRELATION: f64 = 0.28;

/// Fraction of best-matching non-slot patches kept for the trimmed score.
/// Trimming the worst 40% makes matching immune to large PoE 2 item tooltips
/// covering up to ~35–40% of the stash pane.
const TRIMMED_KEEP_RATIO: f64 = 0.60;

/// Number of consecutive matching frames required when open-stash instant hints are not active.
const HYSTERESIS_FRAMES: u8 = 2;

/// Target start-to-start intervals. A regular stash tab still counts as an open stash.
pub const POLL_IDLE_SLOW_MS: u64 = 250;
pub const POLL_IDLE_DEEP_MS: u64 = 550;
pub const POLL_IDLE_DEEP_AFTER_SECS: u64 = 10;
pub const POLL_CONFIRM_OPEN_MS: u64 = 35;
pub const CONFIRM_OPEN_CHROME_TICKS: u8 = 2;
pub const POLL_STASH_OPEN_STEADY_MS: u64 = 80;
pub const POLL_OPEN_INPUT_WATCH_MS: u64 = 8;
pub const POLL_INPUT_BURST_SETTLE_MS: u64 = 12;
pub const POLL_INPUT_BURST_STEP_MS: u64 = 25;
pub const POLL_INPUT_BURST_TICKS: u8 = 8;
pub const POLL_POST_CLOSE_COOLDOWN_MS: u64 = 100;
pub const POLL_PAUSED_MS: u64 = 1000;
const POLL_CALIBRATION_OR_DIAG_MS: u64 = 250;

/// Legacy fallback cold-open hysteresis used only when `OpenFrameHints` is not active.
const COLD_OPEN_HYSTERESIS_FRAMES: u8 = 4;

/// Low-cost pane samples used for change detection before a full match.
const MOTION_THUMB_SIZE: usize = 48;
/// 85%-trimmed frame-to-frame luma MAD threshold on outer chrome strips: rejects Hideout walking
/// and camera panning while staying 100% immune to mouse movement and tooltips inside the stash pane.
const MOTION_MAX_TRIMMED_MAD: f64 = 1.8;
/// Maximum fraction of outer chrome strip samples changing by >4 luma between consecutive ticks.
const MOTION_MAX_CHANGED_FRAC: f64 = 0.12;
const MOTION_PIXEL_DELTA_THRESHOLD: f64 = 4.0;

/// Mean luma below this threshold flags an all-black frame (e.g., Exclusive Fullscreen / DX12 block).
const BLACK_FRAME_LUMA_THRESHOLD: f64 = 2.0;

/// Whole-pane luma std below this threshold rejects flat solid-color / untextured frames.
const FLAT_FRAME_STD_THRESHOLD: f64 = 2.5;

/// Fine refinement step (`±0.003` ≈ `±2px`–`3px`) around a non-zero winning coarse offset.
const FINE_OFFSET_DELTAS: &[(f64, f64)] = &[
    (-0.003, 0.0),
    (0.003, 0.0),
    (0.0, -0.003),
    (0.0, 0.003),
];

/// Read-only BGRA frame captured from the desktop (top-down).
#[derive(Debug, Clone)]
pub struct BgraFrame {
    pub width: u32,
    pub height: u32,
    /// 4 bytes per pixel in `[B, G, R, A]` order, length = `width * height * 4`.
    pub data: Vec<u8>,
}

impl BgraFrame {
    #[cfg(test)]
    pub fn from_rgb(width: u32, height: u32, rgb: &[u8]) -> Self {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for [r, g, b] in rgb.as_chunks::<3>().0 {
            data.push(*b);
            data.push(*g);
            data.push(*r);
            data.push(255);
        }
        Self {
            width,
            height,
            data,
        }
    }

    #[inline]
    fn pixel_rgb(&self, x: u32, y: u32) -> (f64, f64, f64) {
        let idx = ((y * self.width + x) * 4) as usize;
        if idx + 2 >= self.data.len() {
            return (0.0, 0.0, 0.0);
        }
        let b = f64::from(self.data[idx]);
        let g = f64::from(self.data[idx + 1]);
        let r = f64::from(self.data[idx + 2]);
        (r, g, b)
    }

    #[inline]
    fn pixel_luma(&self, x: u32, y: u32) -> f64 {
        let (r, g, b) = self.pixel_rgb(x, y);
        0.299 * r + 0.587 * g + 0.114 * b
    }

    /// Crops a sub-rectangle `[rx..rx+rw, ry..ry+rh]` out of `self` into a standalone `BgraFrame`.
    pub fn crop(&self, rx: u32, ry: u32, rw: u32, rh: u32) -> Option<BgraFrame> {
        if rw < 16 || rh < 16 || rx >= self.width || ry >= self.height {
            return None;
        }
        let cw = rw.min(self.width - rx);
        let ch = rh.min(self.height - ry);
        if cw < 16 || ch < 16 {
            return None;
        }
        let mut out = vec![0u8; (cw * ch * 4) as usize];
        let row_bytes = (cw * 4) as usize;
        for y in 0..ch {
            let src_off = (((ry + y) * self.width + rx) * 4) as usize;
            let dst_off = (y * cw * 4) as usize;
            if src_off + row_bytes <= self.data.len() {
                out[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&self.data[src_off..src_off + row_bytes]);
            }
        }
        Some(BgraFrame {
            width: cw,
            height: ch,
            data: out,
        })
    }

    /// Resolution-normalized gradient neighbor step (`1px` at ~960px, `2px` at ~1920px).
    #[inline]
    fn grad_step_for(dim: u32) -> u32 {
        ((f64::from(dim) / 960.0).round().max(1.0)) as u32
    }

    /// Zero-allocation patch sampler inside an arbitrary sub-rectangle `[rx, ry, rw, rh]` of `self`.
    #[allow(clippy::too_many_arguments)]
    fn sample_patch_in_subrect(
        &self,
        rx: f64,
        ry: f64,
        rw: f64,
        rh: f64,
        nx: f64,
        ny: f64,
        nw: f64,
        nh: f64,
        stride: u32,
    ) -> SampledPatch {
        if self.width < 4 || self.height < 4 || rw < 16.0 || rh < 16.0 {
            return SampledPatch::default();
        }
        let w_max = (self.width - 1) as i64;
        let h_max = (self.height - 1) as i64;
        let x1 = ((rx + nx * rw).round() as i64).clamp(0, w_max.saturating_sub(1)) as u32;
        let y1 = ((ry + ny * rh).round() as i64).clamp(0, h_max.saturating_sub(1)) as u32;
        let x2 = (((rx + (nx + nw) * rw).round() as i64).clamp(i64::from(x1) + 1, w_max)) as u32;
        let y2 = (((ry + (ny + nh) * rh).round() as i64).clamp(i64::from(y1) + 1, h_max)) as u32;

        let dim = (rw.min(rh).round() as u32).max(16);
        let grad_step = Self::grad_step_for(dim);
        let st = stride.max(1);

        let mut sum_r = 0.0;
        let mut sum_g = 0.0;
        let mut sum_b = 0.0;
        let mut sum_l = 0.0;
        let mut sum_l2 = 0.0;
        let mut sum_grad = 0.0;
        let mut count = 0u64;

        let mut y = y1;
        while y < y2 {
            let y_next = (y + grad_step).min(self.height - 1);
            let mut x = x1;
            while x < x2 {
                let x_next = (x + grad_step).min(self.width - 1);
                let (r, g, b) = self.pixel_rgb(x, y);
                let l = 0.299 * r + 0.587 * g + 0.114 * b;
                sum_r += r;
                sum_g += g;
                sum_b += b;
                sum_l += l;
                sum_l2 += l * l;

                let lr = self.pixel_luma(x_next, y);
                let ld = self.pixel_luma(x, y_next);
                sum_grad += (l - lr).abs() + (l - ld).abs();
                count += 1;
                x += st;
            }
            y += st;
        }

        let n = count.max(1) as f64;
        let mean_l = sum_l / n;
        let var = ((sum_l2 / n) - mean_l * mean_l).max(0.0);
        SampledPatch {
            r: sum_r / n,
            g: sum_g / n,
            b: sum_b / n,
            luma: mean_l,
            std: var.sqrt(),
            grad: sum_grad / n,
        }
    }

    fn sample_patch_offset(
        &self,
        nx: f64,
        ny: f64,
        nw: f64,
        nh: f64,
        dx_norm: f64,
        dy_norm: f64,
    ) -> SampledPatch {
        let eff_nx = (nx + dx_norm).clamp(0.0, (1.0 - nw).max(0.0));
        let eff_ny = (ny + dy_norm).clamp(0.0, (1.0 - nh).max(0.0));
        let stride = if self.width.min(self.height) >= 900 { 2 } else { 1 };
        self.sample_patch_in_subrect(
            0.0,
            0.0,
            f64::from(self.width),
            f64::from(self.height),
            eff_nx,
            eff_ny,
            nw,
            nh,
            stride,
        )
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct SampledPatch {
    r: f64,
    g: f64,
    b: f64,
    luma: f64,
    std: f64,
    grad: f64,
}

#[derive(Debug, Clone, Default)]
pub struct FrameQualityStats {
    pub mean_luma: f64,
    pub luma_std: f64,
    pub is_black_frame: bool,
    pub is_flat_frame: bool,
    pub frame_warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VisualTabMatch {
    pub tab_key: String,
    pub sub_tab_key: Option<String>,
    pub trimmed_error: f64,
    pub correlation: f64,
    pub grad_correlation: f64,
    pub slot_support: f64,
    pub confidence: f64,
    pub offset_dx_px: i32,
    pub offset_dy_px: i32,
    pub used_custom_fingerprint: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TabMatchCandidate {
    pub tab_key: String,
    pub tab_name: String,
    pub similarity: f64,
    pub trimmed_error: f64,
    pub correlation: f64,
    pub used_custom_fingerprint: bool,
    pub offset_dx_px: i32,
    pub offset_dy_px: i32,
}

#[derive(Debug, Clone)]
pub struct NegativeClassSample {
    pub label: String,
    pub patches: Vec<BackgroundPatchSig>,
}

#[derive(Debug, Clone)]
pub struct MatchEvaluation {
    pub matched: Option<VisualTabMatch>,
    /// `"specialty" | "regular_empty" | "non_stash"`
    pub frame_classification: String,
    pub regular_empty_score: f64,
    pub regular_grid_score: f64,
    pub negative_fp_score: f64,
    pub suppression_reason: Option<String>,
    pub best_offset_norm: (f64, f64),
    pub candidates: Vec<TabMatchCandidate>,
    pub frame_stats: FrameQualityStats,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TabDetectorDiagnostics {
    pub poe_detected: bool,
    pub poe_foreground: bool,
    pub poe_window_title: Option<String>,
    pub auto_detect_enabled: bool,
    pub auto_detect_running: bool,
    pub hud_excluded_from_capture: bool,
    pub capture_exclusion_warning: Option<String>,
    pub resolution_key: String,
    pub is_calibrated: bool,
    pub captured_rect: Option<GameRect>,
    pub mean_luma: f64,
    pub luma_std: f64,
    pub is_black_frame: bool,
    pub frame_warning: Option<String>,
    pub thumbnail_data_url: Option<String>,
    pub active_threshold: f64,
    /// `"specialty" | "regular_empty" | "non_stash"`
    pub frame_classification: String,
    pub regular_empty_score: f64,
    pub regular_grid_score: f64,
    pub negative_fp_score: f64,
    pub suppression_reason: Option<String>,
    pub negative_sample_count: usize,
    pub top_candidates: Vec<TabMatchCandidate>,
    pub matched_tab_key: Option<String>,
    pub matched_sub_tab_key: Option<String>,
    pub chrome_pass: bool,
    pub chrome_reason: Option<String>,
    pub hysteresis_state: String,
    pub manual_override_remaining_secs: u32,
    pub custom_fingerprint_tabs: Vec<String>,
    pub updated_at: i64,
}

impl Default for TabDetectorDiagnostics {
    fn default() -> Self {
        Self {
            poe_detected: false,
            poe_foreground: false,
            poe_window_title: None,
            auto_detect_enabled: false,
            auto_detect_running: false,
            hud_excluded_from_capture: false,
            capture_exclusion_warning: None,
            resolution_key: "default".to_string(),
            is_calibrated: false,
            captured_rect: None,
            mean_luma: 0.0,
            luma_std: 0.0,
            is_black_frame: false,
            frame_warning: None,
            thumbnail_data_url: None,
            active_threshold: ACTIVE_SIMILARITY_THRESHOLD,
            frame_classification: "non_stash".to_string(),
            regular_empty_score: 0.0,
            regular_grid_score: 0.0,
            negative_fp_score: 0.0,
            suppression_reason: None,
            negative_sample_count: 0,
            top_candidates: Vec::new(),
            matched_tab_key: None,
            matched_sub_tab_key: None,
            chrome_pass: false,
            chrome_reason: None,
            hysteresis_state: "Idle".to_string(),
            manual_override_remaining_secs: 0,
            custom_fingerprint_tabs: Vec::new(),
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedFingerprintResult {
    pub tab_key: String,
    pub resolution_key: String,
    pub patch_count: usize,
    pub mean_luma: f64,
    pub captured_at: i64,
    pub custom_fingerprint_tabs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedNegativeFingerprintResult {
    pub id: i64,
    pub label: String,
    pub resolution_key: String,
    pub patch_count: usize,
    pub mean_luma: f64,
    pub negative_sample_count: usize,
    pub captured_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoCalibrationResult {
    pub matched_tab_key: String,
    pub matched_tab_name: String,
    pub matched_sub_tab_key: Option<String>,
    pub similarity: f64,
    pub resolution_key: String,
    pub before_rect: StashOverlayCalibration,
    pub after_rect: StashOverlayCalibration,
    pub pixel_delta_x: i32,
    pub pixel_delta_y: i32,
    pub pixel_delta_w: i32,
    pub pixel_delta_h: i32,
    pub thumbnail_data_url: Option<String>,
    pub elapsed_ms: u64,
}

// ---------------------------------------------------------------------------
// Frame Quality & Layer 1: Regular 12x12 / 24x24 / Lower 12x8 Grid Detector
// ---------------------------------------------------------------------------

/// Fast `32×32` uniform frame analysis checking black frames (Exclusive Fullscreen / DX12 block),
/// flat untextured modals, and extreme HDR/overexposed scenes in `<0.02ms`.
pub fn analyze_frame_stats(frame: &BgraFrame) -> FrameQualityStats {
    if frame.width < 16 || frame.height < 16 || frame.data.is_empty() {
        return FrameQualityStats {
            mean_luma: 0.0,
            luma_std: 0.0,
            is_black_frame: true,
            is_flat_frame: true,
            frame_warning: Some("Black frame — switch PoE 2 to Windowed Fullscreen".to_string()),
        };
    }

    let grid = 32u32;
    let mut sum_l = 0.0;
    let mut sum_l2 = 0.0;
    let mut count = 0u64;

    for gy in 0..grid {
        let y = (((f64::from(gy) + 0.5) / f64::from(grid) * f64::from(frame.height)) as u32)
            .min(frame.height - 1);
        for gx in 0..grid {
            let x = (((f64::from(gx) + 0.5) / f64::from(grid) * f64::from(frame.width)) as u32)
                .min(frame.width - 1);
            let l = frame.pixel_luma(x, y);
            sum_l += l;
            sum_l2 += l * l;
            count += 1;
        }
    }

    let n = count.max(1) as f64;
    let mean_luma = sum_l / n;
    let luma_std = ((sum_l2 / n) - mean_luma * mean_luma).max(0.0).sqrt();
    let is_black_frame = mean_luma < BLACK_FRAME_LUMA_THRESHOLD;
    let is_flat_frame = !is_black_frame && luma_std < FLAT_FRAME_STD_THRESHOLD;

    let frame_warning = if is_black_frame {
        Some("Black frame — switch PoE 2 to Windowed Fullscreen".to_string())
    } else if is_flat_frame {
        Some("Flat / untextured region — verify calibration box sits over open PoE 2 stash".to_string())
    } else if mean_luma > 135.0 {
        Some("Very bright / HDR-shifted frame — use Capture Live Tab Fingerprint if match is weak".to_string())
    } else {
        None
    };

    FrameQualityStats {
        mean_luma,
        luma_std,
        is_black_frame,
        is_flat_frame,
        frame_warning,
    }
}

// A stash separator is a narrow ridge running through most of a row or column.
// Sample at native resolution so resampling cannot erase a one-pixel divider.
fn separator_profile(frame: &BgraFrame, vertical: bool) -> Vec<f64> {
    let (len, across) = if vertical {
        (frame.width, frame.height)
    } else {
        (frame.height, frame.width)
    };
    let mut profile = vec![0.0; len as usize];
    let radius = (len / 210).max(2);
    let start = if vertical {
        across * 36 / 100
    } else {
        across / 12
    };
    let end = across * 11 / 12;
    for i in 0..64 {
        let cross = start + (i * 2 + 1) * (end - start) / 128;
        for pos in radius..len - radius {
            let sample = |v| {
                if vertical {
                    frame.pixel_luma(v, cross)
                } else {
                    frame.pixel_luma(cross, v)
                }
            };
            let centre = sample(pos);
            let a = centre - sample(pos - radius);
            let b = centre - sample(pos + radius);
            if a.min(b) >= 7.0 || a.max(b) <= -7.0 {
                profile[pos as usize] += 1.0 / 64.0;
            }
        }
    }
    profile
}

// Allow an arbitrary translation within one cell. At least three quarters of the
// expected dividers must be visible, even if some are covered by large items.
fn separator_strength<const LINES: usize>(profile: &[f64], pitch: f64, start: f64) -> f64 {
    let mut best = 0.0_f64;
    let radius = (pitch * 0.04).round() as usize;
    for phase in 0..pitch.ceil() as usize {
        let mut peaks = [0.0; LINES];
        for (k, peak) in peaks.iter_mut().enumerate() {
            let x = (start + phase as f64 + k as f64 * pitch).round() as usize;
            let window = x.saturating_sub(radius)..(x + radius + 1).min(profile.len());
            *peak = window.map(|i| profile[i]).fold(0.0, f64::max);
        }
        peaks.sort_unstable_by(f64::total_cmp);
        best = best.max(peaks[LINES / 4]);
    }
    // Dense icon texture or noise also creates short ridges, but not a regular comb.
    let background = profile.iter().sum::<f64>() / profile.len() as f64;
    if best < background + 0.14 {
        return 0.0;
    }
    ((best - 0.25) / 0.30).clamp(0.0, 1.0)
}

/// Measure grid geometry independently of the number, brightness and colour of items.
pub fn compute_regular_grid_score(frame: &BgraFrame) -> (f64, Option<String>) {
    if frame.width < 96 || frame.height < 96 {
        return (0.0, None);
    }

    let cols = separator_profile(frame, true);
    let rows = separator_profile(frame, false);
    let w = f64::from(frame.width);
    let h = f64::from(frame.height);
    let regular = separator_strength::<11>(&cols, w / 12.0, w / 24.0)
        .min(separator_strength::<11>(&rows, h / 12.0, h / 24.0));
    let quad = separator_strength::<23>(&cols, w / 24.0, w / 48.0).min(separator_strength::<23>(
        &rows,
        h / 24.0,
        h / 48.0,
    ));

    // The 12×8 grid is inset by half a cell on each side. Its pitch is 1/13
    // of the pane, with the first horizontal divider near 39% (42% for Maps).
    let dynamic = separator_strength::<11>(&cols, w / 13.0, w / 13.0).min(separator_strength::<7>(
        &rows,
        h / 13.0,
        h * 0.355,
    ));
    let (score, label) = if dynamic > regular.max(quad) {
        (dynamic, "Dynamic 12×8 grid tab (Tablets / Trials / Maps)")
    } else if quad >= regular {
        (quad, "Quad 24×24 stash grid")
    } else {
        (regular, "Regular 12×12 stash grid")
    };
    let reason = (score >= REGULAR_EMPTY_CLASSIFY_THRESHOLD)
        .then(|| format!("{label} detected ({:.0}%)", score * 100.0));
    (score, reason)
}

// ---------------------------------------------------------------------------
// Patch Scoring (Specialty Positive + Negative Class)
// ---------------------------------------------------------------------------

fn median_f64(vals: &mut [f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = vals.len() / 2;
    if vals.len() % 2 == 1 {
        vals[mid]
    } else {
        0.5 * (vals[mid - 1] + vals[mid])
    }
}

fn patch_error_adjusted(
    live: SampledPatch,
    target: &BackgroundPatchSig,
    gain: f64,
    bias: f64,
) -> f64 {
    let adj_r = (live.r * gain + bias).clamp(0.0, 255.0);
    let adj_g = (live.g * gain + bias).clamp(0.0, 255.0);
    let adj_b = (live.b * gain + bias).clamp(0.0, 255.0);
    let adj_l = (live.luma * gain + bias).clamp(0.0, 255.0);
    let adj_std = live.std * gain;
    let adj_grad = live.grad * gain;

    let dr = (adj_r - target.r).abs();
    let dg = (adj_g - target.g).abs();
    let db = (adj_b - target.b).abs();
    let dl = (adj_l - target.luma).abs();
    let ds = (adj_std - target.std).abs();
    let dgrad = (adj_grad - target.grad).abs();
    let chroma_rg = ((adj_r - adj_g) - (target.r - target.g)).abs();
    let chroma_gb = ((adj_g - adj_b) - (target.g - target.b)).abs();

    0.24 * (dr + dg + db)
        + 0.22 * dl
        + 0.20 * ds
        + 0.12 * dgrad
        + 0.22 * (chroma_rg + chroma_gb)
}

#[derive(Debug, Clone, Copy)]
struct OffsetScore {
    trimmed_error: f64,
    correlation: f64,
    grad_correlation: f64,
    similarity: f64,
    dx_norm: f64,
    dy_norm: f64,
}

fn compute_similarity(trimmed_err: f64, corr: f64) -> f64 {
    let err_score = (1.0 - trimmed_err / 24.0).clamp(0.0, 1.0);
    let corr_score = corr.clamp(0.0, 1.0);
    (0.55 * err_score + 0.45 * corr_score).clamp(0.0, 1.0)
}

/// Align sparse offset probes, live fingerprints and calibration crops using the
/// same bounded exposure model. The caller chooses how much occlusion to allow.
fn trimmed_patch_fit(
    sampled: &[(SampledPatch, &BackgroundPatchSig)],
    keep_ratio: f64,
) -> (f64, Vec<usize>) {
    let mut diffs = Vec::with_capacity(sampled.len());
    let mut ratios = Vec::with_capacity(sampled.len());
    for (s, sig) in sampled {
        diffs.push(sig.luma - s.luma);
        if s.luma >= 4.0 && sig.luma >= 4.0 {
            ratios.push(sig.luma / s.luma);
        }
    }
    let bias = median_f64(&mut diffs).clamp(EXPOSURE_OFFSET_MIN, EXPOSURE_OFFSET_MAX);
    let gain = if ratios.is_empty() {
        1.0
    } else {
        median_f64(&mut ratios).clamp(EXPOSURE_GAIN_MIN, EXPOSURE_GAIN_MAX)
    };
    let keep = ((sampled.len() as f64 * keep_ratio).ceil() as usize).clamp(1, sampled.len());
    let mut best_err = f64::INFINITY;
    let mut best_kept = Vec::with_capacity(keep);
    let mut errors = Vec::with_capacity(sampled.len());

    for (gain, bias, penalty) in [
        (1.0, 0.0, 0.0),
        (1.0, bias, 0.14 * bias.abs()),
        (gain, 0.0, 4.0 * (gain - 1.0).abs()),
    ] {
        errors.clear();
        for (idx, (s, sig)) in sampled.iter().enumerate() {
            errors.push((patch_error_adjusted(*s, sig, gain, bias), idx));
        }
        errors.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mean = errors[..keep].iter().map(|(e, _)| *e).sum::<f64>() / keep as f64 + penalty;
        if mean < best_err {
            best_err = mean;
            best_kept.clear();
            best_kept.extend(errors[..keep].iter().map(|(_, idx)| *idx));
        }
    }
    (best_err, best_kept)
}

/// Evaluates specialty `patches` against `frame` at normalized offset `(dx_norm, dy_norm)` using
/// bounded exposure alignment (`gain ∈ [0.75, 1.35]`, `offset ∈ [-30, +30]`), 60%-trimmed mean
/// error (immune to 35% item tooltip occlusion), affine-invariant cross-patch spatial correlation,
/// and structural edge/gradient correlation (`grad_correlation`).
fn score_patches_at_offset(
    frame: &BgraFrame,
    patches: &[BackgroundPatchSig],
    dx_norm: f64,
    dy_norm: f64,
) -> Option<OffsetScore> {
    if patches.is_empty() || frame.width < 64 || frame.height < 64 {
        return None;
    }

    let mut sampled: Vec<(SampledPatch, &BackgroundPatchSig)> = Vec::with_capacity(patches.len());
    let mut all_std_sum = 0.0;
    let mut all_lumas = Vec::with_capacity(patches.len());

    for sig in patches {
        let s = frame.sample_patch_offset(sig.nx, sig.ny, sig.nw, sig.nh, dx_norm, dy_norm);
        all_std_sum += s.std;
        all_lumas.push(s.luma);
        sampled.push((s, sig));
    }

    let all_mean_std = all_std_sum / (patches.len() as f64);
    let mean_all_luma = all_lumas.iter().sum::<f64>() / (patches.len() as f64);
    let cross_patch_var = all_lumas
        .iter()
        .map(|l| {
            let d = l - mean_all_luma;
            d * d
        })
        .sum::<f64>()
        / (patches.len() as f64);
    if all_mean_std < 2.0 && cross_patch_var.sqrt() < 2.0 {
        return Some(OffsetScore {
            trimmed_error: 60.0,
            correlation: 0.0,
            grad_correlation: 0.0,
            similarity: 0.0,
            dx_norm,
            dy_norm,
        });
    }

    let (trimmed_error, kept_indices) = trimmed_patch_fit(&sampled, TRIMMED_KEEP_RATIO);
    let keep = kept_indices.len();
    let mut live_lumas = Vec::with_capacity(keep);
    let mut ref_lumas = Vec::with_capacity(keep);
    let mut live_stds = Vec::with_capacity(keep);
    let mut ref_stds = Vec::with_capacity(keep);
    let mut live_grads = Vec::with_capacity(keep);
    let mut ref_grads = Vec::with_capacity(keep);
    let mut textured_kept = 0usize;
    let mut kept_std_sum = 0.0;

    for idx in kept_indices {
        let (s, sig) = sampled[idx];
        live_lumas.push(s.luma);
        ref_lumas.push(sig.luma);
        live_stds.push(s.std);
        ref_stds.push(sig.std);
        live_grads.push(s.grad);
        ref_grads.push(sig.grad);
        kept_std_sum += s.std;
        if s.std >= 0.75 || s.grad >= 0.35 {
            textured_kept += 1;
        }
    }

    let kept_mean_luma = live_lumas.iter().sum::<f64>() / (keep as f64);
    let kept_luma_std = (live_lumas
        .iter()
        .map(|l| {
            let d = l - kept_mean_luma;
            d * d
        })
        .sum::<f64>()
        / (keep as f64))
        .sqrt();
    let kept_mean_std = kept_std_sum / (keep as f64);

    if textured_kept * 2 < keep || kept_luma_std < 1.8 || kept_mean_std < 0.85 {
        return Some(OffsetScore {
            trimmed_error: trimmed_error + 30.0,
            correlation: 0.0,
            grad_correlation: 0.0,
            similarity: 0.0,
            dx_norm,
            dy_norm,
        });
    }

    let corr_luma = pearson_correlation(&live_lumas, &ref_lumas);
    let corr_std = pearson_correlation(&live_stds, &ref_stds);
    let corr_grad = pearson_correlation(&live_grads, &ref_grads);
    if corr_luma < 0.35 {
        return Some(OffsetScore {
            trimmed_error: trimmed_error + 12.0,
            correlation: corr_luma.max(0.0),
            grad_correlation: corr_grad,
            similarity: compute_similarity(trimmed_error + 12.0, corr_luma.max(0.0)),
            dx_norm,
            dy_norm,
        });
    }

    let correlation = 0.55 * corr_luma + 0.25 * corr_std + 0.20 * corr_grad;
    let similarity = compute_similarity(trimmed_error, correlation);

    Some(OffsetScore {
        trimmed_error,
        correlation,
        grad_correlation: corr_grad,
        similarity,
        dx_norm,
        dy_norm,
    })
}

/// Scores a negative-class fingerprint (empty 12×12, mixed 12×12, Map Tab, Gem Tab, Tablets, Trials,
/// or user-captured regular tab) without rejecting uniformly dark empty grids.
fn score_negative_patches(
    frame: &BgraFrame,
    patches: &[BackgroundPatchSig],
    dx_norm: f64,
    dy_norm: f64,
) -> f64 {
    if patches.is_empty() || frame.width < 64 || frame.height < 64 {
        return 0.0;
    }

    let mut errors = Vec::with_capacity(patches.len());
    let mut ref_lumas = Vec::with_capacity(patches.len());

    for sig in patches {
        let s = frame.sample_patch_offset(sig.nx, sig.ny, sig.nw, sig.nh, dx_norm, dy_norm);
        let e = patch_error_adjusted(s, sig, 1.0, 0.0);
        errors.push((e, s.luma, sig.luma));
        ref_lumas.push(sig.luma);
    }

    errors.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // Check whether reference itself has spatial structure (e.g. Map/Gem/Tablets/Trials header)
    let ref_mean = ref_lumas.iter().sum::<f64>() / (ref_lumas.len() as f64);
    let ref_std = (ref_lumas
        .iter()
        .map(|v| {
            let d = v - ref_mean;
            d * d
        })
        .sum::<f64>()
        / (ref_lumas.len() as f64))
        .sqrt();

    if ref_std >= 4.0 {
        let keep = (((errors.len() as f64) * 0.65).ceil() as usize).clamp(1, errors.len());
        let trimmed_err = errors[..keep].iter().map(|(e, _, _)| *e).sum::<f64>() / (keep as f64);
        let err_sim = (1.0 - trimmed_err / 20.0).clamp(0.0, 1.0);
        let mut kept_live = Vec::with_capacity(keep);
        let mut kept_ref = Vec::with_capacity(keep);
        for &(_, lv, rv) in &errors[..keep] {
            kept_live.push(lv);
            kept_ref.push(rv);
        }
        let corr = pearson_correlation(&kept_live, &kept_ref).clamp(0.0, 1.0);
        (0.60 * err_sim + 0.40 * corr).clamp(0.0, 1.0)
    } else {
        // Uniform dark empty regular grid: require 85% of patches to match tightly so a dark
        // item tooltip over a specialty tab (only ~35% dark) NEVER triggers empty-grid suppression!
        let keep = (((errors.len() as f64) * 0.85).ceil() as usize).clamp(1, errors.len());
        let trimmed_err = errors[..keep].iter().map(|(e, _, _)| *e).sum::<f64>() / (keep as f64);
        (1.0 - trimmed_err / 16.0).clamp(0.0, 1.0)
    }
}

/// Estimate translation using sparse samples before verifying the full patches. Keep the
/// same search radius for positive and negative fingerprints, including the Gem controls.
fn best_patch_offset(
    frame: &BgraFrame,
    patches: &[BackgroundPatchSig],
    keep_ratio: f64,
) -> (f64, f64) {
    let w = f64::from(frame.width);
    let h = f64::from(frame.height);
    let stride = ((w.min(h) / 150.0).round() as u32).max(2);
    let mut best = (0.0, 0.0, 0.0);
    for iy in -4..=4 {
        for ix in -4..=4 {
            let dx = f64::from(ix) * 0.008;
            let dy = f64::from(iy) * 0.008;
            let score = score_patches_in_subrect(
                frame,
                dx * w,
                dy * h,
                w,
                h,
                patches,
                1,
                stride,
                keep_ratio,
            );
            if score > best.0 {
                best = (score, dx, dy);
            }
        }
    }
    (best.1, best.2)
}

/// These premium tabs keep a fixed category bar even when the inventory is
/// empty, scrolled, or covered by a tooltip. Check the contrast of the icons
/// against the gaps between them at a single shared translation. The sample
/// grid is in hundredths of the pane, independent of resolution and DPI.
fn premium_tab_controls(frame: &BgraFrame) -> Option<(&'static str, f64)> {
    let strip = sample_luma_grid_rect(
        frame, 0.0, 0.0, f64::from(frame.width), 0.13 * f64::from(frame.height), 100, 13,
    );
    // The first row on Relic and Unique has nine buttons on the same pitch.
    // Socketables has only the five middle buttons. Require both outer pairs
    // to contribute even when part of the bar is obscured.
    const CATEGORIES: [usize; 9] = [10, 20, 30, 40, 50, 59, 69, 79, 89];
    for y in 3..=10 {
        for dx in 0..=6 {
            let column = |x: usize| {
                let i = y * 100 + x + dx - 3;
                (strip[i] + strip[i + 100] + strip[i + 200]) / 3.0
            };
            let hits = CATEGORIES.map(|x| {
                let icon = (column(x - 1) + column(x) + column(x + 1)) / 3.0;
                icon - (column(x - 5) + column(x + 5)) * 0.5 >= 17.0
            });
            let count = hits.iter().filter(|&&hit| hit).count();
            if count >= 7 && (hits[0] || hits[1]) && (hits[7] || hits[8]) {
                return Some(("Relic or Unique", count as f64 / 9.0));
            }
        }
    }

    // Life Flasks, Mana Flasks and Charms have narrow illuminated icons at
    // the left of each button, at a different pitch from Fragments or Gems.
    for y in 1..=7 {
        for dx in 0..=6 {
            let column = |x: usize| {
                let i = y * 100 + x + dx - 3;
                (strip[i] + strip[i + 100]) * 0.5
            };
            // Fragments also has three buttons. Its first icon occupies the
            // empty left margin of the narrower Flask filter bar.
            let first = column(19);
            if [19, 42, 66].into_iter().all(|x| {
                column(x) - (column(x - 3) + column(x + 3)) * 0.5 >= 32.0
            }) && (10..=15).all(|x| first - column(x) >= 30.0)
            {
                return Some(("Flask", 1.0));
            }
        }
    }
    None
}

/// The Gem stash has scrolling groups, so a 12×8 grid is not guaranteed. Verify
/// three quarters of its fixed controls together before considering specialty
/// backgrounds, which only need 60% of patches to tolerate an item tooltip.
fn gem_controls_score(frame: &BgraFrame) -> f64 {
    let registry = get_layout_registry();
    let Some(gem) = registry
        .negative_fingerprints
        .iter()
        .find(|n| n.key == "gem_tab")
    else {
        return 0.0;
    };
    let (dx, dy) = best_patch_offset(frame, &gem.patches, 0.80);
    let w = f64::from(frame.width);
    let h = f64::from(frame.height);
    let stride = if frame.width.min(frame.height) >= 900 {
        2
    } else {
        1
    };
    score_patches_in_subrect(frame, dx * w, dy * h, w, h, &gem.patches, 1, stride, 0.75)
}

fn evaluate_negative_fingerprints(
    frame: &BgraFrame,
    user_negatives: &[NegativeClassSample],
    dx_norm: f64,
    dy_norm: f64,
) -> (f64, Option<String>) {
    let reg = get_layout_registry();
    let mut best_score = 0.0_f64;
    let mut best_label: Option<String> = None;

    let base_offsets: &[(f64, f64)] = if dx_norm.abs() > 1e-6 || dy_norm.abs() > 1e-6 {
        &[(0.0, 0.0), (dx_norm, dy_norm)]
    } else {
        &[(0.0, 0.0)]
    };

    let mut ranked_neg: Vec<(f64, String, &[BackgroundPatchSig])> =
        Vec::with_capacity(reg.negative_fingerprints.len() + user_negatives.len());

    for neg in &reg.negative_fingerprints {
        if neg.patches.is_empty() {
            continue;
        }
        let mut neg_best = 0.0_f64;
        for &(ox, oy) in base_offsets {
            let sc = score_negative_patches(frame, &neg.patches, ox, oy);
            if sc > neg_best {
                neg_best = sc;
            }
        }
        if neg_best > best_score {
            best_score = neg_best;
            best_label = Some(neg.label.clone());
        }
        ranked_neg.push((neg_best, neg.label.clone(), &neg.patches));
    }

    for neg in user_negatives {
        if neg.patches.is_empty() {
            continue;
        }
        let mut neg_best = 0.0_f64;
        for &(ox, oy) in base_offsets {
            let sc = score_negative_patches(frame, &neg.patches, ox, oy);
            if sc > neg_best {
                neg_best = sc;
            }
        }
        let label = format!("Suppressed sample: {}", neg.label);
        if neg_best > best_score {
            best_score = neg_best;
            best_label = Some(label.clone());
        }
        ranked_neg.push((neg_best, label, &neg.patches));
    }

    // If not already a strong match at (0,0), probe tiny ±0.004 (~5px @ 4K) alignment jitter on the
    // top 2 negative templates so slightly misaligned empty/gem/map/regular tabs stay suppressed.
    if best_score < 0.72 && !ranked_neg.is_empty() {
        ranked_neg.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        const MICRO_NEG_OFFSETS: &[(f64, f64)] = &[
            (0.004, -0.004),
            (-0.004, 0.004),
            (0.004, 0.004),
            (-0.004, -0.004),
            (0.004, 0.0),
            (-0.004, 0.0),
            (0.0, 0.004),
            (0.0, -0.004),
        ];
        for (_, label, patches) in ranked_neg.iter().take(2) {
            for &(ox, oy) in MICRO_NEG_OFFSETS {
                let sc = score_negative_patches(frame, patches, ox, oy);
                if sc > best_score {
                    best_score = sc;
                    best_label = Some(label.clone());
                }
            }
        }
    }

    (best_score, best_label)
}

fn pearson_correlation(xs: &[f64], ys: &[f64]) -> f64 {
    if xs.len() != ys.len() || xs.len() < 2 {
        return 0.0;
    }
    let n = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom < 1e-6 {
        0.0
    } else {
        (num / denom).clamp(-1.0, 1.0)
    }
}

/// Detects the active highlighted sub-tab button inside tabs with sub-tab bars
/// (`Socketables` 5 square icon buttons, `Fragments` FRAGMENTS/TABLETS/TRIALS, `Breach` CATALYSTS/WOMBGIFTS)
/// and returns `(sub_tab_key, suppress_overlay)`.
pub fn detect_sub_tab_button_at_offset(
    frame: &BgraFrame,
    tab: &SpecialtyTabLayout,
    dx_norm: f64,
    dy_norm: f64,
) -> Option<(String, bool)> {
    if tab.sub_tab_buttons.is_empty() {
        return None;
    }

    let mut scored: Vec<(&str, bool, f64, f64)> = Vec::with_capacity(tab.sub_tab_buttons.len());
    for btn in &tab.sub_tab_buttons {
        let p = frame.sample_patch_offset(btn.nx, btn.ny, btn.nw, btn.nh, dx_norm, dy_norm);
        // Active PoE 2 sub-tab button exhibits brighter warm bronze/gold/orange border & interior glow
        let warmth = (p.r * 0.65 + p.g * 0.35) - p.b;
        let highlight_score = p.luma * 0.65 + warmth * 1.60;
        scored.push((btn.sub_tab_key.as_str(), btn.suppress_overlay, highlight_score, p.luma));
    }

    // If a huge bright tooltip covers the entire button bar, skip sub-tab detection
    if scored.iter().all(|(_, _, _, l)| *l > 125.0) {
        return None;
    }

    let mut sorted_scores: Vec<f64> = scored.iter().map(|(_, _, s, _)| *s).collect();
    sorted_scores.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let baseline = if sorted_scores.len() == 2 {
        sorted_scores[0]
    } else {
        sorted_scores[sorted_scores.len() / 2]
    };

    let best = scored
        .iter()
        .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))?;

    if best.2 - baseline >= 2.0 {
        Some((best.0.to_string(), best.1))
    } else {
        None
    }
}

/// Verify the actual slot frames independently of the background fingerprint. An edge
/// needs a consistent light-to-dark (or reverse) change along most of its length.
/// Pool votes at the same displacement across slots so random item edges, text and
/// regular grids can't each pick their own best alignment. Require both axes.
fn slot_frame_support(frame: &BgraFrame, slots: &[SpecialtySlotDef], dx: f64, dy: f64) -> f64 {
    if slots.is_empty() {
        return 0.0;
    }
    let w = f64::from(frame.width);
    let h = f64::from(frame.height);
    let mut hits = [[0usize; 11]; 4];
    for slot in slots {
        let x = (slot.nx + dx) * w;
        let y = (slot.ny + dy) * h;
        let sw = slot.nw * w;
        let sh = slot.nh * h;
        let sides = [
            (x, y, sh, w),
            (x + sw, y, sh, w),
            (y, x, sw, h),
            (y + sh, x, sw, h),
        ];
        for (side, (edge, start, length, axis)) in sides.into_iter().enumerate() {
            let vertical = side < 2;
            let across = if vertical { h } else { w };
            let samples: [u32; 7] = std::array::from_fn(|i| {
                (start + length * (i + 2) as f64 / 10.0).clamp(0.0, across - 1.0) as u32
            });
            // Search ±5 px at 1080p, scaling with pane size and Windows DPI.
            let step = axis / 630.0;
            let delta = (2.0 * step).round().max(1.0) as u32;
            for (i, count) in hits[side].iter_mut().enumerate() {
                let pos = (edge + (i as f64 - 5.0) * step).round();
                if pos < 0.0 || pos + f64::from(delta) >= axis {
                    continue;
                }
                let pos = pos as u32;
                let mut vote = 0i32;
                for t in samples {
                    let diff = if vertical {
                        frame.pixel_luma(pos, t) - frame.pixel_luma(pos + delta, t)
                    } else {
                        frame.pixel_luma(t, pos) - frame.pixel_luma(t, pos + delta)
                    };
                    vote += i32::from(diff > 9.0) - i32::from(diff < -9.0);
                }
                *count += usize::from(vote.abs() >= 5);
            }
        }
    }
    let [left, right, top, bottom] = hits.map(|v| v.into_iter().max().unwrap_or(0));
    (left + right).min(top + bottom) as f64 / (2 * slots.len()) as f64
}

struct TabCandidateEval<'a> {
    tab: &'a SpecialtyTabLayout,
    sub_tab_hint: Option<String>,
    patches: &'a [BackgroundPatchSig],
    used_custom: bool,
    best_score: OffsetScore,
}

impl TabCandidateEval<'_> {
    fn slot_support(&self, frame: &BgraFrame, button: Option<&str>) -> f64 {
        let sub = self.sub_tab_hint.as_deref().or(button);
        let layout = self.tab.sub_tabs.iter().find(|s| {
            !s.suppress_overlay && sub.is_none_or(|key| key == s.sub_tab_key)
        });
        layout.map_or(0.0, |s| {
            slot_frame_support(
                frame,
                &s.slots,
                self.best_score.dx_norm,
                self.best_score.dy_norm,
            )
        })
    }
}

fn evaluate_tab_at_offsets<'a>(
    frame: &BgraFrame,
    tab: &'a SpecialtyTabLayout,
    sub_tab_hint: Option<String>,
    patches: &'a [BackgroundPatchSig],
    used_custom: bool,
    offsets: &[(f64, f64)],
) -> Option<TabCandidateEval<'a>> {
    let mut best: Option<OffsetScore> = None;
    for &(dx, dy) in offsets {
        if let Some(sc) = score_patches_at_offset(frame, patches, dx, dy) {
            let replace = best
                .as_ref()
                .map(|cur| {
                    sc.similarity > cur.similarity + 1e-6
                        || ((sc.similarity - cur.similarity).abs() <= 1e-6
                            && sc.trimmed_error < cur.trimmed_error)
                })
                .unwrap_or(true);
            if replace {
                best = Some(sc);
            }
        }
    }
    best.map(|best_score| TabCandidateEval {
        tab,
        sub_tab_hint,
        patches,
        used_custom,
        best_score,
    })
}

/// Full visual match evaluator with 4-layer Regular/Empty suppression:
/// 1. Whole-frame black/flat screening,
/// 2. Regular 12×12 / 24×24 / Lower 12×8 Grid Periodicity Detector,
/// 3. Built-in (6 `empty-examples/`) + SQLite user Negative Fingerprints,
/// 4. Per-sub-tab specialty matching (unlocking all 5 Socketables sub-tabs + Ritual + Fragments)
///    with margin-over-negative gating and `suppress_overlay` sub-tab gating (`Tablets`/`Trials`/`Wombgifts`).
pub fn match_stash_frame_detailed(
    frame: &BgraFrame,
    custom_fingerprints: &HashMap<String, Vec<BackgroundPatchSig>>,
    user_negatives: &[NegativeClassSample],
    seed_offset: (f64, f64),
) -> MatchEvaluation {
    let frame_stats = analyze_frame_stats(frame);
    if frame_stats.is_black_frame || frame.width < 64 || frame.height < 64 {
        return MatchEvaluation {
            matched: None,
            frame_classification: "non_stash".to_string(),
            regular_empty_score: 0.0,
            regular_grid_score: 0.0,
            negative_fp_score: 0.0,
            suppression_reason: None,
            best_offset_norm: (0.0, 0.0),
            candidates: Vec::new(),
            frame_stats,
        };
    }

    // Layer 1 + Layer 2: Regular grid periodicity & negative-class fingerprints
    let (regular_grid_score, grid_reason) = compute_regular_grid_score(frame);
    let grid_detected = regular_grid_score >= REGULAR_GRID_HARD_REJECT;
    let premium = if grid_detected { None } else { premium_tab_controls(frame) };
    let gem_score = if grid_detected || premium.is_some() {
        0.0
    } else {
        gem_controls_score(frame)
    };
    if grid_detected || premium.is_some() || gem_score >= GEM_CONTROLS_HARD_REJECT {
        let (label, controls_score) = premium.unwrap_or(("Gem", gem_score));
        return MatchEvaluation {
            matched: None,
            frame_classification: "regular_empty".to_string(),
            regular_empty_score: regular_grid_score.max(controls_score),
            regular_grid_score,
            negative_fp_score: controls_score,
            suppression_reason: if grid_detected {
                grid_reason
            } else {
                Some(format!("{label} tab controls detected"))
            },
            best_offset_norm: (0.0, 0.0),
            candidates: Vec::new(),
            frame_stats,
        };
    }
    let (negative_fp_score, neg_fp_label) =
        evaluate_negative_fingerprints(frame, user_negatives, seed_offset.0, seed_offset.1);
    let (negative_fp_score, neg_fp_label) = if gem_score > negative_fp_score {
        (gem_score, Some("Gem tab controls".to_string()))
    } else {
        (negative_fp_score, neg_fp_label)
    };
    let mut regular_empty_score = regular_grid_score.max(negative_fp_score);

    // No specialty score can clear this negative margin, even after offset refinement.
    if frame_stats.is_flat_frame || regular_empty_score + REGULAR_MARGIN_THRESHOLD > 1.0 {
        let is_reg = regular_empty_score >= REGULAR_EMPTY_CLASSIFY_THRESHOLD;
        return MatchEvaluation {
            matched: None,
            frame_classification: if is_reg {
                "regular_empty".to_string()
            } else {
                "non_stash".to_string()
            },
            regular_empty_score,
            regular_grid_score,
            negative_fp_score,
            suppression_reason: if is_reg {
                grid_reason.or(neg_fp_label)
            } else {
                None
            },
            best_offset_norm: (0.0, 0.0),
            candidates: Vec::new(),
            frame_stats,
        };
    }

    let reg = get_layout_registry();
    let fast_offsets: Vec<(f64, f64)> = if seed_offset.0.abs() > 1e-6 || seed_offset.1.abs() > 1e-6
    {
        vec![seed_offset, (0.0, 0.0)]
    } else {
        vec![(0.0, 0.0)]
    };

    let mut evals: Vec<TabCandidateEval<'_>> = Vec::new();
    for tab in &reg.tabs {
        if tab.layout_kind != "specialty" {
            continue;
        }
        let custom_opt = custom_fingerprints
            .get(&tab.tab_key)
            .filter(|p| !p.is_empty());

        // Keep all sub-tabs until alignment. A translation can make a different
        // Socketables background win at (0, 0) even with the right parent tab.
        if let Some(custom) = custom_opt {
            evals.extend(evaluate_tab_at_offsets(
                frame,
                tab,
                None,
                custom,
                true,
                &fast_offsets,
            ));
        }
        if tab
            .sub_tabs
            .iter()
            .any(|s| !s.fingerprint_patches.is_empty())
        {
            for sub in &tab.sub_tabs {
                if !sub.fingerprint_patches.is_empty() && !sub.suppress_overlay {
                    evals.extend(evaluate_tab_at_offsets(
                        frame,
                        tab,
                        Some(sub.sub_tab_key.clone()),
                        &sub.fingerprint_patches,
                        false,
                        &fast_offsets,
                    ));
                }
            }
        } else if tab.measured_from_screenshot {
            evals.extend(evaluate_tab_at_offsets(
                frame,
                tab,
                None,
                &tab.fingerprint_patches,
                false,
                &fast_offsets,
            ));
        }
    }

    evals.sort_by(|a, b| b.best_score.similarity.total_cmp(&a.best_score.similarity));

    // Fast-path early exit when seed/(0,0) already clears confident match & beats negative class
    let fast_support = evals.first().and_then(|top| {
        let margin_ok = evals
            .get(1)
            .map(|sec| top.best_score.similarity - sec.best_score.similarity >= 0.05)
            .unwrap_or(true);
        let confident = top.best_score.similarity >= 0.86
            && top.best_score.grad_correlation >= COLD_OPEN_MIN_GRAD_CORRELATION
            && top.best_score.trimmed_error <= 8.0
            && top.best_score.correlation >= 0.65
            && top.best_score.similarity >= regular_empty_score + REGULAR_MARGIN_THRESHOLD
            && margin_ok;
        confident
            .then(|| top.slot_support(frame, None))
            .filter(|&support| support >= MIN_SLOT_SUPPORT)
    });

    if fast_support.is_none() {
        for ev in &mut evals {
            let (dx, dy) = best_patch_offset(frame, ev.patches, TRIMMED_KEEP_RATIO);
            if let Some(score) = score_patches_at_offset(frame, ev.patches, dx, dy) {
                if score.similarity > ev.best_score.similarity {
                    ev.best_score = score;
                }
            }
        }
        evals.sort_by(|a, b| b.best_score.similarity.total_cmp(&a.best_score.similarity));
        for ev in evals.iter_mut().take(3) {
            let coarse = ev.best_score;
            for &(fx, fy) in FINE_OFFSET_DELTAS {
                if let Some(score) = score_patches_at_offset(
                    frame,
                    ev.patches,
                    coarse.dx_norm + fx,
                    coarse.dy_norm + fy,
                ) {
                    if score.similarity > ev.best_score.similarity {
                        ev.best_score = score;
                    }
                }
            }
        }
        evals.sort_by(|a, b| b.best_score.similarity.total_cmp(&a.best_score.similarity));
    }
    // A custom capture describes the parent tab only. Keep a reliable built-in
    // sub-tab identity even when the custom background wins.
    let mut support = fast_support;
    if !custom_fingerprints.is_empty() {
        support = None;
        for i in 0..evals.len() {
            if !evals[i].used_custom {
                continue;
            }
            let custom = &evals[i];
            if let Some(builtin) = evals.iter().find(|ev| {
                !ev.used_custom
                    && ev.tab.tab_key == custom.tab.tab_key
                    && ev.best_score.similarity >= ACTIVE_SIMILARITY_THRESHOLD
            }) {
                evals[i].sub_tab_hint = builtin.sub_tab_hint.clone();
            }
        }
    }
    // Several Socketables pages share the same background. Resolve near ties using
    // the slot pattern before collapsing candidates to one per parent tab.
    if let Some(first) = evals.first().filter(|ev| ev.sub_tab_hint.is_some()) {
        let mut best_index = 0;
        for (i, other) in evals.iter().enumerate().skip(1) {
            if first.best_score.similarity - other.best_score.similarity > 0.08 {
                break;
            }
            if first.tab.tab_key != other.tab.tab_key
                || first.sub_tab_hint == other.sub_tab_hint
                || other.best_score.similarity < ACTIVE_SIMILARITY_THRESHOLD
            {
                continue;
            }
            let current = support.get_or_insert_with(|| first.slot_support(frame, None));
            let alternative = other.slot_support(frame, None);
            if alternative > *current + 0.12 {
                *current = alternative;
                best_index = i;
            }
        }
        if best_index != 0 {
            evals.swap(0, best_index);
        }
    }
    let mut seen_tabs = std::collections::HashSet::new();
    evals.retain(|ev| seen_tabs.insert(&ev.tab.tab_key));

    let candidates: Vec<TabMatchCandidate> = evals
        .iter()
        .map(|ev| TabMatchCandidate {
            tab_key: ev.tab.tab_key.clone(),
            tab_name: ev.tab.display_name.clone(),
            similarity: ev.best_score.similarity,
            trimmed_error: ev.best_score.trimmed_error,
            correlation: ev.best_score.correlation,
            used_custom_fingerprint: ev.used_custom,
            offset_dx_px: (ev.best_score.dx_norm * f64::from(frame.width)).round() as i32,
            offset_dy_px: (ev.best_score.dy_norm * f64::from(frame.height)).round() as i32,
        })
        .collect();

    let build_suppressed_reason = |reg_score: f64| -> Option<String> {
        if let Some(r) = grid_reason.clone() {
            if regular_grid_score >= negative_fp_score {
                return Some(r);
            }
        }
        if let Some(lbl) = neg_fp_label.clone() {
            if negative_fp_score >= REGULAR_EMPTY_CLASSIFY_THRESHOLD {
                return Some(format!(
                    "Matched suppressed class: {lbl} ({:.0}%)",
                    negative_fp_score * 100.0
                ));
            }
        }
        if reg_score >= REGULAR_EMPTY_CLASSIFY_THRESHOLD {
            Some(format!(
                "Regular / Empty stash detected ({:.0}%)",
                reg_score * 100.0
            ))
        } else {
            None
        }
    };

    let Some(winner) = evals.first() else {
        let is_reg = regular_empty_score >= REGULAR_EMPTY_CLASSIFY_THRESHOLD;
        return MatchEvaluation {
            matched: None,
            frame_classification: if is_reg {
                "regular_empty".to_string()
            } else {
                "non_stash".to_string()
            },
            regular_empty_score,
            regular_grid_score,
            negative_fp_score,
            suppression_reason: if is_reg {
                build_suppressed_reason(regular_empty_score)
            } else {
                None
            },
            best_offset_norm: (0.0, 0.0),
            candidates,
            frame_stats,
        };
    };

    let best = winner.best_score;
    let second_sim = evals.get(1).map(|e| e.best_score.similarity).unwrap_or(0.0);

    // Re-evaluate negative fingerprints at winning offset too so shifted regular tabs can't sneak through
    let (neg_at_best, neg_best_lbl) = if best.dx_norm == 0.0 && best.dy_norm == 0.0
        || (best.dx_norm, best.dy_norm) == seed_offset
    {
        (negative_fp_score, None)
    } else {
        evaluate_negative_fingerprints(frame, user_negatives, best.dx_norm, best.dy_norm)
    };
    let final_neg_fp = negative_fp_score.max(neg_at_best);
    regular_empty_score = regular_grid_score.max(final_neg_fp);

    let beats_regular = best.similarity >= regular_empty_score + REGULAR_MARGIN_THRESHOLD;

    let passes_gate = best.trimmed_error <= MAX_TRIMMED_MATCH_ERROR
        && best.correlation >= MIN_SPATIAL_CORRELATION
        && best.grad_correlation >= MIN_GRAD_CORRELATION
        && best.similarity >= ACTIVE_SIMILARITY_THRESHOLD
        && best.similarity - second_sim >= MIN_TAB_MARGIN
        && beats_regular;

    if !passes_gate {
        let is_reg = regular_empty_score >= REGULAR_EMPTY_CLASSIFY_THRESHOLD;
        let reason = if is_reg {
            if regular_grid_score >= final_neg_fp {
                grid_reason.or_else(|| {
                    Some(format!(
                        "Regular stash grid detected ({:.0}%)",
                        regular_grid_score * 100.0
                    ))
                })
            } else {
                let lbl = neg_best_lbl
                    .or(neg_fp_label)
                    .unwrap_or_else(|| "Regular / Empty Stash".to_string());
                Some(format!(
                    "Suppressed ({lbl}, {:.0}% vs specialty {:.0}%)",
                    final_neg_fp * 100.0,
                    best.similarity * 100.0
                ))
            }
        } else {
            None
        };
        return MatchEvaluation {
            matched: None,
            frame_classification: if is_reg {
                "regular_empty".to_string()
            } else {
                "non_stash".to_string()
            },
            regular_empty_score,
            regular_grid_score,
            negative_fp_score: final_neg_fp,
            suppression_reason: reason,
            best_offset_norm: (0.0, 0.0),
            candidates,
            frame_stats,
        };
    }

    // Layer 3B: Sub-tab detection + `suppress_overlay` gating (e.g. Tablets / Trials / Wombgifts)
    let btn_detect = if !winner.tab.sub_tab_buttons.is_empty() {
        detect_sub_tab_button_at_offset(frame, winner.tab, best.dx_norm, best.dy_norm)
    } else {
        None
    };

    if let Some((sub_key, true)) = &btn_detect {
        let suppressed_score = regular_empty_score.max(0.88);
        return MatchEvaluation {
            matched: None,
            frame_classification: "regular_empty".to_string(),
            regular_empty_score: suppressed_score,
            regular_grid_score,
            negative_fp_score: final_neg_fp,
            suppression_reason: Some(format!(
                "Dynamic sub-tab '{}/{}' (no fixed slots — overlay hidden)",
                winner.tab.display_name,
                sub_key.to_ascii_uppercase()
            )),
            best_offset_norm: (best.dx_norm, best.dy_norm),
            candidates,
            frame_stats,
        };
    }

    let slot_support = support.unwrap_or_else(|| {
        winner.slot_support(frame, btn_detect.as_ref().map(|(key, _)| key.as_str()))
    });
    if slot_support < MIN_SLOT_SUPPORT {
        return MatchEvaluation {
            matched: None,
            frame_classification: "non_stash".to_string(),
            regular_empty_score,
            regular_grid_score,
            negative_fp_score: final_neg_fp,
            suppression_reason: Some("Could not verify the expected slot layout".to_string()),
            best_offset_norm: (0.0, 0.0),
            candidates,
            frame_stats,
        };
    }

    let sub_tab_key = winner
        .sub_tab_hint
        .clone()
        .or_else(|| btn_detect.map(|(k, _)| k));

    let matched = VisualTabMatch {
        tab_key: winner.tab.tab_key.clone(),
        sub_tab_key,
        trimmed_error: best.trimmed_error,
        correlation: best.correlation,
        grad_correlation: best.grad_correlation,
        slot_support,
        confidence: best.similarity,
        offset_dx_px: (best.dx_norm * f64::from(frame.width)).round() as i32,
        offset_dy_px: (best.dy_norm * f64::from(frame.height)).round() as i32,
        used_custom_fingerprint: winner.used_custom,
    };

    MatchEvaluation {
        matched: Some(matched),
        frame_classification: "specialty".to_string(),
        regular_empty_score,
        regular_grid_score,
        negative_fp_score: final_neg_fp,
        suppression_reason: None,
        best_offset_norm: (best.dx_norm, best.dy_norm),
        candidates,
        frame_stats,
    }
}

/// Convenience wrapper matching against built-in `data/stash_tab_layouts.json` fingerprints.
#[cfg(test)]
pub fn match_stash_frame(frame: &BgraFrame) -> Option<VisualTabMatch> {
    let empty = HashMap::new();
    match_stash_frame_detailed(frame, &empty, &[], (0.0, 0.0)).matched
}

// ---------------------------------------------------------------------------
// Fast Coarse-to-Fine Auto-Calibration Engine (Pure Testable Core + Async Tauri Entry)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AutoCalibrationLocked {
    pub matched_tab_key: String,
    pub matched_tab_name: String,
    pub matched_sub_tab_key: Option<String>,
    pub similarity: f64,
    pub pane_x_px: f64,
    pub pane_y_px: f64,
    pub pane_w_px: f64,
    pub pane_h_px: f64,
    pub thumbnail_data_url: Option<String>,
}

/// Evaluates a patch list directly inside a sub-rectangle `(rx, ry, rw, rh)` of `region`
/// without allocating a cropped frame buffer (used in the coarse-to-fine Auto-Calibration search).
#[allow(clippy::too_many_arguments)]
fn score_patches_in_subrect(
    region: &BgraFrame,
    rx: f64,
    ry: f64,
    rw: f64,
    rh: f64,
    patches: &[BackgroundPatchSig],
    patch_step: usize,
    pixel_stride: u32,
    keep_ratio: f64,
) -> f64 {
    if patches.is_empty() {
        return 0.0;
    }

    let step = patch_step.max(1);
    let mut sampled: Vec<(SampledPatch, &BackgroundPatchSig)> =
        Vec::with_capacity(patches.len().div_ceil(step));
    let mut std_sum = 0.0;

    for sig in patches.iter().step_by(step) {
        let s = region.sample_patch_in_subrect(
            rx,
            ry,
            rw,
            rh,
            sig.nx,
            sig.ny,
            sig.nw,
            sig.nh,
            pixel_stride,
        );
        std_sum += s.std;
        sampled.push((s, sig));
    }

    if sampled.len() < 4 || (std_sum / sampled.len() as f64) < 1.5 {
        return 0.0;
    }

    let (best_err, best_kept) = trimmed_patch_fit(&sampled, keep_ratio);
    let keep = best_kept.len();
    let mut ll = Vec::with_capacity(keep);
    let mut rl = Vec::with_capacity(keep);
    let mut ls = Vec::with_capacity(keep);
    let mut rs = Vec::with_capacity(keep);
    for idx in best_kept {
        ll.push(sampled[idx].0.luma);
        rl.push(sampled[idx].1.luma);
        ls.push(sampled[idx].0.std);
        rs.push(sampled[idx].1.std);
    }
    let corr_l = pearson_correlation(&ll, &rl);
    if corr_l < 0.30 {
        return 0.0;
    }
    let corr_s = pearson_correlation(&ls, &rs).clamp(0.0, 1.0);
    compute_similarity(best_err, 0.72 * corr_l + 0.28 * corr_s)
}

/// Pure coarse-to-fine live Auto-Calibration core operating on a read-only capture of the
/// left portion of PoE 2's client area. Searches scale `0.90..=1.10` and `(x, y)` shift `±6%`
/// of `client_h` down to `±1px` around the canonical height-proportional anchor, then verifies
/// strictly with the full 4-layer detector (rejecting black frames, empty/regular grids, and
/// `< 0.72` confidence).
#[allow(clippy::too_many_arguments)]
pub fn auto_calibrate_from_region(
    region: &BgraFrame,
    client_w: u32,
    client_h: u32,
    region_origin_x: u32,
    region_origin_y: u32,
    custom_fingerprints: &HashMap<String, Vec<BackgroundPatchSig>>,
    user_negatives: &[NegativeClassSample],
) -> Result<AutoCalibrationLocked, String> {
    let region_stats = analyze_frame_stats(region);
    if region_stats.is_black_frame {
        return Err("Black frame — switch PoE 2 to Windowed Fullscreen before Auto-Calibrating.".to_string());
    }

    let reg = get_layout_registry();
    let ch = f64::from(client_h.max(480));
    let cw = f64::from(client_w.max(640));

    // Collect every specialty patch template (including all 5 Socketables sub-tabs + custom overrides)
    struct PatchTemplate<'a> {
        tab_key: &'a str,
        patches: &'a [BackgroundPatchSig],
    }
    let mut templates: Vec<PatchTemplate<'_>> = Vec::new();
    for tab in &reg.tabs {
        if tab.layout_kind != "specialty" {
            continue;
        }
        if let Some(custom) = custom_fingerprints.get(&tab.tab_key).filter(|p| !p.is_empty()) {
            templates.push(PatchTemplate {
                tab_key: &tab.tab_key,
                patches: custom,
            });
        }
        let has_sub = tab
            .sub_tabs
            .iter()
            .any(|st| !st.fingerprint_patches.is_empty());
        if has_sub {
            for st in &tab.sub_tabs {
                if !st.fingerprint_patches.is_empty() {
                    templates.push(PatchTemplate {
                        tab_key: &tab.tab_key,
                        patches: &st.fingerprint_patches,
                    });
                }
            }
        } else if !tab.fingerprint_patches.is_empty() {
            templates.push(PatchTemplate {
                tab_key: &tab.tab_key,
                patches: &tab.fingerprint_patches,
            });
        }
    }

    if templates.is_empty() {
        return Err("No specialty stash templates available for Auto-Calibration.".to_string());
    }

    // Height-proportional canonical starting anchor inside `region` coordinates
    let base_side = CANONICAL_NORM_H_BY_H * ch;
    let base_x = CANONICAL_NORM_X_BY_H * ch - f64::from(region_origin_x);
    let base_y = CANONICAL_NORM_Y_BY_H * ch - f64::from(region_origin_y);
    let max_shift = 0.06 * ch;
    let coarse_step = (0.015 * ch).max(6.0);
    let coarse_pixel_stride = ((base_side / 180.0).round() as u32).clamp(2, 6);

    // Stage 1: Coarse scale (0.90..=1.10) x shift (±6% H) grid
    let scales = [0.90_f64, 0.94, 0.98, 1.00, 1.02, 1.06, 1.10];
    let mut seeds: Vec<(f64, usize, f64, f64, f64)> = Vec::new();

    for &scale in &scales {
        let side = base_side * scale;
        if side < 96.0 || side > f64::from(region.width) || side > f64::from(region.height) {
            continue;
        }
        let mut dy = -max_shift;
        while dy <= max_shift + 0.5 {
            let ry = base_y + dy;
            if ry >= 0.0 && ry + side <= f64::from(region.height) {
                let mut dx = -max_shift;
                while dx <= max_shift + 0.5 {
                    let rx = base_x + dx;
                    if rx >= 0.0 && rx + side <= f64::from(region.width) {
                        for (t_idx, tpl) in templates.iter().enumerate() {
                            let s = score_patches_in_subrect(
                                region,
                                rx,
                                ry,
                                side,
                                side,
                                tpl.patches,
                                2,
                                coarse_pixel_stride,
                                TRIMMED_KEEP_RATIO,
                            );
                            if s >= 0.42 {
                                seeds.push((s, t_idx, rx, ry, side));
                            }
                        }
                    }
                    dx += coarse_step;
                }
            }
            dy += coarse_step;
        }
    }

    // Always include the exact canonical default rect as a fallback seed
    for (t_idx, tpl) in templates.iter().enumerate() {
        if base_x >= 0.0
            && base_y >= 0.0
            && base_x + base_side <= f64::from(region.width)
            && base_y + base_side <= f64::from(region.height)
        {
            let s = score_patches_in_subrect(
                region,
                base_x,
                base_y,
                base_side,
                base_side,
                tpl.patches,
                1,
                coarse_pixel_stride,
                TRIMMED_KEEP_RATIO,
            );
            seeds.push((s, t_idx, base_x, base_y, base_side));
        }
    }

    seeds.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    // Deduplicate top seeds spatially so we explore diverse candidates in Stage 2
    let mut top_seeds: Vec<(f64, usize, f64, f64, f64)> = Vec::new();
    for cand in seeds {
        let too_close = top_seeds.iter().any(|s| {
            s.1 == cand.1
                && (s.2 - cand.2).abs() < coarse_step * 0.8
                && (s.3 - cand.3).abs() < coarse_step * 0.8
                && (s.4 - cand.4).abs() < base_side * 0.025
        });
        if !too_close {
            top_seeds.push(cand);
            if top_seeds.len() >= 10 {
                break;
            }
        }
    }

    if top_seeds.is_empty() {
        return Err(
            "No PoE 2 specialty stash tab found in the left screen region. Open any specialty stash tab (Currency, Abyss, Fragments, Essence, Breach, Delirium, Ritual, Expedition, or Socketables) and try again."
                .to_string(),
        );
    }

    // Stage 2: Medium-to-fine coordinate descent (8px -> 4px -> 2px -> 1px) on full 24 patches
    let fine_pixel_stride = ((base_side / 360.0).round() as u32).clamp(1, 3);
    let mut best_overall: Option<(f64, usize, f64, f64, f64, f64)> = None;

    for &(_, t_idx, init_x, init_y, init_side) in &top_seeds {
        let patches = templates[t_idx].patches;
        let mut rx = init_x;
        let mut ry = init_y;
        let mut rw = init_side;
        let mut rh = init_side;

        let eval_rect = |x: f64, y: f64, w: f64, h: f64| -> f64 {
            if x < 0.0
                || y < 0.0
                || x + w > f64::from(region.width)
                || y + h > f64::from(region.height)
            {
                return 0.0;
            }
            score_patches_in_subrect(region, x, y, w, h, patches, 1, fine_pixel_stride, 0.88)
        };

        let mut cur = eval_rect(rx, ry, rw, rh);
        let steps = [
            (coarse_step * 0.5).max(8.0),
            4.0,
            2.0,
            1.0,
        ];
        for step in steps {
            let mut improved = true;
            let mut iters = 0;
            while improved && iters < 8 {
                improved = false;
                iters += 1;

                // Try translation moves (8-neighborhood) + uniform scale moves
                let moves: [(f64, f64, f64, f64); 10] = [
                    (-step, 0.0, 0.0, 0.0),
                    (step, 0.0, 0.0, 0.0),
                    (0.0, -step, 0.0, 0.0),
                    (0.0, step, 0.0, 0.0),
                    (-step, -step, 0.0, 0.0),
                    (step, -step, 0.0, 0.0),
                    (-step, step, 0.0, 0.0),
                    (step, step, 0.0, 0.0),
                    (-step * 0.5, -step * 0.5, step, step),
                    (step * 0.5, step * 0.5, -step, -step),
                ];

                let mut best_local = (cur, rx, ry, rw, rh);
                for (dx, dy, dw, dh) in moves {
                    let nx = rx + dx;
                    let ny = ry + dy;
                    let nw = rw + dw;
                    let nh = rh + dh;
                    if nw < base_side * 0.88 || nw > base_side * 1.12 {
                        continue;
                    }
                    let sc = eval_rect(nx, ny, nw, nh);
                    if sc > best_local.0 + 1e-5 {
                        best_local = (sc, nx, ny, nw, nh);
                    }
                }
                if best_local.0 > cur + 1e-5 {
                    cur = best_local.0;
                    rx = best_local.1;
                    ry = best_local.2;
                    rw = best_local.3;
                    rh = best_local.4;
                    improved = true;
                }
            }
        }

        // Final 1px aspect micro-polish (±3px independent W/H within 1.5% square ratio)
        for &(dw, dh) in &[(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            let nw = rw + dw;
            let nh = rh + dh;
            let aspect = nw / nh.max(1.0);
            if !(0.985..=1.015).contains(&aspect) {
                continue;
            }
            let sc = eval_rect(rx, ry, nw, nh);
            if sc > cur + 1e-5 {
                cur = sc;
                rw = nw;
                rh = nh;
            }
        }

        let replace = best_overall
            .as_ref()
            .map(|b| cur > b.0)
            .unwrap_or(true);
        if replace {
            best_overall = Some((cur, t_idx, rx, ry, rw, rh));
        }
    }

    let (refined_score, best_t_idx, rx, ry, rw, rh) = best_overall.ok_or_else(|| {
        "Auto-Calibration could not converge on a PoE 2 specialty stash pane.".to_string()
    })?;

    // The live matcher can discard 40% of a frame for tooltips. Do not let that
    // looser fit rescue a bad crop after searching thousands of rectangles.
    if refined_score < AUTO_CALIBRATE_MIN_CROP_SCORE {
        return Err("Auto-Calibration requires an unobstructed specialty stash tab. Open one and try again.".to_string());
    }

    // Stage 3: Strict Verification on the exact cropped candidate pane (FULL 4-layer detector!)
    let crop_x = rx.round().max(0.0) as u32;
    let crop_y = ry.round().max(0.0) as u32;
    let crop_w = rw.round().max(64.0) as u32;
    let crop_h = rh.round().max(64.0) as u32;
    let cropped = region
        .crop(crop_x, crop_y, crop_w, crop_h)
        .ok_or_else(|| "Locked Auto-Calibration rectangle fell outside capture bounds.".to_string())?;

    let verify = match_stash_frame_detailed(&cropped, custom_fingerprints, user_negatives, (0.0, 0.0));
    if verify.frame_classification == "regular_empty" {
        return Err(format!(
            "Auto-Calibrate refused to lock onto a Regular / Empty / Dynamic stash tab ({}). Open a specialty tab (Currency, Abyss, Essence, Fragments, Breach, Delirium, Ritual, Expedition, or Socketables) and try again.",
            verify
                .suppression_reason
                .unwrap_or_else(|| "regular stash grid".to_string())
        ));
    }

    let matched = verify.matched.ok_or_else(|| {
        let best_sim = verify
            .candidates
            .first()
            .map(|c| c.similarity * 100.0)
            .unwrap_or(0.0);
        format!(
            "No PoE 2 specialty stash tab verified (best similarity {:.0}% < {:.0}%). Open any specialty stash tab in PoE 2 (Windowed Fullscreen) and retry.",
            best_sim,
            AUTO_CALIBRATE_MIN_CONFIDENCE * 100.0
        )
    })?;

    if matched.confidence < AUTO_CALIBRATE_MIN_CONFIDENCE {
        return Err(format!(
            "Auto-Calibration confidence too low ({:.0}% < {:.0}% for '{}'). Make sure a specialty stash tab is fully unobstructed without tooltips and try again.",
            matched.confidence * 100.0,
            AUTO_CALIBRATE_MIN_CONFIDENCE * 100.0,
            matched.tab_key
        ));
    }

    // Use the exact 1px-refined coordinate descent rectangle (never double-offset with coarse verify grid)
    let final_x = (rx + f64::from(region_origin_x)).clamp(0.0, cw - 64.0);
    let final_y = (ry + f64::from(region_origin_y)).clamp(0.0, ch - 64.0);
    let tab_name = reg
        .tabs
        .iter()
        .find(|t| t.tab_key.eq_ignore_ascii_case(&matched.tab_key))
        .map(|t| t.display_name.clone())
        .unwrap_or_else(|| templates[best_t_idx].tab_key.to_string());

    let thumb = encode_thumbnail_bmp_data_url(&cropped, 112);

    Ok(AutoCalibrationLocked {
        matched_tab_key: matched.tab_key,
        matched_tab_name: tab_name,
        matched_sub_tab_key: matched.sub_tab_key,
        similarity: matched.confidence,
        pane_x_px: final_x,
        pane_y_px: final_y,
        pane_w_px: rw,
        pane_h_px: rh,
        thumbnail_data_url: thumb,
    })
}

/// Runs fast coarse-to-fine live Auto-Calibration off the main thread (`spawn_blocking`),
/// strictly rejecting black frames and empty/regular tabs, saving the locked canonical
/// rectangle to SQLite for `{W}x{H}@{dpi}`, and broadcasting updates to `main` & `hud`.
///
/// Obeys User Safeguard #2: validates `poe_detected && !poe_minimized && bounds.is_some()`
/// Strictly verifies that a validated `POEWindowClass` + `pathofexile*.exe` instance is in the
/// foreground right before a deliberate manual capture action (Auto-Calibrate / Capture Live Tab
/// Fingerprint / Mark Regular). If ExileVault II itself currently holds focus (user just clicked
/// an interactive button in Calibration/Diagnostics), focuses the bound PoE 2 HWND and re-verifies
/// `verify_foreground_game_binding(binding)` before allowing capture. Never captures if a browser,
/// another game, or unrelated app is in the foreground.
fn bind_poe2_foreground_for_manual_capture(
    action_label: &str,
) -> AppResult<(GameWindowState, ForegroundGameBinding)> {
    let gw = query_game_window_state();
    if !gw.detected || gw.minimized {
        return Err(AppError::InvalidInput(format!(
            "Path of Exile 2 must be open and visible (not minimized) to {action_label}."
        )));
    }
    let Some(binding) = gw.detected_binding() else {
        return Err(AppError::InvalidInput(format!(
            "Could not verify the active Path of Exile 2 window before {action_label}."
        )));
    };
    if verify_foreground_game_binding(binding) {
        return Ok((gw, binding));
    }
    if is_current_process_foreground() && focus_bound_game_window(binding) {
        thread::sleep(Duration::from_millis(45));
        let refreshed = query_game_window_state();
        if verify_foreground_game_binding(binding) && refreshed.bounds.is_some() {
            return Ok((refreshed, binding));
        }
    }
    Err(AppError::InvalidInput(format!(
        "Switch focus to Path of Exile 2 before running {action_label}."
    )))
}

/// Captures a single validated PoE 2 foreground region and converges the canonical Stash Inner
/// Pane calibration rect (`0.90..1.10` scale × `±6% H` shift -> `±1px`).
pub async fn auto_calibrate_stash_pane(
    app: AppHandle,
    league: String,
) -> AppResult<AutoCalibrationResult> {
    let started = Instant::now();
    let _ = exclude_window_from_capture(&app, "hud");

    let (gw, binding) = tokio::task::spawn_blocking(|| {
        bind_poe2_foreground_for_manual_capture("run Auto-Calibrate")
    })
    .await
    .map_err(|e| AppError::InvalidInput(format!("Auto-Calibration task failed: {e}")))??;
    let bounds = gw.bounds.ok_or_else(|| {
        AppError::InvalidInput("Could not read Path of Exile 2 client bounds.".to_string())
    })?;

    let res_key = resolve_game_resolution_key(&app, bounds, gw.dpi_scale_pct);
    let db = app.state::<Database>();
    let before_rect = db
        .get_stash_overlay_calibration(&res_key)
        .unwrap_or_else(|_| StashOverlayCalibration::default_for_key(&res_key));
    let (custom_map, _) = load_custom_fingerprints_map(&db, &res_key);
    let user_negatives = load_negative_fingerprints(&db, &res_key);

    // Capture the left 56% x middle 84% of PoE 2's client rect ONCE after re-verifying bound foreground
    let region_origin_x = 0u32;
    let region_origin_y = ((f64::from(bounds.height) * 0.03).round() as u32).min(bounds.height / 4);
    let cap_w = ((f64::from(bounds.width) * 0.56).round() as u32)
        .max(((CANONICAL_NORM_W_BY_H + 0.14) * f64::from(bounds.height)).round() as u32)
        .min(bounds.width);
    let cap_h = (bounds.height.saturating_sub(region_origin_y))
        .min(((f64::from(bounds.height) * 0.84).round() as u32).max(128));

    let locked = tokio::task::spawn_blocking(move || -> Result<AutoCalibrationLocked, String> {
        if !verify_foreground_game_binding(binding) {
            return Err("Path of Exile 2 lost foreground focus before capture.".to_string());
        }
        let region = capture_screen_rect_bgra(
            bounds.x + region_origin_x as i32,
            bounds.y + region_origin_y as i32,
            cap_w,
            cap_h,
        )
        .ok_or_else(|| {
            "Screen capture failed — switch Path of Exile 2 to Windowed Fullscreen.".to_string()
        })?;

        auto_calibrate_from_region(
            &region,
            bounds.width,
            bounds.height,
            region_origin_x,
            region_origin_y,
            &custom_map,
            &user_negatives,
        )
    })
    .await
    .map_err(|e| AppError::InvalidInput(format!("Auto-Calibration task failed: {e}")))?
    .map_err(AppError::InvalidInput)?;

    let new_cal = StashOverlayCalibration {
        resolution_key: res_key.clone(),
        norm_x: (locked.pane_x_px / f64::from(bounds.width)).clamp(0.0, 0.90),
        norm_y: (locked.pane_y_px / f64::from(bounds.height)).clamp(0.0, 0.90),
        norm_width: (locked.pane_w_px / f64::from(bounds.width)).clamp(0.08, 0.96),
        norm_height: (locked.pane_h_px / f64::from(bounds.height)).clamp(0.08, 0.96),
        default_grid_size: before_rect.default_grid_size,
        updated_at: unix_timestamp(),
    };

    let saved = db.save_stash_overlay_calibration(&new_cal)?;

    // Update live runtime state so HUD + Calibration draft + Diagnostics reflect the lock immediately
    let overlay_state = app.state::<OverlayRuntimeState>();
    if let Ok(mut draft) = overlay_state.calibration_draft.lock() {
        if draft.is_some() {
            *draft = Some(saved.clone());
        }
    }
    if let Ok(mut tab) = overlay_state.active_stash_overlay_tab.lock() {
        *tab = Some(locked.matched_tab_key.clone());
    }
    if let Ok(mut sub) = overlay_state.active_stash_overlay_sub_tab.lock() {
        *sub = locked.matched_sub_tab_key.clone();
    }

    let stash = app.state::<StashService>();
    let _ = stash.emit_overlay_payload(&app, &db, &league);

    let px_before_x = (before_rect.norm_x * f64::from(bounds.width)).round() as i32;
    let px_before_y = (before_rect.norm_y * f64::from(bounds.height)).round() as i32;
    let px_before_w = (before_rect.norm_width * f64::from(bounds.width)).round() as i32;
    let px_before_h = (before_rect.norm_height * f64::from(bounds.height)).round() as i32;

    let px_after_x = (saved.norm_x * f64::from(bounds.width)).round() as i32;
    let px_after_y = (saved.norm_y * f64::from(bounds.height)).round() as i32;
    let px_after_w = (saved.norm_width * f64::from(bounds.width)).round() as i32;
    let px_after_h = (saved.norm_height * f64::from(bounds.height)).round() as i32;

    let elapsed_ms = started.elapsed().as_millis() as u64;
    info!(
        "Auto-Calibrated '{}' (sub={:?}, sim={:.2}) @ {} -> ({},{},{}x{}) in {}ms",
        locked.matched_tab_key,
        locked.matched_sub_tab_key,
        locked.similarity,
        res_key,
        px_after_x,
        px_after_y,
        px_after_w,
        px_after_h,
        elapsed_ms
    );

    Ok(AutoCalibrationResult {
        matched_tab_key: locked.matched_tab_key,
        matched_tab_name: locked.matched_tab_name,
        matched_sub_tab_key: locked.matched_sub_tab_key,
        similarity: (locked.similarity * 1000.0).round() / 1000.0,
        resolution_key: res_key,
        before_rect,
        after_rect: saved,
        pixel_delta_x: px_after_x - px_before_x,
        pixel_delta_y: px_after_y - px_before_y,
        pixel_delta_w: px_after_w - px_before_w,
        pixel_delta_h: px_after_h - px_before_h,
        thumbnail_data_url: locked.thumbnail_data_url,
        elapsed_ms,
    })
}

// ---------------------------------------------------------------------------
// Live Specialty & Negative Fingerprint Extraction
// ---------------------------------------------------------------------------

/// Deterministically generates non-slot background patch rects strictly outside every
/// slot box in `tab`'s primary sub-tab.
pub fn generate_non_slot_patch_rects(tab: &SpecialtyTabLayout) -> Vec<(f64, f64, f64, f64)> {
    if !tab.fingerprint_patches.is_empty() {
        return tab
            .fingerprint_patches
            .iter()
            .map(|p| (p.nx, p.ny, p.nw, p.nh))
            .collect();
    }

    let slots = tab
        .sub_tabs
        .first()
        .map(|st| st.slots.as_slice())
        .unwrap_or(&[]);

    let candidates: &[(f64, f64, f64, f64)] = &[
        (0.060, 0.060, 0.032, 0.032),
        (0.240, 0.060, 0.032, 0.032),
        (0.480, 0.060, 0.032, 0.032),
        (0.720, 0.060, 0.032, 0.032),
        (0.900, 0.060, 0.032, 0.032),
        (0.060, 0.250, 0.032, 0.032),
        (0.900, 0.250, 0.032, 0.032),
        (0.060, 0.480, 0.032, 0.032),
        (0.480, 0.480, 0.032, 0.032),
        (0.900, 0.480, 0.032, 0.032),
        (0.060, 0.720, 0.032, 0.032),
        (0.900, 0.720, 0.032, 0.032),
        (0.060, 0.900, 0.032, 0.032),
        (0.240, 0.900, 0.032, 0.032),
        (0.480, 0.900, 0.032, 0.032),
        (0.720, 0.900, 0.032, 0.032),
        (0.900, 0.900, 0.032, 0.032),
        (0.160, 0.160, 0.032, 0.032),
        (0.800, 0.160, 0.032, 0.032),
        (0.160, 0.800, 0.032, 0.032),
        (0.800, 0.800, 0.032, 0.032),
        (0.320, 0.820, 0.032, 0.032),
        (0.640, 0.820, 0.032, 0.032),
        (0.480, 0.200, 0.032, 0.032),
    ];

    let mut out = Vec::new();
    for &(nx, ny, nw, nh) in candidates {
        let overlaps_slot = slots.iter().any(|s| {
            nx < (s.nx + s.nw)
                && (nx + nw) > s.nx
                && ny < (s.ny + s.nh)
                && (ny + nh) > s.ny
        });
        if !overlaps_slot {
            out.push((nx, ny, nw, nh));
            if out.len() >= 24 {
                break;
            }
        }
    }
    out
}

/// Samples a live `Vec<BackgroundPatchSig>` from `frame` strictly outside every slot of `tab`.
pub fn extract_live_fingerprint_patches(
    frame: &BgraFrame,
    tab: &SpecialtyTabLayout,
) -> Vec<BackgroundPatchSig> {
    generate_non_slot_patch_rects(tab)
        .into_iter()
        .map(|(nx, ny, nw, nh)| {
            let p = frame.sample_patch_offset(nx, ny, nw, nh, 0.0, 0.0);
            BackgroundPatchSig {
                nx,
                ny,
                nw,
                nh,
                r: (p.r * 100.0).round() / 100.0,
                g: (p.g * 100.0).round() / 100.0,
                b: (p.b * 100.0).round() / 100.0,
                luma: (p.luma * 100.0).round() / 100.0,
                std: (p.std * 100.0).round() / 100.0,
                grad: (p.grad * 100.0).round() / 100.0,
            }
        })
        .collect()
}

/// Samples 24 evenly-spaced interior + upper-header patches for a user-captured Negative
/// (Regular / Empty / Mixed / Dynamic) stash tab fingerprint.
pub fn extract_negative_fingerprint_patches(frame: &BgraFrame) -> Vec<BackgroundPatchSig> {
    let mut out = Vec::with_capacity(24);
    let rows = [0.055_f64, 0.16, 0.32, 0.52, 0.72, 0.89];
    let cols = [0.09_f64, 0.34, 0.62, 0.86];
    let pw = 0.032;
    let ph = 0.032;
    for &ny in &rows {
        for &nx in &cols {
            let p = frame.sample_patch_offset(nx, ny, pw, ph, 0.0, 0.0);
            out.push(BackgroundPatchSig {
                nx,
                ny,
                nw: pw,
                nh: ph,
                r: (p.r * 100.0).round() / 100.0,
                g: (p.g * 100.0).round() / 100.0,
                b: (p.b * 100.0).round() / 100.0,
                luma: (p.luma * 100.0).round() / 100.0,
                std: (p.std * 100.0).round() / 100.0,
                grad: (p.grad * 100.0).round() / 100.0,
            });
        }
    }
    out
}

/// Encodes a downsampled `thumb_size × thumb_size` top-down 24-bit BMP `data:image/bmp;base64,...`
/// in pure Rust (`<0.1ms`, zero external image-encoding crate overhead) for the 2Hz Live Diagnostics panel.
pub fn encode_thumbnail_bmp_data_url(frame: &BgraFrame, max_dim: u32) -> Option<String> {
    if frame.width < 4
        || frame.height < 4
        || frame.data.len() < (frame.width * frame.height * 4) as usize
    {
        return None;
    }
    let scale = (f64::from(max_dim) / f64::from(frame.width.max(frame.height))).min(1.0);
    let tw = ((f64::from(frame.width) * scale).round() as u32).clamp(16, max_dim);
    let th = ((f64::from(frame.height) * scale).round() as u32).clamp(16, max_dim);

    let row_bytes = (tw * 3) as usize;
    let padded_row_bytes = (row_bytes + 3) & !3;
    let pixel_data_size = padded_row_bytes * (th as usize);
    let file_size = 54 + pixel_data_size;

    let mut bmp = Vec::with_capacity(file_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&54u32.to_le_bytes());

    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(tw as i32).to_le_bytes());
    bmp.extend_from_slice(&(-(th as i32)).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&(pixel_data_size as u32).to_le_bytes());
    bmp.extend_from_slice(&2835u32.to_le_bytes());
    bmp.extend_from_slice(&2835u32.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());

    let pad = padded_row_bytes - row_bytes;
    for ty in 0..th {
        let sy = ((f64::from(ty) + 0.5) / f64::from(th) * f64::from(frame.height)) as u32;
        let sy = sy.min(frame.height - 1);
        for tx in 0..tw {
            let sx = ((f64::from(tx) + 0.5) / f64::from(tw) * f64::from(frame.width)) as u32;
            let sx = sx.min(frame.width - 1);
            let idx = ((sy * frame.width + sx) * 4) as usize;
            bmp.push(frame.data[idx]);
            bmp.push(frame.data[idx + 1]);
            bmp.push(frame.data[idx + 2]);
        }
        if pad > 0 {
            bmp.extend(std::iter::repeat_n(0u8, pad));
        }
    }

    let b64 = base64::engine::general_purpose::STANDARD.encode(bmp);
    Some(format!("data:image/bmp;base64,{b64}"))
}

fn load_custom_fingerprints_map(
    db: &Database,
    resolution_key: &str,
) -> (HashMap<String, Vec<BackgroundPatchSig>>, Vec<String>) {
    let mut map = HashMap::new();
    let mut keys = Vec::new();
    if let Ok(records) = db.list_stash_tab_fingerprints(resolution_key) {
        for rec in records {
            if let Ok(patches) = serde_json::from_str::<Vec<BackgroundPatchSig>>(&rec.patches_json) {
                if !patches.is_empty() {
                    keys.push(rec.tab_key.clone());
                    map.insert(rec.tab_key, patches);
                }
            }
        }
    }
    keys.sort();
    (map, keys)
}

fn load_negative_fingerprints(db: &Database, resolution_key: &str) -> Vec<NegativeClassSample> {
    let mut out = Vec::new();
    let records = db
        .list_stash_negative_fingerprints(Some(resolution_key))
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| db.list_stash_negative_fingerprints(None).ok())
        .unwrap_or_default();

    for rec in records {
        if let Ok(patches) = serde_json::from_str::<Vec<BackgroundPatchSig>>(&rec.patches_json) {
            if !patches.is_empty() {
                out.push(NegativeClassSample {
                    label: rec.label,
                    patches,
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 2-Frame Hysteresis & Manual-vs-Auto Policy
// ---------------------------------------------------------------------------

/// 2-frame hysteresis state machine preventing single-frame tooltip/drag flicker
/// before switching active tabs or auto-hiding when the stash closes or switches to a regular tab.
#[derive(Debug, Default)]
pub struct TabDetectorHysteresis {
    confirmed_tab: Option<String>,
    confirmed_sub_tab: Option<String>,
    pending_tab: Option<String>,
    pending_count: u8,
    pending_sub_tab: Option<String>,
    regular_empty_streak: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HysteresisTransition {
    NoChange,
    ShowOrSwitchTab {
        tab_key: String,
        sub_tab_key: Option<String>,
    },
    SwitchSubTabOnly {
        tab_key: String,
        sub_tab_key: String,
    },
    HideStashClosed,
}

/// Only unambiguous transitions bypass confirmation. A partly obscured pane
/// gets another sample before any visible change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenFrameHints {
    pub chrome_passed: bool,
    pub instant_tab_switch: bool,
    pub instant_hide: bool,
}

/// Returns true when a specialty match exhibits strong enough structural edge/gradient
/// correlation (`grad_correlation`) to permit a cold-open from hidden/closed state.
pub fn passes_cold_open_edge_gate(m: &VisualTabMatch) -> bool {
    m.grad_correlation >= COLD_OPEN_MIN_GRAD_CORRELATION
}

pub fn compute_open_frame_hints(
    stash_open: bool,
    confirmed_tab: Option<&str>,
    confirmed_sub_tab: Option<&str>,
    chrome_passed: bool,
    eval: &MatchEvaluation,
) -> OpenFrameHints {
    let mut hints = OpenFrameHints {
        chrome_passed: stash_open && chrome_passed,
        instant_hide: confirmed_tab.is_some()
            && (!chrome_passed
                || (eval.frame_classification == "regular_empty"
                    && eval.regular_empty_score >= INSTANT_REGULAR_SCORE)),
        ..Default::default()
    };
    if let Some(m) = &eval.matched {
        let changed = confirmed_tab != Some(m.tab_key.as_str())
            || (m.sub_tab_key.is_some() && confirmed_sub_tab != m.sub_tab_key.as_deref());
        let runner_up = eval.candidates.get(1).map_or(0.0, |c| c.similarity);
        hints.instant_tab_switch = hints.chrome_passed
            && changed
            && m.confidence >= INSTANT_CONFIDENCE
            && m.slot_support >= INSTANT_SLOT_SUPPORT
            && m.grad_correlation >= 0.45
            && m.correlation >= 0.70
            && m.confidence - runner_up.max(eval.regular_empty_score) >= 0.08;
    }
    hints
}

impl TabDetectorHysteresis {
    /// Returns true when a Specialty Tab overlay is currently confirmed visible (`OverlayVisible`).
    /// Independent from `AdaptivePollScheduler::is_stash_open()` (`StashOpen`).
    pub fn is_open(&self) -> bool {
        self.confirmed_tab.is_some()
    }

    pub fn confirmed_tab(&self) -> Option<&str> {
        self.confirmed_tab.as_deref()
    }

    pub fn confirmed_sub_tab(&self) -> Option<&str> {
        self.confirmed_sub_tab.as_deref()
    }

    pub fn reset(&mut self) {
        self.confirmed_tab = None;
        self.confirmed_sub_tab = None;
        self.pending_tab = None;
        self.pending_count = 0;
        self.pending_sub_tab = None;
        self.regular_empty_streak = 0;
    }

    pub fn sync_baseline(&mut self, matched: Option<&VisualTabMatch>) {
        self.confirmed_tab = matched.map(|m| m.tab_key.clone());
        self.confirmed_sub_tab = matched.and_then(|m| m.sub_tab_key.clone());
        self.pending_tab = None;
        self.pending_count = 0;
        self.pending_sub_tab = None;
        self.regular_empty_streak = 0;
    }

    fn has_pending_change(&self) -> bool {
        self.pending_count > 0
    }

    pub fn describe_state(&self, manual_remaining_secs: u32) -> String {
        if manual_remaining_secs > 0 {
            return format!("Manual override pause ({manual_remaining_secs}s)");
        }
        if self.regular_empty_streak >= 1 && self.confirmed_tab.is_none() {
            return "Suppressed: Regular / Empty Stash".to_string();
        }
        if self.pending_count > 0 {
            let req = HYSTERESIS_FRAMES;
            return match &self.pending_tab {
                Some(t) => format!("Pending: {t} ({}/{req})", self.pending_count),
                None => format!("Pending hide ({}/{req})", self.pending_count),
            };
        }
        if let Some(tab) = &self.confirmed_tab {
            if let Some(sub) = &self.confirmed_sub_tab {
                format!("Confirmed: {tab}/{sub}")
            } else {
                format!("Confirmed: {tab}")
            }
        } else {
            "Idle (no stash match)".to_string()
        }
    }

    pub fn observe_with_hints(
        &mut self,
        matched: Option<&VisualTabMatch>,
        hints: OpenFrameHints,
    ) -> HysteresisTransition {
        let observed_tab = matched.map(|m| m.tab_key.clone());
        let observed_sub = matched.and_then(|m| m.sub_tab_key.clone());

        let same_tab = observed_tab == self.confirmed_tab;
        if same_tab && (observed_sub.is_none() || observed_sub == self.confirmed_sub_tab) {
            self.pending_tab = None;
            self.pending_sub_tab = None;
            self.pending_count = 0;
            return HysteresisTransition::NoChange;
        }

        // Count complete identities. Runes followed by Idols is not two votes for Idols.
        if observed_tab == self.pending_tab && observed_sub == self.pending_sub_tab {
            self.pending_count = self.pending_count.saturating_add(1);
        } else {
            self.pending_tab = observed_tab.clone();
            self.pending_sub_tab = observed_sub.clone();
            self.pending_count = 1;
        }

        let required = match (&observed_tab, hints.instant_tab_switch, hints.instant_hide) {
            (Some(_), true, _) | (None, _, true) => 1,
            (Some(_), _, _) if !hints.chrome_passed && !self.is_open() => {
                COLD_OPEN_HYSTERESIS_FRAMES
            }
            _ => HYSTERESIS_FRAMES,
        };
        if self.pending_count < required {
            return HysteresisTransition::NoChange;
        }
        self.confirmed_tab = self.pending_tab.take();
        self.confirmed_sub_tab = self.pending_sub_tab.take();
        self.pending_count = 0;
        match (observed_tab, observed_sub) {
            (Some(tab_key), Some(sub_tab_key)) if same_tab => {
                HysteresisTransition::SwitchSubTabOnly { tab_key, sub_tab_key }
            }
            (Some(tab_key), sub_tab_key) => {
                HysteresisTransition::ShowOrSwitchTab { tab_key, sub_tab_key }
            }
            (None, _) => HysteresisTransition::HideStashClosed,
        }
    }
}

// ---------------------------------------------------------------------------
// Chrome-Only Motion Stability Gate & Outer Stash Panel Chrome Verification
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct MotionCheckResult {
    pub is_stable: bool,
    pub trimmed_mad: f64,
    pub changed_frac: f64,
}

#[derive(Debug, Default)]
pub struct MotionStabilityGate {
    prev_samples: Option<Vec<f32>>,
}

impl MotionStabilityGate {
    pub fn reset(&mut self) {
        self.prev_samples = None;
    }

    #[cfg(test)]
    pub fn observe(&mut self, frame: &BgraFrame) -> MotionCheckResult {
        let cur = downsample_luma_thumb_subrect(frame, 0, 0, frame.width, frame.height, MOTION_THUMB_SIZE);
        self.compare_and_update(cur)
    }

    /// Evaluates frame-to-frame stability STRICTLY on the outer stash chrome strips
    /// (left vertical bezel + right vertical bezel + bottom search bar) — NEVER the inner stash
    /// grid where moving the mouse or hovering PoE 2 item tooltips changes 15-35% of pixels!
    /// Rejects Hideout walking/camera pan while guaranteeing inner tooltips never block opening.
    pub fn observe_chrome_strips(
        &mut self,
        expanded: &BgraFrame,
        inner_ox: u32,
        inner_oy: u32,
        inner_w: u32,
        inner_h: u32,
    ) -> MotionCheckResult {
        let cur = sample_chrome_motion_strips(expanded, inner_ox, inner_oy, inner_w, inner_h);
        self.compare_and_update(cur)
    }

    fn compare_and_update(&mut self, cur: Vec<f32>) -> MotionCheckResult {
        let Some(prev) = &self.prev_samples else {
            self.prev_samples = Some(cur);
            return MotionCheckResult {
                is_stable: false,
                trimmed_mad: 255.0,
                changed_frac: 1.0,
            };
        };

        let n = cur.len().min(prev.len());
        if n == 0 || cur.len() != prev.len() {
            self.prev_samples = Some(cur);
            return MotionCheckResult {
                is_stable: false,
                trimmed_mad: 255.0,
                changed_frac: 1.0,
            };
        }

        let mut diffs = Vec::with_capacity(n);
        let mut changed_count = 0usize;
        for i in 0..n {
            let d = f64::from((cur[i] - prev[i]).abs());
            if d > MOTION_PIXEL_DELTA_THRESHOLD {
                changed_count += 1;
            }
            diffs.push(d);
        }
        diffs.sort_by(|a, b| a.total_cmp(b));
        let keep = ((n as f64) * 0.85).ceil().max(1.0) as usize;
        let trimmed_mad = diffs[..keep.min(n)].iter().sum::<f64>() / (keep.min(n) as f64);
        let changed_frac = (changed_count as f64) / (n as f64);
        let is_stable =
            trimmed_mad <= MOTION_MAX_TRIMMED_MAD && changed_frac <= MOTION_MAX_CHANGED_FRAC;

        self.prev_samples = Some(cur);
        MotionCheckResult {
            is_stable,
            trimmed_mad,
            changed_frac,
        }
    }
}

fn push_strip_luma_grid(
    frame: &BgraFrame,
    rect: [u32; 4],
    cols: usize,
    rows: usize,
    out: &mut Vec<f32>,
) {
    let [x0, y0, x1, y1] = rect;
    let rx0 = x0.min(frame.width);
    let rx1 = x1.min(frame.width);
    let ry0 = y0.min(frame.height);
    let ry1 = y1.min(frame.height);
    if rx1 <= rx0 + 1 || ry1 <= ry0 + 1 || cols == 0 || rows == 0 {
        return;
    }
    let w = rx1 - rx0;
    let h = ry1 - ry0;
    let max_x = frame.width.saturating_sub(1);
    let max_y = frame.height.saturating_sub(1);
    for r in 0..rows {
        let py = (ry0
            + ((((r as f64) + 0.5) / (rows as f64)) * f64::from(h))
                .floor()
                .clamp(0.0, f64::from(h.saturating_sub(1))) as u32)
            .min(max_y);
        for c in 0..cols {
            let px = (rx0
                + ((((c as f64) + 0.5) / (cols as f64)) * f64::from(w))
                    .floor()
                    .clamp(0.0, f64::from(w.saturating_sub(1))) as u32)
                .min(max_x);
            out.push(frame.pixel_luma(px, py) as f32);
        }
    }
}

fn sample_chrome_motion_strips(
    expanded: &BgraFrame,
    inner_ox: u32,
    inner_oy: u32,
    inner_w: u32,
    inner_h: u32,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(448);
    let y_mid0 = inner_oy + (f64::from(inner_h) * 0.08).round() as u32;
    let y_mid1 = inner_oy + (f64::from(inner_h) * 0.92).round() as u32;

    // 1. Left vertical bezel (strictly outside inner stash grid)
    let left_margin = (f64::from(inner_w) * 0.018).round() as u32;
    if inner_ox >= 4 && left_margin >= 3 {
        let lx0 = inner_ox.saturating_sub(left_margin);
        let lx1 = inner_ox.saturating_sub(1);
        push_strip_luma_grid(expanded, [lx0, y_mid0, lx1, y_mid1], 4, 32, &mut out);
    }

    // 2. Right vertical bezel (strictly outside inner stash grid)
    let right_start = inner_ox + inner_w + 1;
    let right_end = inner_ox + inner_w + (f64::from(inner_w) * 0.020).round().max(4.0) as u32;
    if right_end <= expanded.width && right_end > right_start + 2 {
        push_strip_luma_grid(expanded, [right_start, y_mid0, right_end, y_mid1], 4, 32, &mut out);
    }

    // 3. Bottom search-bar strip (strictly below inner stash grid)
    let bot_x0 = inner_ox + (f64::from(inner_w) * 0.05).round() as u32;
    let bot_x1 = inner_ox + (f64::from(inner_w) * 0.95).round() as u32;
    let bot_y0 = inner_oy + inner_h + (f64::from(inner_h) * 0.010).round().max(2.0) as u32;
    let bot_y1 = inner_oy + inner_h + (f64::from(inner_h) * 0.068).round().max(6.0) as u32;
    if bot_y1 <= expanded.height && bot_y1 > bot_y0 + 2 {
        push_strip_luma_grid(expanded, [bot_x0, bot_y0, bot_x1, bot_y1], 32, 6, &mut out);
    }

    out
}

fn downsample_luma_thumb_subrect(
    frame: &BgraFrame,
    ox: u32,
    oy: u32,
    w: u32,
    h: u32,
    grid: usize,
) -> Vec<f32> {
    if frame.width == 0 || frame.height == 0 || w == 0 || h == 0 || grid == 0 {
        return Vec::new();
    }
    let max_x = frame.width.saturating_sub(1);
    let max_y = frame.height.saturating_sub(1);
    let mut out = Vec::with_capacity(grid * grid);
    for gy in 0..grid {
        let rel_y = (((gy as f64) + 0.5) / (grid as f64) * f64::from(h))
            .floor()
            .clamp(0.0, f64::from(h.saturating_sub(1))) as u32;
        let py = (oy + rel_y).min(max_y);
        for gx in 0..grid {
            let rel_x = (((gx as f64) + 0.5) / (grid as f64) * f64::from(w))
                .floor()
                .clamp(0.0, f64::from(w.saturating_sub(1))) as u32;
            let px = (ox + rel_x).min(max_x);
            out.push(frame.pixel_luma(px, py) as f32);
        }
    }
    out
}

/// Compare against the last fully evaluated pane, so gradual changes accumulate.
/// Always check the header and border first, including during a burst.
struct EvaluatedPane {
    rect: GameRect,
    samples: Vec<f32>,
    checked_at: Instant,
}

impl EvaluatedPane {
    fn is_unchanged(&self, rect: GameRect, samples: &[f32], now: Instant) -> bool {
        self.rect == rect
            && now.saturating_duration_since(self.checked_at) < Duration::from_millis(500)
            && !samples.is_empty()
            && self.samples.len() == samples.len()
            && self
                .samples
                .iter()
                .zip(samples)
                .filter(|(a, b)| (*a - *b).abs() > 6.0)
                .count()
                * 100
                < samples.len()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ExpandedCapturePlan {
    pub capture_rect: GameRect,
    pub inner_ox: u32,
    pub inner_oy: u32,
    pub inner_w: u32,
    pub inner_h: u32,
}

/// Computes an expanded single-`BitBlt` capture rectangle around the calibrated inner stash pane
/// strictly proportional to `inner.width` and `inner.height` (resolution & aspect-ratio independent
/// across 16:9, 16:10, 21:9 ultrawide, 1080p, 1440p, and 4K), clamped cleanly inside `bounds`.
/// `pad_top = 0.205 * inner.height` reaches the top of PoE 2's left-anchored `"STASH"` title banner,
/// hooded-figure crest, and `[X]` close chrome sitting strictly above the colored tab strip.
pub fn compute_expanded_stash_capture_rect(bounds: GameRect, inner: GameRect) -> ExpandedCapturePlan {
    let pad_left = (f64::from(inner.width) * 0.022).round().max(4.0) as i32;
    let pad_right = (f64::from(inner.width) * 0.025).round().max(4.0) as i32;
    let pad_top = (f64::from(inner.height) * 0.205).round().max(16.0) as i32;
    let pad_bottom = (f64::from(inner.height) * 0.080).round().max(8.0) as i32;

    let min_x = bounds.x;
    let min_y = bounds.y;
    let max_x = bounds.x + bounds.width as i32;
    let max_y = bounds.y + bounds.height as i32;

    let cap_x0 = (inner.x - pad_left).clamp(min_x, inner.x);
    let cap_y0 = (inner.y - pad_top).clamp(min_y, inner.y);
    let inner_x1 = (inner.x + inner.width as i32).min(max_x);
    let inner_y1 = (inner.y + inner.height as i32).min(max_y);
    let cap_x1 = (inner_x1 + pad_right).clamp(inner_x1, max_x);
    let cap_y1 = (inner_y1 + pad_bottom).clamp(inner_y1, max_y);

    let cap_w = (cap_x1 - cap_x0).max(inner.width as i32) as u32;
    let cap_h = (cap_y1 - cap_y0).max(inner.height as i32) as u32;
    let inner_ox = (inner.x - cap_x0).max(0) as u32;
    let inner_oy = (inner.y - cap_y0).max(0) as u32;
    let inner_w = inner.width.min(cap_w.saturating_sub(inner_ox));
    let inner_h = inner.height.min(cap_h.saturating_sub(inner_oy));

    ExpandedCapturePlan {
        capture_rect: GameRect {
            x: cap_x0,
            y: cap_y0,
            width: cap_w,
            height: cap_h,
        },
        inner_ox,
        inner_oy,
        inner_w,
        inner_h,
    }
}

// ---------------------------------------------------------------------------
// Positive "STASH" Top-Header ZNCC + Gradient Anchor (Zero Image Assets)
// ---------------------------------------------------------------------------
// Measured across all 19 real 4K PoE 2 stash screenshots in `references/stash-tabs/`
// strictly ABOVE the customizable colored tab strip (`y_rel ∈ [-0.188, -0.066]`, whereas
// the colored tab strip starts at `y_rel ≈ -0.050`). Brightness/gamma invariant via ZNCC
// and normalized (gx, gy) gradient cosine similarity:
// - Region A (`36×9`): Ornate hooded crest + scrollwork wings + gold scroll + top-right `[X]`.
// - Region B (`32×6`): Interior of the gold title scroll reading `STASH`, rejecting even
//   PoE 2's own ornate `INVENTORY`, Vendor/NPC, Reforging, Trade, Atlas & Passive Tree panels.

const STASH_HEADER_A_COLS: usize = 36;
const STASH_HEADER_A_ROWS: usize = 9;
const STASH_HEADER_A_X_REL: f64 = 0.180;
const STASH_HEADER_A_Y_REL: f64 = -0.188;
const STASH_HEADER_A_W_REL: f64 = 0.815;
const STASH_HEADER_A_H_REL: f64 = 0.122;

const STASH_TITLE_B_COLS: usize = 32;
const STASH_TITLE_B_ROWS: usize = 6;
const STASH_TITLE_B_X_REL: f64 = 0.385;
const STASH_TITLE_B_Y_REL: f64 = -0.107;
const STASH_TITLE_B_W_REL: f64 = 0.240;
const STASH_TITLE_B_H_REL: f64 = 0.032;

const STASH_HEADER_MIN_LUMA_ZNCC: f64 = 0.72;
const STASH_HEADER_MIN_GRAD_CORR: f64 = 0.62;
const STASH_TITLE_MIN_LUMA_ZNCC: f64 = 0.62;
const STASH_TITLE_MIN_GRAD_CORR: f64 = 0.52;
const STASH_HEADER_MIN_STD: f64 = 8.0;
const STASH_TITLE_MIN_STD: f64 = 6.0;

#[rustfmt::skip]
const STASH_HEADER_TEMPLATE_A: [u8; STASH_HEADER_A_COLS * STASH_HEADER_A_ROWS] = [
     23,  25,  27,  28,  28,  23,  26,  26,  23,  21,  24,  19,  43,  63, 114,  29,  36,  17,  25,  22,  23,  22,  22,  26,  28,  38,  23,  24,  22,  21,  23,  20,  37,  41,  36,  42,
     23,  38,  40,  42,  51,  42,  33,  29,  31,  31,  32,  32,  66,  70, 107,  66,  51,  27,  29,  26,  29,  28,  38,  34,  46,  43,  55,  38,  22,  23,  29,  41,  63,  84,  40,  75,
     53,  39,  53,  34,  38,  57,  41,  26,  31,  27,  48,  85, 105, 124, 103, 132,  87,  63,  46,  33,  31,  24,  57,  47,  38,  47,  37,  51,  30,  29,  30,  37,  72,  93,  33,  80,
     45,  57,  40,  41,  51,  63,  46,  29,  33,  54, 124, 148, 163, 139, 115, 143, 163, 140, 132,  80,  33,  31,  38,  63,  36,  30,  29,  53,  60,  40,  26,  26,  45,  49,  33,  48,
     57,  73,  52,  34,  74,  77,  55,  70,  83, 109,  88, 113, 109, 108, 103, 119, 126, 117,  83,  79,  55,  62,  61,  88,  29,  29,  40,  62,  63,  42,  29,  38,  37,  27,  24,  21,
     44,  66,  70,  38,  73,  79,  91, 114, 124, 122, 130, 134, 116, 119, 120, 116, 120, 117, 126, 126, 119, 104,  70,  81,  46,  56,  66,  62,  57,  26,  26,  35,  32,  23,  48,  41,
     43,  49,  66,  64,  88,  74, 140, 189, 205, 208, 209, 207, 185, 196, 195, 187, 182, 194, 187, 185, 184, 150, 105, 103,  78,  51,  68,  47,  47,  35,  24,  37,  46,  24,  52,  48,
     30,  37,  41,  62,  59,  66, 162, 202, 207, 214, 211, 216, 177, 191, 161, 152, 165, 202, 198, 192, 191, 175, 109,  75,  67,  43,  34,  32,  27,  33,  38,  40,  27,  22,  52,  52,
     26,  24,  28,  35,  33,  74, 115, 157, 156, 162, 165, 167, 157, 174, 163, 161, 160, 166, 162, 163, 144, 127,  79,  36,  41,  34,  26,  24,  23,  29,  30,  28,  21,  17,  27,  25,
];

#[rustfmt::skip]
const STASH_TITLE_TEMPLATE_B: [u8; STASH_TITLE_B_COLS * STASH_TITLE_B_ROWS] = [
    196, 202, 206, 204, 201, 198, 199, 196, 199, 198, 185, 201, 209, 209, 204, 201, 209, 203, 203, 198, 196, 181, 184, 189, 189, 190, 189, 187, 177, 188, 190, 189,
    214, 218, 220, 215, 219, 214, 216, 215, 217, 142, 156, 213, 221, 218, 216, 212, 218, 200, 203, 209, 205, 198, 195, 197, 201, 196, 202, 201, 190, 185, 195, 200,
    224, 219, 221, 218, 221, 222, 223, 222, 213, 110, 216, 168, 102, 181, 165, 169, 193, 130, 155, 136, 165, 113, 204, 206, 207, 204, 202, 203, 196, 198, 199, 198,
    222, 222, 215, 216, 218, 216, 219, 222, 220, 158, 136, 223, 129, 213, 151, 144, 216, 132, 191, 124, 148, 126, 209, 208, 207, 201, 198, 204, 201, 198, 193, 196,
    215, 213, 201, 205, 199, 209, 213, 214, 207, 204, 135, 209, 118, 193, 138, 137, 210, 163, 129, 136, 165, 121, 210, 205, 198, 196, 190, 196, 196, 203, 187, 194,
    195, 199, 195, 205, 193, 197, 198, 196, 182, 127, 151, 194, 140, 177, 182, 167, 175, 160, 170, 155, 170, 146, 204, 200, 191, 186, 183, 188, 190, 203, 198, 179,
];

struct PrecomputedStashHeaderTemplates {
    a_luma: Vec<f64>,
    a_grad_xy: Vec<f64>,
    b_luma: Vec<f64>,
    b_grad_xy: Vec<f64>,
}

fn stash_header_templates() -> &'static PrecomputedStashHeaderTemplates {
    static TEMPLATES: OnceLock<PrecomputedStashHeaderTemplates> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let a_luma: Vec<f64> = STASH_HEADER_TEMPLATE_A.iter().map(|&v| f64::from(v)).collect();
        let a_grad_xy = compute_grid_grad_xy(&a_luma, STASH_HEADER_A_COLS, STASH_HEADER_A_ROWS);
        let b_luma: Vec<f64> = STASH_TITLE_TEMPLATE_B.iter().map(|&v| f64::from(v)).collect();
        let b_grad_xy = compute_grid_grad_xy(&b_luma, STASH_TITLE_B_COLS, STASH_TITLE_B_ROWS);
        PrecomputedStashHeaderTemplates {
            a_luma,
            a_grad_xy,
            b_luma,
            b_grad_xy,
        }
    })
}

fn compute_grid_grad_xy(grid: &[f64], cols: usize, rows: usize) -> Vec<f64> {
    let mut gxy = Vec::with_capacity(cols * rows * 2);
    for r in 0..rows {
        let rm = r.saturating_sub(1);
        let rp = (r + 1).min(rows - 1);
        for c in 0..cols {
            let cm = c.saturating_sub(1);
            let cp = (c + 1).min(cols - 1);
            gxy.push(grid[r * cols + cp] - grid[r * cols + cm]);
            gxy.push(grid[rp * cols + c] - grid[rm * cols + c]);
        }
    }
    gxy
}

fn cosine_similarity(xs: &[f64], ys: &[f64]) -> f64 {
    if xs.len() != ys.len() || xs.is_empty() {
        return 0.0;
    }
    let mut num = 0.0;
    let mut nx2 = 0.0;
    let mut ny2 = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        num += x * y;
        nx2 += x * x;
        ny2 += y * y;
    }
    let denom = (nx2 * ny2).sqrt();
    if denom < 1e-6 {
        0.0
    } else {
        (num / denom).clamp(-1.0, 1.0)
    }
}

fn slice_std(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    let var = xs.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / n;
    var.sqrt()
}

fn sample_luma_grid_rect(
    frame: &BgraFrame,
    x0: f64,
    y0: f64,
    w: f64,
    h: f64,
    cols: usize,
    rows: usize,
) -> Vec<f64> {
    let mut grid = vec![0.0_f64; cols * rows];
    if frame.width < 4 || frame.height < 4 || w < 4.0 || h < 4.0 || cols == 0 || rows == 0 {
        return grid;
    }
    let cw = w / (cols as f64);
    let ch = h / (rows as f64);
    let max_x_f = f64::from(frame.width.saturating_sub(1));
    let max_y_f = f64::from(frame.height.saturating_sub(1));
    let w_f = f64::from(frame.width);
    let h_f = f64::from(frame.height);

    for r in 0..rows {
        let sy0 = (y0 + (r as f64) * ch).floor().clamp(0.0, max_y_f) as u32;
        let sy1 = (y0 + ((r + 1) as f64) * ch)
            .ceil()
            .clamp(f64::from(sy0 + 1), h_f) as u32;
        let step_y = ((sy1 - sy0) / 4).max(1);
        for c in 0..cols {
            let sx0 = (x0 + (c as f64) * cw).floor().clamp(0.0, max_x_f) as u32;
            let sx1 = (x0 + ((c + 1) as f64) * cw)
                .ceil()
                .clamp(f64::from(sx0 + 1), w_f) as u32;
            let step_x = ((sx1 - sx0) / 4).max(1);

            let mut sum = 0.0;
            let mut cnt = 0u32;
            let mut y = sy0;
            while y < sy1 {
                let mut x = sx0;
                while x < sx1 {
                    sum += frame.pixel_luma(x, y);
                    cnt += 1;
                    x += step_x;
                }
                y += step_y;
            }
            grid[r * cols + c] = if cnt > 0 { sum / f64::from(cnt) } else { 0.0 };
        }
    }
    grid
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StashHeaderAnchorCheck {
    pub passed: bool,
    pub header_zncc: f64,
    pub header_grad: f64,
    pub title_zncc: f64,
    pub title_grad: f64,
}

/// The Skills panel can share the crest and gold plaque. Check for both the
/// folder and settings glyphs above the stash tabs, with a dark gap between
/// them. Compare local contrast to tolerate changes in brightness and gamma.
fn has_stash_toolbar(frame: &BgraFrame, x: f64, y: f64, w: f64, h: f64) -> bool {
    let strip = sample_luma_grid_rect(
        frame, x + 0.901 * w, y - 0.171 * h, 0.118 * w, 0.020 * h, 12, 1,
    );
    let folder = (strip[2] + strip[3]) * 0.5;
    let gear = (strip[8] + strip[9] + strip[10]) / 3.0;
    let gap = (strip[5] + strip[6] + strip[7]) / 3.0;
    folder - gap >= 32.0 && gear - gap >= 32.0
}

/// Verify the crest, title lettering and toolbar at the same alignment. All
/// three sit above the customizable colored tabs.
pub fn verify_stash_header_anchor(
    expanded: &BgraFrame,
    inner_ox: u32,
    inner_oy: u32,
    inner_w: u32,
    inner_h: u32,
) -> StashHeaderAnchorCheck {
    let iw = f64::from(inner_w);
    let ih = f64::from(inner_h);
    if inner_w < 120 || inner_h < 120 || f64::from(inner_oy) < ih * 0.165 {
        return StashHeaderAnchorCheck::default();
    }

    let ix = f64::from(inner_ox);
    let iy = f64::from(inner_oy);
    let tpls = stash_header_templates();

    let eval_a = |dx: f64, dy: f64| -> (f64, f64) {
        let ax = ix + (STASH_HEADER_A_X_REL + dx) * iw;
        let ay = iy + (STASH_HEADER_A_Y_REL + dy) * ih;
        let grid = sample_luma_grid_rect(
            expanded,
            ax,
            ay,
            STASH_HEADER_A_W_REL * iw,
            STASH_HEADER_A_H_REL * ih,
            STASH_HEADER_A_COLS,
            STASH_HEADER_A_ROWS,
        );
        if slice_std(&grid) < STASH_HEADER_MIN_STD {
            return (0.0, 0.0);
        }
        let zncc = pearson_correlation(&grid, &tpls.a_luma);
        let grad = cosine_similarity(
            &compute_grid_grad_xy(&grid, STASH_HEADER_A_COLS, STASH_HEADER_A_ROWS),
            &tpls.a_grad_xy,
        );
        (zncc, grad)
    };

    let eval_b = |dx: f64, dy: f64| -> (f64, f64) {
        let bx = ix + (STASH_TITLE_B_X_REL + dx) * iw;
        let by = iy + (STASH_TITLE_B_Y_REL + dy) * ih;
        let grid = sample_luma_grid_rect(
            expanded,
            bx,
            by,
            STASH_TITLE_B_W_REL * iw,
            STASH_TITLE_B_H_REL * ih,
            STASH_TITLE_B_COLS,
            STASH_TITLE_B_ROWS,
        );
        if slice_std(&grid) < STASH_TITLE_MIN_STD {
            return (0.0, 0.0);
        }
        let zncc = pearson_correlation(&grid, &tpls.b_luma);
        let grad = cosine_similarity(
            &compute_grid_grad_xy(&grid, STASH_TITLE_B_COLS, STASH_TITLE_B_ROWS),
            &tpls.b_grad_xy,
        );
        (zncc, grad)
    };

    // Fast path at (0, 0): clears in <0.05ms on aligned PoE 2 frames
    let (a0_z, a0_g) = eval_a(0.0, 0.0);
    if a0_z >= STASH_HEADER_MIN_LUMA_ZNCC && a0_g >= STASH_HEADER_MIN_GRAD_CORR {
        let (b0_z, b0_g) = eval_b(0.0, 0.0);
        if b0_z >= STASH_TITLE_MIN_LUMA_ZNCC
            && b0_g >= STASH_TITLE_MIN_GRAD_CORR
            && has_stash_toolbar(expanded, ix, iy, iw, ih)
        {
            return StashHeaderAnchorCheck {
                passed: true,
                header_zncc: a0_z,
                header_grad: a0_g,
                title_zncc: b0_z,
                title_grad: b0_g,
            };
        }
    }

    // Coarse-to-fine alignment (±0.008 -> ±0.004) to tolerate slight calibration offset or ±2% scale
    let mut best_dx = 0.0;
    let mut best_dy = 0.0;
    let mut best_a_z = a0_z;
    let mut best_a_g = a0_g;
    let mut best_a_combo = 0.55 * a0_z + 0.45 * a0_g;

    const COARSE: [f64; 3] = [-0.008, 0.0, 0.008];
    for dy in COARSE {
        for dx in COARSE {
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            let (z, g) = eval_a(dx, dy);
            let combo = 0.55 * z + 0.45 * g;
            if combo > best_a_combo {
                best_a_combo = combo;
                best_dx = dx;
                best_dy = dy;
                best_a_z = z;
                best_a_g = g;
            }
        }
    }

    // Fast bailout for non-stash scenes (Trade, Atlas, Passive Tree, Hideout floors, dark UI boxes)
    if best_a_z < 0.45 {
        return StashHeaderAnchorCheck {
            passed: false,
            header_zncc: best_a_z,
            header_grad: best_a_g,
            title_zncc: 0.0,
            title_grad: 0.0,
        };
    }

    const FINE: [f64; 3] = [-0.004, 0.0, 0.004];
    let (seed_dx, seed_dy) = (best_dx, best_dy);
    for fdy in FINE {
        for fdx in FINE {
            if fdx == 0.0 && fdy == 0.0 {
                continue;
            }
            let dx = seed_dx + fdx;
            let dy = seed_dy + fdy;
            let (z, g) = eval_a(dx, dy);
            let combo = 0.55 * z + 0.45 * g;
            if combo > best_a_combo {
                best_a_combo = combo;
                best_dx = dx;
                best_dy = dy;
                best_a_z = z;
                best_a_g = g;
            }
        }
    }

    if best_a_z < STASH_HEADER_MIN_LUMA_ZNCC || best_a_g < STASH_HEADER_MIN_GRAD_CORR {
        return StashHeaderAnchorCheck {
            passed: false,
            header_zncc: best_a_z,
            header_grad: best_a_g,
            title_zncc: 0.0,
            title_grad: 0.0,
        };
    }

    // Verify the interior `"STASH"` title text plaque with ±0.003 micro-alignment
    let mut best_b_z = 0.0_f64;
    let mut best_b_g = 0.0_f64;
    let mut best_b_combo = -2.0_f64;
    const MICRO_B: [f64; 3] = [-0.003, 0.0, 0.003];
    for bdy in MICRO_B {
        for bdx in MICRO_B {
            let (z, g) = eval_b(best_dx + bdx, best_dy + bdy);
            let combo = 0.50 * z + 0.50 * g;
            if combo > best_b_combo {
                best_b_combo = combo;
                best_b_z = z;
                best_b_g = g;
            }
        }
    }

    let passed = best_a_z >= STASH_HEADER_MIN_LUMA_ZNCC
        && best_a_g >= STASH_HEADER_MIN_GRAD_CORR
        && best_b_z >= STASH_TITLE_MIN_LUMA_ZNCC
        && best_b_g >= STASH_TITLE_MIN_GRAD_CORR
        && has_stash_toolbar(expanded, ix + best_dx * iw, iy + best_dy * ih, iw, ih);

    StashHeaderAnchorCheck {
        passed,
        header_zncc: best_a_z,
        header_grad: best_a_g,
        title_zncc: best_b_z,
        title_grad: best_b_g,
    }
}

#[derive(Debug, Clone)]
pub struct StashChromeCheck {
    pub passed: bool,
    pub reason: String,
}

fn measure_strip_luma_sat_std(
    frame: &BgraFrame,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> Option<(f64, f64, f64)> {
    let rx0 = x0.min(frame.width);
    let rx1 = x1.min(frame.width);
    let ry0 = y0.min(frame.height);
    let ry1 = y1.min(frame.height);
    if rx1 <= rx0 + 1 || ry1 <= ry0 + 1 {
        return None;
    }

    let step_x = ((rx1 - rx0) / 16).max(1);
    let step_y = ((ry1 - ry0) / 24).max(1);
    let mut lumas = Vec::new();
    let mut sat_sum = 0.0;

    let mut y = ry0;
    while y < ry1 {
        let mut x = rx0;
        while x < rx1 {
            let (r, g, b) = frame.pixel_rgb(x, y);
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let sat = r.max(g).max(b) - r.min(g).min(b);
            lumas.push(luma);
            sat_sum += sat;
            x += step_x;
        }
        y += step_y;
    }

    if lumas.is_empty() {
        return None;
    }
    let count = lumas.len() as f64;
    let mean_luma = lumas.iter().sum::<f64>() / count;
    let mean_sat = sat_sum / count;
    let var = lumas
        .iter()
        .map(|v| (v - mean_luma) * (v - mean_luma))
        .sum::<f64>()
        / count;
    Some((mean_luma, mean_sat, var.sqrt()))
}

/// Measures horizontal consistency (low row-wise luma gradient + dark neutral tone) along the
/// horizontal divider separating the inner stash pane from the bottom search-bar footer.
fn measure_horizontal_boundary(
    frame: &BgraFrame,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> Option<(f64, f64, f64)> {
    let rx0 = x0.min(frame.width);
    let rx1 = x1.min(frame.width);
    let ry0 = y0.min(frame.height);
    let ry1 = y1.min(frame.height);
    if rx1 <= rx0 + 8 || ry1 <= ry0 + 1 {
        return None;
    }

    let step_x = ((rx1 - rx0) / 48).max(1);
    let step_y = ((ry1 - ry0) / 4).max(1);
    let mut luma_sum = 0.0;
    let mut sat_sum = 0.0;
    let mut grad_sum = 0.0;
    let mut count = 0usize;
    let mut grad_count = 0usize;

    let mut y = ry0;
    while y < ry1 {
        let mut prev_luma: Option<f64> = None;
        let mut x = rx0;
        while x < rx1 {
            let (r, g, b) = frame.pixel_rgb(x, y);
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let sat = r.max(g).max(b) - r.min(g).min(b);
            luma_sum += luma;
            sat_sum += sat;
            count += 1;
            if let Some(pl) = prev_luma {
                grad_sum += (luma - pl).abs();
                grad_count += 1;
            }
            prev_luma = Some(luma);
            x += step_x;
        }
        y += step_y;
    }

    if count == 0 || grad_count == 0 {
        return None;
    }
    Some((
        luma_sum / count as f64,
        sat_sum / count as f64,
        grad_sum / grad_count as f64,
    ))
}

/// Multi-signal structural verification of PoE 2's outer left-side Stash panel chrome around the
/// calibrated inner pane (`inner_ox`, `inner_oy`, `inner_w`, `inner_h`):
/// - Dark neutral left & right vertical stone/metal bezels (`luma <= 52`, `sat <= 24`)
/// - Dark neutral low-variance bottom search-bar footer (`luma 4..=68`, `sat <= 28`, `std <= 24`,
///   segmented into 3 horizontal thirds so a bottom-row item tooltip covering one corner still passes)
/// - Crisp horizontal pane boundary separating the inner pane from the bottom search bar
///
/// Deliberately does NOT inspect the top tab strip so custom brightly-colored PoE 2 stash tabs
/// NEVER cause chrome verification failures!
pub fn verify_stash_panel_chrome(
    expanded: &BgraFrame,
    inner_ox: u32,
    inner_oy: u32,
    inner_w: u32,
    inner_h: u32,
) -> StashChromeCheck {
    let mut bezel_checked = 0u8;
    let mut bezel_passed = 0u8;
    let mut bottom_checked = false;
    let mut bottom_passed = false;
    let mut boundary_checked = false;
    let mut boundary_passed = false;
    let mut failed_parts: Vec<&'static str> = Vec::new();

    let y_mid0 = inner_oy + (f64::from(inner_h) * 0.08).round() as u32;
    let y_mid1 = inner_oy + (f64::from(inner_h) * 0.92).round() as u32;

    // Verify the stash-specific controls as well as the shared panel artwork.
    let header_check =
        verify_stash_header_anchor(expanded, inner_ox, inner_oy, inner_w, inner_h);
    if !header_check.passed {
        let banner_ok = header_check.header_zncc >= STASH_HEADER_MIN_LUMA_ZNCC
            && header_check.header_grad >= STASH_HEADER_MIN_GRAD_CORR;
        let title_ok = header_check.title_zncc >= STASH_TITLE_MIN_LUMA_ZNCC
            && header_check.title_grad >= STASH_TITLE_MIN_GRAD_CORR;
        if banner_ok && title_ok {
            failed_parts.push("stash_toolbar");
        } else if banner_ok {
            failed_parts.push("stash_header_title");
        } else {
            failed_parts.push("stash_header");
        }
    }

    // 1. Left vertical bezel (strictly proportional to inner_w; allows themed tab border tint
    //    such as Essence blue / Breach purple / Abyss green while staying dark)
    let left_margin = (f64::from(inner_w) * 0.018).round() as u32;
    if inner_ox >= 4 && left_margin >= 3 {
        let lx0 = inner_ox.saturating_sub(left_margin);
        let lx1 = inner_ox.saturating_sub(1);
        if let Some((luma, sat, _std)) = measure_strip_luma_sat_std(expanded, lx0, y_mid0, lx1, y_mid1)
        {
            bezel_checked += 1;
            if luma <= 62.0 && sat <= 60.0 {
                bezel_passed += 1;
            }
        }
    }

    // 2. Right vertical bezel (strictly proportional to inner_w)
    let right_start = inner_ox + inner_w + 1;
    let right_end = inner_ox + inner_w + (f64::from(inner_w) * 0.020).round().max(4.0) as u32;
    if right_end <= expanded.width && right_end > right_start + 2 {
        if let Some((luma, sat, _std)) =
            measure_strip_luma_sat_std(expanded, right_start, y_mid0, right_end, y_mid1)
        {
            bezel_checked += 1;
            if luma <= 58.0 && sat <= 56.0 {
                bezel_passed += 1;
            }
        }
    }
    if bezel_checked > 0 && bezel_passed == 0 {
        failed_parts.push("bezel");
    }

    // 3. Bottom search-bar strip (strongest PoE 2 Stash UI invariant, gamma/HDR tolerant +
    //    3-segment fallback so bottom-row tooltips overlapping one side never fail chrome!)
    let bot_x0 = inner_ox + (f64::from(inner_w) * 0.05).round() as u32;
    let bot_x1 = inner_ox + (f64::from(inner_w) * 0.95).round() as u32;
    let bot_y0 = inner_oy + inner_h + (f64::from(inner_h) * 0.010).round().max(2.0) as u32;
    let bot_y1 = inner_oy + inner_h + (f64::from(inner_h) * 0.068).round().max(6.0) as u32;
    if bot_y1 <= expanded.height && bot_y1 > bot_y0 + 2 {
        if let Some((luma, sat, std)) =
            measure_strip_luma_sat_std(expanded, bot_x0, bot_y0, bot_x1, bot_y1)
        {
            bottom_checked = true;
            if (4.0..=68.0).contains(&luma) && sat <= 28.0 && std <= 24.0 {
                bottom_passed = true;
            } else {
                // Segment into 3 horizontal thirds: pass if at least 2 thirds are clean search bar
                let seg_w = (bot_x1.saturating_sub(bot_x0)) / 3;
                if seg_w >= 8 {
                    let mut seg_ok = 0u8;
                    for s_idx in 0..3u32 {
                        let sx0 = bot_x0 + s_idx * seg_w;
                        let sx1 = if s_idx == 2 { bot_x1 } else { sx0 + seg_w };
                        if let Some((sl, ss, sstd)) =
                            measure_strip_luma_sat_std(expanded, sx0, bot_y0, sx1, bot_y1)
                        {
                            if (4.0..=68.0).contains(&sl) && ss <= 28.0 && sstd <= 22.0 {
                                seg_ok += 1;
                            }
                        }
                    }
                    if seg_ok >= 2 {
                        bottom_passed = true;
                    }
                }
                if !bottom_passed {
                    failed_parts.push("search_bar");
                }
            }
        }
    }

    // 4. Crisp horizontal pane boundary directly along the bottom pane frame edge:
    //    PoE 2's horizontal border divider has very low row-wise horizontal gradient (`~1.0-3.5`)
    //    even on theme-tinted tabs (Essence/Breach/Ritual/Abyss), unlike textured Hideout terrain.
    let bnd_x0 = inner_ox + (f64::from(inner_w) * 0.06).round() as u32;
    let bnd_x1 = inner_ox + (f64::from(inner_w) * 0.94).round() as u32;
    let bnd_y0 = (inner_oy + inner_h).saturating_sub(2);
    let bnd_y1 = (inner_oy + inner_h + (f64::from(inner_h) * 0.012).round().max(3.0) as u32)
        .min(expanded.height);
    if bnd_y1 > bnd_y0 + 1 {
        if let Some((luma, _sat, hgrad)) =
            measure_horizontal_boundary(expanded, bnd_x0, bnd_y0, bnd_x1, bnd_y1)
        {
            boundary_checked = true;
            if luma <= 76.0 && hgrad <= 8.5 {
                boundary_passed = true;
            } else {
                failed_parts.push("boundary");
            }
        }
    }

    // Require: positive `"STASH"` header anchor passes + bottom search bar passes + at least 1
    // vertical bezel passes + at least 2 of `{left_bezel, right_bezel, horizontal_boundary}` pass
    // simultaneously (zero single-heuristic triggers, zero colored-tab-strip sensitivity!).
    let border_checked = bezel_checked + u8::from(boundary_checked);
    let border_passed = bezel_passed + u8::from(boundary_passed);
    let ok = header_check.passed
        && bottom_checked
        && bottom_passed
        && bezel_passed >= 1
        && border_checked >= 2
        && border_passed >= 2;
    if !ok && bezel_checked > 0 && bezel_passed < bezel_checked && !failed_parts.contains(&"bezel")
    {
        failed_parts.push("bezel");
    }

    StashChromeCheck {
        passed: ok,
        reason: if ok {
            "ok".to_string()
        } else if failed_parts.is_empty() {
            "bezel".to_string()
        } else {
            failed_parts.join(",")
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectorAction {
    None,
    SwitchTab {
        tab_key: String,
        sub_tab_key: Option<String>,
        take_visibility_ownership: bool,
    },
    SwitchSubTabOnly {
        tab_key: String,
        sub_tab_key: String,
    },
    AutoHide,
}

/// Evaluates whether a hysteresis transition should execute given manual override state,
/// visibility ownership, and explicit Regular/Empty stash detection.
///
/// When `is_regular_empty` persists for 2 consecutive frames (outside the 8s manual pause),
/// `DetectorAction::AutoHide` fires unconditionally so opening an empty/mixed regular stash tab
/// ALWAYS clears any lingering specialty overlay cleanly.
#[cfg(test)]
pub fn step_detector_policy(
    hysteresis: &mut TabDetectorHysteresis,
    matched: Option<&VisualTabMatch>,
    is_regular_empty: bool,
    manual_override_active: bool,
    auto_detect_owns_visibility: bool,
) -> DetectorAction {
    step_detector_policy_with_hints(
        hysteresis,
        matched,
        is_regular_empty,
        manual_override_active,
        auto_detect_owns_visibility,
        OpenFrameHints::default(),
    )
}

/// Evaluates whether a hysteresis transition should execute given manual override state,
/// visibility ownership, explicit Regular/Empty stash detection, and open-stash instant hints.
pub fn step_detector_policy_with_hints(
    hysteresis: &mut TabDetectorHysteresis,
    matched: Option<&VisualTabMatch>,
    is_regular_empty: bool,
    manual_override_active: bool,
    auto_detect_owns_visibility: bool,
    hints: OpenFrameHints,
) -> DetectorAction {
    if manual_override_active {
        hysteresis.sync_baseline(matched);
        return DetectorAction::None;
    }

    let was_open = hysteresis.is_open();

    if matched.is_none() && is_regular_empty {
        hysteresis.regular_empty_streak = hysteresis.regular_empty_streak.saturating_add(1);
    } else {
        hysteresis.regular_empty_streak = 0;
    }

    let transition = hysteresis.observe_with_hints(matched, hints);

    // Explicit Regular/Empty tab auto-hides immediately on 1 frame when `hints.instant_hide` is
    // active (player clicked from an open specialty tab into a regular tab), or after 2 frames
    // otherwise — even if the user had toggled manually.
    if is_regular_empty
        && matched.is_none()
        && (hysteresis.regular_empty_streak == HYSTERESIS_FRAMES
            || (was_open && hints.instant_hide))
    {
        // The next frame is already hidden and would otherwise fire a second hide.
        hysteresis.regular_empty_streak = HYSTERESIS_FRAMES;
        return DetectorAction::AutoHide;
    }

    match transition {
        HysteresisTransition::NoChange => DetectorAction::None,
        HysteresisTransition::ShowOrSwitchTab {
            tab_key,
            sub_tab_key,
        } => DetectorAction::SwitchTab {
            tab_key,
            sub_tab_key,
            take_visibility_ownership: true,
        },
        HysteresisTransition::SwitchSubTabOnly {
            tab_key,
            sub_tab_key,
        } => DetectorAction::SwitchSubTabOnly {
            tab_key,
            sub_tab_key,
        },
        HysteresisTransition::HideStashClosed => {
            if auto_detect_owns_visibility {
                DetectorAction::AutoHide
            } else {
                DetectorAction::None
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Read-Only Open-Stash Input Watcher (GetAsyncKeyState only; zero hooks/BitBlt)
// ---------------------------------------------------------------------------

/// Lightweight read-only input-edge watcher active ONLY while `StashOpen` is active and PoE 2
/// is focused. Polls `VK_LBUTTON` (mouse-down AND release, since PoE 2 switches tabs on mouse-down),
/// `VK_LEFT`, `VK_RIGHT`, `VK_ESCAPE`, `VK_SPACE`, and `VK_TAB` via Win32
/// `GetAsyncKeyState` checking `(state & 0x8001) != 0` — zero hooks, zero memory reading, zero `BitBlt`.
#[derive(Debug, Default, Clone)]
pub struct OpenStashInputWatcher {
    prev_down: [bool; 6],
    initialized: bool,
}

impl OpenStashInputWatcher {
    /// Seeds current key states without triggering so held keys from before stash open are ignored.
    pub fn sync_current(&mut self) {
        let (down, _active_or_tapped) = read_open_stash_key_states();
        self.prev_down = down;
        self.initialized = true;
    }

    pub fn reset(&mut self) {
        self.prev_down = [false; 6];
        self.initialized = false;
    }

    /// Reads current Win32 key states and returns `true` when a left-click (mouse-down, release,
    /// or fast micro-click) or tab/close key (`Left`, `Right`, `Esc`, `Space`, `Tab`) occurred.
    pub fn poll_triggered(&mut self) -> bool {
        let (down, active_or_tapped) = read_open_stash_key_states();
        self.observe_states(down, active_or_tapped)
    }

    /// Pure edge detector suitable for unit testing without Win32 calls.
    /// Layout: `[LBUTTON, LEFT, RIGHT, ESCAPE, SPACE, TAB]`.
    /// `down` is `(state & 0x8000) != 0`; `active_or_tapped` is `(state & 0x8001) != 0`.
    pub fn observe_states(&mut self, down: [bool; 6], active_or_tapped: [bool; 6]) -> bool {
        if !self.initialized {
            self.prev_down = down;
            self.initialized = true;
            return false;
        }

        // Index 0 (`VK_LBUTTON`): trigger on mouse-down (`!prev && down`, PoE 2 switches tabs on
        // mouse-down!), mouse-up release (`prev && !down`), AND ultra-fast clicks between
        // slices (`!prev && active_or_tapped`). Does NOT re-fire continuously while held down.
        let lbutton_triggered =
            (self.prev_down[0] != down[0]) || (!self.prev_down[0] && active_or_tapped[0]);

        // Indices 1..6 (`VK_LEFT`, `VK_RIGHT`, `VK_ESCAPE`, `VK_SPACE`, `VK_TAB`): trigger on
        // rising edge or brief tap (`!prev && (state & 0x8001) != 0`).
        let mut nav_or_close_triggered = false;
        for idx in 1..6 {
            if !self.prev_down[idx] && (down[idx] || active_or_tapped[idx]) {
                nav_or_close_triggered = true;
                break;
            }
        }

        self.prev_down = down;
        lbutton_triggered || nav_or_close_triggered
    }
}

#[cfg(windows)]
fn read_open_stash_key_states() -> ([bool; 6], [bool; 6]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_LEFT, VK_RIGHT, VK_SPACE, VK_TAB,
    };
    let vks = [
        i32::from(VK_LBUTTON.0),
        i32::from(VK_LEFT.0),
        i32::from(VK_RIGHT.0),
        i32::from(VK_ESCAPE.0),
        i32::from(VK_SPACE.0),
        i32::from(VK_TAB.0),
    ];
    let mut down = [false; 6];
    let mut active_or_tapped = [false; 6];
    for (idx, vk) in vks.iter().enumerate() {
        let bits = unsafe { GetAsyncKeyState(*vk) } as u16;
        down[idx] = (bits & 0x8000) != 0;
        active_or_tapped[idx] = (bits & 0x8001) != 0;
    }
    (down, active_or_tapped)
}

#[cfg(not(windows))]
fn read_open_stash_key_states() -> ([bool; 6], [bool; 6]) {
    ([false; 6], [false; 6])
}

// ---------------------------------------------------------------------------
// Clean 4-State Adaptive Hideout Poll Scheduler (Decoupled from OverlayVisible)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdaptivePollPhase {
    /// Outside Hideout, PoE 2 unfocused/minimized, or Manual Hotkey Only (0% CPU, zero BitBlt).
    Paused,
    /// Idle, backing off further after a sustained absence of the stash.
    Closed { idle_since: Instant },
    /// A second capture must confirm a stable stash panel.
    ConfirmingOpen {
        chrome_streak: u8,
        unstable_ticks: u8,
    },
    /// State 3 (`chrome == true`): Stash panel is OPEN across BOTH Specialty & Regular/Quad/Map/Gem tabs!
    /// Never enters post-close cooldown, never drops to closed idle, never runs `MotionStabilityGate`.
    StashOpen { burst_ticks_left: u8 },
    /// Briefly recheck after losing the panel before dropping to idle.
    PostCloseCooldown,
}

#[derive(Debug, Clone)]
pub struct AdaptivePollScheduler {
    phase: AdaptivePollPhase,
}

impl Default for AdaptivePollScheduler {
    fn default() -> Self {
        Self {
            phase: AdaptivePollPhase::Paused,
        }
    }
}

impl AdaptivePollScheduler {
    #[cfg(test)]
    pub fn phase(&self) -> AdaptivePollPhase {
        self.phase
    }

    /// True while `StashOpen` is active (whether the current tab is a Specialty Tab OR a Regular tab!).
    pub fn is_stash_open(&self) -> bool {
        matches!(self.phase, AdaptivePollPhase::StashOpen { .. })
    }

    /// Watch for input between captures only while the panel is open.
    pub fn is_watching_open_input(&self) -> bool {
        self.is_stash_open()
    }

    /// Called when outside Hideout, PoE 2 is unfocused/minimized, or Manual Hotkey Only is active.
    /// Guarantees zero `BitBlt` and minimal wakeups.
    pub fn on_paused(&mut self) -> Duration {
        self.phase = AdaptivePollPhase::Paused;
        Duration::from_millis(POLL_PAUSED_MS)
    }

    /// Called while interactive Calibration Mode or Live Diagnostics is actively open.
    pub fn on_calibration_or_diag(&mut self) -> Duration {
        Duration::from_millis(POLL_CALIBRATION_OR_DIAG_MS)
    }

    /// Called when `OpenStashInputWatcher` observes a mouse-down/release click or tab/close keypress
    /// while `StashOpen`. Give the game a short time to draw the new selection.
    pub fn on_open_input_triggered(&mut self) -> Duration {
        if self.is_stash_open() {
            self.phase = AdaptivePollPhase::StashOpen {
                burst_ticks_left: POLL_INPUT_BURST_TICKS,
            };
        }
        Duration::from_millis(POLL_INPUT_BURST_SETTLE_MS)
    }

    /// Keep the cadence independent of capture and matching cost. Leave time
    /// for the game if a slow capture already consumed the entire interval.
    fn remaining_delay(period: Duration, elapsed: Duration, pending: bool) -> Duration {
        let target = if pending {
            period.min(Duration::from_millis(POLL_INPUT_BURST_STEP_MS))
        } else {
            period
        };
        target.saturating_sub(elapsed).max(Duration::from_millis(4))
    }

    /// Advances the 4-state Hideout scheduler strictly from `verify_stash_panel_chrome` and
    /// chrome-only motion stability — completely decoupled from whether the active tab is a
    /// Specialty Tab or a Regular/Quad/Map/Gem tab!
    pub fn on_hideout_tick(
        &mut self,
        now: Instant,
        chrome_passed: bool,
        chrome_motion_stable: bool,
    ) -> Duration {
        match self.phase {
            AdaptivePollPhase::Paused | AdaptivePollPhase::PostCloseCooldown => {
                if chrome_passed {
                    self.phase = AdaptivePollPhase::ConfirmingOpen {
                        chrome_streak: 1,
                        unstable_ticks: 0,
                    };
                    Duration::from_millis(POLL_CONFIRM_OPEN_MS)
                } else {
                    self.phase = AdaptivePollPhase::Closed { idle_since: now };
                    Duration::from_millis(POLL_IDLE_SLOW_MS)
                }
            }
            AdaptivePollPhase::Closed { idle_since } => {
                if chrome_passed {
                    self.phase = AdaptivePollPhase::ConfirmingOpen {
                        chrome_streak: 1,
                        unstable_ticks: 0,
                    };
                    Duration::from_millis(POLL_CONFIRM_OPEN_MS)
                } else if now.saturating_duration_since(idle_since)
                    >= Duration::from_secs(POLL_IDLE_DEEP_AFTER_SECS)
                {
                    Duration::from_millis(POLL_IDLE_DEEP_MS)
                } else {
                    Duration::from_millis(POLL_IDLE_SLOW_MS)
                }
            }
            AdaptivePollPhase::ConfirmingOpen {
                chrome_streak,
                unstable_ticks,
            } => {
                if !chrome_passed {
                    self.phase = AdaptivePollPhase::Closed { idle_since: now };
                    return Duration::from_millis(POLL_IDLE_SLOW_MS);
                }
                if chrome_motion_stable {
                    let next_streak = chrome_streak.saturating_add(1);
                    if next_streak >= CONFIRM_OPEN_CHROME_TICKS {
                        self.phase = AdaptivePollPhase::StashOpen {
                            burst_ticks_left: 0,
                        };
                        Duration::from_millis(POLL_STASH_OPEN_STEADY_MS)
                    } else {
                        self.phase = AdaptivePollPhase::ConfirmingOpen {
                            chrome_streak: next_streak,
                            unstable_ticks: 0,
                        };
                        Duration::from_millis(POLL_CONFIRM_OPEN_MS)
                    }
                } else if unstable_ticks == 0 {
                    // Allow a single settle tick (e.g., 1-frame UI fade-in), then require static chrome
                    self.phase = AdaptivePollPhase::ConfirmingOpen {
                        chrome_streak,
                        unstable_ticks: 1,
                    };
                    Duration::from_millis(POLL_CONFIRM_OPEN_MS)
                } else {
                    // Sustained motion on outer chrome strips (Hideout walking) -> reject back to Closed
                    self.phase = AdaptivePollPhase::Closed { idle_since: now };
                    Duration::from_millis(POLL_IDLE_SLOW_MS)
                }
            }
            AdaptivePollPhase::StashOpen { burst_ticks_left } => {
                // NEVER run MotionStabilityGate and NEVER enter PostCloseCooldown while `chrome == true`!
                if !chrome_passed {
                    self.phase = AdaptivePollPhase::PostCloseCooldown;
                    return Duration::from_millis(POLL_POST_CLOSE_COOLDOWN_MS);
                }
                if burst_ticks_left > 1 {
                    self.phase = AdaptivePollPhase::StashOpen {
                        burst_ticks_left: burst_ticks_left - 1,
                    };
                    Duration::from_millis(POLL_INPUT_BURST_STEP_MS)
                } else {
                    self.phase = AdaptivePollPhase::StashOpen {
                        burst_ticks_left: 0,
                    };
                    Duration::from_millis(POLL_STASH_OPEN_STEADY_MS)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Read-Only Win32 GDI BitBlt Capture (ZERO memory reading, ZERO mouse hooks)
// ---------------------------------------------------------------------------

/// Persistent per-thread GDI memory DC + compatible bitmap + reusable pixel buffer so
/// background Hideout polling avoids per-tick `CreateCompatibleBitmap` / `Vec` heap churn.
#[cfg(windows)]
struct ReusableGdiCapturer {
    mem_dc: windows::Win32::Graphics::Gdi::HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    old_obj: windows::Win32::Graphics::Gdi::HGDIOBJ,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

#[cfg(windows)]
impl Default for ReusableGdiCapturer {
    fn default() -> Self {
        use windows::Win32::Graphics::Gdi::{HBITMAP, HDC, HGDIOBJ};
        Self {
            mem_dc: HDC(std::ptr::null_mut()),
            bitmap: HBITMAP(std::ptr::null_mut()),
            old_obj: HGDIOBJ(std::ptr::null_mut()),
            width: 0,
            height: 0,
            pixels: Vec::new(),
        }
    }
}

#[cfg(windows)]
impl ReusableGdiCapturer {
    fn release_surfaces(&mut self) {
        use windows::Win32::Graphics::Gdi::{
            DeleteDC, DeleteObject, SelectObject, HBITMAP, HDC, HGDIOBJ,
        };
        unsafe {
            if !self.mem_dc.is_invalid() && !self.old_obj.is_invalid() {
                let _ = SelectObject(self.mem_dc, self.old_obj);
                self.old_obj = HGDIOBJ(std::ptr::null_mut());
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
                self.bitmap = HBITMAP(std::ptr::null_mut());
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = HDC(std::ptr::null_mut());
            }
        }
        self.width = 0;
        self.height = 0;
        // Reclaim heap pixel buffer (~8.5 MB at 4K) whenever PoE 2 exits or pauses
        self.pixels = Vec::new();
    }

    fn capture(&mut self, x: i32, y: i32, width: u32, height: u32) -> Option<BgraFrame> {
        use std::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, GetDC, GetDIBits, ReleaseDC,
            SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
        };

        if width < 32 || height < 32 || width > 4096 || height > 4096 {
            return None;
        }

        unsafe {
            let screen_dc = GetDC(HWND(std::ptr::null_mut()));
            if screen_dc.is_invalid() {
                return None;
            }

            if self.mem_dc.is_invalid()
                || self.bitmap.is_invalid()
                || self.width != width
                || self.height != height
            {
                self.release_surfaces();
                let mem_dc = CreateCompatibleDC(screen_dc);
                if mem_dc.is_invalid() {
                    ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
                    return None;
                }
                let bitmap = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);
                if bitmap.is_invalid() {
                    let _ = windows::Win32::Graphics::Gdi::DeleteDC(mem_dc);
                    ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
                    return None;
                }
                self.mem_dc = mem_dc;
                self.bitmap = bitmap;
                self.old_obj = windows::Win32::Graphics::Gdi::HGDIOBJ(std::ptr::null_mut());
                self.width = width;
                self.height = height;
            }

            // Select bitmap strictly for BitBlt, then immediately deselect BEFORE calling
            // GetDIBits (Microsoft's GDI contract forbids calling GetDIBits on a selected HBITMAP).
            let prev_obj = SelectObject(self.mem_dc, self.bitmap);
            if prev_obj.is_invalid() {
                ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
                return None;
            }
            let blt_ok = BitBlt(
                self.mem_dc,
                0,
                0,
                width as i32,
                height as i32,
                screen_dc,
                x,
                y,
                SRCCOPY,
            )
            .is_ok();
            let _ = SelectObject(self.mem_dc, prev_obj);
            ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);

            if !blt_ok {
                return None;
            }

            let needed = (width * height * 4) as usize;
            if self.pixels.len() != needed {
                self.pixels.resize(needed, 0);
            }
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let lines = GetDIBits(
                self.mem_dc,
                self.bitmap,
                0,
                height,
                Some(self.pixels.as_mut_ptr() as *mut c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                // Swap out the reusable backing vector into BgraFrame (reclaimed by `recycle`)
                let data = std::mem::take(&mut self.pixels);
                Some(BgraFrame {
                    width,
                    height,
                    data,
                })
            } else {
                None
            }
        }
    }

    fn recycle(&mut self, frame: BgraFrame) {
        if frame.data.capacity() >= self.pixels.capacity() {
            self.pixels = frame.data;
        }
    }
}

#[cfg(windows)]
impl Drop for ReusableGdiCapturer {
    fn drop(&mut self) {
        self.release_surfaces();
    }
}

#[cfg(not(windows))]
#[derive(Default)]
struct ReusableGdiCapturer;

#[cfg(not(windows))]
impl ReusableGdiCapturer {
    fn release_surfaces(&mut self) {}
    fn capture(&mut self, _x: i32, _y: i32, _width: u32, _height: u32) -> Option<BgraFrame> {
        None
    }
    fn recycle(&mut self, _frame: BgraFrame) {}
}

#[cfg(windows)]
fn capture_screen_rect_bgra(x: i32, y: i32, width: u32, height: u32) -> Option<BgraFrame> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        SRCCOPY,
    };

    if width < 32 || height < 32 || width > 4096 || height > 4096 {
        return None;
    }

    unsafe {
        let screen_dc = GetDC(HWND(std::ptr::null_mut()));
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
            return None;
        }
        let bitmap = CreateCompatibleBitmap(screen_dc, width as i32, height as i32);
        if bitmap.is_invalid() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
            return None;
        }

        let old_obj = SelectObject(mem_dc, bitmap);
        if old_obj.is_invalid() {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
            return None;
        }
        let blt_ok = BitBlt(
            mem_dc,
            0,
            0,
            width as i32,
            height as i32,
            screen_dc,
            x,
            y,
            SRCCOPY,
        )
        .is_ok();
        // Restore previous object BEFORE calling GetDIBits (Win32 GDI contract requires HBITMAP unselected)
        let _ = SelectObject(mem_dc, old_obj);

        let mut frame = None;
        if blt_ok {
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(
                mem_dc,
                bitmap,
                0,
                height,
                Some(pixels.as_mut_ptr() as *mut c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                frame = Some(BgraFrame {
                    width,
                    height,
                    data: pixels,
                });
            }
        }

        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
        frame
    }
}

#[cfg(not(windows))]
fn capture_screen_rect_bgra(_x: i32, _y: i32, _width: u32, _height: u32) -> Option<BgraFrame> {
    None
}

fn resolve_game_resolution_key(app: &AppHandle, bounds: GameRect, dpi_scale_pct: u32) -> String {
    let scale = if dpi_scale_pct > 0 {
        (f64::from(dpi_scale_pct) / 100.0).clamp(0.5, 4.0)
    } else {
        app.get_webview_window("hud")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0)
    };
    format_resolution_key(bounds.width, bounds.height, scale)
}

fn build_capture_exclusion_warning(hud_excluded: bool) -> Option<String> {
    if hud_excluded {
        None
    } else {
        Some(
            "HUD capture exclusion (WDA_EXCLUDEFROMCAPTURE) is not active — BitBlt may see overlay pixels on older Windows builds."
                .to_string(),
        )
    }
}

/// On-demand 2Hz Diagnostics snapshot callable from Calibration Mode, Stash Tracker, or Settings.
/// Works even when `main` window has focus (as long as PoE 2 is open and not minimized).
pub fn evaluate_diagnostics_snapshot(
    app: &AppHandle,
    db: &Database,
    calibration_override: Option<StashOverlayCalibration>,
) -> AppResult<TabDetectorDiagnostics> {
    let overlay_state = app.state::<OverlayRuntimeState>();
    let now = unix_timestamp();

    if let Ok(mut until) = overlay_state.diagnostics_active_until.lock() {
        *until = now + 5;
    }

    let settings = db.get_settings()?;
    let setup = db.get_stash_setup_config(&settings.league)?;

    let mut hud_excluded = overlay_state
        .hud_excluded_from_capture
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    if !hud_excluded {
        hud_excluded = exclude_window_from_capture(app, "hud");
    }

    let gw = query_game_window_state();
    if let Ok(mut guard) = overlay_state.game_window.lock() {
        *guard = gw.clone();
    }

    let (calibration_mode, draft_cal, manual_until, cached_hyst) = {
        let cal_m = overlay_state
            .stash_calibration_mode
            .lock()
            .map(|g| *g)
            .unwrap_or(false);
        let d_cal = overlay_state
            .calibration_draft
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let m_until = overlay_state
            .manual_override_until
            .lock()
            .map(|g| *g)
            .unwrap_or(0);
        let h_str = overlay_state
            .auto_detect_status
            .lock()
            .map(|g| g.hysteresis_state.clone())
            .unwrap_or_default();
        (cal_m, d_cal, m_until, h_str)
    };

    let manual_remaining = (manual_until - now).max(0) as u32;
    let fg_binding = gw.foreground_binding();
    let auto_detect_running = setup.stash_auto_detect
        && fg_binding.is_some_and(verify_foreground_game_binding)
        && gw.bounds.is_some();

    let Some(bounds) = gw.bounds else {
        let res_key = "default".to_string();
        let (_, custom_tabs) = load_custom_fingerprints_map(db, &res_key);
        let neg_count = db
            .list_stash_negative_fingerprints(None)
            .map(|v| v.len())
            .unwrap_or(0);
        let diag = TabDetectorDiagnostics {
            poe_detected: gw.detected,
            poe_foreground: gw.focused,
            poe_window_title: gw.window_title,
            auto_detect_enabled: setup.stash_auto_detect,
            auto_detect_running: false,
            hud_excluded_from_capture: hud_excluded,
            capture_exclusion_warning: build_capture_exclusion_warning(hud_excluded),
            resolution_key: res_key,
            is_calibrated: false,
            captured_rect: None,
            mean_luma: 0.0,
            luma_std: 0.0,
            is_black_frame: false,
            frame_warning: Some(if gw.minimized {
                "Path of Exile 2 is minimized — restore the game window to capture."
            } else {
                "Path of Exile 2 window not detected."
            }
            .to_string()),
            thumbnail_data_url: None,
            active_threshold: ACTIVE_SIMILARITY_THRESHOLD,
            frame_classification: "non_stash".to_string(),
            regular_empty_score: 0.0,
            regular_grid_score: 0.0,
            negative_fp_score: 0.0,
            suppression_reason: None,
            negative_sample_count: neg_count,
            top_candidates: Vec::new(),
            matched_tab_key: None,
            matched_sub_tab_key: None,
            chrome_pass: false,
            chrome_reason: None,
            hysteresis_state: if cached_hyst.is_empty() {
                "Idle (waiting for PoE 2)".to_string()
            } else {
                cached_hyst
            },
            manual_override_remaining_secs: manual_remaining,
            custom_fingerprint_tabs: custom_tabs,
            updated_at: now,
        };
        if let Ok(mut guard) = overlay_state.latest_diagnostics.lock() {
            *guard = diag.clone();
        }
        return Ok(diag);
    };

    let res_key = resolve_game_resolution_key(app, bounds, gw.dpi_scale_pct);
    let stored_cal = db
        .get_stash_overlay_calibration(&res_key)
        .unwrap_or_else(|_| StashOverlayCalibration::default_for_key(&res_key));
    let is_calibrated = stored_cal.updated_at > 0;
    let cal = calibration_override
        .or(if calibration_mode { draft_cal } else { None })
        .unwrap_or(stored_cal);

    let rect = compute_capture_physical_rect(bounds, &cal);
    let plan = compute_expanded_stash_capture_rect(bounds, rect);
    let (custom_map, custom_tabs) = load_custom_fingerprints_map(db, &res_key);
    let user_negatives = load_negative_fingerprints(db, &res_key);
    let neg_count = db
        .list_stash_negative_fingerprints(Some(&res_key))
        .map(|v| v.len())
        .unwrap_or(0);

    // Strictly refuse live screen capture whenever validated PoE 2 is NOT the active foreground window
    // (never capture ExileVault, browsers, or other desktop apps behind Diagnostics/Calibration).
    let Some(binding) = fg_binding.filter(|b| verify_foreground_game_binding(*b)) else {
        let cached_prev = overlay_state
            .latest_diagnostics
            .lock()
            .ok()
            .map(|g| g.clone());
        let diag = TabDetectorDiagnostics {
            poe_detected: gw.detected,
            poe_foreground: false,
            poe_window_title: gw.window_title,
            auto_detect_enabled: setup.stash_auto_detect,
            auto_detect_running: false,
            hud_excluded_from_capture: hud_excluded,
            capture_exclusion_warning: build_capture_exclusion_warning(hud_excluded),
            resolution_key: res_key,
            is_calibrated,
            captured_rect: Some(rect),
            mean_luma: cached_prev.as_ref().map_or(0.0, |p| p.mean_luma),
            luma_std: cached_prev.as_ref().map_or(0.0, |p| p.luma_std),
            is_black_frame: false,
            frame_warning: Some(
                "Switch focus to Path of Exile 2 to inspect live stash frames.".to_string(),
            ),
            thumbnail_data_url: cached_prev.and_then(|p| p.thumbnail_data_url),
            active_threshold: ACTIVE_SIMILARITY_THRESHOLD,
            frame_classification: "non_stash".to_string(),
            regular_empty_score: 0.0,
            regular_grid_score: 0.0,
            negative_fp_score: 0.0,
            suppression_reason: Some("poe_not_foreground".to_string()),
            negative_sample_count: neg_count,
            top_candidates: Vec::new(),
            matched_tab_key: None,
            matched_sub_tab_key: None,
            chrome_pass: false,
            chrome_reason: Some("poe_not_foreground".to_string()),
            hysteresis_state: if cached_hyst.is_empty() {
                "Paused (PoE 2 not focused)".to_string()
            } else {
                cached_hyst
            },
            manual_override_remaining_secs: manual_remaining,
            custom_fingerprint_tabs: custom_tabs,
            updated_at: now,
        };
        return Ok(diag);
    };

    if !verify_foreground_game_binding(binding) {
        return Err(AppError::InvalidInput(
            "Switch focus to Path of Exile 2 to inspect live stash frames.".to_string(),
        ));
    }

    let Some(expanded) = capture_screen_rect_bgra(
        plan.capture_rect.x,
        plan.capture_rect.y,
        plan.capture_rect.width,
        plan.capture_rect.height,
    ) else {
        let diag = TabDetectorDiagnostics {
            poe_detected: gw.detected,
            poe_foreground: gw.focused,
            poe_window_title: gw.window_title,
            auto_detect_enabled: setup.stash_auto_detect,
            auto_detect_running,
            hud_excluded_from_capture: hud_excluded,
            capture_exclusion_warning: build_capture_exclusion_warning(hud_excluded),
            resolution_key: res_key,
            is_calibrated,
            captured_rect: Some(rect),
            mean_luma: 0.0,
            luma_std: 0.0,
            is_black_frame: true,
            frame_warning: Some(
                "Win32 BitBlt capture returned empty — check display mode (Windowed Fullscreen)."
                    .to_string(),
            ),
            thumbnail_data_url: None,
            active_threshold: ACTIVE_SIMILARITY_THRESHOLD,
            frame_classification: "non_stash".to_string(),
            regular_empty_score: 0.0,
            regular_grid_score: 0.0,
            negative_fp_score: 0.0,
            suppression_reason: None,
            negative_sample_count: neg_count,
            top_candidates: Vec::new(),
            matched_tab_key: None,
            matched_sub_tab_key: None,
            chrome_pass: false,
            chrome_reason: Some("capture_failed".to_string()),
            hysteresis_state: if cached_hyst.is_empty() {
                "Capture failed".to_string()
            } else {
                cached_hyst
            },
            manual_override_remaining_secs: manual_remaining,
            custom_fingerprint_tabs: custom_tabs,
            updated_at: now,
        };
        if let Ok(mut guard) = overlay_state.latest_diagnostics.lock() {
            *guard = diag.clone();
        }
        return Ok(diag);
    };

    let chrome = verify_stash_panel_chrome(
        &expanded,
        plan.inner_ox,
        plan.inner_oy,
        plan.inner_w,
        plan.inner_h,
    );
    let Some(frame) = expanded.crop(plan.inner_ox, plan.inner_oy, plan.inner_w, plan.inner_h)
    else {
        return Err(AppError::InvalidInput(
            "Failed to crop inner stash pane from expanded capture.".to_string(),
        ));
    };

    let eval = match_stash_frame_detailed(&frame, &custom_map, &user_negatives, (0.0, 0.0));
    let thumb = encode_thumbnail_bmp_data_url(&frame, 112);

    let hyst_text = if manual_remaining > 0 {
        format!("Manual override pause ({manual_remaining}s)")
    } else if eval.frame_classification == "regular_empty" {
        "Suppressed: Regular / Empty Stash".to_string()
    } else if !cached_hyst.is_empty() {
        cached_hyst
    } else if let Some(m) = &eval.matched {
        format!("Matched: {}", m.tab_key)
    } else {
        "Idle (no stash match)".to_string()
    };

    let diag = TabDetectorDiagnostics {
        poe_detected: gw.detected,
        poe_foreground: gw.focused,
        poe_window_title: gw.window_title,
        auto_detect_enabled: setup.stash_auto_detect,
        auto_detect_running,
        hud_excluded_from_capture: hud_excluded,
        capture_exclusion_warning: build_capture_exclusion_warning(hud_excluded),
        resolution_key: res_key,
        is_calibrated,
        captured_rect: Some(rect),
        mean_luma: (eval.frame_stats.mean_luma * 10.0).round() / 10.0,
        luma_std: (eval.frame_stats.luma_std * 10.0).round() / 10.0,
        is_black_frame: eval.frame_stats.is_black_frame,
        frame_warning: eval.frame_stats.frame_warning,
        thumbnail_data_url: thumb,
        active_threshold: ACTIVE_SIMILARITY_THRESHOLD,
        frame_classification: eval.frame_classification,
        regular_empty_score: (eval.regular_empty_score * 1000.0).round() / 1000.0,
        regular_grid_score: (eval.regular_grid_score * 1000.0).round() / 1000.0,
        negative_fp_score: (eval.negative_fp_score * 1000.0).round() / 1000.0,
        suppression_reason: eval.suppression_reason,
        negative_sample_count: neg_count,
        top_candidates: eval.candidates.into_iter().take(3).collect(),
        matched_tab_key: eval.matched.as_ref().map(|m| m.tab_key.clone()),
        matched_sub_tab_key: eval.matched.as_ref().and_then(|m| m.sub_tab_key.clone()),
        chrome_pass: chrome.passed,
        chrome_reason: Some(chrome.reason),
        hysteresis_state: hyst_text,
        manual_override_remaining_secs: manual_remaining,
        custom_fingerprint_tabs: custom_tabs,
        updated_at: now,
    };

    if let Ok(mut guard) = overlay_state.latest_diagnostics.lock() {
        *guard = diag.clone();
    }
    Ok(diag)
}

/// Captures a live GPU-rendered non-slot background fingerprint of the currently open PoE 2
/// stash tab underneath the transparent `hud` window (protected by `WDA_EXCLUDEFROMCAPTURE`).
/// Obeys User Safeguard #2: works whenever `poe_detected && !poe_minimized && bounds.is_some()`.
pub fn capture_live_tab_fingerprint(
    app: &AppHandle,
    db: &Database,
    stash: &StashService,
    league: &str,
    tab_key: &str,
    calibration_override: Option<StashOverlayCalibration>,
) -> AppResult<CapturedFingerprintResult> {
    let key_norm = tab_key.trim().to_ascii_lowercase();
    let reg = get_layout_registry();
    let tab_layout = reg
        .tabs
        .iter()
        .find(|t| t.tab_key.eq_ignore_ascii_case(&key_norm))
        .ok_or_else(|| AppError::InvalidInput(format!("Unknown specialty stash tab '{tab_key}'")))?;

    if tab_layout.layout_kind != "specialty" {
        return Err(AppError::InvalidInput(
            "Live tab fingerprints apply to specialty stash tabs (Abyss, Currency, Socketables, Essence, Breach, Delirium, Ritual, Fragments, Expedition).".to_string(),
        ));
    }

    let _ = exclude_window_from_capture(app, "hud");

    let (gw, binding) = bind_poe2_foreground_for_manual_capture("capture a live tab fingerprint")?;
    let bounds = gw.bounds.ok_or_else(|| {
        AppError::InvalidInput("Could not read Path of Exile 2 client bounds.".to_string())
    })?;

    let res_key = resolve_game_resolution_key(app, bounds, gw.dpi_scale_pct);
    let overlay_state = app.state::<OverlayRuntimeState>();
    let draft_cal = overlay_state
        .calibration_draft
        .lock()
        .ok()
        .and_then(|g| g.clone());

    let cal = calibration_override.or(draft_cal).unwrap_or_else(|| {
        db.get_stash_overlay_calibration(&res_key)
            .unwrap_or_else(|_| StashOverlayCalibration::default_for_key(&res_key))
    });

    let rect = compute_capture_physical_rect(bounds, &cal);
    if !verify_foreground_game_binding(binding) {
        return Err(AppError::InvalidInput(
            "Path of Exile 2 lost foreground focus before capture.".to_string(),
        ));
    }
    let frame = capture_screen_rect_bgra(rect.x, rect.y, rect.width, rect.height).ok_or_else(|| {
        AppError::InvalidInput(
            "Screen capture failed — switch Path of Exile 2 to Windowed Fullscreen (Borderless)."
                .to_string(),
        )
    })?;

    let stats = analyze_frame_stats(&frame);
    if stats.is_black_frame {
        return Err(AppError::InvalidInput(format!(
            "Captured a black frame (Mean Luma {:.1} < 2.0). Switch Path of Exile 2 to Windowed Fullscreen and make sure '{}' is open.",
            stats.mean_luma, tab_layout.display_name
        )));
    }
    if stats.is_flat_frame {
        return Err(AppError::InvalidInput(format!(
            "Captured a flat untextured region (Luma Std {:.1}). Align the calibration box over the open '{}' tab first.",
            stats.luma_std, tab_layout.display_name
        )));
    }

    let patches = extract_live_fingerprint_patches(&frame, tab_layout);
    if patches.len() < 8 {
        return Err(AppError::InvalidInput(
            "Could not extract enough non-slot background patches for this tab.".to_string(),
        ));
    }

    let now = unix_timestamp();
    let patches_json = serde_json::to_string(&patches)?;
    let record = StoredStashTabFingerprint {
        resolution_key: res_key.clone(),
        tab_key: tab_layout.tab_key.clone(),
        patches_json,
        mean_luma: stats.mean_luma,
        captured_at: now,
    };
    db.upsert_stash_tab_fingerprint(&record)?;

    let (_, custom_tabs) = load_custom_fingerprints_map(db, &res_key);
    if let Ok(mut st) = overlay_state.auto_detect_status.lock() {
        st.custom_fingerprint_tabs = custom_tabs.clone();
    }
    let _ = stash.emit_overlay_payload(app, db, league);

    info!(
        "Captured live stash tab fingerprint for '{}' @ {} ({} patches, mean_luma={:.1})",
        tab_layout.tab_key,
        res_key,
        patches.len(),
        stats.mean_luma
    );

    Ok(CapturedFingerprintResult {
        tab_key: tab_layout.tab_key.clone(),
        resolution_key: res_key,
        patch_count: patches.len(),
        mean_luma: (stats.mean_luma * 10.0).round() / 10.0,
        captured_at: now,
        custom_fingerprint_tabs: custom_tabs,
    })
}

/// Captures the currently displayed regular/empty/mixed PoE 2 stash tab as a negative (suppressed)
/// sample in SQLite `stash_negative_fingerprints` so it will never trigger a false overlay.
/// Obeys User Safeguard #2: works whenever `poe_detected && !poe_minimized && bounds.is_some()`.
pub fn capture_negative_stash_fingerprint(
    app: &AppHandle,
    db: &Database,
    stash: &StashService,
    league: &str,
    label: Option<&str>,
    calibration_override: Option<StashOverlayCalibration>,
) -> AppResult<CapturedNegativeFingerprintResult> {
    let _ = exclude_window_from_capture(app, "hud");

    let (gw, binding) = bind_poe2_foreground_for_manual_capture("mark a Regular / Empty tab")?;
    let bounds = gw.bounds.ok_or_else(|| {
        AppError::InvalidInput("Could not read Path of Exile 2 client bounds.".to_string())
    })?;

    let res_key = resolve_game_resolution_key(app, bounds, gw.dpi_scale_pct);
    let overlay_state = app.state::<OverlayRuntimeState>();
    let draft_cal = overlay_state
        .calibration_draft
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let cal = calibration_override.or(draft_cal).unwrap_or_else(|| {
        db.get_stash_overlay_calibration(&res_key)
            .unwrap_or_else(|_| StashOverlayCalibration::default_for_key(&res_key))
    });

    let rect = compute_capture_physical_rect(bounds, &cal);
    if !verify_foreground_game_binding(binding) {
        return Err(AppError::InvalidInput(
            "Path of Exile 2 lost foreground focus before capture.".to_string(),
        ));
    }
    let frame = capture_screen_rect_bgra(rect.x, rect.y, rect.width, rect.height).ok_or_else(|| {
        AppError::InvalidInput(
            "Screen capture failed — switch Path of Exile 2 to Windowed Fullscreen.".to_string(),
        )
    })?;

    let stats = analyze_frame_stats(&frame);
    if stats.is_black_frame {
        return Err(AppError::InvalidInput(format!(
            "Captured a black frame (Mean Luma {:.1} < 2.0). Switch PoE 2 to Windowed Fullscreen first.",
            stats.mean_luma
        )));
    }

    let patches = extract_negative_fingerprint_patches(&frame);
    let patches_json = serde_json::to_string(&patches)?;
    let sample_label = label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Regular / Empty Stash");

    let stored = db.insert_stash_negative_fingerprint(
        &res_key,
        sample_label,
        &patches_json,
        stats.mean_luma,
    )?;

    let neg_count = db
        .list_stash_negative_fingerprints(Some(&res_key))
        .map(|v| v.len())
        .unwrap_or(1);

    // Immediately hide any lingering overlay and broadcast updated status
    if let Ok(mut vis) = overlay_state.stash_overlay_visible.lock() {
        *vis = false;
    }
    if let Ok(mut st) = overlay_state.auto_detect_status.lock() {
        st.negative_sample_count = neg_count;
        st.frame_classification = "regular_empty".to_string();
        st.suppression_reason = Some(format!("Marked as Regular / Empty ({sample_label})"));
    }
    let _ = sync_hud_interactivity(app);
    let _ = emit_overlay_status(app);
    let _ = stash.emit_overlay_payload(app, db, league);

    info!(
        "Captured negative (regular/empty) stash fingerprint #{} '{}' @ {} (total={})",
        stored.id, sample_label, res_key, neg_count
    );

    Ok(CapturedNegativeFingerprintResult {
        id: stored.id,
        label: stored.label,
        resolution_key: res_key,
        patch_count: patches.len(),
        mean_luma: (stats.mean_luma * 10.0).round() / 10.0,
        negative_sample_count: neg_count,
        captured_at: stored.captured_at,
    })
}

pub fn clear_negative_stash_fingerprints(
    app: &AppHandle,
    db: &Database,
    stash: &StashService,
    league: &str,
    resolution_key: Option<&str>,
) -> AppResult<usize> {
    let deleted = db.clear_stash_negative_fingerprints(resolution_key)?;
    let overlay_state = app.state::<OverlayRuntimeState>();
    if let Ok(mut st) = overlay_state.auto_detect_status.lock() {
        st.negative_sample_count = db
            .list_stash_negative_fingerprints(resolution_key)
            .map(|v| v.len())
            .unwrap_or(0);
    }
    let _ = stash.emit_overlay_payload(app, db, league);
    Ok(deleted)
}

// ---------------------------------------------------------------------------
// Adaptive Background Tab Detector Loop
// ---------------------------------------------------------------------------

/// Returns true when passive visual stash tab auto-detection (`BitBlt`) is permitted
/// in the player's current zone. Strictly Hideout-only by default (`0% CPU` in maps/campaign),
/// with an optional off-by-default setting to also allow Towns.
pub fn is_stash_auto_detect_allowed(zone_kind: Option<ZoneKind>, allow_towns: bool) -> bool {
    match zone_kind {
        Some(ZoneKind::Hideout) => true,
        Some(ZoneKind::Town) => allow_towns,
        Some(ZoneKind::Map | ZoneKind::Pinnacle | ZoneKind::Campaign) | None => false,
    }
}

/// Full Hideout + UI-scene suppression gate (`0% CPU` whenever `Atlas` / `Act 1..6` / `WorldMap`
/// full-screen UI scene is active in `Client.txt`).
pub fn is_stash_auto_detect_allowed_in_state(
    zone_kind: Option<ZoneKind>,
    allow_towns: bool,
    ui_scene_overlay_active: bool,
) -> bool {
    !ui_scene_overlay_active && is_stash_auto_detect_allowed(zone_kind, allow_towns)
}

fn hide_unverified_auto_overlay(
    app: &AppHandle,
    db: &Database,
    league: &str,
    state: &OverlayRuntimeState,
) {
    let owned = state.auto_detect_owns_visibility.lock().is_ok_and(|v| *v);
    if owned {
        force_hide_stash_overlay_with_reason(
            app,
            db,
            league,
            None,
            "Idle (no stash match)",
            "Stash panel no longer verified",
        );
    }
}

fn force_hide_stash_overlay_with_reason(
    app: &AppHandle,
    db: &Database,
    league: &str,
    paused_reason: Option<&str>,
    hysteresis_label: &str,
    log_message: &str,
) {
    let Some(overlay_state) = app.try_state::<OverlayRuntimeState>() else {
        return;
    };
    let in_calibration = overlay_state
        .stash_calibration_mode
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    if in_calibration {
        return;
    }

    let was_visible = overlay_state
        .stash_overlay_visible
        .lock()
        .map(|g| *g)
        .unwrap_or(false);

    if let Ok(mut st) = overlay_state.auto_detect_status.lock() {
        st.stash_visible_on_screen = false;
        st.detected_tab_key = None;
        st.detected_sub_tab = None;
        st.confidence = 0.0;
        st.frame_classification = "non_stash".to_string();
        st.suppression_reason = None;
        st.paused_reason = paused_reason.map(str::to_string);
        st.updated_at = unix_timestamp();
        st.hysteresis_state = hysteresis_label.to_string();
    }

    if !was_visible {
        return;
    }

    info!("{log_message}");
    if let Ok(mut vis) = overlay_state.stash_overlay_visible.lock() {
        *vis = false;
    }
    if let Ok(mut own) = overlay_state.auto_detect_owns_visibility.lock() {
        *own = false;
    }
    let _ = sync_hud_interactivity(app);
    let _ = emit_overlay_status(app);
    if let Some(stash) = app.try_state::<StashService>() {
        let _ = stash.emit_overlay_payload(app, db, league);
    }
}

/// Immediately hides any auto-shown Stash Slot Overlay when the player leaves Hideout
/// (e.g., entering a Map, Pinnacle, Campaign zone, or disallowed Town) so it can never
/// linger or pop up randomly during combat. Never disrupts active Calibration Mode.
pub fn force_hide_stash_overlay_outside_hideout(app: &AppHandle, db: &Database, league: &str) {
    force_hide_stash_overlay_with_reason(
        app,
        db,
        league,
        Some("outside_hideout"),
        "Paused outside Hideout",
        "Left Hideout — pausing stash capture and auto-hiding Stash Overlay",
    );
}

/// Immediately hides any open Stash Slot Overlay when `Client.txt` reports a full-screen UI
/// scene (`Atlas`, `WorldMap`, `Act 1..6`) so Atlas/WorldMap screens never trigger false overlays.
pub fn force_hide_stash_overlay_for_ui_scene(app: &AppHandle, db: &Database, league: &str) {
    force_hide_stash_overlay_with_reason(
        app,
        db,
        league,
        Some("ui_scene_overlay"),
        "Paused (Atlas / World Map)",
        "Full-screen UI scene active — pausing stash capture and hiding Stash Overlay",
    );
}

struct CachedFingerprintSet {
    res_key: String,
    custom_map: HashMap<String, Vec<BackgroundPatchSig>>,
    custom_tabs: Vec<String>,
    user_negatives: Vec<NegativeClassSample>,
    neg_count: usize,
    loaded_at: Instant,
}

/// Passive foreground-only detector. Confirm the outer panel independently of
/// the selected tab, then sample the pane more often during input or a pending
/// transition. Closed panes and unchanged content skip the expensive matcher.
pub fn spawn_stash_tab_detector(app: AppHandle) {
    thread::Builder::new()
        .name("poe2-stash-tab-detector".to_string())
        .spawn(move || {
            let mut hysteresis = TabDetectorHysteresis::default();
            let mut motion_gate = MotionStabilityGate::default();
            let mut scheduler = AdaptivePollScheduler::default();
            let mut input_watcher = OpenStashInputWatcher::default();
            let mut capturer = ReusableGdiCapturer::default();
            let mut fp_cache: Option<CachedFingerprintSet> = None;
            let mut last_pane: Option<EvaluatedPane> = None;
            let mut last_status_emit = 0i64;
            let mut last_winning_offset: (f64, f64) = (0.0, 0.0);
            let mut next_sleep = Duration::from_millis(POLL_PAUSED_MS);
            let mut last_cal_or_diag = false;

            loop {
                let is_quitting_now = || {
                    app.try_state::<OverlayRuntimeState>()
                        .is_some_and(|st| st.is_quitting.load(std::sync::atomic::Ordering::SeqCst))
                };
                if is_quitting_now() {
                    break;
                }

                if !last_cal_or_diag && scheduler.is_watching_open_input() {
                    // A new input may shorten this wait, but must never postpone a capture.
                    let deadline = Instant::now() + next_sleep;
                    loop {
                        if is_quitting_now() {
                            break;
                        }
                        let now_i = Instant::now();
                        if now_i >= deadline {
                            break;
                        }
                        let slice = deadline
                            .saturating_duration_since(now_i)
                            .min(Duration::from_millis(POLL_OPEN_INPUT_WATCH_MS));
                        thread::sleep(slice);
                        if input_watcher.poll_triggered() {
                            let settle = scheduler.on_open_input_triggered();
                            thread::sleep(settle.min(deadline.saturating_duration_since(Instant::now())));
                            break;
                        }
                    }
                } else {
                    thread::sleep(next_sleep);
                }

                if is_quitting_now() {
                    break;
                }

                let (Some(db), Some(stash), Some(overlay_state)) = (
                    app.try_state::<Database>(),
                    app.try_state::<StashService>(),
                    app.try_state::<OverlayRuntimeState>(),
                ) else {
                    last_cal_or_diag = false;
                    input_watcher.reset();
                    next_sleep = scheduler.on_paused();
                    continue;
                };

                let Ok(settings) = db.get_settings() else {
                    next_sleep = scheduler.on_paused();
                    continue;
                };
                let Ok(auto_detect) = db.stash_auto_detect_enabled(&settings.league) else {
                    next_sleep = scheduler.on_paused();
                    continue;
                };

                let (gw, calibration_mode, draft_cal, manual_until, diag_until, hud_excluded) = {
                    let g = overlay_state
                        .game_window
                        .lock()
                        .map(|guard| guard.clone())
                        .unwrap_or_default();
                    let cal = overlay_state
                        .stash_calibration_mode
                        .lock()
                        .map(|guard| *guard)
                        .unwrap_or(false);
                    let d_cal = overlay_state
                        .calibration_draft
                        .lock()
                        .ok()
                        .and_then(|guard| guard.clone());
                    let m_until = overlay_state
                        .manual_override_until
                        .lock()
                        .map(|guard| *guard)
                        .unwrap_or(0);
                    let diag_u = overlay_state
                        .diagnostics_active_until
                        .lock()
                        .map(|guard| *guard)
                        .unwrap_or(0);
                    let h_ex = overlay_state
                        .hud_excluded_from_capture
                        .lock()
                        .map(|guard| *guard)
                        .unwrap_or(false);
                    (g, cal, d_cal, m_until, diag_u, h_ex)
                };

                let now = unix_timestamp();
                let tick_instant = Instant::now();
                let manual_remaining = (manual_until - now).max(0) as u32;
                // Strict PoE-only foreground binding: never capture when ExileVault or any other
                // app is foreground (even during Calibration Mode).
                let poe2_binding = gw.foreground_binding();
                let poe2_ready = poe2_binding.is_some() && gw.bounds.is_some();

                // Strictly gate BitBlt capture on Hideout AND no active full-screen UI scene
                // (`Atlas` / `Act 1..6` / `WorldMap`) unless calibrating.
                let (current_zone_kind, ui_scene_overlay_active) = app
                    .try_state::<MappingService>()
                    .map(|m| {
                        if !gw.detected {
                            m.set_ui_scene_overlay_active(false);
                        }
                        (m.current_zone_snapshot().0, m.is_ui_scene_overlay_active())
                    })
                    .unwrap_or((None, false));
                let zone_allowed = calibration_mode
                    || is_stash_auto_detect_allowed_in_state(
                        current_zone_kind,
                        settings.stash_auto_detect_in_towns,
                        ui_scene_overlay_active,
                    );

                if !auto_detect || !poe2_ready || !zone_allowed {
                    hysteresis.reset();
                    motion_gate.reset();
                    last_winning_offset = (0.0, 0.0);
                    last_pane = None;
                    capturer.release_surfaces();
                    input_watcher.reset();
                    last_cal_or_diag = false;
                    if !zone_allowed && !calibration_mode {
                        if ui_scene_overlay_active {
                            force_hide_stash_overlay_for_ui_scene(&app, &db, &settings.league);
                        } else {
                            force_hide_stash_overlay_outside_hideout(&app, &db, &settings.league);
                        }
                    } else {
                        if let Ok(mut st) = overlay_state.auto_detect_status.lock() {
                            st.enabled = auto_detect;
                            st.paused_reason = None;
                            st.manual_override_remaining_secs = manual_remaining;
                            st.hysteresis_state = hysteresis.describe_state(manual_remaining);
                        }
                        hide_unverified_auto_overlay(&app, &db, &settings.league, &overlay_state);
                    }
                    next_sleep = scheduler.on_paused();
                    continue;
                }

                let (Some(bounds), Some(binding)) = (gw.bounds, poe2_binding) else {
                    next_sleep = scheduler.on_paused();
                    continue;
                };

                let res_key = resolve_game_resolution_key(&app, bounds, gw.dpi_scale_pct);
                let stored_cal = match db.get_stash_overlay_calibration(&res_key) {
                    Ok(c) => c,
                    Err(_) => {
                        next_sleep = scheduler.on_paused();
                        continue;
                    }
                };
                let is_calibrated = stored_cal.updated_at > 0;
                let cal = if calibration_mode {
                    draft_cal.unwrap_or(stored_cal)
                } else {
                    stored_cal
                };

                let rect = compute_capture_physical_rect(bounds, &cal);
                let plan = compute_expanded_stash_capture_rect(bounds, rect);
                // Live Win32 exact-(hwnd, pid) foreground verification right before BitBlt capture
                // so an intervening Alt-Tab to another app, browser, or ExileVault NEVER captures.
                if !verify_foreground_game_binding(binding) {
                    hide_unverified_auto_overlay(&app, &db, &settings.league, &overlay_state);
                    hysteresis.reset();
                    motion_gate.reset();
                    last_pane = None;
                    last_winning_offset = (0.0, 0.0);
                    input_watcher.reset();
                    last_cal_or_diag = false;
                    next_sleep = scheduler.on_paused();
                    continue;
                }
                let Some(expanded_frame) = capturer.capture(
                    plan.capture_rect.x,
                    plan.capture_rect.y,
                    plan.capture_rect.width,
                    plan.capture_rect.height,
                ) else {
                    hide_unverified_auto_overlay(&app, &db, &settings.league, &overlay_state);
                    hysteresis.reset();
                    motion_gate.reset();
                    last_pane = None;
                    last_winning_offset = (0.0, 0.0);
                    input_watcher.reset();
                    last_cal_or_diag = false;
                    next_sleep = scheduler.on_hideout_tick(tick_instant, false, false);
                    continue;
                };

                let diag_open = diag_until >= now;
                let chrome = verify_stash_panel_chrome(
                    &expanded_frame,
                    plan.inner_ox,
                    plan.inner_oy,
                    plan.inner_w,
                    plan.inner_h,
                );

                // Separate `StashOpen` (chrome present) from `OverlayVisible` (specialty tab active):
                // NEVER run `MotionStabilityGate` while `StashOpen` is active, and when confirming open
                // check motion STRICTLY on the outer chrome strips (never the inner stash grid!).
                let was_stash_open = scheduler.is_stash_open();
                let motion = if was_stash_open {
                    MotionCheckResult {
                        is_stable: true,
                        trimmed_mad: 0.0,
                        changed_frac: 0.0,
                    }
                } else {
                    motion_gate.observe_chrome_strips(
                        &expanded_frame,
                        plan.inner_ox,
                        plan.inner_oy,
                        plan.inner_w,
                        plan.inner_h,
                    )
                };

                let scheduled_sleep = if calibration_mode {
                    scheduler.on_calibration_or_diag()
                } else {
                    scheduler.on_hideout_tick(tick_instant, chrome.passed, motion.is_stable)
                };
                let stash_is_open = scheduler.is_stash_open();

                if !was_stash_open && stash_is_open {
                    input_watcher.sync_current();
                } else if was_stash_open && !stash_is_open {
                    input_watcher.reset();
                    motion_gate.reset();
                }

                // Auto-detect is enabled on this path. A manual cycle surrenders
                // ownership, but its grace period must not leave prices on Skills
                // indefinitely. Recheck the deadline in case a hotkey just fired.
                if !calibration_mode
                    && !chrome.passed
                    && overlay_state.stash_overlay_visible.lock().is_ok_and(|v| *v)
                    && overlay_state.manual_override_until.lock().is_ok_and(|t| *t <= now)
                {
                    force_hide_stash_overlay_with_reason(
                        &app, &db, &settings.league, None,
                        "Idle (no stash match)", "Stash panel no longer verified",
                    );
                }

                // A missing panel needs no inner match. In particular, never spend a full
                // offset search on the hideout after the user has already closed the stash.
                if !calibration_mode && !diag_open && !stash_is_open {
                    capturer.recycle(expanded_frame);
                    hysteresis.reset();
                    last_pane = None;
                    last_winning_offset = (0.0, 0.0);
                    last_cal_or_diag = false;
                    next_sleep = AdaptivePollScheduler::remaining_delay(
                        scheduled_sleep, tick_instant.elapsed(), false,
                    );
                    continue;
                }

                // Refresh SQLite fingerprint cache lazily (every 5s, on res change, or in diag/cal mode)
                let need_fp_reload = calibration_mode
                    || diag_open
                    || fp_cache.as_ref().is_none_or(|c| {
                        c.res_key != res_key
                            || tick_instant.saturating_duration_since(c.loaded_at)
                                >= Duration::from_secs(5)
                    });
                let prev_manual_rem = overlay_state
                    .auto_detect_status
                    .lock()
                    .map(|g| g.manual_override_remaining_secs)
                    .unwrap_or(0);

                // A pending identity must be verified on a new frame even when the
                // sampled pixels look identical. Also bypass on manual/diagnostic changes.
                let samples = downsample_luma_thumb_subrect(
                    &expanded_frame, plan.inner_ox, plan.inner_oy,
                    plan.inner_w, plan.inner_h, MOTION_THUMB_SIZE,
                );
                if stash_is_open && !calibration_mode && hysteresis.is_open() {
                    if let Ok(mut hover) = stash.hover.lock() {
                        hover.observe(&samples, MOTION_THUMB_SIZE);
                    }
                }
                if was_stash_open && stash_is_open && !last_cal_or_diag && !need_fp_reload
                    && !hysteresis.has_pending_change()
                    && hysteresis.regular_empty_streak != 1
                    && manual_remaining == prev_manual_rem
                    && last_pane.as_ref().is_some_and(|p| p.is_unchanged(rect, &samples, tick_instant))
                {
                    capturer.recycle(expanded_frame);
                    next_sleep = AdaptivePollScheduler::remaining_delay(
                        scheduled_sleep, tick_instant.elapsed(), false,
                    );
                    continue;
                }

                if need_fp_reload {
                    let (custom_map, custom_tabs) = load_custom_fingerprints_map(&db, &res_key);
                    let user_negatives = load_negative_fingerprints(&db, &res_key);
                    let neg_count = db
                        .list_stash_negative_fingerprints(Some(&res_key))
                        .map(|v| v.len())
                        .unwrap_or(0);
                    fp_cache = Some(CachedFingerprintSet {
                        res_key: res_key.clone(),
                        custom_map,
                        custom_tabs,
                        user_negatives,
                        neg_count,
                        loaded_at: tick_instant,
                    });
                }
                let fp_ref = fp_cache.as_ref().expect("fingerprint cache initialized");

                let Some(frame) = expanded_frame.crop(
                    plan.inner_ox,
                    plan.inner_oy,
                    plan.inner_w,
                    plan.inner_h,
                ) else {
                    capturer.recycle(expanded_frame);
                    last_cal_or_diag = diag_open;
                    next_sleep = if diag_open {
                        scheduler.on_calibration_or_diag()
                    } else {
                        scheduled_sleep
                    };
                    continue;
                };
                capturer.recycle(expanded_frame);

                last_pane = Some(EvaluatedPane { rect, samples, checked_at: tick_instant });
                let mut eval = match_stash_frame_detailed(
                    &frame,
                    &fp_ref.custom_map,
                    &fp_ref.user_negatives,
                    last_winning_offset,
                );

                // A specialty match is eligible only inside the verified panel.
                let diag_chrome_ok = chrome.passed && (was_stash_open || motion.is_stable);
                let diag_chrome_reason = if !chrome.passed {
                    chrome.reason.clone()
                } else if !was_stash_open && !motion.is_stable {
                    "motion".to_string()
                } else {
                    "ok".to_string()
                };

                if !calibration_mode && !stash_is_open {
                    eval.matched = None;
                    eval.frame_classification = "non_stash".to_string();
                    eval.suppression_reason = Some(if !chrome.passed {
                        format!("Stash chrome missing ({})", chrome.reason)
                    } else if !motion.is_stable {
                        format!(
                            "Chrome motion detected (mad={:.1}, changed={:.0}%)",
                            motion.trimmed_mad,
                            motion.changed_frac * 100.0
                        )
                    } else {
                        "Confirming stash panel open".to_string()
                    });
                } else if !calibration_mode && !hysteresis.is_open() {
                    // Cold-open structural edge gate: require positive gradient agreement across
                    // background patches so smooth dark UI boxes never cross threshold.
                    if let Some(ref m) = eval.matched {
                        if !passes_cold_open_edge_gate(m) {
                            let gc = m.grad_correlation;
                            eval.matched = None;
                            eval.frame_classification = "non_stash".to_string();
                            eval.suppression_reason = Some(format!(
                                "Structural edge correlation too low on cold-open ({gc:.2} < {COLD_OPEN_MIN_GRAD_CORRELATION:.2})"
                            ));
                        }
                    }
                }

                if eval.matched.is_some() {
                    last_winning_offset = eval.best_offset_norm;
                }

                let is_regular_empty = eval.frame_classification == "regular_empty";

                let mut action = DetectorAction::None;
                if !calibration_mode {
                    let owns = overlay_state
                        .auto_detect_owns_visibility
                        .lock()
                        .map(|g| *g)
                        .unwrap_or(false);
                    let open_hints = compute_open_frame_hints(
                        stash_is_open,
                        hysteresis.confirmed_tab(),
                        hysteresis.confirmed_sub_tab(),
                        chrome.passed,
                        &eval,
                    );
                    action = step_detector_policy_with_hints(
                        &mut hysteresis,
                        eval.matched.as_ref(),
                        is_regular_empty,
                        manual_remaining > 0,
                        owns,
                        open_hints,
                    );
                }

                let hyst_desc = hysteresis.describe_state(manual_remaining);
                let new_status = AutoDetectStatus {
                    enabled: auto_detect,
                    detected_tab_key: eval.matched.as_ref().map(|m| m.tab_key.clone()),
                    detected_sub_tab: eval.matched.as_ref().and_then(|m| m.sub_tab_key.clone()),
                    confidence: eval.matched.as_ref().map(|m| m.confidence).unwrap_or(0.0),
                    stash_visible_on_screen: eval.matched.is_some(),
                    frame_classification: eval.frame_classification.clone(),
                    regular_empty_score: (eval.regular_empty_score * 1000.0).round() / 1000.0,
                    regular_grid_score: (eval.regular_grid_score * 1000.0).round() / 1000.0,
                    negative_fp_score: (eval.negative_fp_score * 1000.0).round() / 1000.0,
                    suppression_reason: eval.suppression_reason.clone(),
                    paused_reason: None,
                    negative_sample_count: fp_ref.neg_count,
                    is_calibrated,
                    is_black_frame: eval.frame_stats.is_black_frame,
                    mean_luma: (eval.frame_stats.mean_luma * 10.0).round() / 10.0,
                    manual_override_remaining_secs: manual_remaining,
                    frame_warning: eval.frame_stats.frame_warning.clone(),
                    hysteresis_state: hyst_desc.clone(),
                    custom_fingerprint_tabs: fp_ref.custom_tabs.clone(),
                    updated_at: now,
                };

                if let Ok(mut st) = overlay_state.auto_detect_status.lock() {
                    *st = new_status;
                }

                if diag_open {
                    let thumb = encode_thumbnail_bmp_data_url(&frame, 112);
                    let diag = TabDetectorDiagnostics {
                        poe_detected: gw.detected,
                        poe_foreground: gw.focused,
                        poe_window_title: gw.window_title.clone(),
                        auto_detect_enabled: auto_detect,
                        auto_detect_running: true,
                        hud_excluded_from_capture: hud_excluded,
                        capture_exclusion_warning: build_capture_exclusion_warning(hud_excluded),
                        resolution_key: res_key,
                        is_calibrated,
                        captured_rect: Some(rect),
                        mean_luma: (eval.frame_stats.mean_luma * 10.0).round() / 10.0,
                        luma_std: (eval.frame_stats.luma_std * 10.0).round() / 10.0,
                        is_black_frame: eval.frame_stats.is_black_frame,
                        frame_warning: eval.frame_stats.frame_warning,
                        thumbnail_data_url: thumb,
                        active_threshold: ACTIVE_SIMILARITY_THRESHOLD,
                        frame_classification: eval.frame_classification,
                        regular_empty_score: (eval.regular_empty_score * 1000.0).round() / 1000.0,
                        regular_grid_score: (eval.regular_grid_score * 1000.0).round() / 1000.0,
                        negative_fp_score: (eval.negative_fp_score * 1000.0).round() / 1000.0,
                        suppression_reason: eval.suppression_reason,
                        negative_sample_count: fp_ref.neg_count,
                        top_candidates: eval.candidates.into_iter().take(3).collect(),
                        matched_tab_key: eval.matched.as_ref().map(|m| m.tab_key.clone()),
                        matched_sub_tab_key: eval
                            .matched
                            .as_ref()
                            .and_then(|m| m.sub_tab_key.clone()),
                        chrome_pass: diag_chrome_ok,
                        chrome_reason: Some(diag_chrome_reason),
                        hysteresis_state: hyst_desc,
                        manual_override_remaining_secs: manual_remaining,
                        custom_fingerprint_tabs: fp_ref.custom_tabs.clone(),
                        updated_at: now,
                    };
                    if let Ok(mut d_guard) = overlay_state.latest_diagnostics.lock() {
                        *d_guard = diag;
                    }
                }

                if calibration_mode {
                    if now != last_status_emit {
                        last_status_emit = now;
                        let _ = stash.emit_overlay_payload(&app, &db, &settings.league);
                    }
                    last_cal_or_diag = true;
                    next_sleep = scheduler.on_calibration_or_diag();
                    continue;
                }

                // A slower offset search can span a manual selection, Alt-Tab or
                // area change. Discard its result before it can reshow a stale overlay.
                if action != DetectorAction::None {
                    let manual = overlay_state.manual_override_until.lock().is_ok_and(|t| *t > now)
                        || overlay_state.stash_calibration_mode.lock().is_ok_and(|v| *v);
                    if manual || !verify_foreground_game_binding(binding)
                        || !app.try_state::<MappingService>().is_some_and(|m| {
                            is_stash_auto_detect_allowed_in_state(
                                m.current_zone_snapshot().0, settings.stash_auto_detect_in_towns,
                                m.is_ui_scene_overlay_active(),
                            )
                        })
                    {
                        if !manual {
                            hide_unverified_auto_overlay(&app, &db, &settings.league, &overlay_state);
                        }
                        hysteresis.reset();
                        motion_gate.reset();
                        last_pane = None;
                        last_winning_offset = (0.0, 0.0);
                        next_sleep = scheduler.on_paused();
                        continue;
                    }
                }

                match action {
                    DetectorAction::None => {
                        if manual_remaining != prev_manual_rem {
                            let _ = stash.emit_overlay_payload(&app, &db, &settings.league);
                        }
                    }
                    DetectorAction::SwitchTab {
                        tab_key,
                        sub_tab_key,
                        take_visibility_ownership,
                    } => {
                        info!(
                            "Visual tab auto-sync matched '{}' (sub={:?}, conf={:.2}, custom={}, offset=({},{}))",
                            tab_key,
                            sub_tab_key,
                            eval.matched.as_ref().map(|m| m.confidence).unwrap_or(0.0),
                            eval.matched
                                .as_ref()
                                .map(|m| m.used_custom_fingerprint)
                                .unwrap_or(false),
                            eval.matched.as_ref().map(|m| m.offset_dx_px).unwrap_or(0),
                            eval.matched.as_ref().map(|m| m.offset_dy_px).unwrap_or(0),
                        );
                        apply_auto_detected_tab(
                            &app,
                            &db,
                            &stash,
                            &overlay_state,
                            &settings.league,
                            bounds,
                            &tab_key,
                            sub_tab_key.as_deref(),
                            take_visibility_ownership,
                        );
                    }
                    DetectorAction::SwitchSubTabOnly {
                        tab_key,
                        sub_tab_key,
                    } => {
                        debug!("Visual sub-tab auto-sync matched '{tab_key}/{sub_tab_key}'");
                        let owns = overlay_state
                            .auto_detect_owns_visibility
                            .lock()
                            .map(|g| *g)
                            .unwrap_or(true);
                        apply_auto_detected_tab(
                            &app,
                            &db,
                            &stash,
                            &overlay_state,
                            &settings.league,
                            bounds,
                            &tab_key,
                            Some(&sub_tab_key),
                            owns,
                        );
                    }
                    DetectorAction::AutoHide => {
                        let was_visible = overlay_state
                            .stash_overlay_visible
                            .lock()
                            .is_ok_and(|mut vis| std::mem::take(&mut *vis));
                        if let Ok(mut own) = overlay_state.auto_detect_owns_visibility.lock() {
                            *own = false;
                        }
                        if was_visible {
                            info!("Hiding stash badges after leaving a specialty tab");
                            let _ = sync_hud_interactivity(&app);
                            let _ = emit_overlay_status(&app);
                            let _ = stash.emit_overlay_payload(&app, &db, &settings.league);
                        }
                    }
                }

                last_cal_or_diag = diag_open;
                next_sleep = if diag_open {
                    scheduler.on_calibration_or_diag()
                } else {
                    AdaptivePollScheduler::remaining_delay(
                        scheduled_sleep, tick_instant.elapsed(), hysteresis.has_pending_change(),
                    )
                };
            }
        })
        .ok();
}

#[allow(clippy::too_many_arguments)]
fn apply_auto_detected_tab(
    app: &AppHandle,
    db: &Database,
    stash: &StashService,
    overlay_state: &OverlayRuntimeState,
    league: &str,
    bounds: GameRect,
    tab_key: &str,
    sub_tab_key: Option<&str>,
    take_visibility_ownership: bool,
) {
    if let Ok(mut tab) = overlay_state.active_stash_overlay_tab.lock() {
        *tab = Some(tab_key.to_string());
    }
    if let Some(sub) = sub_tab_key {
        if let Ok(mut sub_g) = overlay_state.active_stash_overlay_sub_tab.lock() {
            *sub_g = Some(sub.to_string());
        }
    } else if let Ok(mut sub_g) = overlay_state.active_stash_overlay_sub_tab.lock() {
        *sub_g = None;
    }
    let already_visible = overlay_state
        .stash_overlay_visible
        .lock()
        .is_ok_and(|mut vis| std::mem::replace(&mut *vis, true));
    if let Ok(mut own) = overlay_state.auto_detect_owns_visibility.lock() {
        *own = take_visibility_ownership;
    }

    if !already_visible {
        // Exclude badges before the first fast follow-up capture. Respect modes
        // that intentionally leave the HUD visible to screenshots.
        if !is_overlay_screenshot_mode()
            && !overlay_state.price_check_open.lock().is_ok_and(|v| *v)
            && !overlay_state.hud_edit_mode.lock().is_ok_and(|v| *v)
            && !overlay_state.purchase_capture_open.lock().is_ok_and(|v| *v)
        {
            let _ = exclude_window_from_capture(app, "hud");
        }
        align_hud_to_physical_rect(app, bounds);
        if let Some(hud) = app.get_webview_window("hud") {
            let _ = hud.show();
        }
        let _ = sync_hud_interactivity(app);
        let _ = emit_overlay_status(app);
    }
    let _ = stash.emit_overlay_payload(app, db, league);
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::stash::layouts::find_specialty_layout;

    /// Loads a full-screen 3840x2160 PoE 2 reference screenshot and crops the canonical inner pane
    /// `(35, 254, 1260, 1260)`, downsampling by `2x` (`630x630`, exact 1080p scale) to prove
    /// cross-resolution invariance while keeping tests super fast.
    fn load_canonical_pane_from_4k(rel_path: &str) -> BgraFrame {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("references")
            .join("stash-tabs")
            .join(rel_path);
        let img = image::ImageReader::open(&path)
            .unwrap_or_else(|e| panic!("open {:?}: {e}", path))
            .with_guessed_format()
            .expect("guess format")
            .decode()
            .expect("decode image")
            .to_rgb8();

        // Resolution-agnostic canonical 7/12 pane crop + bilinear resample to 630x630
        // (supports both legacy 3840x2160 and 1.0 1024x576 16:9 screenshots identically).
        let ih = f64::from(img.height());
        let px = CANONICAL_NORM_X_BY_H * ih;
        let py = CANONICAL_NORM_Y_BY_H * ih;
        let ps = CANONICAL_NORM_H_BY_H * ih;
        let out_w = 630u32;
        let out_h = 630u32;
        let mut rgb = Vec::with_capacity((out_w * out_h * 3) as usize);
        let max_x = img.width().saturating_sub(1);
        let max_y = img.height().saturating_sub(1);
        for oy in 0..out_h {
            let sy_f = py + ((f64::from(oy) + 0.5) / f64::from(out_h)) * ps - 0.5;
            let y0 = (sy_f.floor().max(0.0) as u32).min(max_y);
            let y1 = (y0 + 1).min(max_y);
            let fy = (sy_f - f64::from(y0)).clamp(0.0, 1.0);
            for ox in 0..out_w {
                let sx_f = px + ((f64::from(ox) + 0.5) / f64::from(out_w)) * ps - 0.5;
                let x0 = (sx_f.floor().max(0.0) as u32).min(max_x);
                let x1 = (x0 + 1).min(max_x);
                let fx = (sx_f - f64::from(x0)).clamp(0.0, 1.0);
                let p00 = img.get_pixel(x0, y0).0;
                let p10 = img.get_pixel(x1, y0).0;
                let p01 = img.get_pixel(x0, y1).0;
                let p11 = img.get_pixel(x1, y1).0;
                for c in 0..3 {
                    let top = f64::from(p00[c]) * (1.0 - fx) + f64::from(p10[c]) * fx;
                    let bot = f64::from(p01[c]) * (1.0 - fx) + f64::from(p11[c]) * fx;
                    let val = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                    rgb.push(val);
                }
            }
        }
        BgraFrame::from_rgb(out_w, out_h, &rgb)
    }

    fn load_4k_crop(rel_path: &str, rx: u32, ry: u32, rw: u32, rh: u32) -> BgraFrame {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("references")
            .join("stash-tabs")
            .join(rel_path);
        let img = image::ImageReader::open(&path)
            .unwrap_or_else(|e| panic!("open {:?}: {e}", path))
            .with_guessed_format()
            .expect("guess format")
            .decode()
            .expect("decode image")
            .to_rgb8();
        let scale_x = f64::from(img.width()) / 3840.0;
        let scale_y = f64::from(img.height()) / 2160.0;
        let out_w = rw.min(3840u32.saturating_sub(rx));
        let out_h = rh.min(2160u32.saturating_sub(ry));
        let mut rgb = Vec::with_capacity((out_w * out_h * 3) as usize);
        let max_x = img.width().saturating_sub(1);
        let max_y = img.height().saturating_sub(1);
        for oy in 0..out_h {
            let sy_f = (f64::from(ry + oy) + 0.5) * scale_y - 0.5;
            let y0 = (sy_f.floor().max(0.0) as u32).min(max_y);
            let y1 = (y0 + 1).min(max_y);
            let fy = (sy_f - f64::from(y0)).clamp(0.0, 1.0);
            for ox in 0..out_w {
                let sx_f = (f64::from(rx + ox) + 0.5) * scale_x - 0.5;
                let x0 = (sx_f.floor().max(0.0) as u32).min(max_x);
                let x1 = (x0 + 1).min(max_x);
                let fx = (sx_f - f64::from(x0)).clamp(0.0, 1.0);
                let p00 = img.get_pixel(x0, y0).0;
                let p10 = img.get_pixel(x1, y0).0;
                let p01 = img.get_pixel(x0, y1).0;
                let p11 = img.get_pixel(x1, y1).0;
                for c in 0..3 {
                    let top = f64::from(p00[c]) * (1.0 - fx) + f64::from(p10[c]) * fx;
                    let bot = f64::from(p01[c]) * (1.0 - fx) + f64::from(p11[c]) * fx;
                    let val = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                    rgb.push(val);
                }
            }
        }
        BgraFrame::from_rgb(out_w, out_h, &rgb)
    }

    /// Loads a 4K screenshot's left half (`0..2150, 0..2160`) scaled to a target client resolution
    /// `(client_w, client_h)` with optional `(shift_x_px, shift_y_px)` and `scale_factor` perturbation
    /// for testing live Auto-Calibration recovery!
    fn build_synthetic_client_left_region(
        rel_path: &str,
        client_w: u32,
        client_h: u32,
        scale_factor: f64,
        shift_x_px: f64,
        shift_y_px: f64,
    ) -> (BgraFrame, f64, f64, f64) {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("references")
            .join("stash-tabs")
            .join(rel_path);
        let img = image::ImageReader::open(&path)
            .unwrap_or_else(|e| panic!("open {:?}: {e}", path))
            .with_guessed_format()
            .expect("guess format")
            .decode()
            .expect("decode image")
            .to_rgb8();

        let reg_w = ((f64::from(client_w) * 0.56).round() as u32).min(client_w);
        let reg_h = ((f64::from(client_h) * 0.88).round() as u32).min(client_h);

        let expected_side = CANONICAL_NORM_H_BY_H * f64::from(client_h) * scale_factor;
        let expected_x = (CANONICAL_NORM_X_BY_H * f64::from(client_h) + shift_x_px).max(8.0);
        let expected_y = (CANONICAL_NORM_Y_BY_H * f64::from(client_h) + shift_y_px).max(8.0);

        // Use the actual reference height for both the 4K and PoE 2 1.0 screenshots.
        let source_h = f64::from(img.height());
        let src_per_dst = CANONICAL_NORM_H_BY_H * source_h / expected_side;
        let mut rgb = vec![0u8; (reg_w * reg_h * 3) as usize];
        for y in 0..reg_h {
            let sy_f = CANONICAL_NORM_Y_BY_H * source_h + (f64::from(y) - expected_y) * src_per_dst;
            let sy = (sy_f.round() as i64).clamp(0, img.height() as i64 - 1) as u32;
            for x in 0..reg_w {
                let sx_f =
                    CANONICAL_NORM_X_BY_H * source_h + (f64::from(x) - expected_x) * src_per_dst;
                let sx = (sx_f.round() as i64).clamp(0, img.width() as i64 - 1) as u32;
                let p = img.get_pixel(sx, sy);
                let idx = ((y * reg_w + x) * 3) as usize;
                rgb[idx] = p.0[0];
                rgb[idx + 1] = p.0[1];
                rgb[idx + 2] = p.0[2];
            }
        }

        (
            BgraFrame::from_rgb(reg_w, reg_h, &rgb),
            expected_x,
            expected_y,
            expected_side,
        )
    }

    fn shift_frame(frame: &BgraFrame, dx: i32, dy: i32) -> BgraFrame {
        let mut out = BgraFrame {
            width: frame.width,
            height: frame.height,
            data: vec![0u8; frame.data.len()],
        };
        for y in 0..frame.height {
            let sy = y as i32 - dy;
            for x in 0..frame.width {
                let sx = x as i32 - dx;
                let dst = ((y * frame.width + x) * 4) as usize;
                if sx >= 0 && sx < frame.width as i32 && sy >= 0 && sy < frame.height as i32 {
                    let src = ((sy as u32 * frame.width + sx as u32) * 4) as usize;
                    out.data[dst..dst + 4].copy_from_slice(&frame.data[src..src + 4]);
                } else {
                    out.data[dst] = 9;
                    out.data[dst + 1] = 11;
                    out.data[dst + 2] = 12;
                    out.data[dst + 3] = 255;
                }
            }
        }
        out
    }

    fn adjust_exposure(frame: &BgraFrame, gain: f64, bias: f64) -> BgraFrame {
        let mut out = frame.clone();
        for px in out.data.as_chunks_mut::<4>().0 {
            px[0] = (f64::from(px[0]) * gain + bias).clamp(0.0, 255.0).round() as u8;
            px[1] = (f64::from(px[1]) * gain + bias).clamp(0.0, 255.0).round() as u8;
            px[2] = (f64::from(px[2]) * gain + bias).clamp(0.0, 255.0).round() as u8;
        }
        out
    }

    fn paint_simulated_tooltip(frame: &BgraFrame) -> BgraFrame {
        let mut out = frame.clone();
        let x1 = (f64::from(out.width) * 0.35) as u32;
        let x2 = (f64::from(out.width) * 0.90) as u32;
        let y1 = (f64::from(out.height) * 0.14) as u32;
        let y2 = (f64::from(out.height) * 0.78) as u32;

        for y in y1..y2.min(out.height) {
            for x in x1..x2.min(out.width) {
                let idx = ((y * out.width + x) * 4) as usize;
                let is_header = y < y1 + 36;
                let is_text_line = (y % 18) < 4 && x > x1 + 20 && x < x2 - 20;
                let (r, g, b) = if is_header {
                    (195u8, 165u8, 92u8)
                } else if is_text_line {
                    (136u8, 136u8, 255u8)
                } else {
                    (8u8, 8u8, 10u8)
                };
                out.data[idx] = b;
                out.data[idx + 1] = g;
                out.data[idx + 2] = r;
                out.data[idx + 3] = 255;
            }
        }
        out
    }

    /// Synthesizes a realistic dark 12x12 or 24x24 regular/quad stash grid with optional mixed items.
    fn build_synthetic_regular_grid(grid_n: u32, fill_fraction: f64) -> BgraFrame {
        let size = 600u32;
        let cell = size / grid_n;
        let mut rgb = vec![0u8; (size * size * 3) as usize];
        for y in 0..size {
            for x in 0..size {
                let cx = x / cell;
                let cy = y / cell;
                let lx = x % cell;
                let ly = y % cell;
                let is_gridline = lx <= 1 || ly <= 1 || lx == cell - 1 || ly == cell - 1;
                let hash = ((cx * 37 + cy * 73) % 100) as f64 / 100.0;
                let has_item = hash < fill_fraction;
                let (r, g, b) = if is_gridline {
                    (46u8, 41u8, 35u8)
                } else if has_item && lx > 4 && lx < cell - 4 && ly > 4 && ly < cell - 4 {
                    (
                        ((80 + (cx * 17 + lx * 3) % 120) as u8),
                        ((65 + (cy * 23 + ly * 3) % 110) as u8),
                        ((50 + ((cx + cy) * 19) % 130) as u8),
                    )
                } else {
                    (11u8, 10u8, 12u8)
                };
                let idx = ((y * size + x) * 3) as usize;
                rgb[idx] = r;
                rgb[idx + 1] = g;
                rgb[idx + 2] = b;
            }
        }
        BgraFrame::from_rgb(size, size, &rgb)
    }

    /// All 13 real specialty tab screenshots (including 1.0.1 Currency, Ritual, Fragments, Expedition 1.0, and all 5 Socketables sub-tabs).
    const ALL_13_SPECIALTY_REFS: &[(&str, Option<&str>, &str)] = &[
        ("currency", None, "v1_0_1_currency.jpg"),
        ("fragments", Some("fragments"), "20261207195707_1.jpg"),
        ("essence", None, "20261207195710_1.jpg"),
        ("socketables", Some("runes"), "v1_0_socketables_runes.jpg"),
        ("socketables", Some("kalguuran_runes"), "v1_0_socketables_kalguuran_runes.jpg"),
        ("socketables", Some("soul_cores"), "v1_0_socketables_soul_cores.jpg"),
        ("socketables", Some("idols"), "20261207195716_1.jpg"),
        ("socketables", Some("ancient_augments"), "20261207195718_1.jpg"),
        ("ritual", None, "20261207195722_1.jpg"),
        ("abyss", None, "20261207195726_1.jpg"),
        ("delirium", None, "20261207195728_1.jpg"),
        ("breach", Some("catalysts"), "20261207195731_1.jpg"),
        ("expedition", None, "v1_0_expedition.jpg"),
    ];

    /// All 6 real 4K non-overlay screenshots in `references/stash-tabs/empty-examples/`.
    const ALL_6_EMPTY_EXAMPLES: &[(&str, &str)] = &[
        ("fragments_tablets", "empty-examples/20261207195952_1.jpg"),
        ("fragments_trials", "empty-examples/20261207195954_1.jpg"),
        ("map_tab", "empty-examples/20261207195957_1.jpg"),
        ("gem_tab", "empty-examples/20261207200012_1.jpg"),
        ("regular_12x12_empty", "empty-examples/20261207200014_1.jpg"),
        ("regular_12x12_mixed", "empty-examples/20261207200015_1.jpg"),
    ];

    #[test]
    fn matches_all_13_specialty_screenshots_including_ritual_fragments_and_all_5_socketables() {
        for &(expected_key, expected_sub, file) in ALL_13_SPECIALTY_REFS {
            let frame = load_canonical_pane_from_4k(file);
            let eval = match_stash_frame_detailed(&frame, &HashMap::new(), &[], (0.0, 0.0));
            assert_eq!(
                eval.frame_classification, "specialty",
                "{file} ({expected_key}/{expected_sub:?}) was NOT classified specialty: class={}, reg={:.3}, grid={:.3}, neg={:.3}, reason={:?}, top={:?}",
                eval.frame_classification,
                eval.regular_empty_score,
                eval.regular_grid_score,
                eval.negative_fp_score,
                eval.suppression_reason,
                eval.candidates.first()
            );
            let m = eval.matched.expect("matched specialty tab");
            assert_eq!(
                m.tab_key, expected_key,
                "wrong tab for {file}: got {} (err={:.2})",
                m.tab_key, m.trimmed_error
            );
            assert!(
                m.confidence >= 0.82,
                "low confidence for {expected_key} ({file}): {:.2} (err={:.2})",
                m.confidence,
                m.trimmed_error
            );
            assert!(
                passes_cold_open_edge_gate(&m),
                "real specialty tab {expected_key} ({file}) failed cold-open edge gate: grad_corr={:.3}",
                m.grad_correlation
            );
            if let Some(sub) = expected_sub {
                assert_eq!(
                    m.sub_tab_key.as_deref(),
                    Some(sub),
                    "wrong sub-tab for {file}: expected {sub}, got {:?}",
                    m.sub_tab_key
                );
            }
        }
    }

    fn adjust_gamma(frame: &BgraFrame, gamma: f64) -> BgraFrame {
        let lut: [u8; 256] =
            std::array::from_fn(|v| (255.0 * (v as f64 / 255.0).powf(gamma)).round() as u8);
        let mut out = frame.clone();
        for px in out.data.as_chunks_mut::<4>().0 {
            for channel in &mut px[..3] {
                *channel = lut[*channel as usize];
            }
        }
        out
    }

    fn resize_pane(frame: &BgraFrame, side: u32) -> BgraFrame {
        let mut data = Vec::with_capacity((side * side * 4) as usize);
        for y in 0..side {
            let sy = (2 * y + 1) * frame.height / (2 * side);
            for x in 0..side {
                let sx = (2 * x + 1) * frame.width / (2 * side);
                let idx = ((sy * frame.width + sx) * 4) as usize;
                data.extend_from_slice(&frame.data[idx..idx + 4]);
            }
        }
        BgraFrame {
            width: side,
            height: side,
            data,
        }
    }

    // Replace cell interiors with real empty cells or different occupied cells from the
    // mixed reference. Leave the native separators and tab controls intact.
    fn replace_dynamic_items(
        name: &str,
        frame: &BgraFrame,
        cells: &BgraFrame,
        filled: bool,
    ) -> BgraFrame {
        let mut out = frame.clone();
        // Gem level groups scroll, and the upper Tablets/Trials slots hold counters.
        // Clear those changing pixels too, without touching the fixed controls.
        let band = match name {
            "gem_tab" => 63..617,
            "fragments_tablets" | "fragments_trials" => 75..145,
            _ => 0..0,
        };
        for y in band {
            let start = (y * out.width * 4) as usize;
            for pixel in out.data[start..start + (out.width * 4) as usize]
                .as_chunks_mut::<4>()
                .0
            {
                pixel[..3].fill(12);
            }
        }
        let (left, top, pitch, rows) = match name {
            "fragments_tablets" | "fragments_trials" => (25.5, 194.5, 48.65, 8),
            "map_tab" => (25.5, 215.5, 48.5, 8),
            "gem_tab" => (13.0, 72.0, 47.5, 11),
            _ => (0.0, 0.0, 52.5, 12),
        };
        for row in 0..rows {
            for col in 0..12 {
                let src_x = if filled {
                    [2, 54, 107][(row + col) % 3]
                } else {
                    212
                };
                let x0 = (left + col as f64 * pitch).round() as u32;
                let y0 = (top + row as f64 * pitch).round() as u32;
                let size = pitch.round() as u32;
                for y in 2..size - 2 {
                    for x in 2..size - 2 {
                        let src = (((2 + y * 48 / size) * cells.width + src_x + x * 48 / size) * 4)
                            as usize;
                        let dst = (((y0 + y) * out.width + x0 + x) * 4) as usize;
                        out.data[dst..dst + 4].copy_from_slice(&cells.data[src..src + 4]);
                    }
                }
            }
        }
        out
    }

    fn empty_variants(
        name: &str,
        frame: &BgraFrame,
        cells: &BgraFrame,
    ) -> Vec<(&'static str, BgraFrame)> {
        let small = resize_pane(frame, 336);
        let empty = replace_dynamic_items(name, frame, cells, false);
        let full = replace_dynamic_items(name, frame, cells, true);
        vec![
            ("raw", frame.clone()),
            ("up-right", shift_frame(frame, 5, -5)),
            ("down-left", shift_frame(frame, -5, 5)),
            ("diagonal", shift_frame(frame, 10, -10)),
            ("horizontal", shift_frame(frame, 18, 0)),
            ("+18", adjust_exposure(frame, 1.0, 18.0)),
            ("+25", adjust_exposure(frame, 1.0, 25.0)),
            ("gain", adjust_exposure(frame, 1.28, 0.0)),
            ("dim", adjust_exposure(frame, 0.75, 0.0)),
            ("336", small.clone()),
            ("336+18", adjust_exposure(&small, 1.0, 18.0)),
            ("336gain", adjust_exposure(&small, 1.28, 0.0)),
            ("left", shift_frame(frame, -18, 12)),
            ("down", shift_frame(frame, 0, 18)),
            ("gamma-light", adjust_gamma(frame, 0.78)),
            ("gamma-dark", adjust_gamma(frame, 1.25)),
            ("empty", empty.clone()),
            ("full", full.clone()),
            (
                "empty-shift",
                shift_frame(&adjust_exposure(&empty, 1.0, 25.0), -10, 10),
            ),
            (
                "full-shift",
                shift_frame(&adjust_gamma(&full, 0.8), 12, -10),
            ),
            ("336-shift", shift_frame(&adjust_gamma(&small, 1.2), -5, 5)),
        ]
    }

    #[test]
    fn rejects_all_6_empty_regular_dynamic_examples_with_zero_false_positives() {
        let cells = load_canonical_pane_from_4k("empty-examples/20261207200015_1.jpg");
        for &(name, file) in ALL_6_EMPTY_EXAMPLES {
            let frame = load_canonical_pane_from_4k(file);
            for (variant, sample) in empty_variants(name, &frame, &cells) {
                let eval = match_stash_frame_detailed(&sample, &HashMap::new(), &[], (0.0, 0.0));
                assert!(
                    eval.matched.is_none() && eval.frame_classification == "regular_empty",
                    "{name} {variant}: {} {:?}, grid={:.3} negative={:.3}",
                    eval.frame_classification,
                    eval.matched,
                    eval.regular_grid_score,
                    eval.negative_fp_score
                );
                if name != "gem_tab" {
                    assert!(
                        eval.regular_grid_score >= REGULAR_GRID_HARD_REJECT,
                        "{name} {variant}: grid missed at {:.3}",
                        eval.regular_grid_score
                    );
                }
                let hints = compute_open_frame_hints(true, Some("currency"), None, true, &eval);
                assert!(
                    hints.instant_hide,
                    "{name} {variant}: overlay stayed visible"
                );
            }
        }

        // Also test synthetic empty & 40%-filled 12x12 and 24x24 grids
        for (grid_n, fill) in [(12, 0.0), (12, 0.40), (24, 0.0), (24, 0.35)] {
            let synth = build_synthetic_regular_grid(grid_n, fill);
            let eval = match_stash_frame_detailed(&synth, &HashMap::new(), &[], (0.0, 0.0));
            assert!(
                eval.matched.is_none(),
                "synthetic {grid_n}x{grid_n} (fill={fill}) false-positived as {:?}",
                eval.matched
            );
            assert_eq!(
                eval.frame_classification, "regular_empty",
                "synthetic {grid_n}x{grid_n} (fill={fill}) should classify regular_empty (grid={:.3})",
                eval.regular_grid_score
            );
        }
    }

    #[test]
    fn premium_controls_cancel_an_open_overlay_even_when_the_body_still_matches() {
        let original = load_canonical_pane_from_4k("v1_0_1_currency.jpg");
        let currency = match_stash_frame(&original).unwrap();
        let check = |frame: &BgraFrame, case: &str| {
            let eval = match_stash_frame_detailed(frame, &HashMap::new(), &[], (0.0, 0.0));
            assert!(eval.matched.is_none(), "{case}: {:?}", eval.matched);
            assert_eq!(eval.frame_classification, "regular_empty", "{case}");
            let hints = compute_open_frame_hints(true, Some("currency"), None, true, &eval);
            assert!(hints.instant_hide, "{case}: {:?}", eval.suppression_reason);
            let mut h = TabDetectorHysteresis::default();
            h.sync_baseline(Some(&currency));
            assert_eq!(
                step_detector_policy_with_hints(&mut h, None, true, false, true, hints),
                DetectorAction::AutoHide,
                "{case}",
            );
        };

        // Even a partially drawn transition with the previous tab still visible
        // must obey the new controls. This check also runs without the new photos.
        for centers in [&[10, 20, 30, 40, 50, 59, 69, 79, 89][..], &[19, 42, 66]] {
            let mut transition = original.clone();
            for y in 0..63 {
                for x in 0..630 {
                    let i = (y * 630 + x) * 4;
                    let value = if centers.contains(&(x * 100 / 630)) { 200 } else { 20 };
                    transition.data[i..i + 3].fill(value);
                }
            }
            check(&transition, "partial tab change");
        }

        for name in ["unique", "flask", "relic"] {
            let file = format!("empty-examples/{name}.jpg");
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../references/stash-tabs")
                .join(&file);
            if !path.is_file() {
                continue;
            }
            let rgb = image::open(path).unwrap().to_rgb8();
            let (width, height) = rgb.dimensions();
            let screen = BgraFrame::from_rgb(width, height, rgb.as_raw());
            let bounds = GameRect { x: 0, y: 0, width, height };
            let cal = StashOverlayCalibration::default_for_dimensions("default", width, height);
            let rect = compute_capture_physical_rect(bounds, &cal);
            let (x, y) = (rect.x as u32, rect.y as u32);
            assert!(verify_stash_panel_chrome(&screen, x, y, rect.width, rect.height).passed);
            let pane = screen.crop(x, y, rect.width, rect.height).unwrap();
            check(&pane, name);
            let canonical = load_canonical_pane_from_4k(&file);
            for sample in [
                resize_pane(&canonical, 336),
                adjust_gamma(&canonical, 1.25),
                adjust_exposure(&canonical, 1.0, 18.0),
                shift_frame(&canonical, 12, -10),
                paint_simulated_tooltip(&canonical),
            ] {
                check(&sample, name);
            }
            let mut partial = original.clone();
            let edge = 630 * 84 * 4;
            partial.data[..edge].copy_from_slice(&canonical.data[..edge]);
            check(&partial, name);
        }
    }

    #[test]
    fn rejects_copied_background_without_the_matching_slot_frames() {
        let original = load_canonical_pane_from_4k("v1_0_1_currency.jpg");
        let tab = find_specialty_layout("currency").unwrap();
        let mut covered = original.clone();
        covered.data.fill(22);
        // Preserve every fingerprint and its gradient neighbours, but no slots.
        for p in &tab.fingerprint_patches {
            let x = (p.nx * 630.0).floor() as u32;
            let y = (p.ny * 630.0).floor() as u32;
            let x2 = (((p.nx + p.nw) * 630.0).ceil() as u32 + 1).min(630);
            let y2 = (((p.ny + p.nh) * 630.0).ceil() as u32 + 1).min(630);
            for row in y..y2 {
                let range = ((row * 630 + x) * 4) as usize..((row * 630 + x2) * 4) as usize;
                covered.data[range.clone()].copy_from_slice(&original.data[range]);
            }
        }
        let eval = match_stash_frame_detailed(&covered, &HashMap::new(), &[], (0.0, 0.0));
        assert!(eval.candidates[0].similarity > 0.9);
        assert!(eval.matched.is_none());
        assert!(eval.suppression_reason.unwrap().contains("slot layout"));
    }

    #[test]
    fn idol_and_soul_core_switches_recheck_their_distinct_slot_patterns() {
        let socketables = find_specialty_layout("socketables").unwrap();
        let cores = load_canonical_pane_from_4k("v1_0_socketables_soul_cores.jpg");
        let idol_layout = socketables
            .sub_tabs
            .iter()
            .find(|s| s.sub_tab_key == "idols")
            .unwrap();
        // The updated reference is private. Exercise the original fixture as well
        // so the switch test still runs with the older local screenshot set.
        let mut panes = vec![load_canonical_pane_from_4k("20261207195716_1.jpg")];
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../references/stash-tabs")
            .join(&idol_layout.dev_ref_file);
        if path.is_file() {
            let rgb = image::open(path).unwrap().to_rgb8();
            let (width, height) = rgb.dimensions();
            let screen = BgraFrame::from_rgb(width, height, rgb.as_raw());
            let bounds = GameRect {
                x: 0,
                y: 0,
                width,
                height,
            };
            let cal = StashOverlayCalibration::default_for_dimensions("default", width, height);
            let rect = compute_capture_physical_rect(bounds, &cal);
            let (x, y) = (rect.x as u32, rect.y as u32);
            let chrome = verify_stash_panel_chrome(&screen, x, y, rect.width, rect.height);
            assert!(chrome.passed, "{chrome:?}");
            panes.push(screen.crop(x, y, rect.width, rect.height).unwrap());
        }
        let mut h = TabDetectorHysteresis::default();
        let mut offset = (0.0, 0.0);
        let sequence = std::iter::once(("soul_cores", &cores)).chain(
            panes
                .iter()
                .flat_map(|idols| [("idols", idols), ("soul_cores", &cores)]),
        );
        for (key, frame) in sequence {
            let eval = match_stash_frame_detailed(frame, &HashMap::new(), &[], offset);
            offset = eval.best_offset_norm;
            let m = eval.matched.as_ref().unwrap();
            assert_eq!(m.sub_tab_key.as_deref(), Some(key));
            assert!(m.slot_support >= INSTANT_SLOT_SUPPORT);
            let hints = compute_open_frame_hints(
                true,
                h.confirmed_tab(),
                h.confirmed_sub_tab(),
                true,
                &eval,
            );
            assert!(hints.instant_tab_switch, "{key}: {m:?}");
            h.observe_with_hints(Some(m), hints);
            assert_eq!(h.confirmed_sub_tab(), Some(key));
        }
        let idol_slots = &idol_layout.slots;
        assert!(slot_frame_support(&cores, idol_slots, 0.0, 0.0) < INSTANT_SLOT_SUPPORT);
        for &(_, file) in ALL_6_EMPTY_EXAMPLES {
            let pane = load_canonical_pane_from_4k(file);
            let tooltip = paint_simulated_tooltip(&pane);
            assert!(match_stash_frame(&tooltip).is_none(), "{file}");
        }
    }

    #[test]
    fn specialty_identity_survives_translation_exposure_and_tooltip_occlusion() {
        for &(expected_key, expected_sub, file) in ALL_13_SPECIALTY_REFS {
            let frame = load_canonical_pane_from_4k(file);
            let tooltip = paint_simulated_tooltip(&frame);
            for (tag, sample) in [
                ("tooltip", tooltip.clone()),
                ("shifted-tooltip", shift_frame(&tooltip, -10, -6)),
                ("up-right", shift_frame(&frame, 5, -5)),
                ("down-left", shift_frame(&frame, -5, 5)),
                ("diagonal", shift_frame(&frame, 10, -10)),
                ("horizontal", shift_frame(&frame, 18, 0)),
                ("+18", adjust_exposure(&frame, 1.0, 18.0)),
                ("gain", adjust_exposure(&frame, 1.28, 0.0)),
                ("336", resize_pane(&frame, 336)),
                ("gamma-light", adjust_gamma(&frame, 0.8)),
                ("gamma-dark", adjust_gamma(&frame, 1.2)),
                (
                    "lifted-shift",
                    shift_frame(&adjust_exposure(&frame, 1.0, 18.0), -6, 6),
                ),
                (
                    "tooltip-shift",
                    shift_frame(&adjust_gamma(&tooltip, 0.8), -5, 5),
                ),
            ] {
                let eval = match_stash_frame_detailed(&sample, &HashMap::new(), &[], (0.0, 0.0));
                let m = eval.matched.unwrap_or_else(|| {
                    panic!(
                        "{file} {tag}: top={:?}, suppression={:?}",
                        eval.candidates.first(),
                        eval.suppression_reason
                    )
                });
                assert_eq!(m.tab_key, expected_key, "{file} {tag}");
                if let Some(sub) = expected_sub {
                    assert_eq!(m.sub_tab_key.as_deref(), Some(sub), "{file} {tag}");
                }
                assert!(passes_cold_open_edge_gate(&m), "{file} {tag}: {m:?}");
                if tag == "tooltip" {
                    assert!(m.confidence >= 0.65, "{file} {tag}: {m:?}");
                }
            }
        }
    }

    #[test]
    fn auto_calibrates_shifted_and_scaled_specialty_tabs_across_aspect_ratios() {
        // Test 1080p (16:9), 1440p (16:9), and 3440x1440 (21:9 ultrawide) with scale & XY drift
        let scenarios = [
            ("socketables", "v1_0_socketables_runes.jpg", 1920, 1080, 0.96, 14.0, -10.0),
            ("currency", "v1_0_1_currency.jpg", 1920u32, 1080u32, 0.96, 14.0, -10.0),
            ("fragments", "20261207195707_1.jpg", 2560u32, 1440u32, 1.04, -12.0, 18.0),
            ("ritual", "20261207195722_1.jpg", 3440u32, 1440u32, 0.94, 20.0, 12.0),
        ];

        for (expected_tab, file, cw, ch, scale, sx, sy) in scenarios {
            let (region, exp_x, exp_y, exp_side) =
                build_synthetic_client_left_region(file, cw, ch, scale, sx, sy);
            let locked = auto_calibrate_from_region(
                &region,
                cw,
                ch,
                0,
                0,
                &HashMap::new(),
                &[],
            )
            .unwrap_or_else(|e| panic!("auto-calibrate failed on {expected_tab} @ {cw}x{ch}: {e}"));

            assert_eq!(locked.matched_tab_key, expected_tab);
            assert!(
                locked.similarity >= AUTO_CALIBRATE_MIN_CONFIDENCE,
                "low similarity {:.3}",
                locked.similarity
            );
            assert!(
                (locked.pane_x_px - exp_x).abs() <= 4.0,
                "{expected_tab} @ {cw}x{ch}: x err {:.1}px (got {:.1}, exp {:.1})",
                locked.pane_x_px - exp_x,
                locked.pane_x_px,
                exp_x
            );
            assert!(
                (locked.pane_y_px - exp_y).abs() <= 4.0,
                "{expected_tab} @ {cw}x{ch}: y err {:.1}px (got {:.1}, exp {:.1})",
                locked.pane_y_px - exp_y,
                locked.pane_y_px,
                exp_y
            );
            assert!(
                (locked.pane_w_px - exp_side).abs() <= 6.0,
                "{expected_tab} @ {cw}x{ch}: w err {:.1}px (got {:.1}, exp {:.1})",
                locked.pane_w_px - exp_side,
                locked.pane_w_px,
                exp_side
            );
        }

    }

    #[test]
    fn auto_calibration_rejects_all_dynamic_tabs_even_with_scale_offset_and_lift() {
        for &(name, file) in ALL_6_EMPTY_EXAMPLES {
            for (scale, dx, dy, bias) in [(1.0, 0.0, 0.0, 0.0), (0.96, 14.0, -10.0, 18.0)] {
                let (region, _, _, _) =
                    build_synthetic_client_left_region(file, 1920, 1080, scale, dx, dy);
                let region = adjust_exposure(&region, 1.0, bias);
                let result =
                    auto_calibrate_from_region(&region, 1920, 1080, 0, 0, &HashMap::new(), &[]);
                assert!(
                    result.is_err(),
                    "{name} at scale {scale} locked onto {result:?}"
                );
            }
        }
    }

    #[test]
    fn detects_black_frame_and_surfaces_windowed_fullscreen_warning() {
        let black = BgraFrame::from_rgb(640, 640, &vec![0u8; 640 * 640 * 3]);
        let eval = match_stash_frame_detailed(&black, &HashMap::new(), &[], (0.0, 0.0));
        assert!(eval.matched.is_none());
        assert!(eval.frame_stats.is_black_frame);
        assert!(eval.frame_stats.mean_luma < 2.0);
        assert_eq!(eval.frame_classification, "non_stash");
        let warn = eval
            .frame_stats
            .frame_warning
            .expect("expected black-frame warning");
        assert!(warn.contains("Windowed Fullscreen"), "unexpected warning: {warn}");
    }

    #[test]
    fn user_captured_negative_fingerprint_suppresses_and_clears_via_sqlite_v9() {
        let db = Database::open_in_memory().expect("open db");
        let frame = load_canonical_pane_from_4k("20261207195726_1.jpg"); // Abyss
        let patches = extract_negative_fingerprint_patches(&frame);
        db.insert_stash_negative_fingerprint(
            "3840x2160@150",
            "User Marked Regular",
            &serde_json::to_string(&patches).unwrap(),
            20.0,
        )
        .expect("insert neg");

        let negs = load_negative_fingerprints(&db, "3840x2160@150");
        assert_eq!(negs.len(), 1);

        // Now even a previously matching frame is suppressed by the user's explicit negative sample!
        let eval = match_stash_frame_detailed(&frame, &HashMap::new(), &negs, (0.0, 0.0));
        assert!(eval.matched.is_none());
        assert_eq!(eval.frame_classification, "regular_empty");
        assert!(eval.negative_fp_score >= 0.90);

        // Clearing negative samples restores normal matching
        db.clear_stash_negative_fingerprints(Some("3840x2160@150"))
            .expect("clear");
        let empty_negs = load_negative_fingerprints(&db, "3840x2160@150");
        assert!(empty_negs.is_empty());
        let restored = match_stash_frame_detailed(&frame, &HashMap::new(), &empty_negs, (0.0, 0.0));
        assert_eq!(restored.matched.unwrap().tab_key, "abyss");
    }

    #[test]
    fn custom_live_fingerprint_overrides_and_matches_via_sqlite() {
        let db = Database::open_in_memory().expect("open db");
        let ritual_frame = load_canonical_pane_from_4k("20261207195722_1.jpg");
        let ritual_layout = find_specialty_layout("ritual").expect("ritual layout");
        let patches = extract_live_fingerprint_patches(&ritual_frame, &ritual_layout);
        assert!(patches.len() >= 20);

        db.upsert_stash_tab_fingerprint(&StoredStashTabFingerprint {
            resolution_key: "2560x1440@125".to_string(),
            tab_key: "ritual".to_string(),
            patches_json: serde_json::to_string(&patches).expect("serialize patches"),
            mean_luma: 28.5,
            captured_at: 1_700_000_000,
        })
        .expect("upsert fingerprint");

        let (custom_map, custom_keys) = load_custom_fingerprints_map(&db, "2560x1440@125");
        assert_eq!(custom_keys, vec!["ritual".to_string()]);

        let live_variant = adjust_exposure(&shift_frame(&ritual_frame, 4, -4), 1.0, 12.0);
        let eval = match_stash_frame_detailed(&live_variant, &custom_map, &[], (0.0, 0.0));
        let m = eval.matched.expect("expected custom ritual fingerprint to match");
        assert_eq!(m.tab_key, "ritual");
        assert!(m.used_custom_fingerprint);
        assert!(m.confidence >= 0.70);

        db.delete_stash_tab_fingerprint(Some("2560x1440@125"), "ritual")
            .expect("delete fingerprint");
        let (_, after_del) = load_custom_fingerprints_map(&db, "2560x1440@125");
        assert!(after_del.is_empty());
    }

    #[test]
    fn manual_override_and_regular_empty_two_frame_auto_hide_policy() {
        let mut h = TabDetectorHysteresis::default();
        let abyss = VisualTabMatch {
            tab_key: "abyss".to_string(),
            sub_tab_key: None,
            trimmed_error: 0.8,
            correlation: 0.96,
            grad_correlation: 0.92,
            slot_support: 0.94,
            confidence: 0.96,
            offset_dx_px: 0,
            offset_dy_px: 0,
            used_custom_fingerprint: false,
        };
        let currency = VisualTabMatch {
            tab_key: "currency".to_string(),
            sub_tab_key: None,
            trimmed_error: 1.1,
            correlation: 0.95,
            grad_correlation: 0.90,
            slot_support: 0.92,
            confidence: 0.94,
            offset_dx_px: 0,
            offset_dy_px: 0,
            used_custom_fingerprint: false,
        };

        // 1. Cold open requires 4 consecutive stable frames (~600ms)
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, false),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, false),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, false),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, false),
            DetectorAction::SwitchTab {
                tab_key: "abyss".to_string(),
                sub_tab_key: None,
                take_visibility_ownership: true,
            }
        );

        // 2. Manual override pauses auto-sync cleanly
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, true, false),
            DetectorAction::None
        );
        assert!(h.describe_state(6).contains("Manual override pause"));

        // 3. Pause expires on Abyss -> no snap-back
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, false),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, false),
            DetectorAction::None
        );

        // 4. Switching to an explicit Regular / Empty stash tab auto-hides after 2 frames EVEN with owns=false!
        assert_eq!(
            step_detector_policy(&mut h, None, true, false, false),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, None, true, false, false),
            DetectorAction::AutoHide
        );
        assert!(h.describe_state(0).contains("Suppressed: Regular / Empty"));

        // 5. Cold re-open on Currency requires 4 frames; switching from Currency -> Abyss while open takes 2 frames!
        for _ in 0..3 {
            assert_eq!(
                step_detector_policy(&mut h, Some(&currency), false, false, false),
                DetectorAction::None
            );
        }
        assert_eq!(
            step_detector_policy(&mut h, Some(&currency), false, false, false),
            DetectorAction::SwitchTab {
                tab_key: "currency".to_string(),
                sub_tab_key: None,
                take_visibility_ownership: true,
            }
        );
        // Tab switch while already open -> 2 frames!
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, true),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, Some(&abyss), false, false, true),
            DetectorAction::SwitchTab {
                tab_key: "abyss".to_string(),
                sub_tab_key: None,
                take_visibility_ownership: true,
            }
        );

        // 6. Closing stash (`None`, not regular_empty) with owns=true auto-hides after 2 frames
        assert_eq!(
            step_detector_policy(&mut h, None, false, false, true),
            DetectorAction::None
        );
        assert_eq!(
            step_detector_policy(&mut h, None, false, false, true),
            DetectorAction::AutoHide
        );
    }

    #[test]
    fn motion_gate_rejects_hideout_walking_and_tolerates_mouse_cursor_inside_stash() {
        let base = load_canonical_pane_from_4k("v1_0_1_currency.jpg");
        let mut gate = MotionStabilityGate::default();

        // Tick 0 establishes baseline
        assert!(!gate.observe(&base).is_stable);
        // Identical static frame -> stable
        let s1 = gate.observe(&base);
        assert!(s1.is_stable, "static frame must be stable: {s1:?}");

        // Small moving mouse cursor (~40x40 bright cursor inside 1260x1260 pane = 0.1% area) -> still STABLE!
        let mut with_cursor = base.clone();
        for y in 400..440u32 {
            for x in 500..540u32 {
                let idx = ((y * with_cursor.width + x) * 4) as usize;
                with_cursor.data[idx] = 240;
                with_cursor.data[idx + 1] = 240;
                with_cursor.data[idx + 2] = 240;
            }
        }
        let s_cursor = gate.observe(&with_cursor);
        assert!(
            s_cursor.is_stable,
            "moving cursor inside open stash must NOT reset motion gate: {s_cursor:?}"
        );

        // Simulated Hideout walking / camera pan (shifting world pixels across the pane) -> REJECTED!
        let walking = shift_frame(&base, 28, 16);
        let s_walk = gate.observe(&walking);
        assert!(
            !s_walk.is_stable,
            "Hideout walking/camera pan must be rejected by motion gate: {s_walk:?}"
        );
    }

    #[test]
    fn skills_style_panel_without_stash_controls_fails_even_with_the_stash_title() {
        let mut screen = load_4k_crop("v1_0_1_currency.jpg", 0, 0, 1330, 1620);
        assert!(verify_stash_panel_chrome(&screen, 35, 254, 1260, 1260).passed);
        // Retain the full crest, STASH lettering and real grid. Remove only
        // the folder and settings buttons, as on an unrelated left panel.
        for y in 14..88 {
            let offset = (y * screen.width as usize + 1170) * 4;
            screen.data[offset..offset + 150 * 4].fill(22);
        }
        let header = verify_stash_header_anchor(&screen, 35, 254, 1260, 1260);
        assert!(header.title_zncc > 0.9 && !header.passed, "{header:?}");
        let chrome = verify_stash_panel_chrome(&screen, 35, 254, 1260, 1260);
        assert!(!chrome.passed && chrome.reason.contains("stash_toolbar"));
        let mut scheduler = AdaptivePollScheduler::default();
        let now = Instant::now();
        scheduler.on_hideout_tick(now, true, true);
        scheduler.on_hideout_tick(now, true, true);
        assert!(scheduler.is_stash_open());
        scheduler.on_hideout_tick(now, chrome.passed, true);
        assert!(!scheduler.is_stash_open());
    }

    #[test]
    fn outer_stash_chrome_passes_all_13_real_stashes_and_rejects_hideout_world_crops() {
        let bounds_4k = GameRect {
            x: 0,
            y: 0,
            width: 3840,
            height: 2160,
        };
        let inner_4k = GameRect {
            x: 35,
            y: 254,
            width: 1260,
            height: 1260,
        };
        let plan = compute_expanded_stash_capture_rect(bounds_4k, inner_4k);
        assert!(plan.inner_ox >= 20 && plan.inner_oy >= 80);

        // 1. All 13 real 4K specialty stash screenshots must PASS outer chrome verification
        for &(tab_key, _, file) in ALL_13_SPECIALTY_REFS {
            let exp = load_4k_crop(
                file,
                plan.capture_rect.x as u32,
                plan.capture_rect.y as u32,
                plan.capture_rect.width,
                plan.capture_rect.height,
            );
            let chk = verify_stash_panel_chrome(
                &exp,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                chk.passed,
                "Real stash '{tab_key}' ({file}) failed outer chrome check: {chk:?}"
            );
        }

        // 1B. Colored custom top tab strip (bright neon red/cyan/yellow/green across the tab-strip
        //     band directly above the inner pane, below the STASH header banner) + gamma shift
        //     MUST STILL PASS `verify_stash_panel_chrome` on both 1.0.1 and legacy Currency captures!
        for file in ["v1_0_1_currency.jpg", "20261207195705_1.jpg"] {
            let base_exp = load_4k_crop(
                file,
                plan.capture_rect.x as u32,
                plan.capture_rect.y as u32,
                plan.capture_rect.width,
                plan.capture_rect.height,
            );
            let mut colored_top = base_exp.clone();
            let strip_y0 = plan
                .inner_oy
                .saturating_sub((f64::from(plan.inner_h) * 0.055).round() as u32);
            let strip_y1 = plan.inner_oy.saturating_sub(2);
            for y in strip_y0..strip_y1 {
                for x in 0..colored_top.width {
                    let idx = ((y * colored_top.width + x) * 4) as usize;
                    let band = (x / 180) % 4;
                    let (r, g, b) = match band {
                        0 => (235u8, 35u8, 45u8),   // bright crimson tab
                        1 => (30u8, 220u8, 235u8),  // bright cyan tab
                        2 => (240u8, 215u8, 40u8),  // bright yellow tab
                        _ => (45u8, 225u8, 70u8),   // bright emerald tab
                    };
                    colored_top.data[idx] = b;
                    colored_top.data[idx + 1] = g;
                    colored_top.data[idx + 2] = r;
                }
            }
            let chk_colored = verify_stash_panel_chrome(
                &colored_top,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                chk_colored.passed,
                "Bright custom-colored top tab strip ({file}) MUST pass chrome check: {chk_colored:?}"
            );

            // Gamma/HDR lift (+15% gain) on top of colored tabs must still pass
            let gamma_shifted = adjust_exposure(&colored_top, 1.15, 6.0);
            let chk_gamma = verify_stash_panel_chrome(
                &gamma_shifted,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                chk_gamma.passed,
                "Gamma-shifted stash with colored top tabs ({file}) MUST pass chrome check: {chk_gamma:?}"
            );

            // Bottom-row tooltip overlapping left third of bottom search bar must still pass via 3-segment fallback
            let mut bot_tooltip = base_exp.clone();
            let bot_y0 = plan.inner_oy + plan.inner_h;
            for y in bot_y0..bot_tooltip.height {
                for x in plan.inner_ox..(plan.inner_ox + plan.inner_w / 4) {
                    let idx = ((y * bot_tooltip.width + x) * 4) as usize;
                    bot_tooltip.data[idx] = 220;
                    bot_tooltip.data[idx + 1] = 190;
                    bot_tooltip.data[idx + 2] = 90;
                }
            }
            let chk_tip = verify_stash_panel_chrome(
                &bot_tooltip,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                chk_tip.passed,
                "Bottom-row tooltip touching left third of search bar ({file}) must still pass chrome: {chk_tip:?}"
            );
        }

        // 2. Real Hideout world regions cropped from the right half of those screenshots
        //    (floor tiles, walls, decorations, lighting) + synthetic Map Device scene MUST BE REJECTED!
        let hideout_world_files = [
            "v1_0_1_currency.jpg",
            "20261207195705_1.jpg",
            "20261207195712_1.jpg",
            "20261207195726_1.jpg",
        ];
        for file in hideout_world_files {
            // Crop a stash-sized region from the open Hideout world on the right side (x=1850, y=254)
            let world_inner = GameRect {
                x: 1850,
                y: 254,
                width: 1260,
                height: 1260,
            };
            let world_plan = compute_expanded_stash_capture_rect(bounds_4k, world_inner);
            let exp_world = load_4k_crop(
                file,
                world_plan.capture_rect.x as u32,
                world_plan.capture_rect.y as u32,
                world_plan.capture_rect.width,
                world_plan.capture_rect.height,
            );
            let chk = verify_stash_panel_chrome(
                &exp_world,
                world_plan.inner_ox,
                world_plan.inner_oy,
                world_plan.inner_w,
                world_plan.inner_h,
            );
            assert!(
                !chk.passed,
                "FALSE POSITIVE: Hideout world crop from {file} unexpectedly passed stash chrome check: {chk:?}"
            );
        }

        // 2B. Synthetic Map Device scene (glowing portal rings + saturated stone tiles + Atlas UI)
        {
            let mw = 700u32;
            let mh = 760u32;
            let mut rgb = vec![0u8; (mw * mh * 3) as usize];
            for y in 0..mh {
                for x in 0..mw {
                    let dx = x as f64 - 350.0;
                    let dy = y as f64 - 380.0;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let ring = ((dist - 220.0).abs() < 28.0) || ((dist - 310.0).abs() < 18.0);
                    let tile = ((x / 24 + y / 24) % 2) == 0;
                    let (r, g, b) = if ring {
                        (65u8, 150u8, 225u8)
                    } else if tile {
                        (98u8, 72u8, 48u8)
                    } else {
                        (64u8, 44u8, 28u8)
                    };
                    let idx = ((y * mw + x) * 3) as usize;
                    rgb[idx] = r;
                    rgb[idx + 1] = g;
                    rgb[idx + 2] = b;
                }
            }
            let map_device = BgraFrame::from_rgb(mw, mh, &rgb);
            let chk_md = verify_stash_panel_chrome(&map_device, 20, 48, 640, 640);
            assert!(
                !chk_md.passed,
                "FALSE POSITIVE: synthetic Map Device scene unexpectedly passed stash chrome: {chk_md:?}"
            );
        }

        // 3. Ultrawide 3440x1440 scaling check: expanded padding scales strictly with inner rect, NOT screen width
        let bounds_uw = GameRect {
            x: 0,
            y: 0,
            width: 3440,
            height: 1440,
        };
        let inner_uw = GameRect {
            x: 24,
            y: 169,
            width: 840,
            height: 840,
        };
        let uw_plan = compute_expanded_stash_capture_rect(bounds_uw, inner_uw);
        assert_eq!(uw_plan.inner_w, 840);
        assert_eq!(uw_plan.inner_h, 840);
        assert!((16..=22).contains(&uw_plan.inner_ox));
    }

    #[test]
    fn encodes_valid_bmp_thumbnail_data_url() {
        let frame = BgraFrame::from_rgb(240, 240, &vec![88u8; 240 * 240 * 3]);
        let url = encode_thumbnail_bmp_data_url(&frame, 96).expect("bmp data url");
        assert!(url.starts_with("data:image/bmp;base64,"));
        let b64 = url.strip_prefix("data:image/bmp;base64,").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .expect("decode base64");
        assert_eq!(&bytes[0..2], b"BM");
        assert_eq!(bytes.len(), 54 + 96 * 96 * 3);
    }

    #[test]
    fn rejects_non_stash_frames_and_noisy_patterns() {
        let bright = BgraFrame::from_rgb(640, 640, &vec![180u8; 640 * 640 * 3]);
        assert!(match_stash_frame(&bright).is_none());

        let black = BgraFrame::from_rgb(640, 640, &vec![0u8; 640 * 640 * 3]);
        assert!(match_stash_frame(&black).is_none());

        let mut noisy_rgb = vec![0u8; 400 * 400 * 3];
        for y in 0..400u32 {
            for x in 0..400u32 {
                let idx = ((y * 400 + x) * 3) as usize;
                noisy_rgb[idx] = ((x * 7 + y * 3) % 200 + 40) as u8;
                noisy_rgb[idx + 1] = ((x * 5 + y * 11) % 160 + 30) as u8;
                noisy_rgb[idx + 2] = ((x * 13 + y * 2) % 120 + 20) as u8;
            }
        }
        let noisy = BgraFrame::from_rgb(400, 400, &noisy_rgb);
        assert!(match_stash_frame(&noisy).is_none());
    }

    #[test]
    fn hideout_only_stash_auto_detect_gate_blocks_maps_and_respects_town_setting() {
        assert!(is_stash_auto_detect_allowed(Some(ZoneKind::Hideout), false));
        assert!(is_stash_auto_detect_allowed(Some(ZoneKind::Hideout), true));

        assert!(!is_stash_auto_detect_allowed(Some(ZoneKind::Map), false));
        assert!(!is_stash_auto_detect_allowed(Some(ZoneKind::Map), true));
        assert!(!is_stash_auto_detect_allowed(Some(ZoneKind::Pinnacle), true));
        assert!(!is_stash_auto_detect_allowed(Some(ZoneKind::Campaign), true));
        assert!(!is_stash_auto_detect_allowed(None, true));

        // Towns blocked by default, allowed only when user opts in
        assert!(!is_stash_auto_detect_allowed(Some(ZoneKind::Town), false));
        assert!(is_stash_auto_detect_allowed(Some(ZoneKind::Town), true));
    }

    #[test]
    fn chrome_only_motion_gate_ignores_inner_tooltip_motion_and_rejects_hideout_walking() {
        let bounds_4k = GameRect {
            x: 0,
            y: 0,
            width: 3840,
            height: 2160,
        };
        let inner_4k = GameRect {
            x: 35,
            y: 254,
            width: 1260,
            height: 1260,
        };
        let plan = compute_expanded_stash_capture_rect(bounds_4k, inner_4k);
        let exp = load_4k_crop(
            "v1_0_1_currency.jpg",
            plan.capture_rect.x as u32,
            plan.capture_rect.y as u32,
            plan.capture_rect.width,
            plan.capture_rect.height,
        );

        let mut gate = MotionStabilityGate::default();
        // Tick 0 establishes chrome baseline
        assert!(
            !gate
                .observe_chrome_strips(&exp, plan.inner_ox, plan.inner_oy, plan.inner_w, plan.inner_h)
                .is_stable
        );

        // Paint a giant bright PoE 2 item tooltip (600x700 = ~33% of inner stash grid!) inside
        // the inner pane -> outer chrome strips are 100% untouched, so `is_stable` MUST be TRUE!
        let mut with_big_tooltip = exp.clone();
        for y in (plan.inner_oy + 120)..(plan.inner_oy + 820) {
            for x in (plan.inner_ox + 220)..(plan.inner_ox + 820) {
                let idx = ((y * with_big_tooltip.width + x) * 4) as usize;
                with_big_tooltip.data[idx] = 230;
                with_big_tooltip.data[idx + 1] = 210;
                with_big_tooltip.data[idx + 2] = 175;
            }
        }
        let s_tip = gate.observe_chrome_strips(
            &with_big_tooltip,
            plan.inner_ox,
            plan.inner_oy,
            plan.inner_w,
            plan.inner_h,
        );
        assert!(
            s_tip.is_stable && s_tip.trimmed_mad < 0.01 && s_tip.changed_frac < 0.01,
            "Giant inner tooltip motion MUST NEVER reset chrome-only motion gate: {s_tip:?}"
        );

        // Full Hideout walking (shifting a real Hideout world crop across the outer strips) -> REJECTED!
        let world_inner = GameRect {
            x: 1850,
            y: 254,
            width: 1260,
            height: 1260,
        };
        let world_plan = compute_expanded_stash_capture_rect(bounds_4k, world_inner);
        let exp_world = load_4k_crop(
            "20261207195705_1.jpg",
            world_plan.capture_rect.x as u32,
            world_plan.capture_rect.y as u32,
            world_plan.capture_rect.width,
            world_plan.capture_rect.height,
        );
        gate.reset();
        let _ = gate.observe_chrome_strips(
            &exp_world,
            world_plan.inner_ox,
            world_plan.inner_oy,
            world_plan.inner_w,
            world_plan.inner_h,
        );
        let walking_world = shift_frame(&exp_world, 28, 16);
        let s_walk = gate.observe_chrome_strips(
            &walking_world,
            world_plan.inner_ox,
            world_plan.inner_oy,
            world_plan.inner_w,
            world_plan.inner_h,
        );
        assert!(
            !s_walk.is_stable,
            "Full Hideout walking MUST be rejected by chrome-only motion gate: {s_walk:?}"
        );
    }

    #[test]
    fn open_polling_skips_unchanged_panes_and_rechecks_pending_transitions() {
        let now = Instant::now();
        let rect = GameRect {
            x: 18,
            y: 132,
            width: 656,
            height: 656,
        };
        let pane = EvaluatedPane {
            rect,
            samples: vec![20.0; 1024],
            checked_at: now,
        };
        let mut changed = pane.samples.clone();
        changed[0] = 180.0;
        assert!(pane.is_unchanged(rect, &changed, now));
        changed[..20].fill(60.0);
        assert!(!pane.is_unchanged(rect, &changed, now));
        assert!(!pane.is_unchanged(GameRect { x: 25, ..rect }, &pane.samples, now));
        assert!(!pane.is_unchanged(rect, &pane.samples, now + Duration::from_millis(500)));
        let steady = Duration::from_millis(POLL_STASH_OPEN_STEADY_MS);
        assert!(steady <= Duration::from_millis(100));
        assert!(steady < Duration::from_millis(POLL_IDLE_SLOW_MS));
        let elapsed = Duration::from_millis(9);
        let retry = AdaptivePollScheduler::remaining_delay(steady, elapsed, true);
        assert_eq!(
            retry + elapsed,
            Duration::from_millis(POLL_INPUT_BURST_STEP_MS)
        );
        assert_eq!(
            AdaptivePollScheduler::remaining_delay(steady, elapsed, false) + elapsed,
            steady
        );
        assert!(AdaptivePollScheduler::remaining_delay(steady, steady, true) > Duration::ZERO);
    }

    #[test]
    fn adaptive_poll_scheduler_4_state_closed_confirm_stash_open_and_post_close() {
        let mut sched = AdaptivePollScheduler::default();
        let t0 = Instant::now();

        // 1. Paused outside Hideout / unfocused / manual mode -> 1000ms (0 BitBlt)
        assert_eq!(sched.on_paused(), Duration::from_millis(POLL_PAUSED_MS));
        assert_eq!(sched.phase(), AdaptivePollPhase::Paused);
        assert!(!sched.is_stash_open());

        // Back off further after ten seconds without the panel.
        assert_eq!(
            sched.on_hideout_tick(t0, false, false),
            Duration::from_millis(POLL_IDLE_SLOW_MS)
        );
        assert!(matches!(sched.phase(), AdaptivePollPhase::Closed { .. }));
        assert_eq!(
            sched.on_hideout_tick(t0 + Duration::from_secs(5), false, false),
            Duration::from_millis(POLL_IDLE_SLOW_MS)
        );
        assert_eq!(
            sched.on_hideout_tick(t0 + Duration::from_secs(10), false, false),
            Duration::from_millis(POLL_IDLE_DEEP_MS)
        );

        // First panel observation starts confirmation.
        let t_open = t0 + Duration::from_secs(12);
        assert_eq!(
            sched.on_hideout_tick(t_open, true, false),
            Duration::from_millis(POLL_CONFIRM_OPEN_MS)
        );
        assert!(matches!(
            sched.phase(),
            AdaptivePollPhase::ConfirmingOpen { chrome_streak: 1, .. }
        ));
        assert!(!sched.is_stash_open());

        // Sustained chrome motion (Hideout walking) returns to idle.
        assert_eq!(
            sched.on_hideout_tick(t_open + Duration::from_millis(90), true, false),
            Duration::from_millis(POLL_CONFIRM_OPEN_MS)
        );
        assert_eq!(
            sched.on_hideout_tick(t_open + Duration::from_millis(180), true, false),
            Duration::from_millis(POLL_IDLE_SLOW_MS)
        );
        assert!(matches!(sched.phase(), AdaptivePollPhase::Closed { .. }));

        // Two consecutive observations with static chrome confirm an open stash.
        let t_real = t_open + Duration::from_secs(1);
        assert_eq!(
            sched.on_hideout_tick(t_real, true, false),
            Duration::from_millis(POLL_CONFIRM_OPEN_MS)
        );
        assert_eq!(
            sched.on_hideout_tick(t_real + Duration::from_millis(90), true, true),
            Duration::from_millis(POLL_STASH_OPEN_STEADY_MS)
        );
        assert_eq!(
            sched.phase(),
            AdaptivePollPhase::StashOpen { burst_ticks_left: 0 }
        );
        assert!(sched.is_stash_open());
        assert!(sched.is_watching_open_input());

        // 5. While `StashOpen`, `chrome == true` stays in `StashOpen` even if motion flag is false
        //    (MotionStabilityGate is never applied while StashOpen!)
        assert_eq!(
            sched.on_hideout_tick(t_real + Duration::from_millis(340), true, false),
            Duration::from_millis(POLL_STASH_OPEN_STEADY_MS)
        );
        assert!(sched.is_stash_open());

        // An input triggers a short burst, then the open stash returns to steady polling.
        assert_eq!(
            sched.on_open_input_triggered(),
            Duration::from_millis(POLL_INPUT_BURST_SETTLE_MS)
        );
        for tick in 0..(POLL_INPUT_BURST_TICKS - 1) {
            assert_eq!(
                sched.on_hideout_tick(
                    t_real
                        + Duration::from_millis(400 + u64::from(tick) * POLL_INPUT_BURST_STEP_MS),
                    true,
                    true
                ),
                Duration::from_millis(POLL_INPUT_BURST_STEP_MS),
                "unexpected interval for burst tick {tick}"
            );
        }
        // Final burst tick completes and returns to steady polling.
        assert_eq!(
            sched.on_hideout_tick(t_real + Duration::from_millis(750), true, true),
            Duration::from_millis(POLL_STASH_OPEN_STEADY_MS)
        );
        assert_eq!(
            sched.phase(),
            AdaptivePollPhase::StashOpen { burst_ticks_left: 0 }
        );

        // Losing chrome starts a short cooldown before idle polling.
        let t_close = t_real + Duration::from_secs(3);
        assert_eq!(
            sched.on_hideout_tick(t_close, false, false),
            Duration::from_millis(POLL_POST_CLOSE_COOLDOWN_MS)
        );
        assert_eq!(sched.phase(), AdaptivePollPhase::PostCloseCooldown);
        assert!(!sched.is_stash_open());
        assert!(!sched.is_watching_open_input());

        assert_eq!(
            sched.on_hideout_tick(t_close + Duration::from_millis(600), false, false),
            Duration::from_millis(POLL_IDLE_SLOW_MS)
        );
        assert!(matches!(sched.phase(), AdaptivePollPhase::Closed { .. }));
        assert_eq!(
            sched.on_hideout_tick(
                t_close + Duration::from_millis(600) + Duration::from_secs(10),
                false,
                false
            ),
            Duration::from_millis(POLL_IDLE_DEEP_MS)
        );
    }

    #[test]
    fn open_stash_input_watcher_triggers_on_lbutton_down_release_fast_tap_and_nav_close_keys() {
        let mut watcher = OpenStashInputWatcher::default();
        let idle = [false; 6];

        // First call seeds baseline without firing
        assert!(!watcher.observe_states(idle, idle));
        assert!(!watcher.observe_states(idle, idle));

        // Pressing LBUTTON triggers IMMEDIATELY on mouse-down (PoE 2 switches tabs on mouse-down!)
        let lbtn_down = [true, false, false, false, false, false];
        assert!(watcher.observe_states(lbtn_down, lbtn_down));
        // Holding LBUTTON down does NOT spam re-triggers
        assert!(!watcher.observe_states(lbtn_down, lbtn_down));
        // Releasing LBUTTON triggers cleanly too
        assert!(watcher.observe_states(idle, idle));
        // Subsequent idle frame does not re-trigger
        assert!(!watcher.observe_states(idle, idle));

        // Ultra-fast click completed between two 25ms slices (`(state & 0x8001) != 0` bit 0) triggers!
        assert!(watcher.observe_states(idle, lbtn_down));

        // Arrow keys (LEFT/RIGHT) and close keys (ESC/SPACE/TAB) trigger on press & fast tap, not hold
        for idx in 1..6 {
            let mut key_active = [false; 6];
            key_active[idx] = true;
            assert!(
                watcher.observe_states(key_active, key_active),
                "key idx {idx} press should trigger"
            );
            assert!(
                !watcher.observe_states(key_active, key_active),
                "key idx {idx} hold should not re-trigger"
            );
            assert!(
                !watcher.observe_states(idle, idle),
                "key idx {idx} release should not trigger"
            );
            // Fast tap caught by bit 0 `(state & 0x8001) != 0`
            assert!(
                watcher.observe_states(idle, key_active),
                "key idx {idx} fast tap should trigger"
            );
        }
    }

    #[test]
    fn specialty_to_regular_to_specialty_stays_in_stash_open_with_1_frame_recapture() {
        let mut sched = AdaptivePollScheduler::default();
        let mut h = TabDetectorHysteresis::default();
        let t0 = Instant::now();

        let make_match = |tab_key: &str, sub: Option<&str>, conf: f64| VisualTabMatch {
            tab_key: tab_key.to_string(),
            sub_tab_key: sub.map(str::to_string),
            trimmed_error: 4.5,
            correlation: 0.88,
            grad_correlation: 0.82,
            slot_support: 0.84,
            confidence: conf,
            offset_dx_px: 0,
            offset_dy_px: 0,
            used_custom_fingerprint: false,
        };
        let make_eval = |matched: Option<VisualTabMatch>, class: &str| MatchEvaluation {
            matched,
            frame_classification: class.to_string(),
            regular_empty_score: 0.15,
            regular_grid_score: 0.10,
            negative_fp_score: 0.0,
            suppression_reason: None,
            best_offset_norm: (0.0, 0.0),
            candidates: Vec::new(),
            frame_stats: FrameQualityStats::default(),
        };

        // A clear currency layout appears immediately on the second chrome tick.
        let _ = sched.on_hideout_tick(t0, true, false);
        assert!(!sched.is_stash_open());
        let _ = sched.on_hideout_tick(t0 + Duration::from_millis(90), true, true);
        assert!(sched.is_stash_open());

        let currency = make_match("currency", None, 0.92);
        let eval_curr = make_eval(Some(currency.clone()), "specialty");
        let h1 = compute_open_frame_hints(
            sched.is_stash_open(),
            h.confirmed_tab(),
            h.confirmed_sub_tab(),
            true,
            &eval_curr,
        );
        assert!(h1.instant_tab_switch);
        assert_eq!(
            step_detector_policy_with_hints(&mut h, Some(&currency), false, false, false, h1),
            DetectorAction::SwitchTab {
                tab_key: "currency".to_string(),
                sub_tab_key: None,
                take_visibility_ownership: true,
            }
        );

        // 2. Switch to Regular / Quad Tab (`chrome == true`, `matched == None`):
        //    - Overlay hides immediately in 1 frame (zero stale ghosting!)
        //    - Scheduler STAYS in `StashOpen` (ZERO PostCloseCooldown, ZERO closed idle!)
        let d_reg = sched.on_hideout_tick(t0 + Duration::from_millis(200), true, false);
        assert_eq!(d_reg, Duration::from_millis(POLL_STASH_OPEN_STEADY_MS));
        assert!(
            sched.is_stash_open(),
            "Switching to Regular tab MUST stay in StashOpen (no PostCloseCooldown!)"
        );
        assert!(sched.is_watching_open_input());

        let mut eval_reg = make_eval(None, "regular_empty");
        let mut obscured = TabDetectorHysteresis::default();
        obscured.sync_baseline(Some(&currency));
        eval_reg.regular_empty_score = 0.56;
        let uncertain =
            compute_open_frame_hints(true, obscured.confirmed_tab(), None, true, &eval_reg);
        assert!(!uncertain.instant_hide);
        assert_eq!(
            step_detector_policy_with_hints(&mut obscured, None, true, false, true, uncertain),
            DetectorAction::None
        );
        assert_eq!(obscured.confirmed_tab(), Some("currency"));
        assert_eq!(
            step_detector_policy_with_hints(&mut obscured, None, true, false, true, uncertain),
            DetectorAction::AutoHide
        );
        eval_reg.regular_empty_score = 0.94;
        let h_reg = compute_open_frame_hints(
            sched.is_stash_open(),
            h.confirmed_tab(),
            h.confirmed_sub_tab(),
            true,
            &eval_reg,
        );
        assert!(h_reg.instant_hide);
        assert_eq!(
            step_detector_policy_with_hints(&mut h, None, true, false, true, h_reg),
            DetectorAction::AutoHide
        );
        assert!(!h.is_open(), "OverlayVisible must be false on Regular tab");
        let repeat = compute_open_frame_hints(true, None, None, true, &eval_reg);
        assert_eq!(
            step_detector_policy_with_hints(&mut h, None, true, false, false, repeat),
            DetectorAction::None,
        );

        // Alternating weak sub-tabs never confirm one another, even from hidden.
        let mut weak = TabDetectorHysteresis::default();
        for (key, confirmed) in [("runes", false), ("idols", false), ("idols", true)] {
            let candidate = make_match("socketables", Some(key), 0.74);
            let eval = make_eval(Some(candidate.clone()), "specialty");
            let hints = compute_open_frame_hints(true, None, None, true, &eval);
            assert!(!hints.instant_tab_switch);
            weak.observe_with_hints(Some(&candidate), hints);
            assert_eq!(weak.is_open(), confirmed);
        }
        assert_eq!(weak.confirmed_sub_tab(), Some("idols"));
        let unknown = make_eval(None, "non_stash");
        let transient = compute_open_frame_hints(
            true,
            weak.confirmed_tab(),
            weak.confirmed_sub_tab(),
            true,
            &unknown,
        );
        assert!(!transient.instant_hide);
        assert_eq!(
            weak.observe_with_hints(None, transient),
            HysteresisTransition::NoChange
        );
        assert!(weak.has_pending_change());
        let recovered = make_match("socketables", Some("idols"), 0.94);
        weak.observe_with_hints(Some(&recovered), OpenFrameHints::default());
        assert!(!weak.has_pending_change());
        assert_eq!(weak.confirmed_sub_tab(), Some("idols"));
        weak.observe_with_hints(None, transient);
        assert_eq!(
            weak.observe_with_hints(None, transient),
            HysteresisTransition::HideStashClosed
        );

        // 3. Click back to Socketables (Runes -> Soul Cores) while still in `StashOpen`:
        //    Recapture on the next frame without another cold open.
        let sock_runes = make_match("socketables", Some("runes"), 0.91);
        let eval_sock1 = make_eval(Some(sock_runes.clone()), "specialty");
        let h_s1 = compute_open_frame_hints(
            sched.is_stash_open(),
            h.confirmed_tab(),
            h.confirmed_sub_tab(),
            true,
            &eval_sock1,
        );
        assert!(h_s1.instant_tab_switch);
        assert_eq!(
            step_detector_policy_with_hints(&mut h, Some(&sock_runes), false, false, false, h_s1),
            DetectorAction::SwitchTab {
                tab_key: "socketables".to_string(),
                sub_tab_key: Some("runes".to_string()),
                take_visibility_ownership: true,
            }
        );

        // Switching between visually similar Socketables sub-tabs (Runes -> Soul Cores) snaps in 1 frame!
        let sock_cores = make_match("socketables", Some("soul_cores"), 0.90);
        let eval_sock2 = make_eval(Some(sock_cores.clone()), "specialty");
        let h_s2 = compute_open_frame_hints(
            sched.is_stash_open(),
            h.confirmed_tab(),
            h.confirmed_sub_tab(),
            true,
            &eval_sock2,
        );
        assert!(h_s2.instant_tab_switch);
        assert_eq!(
            step_detector_policy_with_hints(&mut h, Some(&sock_cores), false, false, true, h_s2),
            DetectorAction::SwitchSubTabOnly {
                tab_key: "socketables".to_string(),
                sub_tab_key: "soul_cores".to_string(),
            }
        );

        // Esc closes the stash and hides the overlay on the first missing panel.
        let d_close = sched.on_hideout_tick(t0 + Duration::from_millis(500), false, false);
        assert_eq!(d_close, Duration::from_millis(POLL_POST_CLOSE_COOLDOWN_MS));
        assert_eq!(sched.phase(), AdaptivePollPhase::PostCloseCooldown);
        let eval_closed = make_eval(None, "non_stash");
        let h_close = compute_open_frame_hints(
            sched.is_stash_open(),
            h.confirmed_tab(),
            h.confirmed_sub_tab(),
            false,
            &eval_closed,
        );
        assert!(h_close.instant_hide);
        assert_eq!(
            step_detector_policy_with_hints(&mut h, None, false, false, true, h_close),
            DetectorAction::AutoHide
        );
        assert!(!h.is_open());
    }

    #[test]
    fn stash_header_anchor_passes_all_13_real_stashes_and_rejects_trade_vendor_inventory_and_dark_ui() {
        let bounds_4k = GameRect {
            x: 0,
            y: 0,
            width: 3840,
            height: 2160,
        };
        let inner_4k = GameRect {
            x: 35,
            y: 254,
            width: 1260,
            height: 1260,
        };
        let plan = compute_expanded_stash_capture_rect(bounds_4k, inner_4k);
        assert_eq!(plan.capture_rect.y, 0);
        assert_eq!(plan.inner_oy, 254);

        // 1. All 13 real 4K specialty screenshots must pass the positive STASH header anchor
        //    under raw exposure, ±20 brightness, 1.25× gamma, and 35% inner-pane item tooltips.
        for &(tab_key, _, file) in ALL_13_SPECIALTY_REFS {
            let exp = load_4k_crop(
                file,
                plan.capture_rect.x as u32,
                plan.capture_rect.y as u32,
                plan.capture_rect.width,
                plan.capture_rect.height,
            );
            let hdr = verify_stash_header_anchor(
                &exp,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                hdr.passed
                    && hdr.header_zncc >= 0.90
                    && hdr.header_grad >= 0.85
                    && hdr.title_zncc >= 0.90
                    && hdr.title_grad >= 0.85,
                "Real stash '{tab_key}' ({file}) failed STASH header anchor: {hdr:?}"
            );

            // Inner-pane tooltip covering ~35% of the stash pane NEVER touches the top header
            let mut with_tip = exp.clone();
            for y in (plan.inner_oy + 100)..(plan.inner_oy + 860) {
                for x in (plan.inner_ox + 260)..(plan.inner_ox + 980) {
                    let idx = ((y * with_tip.width + x) * 4) as usize;
                    with_tip.data[idx] = 18;
                    with_tip.data[idx + 1] = 16;
                    with_tip.data[idx + 2] = 14;
                }
            }
            let chk_tip = verify_stash_panel_chrome(
                &with_tip,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                chk_tip.passed,
                "Tooltip-occluded stash '{tab_key}' failed chrome: {chk_tip:?}"
            );
        }

        // Verify ±20 brightness and 1.25× gamma invariance on the header anchor + full chrome
        let abyss_exp = load_4k_crop(
            "20261207195726_1.jpg",
            plan.capture_rect.x as u32,
            plan.capture_rect.y as u32,
            plan.capture_rect.width,
            plan.capture_rect.height,
        );
        for (label, gain, bias) in [
            ("+20 brightness", 1.0, 20.0),
            ("-20 brightness", 1.0, -20.0),
            ("1.25x gamma", 1.25, 0.0),
        ] {
            let shifted = adjust_exposure(&abyss_exp, gain, bias);
            let hdr = verify_stash_header_anchor(
                &shifted,
                plan.inner_ox,
                plan.inner_oy,
                plan.inner_w,
                plan.inner_h,
            );
            assert!(
                hdr.passed,
                "STASH header anchor must pass under {label}: {hdr:?}"
            );
        }

        // 2. Hard negative: PoE 2's OWN right-side INVENTORY header (same hooded crest, same gold
        //    scroll frame, same red [X] — only title says INVENTORY instead of STASH!) MUST FAIL!
        let inv_inner = GameRect {
            x: 2545,
            y: 254,
            width: 1260,
            height: 1260,
        };
        let inv_plan = compute_expanded_stash_capture_rect(bounds_4k, inv_inner);
        for inv_file in ["20261207195705_1.jpg", "v1_0_1_currency.jpg"] {
            let inv_exp = load_4k_crop(
                inv_file,
                inv_plan.capture_rect.x as u32,
                inv_plan.capture_rect.y as u32,
                inv_plan.capture_rect.width,
                inv_plan.capture_rect.height,
            );
            let inv_hdr = verify_stash_header_anchor(
                &inv_exp,
                inv_plan.inner_ox,
                inv_plan.inner_oy,
                inv_plan.inner_w,
                inv_plan.inner_h,
            );
            assert!(
                !inv_hdr.passed,
                "FALSE POSITIVE: PoE 2 INVENTORY header ({inv_file}) unexpectedly passed STASH anchor: {inv_hdr:?}"
            );
        }

        // 3. Simulated dark Trade / Vendor UI panel with dark neutral bezels & dark footer bar
        //    (specifically crafted to satisfy dark-luma bezel/search-bar heuristics WITHOUT STASH header)
        {
            let w = 700u32;
            let h = 840u32;
            let mut rgb = vec![0u8; (w * h * 3) as usize];
            for y in 0..h {
                for x in 0..w {
                    let (r, g, b) = if y < 140 {
                        // Generic dark modal header with subtle bronze line (Trade / Vendor / Passive UI)
                        if (105..=112).contains(&y) {
                            (68u8, 56u8, 38u8)
                        } else {
                            (18u8, 16u8, 15u8)
                        }
                    } else if y > 770 {
                        // Dark neutral footer strip (luma ~22, sat ~4, low std — mimics search bar!)
                        (24u8, 22u8, 20u8)
                    } else if !(24..=664).contains(&x) {
                        // Dark neutral side bezels (luma ~20)
                        (21u8, 20u8, 19u8)
                    } else {
                        // Smooth dark Trade/Vendor grid interior
                        let cell = ((x / 50) + (y / 50)) % 2;
                        if cell == 0 {
                            (16u8, 15u8, 14u8)
                        } else {
                            (22u8, 21u8, 20u8)
                        }
                    };
                    let idx = ((y * w + x) * 3) as usize;
                    rgb[idx] = r;
                    rgb[idx + 1] = g;
                    rgb[idx + 2] = b;
                }
            }
            let dark_trade = BgraFrame::from_rgb(w, h, &rgb);
            let chk_trade = verify_stash_panel_chrome(&dark_trade, 24, 140, 640, 630);
            assert!(
                !chk_trade.passed && chk_trade.reason.contains("stash_header"),
                "FALSE POSITIVE: Dark Trade/Vendor panel passed chrome check: {chk_trade:?}"
            );
        }

        // 4. Dark uniform & dark noisy UI screens MUST FAIL both header anchor and chrome check
        let uniform_dark = BgraFrame::from_rgb(700, 840, &vec![18u8; 700 * 840 * 3]);
        assert!(!verify_stash_panel_chrome(&uniform_dark, 24, 140, 640, 630).passed);

        let mut noisy_dark = vec![0u8; 700 * 840 * 3];
        for y in 0..840u32 {
            for x in 0..700u32 {
                let v = (((x.wrapping_mul(31) ^ y.wrapping_mul(17)) % 36) + 8) as u8;
                let idx = ((y * 700 + x) * 3) as usize;
                noisy_dark[idx] = v;
                noisy_dark[idx + 1] = v.saturating_sub(1);
                noisy_dark[idx + 2] = v.saturating_sub(2);
            }
        }
        let noisy_frame = BgraFrame::from_rgb(700, 840, &noisy_dark);
        assert!(!verify_stash_panel_chrome(&noisy_frame, 24, 140, 640, 630).passed);
    }

    #[test]
    fn ui_scene_overlay_gate_and_cold_open_edge_correlation_reject_atlas_and_smooth_ui() {
        // 1. UI scene overlay (`Atlas` / `Act 1..6` / `WorldMap`) blocks Hideout & Town polling (`0% CPU`)
        assert!(is_stash_auto_detect_allowed_in_state(
            Some(ZoneKind::Hideout),
            false,
            false
        ));
        assert!(!is_stash_auto_detect_allowed_in_state(
            Some(ZoneKind::Hideout),
            false,
            true
        ));
        assert!(!is_stash_auto_detect_allowed_in_state(
            Some(ZoneKind::Town),
            true,
            true
        ));

        // 2. Cold-open structural edge correlation gate rejects smooth dark matches with weak edges
        let smooth_spoof = VisualTabMatch {
            tab_key: "currency".to_string(),
            sub_tab_key: None,
            trimmed_error: 9.0,
            correlation: 0.70,
            grad_correlation: 0.08, // flat/smooth UI panel has weak structural edge agreement
            slot_support: 0.05,
            confidence: 0.68,
            offset_dx_px: 0,
            offset_dy_px: 0,
            used_custom_fingerprint: false,
        };
        assert!(!passes_cold_open_edge_gate(&smooth_spoof));
        let spoof_eval = MatchEvaluation {
            matched: Some(smooth_spoof),
            frame_classification: "specialty".to_string(),
            regular_empty_score: 0.0,
            regular_grid_score: 0.0,
            negative_fp_score: 0.0,
            suppression_reason: None,
            best_offset_norm: (0.0, 0.0),
            candidates: Vec::new(),
            frame_stats: FrameQualityStats::default(),
        };
        let hints_cold = compute_open_frame_hints(true, None, None, true, &spoof_eval);
        assert!(
            !hints_cold.instant_tab_switch,
            "Cold-open MUST reject low grad_correlation matches"
        );

        // 3. Smooth vertical-gradient dark Trade/Vendor box (mimicking slow luma shading with zero
        //    ornate edge texture) must be rejected by `match_stash_frame_detailed`
        let mut smooth_rgb = vec![0u8; 630 * 630 * 3];
        for y in 0..630u32 {
            for x in 0..630u32 {
                let v = (12.0 + 18.0 * (f64::from(y) / 630.0) + 6.0 * (f64::from(x) / 630.0)) as u8;
                let idx = ((y * 630 + x) * 3) as usize;
                smooth_rgb[idx] = v;
                smooth_rgb[idx + 1] = v;
                smooth_rgb[idx + 2] = v.saturating_sub(1);
            }
        }
        let smooth_panel = BgraFrame::from_rgb(630, 630, &smooth_rgb);
        let eval_smooth =
            match_stash_frame_detailed(&smooth_panel, &HashMap::new(), &[], (0.0, 0.0));
        assert!(
            eval_smooth.matched.is_none(),
            "Smooth dark UI gradient must never match a specialty stash tab: {:?}",
            eval_smooth.matched
        );
    }
}
