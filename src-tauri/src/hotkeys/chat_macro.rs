//! ToS-safe single-action chat macro dispatcher (`F5` -> `/hideout`, `F6` -> `/dnd`).
//!
//! Strict GGG ToS compliance:
//! - Executes strictly ONE server action per manual keypress.
//! - Rejects `\r`, `\n`, `\0`, and control characters so multi-line command chaining is impossible.
//! - Only fires when Path of Exile 2 is verified as the active foreground window.
//! - Always restores the user's original clipboard text on BOTH success and error paths via an
//!   RAII drop guard after an ~80ms settle delay.

use std::time::Duration;

use crate::clipboard::{read_clipboard_text, write_clipboard_text, ClipboardOwner};
use crate::error::{AppError, AppResult};
use crate::win32::{
    query_game_window_state, verify_foreground_game_binding, ForegroundGameBinding,
};

const MAX_CHAT_COMMAND_CHARS: usize = 200;

/// Returns the canonical PoE 2 Hideout slash command (1 server action).
pub fn build_hideout_command() -> &'static str {
    "/hideout"
}

/// Builds a sanitized single-line `/dnd` command (with optional custom message).
/// Rejects multi-line / control-character injection strictly.
pub fn build_dnd_command(custom_msg: &str) -> Result<String, String> {
    if custom_msg.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
        return Err("DND message must be a single line (no line breaks).".to_string());
    }
    let trimmed = custom_msg.trim();
    if trimmed.is_empty() {
        return Ok("/dnd".to_string());
    }
    let cmd = format!("/dnd {trimmed}");
    sanitize_single_chat_command(&cmd)
}

/// Validates and sanitizes a single slash command before sending to PoE 2 chat.
pub fn sanitize_single_chat_command(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| matches!(c, '\r' | '\n' | '\0') || c.is_control()) {
        return Err("Chat command cannot contain line breaks or control characters.".to_string());
    }
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') {
        return Err("Chat command must begin with '/'.".to_string());
    }
    if trimmed.chars().count() > MAX_CHAT_COMMAND_CHARS {
        return Err(format!(
            "Chat command exceeds {MAX_CHAT_COMMAND_CHARS} characters."
        ));
    }
    Ok(trimmed.to_string())
}

/// RAII guard guaranteeing the user's original clipboard contents are ALWAYS restored on both
/// success and early-error exits after a brief settle window so PoE 2 finishes reading `Ctrl+V`.
struct ClipboardRestoreGuard {
    owner: ClipboardOwner,
    original: Option<String>,
    modified: bool,
}

impl ClipboardRestoreGuard {
    fn snapshot(owner: ClipboardOwner) -> Self {
        let original = read_clipboard_text().ok();
        Self {
            owner,
            original,
            modified: false,
        }
    }

    fn mark_modified(&mut self) {
        self.modified = true;
    }
}

impl Drop for ClipboardRestoreGuard {
    fn drop(&mut self) {
        if !self.modified {
            return;
        }
        std::thread::sleep(Duration::from_millis(80));
        if let Some(ref prev) = self.original {
            let _ = write_clipboard_text(self.owner, prev);
        }
    }
}

/// Dispatches a single validated slash command to Path of Exile 2 via Win32 `SendInput`.
/// Must be called from a blocking worker thread (never on the UI or shortcut callback thread).
pub fn send_chat_command_to_poe2(window: &tauri::Window, raw_command: &str) -> AppResult<()> {
    let command = sanitize_single_chat_command(raw_command)
        .map_err(AppError::InvalidInput)?;
    let owner = ClipboardOwner::from_window(window)?;

    // Bind strictly to the active foreground PoE 2 `(hwnd, pid)` right before touching clipboard or input
    let Some(binding) = query_game_window_state().foreground_binding() else {
        return Ok(());
    };
    if !verify_foreground_game_binding(binding) {
        return Ok(());
    }

    let mut guard = ClipboardRestoreGuard::snapshot(owner);
    if !verify_foreground_game_binding(binding) {
        return Ok(());
    }
    write_clipboard_text(owner, &command)?;
    guard.mark_modified();

    send_enter_paste_enter_win32(binding)?;
    // `guard` drops here: sleeps ~80ms and unconditionally restores the user's clipboard
    Ok(())
}

#[cfg(windows)]
fn send_enter_paste_enter_win32(binding: ForegroundGameBinding) -> AppResult<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL,
        VK_RETURN, VK_RMENU, VK_RSHIFT, VK_SHIFT, VK_V,
    };

    fn make_key(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    // 1. Release any held modifier keys so Enter / Ctrl+V aren't corrupted
    let modifiers = [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_SHIFT,
        VK_LMENU,
        VK_RMENU,
        VK_MENU,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_CONTROL,
    ];
    let mut release_inputs = Vec::new();
    for vk in modifiers {
        let state = unsafe { GetAsyncKeyState(i32::from(vk.0)) };
        if (state as u16 & 0x8000) != 0 {
            release_inputs.push(make_key(vk, true));
        }
    }
    let enter = [make_key(VK_RETURN, false), make_key(VK_RETURN, true)];
    let paste = [
        make_key(VK_CONTROL, false),
        make_key(VK_V, false),
        make_key(VK_V, true),
        make_key(VK_CONTROL, true),
    ];
    dispatch_chat_batches(
        [&release_inputs, &enter, &paste, &enter],
        || verify_foreground_game_binding(binding),
        |inputs| unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) as usize },
    )
}

#[cfg(any(windows, test))]
fn dispatch_chat_batches<T>(
    batches: [&[T]; 4],
    mut game_focused: impl FnMut() -> bool,
    mut send: impl FnMut(&[T]) -> usize,
) -> AppResult<()> {
    for (inputs, delay_ms) in batches.into_iter().zip([0, 15, 20, 20]) {
        if inputs.is_empty() {
            continue;
        }
        if delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
        if !game_focused() {
            return Err(AppError::Hotkey("PoE 2 lost focus.".into()));
        }
        if send(inputs) != inputs.len() {
            return Err(AppError::Hotkey(
                "Windows refused keyboard input dispatch for chat shortcut.".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn send_enter_paste_enter_win32(_binding: ForegroundGameBinding) -> AppResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_loss_before_any_chat_batch_stops_all_remaining_input() {
        for allowed in 0..4 {
            let mut checks = 0;
            let mut sent = Vec::new();
            let result = dispatch_chat_batches(
                [&[0], &[1], &[2], &[3]],
                || {
                    checks += 1;
                    checks <= allowed
                },
                |keys| {
                    sent.extend_from_slice(keys);
                    keys.len()
                },
            );
            assert!(result.is_err());
            assert_eq!(sent, (0..allowed).collect::<Vec<_>>());
        }
    }

    #[test]
    fn hideout_and_dnd_command_sanitization_blocks_multiline_injection() {
        assert_eq!(build_hideout_command(), "/hideout");
        assert_eq!(build_dnd_command("").unwrap(), "/dnd");
        assert_eq!(build_dnd_command("   ").unwrap(), "/dnd");
        assert_eq!(
            build_dnd_command("In map, 1 min").unwrap(),
            "/dnd In map, 1 min"
        );

        // Reject CR / LF / NUL multi-line chaining
        assert!(build_dnd_command("ok\n/hideout").is_err());
        assert!(build_dnd_command("ok\r/kick player").is_err());
        assert!(build_dnd_command("ok\0bad").is_err());
        assert!(sanitize_single_chat_command("not_a_slash_cmd").is_err());
        assert!(sanitize_single_chat_command(&format!("/dnd {}", "a".repeat(220))).is_err());
    }
}
