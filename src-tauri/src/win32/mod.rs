use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};
use tracing::{info, warn};

use crate::db::{Database, StashOverlayCalibration};
use crate::state::OverlayRuntimeState;

/// Physical screen coordinates (pixels, never logical/DPI-scaled points)
/// returned by Win32 `GetClientRect` + `ClientToScreen`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameWindowState {
    pub detected: bool,
    pub focused: bool,
    pub minimized: bool,
    pub bounds: Option<GameRect>,
    pub window_title: Option<String>,
    /// Per-monitor Windows DPI scale percentage for the PoE 2 window (`100`, `125`, `150`, etc.).
    #[serde(default)]
    pub dpi_scale_pct: u32,
}

impl GameWindowState {
    pub fn dpi_scale(&self) -> f64 {
        if self.dpi_scale_pct == 0 {
            1.0
        } else {
            (f64::from(self.dpi_scale_pct) / 100.0).clamp(0.5, 4.0)
        }
    }
}

/// Known browser / Explorer / terminal / UWP window classes that can carry `"Path of Exile 2 ..."`
/// in their title bar (e.g., PoE 2 Trade or Wiki tabs) and must NEVER hijack PoE 2 detection.
fn is_non_game_shell_class(class_lower: &str) -> bool {
    class_lower.starts_with("chrome_widgetwin")
        || class_lower == "mozillawindowclass"
        || class_lower == "cabinetwclass"
        || class_lower == "explorewclass"
        || class_lower == "applicationframewindow"
        || class_lower == "cascadia_hosting_window_class"
        || class_lower == "consolewindowclass"
        || class_lower == "mintty"
}

/// Returns match priority for a Win32 window:
/// - `2`: Genuine PoE engine class (`POEWindowClass`)
/// - `1`: Clean non-browser window titled `"Path of Exile 2"`
/// - `0`: Not Path of Exile 2
pub fn poe2_window_match_priority(title: &str, class_name: &str) -> u8 {
    let title_lower = title.trim().to_ascii_lowercase();
    let class_lower = class_name.trim().to_ascii_lowercase();

    if title_lower.contains("exilevault") {
        return 0;
    }

    if class_lower == "poewindowclass" {
        if title_lower.is_empty() || title_lower.contains("path of exile") {
            return 2;
        }
        return 0;
    }

    if is_non_game_shell_class(&class_lower) {
        return 0;
    }

    if title_lower == "path of exile 2" {
        1
    } else {
        0
    }
}

/// Verifies a Windows process executable name belongs to Path of Exile 2 (Steam, Standalone,
/// Epic, or Kakao) so other games like CS2, browsers, or desktop apps NEVER trigger PoE 2 hooks.
pub fn is_poe2_executable_name(exe_path_or_name: &str) -> bool {
    let file_name = exe_path_or_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    file_name.starts_with("pathofexile") && file_name.ends_with(".exe")
}

/// Fail-closed executable verification for candidate PoE 2 windows:
/// - `priority == 0`: always rejected.
/// - `priority == 1` (title-only `"Path of Exile 2"` match without `POEWindowClass`):
///   MUST positively verify `pathofexile*.exe` (returns `false` when `exe` is `None` or non-PoE).
/// - `priority >= 2` (`POEWindowClass`): rejects any confirmed non-PoE executable (e.g., `cs2.exe`),
///   allowing `None` only when `OpenProcess` cannot query an elevated genuine `POEWindowClass`.
pub fn should_accept_poe2_window_match(priority: u8, exe_path_or_name: Option<&str>) -> bool {
    match priority {
        0 => false,
        1 => exe_path_or_name.is_some_and(is_poe2_executable_name),
        _ => exe_path_or_name.is_none_or(is_poe2_executable_name),
    }
}

/// Pure drag-lock liveness guard: a HUD widget pointer drag can only remain active while the
/// physical left mouse button is still held down (prevents permanently stuck non-click-through HUD
/// if a dragged widget unmounts mid-drag or Windows drops pointer capture).
pub fn resolve_pointer_dragging_state(flag_dragging: bool, lmb_physically_down: bool) -> bool {
    flag_dragging && lmb_physically_down
}

/// Checks whether a Win32 window belongs to Path of Exile 2.
#[cfg(test)]
pub fn is_poe2_window(title: &str, class_name: &str) -> bool {
    poe2_window_match_priority(title, class_name) > 0
}

/// Computes the exact physical screen rectangle to pass to `BitBlt(GetDC(NULL), ...)`
/// from PoE 2's physical client `bounds` and the DPI-invariant normalized `[0.0..=1.0]`
/// calibration ratios. Clamps strictly within `bounds` across 100%/125%/150%/200% DPI
/// and multi-monitor (including negative-coordinate) desktop layouts.
pub fn compute_capture_physical_rect(
    bounds: GameRect,
    cal: &StashOverlayCalibration,
) -> GameRect {
    let bw = f64::from(bounds.width.max(1));
    let bh = f64::from(bounds.height.max(1));

    let rel_x = (cal.norm_x.clamp(0.0, 0.98) * bw).round() as i32;
    let rel_y = (cal.norm_y.clamp(0.0, 0.98) * bh).round() as i32;
    let rel_x = rel_x.clamp(0, (bounds.width as i32).saturating_sub(1).max(0));
    let rel_y = rel_y.clamp(0, (bounds.height as i32).saturating_sub(1).max(0));

    let max_w = (bounds.width as i32 - rel_x).max(1) as u32;
    let max_h = (bounds.height as i32 - rel_y).max(1) as u32;

    let width = ((cal.norm_width.clamp(0.02, 1.0) * bw).round() as u32).clamp(1, max_w);
    let height = ((cal.norm_height.clamp(0.02, 1.0) * bh).round() as u32).clamp(1, max_h);

    GameRect {
        x: bounds.x.saturating_add(rel_x),
        y: bounds.y.saturating_add(rel_y),
        width,
        height,
    }
}

/// Computes a HUD-local physical origin `(x, y)` for the Ctrl+D Price Check drawer,
/// clamping it cleanly inside `bounds` so it never overflows off-screen or outside PoE 2.
pub fn clamp_drawer_origin(
    cursor_x: i32,
    cursor_y: i32,
    bounds: GameRect,
    drawer_w: i32,
    drawer_h: i32,
    margin: i32,
) -> (i32, i32) {
    let local_x = cursor_x.saturating_sub(bounds.x) + 18;
    let local_y = cursor_y.saturating_sub(bounds.y) + 18;

    let max_x = (bounds.width as i32 - drawer_w - margin).max(margin);
    let max_y = (bounds.height as i32 - drawer_h - margin).max(margin);

    let clamped_x = local_x.clamp(margin, max_x);
    let clamped_y = local_y.clamp(margin, max_y);
    (clamped_x, clamped_y)
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    use super::{
        poe2_window_match_priority, should_accept_poe2_window_match, GameRect, GameWindowState,
    };
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetAncestor, GetClassNameW, GetClientRect, GetCursorPos, GetForegroundWindow,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
        SetWindowDisplayAffinity, SetWindowPos, GA_ROOT, GA_ROOTOWNER, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOOWNERZORDER, SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    struct SearchContext {
        best_priority: u8,
        found_hwnd: Option<HWND>,
        found_title: Option<String>,
    }

    unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }

        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };

        let mut class_buf = [0u16; 256];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        let class_name = if class_len > 0 {
            String::from_utf16_lossy(&class_buf[..class_len as usize])
        } else {
            String::new()
        };

        let priority = poe2_window_match_priority(&title, &class_name);
        if priority > 0 {
            let exe_name = query_hwnd_exe_name(hwnd);
            if !should_accept_poe2_window_match(priority, exe_name.as_deref()) {
                return BOOL(1);
            }
            let ctx = &mut *(lparam.0 as *mut SearchContext);
            if priority > ctx.best_priority {
                ctx.best_priority = priority;
                ctx.found_hwnd = Some(hwnd);
                ctx.found_title = Some(title);
                if priority >= 2 {
                    return BOOL(0); // Genuine POEWindowClass found — stop immediately
                }
            }
        }

        BOOL(1)
    }

    fn find_poe2_window() -> Option<(HWND, String)> {
        let mut ctx = SearchContext {
            best_priority: 0,
            found_hwnd: None,
            found_title: None,
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_proc),
                LPARAM((&mut ctx as *mut SearchContext) as isize),
            );
        }
        ctx.found_hwnd
            .map(|hwnd| (hwnd, ctx.found_title.unwrap_or_default()))
    }

    unsafe fn query_hwnd_exe_name(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }

    pub fn is_current_process_foreground() -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return false;
            }
            let mut fg_pid = 0u32;
            let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            fg_pid != 0 && fg_pid == std::process::id()
        }
    }

    unsafe fn is_foreground_same_game(fg: HWND, poe_hwnd: HWND) -> bool {
        if fg.0.is_null() {
            return false;
        }
        if fg == poe_hwnd {
            return true;
        }
        if GetAncestor(fg, GA_ROOT) == poe_hwnd || GetAncestor(fg, GA_ROOTOWNER) == poe_hwnd {
            return true;
        }
        let mut fg_pid = 0u32;
        let mut poe_pid = 0u32;
        let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        let _ = GetWindowThreadProcessId(poe_hwnd, Some(&mut poe_pid));
        fg_pid != 0 && fg_pid == poe_pid
    }

    pub fn query_game_window_state() -> GameWindowState {
        let Some((hwnd, title)) = find_poe2_window() else {
            return GameWindowState::default();
        };

        unsafe {
            let minimized = IsIconic(hwnd).as_bool();
            let fg = GetForegroundWindow();
            let focused = !minimized && is_foreground_same_game(fg, hwnd);

            let dpi = GetDpiForWindow(hwnd);
            let dpi_scale_pct = if dpi > 0 {
                ((f64::from(dpi) / 96.0) * 100.0).round().clamp(50.0, 400.0) as u32
            } else {
                100
            };

            let bounds = if minimized {
                None
            } else {
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect).is_ok() {
                    let width = (rect.right - rect.left).max(0) as u32;
                    let height = (rect.bottom - rect.top).max(0) as u32;
                    if width > 0 && height > 0 {
                        let mut top_left = POINT {
                            x: rect.left,
                            y: rect.top,
                        };
                        if ClientToScreen(hwnd, &mut top_left).as_bool() {
                            Some(GameRect {
                                x: top_left.x,
                                y: top_left.y,
                                width,
                                height,
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            GameWindowState {
                detected: true,
                focused,
                minimized,
                bounds,
                window_title: Some(title),
                dpi_scale_pct,
            }
        }
    }

    pub fn focus_game_window() -> bool {
        let Some((hwnd, _)) = find_poe2_window() else {
            return false;
        };
        unsafe {
            if IsIconic(hwnd).as_bool() {
                return false;
            }
            SetForegroundWindow(hwnd).as_bool()
        }
    }

    pub fn get_cursor_physical_pos() -> Option<(i32, i32)> {
        let mut pt = POINT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_ok() {
                Some((pt.x, pt.y))
            } else {
                None
            }
        }
    }

    pub fn is_hwnd_foreground(raw_hwnd: *mut c_void) -> bool {
        if raw_hwnd.is_null() {
            return false;
        }
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return false;
            }
            let target = HWND(raw_hwnd);
            fg == target
                || GetAncestor(fg, GA_ROOT) == target
                || GetAncestor(fg, GA_ROOTOWNER) == target
        }
    }

    /// Applies `WDA_EXCLUDEFROMCAPTURE` (`0x00000011`, NOT `WDA_MONITOR`) so desktop `BitBlt`
    /// captures raw PoE 2 frames underneath the transparent HUD overlay with zero self-occlusion.
    pub fn set_hwnd_display_affinity(raw_hwnd: *mut c_void, exclude: bool) -> bool {
        if raw_hwnd.is_null() {
            return false;
        }
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe { SetWindowDisplayAffinity(HWND(raw_hwnd), affinity).is_ok() }
    }

    pub fn is_left_mouse_button_down() -> bool {
        unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0 }
    }

    /// Atomically positions and resizes an HWND in physical desktop coordinates without activating
    /// it, preventing `WM_DPICHANGED` rescale races between separate move and resize calls.
    pub fn set_hwnd_physical_rect(raw_hwnd: *mut c_void, bounds: GameRect) -> bool {
        if raw_hwnd.is_null() {
            return false;
        }
        unsafe {
            SetWindowPos(
                HWND(raw_hwnd),
                HWND_TOPMOST,
                bounds.x,
                bounds.y,
                bounds.width as i32,
                bounds.height as i32,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .is_ok()
        }
    }

    /// Launches a validated HTTPS URL in the user's default browser directly via Win32
    /// `ShellExecuteW` (zero PowerShell, zero `cmd.exe`, zero `explorer.exe` arg-parsing quirks,
    /// zero console window flash, and full support for long Trade2 `?q=...` URLs).
    pub fn open_url_with_shell(url: &str) -> Result<(), String> {
        let verb_wide: Vec<u16> = "open\0".encode_utf16().collect();
        let url_wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            ShellExecuteW(
                HWND(std::ptr::null_mut()),
                PCWSTR(verb_wide.as_ptr()),
                PCWSTR(url_wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            Err(format!(
                "ShellExecuteW failed with code {}",
                res.0 as isize
            ))
        } else {
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::ffi::c_void;

    use super::{GameRect, GameWindowState};

    pub fn query_game_window_state() -> GameWindowState {
        GameWindowState::default()
    }

    pub fn focus_game_window() -> bool {
        false
    }

    pub fn get_cursor_physical_pos() -> Option<(i32, i32)> {
        None
    }

    pub fn is_current_process_foreground() -> bool {
        false
    }

    pub fn is_hwnd_foreground(_raw_hwnd: *mut c_void) -> bool {
        false
    }

    pub fn set_hwnd_display_affinity(_raw_hwnd: *mut c_void, _exclude: bool) -> bool {
        false
    }

    pub fn is_left_mouse_button_down() -> bool {
        false
    }

    pub fn set_hwnd_physical_rect(_raw_hwnd: *mut c_void, _bounds: GameRect) -> bool {
        false
    }

    pub fn open_url_with_shell(_url: &str) -> Result<(), String> {
        Ok(())
    }
}

pub use platform::{
    focus_game_window, get_cursor_physical_pos, is_current_process_foreground,
    open_url_with_shell, query_game_window_state,
};

pub fn is_hud_window_foreground(app: &AppHandle) -> bool {
    #[cfg(windows)]
    {
        if let Some(hud) = app.get_webview_window("hud") {
            if let Ok(hwnd) = hud.hwnd() {
                return platform::is_hwnd_foreground(hwnd.0);
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        false
    }
}

/// Checks whether a physical screen cursor coordinate `(cursor_x, cursor_y)` falls within
/// any reported HUD widget's physical-pixel bounding box relative to `(hud_origin_x, hud_origin_y)`.
pub fn cursor_hits_any_widget_rect(
    cursor_x: i32,
    cursor_y: i32,
    hud_origin_x: i32,
    hud_origin_y: i32,
    rects: &[crate::state::HudInteractiveRect],
    pad_px: f64,
) -> bool {
    let rel_x = f64::from(cursor_x - hud_origin_x);
    let rel_y = f64::from(cursor_y - hud_origin_y);
    rects.iter().any(|r| {
        r.width > 0.0
            && r.height > 0.0
            && rel_x >= (r.x - pad_px)
            && rel_x <= (r.x + r.width + pad_px)
            && rel_y >= (r.y - pad_px)
            && rel_y <= (r.y + r.height + pad_px)
    })
}

/// Lightweight 35ms cursor-vs-widget hit-test loop that enables click/drag ONLY when the cursor
/// is over an active HUD widget (or actively dragging), keeping the rest of the HUD 100% click-through.
fn spawn_hud_hittest_tracker(app: AppHandle) {
    thread::Builder::new()
        .name("poe2-hud-hittest".to_string())
        .spawn(move || {
            loop {
                let Some(st) = app.try_state::<OverlayRuntimeState>() else {
                    thread::sleep(Duration::from_millis(200));
                    continue;
                };
                if st.is_quitting.load(Ordering::SeqCst) {
                    break;
                }
                let Some(hud) = app.get_webview_window("hud") else {
                    thread::sleep(Duration::from_millis(250));
                    continue;
                };
                let is_visible = hud.is_visible().unwrap_or(false);

                if !is_visible {
                    st.hud_cursor_over_widget.store(false, Ordering::SeqCst);
                    st.hud_pointer_dragging.store(false, Ordering::SeqCst);
                    if let Ok(mut applied) = st.hud_ignore_cursor_lock.lock() {
                        *applied = None;
                    }
                    thread::sleep(Duration::from_millis(200));
                    continue;
                }

                let price_check_open = st.price_check_open.lock().map(|g| *g).unwrap_or(false);
                let modal_interactive = st.hud_edit_mode.lock().map(|g| *g).unwrap_or(false)
                    || st.stash_calibration_mode.lock().map(|g| *g).unwrap_or(false)
                    || st.purchase_capture_open.lock().map(|g| *g).unwrap_or(false);

                if modal_interactive {
                    let _ = crate::state::sync_hud_interactivity_if_changed(&app);
                    thread::sleep(Duration::from_millis(80));
                    continue;
                }

                let raw_dragging = st.hud_pointer_dragging.load(Ordering::SeqCst);
                let dragging = resolve_pointer_dragging_state(
                    raw_dragging,
                    platform::is_left_mouse_button_down(),
                );
                if raw_dragging && !dragging {
                    // Self-heal if widget unmounted mid-drag or pointer capture was lost
                    st.hud_pointer_dragging.store(false, Ordering::SeqCst);
                }

                let rects = if dragging {
                    Vec::new()
                } else {
                    st.hud_interactive_rects
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default()
                };

                let hit = if dragging {
                    true
                } else if rects.is_empty() {
                    false
                } else if let Some((cx, cy)) = get_cursor_physical_pos() {
                    let origin = hud
                        .outer_position()
                        .ok()
                        .map(|p| (p.x, p.y))
                        .or_else(|| {
                            st.game_window
                                .lock()
                                .ok()
                                .and_then(|gw| gw.bounds.map(|b| (b.x, b.y)))
                        });
                    if let Some((ox, oy)) = origin {
                        let pad = if price_check_open { 6.0 } else { 4.0 };
                        cursor_hits_any_widget_rect(cx, cy, ox, oy, &rects, pad)
                    } else {
                        false
                    }
                } else {
                    false
                };

                st.hud_cursor_over_widget.store(hit, Ordering::SeqCst);
                let _ = crate::state::sync_hud_interactivity_if_changed(&app);

                let sleep_ms = if price_check_open {
                    20
                } else if !dragging && rects.is_empty() {
                    200
                } else {
                    35
                };
                thread::sleep(Duration::from_millis(sleep_ms));
            }
        })
        .ok();
}

/// Applies `SetWindowDisplayAffinity(..., WDA_EXCLUDEFROMCAPTURE)` on the named Tauri window
/// (used on `"hud"` so passive `BitBlt` never captures our own overlay badges or scrims).
static OVERLAY_SCREENSHOT_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_overlay_screenshot_mode() -> bool {
    OVERLAY_SCREENSHOT_MODE.load(Ordering::SeqCst)
}

pub fn set_overlay_screenshot_mode(app: &AppHandle, enabled: bool) -> bool {
    OVERLAY_SCREENSHOT_MODE.store(enabled, Ordering::SeqCst);
    if enabled {
        let _ = set_window_capture_exclusion(app, "hud", false);
    }
    enabled
}

/// Switches a window between `WDA_EXCLUDEFROMCAPTURE` (invisible to BitBlt/capture)
/// and `WDA_NONE` (normal capturable window for Win+Shift+S / PrintScreen / OBS).
pub fn set_window_capture_exclusion(app: &AppHandle, label: &str, exclude: bool) -> bool {
    #[cfg(windows)]
    let ok = if let Some(win) = app.get_webview_window(label) {
        match win.hwnd() {
            Ok(hwnd) => {
                let res = platform::set_hwnd_display_affinity(hwnd.0, exclude);
                if res {
                    info!(
                        "Set display affinity on '{label}' to {}",
                        if exclude { "WDA_EXCLUDEFROMCAPTURE" } else { "WDA_NONE" }
                    );
                } else {
                    warn!("SetWindowDisplayAffinity(exclude={exclude}) returned false for '{label}'");
                }
                res
            }
            Err(err) => {
                warn!("Could not resolve native HWND for '{label}' window: {err}");
                false
            }
        }
    } else {
        false
    };

    #[cfg(not(windows))]
    let ok = {
        let _ = (app, label, exclude);
        false
    };

    if label == "hud" {
        if let Some(st) = app.try_state::<OverlayRuntimeState>() {
            if let Ok(mut guard) = st.hud_excluded_from_capture.lock() {
                *guard = if exclude { ok } else { false };
            }
        }
    }

    if exclude {
        ok
    } else {
        false
    }
}

pub fn exclude_window_from_capture(app: &AppHandle, label: &str) -> bool {
    set_window_capture_exclusion(app, label, true)
}

/// Aligns the transparent `hud` window to physical Win32 bounds atomically via `SetWindowPos`
/// (with `PhysicalPosition`/`PhysicalSize` fallback) so mixed-DPI monitor crossings (`100%`/`125%`/
/// `150%`/`200%`) never suffer `WM_DPICHANGED` rescale drift or clipping.
pub fn align_hud_to_physical_rect(app: &AppHandle, bounds: GameRect) {
    if let Some(hud) = app.get_webview_window("hud") {
        #[cfg(windows)]
        {
            if let Ok(hwnd) = hud.hwnd() {
                if platform::set_hwnd_physical_rect(hwnd.0, bounds) {
                    return;
                }
            }
        }
        let _ = hud.set_position(PhysicalPosition::new(bounds.x, bounds.y));
        let _ = hud.set_size(PhysicalSize::new(bounds.width, bounds.height));
    }
}

/// Aligns the `hud` window to the primary monitor's physical bounds when
/// PoE 2 is not running (e.g., during Dev Preview or `Ctrl+D` preview).
pub fn align_hud_to_primary_monitor(app: &AppHandle) -> Option<GameRect> {
    let hud = app.get_webview_window("hud")?;
    let monitor = hud
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| hud.primary_monitor().ok().flatten())?;
    let pos = monitor.position();
    let size = monitor.size();
    let rect = GameRect {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    };
    let _ = hud.set_position(PhysicalPosition::new(rect.x, rect.y));
    let _ = hud.set_size(PhysicalSize::new(rect.width, rect.height));
    Some(rect)
}

fn auto_dismiss_transient_hud_modals(app: &AppHandle) {
    let Some(st) = app.try_state::<OverlayRuntimeState>() else {
        return;
    };
    let closed_pc = if let Ok(mut guard) = st.price_check_open.lock() {
        let was = *guard;
        *guard = false;
        was
    } else {
        false
    };
    let closed_buy = if let Ok(mut guard) = st.purchase_capture_open.lock() {
        let was = *guard;
        *guard = false;
        was
    } else {
        false
    };
    if closed_pc || closed_buy {
        if closed_pc {
            if let Some(trade) = app.try_state::<crate::trade::TradeService>() {
                trade.cancel_active_search();
            }
            let _ = app.emit("price-check-closed", ());
        }
        if closed_buy {
            let _ = app.emit("purchase-capture-closed", ());
        }
        st.hud_pointer_dragging.store(false, Ordering::SeqCst);
        let _ = crate::state::sync_hud_interactivity(app);
        let _ = crate::state::emit_overlay_status(app);
    }
}

pub fn spawn_game_window_tracker(app: AppHandle) {
    spawn_hud_hittest_tracker(app.clone());
    thread::Builder::new()
        .name("poe2-win32-tracker".to_string())
        .spawn(move || {
            let mut last_state = GameWindowState::default();
            let mut unfocused_transient_modal_ticks: u8 = 0;
            let mut price_check_seen_focused = false;
            loop {
                if app
                    .try_state::<OverlayRuntimeState>()
                    .is_some_and(|st| st.is_quitting.load(Ordering::SeqCst))
                {
                    break;
                }

                let current = query_game_window_state();

                let settings = app
                    .try_state::<Database>()
                    .and_then(|db| db.get_settings().ok())
                    .unwrap_or_default();

                let (
                    edit_mode,
                    price_check_open,
                    stash_overlay_visible,
                    stash_calibration,
                    purchase_capture_open,
                    hud_excluded,
                ) = app
                    .try_state::<OverlayRuntimeState>()
                    .map(|st| {
                        let e = st.hud_edit_mode.lock().map(|g| *g).unwrap_or(false);
                        let p = st.price_check_open.lock().map(|g| *g).unwrap_or(false);
                        let s = st.stash_overlay_visible.lock().map(|g| *g).unwrap_or(false);
                        let c = st.stash_calibration_mode.lock().map(|g| *g).unwrap_or(false);
                        let b = st.purchase_capture_open.lock().map(|g| *g).unwrap_or(false);
                        let ex = st
                            .hud_excluded_from_capture
                            .lock()
                            .map(|g| *g)
                            .unwrap_or(false);
                        (e, p, s, c, b, ex)
                    })
                    .unwrap_or((false, false, false, false, false, false));

                let poe2_actively_focused =
                    current.detected && current.focused && !current.minimized;
                let exilevault_focused = is_current_process_foreground();
                let overlay_controls_active = poe2_actively_focused
                    || (exilevault_focused && (current.detected || settings.hud_dev_preview));
                crate::hotkeys::sync_runtime_hotkeys(
                    &app,
                    poe2_actively_focused,
                    overlay_controls_active,
                );

                // Auto-dismiss transient HUD overlays (Price Check / Purchase Capture)
                // if the user clicks outside back into PoE 2 or Alt-Tabs away to another app.
                // Once Price Check has received focus at least once, dismiss on the very first
                // unfocused tick (on top of the 0ms webview blur dismissal) for zero-lag UX.
                let mut price_check_open = price_check_open;
                let mut purchase_capture_open = purchase_capture_open;
                if !price_check_open {
                    price_check_seen_focused = false;
                } else if exilevault_focused {
                    price_check_seen_focused = true;
                }
                if (price_check_open || purchase_capture_open) && !exilevault_focused {
                    unfocused_transient_modal_ticks =
                        unfocused_transient_modal_ticks.saturating_add(1);
                    let dismiss_threshold =
                        if price_check_open && !purchase_capture_open && price_check_seen_focused {
                            1
                        } else {
                            2
                        };
                    if unfocused_transient_modal_ticks >= dismiss_threshold {
                        auto_dismiss_transient_hud_modals(&app);
                        price_check_open = false;
                        purchase_capture_open = false;
                        price_check_seen_focused = false;
                        unfocused_transient_modal_ticks = 0;
                    }
                } else {
                    unfocused_transient_modal_ticks = 0;
                }

                let state_changed = current != last_state;
                if state_changed {
                    if let Some(st) = app.try_state::<OverlayRuntimeState>() {
                        if let Ok(mut guard) = st.game_window.lock() {
                            *guard = current.clone();
                        }
                    }

                    if let Some(bounds) = current.bounds {
                        align_hud_to_physical_rect(&app, bounds);
                    }

                    let _ = app.emit("game-window-state", &current);
                    last_state = current.clone();
                }

                let any_interactive =
                    edit_mode || price_check_open || stash_calibration || purchase_capture_open;

                if let Some(hud) = app.get_webview_window("hud") {
                    let raw_dragging = app
                        .try_state::<OverlayRuntimeState>()
                        .map(|st| st.hud_pointer_dragging.load(Ordering::SeqCst))
                        .unwrap_or(false);
                    let hud_dragging = resolve_pointer_dragging_state(
                        raw_dragging,
                        platform::is_left_mouse_button_down(),
                    );
                    if raw_dragging && !hud_dragging {
                        if let Some(st) = app.try_state::<OverlayRuntimeState>() {
                            st.hud_pointer_dragging.store(false, Ordering::SeqCst);
                        }
                    }
                    let hud_focused_or_dragging = is_hud_window_foreground(&app) || hud_dragging;
                    let game_or_app_focused =
                        poe2_actively_focused || exilevault_focused || hud_focused_or_dragging;
                    // Never keep an always-on-top interactive HUD visible over unrelated foreground
                    // apps (CS2, browsers, desktop) when neither PoE 2 nor ExileVault II is focused.
                    let should_show = (settings.hud_enabled
                        && current.detected
                        && !current.minimized
                        && (current.focused || (any_interactive && exilevault_focused) || hud_focused_or_dragging))
                        || (stash_overlay_visible
                            && current.detected
                            && !current.minimized
                            && (current.focused || hud_focused_or_dragging))
                        || (settings.hud_dev_preview && settings.hud_enabled && exilevault_focused)
                        || (any_interactive && game_or_app_focused);

                    // Keep HUD capturable (WDA_NONE) for Price Check, HUD Edit, Purchase Capture,
                    // non-stash HUDs, or when Screenshot Mode is toggled on. Exclude ONLY when
                    // Stash Slot Overlay or Calibration needs raw BitBlt underneath.
                    let wants_exclude = !is_overlay_screenshot_mode()
                        && !price_check_open
                        && !edit_mode
                        && !purchase_capture_open
                        && (stash_overlay_visible || stash_calibration);

                    let is_visible = hud.is_visible().unwrap_or(false);
                    if should_show && !is_visible {
                        if let Some(bounds) = current.bounds {
                            align_hud_to_physical_rect(&app, bounds);
                        } else {
                            let _ = align_hud_to_primary_monitor(&app);
                        }
                        if wants_exclude != hud_excluded {
                            let _ = set_window_capture_exclusion(&app, "hud", wants_exclude);
                        }
                        let _ = hud.show();
                    } else if should_show && is_visible {
                        // Self-heal mixed-DPI `WM_DPICHANGED` size/origin drift if Windows rescaled `hud`
                        if let Some(bounds) = current.bounds {
                            let pos_drift = hud
                                .outer_position()
                                .ok()
                                .is_some_and(|p| p.x != bounds.x || p.y != bounds.y);
                            let size_drift = hud
                                .outer_size()
                                .ok()
                                .is_some_and(|s| s.width != bounds.width || s.height != bounds.height);
                            if pos_drift || size_drift {
                                align_hud_to_physical_rect(&app, bounds);
                            }
                        }
                        if wants_exclude != hud_excluded {
                            let _ = set_window_capture_exclusion(&app, "hud", wants_exclude);
                        }
                    } else if !should_show && is_visible {
                        let _ = hud.set_ignore_cursor_events(true);
                        let _ = hud.hide();
                    }
                }

                let sleep_ms = if !current.detected && !exilevault_focused && !any_interactive {
                    1000
                } else {
                    250
                };
                thread::sleep(Duration::from_millis(sleep_ms));
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poe2_window_matcher_identifies_game_and_rejects_self_and_browsers() {
        assert_eq!(poe2_window_match_priority("Path of Exile 2", "POEWindowClass"), 2);
        assert_eq!(poe2_window_match_priority("Path of Exile 2", "SomeOtherClass"), 1);
        assert_eq!(poe2_window_match_priority("Path of Exile", "POEWindowClass"), 2);
        assert!(is_poe2_window("Path of Exile 2", "POEWindowClass"));
        assert!(!is_poe2_window("ExileVault II", "Chrome_WidgetWin_1"));
        assert!(!is_poe2_window("ExileVault II — Path of Exile 2", "POEWindowClass"));
        assert!(!is_poe2_window("Path of Exile 2 Trade - Google Chrome", "Chrome_WidgetWin_1"));
        assert!(!is_poe2_window("Path of Exile 2", "Chrome_WidgetWin_1"));
        assert!(!is_poe2_window("Path of Exile 2", "MozillaWindowClass"));
        assert!(!is_poe2_window("Path of Exile 2", "CabinetWClass"));
        assert!(!is_poe2_window("Visual Studio Code", "Chrome_WidgetWin_1"));
    }

    #[test]
    fn hud_hittest_handles_physical_dpi_scaling_and_multi_monitor_offsets() {
        // Simulated 150% DPI scaling on a secondary monitor starting at x=2560, y=0:
        // CSS rect (68, 196, 304, 180) * 1.5 => physical relative (102, 294, 456, 270)
        let rects = vec![crate::state::HudInteractiveRect {
            widget_id: "act_tracker".to_string(),
            x: 102.0,
            y: 294.0,
            width: 456.0,
            height: 270.0,
        }];
        // Cursor inside widget header in physical screen coordinates
        assert!(cursor_hits_any_widget_rect(2560 + 200, 310, 2560, 0, &rects, 4.0));
        // Cursor right on padded border
        assert!(cursor_hits_any_widget_rect(2560 + 98, 290, 2560, 0, &rects, 4.0));
        // Cursor outside widget (PoE 2 gameplay area) must remain click-through
        assert!(!cursor_hits_any_widget_rect(2560 + 800, 500, 2560, 0, &rects, 4.0));
        assert!(!cursor_hits_any_widget_rect(100, 310, 2560, 0, &rects, 4.0));
    }

    #[test]
    fn poe2_executable_matcher_accepts_poe2_and_rejects_cs2_and_browsers() {
        assert!(is_poe2_executable_name(r"C:\Steam\PathOfExileSteam.exe"));
        assert!(is_poe2_executable_name("PathOfExile.exe"));
        assert!(is_poe2_executable_name("PathOfExile_x64Steam.exe"));
        assert!(is_poe2_executable_name("PathOfExile2.exe"));
        assert!(!is_poe2_executable_name(r"C:\Steam\cs2.exe"));
        assert!(!is_poe2_executable_name("chrome.exe"));
        assert!(!is_poe2_executable_name("exile-vault-2.exe"));
        assert!(!is_poe2_executable_name("Discord.exe"));
    }

    #[test]
    fn compute_capture_physical_rect_handles_dpi_scales_and_multi_monitor() {
        // 100% DPI on 1920x1080 primary monitor
        let cal = StashOverlayCalibration {
            resolution_key: "1920x1080@100".to_string(),
            norm_x: 0.0125,
            norm_y: 0.15,
            norm_width: 0.33,
            norm_height: 0.585,
            default_grid_size: 12,
            updated_at: 1,
        };
        let r_100 = compute_capture_physical_rect(
            GameRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            &cal,
        );
        assert_eq!(r_100.x, 24);
        assert_eq!(r_100.y, 162);
        assert_eq!(r_100.width, 634);
        assert_eq!(r_100.height, 632);

        // 125% DPI on 2560x1440 (physical client bounds stay 2560x1440 under Per-Monitor V2)
        let r_125 = compute_capture_physical_rect(
            GameRect {
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
            },
            &cal,
        );
        assert_eq!(r_125.x, 32);
        assert_eq!(r_125.y, 216);
        assert_eq!(r_125.width, 845);
        assert_eq!(r_125.height, 842);

        // 150% DPI on 3840x2160 secondary monitor positioned left of primary (negative physical X)
        let r_150_left = compute_capture_physical_rect(
            GameRect {
                x: -3840,
                y: 120,
                width: 3840,
                height: 2160,
            },
            &cal,
        );
        assert_eq!(r_150_left.x, -3840 + 48);
        assert_eq!(r_150_left.y, 120 + 324);
        assert_eq!(r_150_left.width, 1267);
        assert_eq!(r_150_left.height, 1264);

        // Overflow calibration clamps strictly inside physical client bounds
        let overflow_cal = StashOverlayCalibration {
            resolution_key: "1920x1080@100".to_string(),
            norm_x: 0.80,
            norm_y: 0.80,
            norm_width: 0.50,
            norm_height: 0.50,
            default_grid_size: 12,
            updated_at: 1,
        };
        let clamped = compute_capture_physical_rect(
            GameRect {
                x: 100,
                y: 50,
                width: 1000,
                height: 1000,
            },
            &overflow_cal,
        );
        assert_eq!(clamped.x, 900);
        assert_eq!(clamped.y, 850);
        assert_eq!(clamped.width, 200);
        assert_eq!(clamped.height, 200);
    }

    #[test]
    fn clamp_drawer_origin_respects_edges_and_negative_monitors() {
        // Primary 2560x1440 monitor at 150% DPI (physical pixels)
        let bounds = GameRect {
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        };
        // Cursor near bottom-right corner
        let (x, y) = clamp_drawer_origin(2520, 1410, bounds, 420, 520, 16);
        assert_eq!(x, 2560 - 420 - 16);
        assert_eq!(y, 1440 - 520 - 16);

        // Secondary left monitor with negative physical X
        let left_monitor = GameRect {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let (lx, ly) = clamp_drawer_origin(-1915, 10, left_monitor, 400, 480, 16);
        assert_eq!(lx, 23);
        assert_eq!(ly, 28);
    }

    #[test]
    fn pointer_dragging_auto_resets_when_lmb_is_not_physically_held() {
        // P0-1: drag stays active ONLY while both flag and physical LMB are true
        assert!(resolve_pointer_dragging_state(true, true));
        assert!(!resolve_pointer_dragging_state(true, false));
        assert!(!resolve_pointer_dragging_state(false, true));
        assert!(!resolve_pointer_dragging_state(false, false));
    }

    #[test]
    fn poe2_window_match_fails_closed_for_priority_1_and_rejects_cs2() {
        // P0-3: priority-1 title-only matches MUST positively confirm pathofexile*.exe
        assert!(!should_accept_poe2_window_match(1, None));
        assert!(!should_accept_poe2_window_match(1, Some(r"C:\Games\cs2\cs2.exe")));
        assert!(should_accept_poe2_window_match(
            1,
            Some(r"C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\PathOfExileSteam.exe")
        ));
        // Priority-2 POEWindowClass rejects confirmed non-PoE executables, allows genuine PoE or elevated None
        assert!(!should_accept_poe2_window_match(2, Some(r"C:\Games\cs2\cs2.exe")));
        assert!(should_accept_poe2_window_match(2, Some(r"C:\PoE2\PathOfExile_x64.exe")));
        assert!(should_accept_poe2_window_match(2, None));
        assert!(!should_accept_poe2_window_match(0, Some(r"C:\PoE2\PathOfExile_x64.exe")));
    }
}
