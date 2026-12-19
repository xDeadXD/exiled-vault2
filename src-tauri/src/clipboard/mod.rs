pub mod parser;
pub use parser::{
    extract_numbers, infer_trade_category, item_class_from_trade_category, parse_full_poe2_item,
    pick_more_specific_trade_category, relax_filter_max, relax_filter_min, ItemBaseResolver,
    ParsedItemMod, ParsedPoe2Item, ResolvedBaseInfo,
};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Shared rich PoE 2 item metadata stored inside `item_json` for Merchant History
/// and Stash Tracker items so the frontend renders authentic PoE hover tooltips.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RichItemMetadata {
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

/// Reads plain UTF-16 text from the Windows clipboard using Win32 APIs (zero extra crates).
#[cfg(windows)]
pub fn read_clipboard_text() -> AppResult<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return Err(AppError::InvalidInput(
                "Clipboard does not contain text. Hover an item in PoE 2 and press Ctrl+C first."
                    .to_string(),
            ));
        }

        OpenClipboard(None).map_err(|e| {
            AppError::Io(std::io::Error::other(format!(
                "Failed to open Windows clipboard: {e}"
            )))
        })?;

        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).map_err(|e| {
                AppError::Io(std::io::Error::other(format!(
                    "Failed to read clipboard text: {e}"
                )))
            })?;
            let hglobal = HGLOBAL(handle.0 as *mut _);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return Err(AppError::InvalidInput(
                    "Clipboard text buffer is empty.".to_string(),
                ));
            }
            let mut len = 0usize;
            // Bounded scan (64K UTF-16 code units max for safety)
            while len < 65_536 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hglobal);
            Ok(text)
        })();

        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn read_clipboard_text() -> AppResult<String> {
    Err(AppError::InvalidInput(
        "Native clipboard capture is only supported on Windows.".to_string(),
    ))
}

/// Writes UTF-16 text directly to the Windows clipboard (used for ToS-safe 1-click Copy Whisper).
#[cfg(windows)]
pub fn write_clipboard_text(text: &str) -> AppResult<()> {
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
        OpenClipboard(None).map_err(|e| {
            AppError::Io(std::io::Error::other(format!(
                "Failed to open Windows clipboard for writing: {e}"
            )))
        })?;

        let result = (|| -> AppResult<()> {
            EmptyClipboard().map_err(|e| {
                AppError::Io(std::io::Error::other(format!(
                    "Failed to clear Windows clipboard: {e}"
                )))
            })?;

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
pub fn write_clipboard_text(_text: &str) -> AppResult<()> {
    Err(AppError::InvalidInput(
        "Native clipboard writing is only supported on Windows.".to_string(),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameCopyOutcome {
    Copied(String),
    NoItemUnderCursor,
}

/// Strictly ToS-compliant client-side item copy helper fired at most ONCE per manual `Ctrl+D`
/// keypress when Path of Exile 2 is the active foreground window:
/// - Releases `D` cleanly so the game never receives `Ctrl+Alt+D+C`.
/// - Checks physical `Ctrl` and `Alt` state via `GetAsyncKeyState` so we never leave modifier keys stuck.
/// - Sends a single local `Ctrl+Alt+C` chord (0 server actions) and polls `GetClipboardSequenceNumber()`
///   for up to 200 ms.
/// - Returns `NoItemUnderCursor` if the clipboard sequence number does not advance.
#[cfg(windows)]
pub fn trigger_single_game_copy_and_read() -> AppResult<GameCopyOutcome> {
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

    // Synchronous live foreground verification right before SendInput so a <250ms Alt-Tab
    // into CS2, Chrome, or another desktop app can NEVER receive synthetic Ctrl+Alt+C.
    let live_gw = crate::win32::query_game_window_state();
    if !(live_gw.detected && live_gw.focused && !live_gw.minimized) {
        return Ok(GameCopyOutcome::NoItemUnderCursor);
    }

    unsafe {
        let seq_before = GetClipboardSequenceNumber();

        let is_down = |vk: VIRTUAL_KEY| -> bool { (GetAsyncKeyState(i32::from(vk.0)) as u16 & 0x8000) != 0 };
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

        if !crate::win32::query_game_window_state().in_foreground() {
            return Ok(GameCopyOutcome::NoItemUnderCursor);
        }
        let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        if sent as usize != inputs.len() {
            return Ok(GameCopyOutcome::NoItemUnderCursor);
        }

        // Poll clipboard sequence number up to ~200 ms (14 × 15 ms)
        let mut updated = false;
        for _ in 0..14 {
            thread::sleep(Duration::from_millis(15));
            if GetClipboardSequenceNumber() != seq_before {
                updated = true;
                break;
            }
        }

        if !updated {
            return Ok(GameCopyOutcome::NoItemUnderCursor);
        }

        // Brief retry loop in case PoE 2 holds the clipboard lock for a couple milliseconds
        for attempt in 0..4 {
            match read_clipboard_text() {
                Ok(text) if !text.trim().is_empty() => return Ok(GameCopyOutcome::Copied(text)),
                Ok(_) if attempt < 3 => thread::sleep(Duration::from_millis(10)),
                Err(_) if attempt < 3 => thread::sleep(Duration::from_millis(10)),
                Ok(_) => return Ok(GameCopyOutcome::NoItemUnderCursor),
                Err(e) => return Err(e),
            }
        }

        Ok(GameCopyOutcome::NoItemUnderCursor)
    }
}

#[cfg(not(windows))]
pub fn trigger_single_game_copy_and_read() -> AppResult<GameCopyOutcome> {
    Ok(GameCopyOutcome::NoItemUnderCursor)
}

/// PoE 2 clipboard item metadata parser used by Slice 2B Purchase Capture & Clipboard Stash Scan,
/// now delegating cleanly to the full Slice 3 parser (`parser::parse_full_poe2_item`).
pub fn parse_poe2_clipboard_item(raw: &str) -> AppResult<RichItemMetadata> {
    parse_full_poe2_item(raw, None).map(|parsed| parsed.rich_meta)
}

pub fn normalize_rarity(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "currency" | "stackable currency" => "Currency".to_string(),
        "unique" => "Unique".to_string(),
        "rare" => "Rare".to_string(),
        "magic" => "Magic".to_string(),
        "gem" | "skill gem" | "support gem" => "Gem".to_string(),
        _ => "Normal".to_string(),
    }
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
        || cls.contains("focus")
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
    if lower_name.contains("rune") && (cls.contains("socketable") || cls.contains("currency") || cls.is_empty()) {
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
}
