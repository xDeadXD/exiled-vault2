//! Multi-language PoE 2 Trade Whisper envelope & body parser.
//!
//! Design invariants:
//! - Direction (`Incoming` / `Outgoing`) is determined EXCLUSIVELY from the localized client
//!   envelope (`@From`, `@To`, `@Von`, `@An`, `@De`, `@À`, `@Para`, `@От кого`, `@Кому`,
//!   `@差出人`, `@宛先`, `@จาก`, `@ถึง`, `@수신`, `@발신`, `@來自`, `@向`). Directionless `@` lines
//!   strictly fail closed.
//! - Envelope language and body language are completely independent (e.g., a German, Korean, or
//!   Japanese client receiving an English Trade2 listing whisper parses cleanly).
//! - Stash tab & position suffixes are parsed by bounded, anchored localized recognizers.
//!   Malformed stash suffixes or invalid coordinates (`0`, overflow, truncated parens) HARD REJECT
//!   the whisper instead of silently backtracking into unpriced.
//! - Bulk exchanges ALWAYS keep requested `<qty> <item>` as `item_name` and offered `<price> <currency>`
//!   as `(price_amount, price_currency)`, even when a language puts payment first (`zh-TW`, `ko`).
//! - Casual DMs, greetings, price questions, chat spoofs, control characters, and ambiguous
//!   conflicting parses strictly fail closed.

use std::sync::OnceLock;

use regex::Regex;

use crate::client_log::locales::{
    contains_control_chars, normalize_whisper_currency_exact, truncate_unicode_chars,
};
use crate::client_log::parser::{ClientLogEvent, WhisperDirection};
use crate::clipboard::ClientLocale;

const MAX_VALID_PRICE: f64 = 1_000_000_000.0;
const MAX_STASH_COORD: u32 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhisperEnvelope<'a> {
    pub guild: Option<String>,
    pub player_name: String,
    pub raw_message: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedWhisperBody {
    pub item_name: String,
    pub price_amount: Option<f64>,
    pub price_currency: Option<String>,
    pub league: Option<String>,
    pub stash_tab: Option<String>,
    pub stash_x: Option<u32>,
    pub stash_y: Option<u32>,
}

/// Decodes `[<GuildName> ]PlayerName: <raw_message>` (or fullwidth `：` in CJK clients) using
/// ONLY the first verified delimiter. 100% UTF-8 safe; rejects control characters.
pub fn parse_whisper_envelope(rest: &str) -> Option<WhisperEnvelope<'_>> {
    if rest.is_empty() || contains_control_chars(rest) {
        return None;
    }
    // Find earliest valid separator: ": " (ASCII) or "：" / "： " (CJK fullwidth colon)
    let ascii_pos = rest.find(": ");
    let fw_pos = rest.find('：');
    let (delim_idx, delim_len) = match (ascii_pos, fw_pos) {
        (Some(a), Some(f)) => {
            if a < f {
                (a, 2)
            } else {
                let after_fw = &rest[f + '：'.len_utf8()..];
                let sp = if after_fw.starts_with(' ') {
                    1
                } else if after_fw.starts_with('\u{3000}') {
                    '\u{3000}'.len_utf8()
                } else {
                    0
                };
                (f, '：'.len_utf8() + sp)
            }
        }
        (Some(a), None) => (a, 2),
        (None, Some(f)) => {
            let after_fw = &rest[f + '：'.len_utf8()..];
            let sp = if after_fw.starts_with(' ') {
                1
            } else if after_fw.starts_with('\u{3000}') {
                '\u{3000}'.len_utf8()
            } else {
                0
            };
            (f, '：'.len_utf8() + sp)
        }
        (None, None) => return None,
    };

    let sender_part = rest.get(..delim_idx)?.trim();
    let raw_message = rest.get(delim_idx + delim_len..)?.trim();
    if sender_part.is_empty() || raw_message.is_empty() {
        return None;
    }

    let (guild, player_name) = if let Some(after_lt) = sender_part.strip_prefix('<') {
        if let Some((g_raw, p_raw)) = after_fw_or_space_tag(after_lt) {
            let g = g_raw.trim().to_string();
            let p = p_raw.trim().to_string();
            (if g.is_empty() { None } else { Some(g) }, p)
        } else {
            return None;
        }
    } else {
        (None, sender_part.to_string())
    };

    if player_name.is_empty()
        || player_name.chars().count() > 64
        || player_name
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '：' | '<' | '>' | '@' | '\n' | '\r'))
    {
        return None;
    }

    Some(WhisperEnvelope {
        guild,
        player_name,
        raw_message,
    })
}

fn after_fw_or_space_tag(after_lt: &str) -> Option<(&str, &str)> {
    let (g, rem) = after_lt.split_once('>')?;
    let mut chars = rem.chars();
    let first = chars.next()?;
    if first == ' ' || first == '\u{00A0}' || first == '\u{3000}' {
        Some((g, chars.as_str()))
    } else {
        None
    }
}

/// Parses a localized trade amount (`45`, `1.5`, `1,5`, `1,250`, `1 500`, `1\u{202F}500`,
/// `1,250.5`, `1.250,5`). Strictly validates whitespace thousands grouping (every trailing group
/// must be 3 digits) and rejects zero, negative, NaN, Inf, overflow (`> 1e9`), and malformed
/// punctuation such as `1.234,5,6` or `1 23`.
pub fn parse_whisper_price_amount(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }

    // Validate space / NBSP / NNBSP thousands grouping BEFORE collapsing whitespace!
    let has_ws_group = trimmed
        .chars()
        .any(|c| matches!(c, ' ' | '\u{00A0}' | '\u{202F}'));
    let s = if has_ws_group {
        let ws_parts: Vec<&str> = trimmed.split([' ', '\u{00A0}', '\u{202F}']).collect();
        if ws_parts.len() < 2 || ws_parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        // First group: 1..=3 ASCII digits (no leading punctuation)
        let first = ws_parts[0];
        if first.len() > 3 || !first.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        // Middle groups: strictly 3 ASCII digits
        for mid in &ws_parts[1..ws_parts.len() - 1] {
            if mid.len() != 3 || !mid.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        // Final group: strictly 3 ASCII digits OR `DDD[.,]decimals` (no extra separators!)
        let last = *ws_parts.last()?;
        let (last_int, last_frac_opt) = if let Some((a, b)) = last.split_once('.') {
            (a, Some(b))
        } else if let Some((a, b)) = last.split_once(',') {
            (a, Some(b))
        } else {
            (last, None)
        };
        if last_int.len() != 3 || !last_int.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if let Some(frac) = last_frac_opt {
            if frac.is_empty() || !frac.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        ws_parts.concat()
    } else {
        trimmed.to_string()
    };

    if s.is_empty() || s.len() > 24 {
        return None;
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }

    let dot_count = s.matches('.').count();
    let comma_count = s.matches(',').count();

    let normalized = match (dot_count, comma_count) {
        (0, 0) => s,
        (1, 0) => {
            let (int_p, frac_p) = s.split_once('.')?;
            if int_p.is_empty() || frac_p.is_empty() {
                return None;
            }
            s
        }
        (0, 1) => {
            let (int_p, frac_p) = s.split_once(',')?;
            if int_p.is_empty() || frac_p.is_empty() {
                return None;
            }
            // If whitespace grouping was already present (`1 500,5`), comma is ALWAYS decimal!
            if !has_ws_group && frac_p.len() == 3 && int_p.len() <= 3 && !int_p.starts_with('0') {
                format!("{int_p}{frac_p}")
            } else {
                format!("{int_p}.{frac_p}")
            }
        }
        (1, c) if c >= 1 => {
            let last_dot = s.rfind('.')?;
            let last_comma = s.rfind(',')?;
            if last_dot > last_comma {
                // `1,250.5` -> single dot decimal, valid comma thousands before it
                let (int_p, frac_p) = s.split_once('.')?;
                if frac_p.is_empty() || !is_valid_thousands_grouped(int_p, ',') {
                    return None;
                }
                format!("{}.{}", int_p.replace(',', ""), frac_p)
            } else if c == 1 {
                // `1.250,5` -> single comma decimal, valid dot thousands before it
                let (int_p, frac_p) = s.split_once(',')?;
                if frac_p.is_empty() || !is_valid_thousands_grouped(int_p, '.') {
                    return None;
                }
                format!("{}.{}", int_p.replace('.', ""), frac_p)
            } else {
                // e.g. `1.234,5,6` -> malformed multiple commas after dot -> reject!
                return None;
            }
        }
        (d, 1) if d > 1 => {
            // e.g. `1.250.000,5` -> multiple dot thousands + single comma decimal
            let last_dot = s.rfind('.')?;
            let last_comma = s.rfind(',')?;
            if last_comma <= last_dot {
                return None;
            }
            let (int_p, frac_p) = s.split_once(',')?;
            if frac_p.is_empty() || !is_valid_thousands_grouped(int_p, '.') {
                return None;
            }
            format!("{}.{}", int_p.replace('.', ""), frac_p)
        }
        (0, c) if c > 1 => {
            if !is_valid_thousands_grouped(&s, ',') {
                return None;
            }
            s.replace(',', "")
        }
        (d, 0) if d > 1 => {
            if !is_valid_thousands_grouped(&s, '.') {
                return None;
            }
            s.replace('.', "")
        }
        _ => return None,
    };

    let val: f64 = normalized.parse().ok()?;
    if val.is_finite() && val > 0.0 && val <= MAX_VALID_PRICE {
        Some(val)
    } else {
        None
    }
}

fn is_valid_thousands_grouped(s: &str, sep: char) -> bool {
    let mut parts = s.split(sep);
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || first.len() > 3 || !first.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut count = 0usize;
    for part in parts {
        if part.len() != 3 || !part.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    count > 0
}

fn parse_stash_coords(left_str: &str, top_str: &str) -> Option<(u32, u32)> {
    let x: u32 = left_str.trim().parse().ok()?;
    let y: u32 = top_str.trim().parse().ok()?;
    if (1..=MAX_STASH_COORD).contains(&x) && (1..=MAX_STASH_COORD).contains(&y) {
        Some((x, y))
    } else {
        None
    }
}

struct StashSuffixMatchers {
    patterns: Vec<Regex>,
}

fn stash_suffix_matchers() -> &'static StashSuffixMatchers {
    static MATCHERS: OnceLock<StashSuffixMatchers> = OnceLock::new();
    MATCHERS.get_or_init(|| {
        let raw_patterns = [
            // en: (stash tab "Sell"; position: left 3, top 7)
            r#"(?i)\s*[\(（]\s*stash\s+tab\s+"([^"]{0,80})"\s*;\s*position\s*:\s*left\s+(\d{1,4})\s*,\s*top\s+(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
            // de: (Truhenfach "Sell"; Position: 3. von links, 7. von oben)
            r#"(?i)\s*[\(（]\s*Truhenfach\s+"([^"]{0,80})"\s*;\s*Position\s*:\s*(\d{1,4})\.?\s+von\s+links\s*,\s*(\d{1,4})\.?\s+von\s+oben\s*[\)）]\s*[\.。]?$"#,
            // fr: (onglet de réserve "Sell" ; 3e en partant de la gauche, 7e en partant du haut)
            r#"(?i)\s*[\(（]\s*onglet\s+de\s+r[ée]serve\s+"([^"]{0,80})"\s*;\s*(\d{1,4})(?:er?|ème)?\s+en\s+partant\s+de\s+la\s+gauche\s*,\s*(\d{1,4})(?:er?|ème)?\s+en\s+partant\s+du\s+haut\s*[\)）]\s*[\.。]?$"#,
            // es: (pestaña de alijo "Sell"; posición: izquierda 3, arriba 7)
            r#"(?i)\s*[\(（]\s*pesta[ñn]a\s+de\s+alijo\s+"([^"]{0,80})"\s*;\s*posici[óo]n\s*:\s*izquierda\s+(\d{1,4})\s*,\s*arriba\s+(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
            // pt-BR: (aba do baú: "Sell"; posição: esquerda 3, topo 7)
            r#"(?i)\s*[\(（]\s*aba\s+do\s+ba[úu]\s*:?\s*"([^"]{0,80})"\s*;\s*posi[çc][ãa]o\s*:\s*esquerda\s+(\d{1,4})\s*,\s*topo\s+(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
            // ru: (секция "Sell"; позиция: 3 столбец, 7 ряд)
            r#"(?i)\s*[\(（]\s*секция\s+"([^"]{0,80})"\s*;\s*позиция\s*:\s*(\d{1,4})\s+столбец\s*,\s*(\d{1,4})\s+ряд\s*[\)）]\s*[\.。]?$"#,
            // ja: (スタッシュタブ "Sell"; 位置: 左から 3, 上から 7)
            r#"\s*[\(（]\s*スタッシュタブ\s*["「]([^"」]{0,80})["」]\s*[;；]\s*位置\s*[:：]\s*左(?:から)?\s*(\d{1,4})\s*[,，]\s*上(?:から)?\s*(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
            // th: (แท็บคลัง "Sell"; ตำแหน่ง: ซ้าย 3, บน 7)
            r#"\s*[\(（]\s*แท็บคลัง\s+"([^"]{0,80})"\s*;\s*ตำแหน่ง\s*:\s*ซ้าย\s+(\d{1,4})\s*,\s*บน\s+(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
            // ko: (보관함 탭 "Sell", 위치: 왼쪽 3, 상단 7)
            r#"\s*[\(（]\s*보관함\s*탭\s+"([^"]{0,80})"\s*[,;]\s*위치\s*[:：]\s*왼쪽\s+(\d{1,4})\s*,\s*(?:상단|위)\s+(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
            // zh-TW / zh-CN: (倉庫頁 "Sell"; 位置: 左 3, 上 7) / (仓库页 "Sell"; 位置: 左 3, 上 7)
            r#"\s*[\(（]\s*(?:倉庫頁|仓库页)\s*["「]([^"」]{0,80})["」]\s*[;；,，]\s*位置\s*[:：]\s*左\s*(\d{1,4})\s*[,，]\s*上\s*(\d{1,4})\s*[\)）]\s*[\.。]?$"#,
        ];
        StashSuffixMatchers {
            patterns: raw_patterns
                .iter()
                .map(|p| Regex::new(p).expect("valid anchored stash suffix regex"))
                .collect(),
        }
    })
}

type StashSuffixParse<'a> = Result<(&'a str, Option<(String, u32, u32)>), ()>;

/// Strips and validates an optional trailing localized stash suffix from a league tail.
/// Returns `Err(())` if a malformed or truncated stash suffix / invalid coordinate (`0`) is present!
fn parse_and_strip_stash_suffix(tail: &str) -> StashSuffixParse<'_> {
    let trimmed = tail.trim();
    if !trimmed.contains('(') && !trimmed.contains('（') {
        return Ok((trimmed.trim_end_matches(['.', '。']).trim(), None));
    }

    for re in &stash_suffix_matchers().patterns {
        if let Some(caps) = re.captures(trimmed) {
            let full = caps.get(0).ok_or(())?;
            let tab = caps.get(1).ok_or(())?.as_str().trim().to_string();
            let left_s = caps.get(2).ok_or(())?.as_str();
            let top_s = caps.get(3).ok_or(())?.as_str();
            let (x, y) = parse_stash_coords(left_s, top_s).ok_or(())?;
            let before = trimmed[..full.start()].trim();
            return Ok((before, Some((tab, x, y))));
        }
    }

    // Check if the parentheses look like an attempted/malformed stash block -> HARD REJECT!
    let low = trimmed.to_lowercase();
    let looks_like_stash = low.contains("stash")
        || low.contains("position:")
        || low.contains("truhenfach")
        || low.contains("onglet de r")
        || low.contains("pesta")
        || low.contains("aba do ba")
        || low.contains("секция")
        || low.contains("позиция")
        || low.contains("スタッシュタブ")
        || low.contains("แท็บคลัง")
        || low.contains("보관함")
        || low.contains("倉庫頁")
        || low.contains("仓库页")
        || !trimmed.ends_with([')', '）', '.', '。']);

    if looks_like_stash {
        return Err(());
    }

    // Legitimate parenthesized league name (e.g. `Standard (SSF)` — not a stash suffix)
    Ok((trimmed.trim_end_matches(['.', '。']).trim(), None))
}

fn clean_league_field(raw: &str) -> Option<String> {
    let s = raw
        .trim()
        .trim_end_matches(['.', '。', ',', '，'])
        .trim()
        .trim_matches(['\'', '"', '「', '」']);
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 80 || s.contains('(') || s.contains('（') {
        return None;
    }
    Some(s.to_string())
}

fn clean_item_field(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches(['\'', '"', '「', '」']).trim();
    if s.is_empty() || s.chars().count() > 160 {
        return None;
    }
    Some(s.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GrammarKind {
    Priced,
    Bulk,
    Unpriced,
}

struct CompiledWhisperGrammar {
    locale: ClientLocale,
    kind: GrammarKind,
    regex: Regex,
    /// If true, `qty` + `item` are joined as `"{qty} {item}"` into `item_name` (bulk exchange).
    is_bulk_qty_item: bool,
    /// If true, optional inline stash block may appear inside `stash_block` capture (Korean).
    has_inline_stash_block: bool,
}

fn compiled_whisper_grammars() -> &'static [CompiledWhisperGrammar] {
    static GRAMMARS: OnceLock<Vec<CompiledWhisperGrammar>> = OnceLock::new();
    GRAMMARS.get_or_init(|| {
        let mut g = Vec::new();
        let mut add = |locale: ClientLocale,
                       kind: GrammarKind,
                       pattern: &str,
                       is_bulk_qty_item: bool,
                       has_inline_stash_block: bool| {
            g.push(CompiledWhisperGrammar {
                locale,
                kind,
                regex: Regex::new(pattern).expect("valid linear anchored whisper grammar"),
                is_bulk_qty_item,
                has_inline_stash_block,
            });
        };

        // Whole-amount token helper: captures digits + `.`/`,` + space/NBSP/NNBSP thousands groups
        // up to the whitespace preceding a non-digit currency/item token (so `1\u{202F}500 divine`
        // captures `price = "1\u{202F}500"`, `currency = "divine"` and `1.234,5,6 divine` is
        // captured whole and rejected by `parse_whisper_price_amount`!).
        // --- ENGLISH (en) ---
        add(
            ClientLocale::En,
            GrammarKind::Priced,
            r#"(?i)^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(?P<item>.+?)\s+listed\s+for\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::En,
            GrammarKind::Bulk,
            r#"(?i)^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+for\s+my\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?P<tail>[^\(（\.]+?)\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::En,
            GrammarKind::Unpriced,
            r#"(?i)^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(?P<item>.+?)\s+in\s+(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- GERMAN (de) ---
        add(
            ClientLocale::De,
            GrammarKind::Priced,
            r#"(?i)^(?:hi|hallo),?\s+ich\s+m[öo]chte\s+(?:dein(?:e|en|es)?\s+)?['"]?(?P<item>.+?)['"]?\s+zum\s+angebotenen\s+Preis\s+von\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?:der\s+)?(?P<league>[^\(（]+?)(?:-Liga)?\s+kaufen(?P<stash_tail>\s*[\(（].*)?\.?$"#,
            false,
            true,
        );
        add(
            ClientLocale::De,
            GrammarKind::Bulk,
            r#"(?i)^(?:hi|hallo),?\s+ich\s+m[öo]chte\s+(?:dein(?:e|en|es)?\s+)?(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+f[üu]r\s+(?:mein(?:e|en|es)?\s+)?(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?:der\s+)?(?P<tail>[^\(（]+?)(?:-Liga)?\s+kaufen\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::De,
            GrammarKind::Unpriced,
            r#"(?i)^(?:hi|hallo),?\s+ich\s+m[öo]chte\s+(?:dein(?:e|en|es)?\s+)?['"]?(?P<item>.+?)['"]?\s+in\s+(?:der\s+)?(?P<league>[^\(（]+?)(?:-Liga)?\s+kaufen(?P<stash_tail>\s*[\(（].*)?\.?$"#,
            false,
            true,
        );

        // --- FRENCH (fr) ---
        add(
            ClientLocale::Fr,
            GrammarKind::Priced,
            r#"(?i)^(?:bonjour|salut),?\s+je\s+(?:souhaiterais|voudrais)\s+t'acheter\s+(?P<item>.+?)\s+pour\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+dans\s+la\s+ligue\s+(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::Fr,
            GrammarKind::Bulk,
            r#"(?i)^(?:bonjour|salut),?\s+je\s+(?:souhaiterais|voudrais)\s+t'acheter\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+contre\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+dans\s+la\s+ligue\s+(?P<tail>[^\(（\.]+?)\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::Fr,
            GrammarKind::Unpriced,
            r#"(?i)^(?:bonjour|salut),?\s+je\s+(?:souhaiterais|voudrais)\s+t'acheter\s+(?P<item>.+?)\s+dans\s+la\s+ligue\s+(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- SPANISH (es) ---
        add(
            ClientLocale::Es,
            GrammarKind::Priced,
            r#"(?i)^hola,?\s+(?:quisiera|me\s+gustar[íi]a)\s+comprar\s+tu\s+(?P<item>.+?)\s+listado\s+por\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+en\s+(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::Es,
            GrammarKind::Bulk,
            r#"(?i)^hola,?\s+(?:quisiera|me\s+gustar[íi]a)\s+comprar\s+tu(?:s|\(s\))?\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+por\s+mi(?:s|\(s\))?\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+en\s+(?P<tail>[^\(（\.]+?)\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::Es,
            GrammarKind::Unpriced,
            r#"(?i)^hola,?\s+(?:quisiera|me\s+gustar[íi]a)\s+comprar\s+tu\s+(?P<item>.+?)\s+en\s+(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- PORTUGUESE (pt-BR) ---
        add(
            ClientLocale::PtBr,
            GrammarKind::Priced,
            r#"(?i)^ol[áa],?\s+(?:eu\s+)?gostaria\s+de\s+comprar\s+(?:o\s+seu\s+item\s+|seu\s+)(?P<item>.+?)\s+listado\s+por\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+(?:na|no|em)\s+(?:liga\s+)?(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::PtBr,
            GrammarKind::Bulk,
            r#"(?i)^ol[áa],?\s+(?:eu\s+)?gostaria\s+de\s+comprar\s+seu(?:s|\(s\))?\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+(?:pelo(?:s|\(s\))?|por)\s+meu(?:s|\(s\))?\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+(?:na|no|em)\s+(?:liga\s+)?(?P<tail>[^\(（\.]+?)\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::PtBr,
            GrammarKind::Unpriced,
            r#"(?i)^ol[áa],?\s+(?:eu\s+)?gostaria\s+de\s+comprar\s+(?:o\s+seu\s+item\s+|seu\s+)(?P<item>.+?)\s+(?:na|no|em)\s+(?:liga\s+)?(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- RUSSIAN (ru) ---
        add(
            ClientLocale::Ru,
            GrammarKind::Priced,
            r#"(?i)^здравствуйте,?\s+хочу\s+купить\s+у\s+вас\s+(?P<item>.+?)\s+за\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,60}?)\s+в\s+лиге\s+(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::Ru,
            GrammarKind::Bulk,
            r#"(?i)^здравствуйте,?\s+хочу\s+купить\s+у\s+вас\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+за\s+мои\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,60}?)\s+в\s+лиге\s+(?P<tail>[^\(（\.]+?)\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::Ru,
            GrammarKind::Unpriced,
            r#"(?i)^здравствуйте,?\s+хочу\s+купить\s+у\s+вас\s+(?P<item>.+?)\s+в\s+лиге\s+(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- KOREAN (ko) --- (League precedes price & item; payment-first bulk preserves exact roles!)
        add(
            ClientLocale::Ko,
            GrammarKind::Priced,
            r#"^안녕하세요[,，]?\s*(?P<league>[^\(（]+?)(?P<stash_tail>\s*[\(（][^\)）]*[\)）])?\s*(?:리그)?에\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)(?:\(으\)로|으로|로)\s+올려놓은\s+(?P<item>.+?)(?:\(을\)를|을|를)\s+구매하고\s+싶습니다\.?$"#,
            false,
            true,
        );
        // Payment-first Korean bulk: `안녕하세요, <league> 리그에서 내 <price> <currency>(으)로 당신의 <qty> <item>(을)를 구매하고 싶습니다.`
        add(
            ClientLocale::Ko,
            GrammarKind::Bulk,
            r#"^안녕하세요[,，]?\s*(?P<tail>[^\(（]+?)\s+리그에서\s+내\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)(?:\(으\)로|으로|로)\s+당신의\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<item>[^\d\s].+?)(?:\(을\)를|을|를)\s+구매하고\s+싶습니다\.?$"#,
            true,
            false,
        );
        // Item-first Korean bulk: `안녕하세요, <league> 리그에서 당신의 <qty> <item>(을)를 <price> <currency>(으)로 구매하고 싶습니다.`
        add(
            ClientLocale::Ko,
            GrammarKind::Bulk,
            r#"^안녕하세요[,，]?\s*(?P<tail>[^\(（]+?)\s+리그에서\s+당신의\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<item>[^\d\s].+?)(?:\(을\)를|을|를)\s+(?:내\s+)?(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)(?:\(으\)로|으로|로)\s+구매하고\s+싶습니다\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::Ko,
            GrammarKind::Unpriced,
            r#"^안녕하세요[,，]?\s*(?P<league>[^\(（]+?)(?P<stash_tail>\s*[\(（][^\)）]*[\)）])?\s*(?:리그)?에\s+올려놓은\s+(?P<item>.+?)(?:\(을\)를|을|를)\s+구매하고\s+싶습니다\.?$"#,
            false,
            true,
        );

        // --- JAPANESE (ja) ---
        add(
            ClientLocale::Ja,
            GrammarKind::Priced,
            r#"^こんにちは[、,]\s*(?P<league>[^\(（]+?)\s*リーグ(?:で|にて)\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*で出品されている(?:あなたの)?\s*(?P<item>.+?)\s*を購入したいです(?P<stash_tail>\s*[\(（].*)?。?$"#,
            false,
            true,
        );
        add(
            ClientLocale::Ja,
            GrammarKind::Bulk,
            r#"^こんにちは[、,]\s*(?P<tail>[^\(（]+?)\s*リーグ(?:で|にて)\s*(?:あなたの)?\s*(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<item>[^\d\s].+?)\s*を(?:私の)?\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*で購入したいです。?$"#,
            true,
            false,
        );
        add(
            ClientLocale::Ja,
            GrammarKind::Unpriced,
            r#"^こんにちは[、,]\s*(?P<league>[^\(（]+?)\s*リーグ(?:で|にて)\s*出品されている(?:あなたの)?\s*(?P<item>.+?)\s*を購入したいです(?P<stash_tail>\s*[\(（].*)?。?$"#,
            false,
            true,
        );

        // --- THAI (th) ---
        add(
            ClientLocale::Th,
            GrammarKind::Priced,
            r#"^สวัสดี,?\s+ฉันต้องการ(?:จะ)?ซื้อ\s+(?P<item>.+?)\s+ที่ตั้งราคาไว้\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+ใน(?:ลีก)?\s*(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::Th,
            GrammarKind::Bulk,
            r#"^สวัสดี,?\s+ฉันต้องการ(?:จะ)?ซื้อ\s+(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<item>[^\d\s].+?)\s+ของคุณด้วย\s+(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s+(?P<currency>[^\d\s][^\n]{0,48}?)\s+ของฉันใน(?:ลีก)?\s*(?P<tail>[^\(（\.]+?)\.?$"#,
            true,
            false,
        );
        add(
            ClientLocale::Th,
            GrammarKind::Unpriced,
            r#"^สวัสดี,?\s+ฉันต้องการ(?:จะ)?ซื้อ\s+(?P<item>.+?)\s+ใน(?:ลีก)?\s*(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- TRADITIONAL CHINESE (zh-TW) --- (Payment-first bulk preserves exact requested item & offered price!)
        add(
            ClientLocale::ZhTw,
            GrammarKind::Priced,
            r#"^你好[，,]\s*我想購買\s*(?P<item>.+?)\s*標價\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*在\s*(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::ZhTw,
            GrammarKind::Bulk,
            r#"^你好[，,]\s*我想用\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*購買你的\s*(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<item>[^\d\s].+?)\s*在\s*(?P<tail>[^\(（。\.]+?)[。.]?$"#,
            true,
            false,
        );
        add(
            ClientLocale::ZhTw,
            GrammarKind::Bulk,
            r#"^你好[，,]\s*我想在\s*(?P<tail>[^\(（]+?)\s*用\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*購買你的\s*(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<item>[^\d\s].+?)[。.]?$"#,
            true,
            false,
        );
        add(
            ClientLocale::ZhTw,
            GrammarKind::Unpriced,
            r#"^你好[，,]\s*我想購買\s*(?P<item>.+?)\s*在\s*(?P<tail>.+)$"#,
            false,
            false,
        );

        // --- SIMPLIFIED CHINESE (zh-CN) body grammar (for cross-locale receipt inside valid envelope) ---
        add(
            ClientLocale::ZhCn,
            GrammarKind::Priced,
            r#"^你好[，,]\s*我想购买\s*(?P<item>.+?)\s*标价\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*在\s*(?P<tail>.+)$"#,
            false,
            false,
        );
        add(
            ClientLocale::ZhCn,
            GrammarKind::Bulk,
            r#"^你好[，,]\s*我想用\s*(?P<price>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<currency>[^\d\s][^\n]{0,48}?)\s*购买你的\s*(?P<qty>\d[\d.,\u{00A0}\u{202F} ]*?)\s*(?P<item>[^\d\s].+?)\s*在\s*(?P<tail>[^\(（。\.]+?)[。.]?$"#,
            true,
            false,
        );
        add(
            ClientLocale::ZhCn,
            GrammarKind::Unpriced,
            r#"^你好[，,]\s*我想购买\s*(?P<item>.+?)\s*在\s*(?P<tail>.+)$"#,
            false,
            false,
        );

        g
    })
}

/// Prevents a malformed priced/bulk whisper (e.g. `listed for abc divine` or `listed for 0 divine`)
/// from silently falling through into an unpriced whisper!
fn body_contains_priced_or_bulk_marker(raw_message: &str) -> bool {
    let low = raw_message.to_lowercase();
    low.contains("listed for")
        || low.contains("for my ")
        || low.contains("zum angebotenen preis")
        || low.contains(" pour ")
        || low.contains(" contre ")
        || low.contains("listado por")
        || low.contains("por mi")
        || low.contains("pelo meu")
        || low.contains("pelos meus")
        || low.contains(" за ")
        || low.contains("올려놓은") && (low.contains("으로 ") || low.contains("로 "))
        || low.contains("で出品されている")
        || low.contains("ที่ตั้งราคาไว้")
        || low.contains("ของคุณด้วย")
        || low.contains("標價")
        || low.contains("标价")
        || low.contains("我想用")
}

/// Prevents casual prose (`"Hi, I would like to buy your advice in chat"`) or incomplete priced
/// fragments from silently passing as an unpriced trade whisper when no stash suffix is present.
fn unpriced_without_stash_has_league_evidence(item_name: &str, league: &str) -> bool {
    let lg_low = league.trim().to_lowercase();
    let item_low = item_name.trim().to_lowercase();
    if lg_low.is_empty() || item_low.is_empty() {
        return false;
    }
    // Reject obvious casual non-item / non-league chat phrases immediately
    if matches!(
        lg_low.as_str(),
        "chat"
            | "global"
            | "trade"
            | "game"
            | "town"
            | "hideout"
            | "party"
            | "guild"
            | "discord"
            | "dm"
            | "pm"
            | "whisper"
            | "here"
            | "now"
            | "a minute"
            | "a second"
            | "a sec"
            | "minutes"
            | "seconds"
    ) || matches!(
        item_low.as_str(),
        "advice" | "help" | "service" | "carry" | "time" | "account" | "info"
    ) {
        return false;
    }
    // Require verifiable PoE 2 league evidence when stash tab/coords are absent
    let known_league_markers = [
        "standard",
        "hardcore",
        "ssf",
        "ruthless",
        "conquerors",
        "wraeclast",
        "dawn of the hunt",
        "rise of the abyssal",
        "fate of the vaal",
        "abyssal",
        "vaal",
        "league",
        "liga",
        "ligue",
        "лиг",
        "리그",
        "リーグ",
        "ลีก",
        "賽季",
        "赛季",
        "標準",
        "标准",
        "專家",
        "专家",
        "스탠다드",
        "하드코어",
        "スタンダード",
        "ハードコア",
        "стандарт",
        "одна жизнь",
        "eroberer",
        "conquérants",
        "conquerants",
        "conquistadores",
        "завоеватели",
        "рэкласт",
        "레이클라스트",
        "정복자",
        "レイクラスト",
        "征服者",
        "瓦爾克拉斯",
        "瓦尔克拉斯",
    ];
    known_league_markers.iter().any(|m| lg_low.contains(m))
}

fn evaluate_grammar(
    grammar: &CompiledWhisperGrammar,
    raw_message: &str,
) -> Option<Result<ParsedWhisperBody, ()>> {
    let caps = grammar.regex.captures(raw_message)?;

    let raw_item = caps.name("item")?.as_str();
    let item_name = if grammar.is_bulk_qty_item {
        let qty_str = caps.name("qty")?.as_str();
        // Validate requested quantity is a finite positive number!
        if parse_whisper_price_amount(qty_str).is_none() {
            return Some(Err(()));
        }
        let cleaned_item = clean_item_field(raw_item)?;
        format!("{} {}", qty_str.trim(), cleaned_item)
    } else {
        clean_item_field(raw_item)?
    };

    let (price_amount, price_currency) = match grammar.kind {
        GrammarKind::Priced | GrammarKind::Bulk => {
            let price_raw = caps.name("price")?.as_str();
            let curr_raw = caps.name("currency")?.as_str();
            let Some(amt) = parse_whisper_price_amount(price_raw) else {
                return Some(Err(()));
            };
            let norm_curr = normalize_whisper_currency_exact(curr_raw);
            if norm_curr.is_empty() {
                return Some(Err(()));
            }
            (Some(amt), Some(norm_curr))
        }
        GrammarKind::Unpriced => {
            if body_contains_priced_or_bulk_marker(raw_message) {
                return Some(Err(()));
            }
            (None, None)
        }
    };

    let (league_raw, stash_opt) = if grammar.has_inline_stash_block {
        let lg = caps.name("league")?.as_str();
        let stash_slice = caps.name("stash_tail").map(|m| m.as_str()).unwrap_or("");
        if stash_slice.trim().is_empty() {
            (lg, None)
        } else {
            let Ok((before, parsed_stash)) = parse_and_strip_stash_suffix(stash_slice) else {
                return Some(Err(()));
            };
            if !before.trim().is_empty() {
                return Some(Err(()));
            }
            (lg, parsed_stash)
        }
    } else {
        let tail = caps.name("tail")?.as_str();
        let Ok((before_stash, parsed_stash)) = parse_and_strip_stash_suffix(tail) else {
            return Some(Err(()));
        };
        (before_stash, parsed_stash)
    };

    let Some(league) = clean_league_field(league_raw) else {
        return Some(Err(()));
    };
    if grammar.kind == GrammarKind::Unpriced
        && stash_opt.is_none()
        && !unpriced_without_stash_has_league_evidence(&item_name, &league)
    {
        return Some(Err(()));
    }
    let (stash_tab, stash_x, stash_y) = match stash_opt {
        Some((tab, x, y)) => (
            if tab.is_empty() { None } else { Some(tab) },
            Some(x),
            Some(y),
        ),
        None => (None, None, None),
    };

    Some(Ok(ParsedWhisperBody {
        item_name,
        price_amount,
        price_currency,
        league: Some(league),
        stash_tab,
        stash_x,
        stash_y,
    }))
}

fn parsed_bodies_conflict(a: &ParsedWhisperBody, b: &ParsedWhisperBody) -> bool {
    a.item_name != b.item_name
        || a.price_currency != b.price_currency
        || a.league != b.league
        || a.stash_tab != b.stash_tab
        || a.stash_x != b.stash_x
        || a.stash_y != b.stash_y
        || match (a.price_amount, b.price_amount) {
            (Some(x), Some(y)) => (x - y).abs() > 1e-6,
            (None, None) => false,
            _ => true,
        }
}

/// Parses a trade whisper body independently of envelope language, ordering grammars by
/// `locale_hints` first, enforcing strict priority (`Priced` -> `Bulk` -> `Unpriced` -> opt-in
/// `custom_regexes`), and failing closed on malformed stash suffixes, bad numbers, or conflicts.
pub fn parse_localized_trade_whisper(
    direction: WhisperDirection,
    rest: &str,
    locale_hints: &[ClientLocale],
    timestamp: i64,
    custom_regexes: &[Regex],
) -> Option<ClientLogEvent> {
    let env = parse_whisper_envelope(rest)?;
    let raw_message = env.raw_message;
    let grammars = compiled_whisper_grammars();

    // Order locales: detected envelope hints first, then all remaining verified locales
    let ordered_grammars = |kind: GrammarKind| -> Vec<&CompiledWhisperGrammar> {
        let mut hinted = Vec::new();
        let mut rest_g = Vec::new();
        for g in grammars.iter().filter(|g| g.kind == kind) {
            if locale_hints.contains(&g.locale) {
                hinted.push(g);
            } else {
                rest_g.push(g);
            }
        }
        hinted.extend(rest_g);
        hinted
    };

    let mut had_hard_rejection = false;
    for kind in [GrammarKind::Priced, GrammarKind::Bulk, GrammarKind::Unpriced] {
        let mut matched: Option<ParsedWhisperBody> = None;
        for g in ordered_grammars(kind) {
            if let Some(res) = evaluate_grammar(g, raw_message) {
                match res {
                    Ok(body) => {
                        if let Some(ref existing) = matched {
                            if parsed_bodies_conflict(existing, &body) {
                                // Ambiguous conflicting parse -> fail closed!
                                return None;
                            }
                        } else {
                            matched = Some(body);
                        }
                    }
                    Err(()) => {
                        had_hard_rejection = true;
                    }
                }
            }
        }
        if let Some(body) = matched {
            return Some(ClientLogEvent::TradeWhisper {
                direction,
                guild: env.guild,
                player_name: env.player_name,
                item_name: body.item_name,
                price_amount: body.price_amount,
                price_currency: body.price_currency,
                league: body.league,
                stash_tab: body.stash_tab,
                stash_x: body.stash_x,
                stash_y: body.stash_y,
                raw_message: raw_message.to_string(),
                timestamp,
            });
        }
        if had_hard_rejection {
            // Do NOT fall back from a malformed Priced/Bulk/Stash whisper into Unpriced or custom!
            return None;
        }
    }

    // 4. Explicit opt-in user custom regexes (strictly after direction validation & built-ins)
    for re in custom_regexes {
        if let Some(caps) = re.captures(raw_message) {
            let item_name = caps
                .name("item")
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| truncate_unicode_chars(raw_message, 80));
            let price_amount = match caps.name("price") {
                Some(m) => match parse_whisper_price_amount(m.as_str()) {
                    Some(v) => Some(v),
                    None => continue,
                },
                None => None,
            };
            let price_currency = caps
                .name("currency")
                .map(|m| normalize_whisper_currency_exact(m.as_str()))
                .filter(|s| !s.is_empty());
            let league = caps
                .name("league")
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty());
            let stash_tab = caps
                .name("tab")
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty());
            let (stash_x, stash_y) = match (caps.name("left"), caps.name("top")) {
                (Some(lx), Some(ty)) => match parse_stash_coords(lx.as_str(), ty.as_str()) {
                    Some((x, y)) => (Some(x), Some(y)),
                    None => continue,
                },
                (None, None) => (None, None),
                _ => continue,
            };

            return Some(ClientLogEvent::TradeWhisper {
                direction,
                guild: env.guild,
                player_name: env.player_name,
                item_name,
                price_amount,
                price_currency,
                league,
                stash_tab,
                stash_x,
                stash_y,
                raw_message: raw_message.to_string(),
                timestamp,
            });
        }
    }

    None
}
