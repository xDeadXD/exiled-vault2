use std::collections::HashMap;

use serde::Deserialize;

use crate::clipboard::{extract_numbers, ParsedItemMod, ParsedPoe2Item};
#[cfg(test)]
use crate::error::{AppError, AppResult};

#[derive(Debug, Deserialize)]
pub struct TradeStatsResponse {
    #[serde(default)]
    pub result: Vec<TradeStatGroup>,
}

#[derive(Debug, Deserialize)]
pub struct TradeStatGroup {
    pub id: String,
    #[serde(default)]
    pub entries: Vec<TradeStatEntry>,
}

#[derive(Debug, Deserialize)]
pub struct TradeStatEntry {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatScope {
    Default,
    Local,
    Global,
    Jewel,
    Tablets,
    Flask,
    Charm,
}

#[derive(Debug, Clone)]
struct CompiledStat {
    id: String,
    text: String,
    scope: StatScope,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchedStat {
    pub stat_id: String,
    pub explicit_stat_id: Option<String>,
    pub stat_text: String,
    pub values: Vec<f64>,
    pub primary_value: Option<f64>,
    pub negated: bool,
}

/// Deterministic O(1) skeleton-indexed matcher compiled from live `trade2/data/stats`.
/// Supports all 10 PoE 2 groups (`explicit`, `implicit`, `enchant`, `rune`, `fractured`,
/// `desecrated`, `crafted`, `skill`, `sanctum`, `pseudo`), pipe-ID variants (`Allocates ...`,
/// `Passives in Radius of ...`), multi-line stats, `Bonded:` runes, `Adds # to #` midpoints,
/// `increased`/`reduced` polarity inversion, and `(Local)` / `(Global)` / `(Jewel)` / `(Flask)` /
/// `(Charm)` / `(Tablets)` scope disambiguation.
pub struct StatMatcher {
    stats: Vec<CompiledStat>,
    /// Key: `(group, canonical_skeleton)` -> indices into `stats`
    by_group_skeleton: HashMap<(String, String), Vec<usize>>,
    /// Key: `(group, single_line_collapsed_skeleton)` for resilient multi-line matching
    by_group_collapsed: HashMap<(String, String), Vec<usize>>,
}

impl StatMatcher {
    #[cfg(test)]
    pub fn from_json(raw_json: &str) -> AppResult<Self> {
        let parsed: TradeStatsResponse = serde_json::from_str(raw_json)
            .map_err(|e| AppError::Network(format!("Invalid trade2/data/stats JSON: {e}")))?;
        Ok(Self::from_response(parsed))
    }

    pub fn from_response(resp: TradeStatsResponse) -> Self {
        let mut stats = Vec::new();
        let mut by_group_skeleton: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_group_collapsed: HashMap<(String, String), Vec<usize>> = HashMap::new();

        for group in resp.result {
            let group_id = normalize_stat_group(&group.id);
            for entry in group.entries {
                let raw_text = entry.text.replace("\r\n", "\n").replace('\r', "\n");
                let cleaned_unscalable = strip_unscalable_marker(raw_text.trim());
                let (clean_text, scope) = split_scope_suffix(&cleaned_unscalable);
                let skeleton = canonical_template_skeleton(clean_text);
                if skeleton.is_empty() {
                    continue;
                }
                let collapsed = skeleton.replace('\n', " ");

                let idx = stats.len();
                stats.push(CompiledStat {
                    id: entry.id,
                    text: raw_text.trim().to_string(),
                    scope,
                });

                by_group_skeleton
                    .entry((group_id.clone(), skeleton))
                    .or_default()
                    .push(idx);
                by_group_collapsed
                    .entry((group_id.clone(), collapsed))
                    .or_default()
                    .push(idx);
            }
        }

        Self {
            stats,
            by_group_skeleton,
            by_group_collapsed,
        }
    }

    pub fn stat_count(&self) -> usize {
        self.stats.len()
    }

    /// Annotates every modifier on a `ParsedPoe2Item` with official PoE 2 `trade2` stat IDs,
    /// also merging adjacent multi-line PoE 2 modifiers (such as `From Nothing` and `The Taming`)
    /// whenever the 2-line join matches an official multi-line stat template.
    pub fn annotate_item(&self, item: &mut ParsedPoe2Item) {
        let trade_cat = item.trade_category.as_deref().unwrap_or("");
        let old_mods = std::mem::take(&mut item.mods);
        let mut merged: Vec<ParsedItemMod> = Vec::with_capacity(old_mods.len());

        let mut i = 0usize;
        while i < old_mods.len() {
            // Check 2-line multi-line mod join first (same group)
            if i + 1 < old_mods.len() && old_mods[i].group == old_mods[i + 1].group {
                let combined_text = format!("{}\n{}", old_mods[i].text, old_mods[i + 1].text);
                if let Some(hit) = self.match_mod_text(&combined_text, &old_mods[i].group, trade_cat)
                {
                    let mut m = old_mods[i].clone();
                    m.raw_text = format!("{}\n{}", old_mods[i].raw_text, old_mods[i + 1].raw_text);
                    m.text = combined_text;
                    m.values = hit.values;
                    m.primary_value = hit.primary_value;
                    m.stat_id = Some(hit.stat_id);
                    m.explicit_stat_id = hit.explicit_stat_id;
                    m.stat_text = Some(hit.stat_text);
                    m.negated = hit.negated;
                    merged.push(m);
                    i += 2;
                    continue;
                }
            }

            let mut m = old_mods[i].clone();
            if let Some(hit) = self.match_mod_text(&m.text, &m.group, trade_cat) {
                m.values = hit.values;
                m.primary_value = hit.primary_value;
                m.stat_id = Some(hit.stat_id);
                m.explicit_stat_id = hit.explicit_stat_id;
                m.stat_text = Some(hit.stat_text);
                m.negated = hit.negated;
            }
            merged.push(m);
            i += 1;
        }

        // Re-assign stable keys
        for (idx, m) in merged.iter_mut().enumerate() {
            m.key = format!("m{idx}");
        }
        item.mods = merged;
    }

    /// Matches a single canonical modifier line against the compiled PoE 2 stat index.
    pub fn match_mod_text(
        &self,
        mod_text: &str,
        mod_group: &str,
        trade_category: &str,
    ) -> Option<MatchedStat> {
        let group = normalize_stat_group(mod_group);
        let clean_mod = strip_unscalable_marker(mod_text);
        let raw_values = extract_numbers(&clean_mod);
        let skeleton = canonical_mod_skeleton(&clean_mod);
        if skeleton.is_empty() {
            return None;
        }

        // 1. Try exact group first, then clean fallbacks (`crafted`/`desecrated`/`fractured`/`rune`/`enchant` -> `explicit`)
        let candidate_groups = candidate_group_order(&group);
        for grp in &candidate_groups {
            if let Some((stat, negated)) = self.lookup_with_variants(grp, &skeleton, trade_category)
            {
                let (values, primary) = finalize_matched_values(&clean_mod, &raw_values, negated);
                let explicit_eq = if *grp != "explicit"
                    && matches!(group.as_str(), "fractured" | "desecrated" | "crafted")
                {
                    self.lookup_with_variants("explicit", &skeleton, trade_category)
                        .map(|(s, _)| s.id.clone())
                } else {
                    None
                };

                return Some(MatchedStat {
                    stat_id: stat.id.clone(),
                    explicit_stat_id: explicit_eq,
                    stat_text: stat.text.clone(),
                    values,
                    primary_value: primary,
                    negated,
                });
            }
        }

        None
    }

    fn lookup_with_variants(
        &self,
        group: &str,
        skeleton: &str,
        trade_category: &str,
    ) -> Option<(&CompiledStat, bool)> {
        // A. Direct skeleton match (exact or newline-collapsed)
        if let Some(stat) = self.lookup_direct(group, skeleton, trade_category) {
            return Some((stat, false));
        }

        // B. Singular/plural normalization (e.g. "1 second" <-> "# seconds", "1 charge" <-> "# charges")
        for variant in singular_plural_variants(skeleton) {
            if let Some(stat) = self.lookup_direct(group, &variant, trade_category) {
                return Some((stat, false));
            }
        }

        // C. Polarity inversion (`reduced` <-> `increased`, `less` <-> `more`)
        if let Some(flipped) = flip_polarity_skeleton(skeleton) {
            if let Some(stat) = self.lookup_direct(group, &flipped, trade_category) {
                return Some((stat, true));
            }
        }

        // D. `Bonded:` rune fallback: if a bonded rune lacks a dedicated `Bonded:` stat in `rune`,
        // try stripping `"bonded: "` while keeping it inside the `rune` group.
        if group == "rune" {
            if let Some(stripped) = skeleton.strip_prefix("bonded: ") {
                if let Some(stat) = self.lookup_direct(group, stripped, trade_category) {
                    return Some((stat, false));
                }
            }
        }

        None
    }

    fn lookup_direct(
        &self,
        group: &str,
        skeleton: &str,
        trade_category: &str,
    ) -> Option<&CompiledStat> {
        let key = (group.to_string(), skeleton.to_string());
        let indices = self.by_group_skeleton.get(&key).or_else(|| {
            let collapsed = skeleton.replace('\n', " ");
            self.by_group_collapsed
                .get(&(group.to_string(), collapsed))
        })?;
        self.select_best_scope(indices, trade_category)
    }

    fn select_best_scope(&self, indices: &[usize], trade_category: &str) -> Option<&CompiledStat> {
        if indices.len() == 1 {
            return self.stats.get(indices[0]);
        }
        let pref = preferred_scopes_for_category(trade_category);
        for wanted in pref {
            if let Some(&idx) = indices.iter().find(|&&i| self.stats[i].scope == *wanted) {
                return self.stats.get(idx);
            }
        }
        self.stats.get(indices[0])
    }
}

fn strip_unscalable_marker(text: &str) -> String {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    const MARKERS: [&str; 4] = [
        "— unscalable value",
        "– unscalable value",
        "- unscalable value",
        "(unscalable value)",
    ];
    for marker in MARKERS {
        if let Some(pos) = lower.find(marker) {
            let before = trimmed[..pos].trim_end();
            let after = trimmed[pos + marker.len()..].trim_start();
            return if after.is_empty() {
                before.to_string()
            } else {
                format!("{before} {after}")
            };
        }
    }
    trimmed.to_string()
}

fn normalize_stat_group(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "augment" | "rune" => "rune".to_string(),
        other => other.to_string(),
    }
}

fn candidate_group_order(group: &str) -> Vec<&'static str> {
    match group {
        "implicit" => vec!["implicit", "explicit"],
        "enchant" => vec!["enchant", "explicit"],
        "rune" => vec!["rune", "explicit"],
        "fractured" => vec!["fractured", "explicit"],
        "desecrated" => vec!["desecrated", "explicit"],
        "crafted" => vec!["crafted", "explicit"],
        "skill" => vec!["skill", "explicit"],
        "sanctum" => vec!["sanctum", "explicit"],
        _ => vec!["explicit", "implicit", "desecrated"],
    }
}

fn preferred_scopes_for_category(trade_category: &str) -> &'static [StatScope] {
    let tc = trade_category.trim().to_ascii_lowercase();
    if tc.starts_with("weapon")
        || (tc.starts_with("armour") && tc != "armour.quiver")
    {
        &[StatScope::Local, StatScope::Default, StatScope::Global]
    } else if tc == "jewel" {
        &[StatScope::Jewel, StatScope::Default, StatScope::Global]
    } else if tc == "flask.charm" {
        &[StatScope::Charm, StatScope::Default, StatScope::Flask]
    } else if tc.starts_with("flask") {
        &[StatScope::Flask, StatScope::Default, StatScope::Charm]
    } else if tc == "map.tablet" {
        &[StatScope::Tablets, StatScope::Default]
    } else {
        // Accessories, Quivers, Currency, Gems, Waystones -> NEVER prefer Local!
        &[StatScope::Global, StatScope::Default, StatScope::Local]
    }
}

fn split_scope_suffix(text: &str) -> (&str, StatScope) {
    const SUFFIXES: [(&str, StatScope); 6] = [
        (" (Local)", StatScope::Local),
        (" (Global)", StatScope::Global),
        (" (Jewel)", StatScope::Jewel),
        (" (Tablets)", StatScope::Tablets),
        (" (Flask)", StatScope::Flask),
        (" (Charm)", StatScope::Charm),
    ];
    for (sfx, scope) in SUFFIXES {
        if let Some(stripped) = text.strip_suffix(sfx) {
            return (stripped.trim_end(), scope);
        }
    }
    (text, StatScope::Default)
}

/// Converts a `trade2/data/stats` template (e.g. `"+#% to all Elemental Resistances"`,
/// `"Adds # to # Physical Damage"`) into a lowercase canonical skeleton (`"#% to all elemental resistances"`).
pub fn canonical_template_skeleton(template: &str) -> String {
    let clean = strip_unscalable_marker(template);
    let mut out = String::with_capacity(clean.len());
    let chars: Vec<char> = clean.chars().collect();
    let mut i = 0usize;
    let mut last_was_space = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push('\n');
            last_was_space = true;
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                last_was_space = true;
            }
            i += 1;
            continue;
        }
        // Normalize optional sign immediately preceding `#` (`+#` / `-#` -> `#`)
        if (ch == '+' || ch == '-') && i + 1 < chars.len() && chars[i + 1] == '#' {
            i += 1;
            continue;
        }
        out.push(ch.to_ascii_lowercase());
        last_was_space = false;
        i += 1;
    }

    out.trim().to_string()
}

/// Converts a concrete clipboard mod line (e.g. `"+40% to Cold Resistance"`,
/// `"Adds 12 to 27 Physical Damage to Attacks"`, `"-8% to all Elemental Resistances"`)
/// into the exact same canonical `#` skeleton as `canonical_template_skeleton`.
pub fn canonical_mod_skeleton(mod_text: &str) -> String {
    let clean = strip_unscalable_marker(mod_text);
    let mut out = String::with_capacity(clean.len());
    let chars: Vec<char> = clean.chars().collect();
    let mut i = 0usize;
    let mut last_was_space = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push('\n');
            last_was_space = true;
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                last_was_space = true;
            }
            i += 1;
            continue;
        }

        let is_signed_num = (ch == '+' || ch == '-')
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());

        if ch.is_ascii_digit() || is_signed_num {
            i += 1;
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.'
                    && !seen_dot
                    && i + 1 < chars.len()
                    && chars[i + 1].is_ascii_digit()
                {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            out.push('#');
            last_was_space = false;
            continue;
        }

        out.push(ch.to_ascii_lowercase());
        last_was_space = false;
        i += 1;
    }

    out.trim().to_string()
}

fn flip_polarity_skeleton(skeleton: &str) -> Option<String> {
    if skeleton.contains(" reduced ") {
        Some(skeleton.replacen(" reduced ", " increased ", 1))
    } else if skeleton.contains(" increased ") {
        Some(skeleton.replacen(" increased ", " reduced ", 1))
    } else if skeleton.contains(" less ") {
        Some(skeleton.replacen(" less ", " more ", 1))
    } else if skeleton.contains(" more ") {
        Some(skeleton.replacen(" more ", " less ", 1))
    } else {
        None
    }
}

fn singular_plural_variants(skeleton: &str) -> Vec<String> {
    let mut out = Vec::new();
    const PAIRS: [(&str, &str); 6] = [
        ("# second", "# seconds"),
        ("# seconds", "# second"),
        ("# charge", "# charges"),
        ("# charges", "# charge"),
        ("# charm slot", "# charm slots"),
        ("# charm slots", "# charm slot"),
    ];
    for (from, to) in PAIRS {
        if skeleton.contains(from) {
            out.push(skeleton.replace(from, to));
        }
    }
    out
}

fn finalize_matched_values(
    mod_text: &str,
    raw_values: &[f64],
    negated: bool,
) -> (Vec<f64>, Option<f64>) {
    let vals: Vec<f64> = if negated {
        raw_values.iter().map(|v| -*v).collect()
    } else {
        raw_values.to_vec()
    };
    let primary = match vals.as_slice() {
        [] => None,
        [single] => Some(*single),
        [a, b, ..] => {
            if mod_text.to_ascii_lowercase().contains(" to ") {
                Some(((a + b) * 50.0).round() / 100.0)
            } else {
                Some(*a)
            }
        }
    };
    (vals, primary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;

    fn sample_matcher() -> StatMatcher {
        let json = r##"{
            "result": [
                {
                    "id": "explicit",
                    "entries": [
                        { "id": "explicit.stat_4052037485", "text": "# to maximum Energy Shield (Local)", "type": "explicit" },
                        { "id": "explicit.stat_3489782002", "text": "# to maximum Energy Shield", "type": "explicit" },
                        { "id": "explicit.stat_2901986750", "text": "#% to all Elemental Resistances", "type": "explicit" },
                        { "id": "explicit.stat_1940865751", "text": "Adds # to # Physical Damage", "type": "explicit" },
                        { "id": "explicit.stat_1509134228", "text": "#% increased Physical Damage", "type": "explicit" },
                        { "id": "explicit.stat_681332047", "text": "#% increased Attack Speed", "type": "explicit" },
                        { "id": "explicit.stat_3917489142", "text": "#% increased Rarity of Items found", "type": "explicit" },
                        { "id": "explicit.stat_3891355829|3", "text": "Upgrades Radius to Very Large", "type": "explicit" },
                        { "id": "explicit.stat_2422708892|4411", "text": "Passives in Radius of Oasis can be Allocated\nwithout being connected to your tree", "type": "explicit" },
                        { "id": "explicit.stat_100001", "text": "#% increased Slowing Potency of Debuffs on You", "type": "explicit" }
                    ]
                },
                {
                    "id": "enchant",
                    "entries": [
                        { "id": "enchant.stat_2954116742|1234", "text": "Allocates Paragon", "type": "enchant" }
                    ]
                },
                {
                    "id": "rune",
                    "entries": [
                        { "id": "rune.stat_2280525771", "text": "Bonded: # to maximum Life", "type": "augment" },
                        { "id": "rune.stat_2901986750", "text": "Bonded: #% to all Elemental Resistances", "type": "augment" }
                    ]
                },
                {
                    "id": "fractured",
                    "entries": [
                        { "id": "fractured.stat_518292764", "text": "#% to Critical Hit Chance", "type": "fractured" }
                    ]
                },
                {
                    "id": "desecrated",
                    "entries": [
                        { "id": "desecrated.stat_1509134228", "text": "#% increased Physical Damage", "type": "desecrated" }
                    ]
                }
            ]
        }"##;
        StatMatcher::from_json(json).expect("compile sample matcher")
    }

    #[test]
    fn matches_local_vs_global_ranges_signs_polarity_bonded_and_multiline() {
        let m = sample_matcher();

        // Local vs Global ES disambiguation
        let helm_hit = m
            .match_mod_text("+72 to maximum Energy Shield", "explicit", "armour.helmet")
            .expect("helm local es");
        assert_eq!(helm_hit.stat_id, "explicit.stat_4052037485");
        assert_eq!(helm_hit.primary_value, Some(72.0));

        let ammy_hit = m
            .match_mod_text("+72 to maximum Energy Shield", "explicit", "accessory.amulet")
            .expect("amulet global es");
        assert_eq!(ammy_hit.stat_id, "explicit.stat_3489782002");

        // Negative sign on `#%` template
        let neg_res = m
            .match_mod_text("-8% to all Elemental Resistances", "explicit", "jewel")
            .expect("neg res");
        assert_eq!(neg_res.stat_id, "explicit.stat_2901986750");
        assert_eq!(neg_res.primary_value, Some(-8.0));

        // Dual range midpoint
        let adds = m
            .match_mod_text("Adds 24 to 48 Physical Damage", "explicit", "weapon.spear")
            .expect("adds phys");
        assert_eq!(adds.stat_id, "explicit.stat_1940865751");
        assert_eq!(adds.values, vec![24.0, 48.0]);
        assert_eq!(adds.primary_value, Some(36.0));

        // Polarity inversion (`reduced` -> negated `increased`)
        let red = m
            .match_mod_text("23% reduced Slowing Potency of Debuffs on You", "explicit", "armour.boots")
            .expect("reduced inversion");
        assert_eq!(red.stat_id, "explicit.stat_100001");
        assert!(red.negated);
        assert_eq!(red.primary_value, Some(-23.0));

        // Bonded rune stat matching
        let bonded = m
            .match_mod_text("Bonded: +20 to maximum Life", "rune", "armour.chest")
            .expect("bonded life");
        assert_eq!(bonded.stat_id, "rune.stat_2280525771");
        assert_eq!(bonded.primary_value, Some(20.0));

        // Pipe-ID enchant
        let alloc = m
            .match_mod_text("Allocates Paragon", "enchant", "accessory.amulet")
            .expect("allocates paragon");
        assert_eq!(alloc.stat_id, "enchant.stat_2954116742|1234");

        // Desecrated native stat + explicit equivalent ID
        let des = m
            .match_mod_text("79% increased Physical Damage", "desecrated", "weapon.spear")
            .expect("desecrated phys");
        assert_eq!(des.stat_id, "desecrated.stat_1509134228");
        assert_eq!(des.explicit_stat_id.as_deref(), Some("explicit.stat_1509134228"));

        // Crafted fallback into explicit (`Upgrades Radius to Very Large (crafted)`)
        let crafted_fb = m
            .match_mod_text("Upgrades Radius to Very Large", "crafted", "jewel")
            .expect("crafted fallback");
        assert_eq!(crafted_fb.stat_id, "explicit.stat_3891355829|3");

        // Multi-line mod merging on `From Nothing`
        let from_nothing_raw = "\
Rarity: Unique
From Nothing
Diamond
--------
Limited to: 1
Radius: Small
--------
Item Level: 81
--------
Passives in Radius of Oasis can be Allocated
without being connected to your tree
--------
Corrupted";
        let mut parsed = parse_full_poe2_item(from_nothing_raw, None).expect("parse from nothing");
        assert_eq!(parsed.mods.len(), 2); // Before merge
        m.annotate_item(&mut parsed);
        assert_eq!(parsed.mods.len(), 1); // Merged cleanly!
        assert_eq!(
            parsed.mods[0].stat_id.as_deref(),
            Some("explicit.stat_2422708892|4411")
        );
    }
}
