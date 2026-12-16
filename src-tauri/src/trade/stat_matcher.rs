use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::clipboard::{ParsedItemMod, ParsedPoe2Item};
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
    Weapons,
    Armour,
    Jewellery,
    GoldPiles,
}

#[derive(Debug, Clone)]
struct CompiledStat {
    id: String,
    text: String,
    scope: StatScope,
    /// One entry per `#` slot in `skeleton`: `true` if that slot came from a template `#`
    /// placeholder (rollable value), `false` if it came from a fixed literal digit in the template
    /// (e.g., `per 10 Dexterity`, `for 60 seconds`, `Every 3 seconds`, `+100%`).
    placeholder_slots: Vec<bool>,
    /// `(slot_index, exact_literal_value)` pairs that MUST match strictly on the concrete item mod.
    literal_numbers: Vec<(usize, f64)>,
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
/// `Passives in Radius of ...`), 2/3/4-line multi-line stats, strict literal-digit templates
/// (`per 10 Dexterity`, `for 60 seconds`, `Every 3 seconds`, `+100%`), `Bonded:` runes,
/// `Adds # to #` midpoints, `increased`/`reduced` & `more`/`less` polarity inversion,
/// singular/plural normalization, and all live PoE 2 `1.0` scope suffixes.
pub struct StatMatcher {
    stats: Vec<CompiledStat>,
    known_stat_ids: HashSet<String>,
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
        let mut known_stat_ids: HashSet<String> = HashSet::new();
        let mut by_group_skeleton: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_group_collapsed: HashMap<(String, String), Vec<usize>> = HashMap::new();

        for group in resp.result {
            let group_id = normalize_stat_group(&group.id);
            for entry in group.entries {
                if !entry.id.trim().is_empty() {
                    known_stat_ids.insert(entry.id.clone());
                }
                let raw_text = entry.text.replace("\r\n", "\n").replace('\r', "\n");
                let cleaned_unscalable = strip_unscalable_marker(raw_text.trim());
                let (clean_text, scope) = split_scope_suffix(&cleaned_unscalable);
                let (skeleton, placeholder_slots, literal_numbers) =
                    compile_template_skeleton(clean_text);
                if skeleton.is_empty() {
                    continue;
                }
                let collapsed = skeleton.replace('\n', " ");

                let idx = stats.len();
                stats.push(CompiledStat {
                    id: entry.id,
                    text: raw_text.trim().to_string(),
                    scope,
                    placeholder_slots,
                    literal_numbers,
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
            known_stat_ids,
            by_group_skeleton,
            by_group_collapsed,
        }
    }

    pub fn stat_count(&self) -> usize {
        self.stats.len()
    }

    pub fn known_stat_ids(&self) -> &HashSet<String> {
        &self.known_stat_ids
    }

    #[allow(dead_code)]
    pub fn has_stat_id(&self, id: &str) -> bool {
        self.known_stat_ids.contains(id)
    }

    /// Annotates every modifier on a `ParsedPoe2Item` with official PoE 2 `trade2` stat IDs,
    /// merging adjacent 2-, 3-, and 4-line PoE 2 modifiers whenever the multi-line join matches
    /// an official multi-line stat template.
    pub fn annotate_item(&self, item: &mut ParsedPoe2Item) {
        let trade_cat = item.trade_category.as_deref().unwrap_or("");
        let old_mods = std::mem::take(&mut item.mods);
        let mut merged: Vec<ParsedItemMod> = Vec::with_capacity(old_mods.len());

        let mut i = 0usize;
        while i < old_mods.len() {
            let mut matched_span: Option<(usize, String, String, MatchedStat)> = None;

            // Try 4-line -> 3-line -> 2-line multi-line joins (same stat group)
            for span in [4usize, 3, 2] {
                if i + span <= old_mods.len() {
                    let grp = &old_mods[i].group;
                    if old_mods[i..i + span].iter().all(|m| &m.group == grp) {
                        let combined_text = old_mods[i..i + span]
                            .iter()
                            .map(|m| m.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                        if let Some(hit) = self.match_mod_text(&combined_text, grp, trade_cat) {
                            let combined_raw = old_mods[i..i + span]
                                .iter()
                                .map(|m| m.raw_text.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            matched_span = Some((span, combined_text, combined_raw, hit));
                            break;
                        }
                    }
                }
            }

            if let Some((span, combined_text, combined_raw, hit)) = matched_span {
                let mut m = old_mods[i].clone();
                m.raw_text = combined_raw;
                m.text = combined_text;
                m.values = hit.values;
                m.primary_value = hit.primary_value;
                m.stat_id = Some(hit.stat_id);
                m.explicit_stat_id = hit.explicit_stat_id;
                m.stat_text = Some(hit.stat_text);
                m.negated = hit.negated;
                merged.push(m);
                i += span;
                continue;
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
        let (skeleton, mod_numbers) = compile_mod_skeleton_and_numbers(&clean_mod);
        if skeleton.is_empty() {
            return None;
        }

        // 1. Try exact group first, then clean fallbacks (`fractured`/`desecrated`/`crafted`/`implicit`/`enchant`/`rune`/`sanctum` -> `explicit`)
        let candidate_groups = candidate_group_order(&group, trade_category);
        for grp in &candidate_groups {
            if let Some((stat, negated)) =
                self.lookup_with_variants(grp, &skeleton, &mod_numbers, trade_category)
            {
                let placeholder_values =
                    extract_placeholder_values(&stat.placeholder_slots, &mod_numbers);
                let (values, primary) =
                    finalize_matched_values(&clean_mod, &placeholder_values, negated);

                let explicit_eq = if *grp != "explicit"
                    && matches!(
                        group.as_str(),
                        "fractured" | "desecrated" | "crafted" | "implicit" | "enchant"
                    )
                {
                    let exact_suffix_explicit = stat
                        .id
                        .split_once('.')
                        .map(|(_, suf)| format!("explicit.{suf}"))
                        .filter(|cand| self.known_stat_ids.contains(cand));
                    exact_suffix_explicit.or_else(|| {
                        self.lookup_with_variants("explicit", &skeleton, &mod_numbers, trade_category)
                            .map(|(s, _)| s.id.clone())
                    })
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
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> Option<(&CompiledStat, bool)> {
        // A. Direct skeleton match (exact or newline-collapsed)
        if let Some(stat) = self.lookup_direct(group, skeleton, mod_numbers, trade_category) {
            return Some((stat, false));
        }

        // B. Singular/plural normalization (e.g. "1 second" <-> "# seconds", "1 charge" <-> "# charges")
        for variant in singular_plural_variants(skeleton) {
            if let Some(stat) = self.lookup_direct(group, &variant, mod_numbers, trade_category) {
                return Some((stat, false));
            }
        }

        // C. Polarity inversion (`reduced` <-> `increased`, `less` <-> `more`)
        if let Some(flipped) = flip_polarity_skeleton(skeleton) {
            if let Some(stat) = self.lookup_direct(group, &flipped, mod_numbers, trade_category) {
                return Some((stat, true));
            }
            for variant in singular_plural_variants(&flipped) {
                if let Some(stat) = self.lookup_direct(group, &variant, mod_numbers, trade_category)
                {
                    return Some((stat, true));
                }
            }
        }

        // D. `Bonded:` rune fallback: if a bonded rune lacks a dedicated `Bonded:` stat in `rune`,
        // try stripping `"bonded: "` while keeping it inside the `rune` group.
        if group == "rune" {
            if let Some(stripped) = skeleton.strip_prefix("bonded: ") {
                if let Some(stat) =
                    self.lookup_direct(group, stripped, mod_numbers, trade_category)
                {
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
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> Option<&CompiledStat> {
        let key = (group.to_string(), skeleton.to_string());
        let indices = self.by_group_skeleton.get(&key).or_else(|| {
            let collapsed = skeleton.replace('\n', " ");
            self.by_group_collapsed
                .get(&(group.to_string(), collapsed))
        })?;
        self.select_best_candidate(indices, skeleton, mod_numbers, trade_category)
    }

    fn select_best_candidate(
        &self,
        indices: &[usize],
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> Option<&CompiledStat> {
        // Strict literal-digit precision: reject ANY template whose fixed literal digits do not
        // match the item mod's numbers at the exact same slot indices!
        let valid: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| literal_numbers_match(&self.stats[i], mod_numbers))
            .collect();
        if valid.is_empty() {
            return None;
        }
        if valid.len() == 1 {
            return self.stats.get(valid[0]);
        }

        // Prefer templates that strictly matched literal digits over looser generic matches when
        // both match (e.g. a specific literal constant vs a wildcard) before scope tie-breaking.
        let max_literals = valid
            .iter()
            .map(|&i| self.stats[i].literal_numbers.len())
            .max()
            .unwrap_or(0);
        let top_literal: Vec<usize> = valid
            .into_iter()
            .filter(|&i| self.stats[i].literal_numbers.len() == max_literals)
            .collect();
        if top_literal.len() == 1 {
            return self.stats.get(top_literal[0]);
        }

        let pref = preferred_scopes_for_stat(skeleton, trade_category);
        for wanted in pref {
            let matching_scope: Vec<usize> = top_literal
                .iter()
                .copied()
                .filter(|&i| self.stats[i].scope == *wanted)
                .collect();
            if matching_scope.is_empty() {
                continue;
            }
            if matching_scope.len() == 1 {
                return self.stats.get(matching_scope[0]);
            }
            if let Some(chosen) = disambiguate_unlabelled_duplicate_stat(
                &self.stats,
                &matching_scope,
                skeleton,
                trade_category,
            ) {
                return Some(chosen);
            }
            return self.stats.get(matching_scope[0]);
        }
        if let Some(chosen) = disambiguate_unlabelled_duplicate_stat(
            &self.stats,
            &top_literal,
            skeleton,
            trade_category,
        ) {
            return Some(chosen);
        }
        self.stats.get(top_literal[0])
    }
}

/// Resolves live PoE 2 `1.0` `trade2/data/stats` entries that share identical display text
/// WITHOUT `(Local)` / `(Global)` scope suffixes (verified against live GGG `extended.hashes`).
fn disambiguate_unlabelled_duplicate_stat<'a>(
    stats: &'a [CompiledStat],
    candidates: &[usize],
    skeleton: &str,
    trade_category: &str,
) -> Option<&'a CompiledStat> {
    let tc = trade_category.trim().to_ascii_lowercase();
    let is_weapon = tc.starts_with("weapon");
    let is_sceptre = tc == "weapon.sceptre";
    let is_armour = tc.starts_with("armour") && tc != "armour.quiver";

    let preferred_suffix: Option<&str> = match skeleton.trim() {
        // Local Weapon Crit (`stat_2375316951`) vs Global Crit (`stat_587431675`)
        "#% increased critical hit chance" => {
            if is_weapon && !matches!(tc.as_str(), "weapon.wand" | "weapon.staff" | "weapon.sceptre")
            {
                Some("stat_2375316951")
            } else {
                Some("stat_587431675")
            }
        }
        // Global Spirit (`stat_3981240776` on Amulet/Chest) vs Local Sceptre Spirit (`stat_2704225257`)
        "# to spirit" => {
            if is_sceptre {
                Some("stat_2704225257")
            } else {
                Some("stat_3981240776")
            }
        }
        // Sceptre local #% increased Spirit (`stat_3984865854`) vs global (`stat_1416406066`)
        "#% increased spirit" => {
            if is_sceptre {
                Some("stat_3984865854")
            } else {
                Some("stat_1416406066")
            }
        }
        // Belt Charm Slots (`stat_1416292992` verified on live Heavy Belt & Ingenuity)
        "has # charm slot" | "has # charm slots" => Some("stat_1416292992"),
        // Local Armour Runic Ward (`stat_774059442`) vs Global (`stat_3336230913`)
        "# to maximum runic ward" => {
            if is_armour {
                Some("stat_774059442")
            } else {
                Some("stat_3336230913")
            }
        }
        // Standard All Attributes (`stat_1379411836` verified on live Amulet)
        "# to all attributes" => Some("stat_1379411836"),
        // Crafted/Explicit #% more Spell Damage on Staves/Wands (`stat_2886964002` verified on live Staff)
        "#% more spell damage" => Some("stat_2886964002"),
        _ => None,
    };

    if let Some(sfx) = preferred_suffix {
        if let Some(&idx) = candidates.iter().find(|&&i| {
            stats[i]
                .id
                .split_once('.')
                .map(|(_, s)| s == sfx)
                .unwrap_or(false)
        }) {
            return stats.get(idx);
        }
    }
    None
}

fn literal_numbers_match(stat: &CompiledStat, mod_numbers: &[f64]) -> bool {
    if stat.literal_numbers.is_empty() {
        return true;
    }
    if mod_numbers.len() != stat.placeholder_slots.len() {
        return false;
    }
    for &(slot_idx, expected) in &stat.literal_numbers {
        let Some(&actual) = mod_numbers.get(slot_idx) else {
            return false;
        };
        if (actual - expected).abs() > 1e-6 {
            return false;
        }
    }
    true
}

fn extract_placeholder_values(placeholder_slots: &[bool], mod_numbers: &[f64]) -> Vec<f64> {
    if placeholder_slots.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (idx, &is_placeholder) in placeholder_slots.iter().enumerate() {
        if is_placeholder {
            if let Some(&v) = mod_numbers.get(idx) {
                out.push(v);
            }
        }
    }
    out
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

fn candidate_group_order(group: &str, trade_category: &str) -> Vec<&'static str> {
    let tc = trade_category.trim().to_ascii_lowercase();
    match group {
        "implicit" => vec!["implicit", "explicit"],
        "enchant" => vec!["enchant", "explicit"],
        "rune" => vec!["rune", "explicit"],
        "fractured" => vec!["fractured", "explicit"],
        "desecrated" => vec!["desecrated", "explicit"],
        "crafted" => vec!["crafted", "explicit"],
        "skill" => vec!["skill", "explicit"],
        "sanctum" => vec!["sanctum", "explicit"],
        _ => {
            if tc.starts_with("sanctum") {
                vec!["sanctum", "explicit", "implicit", "desecrated"]
            } else {
                vec!["explicit", "implicit", "desecrated", "enchant", "crafted", "sanctum"]
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LocalStatDomain {
    /// Local ONLY on `weapon.*`; strictly Global/Unscoped on Armours (incl. Gloves/Quivers), Accessories, Jewels, Flasks.
    WeaponOnly,
    /// Local ONLY on `armour.*` (excluding `armour.quiver`); strictly Global/Unscoped on Weapons, Accessories, Quivers, Jewels.
    ArmourOnly,
    /// Category-driven scope preference (e.g. Forgemark `(Weapons)` vs `(Armour)`).
    CategoryDefault,
}

fn classify_local_stat_domain(skeleton: &str) -> LocalStatDomain {
    let s = skeleton.trim();

    // Weapon-local stats in PoE 2 (`trade2/data/stats`):
    // - `#% increased attack speed` (Local on weapons, Global on gloves/rings/quivers/jewels)
    // - `# to accuracy rating` (Local on weapons, Global on gloves/helmets/rings/quivers)
    // - Local weapon phys/crit/flat damage/reload/range
    if s == "#% increased attack speed"
        || s == "# to accuracy rating"
        || s == "#% increased physical damage"
        || s == "#% to critical hit chance"
        || s == "#% increased critical hit chance"
        || s == "#% increased reload speed"
        || s == "#% reduced reload time"
        || (s.starts_with("adds # to # ")
            && s.ends_with(" damage")
            && !s.contains("to attacks")
            && !s.contains("for spells")
            && !s.contains("to spells"))
    {
        return LocalStatDomain::WeaponOnly;
    }

    // Armour-local stats in PoE 2 (`trade2/data/stats`):
    // - `# to armour`, `#% increased armour`
    // - `# to evasion rating`, `#% increased evasion rating`
    // - `# to maximum energy shield`, `#% increased energy shield`, `#% increased maximum energy shield`
    // - `#% increased block chance`, `#% to block chance`
    // - `# to runic ward`, `#% increased runic ward`, `# to ward`, `#% increased ward`
    if s == "# to armour"
        || s == "#% increased armour"
        || s == "# to evasion rating"
        || s == "#% increased evasion rating"
        || s == "# to maximum energy shield"
        || s == "#% increased energy shield"
        || s == "#% increased maximum energy shield"
        || s == "#% increased block chance"
        || s == "#% to block chance"
        || s == "# to runic ward"
        || s == "#% increased runic ward"
        || s == "# to ward"
        || s == "#% increased ward"
    {
        return LocalStatDomain::ArmourOnly;
    }

    LocalStatDomain::CategoryDefault
}

fn preferred_scopes_for_stat(skeleton: &str, trade_category: &str) -> &'static [StatScope] {
    let tc = trade_category.trim().to_ascii_lowercase();
    match classify_local_stat_domain(skeleton) {
        LocalStatDomain::WeaponOnly => {
            if tc.starts_with("weapon") {
                &[
                    StatScope::Local,
                    StatScope::Weapons,
                    StatScope::Default,
                    StatScope::Global,
                ]
            } else {
                // Armours (Gloves, Chest, Helmet, Boots, Shield, Focus, Quiver), Accessories, Jewels, Flasks -> NEVER Local!
                &[
                    StatScope::Global,
                    StatScope::Default,
                    StatScope::Jewellery,
                    StatScope::Armour,
                    StatScope::Jewel,
                    StatScope::Local,
                ]
            }
        }
        LocalStatDomain::ArmourOnly => {
            if tc.starts_with("armour") && tc != "armour.quiver" {
                &[
                    StatScope::Local,
                    StatScope::Armour,
                    StatScope::Default,
                    StatScope::Global,
                ]
            } else {
                // Weapons, Accessories, Quivers, Jewels, Flasks -> NEVER Local!
                &[
                    StatScope::Global,
                    StatScope::Default,
                    StatScope::Jewellery,
                    StatScope::Weapons,
                    StatScope::Jewel,
                    StatScope::Local,
                ]
            }
        }
        LocalStatDomain::CategoryDefault => preferred_scopes_for_category(&tc),
    }
}

fn preferred_scopes_for_category(tc: &str) -> &'static [StatScope] {
    if tc.starts_with("weapon") {
        &[
            StatScope::Local,
            StatScope::Weapons,
            StatScope::Default,
            StatScope::Global,
        ]
    } else if tc.starts_with("armour") && tc != "armour.quiver" {
        &[
            StatScope::Local,
            StatScope::Armour,
            StatScope::Default,
            StatScope::Global,
        ]
    } else if tc.starts_with("accessory") || tc == "armour.quiver" {
        &[
            StatScope::Jewellery,
            StatScope::Global,
            StatScope::Default,
            StatScope::Local,
        ]
    } else if tc == "jewel" {
        &[StatScope::Jewel, StatScope::Default, StatScope::Global]
    } else if tc == "flask.charm" {
        &[StatScope::Charm, StatScope::Default, StatScope::Flask]
    } else if tc.starts_with("flask") {
        &[StatScope::Flask, StatScope::Default, StatScope::Charm]
    } else if tc == "map.tablet" {
        &[StatScope::Tablets, StatScope::Default, StatScope::GoldPiles]
    } else if tc.starts_with("map") {
        &[StatScope::Default, StatScope::GoldPiles, StatScope::Global]
    } else {
        // Accessories, Quivers, Currency, Gems, Waystones -> NEVER prefer Local!
        &[
            StatScope::Global,
            StatScope::Default,
            StatScope::GoldPiles,
            StatScope::Local,
        ]
    }
}

fn split_scope_suffix(text: &str) -> (&str, StatScope) {
    const SUFFIXES: [(&str, StatScope); 10] = [
        (" (Local)", StatScope::Local),
        (" (Global)", StatScope::Global),
        (" (Jewel)", StatScope::Jewel),
        (" (Tablets)", StatScope::Tablets),
        (" (Flask)", StatScope::Flask),
        (" (Charm)", StatScope::Charm),
        (" (Weapons)", StatScope::Weapons),
        (" (Armour)", StatScope::Armour),
        (" (Jewellery)", StatScope::Jewellery),
        (" (Gold Piles)", StatScope::GoldPiles),
    ];
    for (sfx, scope) in SUFFIXES {
        if let Some(stripped) = text.strip_suffix(sfx) {
            return (stripped.trim_end(), scope);
        }
    }
    (text, StatScope::Default)
}

/// Compiles a `trade2/data/stats` template into:
/// - `skeleton`: lowercase canonical string where both `#` placeholders and literal digits become `#`
/// - `placeholder_slots`: `true` for `#` placeholder slots, `false` for fixed literal digits
/// - `literal_numbers`: `(slot_index, value)` pairs for strict verification on match
fn compile_template_skeleton(template: &str) -> (String, Vec<bool>, Vec<(usize, f64)>) {
    let clean = strip_unscalable_marker(template).replace('−', "-");
    let mut out = String::with_capacity(clean.len());
    let mut placeholder_slots = Vec::new();
    let mut literal_numbers = Vec::new();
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
        if ch == '#' {
            placeholder_slots.push(true);
            out.push('#');
            last_was_space = false;
            i += 1;
            continue;
        }

        // Literal digit inside template (e.g. `per 10 Dexterity`, `for 60 seconds`, `+100%`)
        let is_signed_num = (ch == '+' || ch == '-')
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());

        if ch.is_ascii_digit() || is_signed_num {
            let start = i;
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
            let token: String = chars[start..i].iter().collect();
            if let Ok(val) = token.parse::<f64>() {
                if val.is_finite() {
                    let slot_idx = placeholder_slots.len();
                    placeholder_slots.push(false);
                    literal_numbers.push((slot_idx, val));
                    out.push('#');
                    last_was_space = false;
                    continue;
                }
            }
            for c in token.chars() {
                out.push(c.to_ascii_lowercase());
            }
            last_was_space = false;
            continue;
        }

        out.push(ch.to_ascii_lowercase());
        last_was_space = false;
        i += 1;
    }

    (out.trim().to_string(), placeholder_slots, literal_numbers)
}

/// Converts a `trade2/data/stats` template into its canonical `#` skeleton.
#[allow(dead_code)]
pub fn canonical_template_skeleton(template: &str) -> String {
    compile_template_skeleton(template).0
}

/// Converts a concrete clipboard mod line into the exact same canonical `#` skeleton as
/// `compile_template_skeleton`, returning every numeric token in exact slot order.
fn compile_mod_skeleton_and_numbers(mod_text: &str) -> (String, Vec<f64>) {
    let clean = strip_unscalable_marker(mod_text).replace('−', "-");
    let mut out = String::with_capacity(clean.len());
    let mut numbers = Vec::new();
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
            let start = i;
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
            let token: String = chars[start..i].iter().collect();
            if let Ok(val) = token.parse::<f64>() {
                if val.is_finite() {
                    numbers.push(val);
                    out.push('#');
                    last_was_space = false;
                    continue;
                }
            }
            for c in token.chars() {
                out.push(c.to_ascii_lowercase());
            }
            last_was_space = false;
            continue;
        }

        out.push(ch.to_ascii_lowercase());
        last_was_space = false;
        i += 1;
    }

    (out.trim().to_string(), numbers)
}

#[allow(dead_code)]
pub fn canonical_mod_skeleton(mod_text: &str) -> String {
    compile_mod_skeleton_and_numbers(mod_text).0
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
    let mut seen = HashSet::new();
    let mut push_unique = |cand: String| {
        if cand != skeleton && seen.insert(cand.clone()) {
            out.push(cand);
        }
    };

    const PAIRS: [(&str, &str); 36] = [
        ("# second", "# seconds"),
        ("# seconds", "# second"),
        ("# charge", "# charges"),
        ("# charges", "# charge"),
        ("# charm slot", "# charm slots"),
        ("# charm slots", "# charm slot"),
        ("# skill", "# skills"),
        ("# skills", "# skill"),
        ("# level", "# levels"),
        ("# levels", "# level"),
        ("# target", "# targets"),
        ("# targets", "# target"),
        ("# projectile", "# projectiles"),
        ("# projectiles", "# projectile"),
        ("# arrow", "# arrows"),
        ("# arrows", "# arrow"),
        ("# bolt", "# bolts"),
        ("# bolts", "# bolt"),
        ("# chain", "# chains"),
        ("# chains", "# chain"),
        ("# time", "# times"),
        ("# times", "# time"),
        ("# stack", "# stacks"),
        ("# stacks", "# stack"),
        ("# metre", "# metres"),
        ("# metres", "# metre"),
        ("# socket", "# sockets"),
        ("# sockets", "# socket"),
        ("# use", "# uses"),
        ("# uses", "# use"),
        ("# totem", "# totems"),
        ("# totems", "# totem"),
        ("# trap", "# traps"),
        ("# traps", "# trap"),
        ("# enemy", "# enemies"),
        ("# enemies", "# enemy"),
    ];
    for (from, to) in PAIRS {
        if skeleton.contains(from) {
            push_unique(skeleton.replace(from, to));
        }
    }

    // Generic singular/plural flip on the 1st OR 2nd word following `# `
    // (handles both `# arrow` <-> `# arrows` AND `# additional arrow` <-> `# additional arrows`)
    let flip_word = |prefix: &str, word: &str, suffix: &str, push: &mut dyn FnMut(String)| {
        if word.len() < 3 {
            return;
        }
        if word.ends_with("ies") && word.len() > 4 {
            push(format!("{prefix}{}y{suffix}", &word[..word.len() - 3]));
        } else if word.ends_with('s') && !word.ends_with("ss") {
            push(format!("{prefix}{}{suffix}", &word[..word.len() - 1]));
        } else if word.ends_with('y')
            && !matches!(
                word.as_bytes()[word.len() - 2],
                b'a' | b'e' | b'i' | b'o' | b'u'
            )
        {
            push(format!("{prefix}{}ies{suffix}", &word[..word.len() - 1]));
        } else {
            push(format!("{prefix}{word}s{suffix}"));
        }
    };

    let bytes = skeleton.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = skeleton[search_from..].find("# ") {
        let w1_start = search_from + rel + 2;
        let mut w1_end = w1_start;
        while w1_end < bytes.len() && bytes[w1_end].is_ascii_lowercase() {
            w1_end += 1;
        }
        let word1 = &skeleton[w1_start..w1_end];
        flip_word(
            &skeleton[..w1_start],
            word1,
            &skeleton[w1_end..],
            &mut push_unique,
        );

        // Also check 2nd word after `# <adjective> <noun>` (e.g. `# additional arrow`, `# nearby enemy`)
        if w1_end < bytes.len() && bytes[w1_end] == b' ' {
            let w2_start = w1_end + 1;
            let mut w2_end = w2_start;
            while w2_end < bytes.len() && bytes[w2_end].is_ascii_lowercase() {
                w2_end += 1;
            }
            let word2 = &skeleton[w2_start..w2_end];
            flip_word(
                &skeleton[..w2_start],
                word2,
                &skeleton[w2_end..],
                &mut push_unique,
            );
        }

        search_from = w1_end.max(w1_start);
    }

    out
}

fn finalize_matched_values(
    mod_text: &str,
    placeholder_values: &[f64],
    negated: bool,
) -> (Vec<f64>, Option<f64>) {
    let vals: Vec<f64> = if negated {
        placeholder_values.iter().map(|v| -*v).collect()
    } else {
        placeholder_values.to_vec()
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
                        { "id": "explicit.stat_3484657501", "text": "# to Armour (Local)", "type": "explicit" },
                        { "id": "explicit.stat_809229260", "text": "# to Armour", "type": "explicit" },
                        { "id": "explicit.stat_691932474", "text": "# to Accuracy Rating (Local)", "type": "explicit" },
                        { "id": "explicit.stat_803737631", "text": "# to Accuracy Rating", "type": "explicit" },
                        { "id": "explicit.stat_2481353198", "text": "#% increased Block chance (Local)", "type": "explicit" },
                        { "id": "explicit.stat_4147897060", "text": "#% increased Block chance", "type": "explicit" },
                        { "id": "explicit.stat_2901986750", "text": "#% to all Elemental Resistances", "type": "explicit" },
                        { "id": "explicit.stat_1940865751", "text": "Adds # to # Physical Damage", "type": "explicit" },
                        { "id": "explicit.stat_1509134228", "text": "#% increased Physical Damage", "type": "explicit" },
                        { "id": "explicit.stat_210067635", "text": "#% increased Attack Speed (Local)", "type": "explicit" },
                        { "id": "explicit.stat_681332047", "text": "#% increased Attack Speed", "type": "explicit" },
                        { "id": "explicit.stat_3917489142", "text": "#% increased Rarity of Items found", "type": "explicit" },
                        { "id": "explicit.stat_3891355829|3", "text": "Upgrades Radius to Very Large", "type": "explicit" },
                        { "id": "explicit.stat_2422708892|4411", "text": "Passives in Radius of Oasis can be Allocated\nwithout being connected to your tree", "type": "explicit" },
                        { "id": "explicit.stat_100001", "text": "#% increased Slowing Potency of Debuffs on You", "type": "explicit" },
                        { "id": "explicit.stat_hh60", "text": "When you Kill a Rare monster, you gain its Modifiers for 60 seconds", "type": "explicit" },
                        { "id": "explicit.stat_dex10", "text": "#% increased Attack Speed per 10 Dexterity", "type": "explicit" },
                        { "id": "explicit.stat_dex20", "text": "#% increased Attack Speed per 20 Dexterity", "type": "explicit" },
                        { "id": "explicit.stat_corpse3s", "text": "Every 3 seconds, Consume a nearby Corpse to Recover #% of maximum Life", "type": "explicit" },
                        { "id": "explicit.stat_armour100", "text": "+100% of Armour also applies to Lightning Damage", "type": "explicit" },
                        { "id": "explicit.stat_forgemark_wep", "text": "#% increased Elemental Damage (Weapons)", "type": "explicit" },
                        { "id": "explicit.stat_forgemark_arm", "text": "#% increased Elemental Damage (Armour)", "type": "explicit" },
                        { "id": "explicit.stat_3line", "text": "Line One of Three\nLine Two with #% Bonus\nLine Three Final", "type": "explicit" },
                        { "id": "explicit.stat_arrows", "text": "Bow Attacks fire # additional Arrows", "type": "explicit" }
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
                        { "id": "fractured.stat_518292764", "text": "#% to Critical Hit Chance", "type": "fractured" },
                        { "id": "fractured.stat_210067635", "text": "#% increased Attack Speed (Local)", "type": "fractured" },
                        { "id": "fractured.stat_681332047", "text": "#% increased Attack Speed", "type": "fractured" },
                        { "id": "fractured.stat_3484657501", "text": "# to Armour (Local)", "type": "fractured" },
                        { "id": "fractured.stat_809229260", "text": "# to Armour", "type": "fractured" }
                    ]
                },
                {
                    "id": "desecrated",
                    "entries": [
                        { "id": "desecrated.stat_1509134228", "text": "#% increased Physical Damage", "type": "desecrated" }
                    ]
                },
                {
                    "id": "sanctum",
                    "entries": [
                        { "id": "sanctum.stat_honour", "text": "#% increased maximum Honour", "type": "sanctum" }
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

    #[test]
    fn literal_digit_precision_scopes_sanctum_forgemark_and_3line_joins() {
        let m = sample_matcher();

        // 1. All-literal Headhunter mod (60 seconds): matches strictly with EMPTY placeholder values!
        let hh = m
            .match_mod_text(
                "When you Kill a Rare monster, you gain its Modifiers for 60 seconds",
                "explicit",
                "accessory.belt",
            )
            .expect("headhunter 60s");
        assert_eq!(hh.stat_id, "explicit.stat_hh60");
        assert!(hh.values.is_empty());
        assert_eq!(hh.primary_value, None);
        // Must strictly REJECT non-matching literal constant (e.g. 20 seconds)!
        assert!(m
            .match_mod_text(
                "When you Kill a Rare monster, you gain its Modifiers for 20 seconds",
                "explicit",
                "accessory.belt",
            )
            .is_none());

        // 2. Colliding literal constants (`per 10 Dexterity` vs `per 20 Dexterity`):
        let dex10 = m
            .match_mod_text("3% increased Attack Speed per 10 Dexterity", "explicit", "weapon.bow")
            .expect("per 10 dex");
        assert_eq!(dex10.stat_id, "explicit.stat_dex10");
        assert_eq!(dex10.values, vec![3.0]);
        assert_eq!(dex10.primary_value, Some(3.0));

        let dex20 = m
            .match_mod_text("4% increased Attack Speed per 20 Dexterity", "explicit", "weapon.bow")
            .expect("per 20 dex");
        assert_eq!(dex20.stat_id, "explicit.stat_dex20");
        assert_eq!(dex20.values, vec![4.0]);
        assert_eq!(dex20.primary_value, Some(4.0));

        // Non-matching literal constant (per 15 Dexterity) MUST NOT match either template!
        assert!(m
            .match_mod_text("3% increased Attack Speed per 15 Dexterity", "explicit", "weapon.bow")
            .is_none());

        // 3. Literal BEFORE placeholder: `Every 3 seconds, ... Recover 15%` -> extracts ONLY 15.0!
        let corpse = m
            .match_mod_text(
                "Every 3 seconds, Consume a nearby Corpse to Recover 15% of maximum Life",
                "explicit",
                "armour.chest",
            )
            .expect("every 3s");
        assert_eq!(corpse.stat_id, "explicit.stat_corpse3s");
        assert_eq!(corpse.values, vec![15.0]);
        assert_eq!(corpse.primary_value, Some(15.0));

        // 4. All-literal signed `+100%` template -> empty values, selectable without min!
        let arm100 = m
            .match_mod_text("+100% of Armour also applies to Lightning Damage", "explicit", "armour.chest")
            .expect("armour 100");
        assert_eq!(arm100.stat_id, "explicit.stat_armour100");
        assert!(arm100.values.is_empty());
        assert_eq!(arm100.primary_value, None);

        // 5. PoE 2 1.0 `(Weapons)` vs `(Armour)` Forgemark scope disambiguation
        let wep = m
            .match_mod_text("35% increased Elemental Damage", "explicit", "weapon.sword")
            .expect("weapon scope");
        assert_eq!(wep.stat_id, "explicit.stat_forgemark_wep");
        let arm = m
            .match_mod_text("35% increased Elemental Damage", "explicit", "armour.helmet")
            .expect("armour scope");
        assert_eq!(arm.stat_id, "explicit.stat_forgemark_arm");

        // 6. Sanctum relic explicit mod resolves into `sanctum` group
        let relic = m
            .match_mod_text("24% increased maximum Honour", "explicit", "sanctum.relic")
            .expect("sanctum relic");
        assert_eq!(relic.stat_id, "sanctum.stat_honour");
        assert_eq!(relic.primary_value, Some(24.0));

        // 7. Singular/plural (`1 additional Arrow` -> `# additional Arrows`)
        let arrow = m
            .match_mod_text("Bow Attacks fire 1 additional Arrow", "explicit", "weapon.bow")
            .expect("1 arrow");
        assert_eq!(arrow.stat_id, "explicit.stat_arrows");
        assert_eq!(arrow.primary_value, Some(1.0));

        // 8. Stacked 1.0 clipboard tags `(forgemark) (fractured)` + 3-line stat join + negative range
        let raw_10 = "\
Item Class: One Hand Swords
Rarity: Rare
Blood Edge
Runic Sabre
--------
Item Level: 82
--------
38(35-42)% to Critical Hit Chance (forgemark) (fractured)
-10(-12--8)% to all Elemental Resistances (sanctified)
Line One of Three
Line Two with 25% Bonus
Line Three Final";
        let mut parsed = parse_full_poe2_item(raw_10, None).expect("parse 1.0 item");
        m.annotate_item(&mut parsed);
        assert_eq!(parsed.mods.len(), 3);
        assert_eq!(parsed.mods[0].group, "fractured");
        assert_eq!(parsed.mods[0].stat_id.as_deref(), Some("fractured.stat_518292764"));
        assert_eq!(parsed.mods[0].primary_value, Some(38.0));
        assert_eq!(parsed.mods[1].stat_id.as_deref(), Some("explicit.stat_2901986750"));
        assert_eq!(parsed.mods[1].primary_value, Some(-10.0));
        assert_eq!(parsed.mods[2].stat_id.as_deref(), Some("explicit.stat_3line"));
        assert_eq!(parsed.mods[2].primary_value, Some(25.0));
    }

    #[test]
    fn disambiguates_weapon_local_vs_armour_local_across_explicit_and_fractured() {
        let m = sample_matcher();

        // 1. Attack Speed -> (Local) ONLY on weapons; strictly Global on Gloves, Chest, Quiver, Ring, Amulet!
        let wep_as = m
            .match_mod_text("24% increased Attack Speed", "explicit", "weapon.spear")
            .expect("weapon local attack speed");
        assert_eq!(wep_as.stat_id, "explicit.stat_210067635");

        let wep_frac_as = m
            .match_mod_text("24% increased Attack Speed", "fractured", "weapon.bow")
            .expect("weapon fractured local attack speed");
        assert_eq!(wep_frac_as.stat_id, "fractured.stat_210067635");
        assert_eq!(
            wep_frac_as.explicit_stat_id.as_deref(),
            Some("explicit.stat_210067635")
        );

        for non_weapon_cat in [
            "armour.gloves",
            "armour.chest",
            "armour.quiver",
            "accessory.ring",
            "accessory.amulet",
            "accessory.belt",
            "jewel",
        ] {
            let exp_hit = m
                .match_mod_text("14% increased Attack Speed", "explicit", non_weapon_cat)
                .unwrap_or_else(|| panic!("explicit global attack speed on {non_weapon_cat}"));
            assert_eq!(
                exp_hit.stat_id, "explicit.stat_681332047",
                "Attack Speed on '{non_weapon_cat}' MUST resolve to Global, not (Local)"
            );

            let frac_hit = m
                .match_mod_text("14% increased Attack Speed", "fractured", non_weapon_cat)
                .unwrap_or_else(|| panic!("fractured global attack speed on {non_weapon_cat}"));
            assert_eq!(
                frac_hit.stat_id, "fractured.stat_681332047",
                "Fractured Attack Speed on '{non_weapon_cat}' MUST resolve to Global"
            );
            assert_eq!(
                frac_hit.explicit_stat_id.as_deref(),
                Some("explicit.stat_681332047"),
                "Fractured Attack Speed explicit_stat_id on '{non_weapon_cat}' MUST resolve to Global"
            );
        }

        // 2. Accuracy Rating -> (Local) on weapons, Global on Gloves & Rings
        assert_eq!(
            m.match_mod_text("+350 to Accuracy Rating", "explicit", "weapon.bow")
                .unwrap()
                .stat_id,
            "explicit.stat_691932474"
        );
        assert_eq!(
            m.match_mod_text("+350 to Accuracy Rating", "explicit", "armour.gloves")
                .unwrap()
                .stat_id,
            "explicit.stat_803737631"
        );
        assert_eq!(
            m.match_mod_text("+350 to Accuracy Rating", "explicit", "accessory.ring")
                .unwrap()
                .stat_id,
            "explicit.stat_803737631"
        );

        // 3. Armour & Energy Shield -> (Local) ONLY on armour.* (excl. quiver), strictly Global on Rings & Weapons
        let chest_ar = m
            .match_mod_text("+120 to Armour", "explicit", "armour.chest")
            .unwrap();
        assert_eq!(chest_ar.stat_id, "explicit.stat_3484657501");
        let chest_frac_ar = m
            .match_mod_text("+120 to Armour", "fractured", "armour.chest")
            .unwrap();
        assert_eq!(chest_frac_ar.stat_id, "fractured.stat_3484657501");
        assert_eq!(
            chest_frac_ar.explicit_stat_id.as_deref(),
            Some("explicit.stat_3484657501")
        );

        let ring_ar = m
            .match_mod_text("+120 to Armour", "explicit", "accessory.ring")
            .unwrap();
        assert_eq!(ring_ar.stat_id, "explicit.stat_809229260");
        let ring_frac_ar = m
            .match_mod_text("+120 to Armour", "fractured", "accessory.ring")
            .unwrap();
        assert_eq!(ring_frac_ar.stat_id, "fractured.stat_809229260");
        assert_eq!(
            ring_frac_ar.explicit_stat_id.as_deref(),
            Some("explicit.stat_809229260")
        );

        let wep_es = m
            .match_mod_text("+40 to maximum Energy Shield", "explicit", "weapon.sceptre")
            .unwrap();
        assert_eq!(wep_es.stat_id, "explicit.stat_3489782002");
        let chest_es = m
            .match_mod_text("+40 to maximum Energy Shield", "explicit", "armour.chest")
            .unwrap();
        assert_eq!(chest_es.stat_id, "explicit.stat_4052037485");
    }
}
