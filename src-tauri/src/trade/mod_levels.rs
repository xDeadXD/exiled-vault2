//! PoE 2 Modifier Level (`Req iLvl`), Tier, Affix Name & Roll Range lookup engine.
//!
//! Backed by `data/poe2_mod_levels.json` (generated from live `poe2db.tw` PoE 2 affix tables
//! across all major equipment classes & jewels) so hovering ANY modifier row in `PriceCheckPopup`
//! displays accurate Affix Type/Name, Tier, Mod Level, Roll Range, and Roll Percentile — even on
//! plain `Ctrl+C` copies without `Ctrl+Alt+C` advanced headers.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::clipboard::parser::{compute_roll_percentile, ModRollRange};
use crate::clipboard::{ParsedItemMod, ParsedPoe2Item};

const POE2_MOD_LEVELS_JSON: &str = include_str!("../../../data/poe2_mod_levels.json");

#[derive(Debug, Clone, Deserialize)]
struct ModLevelFile {
    entries: HashMap<String, Vec<ModLevelTierRow>>,
}

#[derive(Debug, Clone, Deserialize)]
struct ModLevelTierRow {
    /// PoE 2 Tier (`1` = highest/best tier).
    t: u32,
    /// Total tiers in this modifier family.
    mt: u32,
    /// Required Item Level (`Mod Level`).
    lvl: u32,
    /// Affix display name (e.g., `"Cremating"`, `"of the Titan"`).
    n: String,
    /// `"P"` (Prefix) or `"S"` (Suffix).
    k: String,
    /// 1 or 2 `[min, max]` roll ranges.
    r: Vec<[f64; 2]>,
}

#[derive(Debug, Clone)]
pub struct ResolvedModTier {
    pub tier: u32,
    pub max_tier: u32,
    pub mod_level: u32,
    pub affix_name: String,
    pub affix_kind: String,
    pub roll_ranges: Vec<ModRollRange>,
    pub roll_percentile: Option<f64>,
}

pub struct ModLevelIndex {
    entries: HashMap<String, Vec<ModLevelTierRow>>,
    by_skeleton_any_class: HashMap<String, Vec<ModLevelTierRow>>,
}

static MOD_LEVEL_INDEX: OnceLock<ModLevelIndex> = OnceLock::new();

pub fn get_mod_level_index() -> &'static ModLevelIndex {
    MOD_LEVEL_INDEX.get_or_init(|| {
        let parsed: ModLevelFile = serde_json::from_str(POE2_MOD_LEVELS_JSON).unwrap_or(
            ModLevelFile {
                entries: HashMap::new(),
            },
        );
        let mut by_skeleton_any_class: HashMap<String, Vec<ModLevelTierRow>> = HashMap::new();
        for (k, rows) in &parsed.entries {
            if let Some((_, skel)) = k.split_once('|') {
                by_skeleton_any_class
                    .entry(skel.to_string())
                    .or_insert_with(|| rows.clone());
            }
        }
        ModLevelIndex {
            entries: parsed.entries,
            by_skeleton_any_class,
        }
    })
}

/// Maps a parsed PoE 2 item to the normalized `data/poe2_mod_levels.json` class key.
pub fn normalize_item_class_for_mod_levels(item: &ParsedPoe2Item) -> &'static str {
    let tc = item
        .trade_category
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let cls = item.item_class.to_ascii_lowercase();

    if tc == "accessory.ring" || cls.contains("ring") {
        return "ring";
    }
    if tc == "accessory.amulet" || cls.contains("amulet") {
        return "amulet";
    }
    if tc == "accessory.belt" || cls.contains("belt") {
        return "belt";
    }
    if tc == "armour.helmet" || cls.contains("helmet") {
        return "helmet";
    }
    if tc == "armour.chest" || cls.contains("body armour") {
        return "body_armour";
    }
    if tc == "armour.gloves" || cls.contains("glove") {
        return "gloves";
    }
    if tc == "armour.boots" || cls.contains("boot") {
        return "boots";
    }
    if tc == "armour.buckler" || cls.contains("buckler") {
        return "buckler";
    }
    if tc == "armour.shield" || cls.contains("shield") {
        return "shield";
    }
    if tc == "armour.focus" || cls.contains("focus") || cls.contains("foci") {
        return "focus";
    }
    if tc == "armour.quiver" || cls.contains("quiver") {
        return "quiver";
    }
    if tc == "weapon.bow" || cls.contains("bow") && !cls.contains("crossbow") {
        return "bow";
    }
    if tc == "weapon.crossbow" || cls.contains("crossbow") {
        return "crossbow";
    }
    if tc == "weapon.warstaff" || cls.contains("quartersta") {
        return "quarterstaff";
    }
    if tc == "weapon.spear" || cls.contains("spear") {
        return "spear";
    }
    if tc == "weapon.twomace"
        || tc == "weapon.twosword"
        || tc == "weapon.twoaxe"
        || tc == "weapon.talisman"
        || cls.contains("two hand mace")
        || cls.contains("two hand sword")
        || cls.contains("two hand axe")
        || cls.contains("talisman")
    {
        return "two_hand_mace";
    }
    if tc == "weapon.onemace"
        || tc == "weapon.onesword"
        || tc == "weapon.oneaxe"
        || tc == "weapon.dagger"
        || tc == "weapon.claw"
        || tc == "weapon.flail"
        || tc == "weapon.trap"
        || cls.contains("mace")
        || cls.contains("sword")
        || cls.contains("axe")
        || cls.contains("dagger")
        || cls.contains("claw")
        || cls.contains("flail")
        || (cls.contains("trap") && !cls.contains("gem"))
    {
        return "one_hand_mace";
    }
    if tc == "weapon.wand" || cls.contains("wand") {
        return "wand";
    }
    if tc == "weapon.staff" || cls.contains("staves") {
        return "staff";
    }
    if tc == "weapon.sceptre" || cls.contains("sceptre") {
        return "sceptre";
    }
    if tc == "jewel" || cls.contains("jewel") {
        return "jewel";
    }
    ""
}

/// Normalizes a modifier text line into the canonical `#`-skeleton used by `poe2_mod_levels.json`.
pub fn normalize_mod_level_skeleton(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        // Skip leading `+` immediately before a number
        if (ch == '+' || ch == '-') && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            out.push('#');
            continue;
        }
        if ch.is_ascii_digit() {
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            out.push('#');
            continue;
        }
        out.push(ch.to_ascii_lowercase());
        i += 1;
    }

    // Collapse multiple spaces
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl ModLevelIndex {
    pub fn resolve_mod(
        &self,
        class_key: &str,
        mod_entry: &ParsedItemMod,
    ) -> Option<ResolvedModTier> {
        self.resolve_mod_for_item(class_key, mod_entry, has_overroll_tag(mod_entry))
    }

    fn resolve_mod_for_item(
        &self,
        class_key: &str,
        mod_entry: &ParsedItemMod,
        allow_overroll: bool,
    ) -> Option<ResolvedModTier> {
        // Never fabricate explicit affix tiers for replaceable runes, skills, or enchants
        if matches!(mod_entry.group.as_str(), "rune" | "enchant" | "skill" | "implicit") {
            return None;
        }

        let skel = normalize_mod_level_skeleton(&mod_entry.text);
        if skel.is_empty() {
            return None;
        }

        let rows = if !class_key.is_empty() {
            let key = format!("{class_key}|{skel}");
            self.entries
                .get(&key)
                .or_else(|| self.by_skeleton_any_class.get(&skel))?
        } else {
            self.by_skeleton_any_class.get(&skel)?
        };

        if rows.is_empty() {
            return None;
        }

        // Vaal and Sanctified rolls can cross tier boundaries. Use the copied
        // affix, tier or original range before inferring a level from the value.
        let named = mod_entry.mod_name.as_ref().and_then(|name| {
            rows.iter().find(|r| r.n.eq_ignore_ascii_case(name.trim()))
        });
        let copied_tier = mod_entry.tier.filter(|_| allow_overroll);
        let chosen = named
            .or_else(|| copied_tier.and_then(|tier| rows.iter().find(|r| r.t == tier)))
            .or_else(|| {
                let ranges = &mod_entry.roll_ranges;
                if !allow_overroll || ranges.is_empty() {
                    return None;
                }
                rows.iter().find(|row| {
                    row.r.len() == ranges.len()
                        && row.r.iter().zip(ranges).all(|([lo, hi], range)| {
                            (lo - range.min).abs() < 1e-6 && (hi - range.max).abs() < 1e-6
                        })
                })
            })
            .or_else(|| find_best_tier_by_values(rows, &mod_entry.values, mod_entry.tier))?;

        let roll_ranges: Vec<ModRollRange> = chosen
            .r
            .iter()
            .map(|pair| ModRollRange {
                min: pair[0],
                max: pair[1],
            })
            .collect();
        let roll_percentile = compute_roll_percentile(&mod_entry.values, &roll_ranges, allow_overroll);
        let affix_kind = if chosen.k == "P" {
            "Prefix".to_string()
        } else {
            "Suffix".to_string()
        };

        Some(ResolvedModTier {
            tier: chosen.t,
            max_tier: chosen.mt,
            mod_level: chosen.lvl,
            affix_name: chosen.n.clone(),
            affix_kind,
            roll_ranges,
            roll_percentile,
        })
    }
}

fn has_overroll_tag(m: &ParsedItemMod) -> bool {
    m.sanctified || m.cultivated || m.mutated
}

fn find_best_tier_by_values<'a>(
    rows: &'a [ModLevelTierRow],
    values: &[f64],
    hint_tier: Option<u32>,
) -> Option<&'a ModLevelTierRow> {
    if values.is_empty() {
        return hint_tier
            .and_then(|t| rows.iter().find(|r| r.t == t))
            .or_else(|| rows.first());
    }

    // First look for exact containment within a tier's roll range(s), preferring highest tier (lowest `t`)
    let mut exact_matches: Vec<&ModLevelTierRow> = Vec::new();
    for r in rows {
        if r.r.is_empty() {
            continue;
        }
        let fits = if r.r.len() >= 2 && values.len() >= 2 {
            let v0 = values[0].abs();
            let v1 = values[1].abs();
            v0 >= r.r[0][0] - 0.01
                && v0 <= r.r[0][1] + 0.01
                && v1 >= r.r[1][0] - 0.01
                && v1 <= r.r[1][1] + 0.01
        } else {
            let v0 = values[0].abs();
            v0 >= r.r[0][0] - 0.01 && v0 <= r.r[0][1] + 0.01
        };
        if fits {
            exact_matches.push(r);
        }
    }

    if !exact_matches.is_empty() {
        if let Some(ht) = hint_tier {
            if let Some(found) = exact_matches.iter().find(|r| r.t == ht) {
                return Some(*found);
            }
        }
        return exact_matches.into_iter().min_by_key(|r| r.t);
    }

    // Fallback: closest tier range distance (handles catalyst quality scaling on Rings/Amulets!)
    rows.iter().min_by(|a, b| {
        let da = tier_distance(a, values);
        let db = tier_distance(b, values);
        da.partial_cmp(&db)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.t.cmp(&b.t))
    })
}

fn tier_distance(row: &ModLevelTierRow, values: &[f64]) -> f64 {
    if row.r.is_empty() || values.is_empty() {
        return f64::MAX;
    }
    let range_dist = |v: f64, lo: f64, hi: f64| -> f64 {
        if v < lo {
            lo - v
        } else if v > hi {
            v - hi
        } else {
            0.0
        }
    };
    if row.r.len() >= 2 && values.len() >= 2 {
        range_dist(values[0].abs(), row.r[0][0], row.r[0][1])
            + range_dist(values[1].abs(), row.r[1][0], row.r[1][1])
    } else {
        range_dist(values[0].abs(), row.r[0][0], row.r[0][1])
    }
}

pub fn compute_tier_roll_percentile(values: &[f64], ranges: &[ModRollRange]) -> Option<f64> {
    compute_roll_percentile(values, ranges, false)
}

/// Annotates every eligible modifier on a parsed PoE 2 item with verified PoE 2 Tier,
/// Max Tier, Mod Level (`Req iLvl`), Affix Name, Affix Kind, Roll Ranges, and Roll Percentile.
/// Preserves existing `Ctrl+Alt+C` data where present and fills in any missing fields!
pub fn annotate_item_mod_levels(item: &mut ParsedPoe2Item) {
    if item.rarity.eq_ignore_ascii_case("Unique")
        || item.rarity.eq_ignore_ascii_case("Currency")
        || item.rarity.eq_ignore_ascii_case("Gem")
    {
        return;
    }

    let class_key = normalize_item_class_for_mod_levels(item);
    let idx = get_mod_level_index();

    let item_allows_overroll = item.allows_overroll();
    for m in &mut item.mods {
        let allow_overroll = item_allows_overroll || has_overroll_tag(m);
        let Some(resolved) = idx.resolve_mod_for_item(class_key, m, allow_overroll) else {
            continue;
        };
        if m.tier.is_none() {
            m.tier = Some(resolved.tier);
        }
        m.max_tier = Some(resolved.max_tier);
        if m.mod_level.is_none() {
            m.mod_level = Some(resolved.mod_level);
        }
        if m.mod_name.is_none() && !resolved.affix_name.is_empty() {
            m.mod_name = Some(resolved.affix_name);
        }
        if m.affix_kind.is_none() {
            m.affix_kind = Some(resolved.affix_kind);
        }
        if m.roll_ranges.is_empty() {
            m.roll_ranges = resolved.roll_ranges;
            m.roll_percentile = resolved.roll_percentile;
        } else if m.roll_percentile.is_none() {
            m.roll_percentile = compute_roll_percentile(&m.values, &m.roll_ranges, allow_overroll);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;

    #[test]
    fn resolves_mod_level_tier_and_percentile_on_plain_ctrl_c_ring_and_amulet() {
        let ring_txt = r#"Item Class: Rings
Rarity: Rare
Storm Band
Breach Ring
--------
Item Level: 82
--------
Adds 27 to 42 Fire Damage to Attacks
Adds 19 to 35 Cold Damage to Attacks
+34 to Strength
"#;
        let mut ring = parse_full_poe2_item(ring_txt, None).expect("parse ring");
        annotate_item_mod_levels(&mut ring);

        let fire_mod = &ring.mods[0];
        assert_eq!(fire_mod.tier, Some(1));
        assert!(fire_mod.mod_level.unwrap_or(0) >= 70);
        assert_eq!(fire_mod.affix_kind.as_deref(), Some("Prefix"));
        assert!(fire_mod.mod_name.is_some());
        assert!(!fire_mod.roll_ranges.is_empty());
        assert!(fire_mod.roll_percentile.is_some());

        let amulet_txt = r#"Item Class: Amulets
Rarity: Rare
Soul Choker
Solar Amulet
--------
Item Level: 81
--------
+49 to Spirit
"#;
        let mut amulet = parse_full_poe2_item(amulet_txt, None).expect("parse amulet");
        annotate_item_mod_levels(&mut amulet);
        let spirit_mod = &amulet.mods[0];
        assert_eq!(spirit_mod.tier, Some(1));
        assert!(spirit_mod.mod_level.unwrap_or(0) >= 50);
    }
}
