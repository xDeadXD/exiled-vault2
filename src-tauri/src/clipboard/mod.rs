pub mod locales;
pub mod parser;
pub mod tooltip;
pub use locales::{
    all_locale_profiles, canonical_rarity_for_locale, detect_clipboard_locale, get_locale_profile,
    global_trade2_search_origin_for_locale, is_approved_trade2_host,
    normalize_game_language_setting, trade2_static_origin_for_locale, unsupported_search_message,
    ClientLocale, GameLanguageSetting, LocaleDetectionResult, TradeMarket,
};
pub use parser::{
    extract_numbers, infer_trade_category, is_tablet_usage_mod, item_class_from_trade_category,
    parse_full_poe2_item, parse_full_poe2_item_with_locale, pick_more_specific_trade_category,
    relax_filter_max, relax_filter_min, ItemBaseResolver, ParsedItemMod, ParsedPoe2Item,
    ResolvedBaseInfo, StatAlternativeMatch, StatMatchProvenance, StatOptionEntry,
    StatValueCapability, WaystoneStats,
};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Shared rich PoE 2 item metadata stored inside `item_json` for Merchant History
/// and Stash Tracker items so the frontend renders authentic PoE hover tooltips.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RichItemMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip_state: Option<tooltip::TooltipState>,
    pub item_class: String,
    pub rarity: String,
    pub name: String,
    pub base_type: String,
    pub category: String,
    pub stack_size: i64,
    pub max_stack_size: Option<i64>,
    pub item_level: Option<i32>,
    pub quality: Option<i32>,
    pub corrupted: bool,
    #[serde(default)]
    pub properties: Vec<String>,
    #[serde(default)]
    pub requirements: Vec<String>,
    #[serde(default)]
    pub enchant_mods: Vec<String>,
    #[serde(default)]
    pub rune_mods: Vec<String>,
    #[serde(default)]
    pub implicit_mods: Vec<String>,
    #[serde(default)]
    pub fractured_mods: Vec<String>,
    #[serde(default)]
    pub explicit_mods: Vec<String>,
    #[serde(default)]
    pub crafted_mods: Vec<String>,
    #[serde(default)]
    pub desecrated_mods: Vec<String>,
    #[serde(default)]
    pub flavour_text: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Maximum bounded UTF-16 code units accepted from a Windows `CF_UNICODETEXT` clipboard block.
pub const MAX_CLIPBOARD_UTF16_UNITS: usize = 65_536;

/// Distinguishes transient `OpenClipboard` contention (the ONLY error eligible for brief retry)
/// from all post-open or format/bounds errors (which must fail immediately after one read).
#[derive(Debug)]
pub enum ClipboardAttemptError {
    OpenClipboardFailed(String),
    Fatal(AppError),
}

impl ClipboardAttemptError {
    pub fn into_app_error(self) -> AppError {
        match self {
            Self::OpenClipboardFailed(msg) => AppError::Io(std::io::Error::other(msg)),
            Self::Fatal(err) => err,
        }
    }
}

/// Decode a little-endian `CF_UNICODETEXT` block using the same bounds as the native reader.
pub fn decode_cf_unicodetext_bytes(raw_bytes: &[u8]) -> AppResult<String> {
    let (pairs, _) = raw_bytes.as_chunks::<2>();
    decode_cf_unicodetext_units(raw_bytes.len(), |i| u16::from_le_bytes(pairs[i]))
}

/// GlobalSize includes allocation padding. Only read complete units through the first NUL.
fn decode_cf_unicodetext_units(
    byte_len: usize,
    mut read_unit: impl FnMut(usize) -> u16,
) -> AppResult<String> {
    let limit = (byte_len / 2).min(MAX_CLIPBOARD_UTF16_UNITS);
    if limit == 0 {
        return Err(AppError::InvalidInput(
            "Clipboard text buffer is empty.".to_string(),
        ));
    }
    let mut units = Vec::with_capacity(limit.min(1024));
    for i in 0..limit {
        let unit = read_unit(i);
        if unit == 0 {
            return Ok(String::from_utf16_lossy(&units));
        }
        units.push(unit);
    }
    Err(AppError::InvalidInput(
        "Clipboard text buffer is missing a NUL terminator within the scan limit.".to_string(),
    ))
}

/// Performs a single bounded Windows `CF_UNICODETEXT` read, distinguishing `OpenClipboard`
/// contention from post-open/bounds errors and releasing `GlobalUnlock` + `CloseClipboard` via
/// RAII guards on every exit path.
#[cfg(windows)]
pub fn read_clipboard_text_attempt() -> Result<String, ClipboardAttemptError> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    struct ClipboardCloseGuard;
    impl Drop for ClipboardCloseGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    struct GlobalUnlockGuard(HGLOBAL);
    impl Drop for GlobalUnlockGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = GlobalUnlock(self.0);
            }
        }
    }

    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return Err(ClipboardAttemptError::Fatal(AppError::InvalidInput(
                "Clipboard does not contain text. Hover an item in PoE 2 and press Ctrl+C first."
                    .to_string(),
            )));
        }

        OpenClipboard(None).map_err(|e| {
            ClipboardAttemptError::OpenClipboardFailed(format!(
                "Failed to open Windows clipboard: {e}"
            ))
        })?;
        let _close_guard = ClipboardCloseGuard;

        let handle = GetClipboardData(CF_UNICODETEXT).map_err(|e| {
            ClipboardAttemptError::Fatal(AppError::Io(std::io::Error::other(format!(
                "Failed to read clipboard text: {e}"
            ))))
        })?;
        let hglobal = HGLOBAL(handle.0 as *mut _);
        let byte_len = GlobalSize(hglobal);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return Err(ClipboardAttemptError::Fatal(AppError::InvalidInput(
                "Clipboard text buffer is empty.".to_string(),
            )));
        }
        let _unlock_guard = GlobalUnlockGuard(hglobal);

        // The guard keeps the allocation locked. Each index is below GlobalSize / 2,
        // and the decoder never touches padding beyond the terminator.
        decode_cf_unicodetext_units(byte_len, |i| u16::from_le(ptr.add(i).read_unaligned()))
            .map_err(ClipboardAttemptError::Fatal)
    }
}

#[cfg(not(windows))]
pub fn read_clipboard_text_attempt() -> Result<String, ClipboardAttemptError> {
    Err(ClipboardAttemptError::Fatal(AppError::InvalidInput(
        "Native clipboard capture is only supported on Windows.".to_string(),
    )))
}

/// Reads plain UTF-16 text from the Windows clipboard using Win32 APIs (zero extra crates).
pub fn read_clipboard_text() -> AppResult<String> {
    read_clipboard_text_attempt().map_err(ClipboardAttemptError::into_app_error)
}

/// Reads the Windows clipboard once, retrying ONLY transient `OpenClipboard` lock contention
/// while `is_still_allowed()` remains true. Once `OpenClipboard` succeeds, reads strictly once.
pub fn read_clipboard_text_with_open_retry(
    mut is_still_allowed: impl FnMut() -> bool,
) -> AppResult<Option<String>> {
    for attempt in 0..4 {
        if !is_still_allowed() {
            return Ok(None);
        }
        match read_clipboard_text_attempt() {
            Ok(text) => {
                let trimmed_nonempty = !text.trim().is_empty();
                return Ok(if trimmed_nonempty { Some(text) } else { None });
            }
            Err(ClipboardAttemptError::OpenClipboardFailed(_)) if attempt < 3 => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => return Err(err.into_app_error()),
        }
    }
    Ok(None)
}

/// Resolve the Tauri window before any time-sensitive foreground checks. The game window
/// is only an input target and must never become the owner of our clipboard writes.
#[derive(Clone, Copy)]
pub struct ClipboardOwner {
    #[cfg(windows)]
    hwnd: windows::Win32::Foundation::HWND,
}

impl ClipboardOwner {
    pub fn from_window(window: &tauri::Window) -> AppResult<Self> {
        #[cfg(windows)]
        let hwnd = window.hwnd().map_err(|e| AppError::Window(e.to_string()))?;
        #[cfg(not(windows))]
        let _ = window;
        Ok(Self {
            #[cfg(windows)]
            hwnd: windows::Win32::Foundation::HWND(hwnd.0),
        })
    }

    #[cfg(windows)]
    fn checked_hwnd(self) -> AppResult<windows::Win32::Foundation::HWND> {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

        // A closed or invalid window returns zero. Recheck ownership on restoration too.
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(self.hwnd, Some(&mut pid)) };
        if thread == 0 || pid != std::process::id() {
            return Err(AppError::Window("ExileVault window is unavailable.".into()));
        }
        Ok(self.hwnd)
    }
}

/// Writes UTF-16 text directly to the Windows clipboard using an application-owned window.
#[cfg(windows)]
pub fn write_clipboard_text(owner: ClipboardOwner, text: &str) -> AppResult<()> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_UNICODETEXT: u32 = 13;

    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let byte_len = utf16.len() * std::mem::size_of::<u16>();

    unsafe {
        OpenClipboard(owner.checked_hwnd()?).map_err(|e| {
            AppError::Io(std::io::Error::other(format!(
                "Failed to open Windows clipboard for writing: {e}"
            )))
        })?;

        let result = (|| -> AppResult<()> {
            let hglobal: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, byte_len).map_err(|e| {
                AppError::Io(std::io::Error::other(format!(
                    "GlobalAlloc for clipboard failed: {e}"
                )))
            })?;

            let ptr = GlobalLock(hglobal) as *mut u16;
            if ptr.is_null() {
                let _ = GlobalFree(hglobal);
                return Err(AppError::Io(std::io::Error::other(
                    "GlobalLock returned null pointer for clipboard.",
                )));
            }
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
            let _ = GlobalUnlock(hglobal);

            // Keep the existing clipboard intact if allocation or locking failed.
            if let Err(e) = EmptyClipboard() {
                let _ = GlobalFree(hglobal);
                return Err(AppError::Io(std::io::Error::other(format!(
                    "Failed to clear Windows clipboard: {e}"
                ))));
            }
            if let Err(e) = SetClipboardData(CF_UNICODETEXT, HANDLE(hglobal.0)) {
                let _ = GlobalFree(hglobal);
                return Err(AppError::Io(std::io::Error::other(format!(
                    "SetClipboardData failed: {e}"
                ))));
            }
            Ok(())
        })();

        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn write_clipboard_text(_owner: ClipboardOwner, _text: &str) -> AppResult<()> {
    Err(AppError::InvalidInput(
        "Native clipboard writing is only supported on Windows.".to_string(),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameCopyOutcome {
    Copied(String),
    NoItemUnderCursor,
}

/// Pure, deterministic clipboard copy-and-read state machine used by
/// `trigger_single_game_copy_and_read_bound` and regression tests.
/// Guarantees:
/// - Verifies live bound game foreground before sending input, during the 14×15ms wait, after
///   sequence advance, and before every `OpenClipboard` lock retry.
/// - Dispatches at most ONE copy chord per manual keypress.
/// - Retries ONLY failed `OpenClipboard` acquisition (`ClipboardAttemptError::OpenClipboardFailed`).
///   Once clipboard acquisition succeeds, reads strictly ONCE (no retry on empty/malformed/fatal).
pub fn run_single_game_copy_flow(
    mut is_game_foreground: impl FnMut() -> bool,
    mut get_seq: impl FnMut() -> u32,
    mut send_copy: impl FnMut() -> bool,
    mut sleep_ms: impl FnMut(u64),
    mut read_clipboard: impl FnMut() -> Result<String, ClipboardAttemptError>,
) -> AppResult<GameCopyOutcome> {
    if !is_game_foreground() {
        return Ok(GameCopyOutcome::NoItemUnderCursor);
    }

    let seq_before = get_seq();

    if !is_game_foreground() {
        return Ok(GameCopyOutcome::NoItemUnderCursor);
    }
    if !send_copy() {
        return Ok(GameCopyOutcome::NoItemUnderCursor);
    }

    // Poll clipboard sequence number up to ~200 ms (14 × 15 ms)
    let mut updated = false;
    for _ in 0..14 {
        sleep_ms(15);
        if !is_game_foreground() {
            return Ok(GameCopyOutcome::NoItemUnderCursor);
        }
        if get_seq() != seq_before {
            updated = true;
            break;
        }
    }

    if !updated || !is_game_foreground() {
        return Ok(GameCopyOutcome::NoItemUnderCursor);
    }

    // Brief retry loop ONLY when `OpenClipboard` fails due to momentary contention.
    // Once clipboard opens (Ok or Fatal), stops immediately without a second read.
    for attempt in 0..4 {
        if !is_game_foreground() {
            return Ok(GameCopyOutcome::NoItemUnderCursor);
        }
        match read_clipboard() {
            Ok(text) if !text.trim().is_empty() => return Ok(GameCopyOutcome::Copied(text)),
            Ok(_) => return Ok(GameCopyOutcome::NoItemUnderCursor),
            Err(ClipboardAttemptError::OpenClipboardFailed(_)) if attempt < 3 => {
                sleep_ms(10);
            }
            Err(err) => return Err(err.into_app_error()),
        }
    }

    Ok(GameCopyOutcome::NoItemUnderCursor)
}

/// Strictly ToS-compliant client-side item copy helper bound to a validated `(hwnd, pid)` game
/// instance, fired at most ONCE per manual `Ctrl+D` keypress:
/// - Releases `D` cleanly so the game never receives `Ctrl+Alt+D+C`.
/// - Checks physical `Ctrl` and `Alt` state via `GetAsyncKeyState` so we never leave modifier keys stuck.
/// - Sends a single local `Ctrl+Alt+C` chord (0 server actions) and polls `GetClipboardSequenceNumber()`
///   for up to 200 ms.
/// - Fails closed immediately if focus leaves the exact bound PoE 2 instance at any step.
#[cfg(windows)]
pub fn trigger_single_game_copy_and_read_bound(
    binding: crate::win32::ForegroundGameBinding,
) -> AppResult<GameCopyOutcome> {
    use std::thread;
    use std::time::Duration;
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_C, VK_D, VK_LCONTROL, VK_LMENU, VK_RCONTROL, VK_RMENU,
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
                        KEYBD_EVENT_FLAGS(0)
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    run_single_game_copy_flow(
        || crate::win32::verify_foreground_game_binding(binding),
        || unsafe { GetClipboardSequenceNumber() },
        || unsafe {
            let is_down = |vk: VIRTUAL_KEY| -> bool {
                (GetAsyncKeyState(i32::from(vk.0)) as u16 & 0x8000) != 0
            };
            let d_down = is_down(VK_D);
            let ctrl_held = is_down(VK_LCONTROL) || is_down(VK_RCONTROL);
            let alt_held = is_down(VK_LMENU) || is_down(VK_RMENU);

            let mut inputs: Vec<INPUT> = Vec::with_capacity(6);
            if d_down {
                inputs.push(make_key(VK_D, true));
            }
            if !ctrl_held {
                inputs.push(make_key(VK_LCONTROL, false));
            }
            if !alt_held {
                inputs.push(make_key(VK_LMENU, false));
            }
            inputs.push(make_key(VK_C, false));
            inputs.push(make_key(VK_C, true));
            if !alt_held {
                inputs.push(make_key(VK_LMENU, true));
            }
            if !ctrl_held {
                inputs.push(make_key(VK_LCONTROL, true));
            }

            if !crate::win32::verify_foreground_game_binding(binding) {
                return false;
            }
            let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            sent as usize == inputs.len()
        },
        |ms| thread::sleep(Duration::from_millis(ms)),
        read_clipboard_text_attempt,
    )
}

#[cfg(not(windows))]
pub fn trigger_single_game_copy_and_read_bound(
    _binding: crate::win32::ForegroundGameBinding,
) -> AppResult<GameCopyOutcome> {
    Ok(GameCopyOutcome::NoItemUnderCursor)
}

pub fn trigger_single_game_copy_and_read() -> AppResult<GameCopyOutcome> {
    let Some(binding) = crate::win32::query_game_window_state().foreground_binding() else {
        return Ok(GameCopyOutcome::NoItemUnderCursor);
    };
    trigger_single_game_copy_and_read_bound(binding)
}

/// PoE 2 clipboard item metadata parser used by Slice 2B Purchase Capture & Clipboard Stash Scan,
/// now delegating cleanly to the full Slice 3 parser (`parser::parse_full_poe2_item`).
pub fn parse_poe2_clipboard_item(raw: &str) -> AppResult<RichItemMetadata> {
    parse_full_poe2_item(raw, None).map(|parsed| parsed.rich_meta)
}

/// Strict rarity normalizer that returns `None` for unrecognized rarity labels (e.g. `"Banana"`).
pub fn try_normalize_rarity(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "currency" | "stackable currency" => return Some("Currency"),
        "unique" => return Some("Unique"),
        "rare" => return Some("Rare"),
        "magic" => return Some("Magic"),
        "gem" | "skill gem" | "support gem" => return Some("Gem"),
        "normal" => return Some("Normal"),
        _ => {}
    }
    for &loc in &ClientLocale::ALL {
        if let Some(canon) = canonical_rarity_for_locale(loc, trimmed) {
            return Some(canon);
        }
    }
    None
}

pub fn normalize_rarity(raw: &str) -> String {
    try_normalize_rarity(raw).unwrap_or("Normal").to_string()
}

pub fn infer_item_category(item_class: &str, rarity: &str, name: &str, base_type: &str) -> String {
    let cls = item_class.to_ascii_lowercase();
    let lower_name = format!("{} {}", name, base_type).to_ascii_lowercase();

    if rarity.eq_ignore_ascii_case("Unique") {
        return "Uniques".to_string();
    }
    // Check explicit equipment Item Class BEFORE league-mechanic keyword heuristics
    // (e.g. a "Breach Ring" with Item Class: Rings belongs in Accessories, not Breach currency)
    if cls.contains("ring") || cls.contains("amulet") || cls.contains("belt") {
        return "Accessories".to_string();
    }
    if cls.contains("jewel") {
        return "Jewels".to_string();
    }
    if cls.contains("flask") || cls.contains("charm") {
        return "Flasks".to_string();
    }
    if cls.contains("bow")
        || cls.contains("staff")
        || cls.contains("staves")
        || cls.contains("wand")
        || cls.contains("sword")
        || cls.contains("axe")
        || cls.contains("mace")
        || cls.contains("crossbow")
        || cls.contains("quarterstaff")
        || cls.contains("sceptre")
        || cls.contains("spear")
        || cls.contains("dagger")
        || cls.contains("claw")
        || cls.contains("flail")
        || cls.contains("talisman")
        || (cls.contains("trap") && !cls.contains("gem"))
        || cls.contains("focus")
        || cls.contains("foci")
        || cls.contains("quiver")
    {
        return "Weapons".to_string();
    }
    if cls.contains("armour")
        || cls.contains("helmet")
        || cls.contains("glove")
        || cls.contains("boot")
        || cls.contains("shield")
        || cls.contains("buckler")
    {
        return "Armour".to_string();
    }
    if cls.contains("waystone") || lower_name.contains("waystone") || lower_name.contains("tablet") {
        return "Waystones".to_string();
    }
    if cls.contains("gem") || rarity.eq_ignore_ascii_case("Gem") || lower_name.contains("uncut ") {
        return "Gems".to_string();
    }
    if lower_name.contains("essence") {
        return "Essences".to_string();
    }
    if lower_name.contains("soul core") {
        return "Soul Cores".to_string();
    }
    if lower_name.contains("idol") && (cls.contains("socketable") || cls.contains("currency") || cls.contains("idol") || cls.is_empty()) {
        return "Idols".to_string();
    }
    if lower_name.contains("rune")
        && !lower_name.contains("runemastered")
        && !lower_name.contains("runeforged")
        && (cls.contains("socketable") || cls.contains("currency") || cls.contains("rune") || cls.is_empty())
    {
        return "Runes".to_string();
    }
    if lower_name.contains("omen of") {
        return "Ritual".to_string();
    }
    if lower_name.contains("distilled ") || lower_name.contains("simulacrum") || lower_name.contains("delirium") {
        return "Delirium".to_string();
    }
    if lower_name.contains("breach") || lower_name.contains("catalyst") {
        return "Breach".to_string();
    }
    if lower_name.contains("splinter") || lower_name.contains("fragment") || lower_name.contains("reliquary key") || lower_name.contains("crisis fragment") {
        return "Fragments".to_string();
    }
    if lower_name.contains("verisium")
        || lower_name.contains("alloy")
        || lower_name.contains("starlit ore")
        || lower_name.contains("crest of the ")
    {
        return "Verisium & Alloys".to_string();
    }
    if lower_name.contains("bloodvial")
        || lower_name.contains("bloodstone")
        || lower_name.contains("forgemark")
        || lower_name.contains("crimson iron")
        || lower_name.contains("sanguine iron")
        || lower_name.contains("sovereign iron")
        || lower_name.contains("crimson copper")
        || lower_name.contains("crimson silver")
        || lower_name.contains("crimson leather")
        || lower_name.contains("scarlet hide")
        || lower_name.contains("incurable hide")
        || lower_name.contains("undying hide")
        || lower_name.contains("vermilion gold")
        || lower_name.contains("auric gold")
        || lower_name.contains("eternal gold")
    {
        return "Forgemarks".to_string();
    }
    if lower_name.contains("logbook")
        || lower_name.contains("artifact")
        || lower_name.contains("coinage")
        || lower_name.contains("blazing flux")
        || lower_name.contains("chilling flux")
        || lower_name.contains("crackling flux")
        || lower_name.contains("void flux")
        || lower_name.contains("perfect flux")
        || lower_name.contains("thaumaturgic flux")
    {
        return "Expedition".to_string();
    }
    if cls.contains("currency") || rarity.eq_ignore_ascii_case("Currency") {
        return "Currency".to_string();
    }

    "Other".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_currency_stack_and_rare_mod_tags() {
        let currency_raw = "\
Item Class: Stackable Currency
Rarity: Currency
Divine Orb
--------
Stack Size: 14/20
--------
Randomises the numeric values of the random modifiers on an item
Right click this item then left click a magic, rare or unique item to apply it.";

        let curr = parse_poe2_clipboard_item(currency_raw).expect("parse divine orb");
        assert_eq!(curr.name, "Divine Orb");
        assert_eq!(curr.rarity, "Currency");
        assert_eq!(curr.stack_size, 14);
        assert_eq!(curr.max_stack_size, Some(20));
        assert_eq!(curr.category, "Currency");

        let rare_raw = "\
Item Class: Rings
Rarity: Rare
Bramble Band
Breach Ring
--------
Requirements:
Level: 64
--------
Item Level: 82
--------
Maximum Quality is 50% (implicit)
--------
+42 to all Attributes (fractured)
+89 to maximum Life
+38% to Fire Resistance (crafted)
Gain 14% of Damage as Extra Chaos Damage (desecrated)
--------
Corrupted";

        let ring = parse_poe2_clipboard_item(rare_raw).expect("parse rare ring");
        assert_eq!(ring.name, "Bramble Band");
        assert_eq!(ring.base_type, "Breach Ring");
        assert_eq!(ring.rarity, "Rare");
        assert_eq!(ring.category, "Accessories");
        assert_eq!(ring.item_level, Some(82));
        assert!(ring.corrupted);
        assert_eq!(ring.implicit_mods, vec!["Maximum Quality is 50%"]);
        assert_eq!(ring.fractured_mods, vec!["+42 to all Attributes"]);
        assert_eq!(ring.explicit_mods, vec!["+89 to maximum Life"]);
        assert_eq!(ring.crafted_mods, vec!["+38% to Fire Resistance"]);
        assert_eq!(
            ring.desecrated_mods,
            vec!["Gain 14% of Damage as Extra Chaos Damage"]
        );
        assert_eq!(ring.requirements, vec!["Level: 64"]);
    }

    #[test]
    fn decode_cf_unicodetext_rejects_empty_partial_and_unterminated_buffers() {
        assert!(decode_cf_unicodetext_bytes(&[]).is_err());
        assert!(decode_cf_unicodetext_bytes(&[0]).is_err());
        assert!(decode_cf_unicodetext_bytes(&[b'A', 0, b'B']).is_err());
        // An unpaired zero byte cannot complete an aligned NUL code unit.
        assert!(decode_cf_unicodetext_bytes(&[b'A', 0, 0]).is_err());
        assert!(decode_cf_unicodetext_bytes(&[b'H', 0, b'i', 0]).is_err());
    }

    #[test]
    fn decode_cf_unicodetext_requires_nul_inside_the_scan_limit() {
        let mut bytes = [b'A', 0].repeat(MAX_CLIPBOARD_UTF16_UNITS);
        assert!(decode_cf_unicodetext_bytes(&bytes).is_err());
        bytes.extend_from_slice(&[0, 0]);
        assert!(decode_cf_unicodetext_bytes(&bytes).is_err());
        bytes[(MAX_CLIPBOARD_UTF16_UNITS - 1) * 2] = 0;
        assert_eq!(
            decode_cf_unicodetext_bytes(&bytes).unwrap(),
            "A".repeat(MAX_CLIPBOARD_UTF16_UNITS - 1)
        );
    }

    #[test]
    fn decode_cf_unicodetext_never_reads_past_the_first_nul() {
        let text = decode_cf_unicodetext_units(usize::MAX, |i| [65, 0][i]).unwrap();
        assert_eq!(text, "A");
    }

    #[test]
    fn decode_cf_unicodetext_ignores_odd_and_oversized_padding_after_first_nul() {
        assert_eq!(decode_cf_unicodetext_bytes(&[0, 0, 42]).unwrap(), "");
        let mut padded: Vec<u8> = "Rarity: Unique\0IGNORED"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_cf_unicodetext_bytes(&padded).unwrap(), "Rarity: Unique");
        padded.push(0xff);
        assert_eq!(decode_cf_unicodetext_bytes(&padded).unwrap(), "Rarity: Unique");
        padded.resize((MAX_CLIPBOARD_UTF16_UNITS + 1) * 2, 0xff);
        assert_eq!(decode_cf_unicodetext_bytes(&padded).unwrap(), "Rarity: Unique");
        padded.push(0xff);
        assert_eq!(decode_cf_unicodetext_bytes(&padded).unwrap(), "Rarity: Unique");

        let utf16: Vec<u8> = "Wegstein (Stufe 15) · ウェイストーン\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            decode_cf_unicodetext_bytes(&utf16).unwrap(),
            "Wegstein (Stufe 15) · ウェイストーン"
        );
    }

    #[cfg(windows)]
    #[test]
    fn clipboard_owner_requires_a_live_window_in_this_process() {
        use windows::core::w;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetDesktopWindow, HWND_MESSAGE,
        };

        // A message-only window gives us a real HWND without opening the user's clipboard.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Clipboard owner test"),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let owner = ClipboardOwner { hwnd };
        let checked = owner.checked_hwnd();
        unsafe { DestroyWindow(hwnd).unwrap() };
        assert_eq!(checked.unwrap(), hwnd);
        assert!(owner.checked_hwnd().is_err());
        assert!(ClipboardOwner { hwnd: HWND::default() }.checked_hwnd().is_err());
        let desktop = ClipboardOwner { hwnd: unsafe { GetDesktopWindow() } };
        assert!(desktop.checked_hwnd().is_err());
    }

    #[test]
    fn single_game_copy_flow_retries_only_open_clipboard_and_fails_closed_on_focus_loss() {
        use std::cell::Cell;

        // 1. Retries OpenClipboardFailed and succeeds on attempt 3 with exactly 1 copy send
        let mut sends = 0usize;
        let mut reads = 0usize;
        let seq = Cell::new(10u32);
        let out = run_single_game_copy_flow(
            || true,
            || seq.get(),
            || {
                sends += 1;
                seq.set(seq.get() + 1);
                true
            },
            |_| {},
            || {
                reads += 1;
                if reads < 3 {
                    Err(ClipboardAttemptError::OpenClipboardFailed("busy".into()))
                } else {
                    Ok("Rarity: Unique\nHeadhunter".into())
                }
            },
        )
        .unwrap();
        assert_eq!(sends, 1);
        assert_eq!(reads, 3);
        assert_eq!(
            out,
            GameCopyOutcome::Copied("Rarity: Unique\nHeadhunter".into())
        );

        // 2. Fatal post-open / malformed error MUST NOT retry (strictly 1 read attempt)
        let mut fatal_reads = 0usize;
        let seq2 = Cell::new(1u32);
        let err = run_single_game_copy_flow(
            || true,
            || seq2.get(),
            || {
                seq2.set(seq2.get() + 1);
                true
            },
            |_| {},
            || {
                fatal_reads += 1;
                Err(ClipboardAttemptError::Fatal(AppError::InvalidInput(
                    "unterminated".into(),
                )))
            },
        );
        assert!(err.is_err());
        assert_eq!(fatal_reads, 1);

        // 3. Empty clipboard Ok("") stops immediately with 1 read (never retries)
        let mut empty_reads = 0usize;
        let seq3 = Cell::new(5u32);
        let empty = run_single_game_copy_flow(
            || true,
            || seq3.get(),
            || {
                seq3.set(seq3.get() + 1);
                true
            },
            |_| {},
            || {
                empty_reads += 1;
                Ok("   ".into())
            },
        )
        .unwrap();
        assert_eq!(empty_reads, 1);
        assert_eq!(empty, GameCopyOutcome::NoItemUnderCursor);

        // 4. Focus loss before read aborts with 0 clipboard reads
        let mut fg_checks = 0usize;
        let mut aborted_reads = 0usize;
        let seq4 = Cell::new(9u32);
        let aborted = run_single_game_copy_flow(
            || {
                fg_checks += 1;
                fg_checks <= 3
            },
            || seq4.get(),
            || {
                seq4.set(seq4.get() + 1);
                true
            },
            |_| {},
            || {
                aborted_reads += 1;
                Ok("should not read".into())
            },
        )
        .unwrap();
        assert_eq!(aborted_reads, 0);
        assert_eq!(aborted, GameCopyOutcome::NoItemUnderCursor);
    }
}
