use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::clipboard::ParsedPoe2Item;
use crate::error::{AppError, AppResult};

const BUILTIN_WAYSTONE_MODS_JSON: &str = include_str!("../../../data/waystone_mods_poe2.json");
pub const POE2_STASH_SEARCH_MAX_CHARS: usize = 250;
pub const MAX_WAYSTONE_TOOLTIP_BYTES: usize = 64 * 1024;
const MAX_CUSTOM_FRAGMENT_CHARS: usize = 240;
const MAX_CUSTOM_NESTING_DEPTH: usize = 8;
const SAFE_REGEX_SIZE_LIMIT: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WaystoneTriState {
    #[default]
    Any,
    Only,
    Exclude,
}

impl WaystoneTriState {
    pub fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WaystoneRarityFilter {
    #[default]
    Any,
    Normal,
    Magic,
    Rare,
}

impl WaystoneRarityFilter {
    pub fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WaystoneWantMode {
    #[default]
    Any,
    All,
}

impl WaystoneWantMode {
    pub fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }
}

/// Additive Waystone filter fields persisted in SQLite v11 via `app_settings` sidecars
/// (`waystone_regex_preset_extra:<id>`) and flattened onto the camelCase wire contract.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct WaystoneExtra {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_tier: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tier: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_revives: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_revives: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_iir: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_pack_size: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_monster_rarity: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_monster_rarity: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_monster_effectiveness: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_monster_effectiveness: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_waystone_chance: Option<i32>,
    #[serde(skip_serializing_if = "WaystoneTriState::is_any")]
    pub corrupted: WaystoneTriState,
    #[serde(skip_serializing_if = "WaystoneTriState::is_any")]
    pub unidentified: WaystoneTriState,
    #[serde(skip_serializing_if = "WaystoneTriState::is_any")]
    pub delirious: WaystoneTriState,
    #[serde(skip_serializing_if = "WaystoneTriState::is_any")]
    pub overrun_by_abyss: WaystoneTriState,
    #[serde(skip_serializing_if = "WaystoneRarityFilter::is_any")]
    pub rarity: WaystoneRarityFilter,
    #[serde(skip_serializing_if = "WaystoneWantMode::is_any")]
    pub want_mode: WaystoneWantMode,
}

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
    #[serde(flatten, default)]
    pub extra: WaystoneExtra,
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
    /// `"current" | "legacy"`
    #[serde(default)]
    pub availability: Option<String>,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct WaystoneRegexSelection {
    pub avoid_mod_ids: Vec<String>,
    pub want_mod_ids: Vec<String>,
    pub custom_include: String,
    pub custom_exclude: String,
    pub min_iir: Option<i32>,
    pub min_pack_size: Option<i32>,
    pub min_waystone_chance: Option<i32>,
    #[serde(flatten)]
    pub extra: WaystoneExtra,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompiledWaystoneClause {
    /// `"avoid" | "want" | "props" | "status" | "custom"`
    pub section: String,
    pub key: String,
    pub text: String,
    pub pattern: String,
    pub negated: bool,
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneSectionCounts {
    pub avoid: usize,
    pub want: usize,
    pub props: usize,
    pub status: usize,
    pub custom: usize,
}

impl WaystoneSectionCounts {
    pub fn total(&self) -> usize {
        self.avoid + self.want + self.props + self.status + self.custom
    }

    fn add(&mut self, section: &str, count: usize) {
        match section {
            "avoid" => self.avoid += count,
            "want" => self.want += count,
            "props" => self.props += count,
            "status" => self.status += count,
            "custom" => self.custom += count,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneValidationError {
    pub field: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompiledWaystoneRegex {
    pub regex: String,
    pub char_count: usize,
    pub utf16_len: usize,
    pub max_chars: usize,
    pub exceeds_limit: bool,
    pub exceeds_utf16_limit: bool,
    pub overage_chars: usize,
    pub saved_chars: usize,
    pub avoid_clause: Option<String>,
    pub want_clause: Option<String>,
    pub numeric_clauses: Vec<String>,
    pub clauses: Vec<CompiledWaystoneClause>,
    pub section_counts: WaystoneSectionCounts,
    pub errors: Vec<WaystoneValidationError>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneClauseOutcome {
    pub section: String,
    pub key: String,
    pub label: String,
    pub text: String,
    pub pattern: String,
    pub negated: bool,
    pub passed: bool,
    pub matched_text: Option<String>,
    pub matched_line: Option<String>,
    pub line_number: Option<usize>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneTestResult {
    /// `"match" | "excluded" | "invalid"`
    pub status: String,
    pub query: String,
    pub summary: String,
    pub error: Option<String>,
    pub first_failure: Option<WaystoneClauseOutcome>,
    pub failures: Vec<WaystoneClauseOutcome>,
    pub clauses: Vec<WaystoneClauseOutcome>,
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
            .map_err(|e| {
                AppError::InvalidInput(format!("Invalid built-in waystone_mods_poe2.json: {e}"))
            })?;
        validate_catalog(&builtin).map_err(|msg| {
            AppError::InvalidInput(format!("Invalid built-in waystone catalog: {msg}"))
        })?;
        Ok(Self { data_dir, builtin })
    }

    /// Loads user override from `app_data_dir/data/waystone_mods_poe2.json` if valid,
    /// otherwise returns the embedded PoE 2 catalog. Always enforces `max_chars <= 250`.
    pub fn load_catalog(&self) -> WaystoneCatalog {
        let override_path = self.data_dir.join("waystone_mods_poe2.json");
        if override_path.is_file() {
            match std::fs::read_to_string(&override_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<WaystoneCatalog>(&raw).ok())
            {
                Some(mut parsed) if validate_catalog(&parsed).is_ok() => {
                    parsed.max_chars = effective_max_chars(parsed.max_chars);
                    return parsed;
                }
                _ => {
                    warn!(
                        "Ignoring invalid user override at {:?}; using built-in PoE 2 Waystone catalog.",
                        override_path
                    );
                }
            }
        }
        let mut builtin = self.builtin.clone();
        builtin.max_chars = effective_max_chars(builtin.max_chars);
        builtin
    }
}

pub fn effective_max_chars(catalog_max: usize) -> usize {
    if catalog_max == 0 {
        POE2_STASH_SEARCH_MAX_CHARS
    } else {
        catalog_max.min(POE2_STASH_SEARCH_MAX_CHARS)
    }
}

/// Validates a Waystone catalog (built-in or user override): checks non-empty mods, unique IDs,
/// valid safe regex tokens, consistent compact groups, and valid starter preset references.
pub fn validate_catalog(catalog: &WaystoneCatalog) -> Result<(), String> {
    if catalog.mods.is_empty() {
        return Err("Catalog must contain at least one modifier.".to_string());
    }
    let mut ids = HashSet::new();
    for m in &catalog.mods {
        let id = m.id.trim();
        if id.is_empty() {
            return Err("Modifier ID cannot be empty.".to_string());
        }
        if !ids.insert(id.to_string()) {
            return Err(format!("Duplicate modifier ID '{id}'."));
        }
        if m.regex_token.trim().is_empty() {
            return Err(format!("Modifier '{id}' has an empty regex token."));
        }
        validate_safe_regex_fragment(&m.regex_token)
            .map_err(|e| format!("Modifier '{id}' has invalid regex token: {e}"))?;
        if let Some(ref grp) = m.compact_group {
            if grp.trim().is_empty() || m.compact_part.as_deref().unwrap_or("").trim().is_empty() {
                return Err(format!(
                    "Modifier '{id}' has incomplete compact group metadata."
                ));
            }
        }
        for pat in &m.match_patterns {
            if pat.contains(".*") {
                RegexBuilder::new(pat)
                    .case_insensitive(true)
                    .size_limit(SAFE_REGEX_SIZE_LIMIT)
                    .build()
                    .map_err(|e| format!("Modifier '{id}' has invalid matchPattern '{pat}': {e}"))?;
            }
        }
    }

    let mut starter_ids = HashSet::new();
    for st in &catalog.starter_presets {
        if st.id.trim().is_empty() || !starter_ids.insert(st.id.clone()) {
            return Err(format!("Duplicate or empty starter preset ID '{}'.", st.id));
        }
        for id in st.avoid_mod_ids.iter().chain(st.want_mod_ids.iter()) {
            if !ids.contains(id.as_str()) {
                return Err(format!(
                    "Starter preset '{}' references unknown modifier '{id}'.",
                    st.id
                ));
            }
        }
    }
    Ok(())
}

/// Validates a regex fragment against the cross-engine safe subset (balanced delimiters, no quotes,
/// no control chars, no lookaround/backreferences/inline flags, bounded length & nesting, valid in Rust regex).
pub fn validate_safe_regex_fragment(fragment: &str) -> Result<(), String> {
    if fragment.is_empty() {
        return Err("Pattern cannot be empty.".to_string());
    }
    if fragment.chars().count() > MAX_CUSTOM_FRAGMENT_CHARS {
        return Err(format!(
            "Pattern exceeds {MAX_CUSTOM_FRAGMENT_CHARS} characters."
        ));
    }
    if fragment.contains('"') {
        return Err("Double quotes (\") cannot appear inside a search pattern.".to_string());
    }
    if fragment.chars().any(|c| c.is_control()) {
        return Err("Control characters are not allowed in search patterns.".to_string());
    }

    let chars: Vec<char> = fragment.chars().collect();
    let mut i = 0usize;
    let mut paren_depth = 0usize;
    let mut in_bracket = false;
    let mut in_brace = false;
    let mut brace_buf = String::new();

    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            if i + 1 >= chars.len() {
                return Err("Pattern ends with a trailing escape (\\).".to_string());
            }
            let next = chars[i + 1];
            if !in_bracket && next.is_ascii_digit() && next != '0' {
                return Err("Backreferences (\\1..\\9) are not supported.".to_string());
            }
            i += 2;
            continue;
        }
        if in_bracket {
            if c == ']' {
                in_bracket = false;
            }
            i += 1;
            continue;
        }
        if in_brace {
            if c == '}' {
                if !is_valid_quantifier_brace(&brace_buf) {
                    return Err(format!("Invalid quantifier '{{{brace_buf}}}' in pattern."));
                }
                brace_buf.clear();
                in_brace = false;
            } else {
                brace_buf.push(c);
            }
            i += 1;
            continue;
        }
        match c {
            '[' => {
                in_bracket = true;
                // Handle leading `]` or `^]` inside character class
                if i + 1 < chars.len() && chars[i + 1] == '^' {
                    i += 1;
                }
                if i + 1 < chars.len() && chars[i + 1] == ']' {
                    i += 1;
                }
            }
            ']' => return Err("Unmatched closing bracket ']'. ".trim().to_string()),
            '(' => {
                paren_depth += 1;
                if paren_depth > MAX_CUSTOM_NESTING_DEPTH {
                    return Err(format!(
                        "Pattern nesting exceeds {MAX_CUSTOM_NESTING_DEPTH} levels."
                    ));
                }
                if i + 1 < chars.len() && chars[i + 1] == '?' {
                    // Only `(?:...)` non-capturing groups are allowed in the shared safe subset
                    if !(i + 2 < chars.len() && chars[i + 2] == ':') {
                        return Err(
                            "Lookaround and inline regex flags (?= / ?! / ?i) are not supported."
                                .to_string(),
                        );
                    }
                }
            }
            ')' => {
                if paren_depth == 0 {
                    return Err("Unmatched closing parenthesis ')'.".to_string());
                }
                paren_depth -= 1;
            }
            '{' => {
                in_brace = true;
                brace_buf.clear();
            }
            '}' => return Err("Unmatched closing brace '}'.".to_string()),
            _ => {}
        }
        i += 1;
    }

    if in_bracket {
        return Err("Unclosed character class '['.".to_string());
    }
    if in_brace {
        return Err("Unclosed quantifier brace '{'.".to_string());
    }
    if paren_depth > 0 {
        return Err("Unclosed group '('.".to_string());
    }

    RegexBuilder::new(fragment)
        .case_insensitive(true)
        .size_limit(SAFE_REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| format!("Invalid regular expression: {e}"))?;

    Ok(())
}

fn is_valid_quantifier_brace(inner: &str) -> bool {
    if inner.is_empty() {
        return false;
    }
    let parts: Vec<&str> = inner.split(',').collect();
    match parts.as_slice() {
        [a] => !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()),
        [a, b] => {
            !a.is_empty()
                && a.chars().all(|c| c.is_ascii_digit())
                && b.chars().all(|c| c.is_ascii_digit())
                && (b.is_empty()
                    || a.parse::<u32>().ok().zip(b.parse::<u32>().ok()).is_some_and(|(x, y)| x <= y))
        }
        _ => false,
    }
}

/// Splits custom user exclude/include tokens on top-level `|`, `,`, `\n`, and `\r`,
/// keeping escaped separators, character classes `[...]`, groups `(...)`, and quantifier
/// braces `{2,4}` / `{3,}` completely intact.
pub fn split_custom_fragments(raw: &str, field_name: &str) -> Result<Vec<String>, String> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    if raw.contains('"') {
        return Err("Remove double quotes (\") — quotes are added automatically.".to_string());
    }
    if raw
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err("Control characters are not allowed in custom tokens.".to_string());
    }

    let chars: Vec<char> = raw.chars().collect();
    let mut fragments: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut i = 0usize;
    let mut paren_depth = 0usize;
    let mut in_bracket = false;
    let mut in_brace = false;
    let mut last_sep_char: Option<char> = None;

    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            if i + 1 >= chars.len() {
                return Err("Pattern ends with a trailing escape (\\).".to_string());
            }
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if in_bracket {
            cur.push(c);
            if c == ']' {
                in_bracket = false;
            }
            i += 1;
            continue;
        }
        if in_brace {
            cur.push(c);
            if c == '}' {
                in_brace = false;
            }
            i += 1;
            continue;
        }

        if paren_depth == 0 && matches!(c, '|' | ',' | '\n' | '\r') {
            let trimmed = cur.trim().to_string();
            if trimmed.is_empty() {
                if matches!(c, '|' | ',') {
                    return Err(format!(
                        "Empty token around '{c}' in {field_name}. Remove duplicate or leading separators."
                    ));
                }
            } else {
                fragments.push(trimmed);
            }
            cur.clear();
            last_sep_char = if matches!(c, '|' | ',') {
                Some(c)
            } else {
                None
            };
            i += 1;
            continue;
        }

        match c {
            '[' => {
                in_bracket = true;
                cur.push(c);
                if i + 1 < chars.len() && chars[i + 1] == '^' {
                    i += 1;
                    cur.push(chars[i]);
                }
                if i + 1 < chars.len() && chars[i + 1] == ']' {
                    i += 1;
                    cur.push(chars[i]);
                }
            }
            ']' => return Err("Unmatched closing bracket ']'.".to_string()),
            '(' => {
                paren_depth += 1;
                cur.push(c);
            }
            ')' => {
                if paren_depth == 0 {
                    return Err("Unmatched closing parenthesis ')'.".to_string());
                }
                paren_depth -= 1;
                cur.push(c);
            }
            '{' => {
                in_brace = true;
                cur.push(c);
            }
            '}' => return Err("Unmatched closing brace '}'.".to_string()),
            _ => cur.push(c),
        }
        if !c.is_whitespace() {
            last_sep_char = None;
        }
        i += 1;
    }

    if in_bracket {
        return Err("Unclosed character class '['.".to_string());
    }
    if in_brace {
        return Err("Unclosed quantifier brace '{'.".to_string());
    }
    if paren_depth > 0 {
        return Err("Unclosed group '('.".to_string());
    }

    let tail = cur.trim().to_string();
    if !tail.is_empty() {
        fragments.push(tail);
    } else if let Some(sep) = last_sep_char {
        return Err(format!(
            "Trailing separator '{sep}' in {field_name}. Remove it or finish the pattern."
        ));
    }

    for frag in &fragments {
        if frag.starts_with('!') {
            return Err(
                "Do not prefix custom tokens with '!'. Use Custom Exclude instead.".to_string(),
            );
        }
        validate_safe_regex_fragment(frag)?;
    }

    Ok(fragments)
}

/// Compiles a PoE 2 stash/vendor search regex string adhering strictly to PoE 2's 250-char limit.
pub fn compile_waystone_regex(
    catalog: &WaystoneCatalog,
    selection: &WaystoneRegexSelection,
) -> CompiledWaystoneRegex {
    compile_waystone_regex_for_locale(catalog, selection, None)
}

/// Compiles a PoE 2 `1.0` Waystone stash search regex with exact 7-property Min/Max/0 support,
/// tri-state statuses, rarity, Match ANY / Match ALL wanted modes, per-section character counts,
/// and cross-engine validation.
pub fn compile_waystone_regex_for_locale(
    catalog: &WaystoneCatalog,
    selection: &WaystoneRegexSelection,
    game_language: Option<&str>,
) -> CompiledWaystoneRegex {
    let max_chars = effective_max_chars(catalog.max_chars);
    let by_id: HashMap<&str, &WaystoneModDefinition> = catalog
        .mods
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect();

    let mut errors: Vec<WaystoneValidationError> = Vec::new();

    // 1. Validate mod IDs (unknown IDs, opposing sides, status contradictions)
    let mut avoid_ids: Vec<String> = Vec::new();
    let mut avoid_seen: HashSet<&str> = HashSet::new();
    let mut unknown_ids: Vec<String> = Vec::new();
    for id in &selection.avoid_mod_ids {
        if !avoid_seen.insert(id.as_str()) {
            continue;
        }
        if !by_id.contains_key(id.as_str()) {
            unknown_ids.push(id.clone());
        }
        avoid_ids.push(id.clone());
    }

    let mut want_ids: Vec<String> = Vec::new();
    let mut want_seen: HashSet<&str> = HashSet::new();
    for id in &selection.want_mod_ids {
        if !want_seen.insert(id.as_str()) {
            continue;
        }
        if !by_id.contains_key(id.as_str()) && !unknown_ids.contains(id) {
            unknown_ids.push(id.clone());
        }
        want_ids.push(id.clone());
    }

    if !unknown_ids.is_empty() {
        errors.push(WaystoneValidationError {
            field: "mods".to_string(),
            message: format!(
                "Selection contains unrecognized modifier(s): {}. Remove them or update your catalog before copying.",
                unknown_ids.join(", ")
            ),
        });
    }

    let overlapping: Vec<&String> = avoid_ids
        .iter()
        .filter(|id| want_seen.contains(id.as_str()))
        .collect();
    if !overlapping.is_empty() {
        let names: Vec<&str> = overlapping
            .iter()
            .map(|id| by_id.get(id.as_str()).map(|d| d.label.as_str()).unwrap_or(id.as_str()))
            .collect();
        errors.push(WaystoneValidationError {
            field: "mods".to_string(),
            message: format!(
                "Modifier cannot be both avoided and wanted: {}.",
                names.join(", ")
            ),
        });
    }

    if selection.extra.overrun_by_abyss == WaystoneTriState::Exclude
        && want_seen.contains("overrun_abyssal")
    {
        errors.push(WaystoneValidationError {
            field: "overrunByAbyss".to_string(),
            message: "Cannot both want 'Overrun by the Abyssal' and set Overrun by Abyss to Exclude.".to_string(),
        });
    }
    if selection.extra.overrun_by_abyss == WaystoneTriState::Only
        && avoid_seen.contains("overrun_abyssal")
    {
        errors.push(WaystoneValidationError {
            field: "overrunByAbyss".to_string(),
            message: "Cannot both avoid 'Overrun by the Abyssal' and set Overrun by Abyss to Only.".to_string(),
        });
    }

    // 2. Validate custom fragments
    let custom_exclude_frags = match split_custom_fragments(&selection.custom_exclude, "Custom Exclude") {
        Ok(v) => v,
        Err(msg) => {
            errors.push(WaystoneValidationError {
                field: "customExclude".to_string(),
                message: msg,
            });
            Vec::new()
        }
    };
    let custom_include_frags = match split_custom_fragments(&selection.custom_include, "Custom Include") {
        Ok(v) => v,
        Err(msg) => {
            errors.push(WaystoneValidationError {
                field: "customInclude".to_string(),
                message: msg,
            });
            Vec::new()
        }
    };

    // 3. Validate all 7 numeric property pairs strictly BEFORE converting to unsigned
    validate_bound_pair("tier", "Waystone Tier", selection.extra.min_tier, selection.extra.max_tier, 1, 16, &mut errors);
    validate_bound_pair("revives", "Revives Available", selection.extra.min_revives, selection.extra.max_revives, 0, 6, &mut errors);
    validate_bound_pair("iir", "Item Rarity %", selection.min_iir, selection.extra.max_iir, 0, 999, &mut errors);
    validate_bound_pair("packSize", "Pack Size %", selection.min_pack_size, selection.extra.max_pack_size, 0, 999, &mut errors);
    validate_bound_pair("monsterRarity", "Monster Rarity %", selection.extra.min_monster_rarity, selection.extra.max_monster_rarity, 0, 999, &mut errors);
    validate_bound_pair("monsterEffectiveness", "Monster Effectiveness %", selection.extra.min_monster_effectiveness, selection.extra.max_monster_effectiveness, 0, 999, &mut errors);
    validate_bound_pair("waystoneChance", "Waystone Drop Chance %", selection.min_waystone_chance, selection.extra.max_waystone_chance, 0, 999, &mut errors);

    if !errors.is_empty() {
        return CompiledWaystoneRegex {
            regex: String::new(),
            char_count: 0,
            utf16_len: 0,
            max_chars,
            exceeds_limit: false,
            exceeds_utf16_limit: false,
            overage_chars: 0,
            saved_chars: 0,
            avoid_clause: None,
            want_clause: None,
            numeric_clauses: Vec::new(),
            clauses: Vec::new(),
            section_counts: WaystoneSectionCounts::default(),
            errors,
            warning: None,
        };
    }

    // 4. Compile Avoid, Want, Properties, Statuses in deterministic order with exact per-section counts
    let mut clauses: Vec<CompiledWaystoneClause> = Vec::new();
    let mut section_counts = WaystoneSectionCounts::default();
    let mut total_saved_chars = 0usize;

    let push_clause = |clauses: &mut Vec<CompiledWaystoneClause>,
                       counts: &mut WaystoneSectionCounts,
                       clause: CompiledWaystoneClause,
                       extra_alt_sections: Option<&[(usize, &str)]>| {
        let leading_space = usize::from(!clauses.is_empty());
        if let Some(alt_spans) = extra_alt_sections {
            // Overhead (`leading_space` + `!` if negated + `""`) belongs to clause owner
            let overhead = leading_space + usize::from(clause.negated) + 2;
            counts.add(&clause.section, overhead);
            for (idx, &(len, sec)) in alt_spans.iter().enumerate() {
                let pipe_cost = usize::from(idx > 0);
                counts.add(sec, pipe_cost + len);
            }
        } else {
            counts.add(&clause.section, leading_space + clause.text.chars().count());
        }
        clauses.push(clause);
    };

    // 4a. Avoid clause (catalog + customExclude combined into one `!"..."`, no compaction across boundary)
    let (avoid_cat_tokens, avoid_saved) = collect_and_compact_catalog_tokens(&avoid_ids, &by_id);
    total_saved_chars += avoid_saved;
    let avoid_custom_tokens = dedupe_tokens_against(&custom_exclude_frags, &avoid_cat_tokens);

    let avoid_clause = if !avoid_cat_tokens.is_empty() || !avoid_custom_tokens.is_empty() {
        let mut spans: Vec<(usize, &str)> = Vec::new();
        let mut parts: Vec<&str> = Vec::new();
        for tok in &avoid_cat_tokens {
            parts.push(tok.as_str());
            spans.push((tok.chars().count(), "avoid"));
        }
        for tok in &avoid_custom_tokens {
            parts.push(tok.as_str());
            spans.push((tok.chars().count(), "custom"));
        }
        let pattern = parts.join("|");
        let text = format!("!\"{pattern}\"");
        let owner = if avoid_cat_tokens.is_empty() {
            "custom"
        } else {
            "avoid"
        };
        let label = if avoid_cat_tokens.is_empty() {
            "Custom Exclude".to_string()
        } else if avoid_custom_tokens.is_empty() {
            "Avoided Modifiers".to_string()
        } else {
            "Avoided Modifiers & Custom Exclude".to_string()
        };
        let clause = CompiledWaystoneClause {
            section: owner.to_string(),
            key: "avoid".to_string(),
            text: text.clone(),
            pattern,
            negated: true,
            label,
        };
        push_clause(&mut clauses, &mut section_counts, clause, Some(&spans));
        Some(text)
    } else {
        None
    };

    // 4b. Want clause(s): Match ANY (`"a|b"`) vs Match ALL (`"a" "b"` with no cross-term grouping/subsumption)
    let want_clause = match selection.extra.want_mode {
        WaystoneWantMode::Any => {
            let (want_cat_tokens, want_saved) = collect_and_compact_catalog_tokens(&want_ids, &by_id);
            total_saved_chars += want_saved;
            let want_custom_tokens = dedupe_tokens_against(&custom_include_frags, &want_cat_tokens);

            if !want_cat_tokens.is_empty() || !want_custom_tokens.is_empty() {
                let mut spans: Vec<(usize, &str)> = Vec::new();
                let mut parts: Vec<&str> = Vec::new();
                for tok in &want_cat_tokens {
                    parts.push(tok.as_str());
                    spans.push((tok.chars().count(), "want"));
                }
                for tok in &want_custom_tokens {
                    parts.push(tok.as_str());
                    spans.push((tok.chars().count(), "custom"));
                }
                let pattern = parts.join("|");
                let text = format!("\"{pattern}\"");
                let owner = if want_cat_tokens.is_empty() {
                    "custom"
                } else {
                    "want"
                };
                let label = if want_cat_tokens.is_empty() {
                    "Custom Include".to_string()
                } else if want_custom_tokens.is_empty() {
                    "Wanted Modifiers (Any)".to_string()
                } else {
                    "Wanted Modifiers & Custom Include (Any)".to_string()
                };
                let clause = CompiledWaystoneClause {
                    section: owner.to_string(),
                    key: "want".to_string(),
                    text: text.clone(),
                    pattern,
                    negated: false,
                    label,
                };
                push_clause(&mut clauses, &mut section_counts, clause, Some(&spans));
                Some(text)
            } else {
                None
            }
        }
        WaystoneWantMode::All => {
            let mut want_texts: Vec<String> = Vec::new();
            let mut seen_exact: HashSet<String> = HashSet::new();
            let mut seen_plain_lower: HashSet<String> = HashSet::new();

            for id in &want_ids {
                let Some(def) = by_id.get(id.as_str()) else {
                    continue;
                };
                let tok = def.regex_token.trim().to_string();
                if tok.is_empty() || !insert_dedupe_key(&tok, &mut seen_exact, &mut seen_plain_lower) {
                    continue;
                }
                let text = format!("\"{tok}\"");
                want_texts.push(text.clone());
                push_clause(
                    &mut clauses,
                    &mut section_counts,
                    CompiledWaystoneClause {
                        section: "want".to_string(),
                        key: format!("want:{id}"),
                        text,
                        pattern: tok,
                        negated: false,
                        label: format!("Want: {}", def.label),
                    },
                    None,
                );
            }

            for (idx, frag) in custom_include_frags.iter().enumerate() {
                if !insert_dedupe_key(frag, &mut seen_exact, &mut seen_plain_lower) {
                    continue;
                }
                let text = format!("\"{frag}\"");
                want_texts.push(text.clone());
                push_clause(
                    &mut clauses,
                    &mut section_counts,
                    CompiledWaystoneClause {
                        section: "custom".to_string(),
                        key: format!("custom_include:{idx}"),
                        text,
                        pattern: frag.clone(),
                        negated: false,
                        label: format!("Custom Include: {frag}"),
                    },
                    None,
                );
            }

            if want_texts.is_empty() {
                None
            } else {
                Some(want_texts.join(" "))
            }
        }
    };

    // 4c. Property clauses (exact 7-property order)
    let mut numeric_clauses: Vec<String> = Vec::new();

    // 1. Waystone Tier (1..=16)
    if selection.extra.min_tier.is_some() || selection.extra.max_tier.is_some() {
        let lo = selection.extra.min_tier.unwrap_or(1) as u32;
        let hi = selection.extra.max_tier.unwrap_or(16) as u32;
        let r = group_if_top_level_alt(&compile_int_range_regex(lo, Some(hi)));
        let pattern = format!(r"waystone( tier: | \(tier ){r}\b");
        let text = format!("\"{pattern}\"");
        let label = format_prop_label("Waystone Tier", selection.extra.min_tier, selection.extra.max_tier, "");
        numeric_clauses.push(text.clone());
        push_clause(
            &mut clauses,
            &mut section_counts,
            CompiledWaystoneClause {
                section: "props".to_string(),
                key: "tier".to_string(),
                text,
                pattern,
                negated: false,
                label,
            },
            None,
        );
    }

    // 2. Revives Available (0..=6; printed zero!)
    if selection.extra.min_revives.is_some() || selection.extra.max_revives.is_some() {
        let is_zero_all_noop =
            selection.extra.min_revives == Some(0) && selection.extra.max_revives.is_none();
        if !is_zero_all_noop {
            let lo = selection.extra.min_revives.unwrap_or(0) as u32;
            let hi = match selection.extra.max_revives {
                Some(m) => m as u32,
                None => 9, // open upper floor 1..=6 -> [1-9]..[6-9]
            };
            let r = group_if_top_level_alt(&compile_int_range_regex(lo, Some(hi)));
            let pattern = format!("revives available: {r}");
            let text = format!("\"{pattern}\"");
            let label = format_prop_label("Revives Available", selection.extra.min_revives, selection.extra.max_revives, "");
            numeric_clauses.push(text.clone());
            push_clause(
                &mut clauses,
                &mut section_counts,
                CompiledWaystoneClause {
                    section: "props".to_string(),
                    key: "revives".to_string(),
                    text,
                    pattern,
                    negated: false,
                    label,
                },
                None,
            );
        }
    }

    // 3..7. Five omitted-when-zero percentage properties
    type PercentPropSpec<'a> = (&'a str, &'a str, &'a str, Option<i32>, Option<i32>);
    let percent_specs: [PercentPropSpec<'_>; 5] = [
        ("iir", "Item Rarity", "item rarity: ", selection.min_iir, selection.extra.max_iir),
        (
            "packSize",
            "Pack Size",
            r"(^|\n)(monster )?pack size: ",
            selection.min_pack_size,
            selection.extra.max_pack_size,
        ),
        (
            "monsterRarity",
            "Monster Rarity",
            "monster rarity: ",
            selection.extra.min_monster_rarity,
            selection.extra.max_monster_rarity,
        ),
        (
            "monsterEffectiveness",
            "Monster Effectiveness",
            "monster effectiveness: ",
            selection.extra.min_monster_effectiveness,
            selection.extra.max_monster_effectiveness,
        ),
        (
            "waystoneChance",
            "Waystone Drop Chance",
            "waystone drop chance: ",
            selection.min_waystone_chance,
            selection.extra.max_waystone_chance,
        ),
    ];

    for (key, display_name, label_pat, min_v, max_v) in percent_specs {
        if let Some((pattern, negated)) = compile_omitted_zero_percent_clause(label_pat, min_v, max_v) {
            let text = if negated {
                format!("!\"{pattern}\"")
            } else {
                format!("\"{pattern}\"")
            };
            let label = format_prop_label(display_name, min_v, max_v, "%");
            numeric_clauses.push(text.clone());
            push_clause(
                &mut clauses,
                &mut section_counts,
                CompiledWaystoneClause {
                    section: "props".to_string(),
                    key: key.to_string(),
                    text,
                    pattern,
                    negated,
                    label,
                },
                None,
            );
        }
    }

    // 4d. Status clauses (Corrupted, Unidentified, Delirious, Overrun by Abyss, Rarity)
    let tri_specs: [(&str, &str, &str, WaystoneTriState); 4] = [
        ("corrupted", "Corrupted", r"(^|\n)corrupted(\n|$)", selection.extra.corrupted),
        ("unidentified", "Unidentified", r"(^|\n)unidentified(\n|$)", selection.extra.unidentified),
        (
            "delirious",
            "Delirious",
            r"players in (area|map) are \d+% delirious\b",
            selection.extra.delirious,
        ),
        (
            "overrunByAbyss",
            "Overrun by Abyss",
            r"overrun by (the )?abyss(al)?\b",
            selection.extra.overrun_by_abyss,
        ),
    ];
    for (key, name, pat, state) in tri_specs {
        match state {
            WaystoneTriState::Any => {}
            WaystoneTriState::Only => {
                let text = format!("\"{pat}\"");
                push_clause(
                    &mut clauses,
                    &mut section_counts,
                    CompiledWaystoneClause {
                        section: "status".to_string(),
                        key: key.to_string(),
                        text,
                        pattern: pat.to_string(),
                        negated: false,
                        label: format!("Status: {name} Only"),
                    },
                    None,
                );
            }
            WaystoneTriState::Exclude => {
                let text = format!("!\"{pat}\"");
                push_clause(
                    &mut clauses,
                    &mut section_counts,
                    CompiledWaystoneClause {
                        section: "status".to_string(),
                        key: key.to_string(),
                        text,
                        pattern: pat.to_string(),
                        negated: true,
                        label: format!("Status: Exclude {name}"),
                    },
                    None,
                );
            }
        }
    }

    if let Some((rarity_pat, rarity_name)) = match selection.extra.rarity {
        WaystoneRarityFilter::Any => None,
        WaystoneRarityFilter::Normal => Some((r"(^|\n)rarity: normal(\n|$)", "Normal")),
        WaystoneRarityFilter::Magic => Some((r"(^|\n)rarity: magic(\n|$)", "Magic")),
        WaystoneRarityFilter::Rare => Some((r"(^|\n)rarity: rare(\n|$)", "Rare")),
    } {
        let text = format!("\"{rarity_pat}\"");
        push_clause(
            &mut clauses,
            &mut section_counts,
            CompiledWaystoneClause {
                section: "status".to_string(),
                key: "rarity".to_string(),
                text,
                pattern: rarity_pat.to_string(),
                negated: false,
                label: format!("Rarity: {rarity_name}"),
            },
            None,
        );
    }

    let regex = clauses
        .iter()
        .map(|c| c.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let char_count = regex.chars().count();
    let utf16_len = regex.encode_utf16().count();
    debug_assert_eq!(section_counts.total(), char_count);

    let exceeds_limit = char_count > max_chars;
    let exceeds_utf16_limit = utf16_len > max_chars;
    let overage_chars = char_count.saturating_sub(max_chars);

    let non_english_locale = game_language
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("auto") && !l.eq_ignore_ascii_case("en"));

    let mut warnings: Vec<String> = Vec::new();
    if exceeds_limit {
        warnings.push(format!(
            "Exceeds PoE 2's {max_chars}-character stash search limit by {overage_chars} chars — remove a few mods or shorten custom tokens."
        ));
    } else if exceeds_utf16_limit {
        let utf16_over = utf16_len.saturating_sub(max_chars);
        warnings.push(format!(
            "Exceeds PoE 2's {max_chars}-unit text limit by {utf16_over} units due to extended characters — shorten custom tokens before copying."
        ));
    }
    if let Some(lang) = non_english_locale {
        if !regex.is_empty() {
            warnings.push(format!(
                "Stash search terms are currently in English and will not match localized tooltips when PoE 2 runs in '{lang}'."
            ));
        }
    }
    let warning = if warnings.is_empty() {
        None
    } else {
        Some(warnings.join(" "))
    };

    CompiledWaystoneRegex {
        regex,
        char_count,
        utf16_len,
        max_chars,
        exceeds_limit,
        exceeds_utf16_limit,
        overage_chars,
        saved_chars: total_saved_chars,
        avoid_clause,
        want_clause,
        numeric_clauses,
        clauses,
        section_counts,
        errors,
        warning,
    }
}

fn validate_bound_pair(
    field: &str,
    label: &str,
    min_val: Option<i32>,
    max_val: Option<i32>,
    domain_min: i32,
    domain_max: i32,
    errors: &mut Vec<WaystoneValidationError>,
) {
    if let Some(v) = min_val {
        if v < domain_min || v > domain_max {
            errors.push(WaystoneValidationError {
                field: format!("{field}Min"),
                message: format!("{label} Min must be between {domain_min} and {domain_max}."),
            });
        }
    }
    if let Some(v) = max_val {
        if v < domain_min || v > domain_max {
            errors.push(WaystoneValidationError {
                field: format!("{field}Max"),
                message: format!("{label} Max must be between {domain_min} and {domain_max}."),
            });
        }
    }
    if let (Some(lo), Some(hi)) = (min_val, max_val) {
        if lo > hi {
            errors.push(WaystoneValidationError {
                field: field.to_string(),
                message: format!("{label} Min ({lo}) cannot exceed Max ({hi})."),
            });
        }
    }
}

fn format_prop_label(name: &str, min_val: Option<i32>, max_val: Option<i32>, unit: &str) -> String {
    match (min_val, max_val) {
        (Some(lo), Some(hi)) if lo == hi => format!("{name} = {lo}{unit}"),
        (Some(lo), Some(hi)) => format!("{name} {lo}–{hi}{unit}"),
        (Some(lo), None) => format!("{name} ≥ {lo}{unit}"),
        (None, Some(hi)) => format!("{name} ≤ {hi}{unit}"),
        (None, None) => name.to_string(),
    }
}

fn compile_omitted_zero_percent_clause(
    label_pat: &str,
    min_val: Option<i32>,
    max_val: Option<i32>,
) -> Option<(String, bool)> {
    match (min_val, max_val) {
        (None, None) => None,
        (Some(0), None) => None,
        (Some(lo), hi) if lo > 0 => {
            let r = group_if_top_level_alt(&compile_int_range_regex(lo as u32, hi.map(|h| h as u32)));
            Some((format!(r"{label_pat}\+{r}%"), false))
        }
        (None | Some(0), Some(0)) => {
            // Negated positive digit prefix (NO `%` suffix) excludes >= +1% while matching absent 0% and +0%
            Some((format!(r"{label_pat}\+[1-9]"), true))
        }
        (None | Some(0), Some(m)) if m > 0 => {
            // Negated upper bound >= (m + 1)%
            let r = group_if_top_level_alt(&compile_int_range_regex((m + 1) as u32, None));
            Some((format!(r"{label_pat}\+{r}%"), true))
        }
        _ => None,
    }
}

/// Exact minimal-length unsigned decimal integer range regex compiler.
/// Domain: canonical unsigned ASCII decimal strings (`"0"`, `"1"`, ..., no leading zeros).
/// `hi == None` represents infinity (`[lo, ∞)`).
pub fn compile_int_range_regex(lo: u32, hi: Option<u32>) -> String {
    match hi {
        None => compile_open_upper_range(lo),
        Some(h) => {
            if lo > h {
                return String::new();
            }
            let w_lo = decimal_width(lo);
            let w_hi = decimal_width(h);
            let mut alts: Vec<String> = Vec::new();
            for w in w_lo..=w_hi {
                let block_min: u64 = if w == 1 {
                    0
                } else {
                    10u64.pow((w - 1) as u32)
                };
                let block_max: u64 = 10u64.pow(w as u32) - 1;
                let seg_lo = (lo as u64).max(block_min) as u32;
                let seg_hi = (h as u64).min(block_max) as u32;
                alts.extend(compile_fixed_width(seg_lo, seg_hi, w));
            }
            alts.join("|")
        }
    }
}

fn compile_open_upper_range(lo: u32) -> String {
    if lo == 0 {
        return r"\d+".to_string();
    }
    if lo == 1 {
        return r"[1-9]\d*".to_string();
    }
    let w = decimal_width(lo);
    let pow_lo = 10u64.pow((w - 1) as u32);
    if lo as u64 == pow_lo {
        // Exact power of ten (>= 10, >= 100, >= 1000, ...): every canonical integer of width >= w qualifies!
        return format!(r"\d{{{w},}}");
    }
    let max_same_width = (10u64.pow(w as u32) - 1) as u32;
    let mut alts = compile_fixed_width(lo, max_same_width, w);
    alts.push(format!(r"\d{{{},}}", w + 1));
    alts.join("|")
}

fn decimal_width(n: u32) -> usize {
    if n < 10 {
        1
    } else if n < 100 {
        2
    } else if n < 1_000 {
        3
    } else if n < 10_000 {
        4
    } else {
        n.to_string().len()
    }
}

/// Recursively compiles an exact-width zero-padded decimal range `lo..=hi` (`0 <= lo <= hi < 10^width`).
fn compile_fixed_width(lo: u32, hi: u32, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    if width == 1 {
        return vec![format_digit_class(lo as u8, hi as u8)];
    }
    let pow10 = 10u64.pow((width - 1) as u32) as u32;
    let full_hi = (pow10 as u64 * 10 - 1) as u32;
    if lo == 0 && hi == full_hi {
        return vec![format_digit_run(width)];
    }

    let d_lo = (lo / pow10) as u8;
    let d_hi = (hi / pow10) as u8;

    // Collect (d_start, d_end, sub_alts) merging consecutive leading digits with identical suffix languages
    let mut merged: Vec<(u8, u8, Vec<String>)> = Vec::new();
    for d in d_lo..=d_hi {
        let sub_lo = if d == d_lo { lo % pow10 } else { 0 };
        let sub_hi = if d == d_hi { hi % pow10 } else { pow10 - 1 };
        let sub_alts = compile_fixed_width(sub_lo, sub_hi, width - 1);
        if let Some(last) = merged.last_mut() {
            if last.1 + 1 == d && last.2 == sub_alts {
                last.1 = d;
                continue;
            }
        }
        merged.push((d, d, sub_alts));
    }

    let mut out: Vec<String> = Vec::new();
    for (d_start, d_end, sub_alts) in merged {
        let head = format_digit_class(d_start, d_end);
        if sub_alts.len() == 1 {
            out.push(format!("{head}{}", sub_alts[0]));
        } else {
            let factored = format!("{head}({})", sub_alts.join("|"));
            let unfactored_vec: Vec<String> = sub_alts.iter().map(|s| format!("{head}{s}")).collect();
            let unfactored_joined = unfactored_vec.join("|");
            // Choose shortest correct serialization, then ordinal string order
            if (factored.len(), factored.as_str())
                <= (unfactored_joined.len(), unfactored_joined.as_str())
            {
                out.push(factored);
            } else {
                out.extend(unfactored_vec);
            }
        }
    }
    out
}

fn format_digit_class(lo: u8, hi: u8) -> String {
    if lo == hi {
        lo.to_string()
    } else if lo == 0 && hi == 9 {
        r"\d".to_string()
    } else if hi == lo + 1 {
        format!("[{lo}{hi}]")
    } else {
        format!("[{lo}-{hi}]")
    }
}

fn format_digit_run(k: usize) -> String {
    match k {
        0 => String::new(),
        1 => r"\d".to_string(),
        2 => r"\d\d".to_string(),
        n => format!(r"\d{{{n}}}"),
    }
}

/// Wraps `pattern` in `(...)` only when it contains a top-level `|` alternation.
pub fn group_if_top_level_alt(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut in_bracket = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if in_bracket {
            if c == ']' {
                in_bracket = false;
            }
            i += 1;
            continue;
        }
        match c {
            '[' => in_bracket = true,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '|' if depth == 0 => return format!("({pattern})"),
            _ => {}
        }
        i += 1;
    }
    pattern.to_string()
}

/// Legacy compatibility helper: compiles `>= min_val` using the unified range compiler.
pub fn compile_min_int_regex(min_val: u32) -> String {
    group_if_top_level_alt(&compile_int_range_regex(min_val.max(1), None))
}

struct CompactGroupBucket {
    prefix: String,
    suffix: String,
    items: Vec<(String, String)>,
}

fn is_regex_meta_token(tok: &str) -> bool {
    tok.contains(['(', ')', '|', '[', ']', '\\', '.', '*', '+', '?', '^', '$', '{', '}'])
}

fn insert_dedupe_key(
    tok: &str,
    seen_exact: &mut HashSet<String>,
    seen_plain_lower: &mut HashSet<String>,
) -> bool {
    if is_regex_meta_token(tok) {
        seen_exact.insert(tok.to_string())
    } else {
        seen_plain_lower.insert(tok.to_ascii_lowercase())
    }
}

fn collect_and_compact_catalog_tokens(
    mod_ids: &[String],
    by_id: &HashMap<&str, &WaystoneModDefinition>,
) -> (Vec<String>, usize) {
    let mut ungrouped: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, CompactGroupBucket> = BTreeMap::new();

    for id in mod_ids {
        let Some(def) = by_id.get(id.as_str()) else {
            continue;
        };
        let raw_tok = def.regex_token.trim().to_string();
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

    let mut saved_chars = 0usize;
    let mut tokens: Vec<String> = Vec::new();

    // BTreeMap guarantees deterministic ordinal group-key order
    for (_, bucket) in groups {
        let CompactGroupBucket {
            prefix,
            suffix,
            items,
        } = bucket;
        if items.len() >= 2 {
            // Verify language equivalence (`prefix + part + suffix == raw_tok`) before compacting
            let equivalent = items
                .iter()
                .all(|(part, raw)| format!("{prefix}{part}{suffix}").eq_ignore_ascii_case(raw));
            let raw_len: usize = items.iter().map(|(_, r)| r.chars().count()).sum::<usize>()
                + items.len().saturating_sub(1);
            let parts: Vec<&str> = items.iter().map(|(p, _)| p.as_str()).collect();
            let compacted = format!("{prefix}({}){suffix}", parts.join("|"));
            let comp_len = compacted.chars().count();
            if equivalent && comp_len < raw_len {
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

    // Deduplicate: ASCII case-insensitive for plain literals, exact code points for regex tokens
    let mut deduped: Vec<String> = Vec::new();
    let mut seen_exact: HashSet<String> = HashSet::new();
    let mut seen_plain_lower: HashSet<String> = HashSet::new();
    for tok in tokens {
        if insert_dedupe_key(&tok, &mut seen_exact, &mut seen_plain_lower) {
            deduped.push(tok);
        }
    }

    // Subsumption pruning ONLY among proven plain literals within the same OR
    let plain_tokens: Vec<String> = deduped
        .iter()
        .filter(|t| !is_regex_meta_token(t))
        .map(|t| t.to_ascii_lowercase())
        .collect();

    let mut final_tokens = Vec::with_capacity(deduped.len());
    for tok in deduped {
        let is_plain = !is_regex_meta_token(&tok);
        let low = tok.to_ascii_lowercase();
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

fn dedupe_tokens_against(custom_frags: &[String], existing_catalog: &[String]) -> Vec<String> {
    let mut seen_exact: HashSet<String> = HashSet::new();
    let mut seen_plain_lower: HashSet<String> = HashSet::new();
    for tok in existing_catalog {
        insert_dedupe_key(tok, &mut seen_exact, &mut seen_plain_lower);
    }
    let mut out: Vec<String> = Vec::new();
    for frag in custom_frags {
        if insert_dedupe_key(frag, &mut seen_exact, &mut seen_plain_lower) {
            out.push(frag.clone());
        }
    }
    out
}

/// Independently tokenizes a rendered PoE 2 stash search query (`!"..."`, `"..."`, `!tok`, `tok`),
/// rejecting unterminated quotes, stray `!`, or malformed quoting.
pub fn tokenize_stash_search_query(query: &str) -> Result<Vec<(bool, String, String)>, String> {
    let chars: Vec<char> = query.chars().collect();
    let mut i = 0usize;
    let mut out: Vec<(bool, String, String)> = Vec::new();

    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start_clause = i;
        let negated = if chars[i] == '!' {
            i += 1;
            true
        } else {
            false
        };
        if i >= chars.len() || chars[i].is_whitespace() {
            return Err("Dangling '!' without a search term.".to_string());
        }
        if chars[i] == '"' {
            i += 1;
            let start_pat = i;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '"' {
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err("Unterminated quote (\") in search query.".to_string());
            }
            let pat: String = chars[start_pat..i].iter().collect();
            i += 1; // consume closing quote
            if i < chars.len() && !chars[i].is_whitespace() {
                return Err("Expected space after closing quote (\") in search query.".to_string());
            }
            if pat.is_empty() {
                return Err("Empty quoted term (\"\") in search query.".to_string());
            }
            let raw_text: String = chars[start_clause..i].iter().collect();
            out.push((negated, pat, raw_text));
        } else {
            let start_pat = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                if chars[i] == '"' {
                    return Err("Unexpected quote (\") inside bare search term.".to_string());
                }
                i += 1;
            }
            let pat: String = chars[start_pat..i].iter().collect();
            let raw_text: String = chars[start_clause..i].iter().collect();
            out.push((negated, pat, raw_text));
        }
    }

    Ok(out)
}

pub fn normalize_waystone_tooltip(raw: &str) -> Result<String, String> {
    if raw.len() > MAX_WAYSTONE_TOOLTIP_BYTES {
        return Err("Pasted text is too large (max 64 KiB). Paste a single Waystone item tooltip.".to_string());
    }
    let cleaned = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err("Paste a Path of Exile 2 Waystone (Ctrl+C in game) or pick an example.".to_string());
    }

    let lines: Vec<&str> = trimmed.lines().map(str::trim).collect();
    let has_waystone_class = lines.iter().any(|l| {
        let low = l.to_ascii_lowercase();
        low == "item class: waystones"
            || low.starts_with("waystone tier:")
            || low.starts_with("waystone (tier ")
    });
    let is_other_class = lines.iter().any(|l| {
        let low = l.to_ascii_lowercase();
        low.starts_with("item class:") && low != "item class: waystones"
    });
    if is_other_class || !has_waystone_class {
        return Err("This does not look like a Path of Exile 2 Waystone tooltip. Copy a Waystone with Ctrl+C in game.".to_string());
    }
    Ok(trimmed.to_string())
}

/// Evaluates a `WaystoneRegexSelection` against a raw Waystone tooltip by compiling identically,
/// independently tokenizing the rendered query, asserting agreement with compiler metadata, and
/// checking every clause with exact PoE 2 stash-search `AND` + `!"..."` `NOT` semantics.
pub fn evaluate_waystone_tooltip(
    catalog: &WaystoneCatalog,
    selection: &WaystoneRegexSelection,
    tooltip_raw: &str,
    game_language: Option<&str>,
) -> WaystoneTestResult {
    let compiled = compile_waystone_regex_for_locale(catalog, selection, game_language);
    if !compiled.errors.is_empty() {
        return WaystoneTestResult {
            status: "invalid".to_string(),
            query: String::new(),
            summary: "Fix invalid filter fields before testing.".to_string(),
            error: Some(compiled.errors[0].message.clone()),
            first_failure: None,
            failures: Vec::new(),
            clauses: Vec::new(),
        };
    }
    if compiled.exceeds_limit || compiled.exceeds_utf16_limit {
        return WaystoneTestResult {
            status: "invalid".to_string(),
            query: compiled.regex,
            summary: "Search exceeds PoE 2's 250-character limit.".to_string(),
            error: compiled.warning.or_else(|| {
                Some(format!(
                    "Search exceeds PoE 2's {} character limit.",
                    compiled.max_chars
                ))
            }),
            first_failure: None,
            failures: Vec::new(),
            clauses: Vec::new(),
        };
    }

    let normalized = match normalize_waystone_tooltip(tooltip_raw) {
        Ok(t) => t,
        Err(msg) => {
            return WaystoneTestResult {
                status: "invalid".to_string(),
                query: compiled.regex,
                summary: msg.clone(),
                error: Some(msg),
                first_failure: None,
                failures: Vec::new(),
                clauses: Vec::new(),
            };
        }
    };

    if compiled.regex.is_empty() {
        return WaystoneTestResult {
            status: "match".to_string(),
            query: String::new(),
            summary: "No filters — matches every Waystone.".to_string(),
            error: None,
            first_failure: None,
            failures: Vec::new(),
            clauses: Vec::new(),
        };
    }

    evaluate_raw_stash_query_against_normalized(&compiled.regex, &compiled.clauses, &normalized)
}

/// Evaluates an arbitrary rendered stash-search query string directly against a normalized
/// Waystone tooltip (used both by `evaluate_waystone_tooltip` and direct raw-query oracle tests).
pub fn evaluate_raw_stash_query_against_normalized(
    query: &str,
    metadata: &[CompiledWaystoneClause],
    normalized_tooltip: &str,
) -> WaystoneTestResult {
    let tokens = match tokenize_stash_search_query(query) {
        Ok(t) => t,
        Err(msg) => {
            return WaystoneTestResult {
                status: "invalid".to_string(),
                query: query.to_string(),
                summary: msg.clone(),
                error: Some(msg),
                first_failure: None,
                failures: Vec::new(),
                clauses: Vec::new(),
            };
        }
    };

    if !metadata.is_empty() {
        let agrees = metadata.len() == tokens.len()
            && metadata.iter().zip(tokens.iter()).all(|(m, (neg, pat, raw))| {
                m.negated == *neg && m.pattern == *pat && m.text == *raw
            });
        if !agrees {
            return WaystoneTestResult {
                status: "invalid".to_string(),
                query: query.to_string(),
                summary: "Rendered search query disagreed with clause metadata.".to_string(),
                error: Some("Internal search tokenization mismatch.".to_string()),
                first_failure: None,
                failures: Vec::new(),
                clauses: Vec::new(),
            };
        }
    }

    let lines: Vec<&str> = normalized_tooltip.lines().collect();
    let mut outcomes: Vec<WaystoneClauseOutcome> = Vec::with_capacity(tokens.len());
    let mut failures: Vec<WaystoneClauseOutcome> = Vec::new();

    for (idx, (negated, pattern, raw_text)) in tokens.into_iter().enumerate() {
        let meta = metadata.get(idx);
        let section = meta
            .map(|m| m.section.clone())
            .unwrap_or_else(|| if negated { "avoid" } else { "want" }.to_string());
        let key = meta
            .map(|m| m.key.clone())
            .unwrap_or_else(|| format!("clause:{idx}"));
        let label = meta
            .map(|m| m.label.clone())
            .unwrap_or_else(|| raw_text.clone());

        let re = match RegexBuilder::new(&pattern)
            .case_insensitive(true)
            .size_limit(SAFE_REGEX_SIZE_LIMIT)
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("Clause '{label}' failed to compile: {e}");
                return WaystoneTestResult {
                    status: "invalid".to_string(),
                    query: query.to_string(),
                    summary: msg.clone(),
                    error: Some(msg),
                    first_failure: None,
                    failures: Vec::new(),
                    clauses: Vec::new(),
                };
            }
        };

        let found = re.find(normalized_tooltip);
        let passed = if negated {
            found.is_none()
        } else {
            found.is_some()
        };

        let (matched_text, matched_line, line_number) = if let Some(mat) = found {
            let byte_start = mat.start();
            let line_idx = normalized_tooltip[..byte_start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count();
            let line_str = lines.get(line_idx).copied().unwrap_or("").to_string();
            let snip = mat.as_str().trim().to_string();
            (Some(snip), Some(line_str), Some(line_idx + 1))
        } else {
            (None, None, None)
        };

        let reason = if passed {
            if negated {
                format!("Passed: {label} not present.")
            } else if let Some(ref line) = matched_line {
                format!("Matched {label} on \"{line}\".")
            } else {
                format!("Matched {label}.")
            }
        } else if negated {
            if let Some(ref line) = matched_line {
                format!("Excluded by {label}: matched \"{line}\".")
            } else {
                format!("Excluded by {label}.")
            }
        } else {
            format!("Missing required filter: {label}.")
        };

        let outcome = WaystoneClauseOutcome {
            section,
            key,
            label,
            text: raw_text,
            pattern,
            negated,
            passed,
            matched_text,
            matched_line,
            line_number,
            reason,
        };
        if !outcome.passed {
            failures.push(outcome.clone());
        }
        outcomes.push(outcome);
    }

    let first_failure = failures.first().cloned();
    let (status, summary) = if let Some(ref first) = first_failure {
        ("excluded".to_string(), first.reason.clone())
    } else {
        (
            "match".to_string(),
            format!("Matched all {} search clauses.", outcomes.len()),
        )
    };

    WaystoneTestResult {
        status,
        query: query.to_string(),
        summary,
        error: None,
        first_failure,
        failures,
        clauses: outcomes,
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

    let is_positive_cooldown_inverse =
        |def: &WaystoneModDefinition, m: &crate::clipboard::ParsedItemMod| -> bool {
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
                                .size_limit(SAFE_REGEX_SIZE_LIMIT)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;

    fn builtin_catalog() -> WaystoneCatalog {
        serde_json::from_str(BUILTIN_WAYSTONE_MODS_JSON).expect("parse builtin waystone catalog")
    }

    fn poe2_stash_search_matches(search_query: &str, item_tooltip: &str) -> bool {
        let normalized = item_tooltip.replace("\r\n", "\n").replace('\r', "\n");
        let res = evaluate_raw_stash_query_against_normalized(search_query, &[], &normalized);
        assert_ne!(
            res.status, "invalid",
            "Generated query '{search_query}' was invalid: {:?}",
            res.error
        );
        res.status == "match"
    }

    #[test]
    fn min_int_regex_matches_exact_boundaries() {
        for &threshold in &[10u32, 25, 28, 60, 80, 92, 100, 150, 200, 255] {
            let re_str = format!("^{}$", compile_min_int_regex(threshold));
            let re = RegexBuilder::new(&re_str)
                .unicode(false)
                .build()
                .expect("valid int regex");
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
    fn synthetic_compaction_catalog_compacts_prefix_and_suffix_groups_when_shorter() {
        let synth = WaystoneCatalog {
            version: "test".into(),
            game: "Path of Exile 2".into(),
            max_chars: 250,
            starter_presets: vec![],
            mods: vec![
                WaystoneModDefinition {
                    id: "ef".into(),
                    label: "Extra Fire".into(),
                    stat_ids: vec![],
                    match_patterns: vec![],
                    regex_token: "extra fire".into(),
                    compact_group: Some("extra_dmg".into()),
                    compact_prefix: Some("extra ".into()),
                    compact_suffix: None,
                    compact_part: Some("fire".into()),
                    kind: "avoid".into(),
                    severity: "Caution".into(),
                    category: "Damage".into(),
                    availability: Some("current".into()),
                    description: String::new(),
                },
                WaystoneModDefinition {
                    id: "ec".into(),
                    label: "Extra Cold".into(),
                    stat_ids: vec![],
                    match_patterns: vec![],
                    regex_token: "extra cold".into(),
                    compact_group: Some("extra_dmg".into()),
                    compact_prefix: Some("extra ".into()),
                    compact_suffix: None,
                    compact_part: Some("cold".into()),
                    kind: "avoid".into(),
                    severity: "Caution".into(),
                    category: "Damage".into(),
                    availability: Some("current".into()),
                    description: String::new(),
                },
                WaystoneModDefinition {
                    id: "el".into(),
                    label: "Extra Light".into(),
                    stat_ids: vec![],
                    match_patterns: vec![],
                    regex_token: "extra light".into(),
                    compact_group: Some("extra_dmg".into()),
                    compact_prefix: Some("extra ".into()),
                    compact_suffix: None,
                    compact_part: Some("light".into()),
                    kind: "avoid".into(),
                    severity: "Caution".into(),
                    category: "Damage".into(),
                    availability: Some("current".into()),
                    description: String::new(),
                },
                WaystoneModDefinition {
                    id: "ig".into(),
                    label: "Ignited Ground".into(),
                    stat_ids: vec![],
                    match_patterns: vec![],
                    regex_token: "ignited ground".into(),
                    compact_group: Some("ground_patches".into()),
                    compact_prefix: None,
                    compact_suffix: Some(" ground".into()),
                    compact_part: Some("ignited".into()),
                    kind: "avoid".into(),
                    severity: "Caution".into(),
                    category: "Ground".into(),
                    availability: Some("current".into()),
                    description: String::new(),
                },
                WaystoneModDefinition {
                    id: "sg".into(),
                    label: "Shocked Ground".into(),
                    stat_ids: vec![],
                    match_patterns: vec![],
                    regex_token: "shocked ground".into(),
                    compact_group: Some("ground_patches".into()),
                    compact_prefix: None,
                    compact_suffix: Some(" ground".into()),
                    compact_part: Some("shocked".into()),
                    kind: "avoid".into(),
                    severity: "Caution".into(),
                    category: "Ground".into(),
                    availability: Some("current".into()),
                    description: String::new(),
                },
            ],
        };

        let compiled = compile_waystone_regex(
            &synth,
            &WaystoneRegexSelection {
                avoid_mod_ids: vec!["ef".into(), "ec".into(), "el".into(), "ig".into(), "sg".into()],
                ..Default::default()
            },
        );
        assert!(compiled.saved_chars >= 15);
        assert!(compiled.regex.contains("extra (fire|cold|light)"));
        assert!(compiled.regex.contains("(ignited|shocked) ground"));
        assert_eq!(compiled.section_counts.total(), compiled.char_count);
    }

    #[test]
    fn waystone_regex_enforces_250_limit_and_matches_real_tooltips() {
        let cat = builtin_catalog();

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
        assert!(compiled.errors.is_empty());
        assert!(!compiled.exceeds_limit);
        assert_eq!(compiled.char_count, compiled.regex.chars().count());
        assert_eq!(compiled.section_counts.total(), compiled.char_count);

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
            "Ignited Ground Waystone must be excluded by regex: {}",
            compiled.regex
        );

        // Verify 250-char limit overflow detection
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
