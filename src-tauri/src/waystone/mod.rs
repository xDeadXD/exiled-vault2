use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::clipboard::ParsedPoe2Item;
use crate::error::{AppError, AppResult};

const BUILTIN_WAYSTONE_MODS_JSON: &str = include_str!("../../../data/waystone_mods_poe2.json");
pub const POE2_STASH_SEARCH_MAX_CHARS: usize = 250;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneStarterPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub avoid_mod_ids: Vec<String>,
    #[serde(default)]
    pub want_mod_ids: Vec<String>,
    pub min_iir: Option<i32>,
    pub min_pack_size: Option<i32>,
    pub min_waystone_chance: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneModDefinition {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub stat_ids: Vec<String>,
    #[serde(default)]
    pub match_patterns: Vec<String>,
    pub regex_token: String,
    #[serde(default)]
    pub compact_group: Option<String>,
    #[serde(default)]
    pub compact_prefix: Option<String>,
    #[serde(default)]
    pub compact_suffix: Option<String>,
    #[serde(default)]
    pub compact_part: Option<String>,
    /// `"avoid" | "want"`
    pub kind: String,
    /// `"Deadly" | "Caution" | "Annoying" | "Bonus"`
    pub severity: String,
    pub category: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneCatalog {
    pub version: String,
    pub game: String,
    #[serde(default = "default_max_chars")]
    pub max_chars: usize,
    #[serde(default)]
    pub starter_presets: Vec<WaystoneStarterPreset>,
    pub mods: Vec<WaystoneModDefinition>,
}

fn default_max_chars() -> usize {
    POE2_STASH_SEARCH_MAX_CHARS
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneRegexSelection {
    #[serde(default)]
    pub avoid_mod_ids: Vec<String>,
    #[serde(default)]
    pub want_mod_ids: Vec<String>,
    #[serde(default)]
    pub custom_include: String,
    #[serde(default)]
    pub custom_exclude: String,
    pub min_iir: Option<i32>,
    pub min_pack_size: Option<i32>,
    pub min_waystone_chance: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompiledWaystoneRegex {
    pub regex: String,
    pub char_count: usize,
    pub max_chars: usize,
    pub exceeds_limit: bool,
    pub overage_chars: usize,
    pub saved_chars: usize,
    pub avoid_clause: Option<String>,
    pub want_clause: Option<String>,
    pub numeric_clauses: Vec<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneModDangerMatch {
    pub mod_index: usize,
    pub mod_id: String,
    pub label: String,
    pub severity: String,
    pub category: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneDangerReport {
    pub is_waystone: bool,
    pub deadly_count: usize,
    pub caution_count: usize,
    pub annoying_count: usize,
    pub bonus_count: usize,
    pub matches: Vec<WaystoneModDangerMatch>,
}

pub struct WaystoneService {
    data_dir: PathBuf,
    builtin: WaystoneCatalog,
}

impl WaystoneService {
    pub fn new(data_dir: PathBuf) -> AppResult<Self> {
        let builtin: WaystoneCatalog = serde_json::from_str(BUILTIN_WAYSTONE_MODS_JSON)
            .map_err(|e| AppError::InvalidInput(format!("Invalid built-in waystone_mods_poe2.json: {e}")))?;
        Ok(Self { data_dir, builtin })
    }

    /// Loads user override from `app_data_dir/data/waystone_mods_poe2.json` if valid,
    /// otherwise returns the embedded PoE 2 catalog.
    pub fn load_catalog(&self) -> WaystoneCatalog {
        let override_path = self.data_dir.join("waystone_mods_poe2.json");
        if override_path.is_file() {
            match std::fs::read_to_string(&override_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<WaystoneCatalog>(&raw).ok())
            {
                Some(parsed) if !parsed.mods.is_empty() => return parsed,
                _ => {
                    warn!(
                        "Ignoring invalid user override at {:?}; using built-in PoE 2 Waystone catalog.",
                        override_path
                    );
                }
            }
        }
        self.builtin.clone()
    }
}

/// Compiles a PoE 2 stash/vendor search regex string adhering strictly to PoE 2's 250-char search
/// limit, performing collision-free prefix/suffix compaction (`extra (fire|cold|light|chaos)`,
/// `(ignited|shocked|chilled) ground`) and exact numeric floor clauses for `Item Rarity`,
/// `Monster Pack Size`, and `Waystone Drop Chance`.
pub fn compile_waystone_regex(
    catalog: &WaystoneCatalog,
    selection: &WaystoneRegexSelection,
) -> CompiledWaystoneRegex {
    compile_waystone_regex_for_locale(catalog, selection, None)
}

/// Compiles a PoE 2 stash/vendor search regex string adhering strictly to PoE 2's 250-char search
/// limit, disambiguating `Item Rarity` vs `Monster Rarity` and `Pack Size` vs `Monster Magic Pack Size`,
/// and warning cleanly when an unsupported non-English game language is active.
pub fn compile_waystone_regex_for_locale(
    catalog: &WaystoneCatalog,
    selection: &WaystoneRegexSelection,
    game_language: Option<&str>,
) -> CompiledWaystoneRegex {
    let by_id: HashMap<&str, &WaystoneModDefinition> = catalog
        .mods
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect();

    let (avoid_tokens, avoid_saved) = collect_and_compact_tokens(
        &selection.avoid_mod_ids,
        &by_id,
        &selection.custom_exclude,
    );
    let (want_tokens, want_saved) = collect_and_compact_tokens(
        &selection.want_mod_ids,
        &by_id,
        &selection.custom_include,
    );

    let mut clauses: Vec<String> = Vec::new();
    let avoid_clause = if avoid_tokens.is_empty() {
        None
    } else {
        let joined = avoid_tokens.join("|");
        let clause = if joined.contains(' ') || joined.contains('|') || joined.contains('(') {
            format!("!\"{joined}\"")
        } else {
            format!("!{joined}")
        };
        clauses.push(clause.clone());
        Some(clause)
    };

    let want_clause = if want_tokens.is_empty() {
        None
    } else {
        let joined = want_tokens.join("|");
        let clause = if joined.contains(' ') || joined.contains('|') || joined.contains('(') {
            format!("\"{joined}\"")
        } else {
            joined
        };
        clauses.push(clause.clone());
        Some(clause)
    };

    let mut numeric_clauses = Vec::new();
    if let Some(min_iir) = selection.min_iir.filter(|&v| v > 0) {
        let num_re = compile_min_int_regex(min_iir as u32);
        // Disambiguate `Item Rarity: +X%` strictly from `Monster Rarity: +X%`!
        let clause = format!("\"item rarity: \\+{num_re}%\"");
        clauses.push(clause.clone());
        numeric_clauses.push(clause);
    }
    if let Some(min_pack) = selection.min_pack_size.filter(|&v| v > 0) {
        let num_re = compile_min_int_regex(min_pack as u32);
        // Match `Pack Size: +X%` and `Monster Pack Size: +X%`, rejecting `Monster Magic Pack Size: +X%`!
        let clause = format!("\"(?:^|\\n|ster )pack size: \\+{num_re}%\"");
        clauses.push(clause.clone());
        numeric_clauses.push(clause);
    }
    if let Some(min_drop) = selection.min_waystone_chance.filter(|&v| v > 0) {
        let num_re = compile_min_int_regex(min_drop as u32);
        let clause = format!("\"drop chance: \\+{num_re}%\"");
        clauses.push(clause.clone());
        numeric_clauses.push(clause);
    }

    let regex = clauses.join(" ");
    let char_count = regex.chars().count();
    let max_chars = catalog.max_chars.max(1);
    let exceeds_limit = char_count > max_chars;
    let overage_chars = char_count.saturating_sub(max_chars);
    let non_english_locale = game_language
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("auto") && !l.eq_ignore_ascii_case("en"));
    let warning = if exceeds_limit {
        Some(format!(
            "Exceeds PoE 2's {max_chars}-character stash search limit by {overage_chars} chars — remove a few mods or shorten custom tokens."
        ))
    } else if let Some(lang) = non_english_locale {
        if !regex.is_empty() {
            Some(format!(
                "Stash regex tokens are currently in English and will not match localized tooltips when PoE 2 runs in '{lang}'."
            ))
        } else {
            None
        }
    } else {
        None
    };

    CompiledWaystoneRegex {
        regex,
        char_count,
        max_chars,
        exceeds_limit,
        overage_chars,
        saved_chars: avoid_saved + want_saved,
        avoid_clause,
        want_clause,
        numeric_clauses,
        warning,
    }
}

/// Detects dangerous (and notable bonus) Waystone modifiers directly on a parsed PoE 2 Waystone
/// item using 3 ordered passes across the entire catalog:
/// 1. Exact full `stat_id` match across all catalog entries
/// 2. Verified group-equivalence match (`desecrated.`/`fractured.`/`implicit.`/`enchant.` sharing the same `stat_<hash>` suffix)
/// 3. Narrow text pattern fallback (guarded against inverse-sign false positives on cooldown recovery)
pub fn detect_dangerous_waystone_mods(
    item: &ParsedPoe2Item,
    catalog: &WaystoneCatalog,
) -> WaystoneDangerReport {
    let is_waystone = item.trade_category.as_deref() == Some("map.waystone")
        || item.item_class.eq_ignore_ascii_case("Waystones")
        || (item.waystone_stats.is_some()
            && item.base_type.to_ascii_lowercase().contains("waystone"));

    if !is_waystone {
        return WaystoneDangerReport {
            is_waystone: false,
            deadly_count: 0,
            caution_count: 0,
            annoying_count: 0,
            bonus_count: 0,
            matches: Vec::new(),
        };
    }

    let mut matches = Vec::new();
    let mut deadly_count = 0usize;
    let mut caution_count = 0usize;
    let mut annoying_count = 0usize;
    let mut bonus_count = 0usize;

    let is_positive_cooldown_inverse = |def: &WaystoneModDefinition, m: &crate::clipboard::ParsedItemMod| -> bool {
        if def.id != "less_cooldown_recovery" {
            return false;
        }
        let low = m.text.to_ascii_lowercase();
        if low.contains("less ") || low.contains("reduced ") {
            return false;
        }
        !m.negated && m.primary_value.is_some_and(|v| v > 0.0)
    };

    for (idx, m) in item.mods.iter().enumerate() {
        let low_text = m.text.to_ascii_lowercase();

        // Pass 1: Exact full `stat_id` match across the ENTIRE catalog first
        let mut matched_def = m.stat_id.as_deref().and_then(|sid| {
            catalog
                .mods
                .iter()
                .find(|def| def.stat_ids.iter().any(|s| s == sid) && !is_positive_cooldown_inverse(def, m))
        });

        // Pass 2: Verified group-equivalence match (`stat_<hash>` suffix across domains, e.g. desecrated Overrun)
        if matched_def.is_none() {
            if let Some((_, suffix)) = m.stat_id.as_deref().and_then(|sid| sid.split_once('.')) {
                matched_def = catalog.mods.iter().find(|def| {
                    def.stat_ids.iter().any(|s| {
                        s.split_once('.').map(|(_, ds)| ds == suffix).unwrap_or(false)
                    }) && !is_positive_cooldown_inverse(def, m)
                });
            }
        }

        // Pass 3: Narrow locale-appropriate pattern match across the catalog
        if matched_def.is_none() {
            matched_def = catalog.mods.iter().find(|def| {
                !is_positive_cooldown_inverse(def, m)
                    && def.match_patterns.iter().any(|pat| {
                        if pat.contains(".*") {
                            RegexBuilder::new(pat)
                                .case_insensitive(true)
                                .build()
                                .map(|re| re.is_match(&low_text))
                                .unwrap_or(false)
                        } else {
                            low_text.contains(&pat.to_ascii_lowercase())
                        }
                    })
            });
        }

        if let Some(def) = matched_def {
            match def.severity.as_str() {
                "Deadly" => deadly_count += 1,
                "Caution" => caution_count += 1,
                "Annoying" => annoying_count += 1,
                "Bonus" => bonus_count += 1,
                _ => {}
            }
            matches.push(WaystoneModDangerMatch {
                mod_index: idx,
                mod_id: def.id.clone(),
                label: def.label.clone(),
                severity: def.severity.clone(),
                category: def.category.clone(),
                description: def.description.clone(),
            });
        }
    }

    WaystoneDangerReport {
        is_waystone: true,
        deadly_count,
        caution_count,
        annoying_count,
        bonus_count,
        matches,
    }
}

struct CompactGroupBucket {
    prefix: String,
    suffix: String,
    items: Vec<(String, String)>,
}

fn collect_and_compact_tokens(
    mod_ids: &[String],
    by_id: &HashMap<&str, &WaystoneModDefinition>,
    custom_raw: &str,
) -> (Vec<String>, usize) {
    let mut seen_ids = HashSet::new();
    let mut ungrouped: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, CompactGroupBucket> = BTreeMap::new();

    for id in mod_ids {
        if !seen_ids.insert(id.as_str()) {
            continue;
        }
        let Some(def) = by_id.get(id.as_str()) else {
            continue;
        };
        let raw_tok = sanitize_regex_token(&def.regex_token);
        if raw_tok.is_empty() {
            continue;
        }
        if let (Some(ref grp), Some(ref part)) = (&def.compact_group, &def.compact_part) {
            let entry = groups.entry(grp.clone()).or_insert_with(|| CompactGroupBucket {
                prefix: def.compact_prefix.clone().unwrap_or_default(),
                suffix: def.compact_suffix.clone().unwrap_or_default(),
                items: Vec::new(),
            });
            entry.items.push((part.clone(), raw_tok));
        } else {
            ungrouped.push(raw_tok);
        }
    }

    // Parse optional user custom tokens split by `|` or `,` or newline
    for piece in custom_raw.split(['|', ',', '\n', '\r']) {
        let tok = sanitize_regex_token(piece);
        if !tok.is_empty() {
            ungrouped.push(tok);
        }
    }

    let mut saved_chars = 0usize;
    let mut tokens: Vec<String> = Vec::new();

    for (_, bucket) in groups {
        let CompactGroupBucket {
            prefix,
            suffix,
            items,
        } = bucket;
        if items.len() >= 2 {
            let raw_len: usize = items.iter().map(|(_, r)| r.chars().count()).sum::<usize>()
                + items.len().saturating_sub(1);
            let parts: Vec<&str> = items.iter().map(|(p, _)| p.as_str()).collect();
            let compacted = format!("{prefix}({}){suffix}", parts.join("|"));
            let comp_len = compacted.chars().count();
            if comp_len < raw_len {
                saved_chars += raw_len - comp_len;
                tokens.push(compacted);
            } else {
                for (_, r) in items {
                    tokens.push(r);
                }
            }
        } else if let Some((_, r)) = items.into_iter().next() {
            tokens.push(r);
        }
    }

    tokens.extend(ungrouped);

    // Deduplicate identical tokens & remove any token strictly subsumed by a shorter plain substring token
    let mut deduped: Vec<String> = Vec::new();
    let mut seen_toks = HashSet::new();
    for tok in tokens {
        let key = tok.to_ascii_lowercase();
        if seen_toks.insert(key) {
            deduped.push(tok);
        }
    }

    let plain_tokens: Vec<String> = deduped
        .iter()
        .filter(|t| !t.contains(['(', ')', '|', '[', ']', '\\', '.', '*', '+', '?']))
        .map(|t| t.to_ascii_lowercase())
        .collect();

    let mut final_tokens = Vec::with_capacity(deduped.len());
    for tok in deduped {
        let low = tok.to_ascii_lowercase();
        let is_plain = !tok.contains(['(', ')', '|', '[', ']', '\\', '.', '*', '+', '?']);
        let subsumed = is_plain
            && plain_tokens
                .iter()
                .any(|shorter| shorter.len() < low.len() && low.contains(shorter.as_str()));
        if subsumed {
            saved_chars += tok.chars().count() + 1;
        } else {
            final_tokens.push(tok);
        }
    }

    (final_tokens, saved_chars)
}

fn sanitize_regex_token(raw: &str) -> String {
    raw.trim()
        .replace(['"', '\r', '\n'], "")
        .trim()
        .to_string()
}

/// Generates a compact, exact regex matching any integer `>= min_val` (used for PoE 2 Waystone
/// `+X%` Item Rarity, Monster Pack Size, and Waystone Drop Chance filters).
pub fn compile_min_int_regex(min_val: u32) -> String {
    if min_val <= 1 {
        return "[1-9]\\d*".to_string();
    }
    let s = min_val.to_string();
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut branches: Vec<String> = Vec::new();

    // Walk digits right-to-left building exact >= prefixes of the same digit length
    // Example: min_val = 85 -> "8[5-9]", "9\d", "\d{3,}" -> combined cleanly to "(8[5-9]|9\d|\d{3,})"
    let mut all_trailing_zero = true;
    for i in (0..len).rev() {
        let d = bytes[i] - b'0';
        let prefix = &s[..i];
        let tail_len = len - 1 - i;

        if i == len - 1 {
            // Exact last digit
            if d == 0 {
                // Handled by parent position cleanly when all trailing are zero
                continue;
            }
            all_trailing_zero = false;
            branches.push(format!("{prefix}{}", digit_range(d, 9)));
        } else if all_trailing_zero {
            if d == 0 {
                continue;
            }
            all_trailing_zero = false;
            branches.push(format!(
                "{prefix}{}{}",
                digit_range(d, 9),
                repeat_digits(tail_len)
            ));
        } else if d < 9 {
            branches.push(format!(
                "{prefix}{}{}",
                digit_range(d + 1, 9),
                repeat_digits(tail_len)
            ));
        }
    }

    // Any number with strictly more digits (`>= 10^len`)
    branches.push(format!("[1-9]\\d{{{},}}", len));

    // Compact consecutive single-digit branches if only 1 branch exists
    if branches.len() == 1 {
        branches.pop().unwrap()
    } else {
        format!("({})", branches.join("|"))
    }
}

fn digit_range(lo: u8, hi: u8) -> String {
    if lo == hi {
        lo.to_string()
    } else if lo == 0 && hi == 9 {
        "\\d".to_string()
    } else {
        format!("[{lo}-{hi}]")
    }
}

fn repeat_digits(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "\\d".to_string(),
        2 => "\\d\\d".to_string(),
        k => format!("\\d{{{k}}}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;

    fn builtin_catalog() -> WaystoneCatalog {
        serde_json::from_str(BUILTIN_WAYSTONE_MODS_JSON).expect("parse builtin waystone catalog")
    }

    /// Simulates PoE 2's in-game stash search box evaluation of space-separated clauses
    /// (`!"..."`, `!tok`, `"..."`, `tok`) case-insensitively against a full Waystone item tooltip.
    fn poe2_stash_search_matches(search_query: &str, item_tooltip: &str) -> bool {
        let mut clauses: Vec<(bool, String)> = Vec::new();
        let chars: Vec<char> = search_query.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i >= chars.len() {
                break;
            }
            let negated = if chars[i] == '!' {
                i += 1;
                true
            } else {
                false
            };
            if i < chars.len() && chars[i] == '"' {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != '"' {
                    i += 1;
                }
                let pat: String = chars[start..i].iter().collect();
                if i < chars.len() && chars[i] == '"' {
                    i += 1;
                }
                clauses.push((negated, pat));
            } else {
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                let pat: String = chars[start..i].iter().collect();
                clauses.push((negated, pat));
            }
        }

        for (negated, pat) in clauses {
            let re = RegexBuilder::new(&pat)
                .case_insensitive(true)
                .build()
                .unwrap_or_else(|e| panic!("Generated PoE 2 regex clause '{pat}' failed to compile: {e}"));
            let found = re.is_match(item_tooltip);
            if negated && found {
                return false;
            }
            if !negated && !found {
                return false;
            }
        }
        true
    }

    #[test]
    fn min_int_regex_matches_exact_boundaries() {
        for &threshold in &[10u32, 25, 28, 60, 80, 92, 100, 150, 200, 255] {
            let re_str = format!("^{}$", compile_min_int_regex(threshold));
            let re = RegexBuilder::new(&re_str).build().expect("valid int regex");
            for v in 0..=400u32 {
                let s = v.to_string();
                assert_eq!(
                    re.is_match(&s),
                    v >= threshold,
                    "threshold={threshold} regex={re_str} failed on v={v}"
                );
            }
        }
    }

    #[test]
    fn waystone_regex_compacts_tokens_enforces_250_limit_and_matches_real_tooltips() {
        let cat = builtin_catalog();

        // 1. Prefix/suffix compaction check
        let sel = WaystoneRegexSelection {
            avoid_mod_ids: vec![
                "extra_fire".into(),
                "extra_cold".into(),
                "extra_lightning".into(),
                "extra_chaos".into(),
                "ignited_ground".into(),
                "shocked_ground".into(),
                "chilled_ground".into(),
                "ele_pen".into(),
            ],
            want_mod_ids: vec!["rare_monsters".into()],
            min_iir: Some(80),
            min_pack_size: Some(25),
            min_waystone_chance: Some(200),
            ..Default::default()
        };
        let compiled = compile_waystone_regex(&cat, &sel);
        assert!(compiled.saved_chars >= 25, "expected significant compaction savings, got {}", compiled.saved_chars);
        assert!(compiled.regex.contains("extra ("));
        assert!(compiled.regex.contains(") ground"));
        assert!(!compiled.exceeds_limit);
        assert_eq!(compiled.char_count, compiled.regex.chars().count());

        // 2. Safeguard 1: Prove generated regex against FULL real PoE 2 Waystone item tooltips!
        let safe_juiced_waystone = "\
Item Class: Waystones
Rarity: Rare
Blighted Horizon
Waystone (Tier 15)
--------
Waystone Tier: 15
Revives Available: 2
Item Rarity: +92% (augmented)
Monster Pack Size: +28% (augmented)
Waystone Drop Chance: +210% (augmented)
--------
Item Level: 80
--------
Map has 42% increased number of Rare Monsters
32% increased Monster Movement Speed";

        let deadly_pen_waystone = "\
Item Class: Waystones
Rarity: Rare
Doomed Path
Waystone (Tier 15)
--------
Waystone Tier: 15
Item Rarity: +112% (augmented)
Monster Pack Size: +31% (augmented)
Waystone Drop Chance: +240% (augmented)
--------
Item Level: 80
--------
Map has 38% increased number of Rare Monsters
Monster Damage Penetrates 15% Elemental Resistances";

        let low_iir_waystone = "\
Item Class: Waystones
Rarity: Rare
Meek Trail
Waystone (Tier 15)
--------
Waystone Tier: 15
Item Rarity: +65% (augmented)
Monster Pack Size: +28% (augmented)
Waystone Drop Chance: +210% (augmented)
--------
Item Level: 80
--------
Map has 40% increased number of Rare Monsters";

        let ignited_ground_waystone = "\
Item Class: Waystones
Rarity: Rare
Scorched Path
Waystone (Tier 15)
--------
Waystone Tier: 15
Item Rarity: +95% (augmented)
Monster Pack Size: +29% (augmented)
Waystone Drop Chance: +220% (augmented)
--------
Item Level: 80
--------
Map has 35% increased number of Rare Monsters
Area has patches of Ignited Ground";

        assert!(
            poe2_stash_search_matches(&compiled.regex, safe_juiced_waystone),
            "Safe juiced T15 Waystone must match regex: {}",
            compiled.regex
        );
        assert!(
            !poe2_stash_search_matches(&compiled.regex, deadly_pen_waystone),
            "Penetration Waystone must be excluded by regex: {}",
            compiled.regex
        );
        assert!(
            !poe2_stash_search_matches(&compiled.regex, low_iir_waystone),
            "65% IIR Waystone must fail >=80% IIR filter: {}",
            compiled.regex
        );
        assert!(
            !poe2_stash_search_matches(&compiled.regex, ignited_ground_waystone),
            "Ignited Ground Waystone must be excluded by compacted ground group: {}",
            compiled.regex
        );

        // 3. Verify 250-char limit overflow detection
        let all_ids: Vec<String> = cat.mods.iter().map(|m| m.id.clone()).collect();
        let over = compile_waystone_regex(
            &cat,
            &WaystoneRegexSelection {
                avoid_mod_ids: all_ids,
                custom_exclude: "extra_long_custom_token_one|extra_long_custom_token_two".into(),
                min_iir: Some(85),
                min_pack_size: Some(25),
                min_waystone_chance: Some(185),
                ..Default::default()
            },
        );
        assert!(over.exceeds_limit);
        assert!(over.overage_chars > 0);
        assert!(over.warning.is_some());
    }

    #[test]
    fn detects_dangerous_waystone_mods_on_parsed_waystone() {
        let cat = builtin_catalog();
        let raw = "\
Item Class: Waystones
Rarity: Rare
Shattered Abyss
Waystone (Tier 15)
--------
Waystone Tier: 15
Revives Available: 1
Item Rarity: +104% (augmented)
Monster Pack Size: +30% (augmented)
Waystone Drop Chance: +255% (augmented)
--------
Item Level: 80
--------
Monster Damage Penetrates 15% Elemental Resistances
-12% maximum Player Resistances
Area has patches of Ignited Ground
Map has 40% increased number of Rare Monsters";

        let parsed = parse_full_poe2_item(raw, None).expect("parse waystone");
        let report = detect_dangerous_waystone_mods(&parsed, &cat);
        assert!(report.is_waystone);
        assert_eq!(report.deadly_count, 2);
        assert_eq!(report.caution_count, 1);
        assert_eq!(report.bonus_count, 1);
        assert_eq!(report.matches.len(), 4);
    }

    #[test]
    fn catalog_contains_zero_poe1_reflect_or_bench_junk() {
        let lower = BUILTIN_WAYSTONE_MODS_JSON.to_ascii_lowercase();
        assert!(!lower.contains("reflect"));
        assert!(!lower.contains("crafting bench"));
        assert!(!lower.contains("labyrinth"));
    }
}
