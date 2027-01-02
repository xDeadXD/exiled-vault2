//! Inline Combined Complex-Query / Pseudo-Mod Synthesis for `Ctrl+D` Price Check.
//!
//! Automatically detects groups of 2+ related intrinsic modifiers on an inspected PoE 2 item
//! and synthesizes Combined Complex-Query rows backed by REAL PoE 2 Trade2 `weight` and `count`
//! stat groups (`query.stats[]`):
//!
//! 1. **Combined Added Elemental Damage to Attacks** (2+ Fire/Cold/Lightning flat attack mods)
//! 2. **Combined Flat Attack Damage (Physical + Elemental)** (Rings, Gloves, Quivers with 2+ flat attack mods incl. Phys)
//! 3. **Combined Total Elemental Resistances** (Fire=1, Cold=1, Lightning=1, AllEle=3)
//! 4. **Total Attributes** (Str=1, Dex=1, Int=1, AllAttr=3)
//! 5. **Combined "Gain % as Extra Elemental Damage"** (Extra Fire/Cold/Lightning)
//!
//! Supports inline `weight` (SUM) vs `count` (>=K) mode switching, mutual exclusion with member
//! rows, lossless `"Edit in Complex Query"` JSON handoff, and automatic fallback from `weight` to
//! `count` when unauthenticated GGG Trade2 returns `code: 2`.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::clipboard::{relax_filter_min, ParsedItemMod, ParsedPoe2Item, StatValueCapability};
use crate::trade::mod_scorer::{classify_poe2_slot, Poe2ItemSlot};
use crate::trade::stat_families::{
    find_family_by_id, get_stat_family_manifest, is_family_excluded_stat,
    is_family_suppressor_stat, is_inclusive_explicit_domain, normalize_domain_alias,
    split_stat_domain_and_suffix,
};
use crate::trade::stat_matcher::canonical_mod_skeleton;

// Live-verified PoE 2 `trade2/data/stats` IDs (probed directly from pathofexile.com/api/trade2/data/stats)
pub const STAT_ADDS_FIRE_ATTACK: &str = "explicit.stat_1573130764";
pub const STAT_ADDS_COLD_ATTACK: &str = "explicit.stat_4067062424";
pub const STAT_ADDS_LIGHTNING_ATTACK: &str = "explicit.stat_1754445556";
pub const STAT_ADDS_PHYS_ATTACK: &str = "explicit.stat_3032590688";

pub const STAT_FIRE_RES: &str = "explicit.stat_3372524247";
pub const STAT_COLD_RES: &str = "explicit.stat_4220027924";
pub const STAT_LIGHTNING_RES: &str = "explicit.stat_1671376347";
pub const STAT_ALL_ELE_RES: &str = "explicit.stat_2901986750";

pub const STAT_STRENGTH: &str = "explicit.stat_4080418644";
pub const STAT_DEXTERITY: &str = "explicit.stat_3261801346";
pub const STAT_INTELLIGENCE: &str = "explicit.stat_328541901";
pub const STAT_ALL_ATTRIBUTES: &str = "explicit.stat_1379411836";

pub const STAT_GAIN_EXTRA_FIRE: &str = "explicit.stat_3015669065";
pub const STAT_GAIN_EXTRA_COLD: &str = "explicit.stat_2505884597";
pub const STAT_GAIN_EXTRA_LIGHTNING: &str = "explicit.stat_3278136794";

// Live-verified official PoE 2 `pseudo` stat IDs (probed from pathofexile.com/api/trade2/data/stats)
pub const PSEUDO_TOTAL_FIRE_RES: &str = "pseudo.pseudo_total_fire_resistance";
pub const PSEUDO_TOTAL_COLD_RES: &str = "pseudo.pseudo_total_cold_resistance";
pub const PSEUDO_TOTAL_LIGHTNING_RES: &str = "pseudo.pseudo_total_lightning_resistance";
pub const PSEUDO_TOTAL_CHAOS_RES: &str = "pseudo.pseudo_total_chaos_resistance";
pub const PSEUDO_TOTAL_ALL_ELE_RES: &str = "pseudo.pseudo_total_all_elemental_resistances";
pub const PSEUDO_TOTAL_ELE_RES: &str = "pseudo.pseudo_total_elemental_resistance";
pub const PSEUDO_TOTAL_STRENGTH: &str = "pseudo.pseudo_total_strength";
pub const PSEUDO_TOTAL_DEXTERITY: &str = "pseudo.pseudo_total_dexterity";
pub const PSEUDO_TOTAL_INTELLIGENCE: &str = "pseudo.pseudo_total_intelligence";
pub const PSEUDO_TOTAL_ALL_ATTRIBUTES: &str = "pseudo.pseudo_total_all_attributes";
pub const PSEUDO_TOTAL_ATTRIBUTES: &str = "pseudo.pseudo_total_attributes";
pub const PSEUDO_TOTAL_LIFE: &str = "pseudo.pseudo_total_life";
pub const PSEUDO_TOTAL_MANA: &str = "pseudo.pseudo_total_mana";
pub const PSEUDO_TOTAL_ES: &str = "pseudo.pseudo_total_energy_shield";
pub const PSEUDO_INCREASED_ES: &str = "pseudo.pseudo_increased_energy_shield";
pub const PSEUDO_INCREASED_MOVEMENT_SPEED: &str = "pseudo.pseudo_increased_movement_speed";

fn pseudo_id_available(id: &str, known_ids: Option<&HashSet<String>>) -> bool {
    known_ids.map(|set| set.contains(id)).unwrap_or(true)
}

/// Maps a canonical lowercase modifier skeleton to an official PoE 2 `pseudo.pseudo_*` stat ID
/// when GGG provides one in live `trade2/data/stats`.
pub fn resolve_official_pseudo_stat(
    skeleton: &str,
    slot: Poe2ItemSlot,
    known_ids: Option<&HashSet<String>>,
) -> Option<&'static str> {
    let is_armour_slot = matches!(
        slot,
        Poe2ItemSlot::BodyArmour
            | Poe2ItemSlot::Helmet
            | Poe2ItemSlot::Gloves
            | Poe2ItemSlot::Boots
            | Poe2ItemSlot::Shield
            | Poe2ItemSlot::Focus
    );
    let candidate = match skeleton.trim() {
        "#% to fire resistance" => Some(PSEUDO_TOTAL_FIRE_RES),
        "#% to cold resistance" => Some(PSEUDO_TOTAL_COLD_RES),
        "#% to lightning resistance" => Some(PSEUDO_TOTAL_LIGHTNING_RES),
        "#% to chaos resistance" => Some(PSEUDO_TOTAL_CHAOS_RES),
        "#% to all elemental resistances" => Some(PSEUDO_TOTAL_ALL_ELE_RES),
        "# to strength" => Some(PSEUDO_TOTAL_STRENGTH),
        "# to dexterity" => Some(PSEUDO_TOTAL_DEXTERITY),
        "# to intelligence" => Some(PSEUDO_TOTAL_INTELLIGENCE),
        "# to all attributes" => Some(PSEUDO_TOTAL_ALL_ATTRIBUTES),
        "# to maximum life" => Some(PSEUDO_TOTAL_LIFE),
        "# to maximum mana" => Some(PSEUDO_TOTAL_MANA),
        "# to maximum energy shield" if !is_armour_slot => Some(PSEUDO_TOTAL_ES),
        "#% increased maximum energy shield" if !is_armour_slot => Some(PSEUDO_INCREASED_ES),
        "#% increased movement speed" => Some(PSEUDO_INCREASED_MOVEMENT_SPEED),
        _ => None,
    }?;
    if pseudo_id_available(candidate, known_ids) {
        Some(candidate)
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CombinedStatEntry {
    pub id: String,
    pub weight: f64,
    pub label: String,
    /// Original item roll for this specific member stat (used to proportionally scale
    /// anonymous `count` fallback bounds without exceeding legal implicit roll caps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_value: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CombinedModFilter {
    /// Stable ID, e.g. `"combined_ele_attack_dmg"`, `"combined_ele_res"`.
    pub id: String,
    pub family: String,
    pub label: String,
    pub summary_text: String,
    /// Indices into `parsed_item.mods` covered by this combined group (for mutual exclusion).
    pub member_mod_indices: Vec<usize>,
    /// `"weight"` (Trade2 Weighted Sum) or `"count"` (Trade2 Count >= K).
    pub mode: String,
    /// Minimum matching stat count when `mode == "count"` (or fallback on unauth `code: 2`).
    pub count_min: u32,
    /// Raw computed combined value on the inspected item (e.g., sum of avg attack damages or total % ele res).
    pub total_value: f64,
    /// Editable filter min (relaxed by default for `weight` mode).
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Suggested per-stat minimum roll when running in `count` mode.
    pub per_stat_min: Option<f64>,
    pub stat_entries: Vec<CombinedStatEntry>,
    pub enabled: bool,
    pub weight_score: f64,
    pub value_reason: String,
    /// True when this row merges 2+ duplicate/hybrid occurrences of the exact same stat (`⟑`).
    #[serde(default)]
    pub is_same_stat_merge: bool,
    /// Compact tier display for merged rows (e.g. `"P + S1"`, `"Im + D"`).
    #[serde(default)]
    pub merged_tier_label: Option<String>,
    /// Transparent additive 0.0–5.0 score breakdown (e.g. `"3.8 + 5.0"`).
    #[serde(default)]
    pub merged_score_breakdown: Option<String>,
    /// Overall 0.0–5.0 Evaluate score for this row.
    #[serde(default)]
    pub score_5: f64,
    /// Clean merged display text (e.g. `"46% increased Attack Speed"`).
    #[serde(default)]
    pub merged_display_text: Option<String>,
    /// When all merged members share ONE exact Trade2 stat ID (and same stat group), emit directly into `stats[0]` (`and`).
    #[serde(default)]
    pub single_stat_id: Option<String>,
    /// Official live PoE 2 `pseudo.pseudo_*` stat ID when GGG provides one (preferred over `weight`
    /// groups so both logged-in and anonymous users get 0-complexity Implicit + Explicit totals).
    #[serde(default)]
    pub pseudo_stat_id: Option<String>,
}

/// Scans an inspected PoE 2 item's intrinsic modifiers (excluding replaceable socketed runes/enchants)
/// and synthesizes all applicable Combined Complex-Query rows.
#[allow(dead_code)]
pub fn synthesize_combined_mods(item: &ParsedPoe2Item, relax_pct: f64) -> Vec<CombinedModFilter> {
    synthesize_combined_mods_with_known_stats(item, relax_pct, None)
}

/// Same as `synthesize_combined_mods`, verifying official `pseudo` stat availability against the
/// live-synced `trade2/data/stats` ID set when provided.
pub fn synthesize_combined_mods_with_known_stats(
    item: &ParsedPoe2Item,
    relax_pct: f64,
    known_stat_ids: Option<&HashSet<String>>,
) -> Vec<CombinedModFilter> {
    if item.rarity.eq_ignore_ascii_case("Currency") || item.rarity.eq_ignore_ascii_case("Gem") {
        return Vec::new();
    }

    let slot = classify_poe2_slot(item);
    if matches!(
        slot,
        Poe2ItemSlot::Waystone | Poe2ItemSlot::Tablet | Poe2ItemSlot::FlaskOrCharm
    ) {
        return Vec::new();
    }

    let mut out: Vec<CombinedModFilter> =
        synthesize_same_stat_merges_with_known_stats(item, relax_pct, slot, known_stat_ids);
    if let Some(attributes) = total_attributes(item, relax_pct, known_stat_ids) {
        out.push(attributes);
    }
    if item.rarity.eq_ignore_ascii_case("Unique") {
        return out;
    }

    let mut ele_atk_members: Vec<(usize, f64)> = Vec::new();
    let mut phys_atk_members: Vec<(usize, f64)> = Vec::new();
    let mut ele_res_members: Vec<(usize, f64)> = Vec::new();
    let mut extra_ele_members: Vec<(usize, f64)> = Vec::new();

    for (idx, m) in item.mods.iter().enumerate() {
        // Strictly exclude replaceable socketed runes, enchants, and granted skills
        if matches!(m.group.as_str(), "rune" | "enchant" | "skill") {
            continue;
        }
        let Some(val) = m.primary_value.filter(|v| v.is_finite() && *v != 0.0) else {
            continue;
        };
        let skel = canonical_mod_skeleton(&m.text);
        let skel = skel.trim();

        // 1. Flat Added Damage to Attacks (strict skeleton: skip local weapon damage which is captured by pDPS/eDPS)
        match skel {
            "adds # to # fire damage to attacks"
            | "adds # to # cold damage to attacks"
            | "adds # to # lightning damage to attacks"
                if val > 0.0 =>
            {
                ele_atk_members.push((idx, val));
                continue;
            }
            "adds # to # physical damage to attacks" if val > 0.0 => {
                phys_atk_members.push((idx, val));
                continue;
            }
            // 2. Player Elemental Resistances ONLY (strict skeleton prevents Allies/Minions/Totems/Conditional leaks!)
            "#% to all elemental resistances" => {
                ele_res_members.push((idx, val * 3.0));
                continue;
            }
            "#% to fire resistance"
            | "#% to cold resistance"
            | "#% to lightning resistance" => {
                ele_res_members.push((idx, val));
                continue;
            }
            // 4. Gain % of Damage as Extra Fire/Cold/Lightning Damage
            "gain #% of damage as extra fire damage"
            | "gain #% of damage as extra cold damage"
            | "gain #% of damage as extra lightning damage"
                if val > 0.0 =>
            {
                extra_ele_members.push((idx, val));
                continue;
            }
            _ => {}
        }
    }

    // A. Combined Added Elemental Damage to Attacks (2+ Fire/Cold/Lightning attack mods)
    if ele_atk_members.len() >= 2 {
        let total: f64 = ele_atk_members.iter().map(|(_, v)| *v).sum();
        let min_member = ele_atk_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let mut ele_entries = vec![
            CombinedStatEntry {
                id: STAT_ADDS_FIRE_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Fire Damage to Attacks".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_ADDS_COLD_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Cold Damage to Attacks".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_ADDS_LIGHTNING_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Lightning Damage to Attacks".to_string(),
                member_value: None,
            },
        ];
        let active_predicates =
            accumulate_cross_family_members(item, &ele_atk_members, &mut ele_entries, |skel| {
                match skel {
                    "adds # to # fire damage to attacks" => Some((STAT_ADDS_FIRE_ATTACK, 1.0)),
                    "adds # to # cold damage to attacks" => Some((STAT_ADDS_COLD_ATTACK, 1.0)),
                    "adds # to # lightning damage to attacks" => {
                        Some((STAT_ADDS_LIGHTNING_ATTACK, 1.0))
                    }
                    _ => None,
                }
            });
        let count_min = active_predicates.clamp(1, ele_entries.len()) as u32;
        let score = if total >= 50.0 {
            86.0
        } else if total >= 34.0 {
            76.0
        } else if total >= 19.0 {
            68.0
        } else {
            48.0
        };
        let reason = if score >= 66.0 {
            format!(
                "Combined {} flat elemental attack rolls (Avg {:.0}) — matches cross-element equivalents",
                ele_atk_members.len(),
                total
            )
        } else {
            format!(
                "Combined {} flat elemental attack rolls (Avg {:.0}) — modest total roll",
                ele_atk_members.len(),
                total
            )
        };
        out.push(CombinedModFilter {
            id: "combined_ele_attack_dmg".to_string(),
            family: "ele_attack_dmg".to_string(),
            label: "Combined Added Elemental Damage to Attacks".to_string(),
            summary_text: format!(
                "Combined Added Elemental Damage to Attacks ({} mods · Avg {:.0})",
                ele_atk_members.len(),
                total
            ),
            member_mod_indices: ele_atk_members.iter().map(|(i, _)| *i).collect(),
            mode: "weight".to_string(),
            count_min,
            total_value: round1(total),
            min: Some(relax_filter_min(total, relax_pct)),
            max: None,
            per_stat_min: Some(relax_filter_min(min_member, 0.15)),
            stat_entries: ele_entries,
            enabled: false,
            weight_score: score,
            value_reason: reason,
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
            pseudo_stat_id: None,
        });
    }

    // B. Combined Flat Attack Damage (Physical + Elemental) on Rings, Gloves, Quivers
    if matches!(
        slot,
        Poe2ItemSlot::Ring | Poe2ItemSlot::Gloves | Poe2ItemSlot::Quiver
    ) && !phys_atk_members.is_empty()
        && (phys_atk_members.len() + ele_atk_members.len()) >= 2
    {
        let mut all_atk = phys_atk_members.clone();
        all_atk.extend(ele_atk_members.iter().copied());
        all_atk.sort_by_key(|(i, _)| *i);
        let total: f64 = all_atk.iter().map(|(_, v)| *v).sum();
        let min_member = all_atk
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let score = if total >= 50.0 {
            87.0
        } else if total >= 34.0 {
            77.0
        } else if total >= 19.0 {
            68.0
        } else {
            46.0
        };
        let mut flat_entries = vec![
            CombinedStatEntry {
                id: STAT_ADDS_PHYS_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Physical Damage to Attacks".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_ADDS_FIRE_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Fire Damage to Attacks".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_ADDS_COLD_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Cold Damage to Attacks".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_ADDS_LIGHTNING_ATTACK.to_string(),
                weight: 1.0,
                label: "Adds # to # Lightning Damage to Attacks".to_string(),
                member_value: None,
            },
        ];
        // Include any implicit flat attack stat (never duplicate fractured/crafted/desecrated on top of explicit).
        let active_predicates =
            accumulate_cross_family_members(item, &all_atk, &mut flat_entries, |skel| match skel {
                "adds # to # physical damage to attacks" => Some((STAT_ADDS_PHYS_ATTACK, 1.0)),
                "adds # to # fire damage to attacks" => Some((STAT_ADDS_FIRE_ATTACK, 1.0)),
                "adds # to # cold damage to attacks" => Some((STAT_ADDS_COLD_ATTACK, 1.0)),
                "adds # to # lightning damage to attacks" => {
                    Some((STAT_ADDS_LIGHTNING_ATTACK, 1.0))
                }
                _ => None,
            });
        let count_min = active_predicates.clamp(1, flat_entries.len()) as u32;
        out.push(CombinedModFilter {
            id: "combined_flat_attack_dmg".to_string(),
            family: "flat_attack_dmg".to_string(),
            label: "Combined Flat Attack Damage (Phys + Ele)".to_string(),
            summary_text: format!(
                "Combined Flat Attack Damage ({} mods · Avg {:.0})",
                all_atk.len(),
                total
            ),
            member_mod_indices: all_atk.iter().map(|(i, _)| *i).collect(),
            mode: "weight".to_string(),
            count_min,
            total_value: round1(total),
            min: Some(relax_filter_min(total, relax_pct)),
            max: None,
            per_stat_min: Some(relax_filter_min(min_member, 0.15)),
            stat_entries: flat_entries,
            enabled: false,
            weight_score: score,
            value_reason: format!(
                "Combined {} flat physical & elemental attack rolls (Avg {:.0})",
                all_atk.len(),
                total
            ),
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
            pseudo_stat_id: None,
        });
    }

    // C. Total Elemental Resistance (>= 1 elemental resistance mod) -> ALWAYS backed by official
    // singular `pseudo.pseudo_total_elemental_resistance` (NEVER `pseudo_total_all_elemental_resistances`,
    // which requires all 3 elements and breaks single-resistance searches).
    if !ele_res_members.is_empty() {
        let total: f64 = ele_res_members.iter().map(|(_, v)| *v).sum();
        if total > 0.0 {
        let min_member = ele_res_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let single_is_all_res = ele_res_members.len() == 1
            && item.mods[ele_res_members[0].0]
                .text
                .to_ascii_lowercase()
                .contains("to all elemental resistances");
        let score = if ele_res_members.len() == 1 {
            if single_is_all_res {
                if total >= 42.0 {
                    80.0
                } else if total >= 30.0 {
                    70.0
                } else if total >= 21.0 {
                    56.0
                } else {
                    38.0
                }
            } else if total >= 38.0 {
                74.0
            } else if total >= 30.0 {
                64.0
            } else if total >= 22.0 {
                50.0
            } else {
                30.0
            }
        } else if total >= 100.0 {
            84.0
        } else if total >= 72.0 {
            75.0
        } else if total >= 55.0 {
            68.0
        } else if total >= 42.0 {
            54.0
        } else {
            38.0
        };
        let pseudo_ele_res = if pseudo_id_available(PSEUDO_TOTAL_ELE_RES, known_stat_ids) {
            Some(PSEUDO_TOTAL_ELE_RES.to_string())
        } else {
            None
        };
        let mut res_entries = vec![
            CombinedStatEntry {
                id: STAT_FIRE_RES.to_string(),
                weight: 1.0,
                label: "+#% to Fire Resistance".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_COLD_RES.to_string(),
                weight: 1.0,
                label: "+#% to Cold Resistance".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_LIGHTNING_RES.to_string(),
                weight: 1.0,
                label: "+#% to Lightning Resistance".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_ALL_ELE_RES.to_string(),
                weight: 3.0,
                label: "+#% to all Elemental Resistances".to_string(),
                member_value: None,
            },
        ];
        let active_predicates =
            accumulate_cross_family_members(item, &ele_res_members, &mut res_entries, |skel| {
                match skel {
                    "#% to fire resistance" => Some((STAT_FIRE_RES, 1.0)),
                    "#% to cold resistance" => Some((STAT_COLD_RES, 1.0)),
                    "#% to lightning resistance" => Some((STAT_LIGHTNING_RES, 1.0)),
                    "#% to all elemental resistances" => Some((STAT_ALL_ELE_RES, 3.0)),
                    _ => None,
                }
            });
        let count_min = active_predicates.clamp(1, res_entries.len()) as u32;
        let summary_text = if ele_res_members.len() == 1 {
            format!("+{total:.0}% Total Elemental Resistance")
        } else {
            format!(
                "+{total:.0}% Total Elemental Resistance ({} mods)",
                ele_res_members.len()
            )
        };
        out.push(CombinedModFilter {
            id: "combined_ele_res".to_string(),
            family: "ele_res".to_string(),
            label: "Total Elemental Resistance".to_string(),
            summary_text,
            member_mod_indices: ele_res_members.iter().map(|(i, _)| *i).collect(),
            mode: "weight".to_string(),
            count_min,
            total_value: round1(total),
            min: Some(relax_filter_min(total, relax_pct)),
            max: None,
            per_stat_min: Some(relax_filter_min(min_member.min(45.0), 0.15)),
            stat_entries: res_entries,
            enabled: false,
            weight_score: score,
            value_reason: if score >= 66.0 {
                if ele_res_members.len() == 1 {
                    format!("Total Elemental Resistance (+{total:.0}%)")
                } else {
                    format!(
                        "High Total Elemental Resistance (+{total:.0}%) across {} mods",
                        ele_res_members.len()
                    )
                }
            } else {
                format!("Total Elemental Resistance (+{total:.0}%) — modest roll")
            },
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
            pseudo_stat_id: pseudo_ele_res,
        });
        }
    }


    // E. Combined "Gain % as Extra Elemental Damage" (2+ extra ele mods)
    if extra_ele_members.len() >= 2 {
        let total: f64 = extra_ele_members.iter().map(|(_, v)| *v).sum();
        let min_member = extra_ele_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let mut extra_entries = vec![
            CombinedStatEntry {
                id: STAT_GAIN_EXTRA_FIRE.to_string(),
                weight: 1.0,
                label: "Gain #% of Damage as Extra Fire Damage".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_GAIN_EXTRA_COLD.to_string(),
                weight: 1.0,
                label: "Gain #% of Damage as Extra Cold Damage".to_string(),
                member_value: None,
            },
            CombinedStatEntry {
                id: STAT_GAIN_EXTRA_LIGHTNING.to_string(),
                weight: 1.0,
                label: "Gain #% of Damage as Extra Lightning Damage".to_string(),
                member_value: None,
            },
        ];
        let active_predicates = accumulate_cross_family_members(
            item,
            &extra_ele_members,
            &mut extra_entries,
            |skel| match skel {
                "gain #% of damage as extra fire damage" => Some((STAT_GAIN_EXTRA_FIRE, 1.0)),
                "gain #% of damage as extra cold damage" => Some((STAT_GAIN_EXTRA_COLD, 1.0)),
                "gain #% of damage as extra lightning damage" => {
                    Some((STAT_GAIN_EXTRA_LIGHTNING, 1.0))
                }
                _ => None,
            },
        );
        let count_min = active_predicates.clamp(1, extra_entries.len()) as u32;
        let score = if total >= 35.0 {
            88.0
        } else if total >= 22.0 {
            78.0
        } else {
            66.0
        };
        out.push(CombinedModFilter {
            id: "combined_extra_ele_dmg".to_string(),
            family: "extra_ele_dmg".to_string(),
            label: "Combined Gain % as Extra Elemental Damage".to_string(),
            summary_text: format!(
                "Combined Gain as Extra Elemental Damage ({} mods · +{:.0}%)",
                extra_ele_members.len(),
                total
            ),
            member_mod_indices: extra_ele_members.iter().map(|(i, _)| *i).collect(),
            mode: "weight".to_string(),
            count_min,
            total_value: round1(total),
            min: Some(relax_filter_min(total, relax_pct)),
            max: None,
            per_stat_min: Some(relax_filter_min(min_member, 0.15)),
            stat_entries: extra_entries,
            enabled: false,
            weight_score: score,
            value_reason: format!(
                "High-demand Gain % Extra Elemental Damage (+{total:.0}% across {} mods)",
                extra_ele_members.len()
            ),
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
            pseudo_stat_id: None,
        });
    }

    out
}

/// Scales a member roll proportionally to `cf.min / cf.total_value`, strictly clamped to
/// `<= member_roll` so anonymous `count` fallback NEVER demands an impossible implicit roll.
fn proportional_member_count_min(member_roll: f64, cf_min: Option<f64>, raw_total: f64) -> Option<f64> {
    if !member_roll.is_finite() || member_roll <= 0.0 {
        return None;
    }
    let scale = match cf_min.filter(|v| v.is_finite() && *v > 0.0) {
        Some(target) if raw_total.is_finite() && raw_total > 0.0 => (target / raw_total).clamp(0.0, 1.0),
        _ => 0.90,
    };
    let raw_scaled = (member_roll * scale).min(member_roll);
    let rounded = if member_roll >= 10.0 && member_roll.fract().abs() < 1e-6 {
        (raw_scaled + 1e-9).floor()
    } else {
        ((raw_scaled * 100.0) + 1e-9).floor() / 100.0
    };
    let clamped = rounded.min(member_roll);
    if clamped > 0.0 {
        Some(clamped)
    } else {
        None
    }
}

/// Serializes an enabled `CombinedModFilter` into an official PoE 2 Trade2 `query.stats[]` group
/// (`type: "weight"` or `type: "count"`), deduplicating stat IDs and scaling per-member bounds
/// proportionally in `count` mode.
pub fn build_trade2_combined_stat_group(cf: &CombinedModFilter, force_count_mode: bool) -> Value {
    let use_count = force_count_mode || cf.mode.eq_ignore_ascii_case("count");

    // Deduplicate stat entries by ID so GGG's validator never sees duplicate IDs in one group
    let mut seen_ids: HashSet<&str> = HashSet::new();
    let unique_entries: Vec<&CombinedStatEntry> = cf
        .stat_entries
        .iter()
        .filter(|e| !e.id.trim().is_empty() && seen_ids.insert(e.id.as_str()))
        .collect();

    if use_count {
        let filters: Vec<Value> = unique_entries
            .iter()
            .map(|entry| {
                let mut val = serde_json::Map::new();
                let per_stat = cf.per_stat_min.filter(|v| v.is_finite());
                let entry_min = if cf.mode.eq_ignore_ascii_case("count") {
                    per_stat
                } else {
                    entry.member_value
                        .and_then(|roll| proportional_member_count_min(roll, cf.min, cf.total_value))
                        .or(per_stat)
                };
                if let Some(pmin) = entry_min {
                    val.insert("min".to_string(), json!(pmin));
                }
                let mut obj = serde_json::Map::new();
                obj.insert("id".to_string(), json!(entry.id));
                if !val.is_empty() {
                    obj.insert("value".to_string(), Value::Object(val));
                }
                obj.insert("disabled".to_string(), json!(false));
                Value::Object(obj)
            })
            .collect();

        let clamped_min = cf.count_min.clamp(1, unique_entries.len().max(1) as u32);
        json!({
            "type": "count",
            "value": { "min": clamped_min },
            "filters": filters,
            "disabled": false
        })
    } else {
        let filters: Vec<Value> = unique_entries
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "value": { "weight": entry.weight },
                    "disabled": false
                })
            })
            .collect();

        let mut val = serde_json::Map::new();
        if let Some(min) = cf.min.filter(|v| v.is_finite()) {
            val.insert("min".to_string(), json!(min));
        }
        if let Some(max) = cf.max.filter(|v| v.is_finite()) {
            val.insert("max".to_string(), json!(max));
        }

        let mut group = serde_json::Map::new();
        group.insert("type".to_string(), json!("weight"));
        if !val.is_empty() {
            group.insert("value".to_string(), Value::Object(val));
        }
        group.insert("filters".to_string(), Value::Array(filters));
        group.insert("disabled".to_string(), json!(false));
        Value::Object(group)
    }
}

/// Accumulates real member rolls into disjoint cross-element `CombinedStatEntry` buckets,
/// appending only independent `implicit` stats and NEVER duplicating `fractured`/`crafted`/`desecrated`
/// on top of inclusive `explicit` entries. Returns the count of distinct active predicates present.
fn accumulate_cross_family_members<F>(
    item: &ParsedPoe2Item,
    members: &[(usize, f64)],
    entries: &mut Vec<CombinedStatEntry>,
    map_explicit: F,
) -> usize
where
    F: Fn(&str) -> Option<(&'static str, f64)>,
{
    let mut active_ids: HashSet<String> = HashSet::new();
    for &(m_idx, _) in members {
        let m = &item.mods[m_idx];
        let roll = m.primary_value.map(f64::abs).filter(|v| v.is_finite() && *v > 0.0);
        let skel = canonical_mod_skeleton(&m.text);
        let skel_trim = skel.trim();
        let norm_grp = normalize_domain_alias(&m.group);

        if norm_grp == "implicit" {
            if let Some(ref sid) = m.stat_id {
                let w = map_explicit(skel_trim).map(|(_, w)| w).unwrap_or(1.0);
                if let Some(existing) = entries.iter_mut().find(|e| e.id == *sid) {
                    if let Some(add) = roll {
                        existing.member_value = Some(round2(existing.member_value.unwrap_or(0.0) + add));
                    }
                } else {
                    entries.push(CombinedStatEntry {
                        id: sid.clone(),
                        weight: w,
                        label: m.stat_text.clone().unwrap_or_else(|| m.text.clone()),
                        member_value: roll,
                    });
                }
                active_ids.insert(sid.clone());
                continue;
            }
        }

        // Explicit, fractured, crafted, desecrated all aggregate onto the inclusive explicit ID.
        if let Some((exp_id, _)) = map_explicit(skel_trim) {
            if let Some(existing) = entries.iter_mut().find(|e| e.id == exp_id) {
                if let Some(add) = roll {
                    existing.member_value = Some(round2(existing.member_value.unwrap_or(0.0) + add));
                }
            }
            active_ids.insert(exp_id.to_string());
        }
    }
    active_ids.len().max(1)
}

// The official total is useful even with just one roll. The optional count
// fallback must only contain predicates actually contributed by this item.
fn total_attributes(
    item: &ParsedPoe2Item,
    relax_pct: f64,
    known_ids: Option<&HashSet<String>>,
) -> Option<CombinedModFilter> {
    let mut members = Vec::new();
    let mut entries: Vec<CombinedStatEntry> = Vec::new();
    let mut total = 0.0;
    for (index, m) in item.mods.iter().enumerate() {
        if matches!(m.group.as_str(), "rune" | "enchant" | "skill") || m.is_bonded {
            continue;
        }
        let Some(roll) = m.primary_value.filter(|v| v.is_finite() && *v != 0.0) else {
            continue;
        };
        let suffix = m.stat_id.as_deref().and_then(|s| s.split_once('.')).map(|p| p.1);
        let skel = canonical_mod_skeleton(&m.text);
        let (id, weight) = match (suffix, skel.trim()) {
            (Some("stat_4080418644"), _) | (_, "# to strength") => (STAT_STRENGTH, 1.0),
            (Some("stat_3261801346"), _) | (_, "# to dexterity") => (STAT_DEXTERITY, 1.0),
            (Some("stat_328541901"), _) | (_, "# to intelligence") => (STAT_INTELLIGENCE, 1.0),
            (Some("stat_1379411836" | "stat_2897413282"), _) | (_, "# to all attributes") => (STAT_ALL_ATTRIBUTES, 3.0),
            _ => continue,
        };
        let domain = if m.group == "implicit" { "implicit" } else { "explicit" };
        let suffix = suffix.unwrap_or_else(|| id.trim_start_matches("explicit."));
        let id = format!("{domain}.{suffix}");
        members.push(index);
        total += roll * weight;
        if let Some(existing) = entries.iter_mut().find(|e| e.id == id) {
            existing.member_value = Some(existing.member_value.unwrap_or_default() + roll);
        } else {
            entries.push(CombinedStatEntry {
                id,
                weight,
                label: m.text.clone(),
                member_value: Some(roll),
            });
        }
    }
    if total <= 0.0 {
        return None;
    }
    let direct = pseudo_id_available(PSEUDO_TOTAL_ATTRIBUTES, known_ids);
    let score = if !direct || members.len() == 1 {
        42.0
    } else if total >= 75.0 {
        78.0
    } else if total >= 55.0 {
        67.0
    } else {
        42.0
    };
    let per_stat_min = entries.iter().filter_map(|e| e.member_value)
        .reduce(f64::min).map(|v| relax_filter_min(v, relax_pct));
    Some(CombinedModFilter {
        id: "combined_attributes".into(),
        family: "attributes".into(),
        label: "Total Attributes".into(),
        summary_text: format!("+{total:.0} Total Attributes"),
        member_mod_indices: members,
        mode: if direct { "weight" } else { "count" }.into(),
        count_min: entries.len() as u32,
        total_value: round1(total),
        min: Some(relax_filter_min(total, relax_pct)),
        max: None,
        per_stat_min,
        stat_entries: entries,
        enabled: false,
        weight_score: score,
        value_reason: "Strength + Dexterity + Intelligence. All Attributes counts three times.".into(),
        is_same_stat_merge: false,
        merged_tier_label: None,
        merged_score_breakdown: None,
        score_5: weight_to_score_5(score),
        merged_display_text: None,
        single_stat_id: None,
        pseudo_stat_id: direct.then(|| PSEUDO_TOTAL_ATTRIBUTES.to_string()),
    })
}

fn format_source_label(group: &str) -> &'static str {
    match normalize_domain_alias(group) {
        "implicit" => "Implicit",
        "explicit" => "Explicit",
        "fractured" => "Fractured",
        "crafted" => "Crafted",
        "desecrated" => "Desecrated",
        "rune" => "Rune",
        "enchant" => "Enchant",
        _ => "Mod",
    }
}

fn looks_like_rarity_suppressor_text(lower: &str) -> bool {
    lower.contains("rarity of items found")
        && (lower.contains("other modifier")
            || lower.contains("do not apply")
            || lower.contains("cannot be increased")
            || lower.contains("prevent")
            || lower.contains("unaffected"))
}

fn looks_like_excluded_rarity_text(lower: &str) -> bool {
    lower.contains("in this area")
        || lower.contains("map boss")
        || lower.contains("low life")
        || lower.contains("per socket")
        || lower.contains("critical")
        || lower.contains("monster")
}

/// Detects verified multi-domain additive families (e.g. `Total Item Rarity`, exact 4-term
/// `explicit + implicit + rune + enchant`) AND generic same-stat merges (`⟑`), summing signed
/// scalar values once per distinct physical line, including runes & qualifying enchants, never
/// adding synthetic explicit siblings or inventing pseudos, and withholding automatic totals
/// whenever a suppressor or unresolved conflicting modifier is present.
#[allow(dead_code)]
pub fn synthesize_same_stat_merges(
    item: &ParsedPoe2Item,
    relax_pct: f64,
) -> Vec<CombinedModFilter> {
    let slot = classify_poe2_slot(item);
    synthesize_same_stat_merges_with_known_stats(item, relax_pct, slot, None)
}

fn synthesize_same_stat_merges_with_known_stats(
    item: &ParsedPoe2Item,
    relax_pct: f64,
    slot: Poe2ItemSlot,
    known_stat_ids: Option<&HashSet<String>>,
) -> Vec<CombinedModFilter> {
    let mut out = Vec::new();
    let mut claimed_mod_indices: HashSet<usize> = HashSet::new();

    // 1. Verified multi-domain additive families from `data/trade_stat_families.json`
    //    Count contributing item lines, not the number of possible Trade filters.
    for fam in &get_stat_family_manifest().families {
        let mut has_suppressor = false;
        let mut has_unresolved_conflict = false;
        let mut eligible: Vec<(usize, &ParsedItemMod, f64)> = Vec::new();
        let mut family_touched: Vec<usize> = Vec::new();

        for (idx, m) in item.mods.iter().enumerate() {
            if m.group == "skill" {
                continue;
            }
            let lower = m.text.to_ascii_lowercase();
            if let Some(ref sid) = m.stat_id {
                if is_family_suppressor_stat(fam, sid) {
                    has_suppressor = true;
                    family_touched.push(idx);
                    continue;
                }
                if is_family_excluded_stat(fam, sid) {
                    continue;
                }
                if let Some((_dom, suf)) = split_stat_domain_and_suffix(sid) {
                    if suf == fam.suffix {
                        family_touched.push(idx);
                        let norm_grp = normalize_domain_alias(&m.group);
                        let numeric_ok = matches!(
                            m.value_capability,
                            StatValueCapability::Numeric | StatValueCapability::NumericAndOption
                        );
                        if !numeric_ok
                            || !fam
                                .included_source_groups
                                .iter()
                                .any(|g| g.eq_ignore_ascii_case(norm_grp))
                        {
                            has_unresolved_conflict = true;
                            continue;
                        }
                        if let Some(val) = m.primary_value.filter(|v| v.is_finite()) {
                            eligible.push((idx, m, val));
                        } else {
                            has_unresolved_conflict = true;
                        }
                    }
                }
            } else if fam.id == "item_rarity" {
                if looks_like_rarity_suppressor_text(&lower) {
                    has_suppressor = true;
                    family_touched.push(idx);
                } else if lower.contains("rarity of items found")
                    && !looks_like_excluded_rarity_text(&lower)
                {
                    // Unresolved or ambiguous unconditional rarity line -> withhold total.
                    has_unresolved_conflict = true;
                    family_touched.push(idx);
                }
            }
        }

        if has_suppressor || has_unresolved_conflict {
            // Withhold automatic effective total and prevent fallback generic merge from firing.
            for idx in family_touched {
                claimed_mod_indices.insert(idx);
            }
            continue;
        }
        if eligible.len() < 2 {
            continue;
        }

        let total_value = round2(eligible.iter().map(|(_, _, v)| *v).sum::<f64>());

        for &(idx, _, _) in &eligible {
            claimed_mod_indices.insert(idx);
        }

        // Accumulate real per-domain rolls without manufacturing any missing domain values.
        let mut domain_totals: BTreeMap<&str, (f64, bool)> = BTreeMap::new();
        for &(_, m, v) in &eligible {
            let norm_grp = normalize_domain_alias(&m.group);
            let target_dom = if norm_grp == "explicit" || is_inclusive_explicit_domain(norm_grp) {
                "explicit"
            } else {
                norm_grp
            };
            let entry = domain_totals.entry(target_dom).or_insert((0.0, false));
            entry.0 = round2(entry.0 + v);
            entry.1 = true;
        }

        let mut stat_entries: Vec<CombinedStatEntry> = Vec::with_capacity(fam.total_group_term_ids.len());
        let mut distinct_active_domains: usize = 0;
        for tid in &fam.total_group_term_ids {
            let dom = split_stat_domain_and_suffix(tid).map(|(d, _)| d).unwrap_or("");
            let real_val = domain_totals
                .get(dom)
                .filter(|(_, present)| *present)
                .map(|(sum, _)| *sum);
            if real_val.is_some() {
                distinct_active_domains += 1;
            }
            stat_entries.push(CombinedStatEntry {
                id: tid.clone(),
                weight: 1.0,
                label: format!("{} ({})", fam.display_template, format_source_label(dom)),
                member_value: real_val.filter(|v| *v > 0.0),
            });
        }

        let indices: Vec<usize> = eligible.iter().map(|(i, _, _)| *i).collect();
        let members: Vec<&ParsedItemMod> = eligible.iter().map(|(_, m, _)| *m).collect();
        let tier_label = build_merged_tier_label(&members);
        let min_member = eligible
            .iter()
            .map(|(_, _, v)| v.abs())
            .filter(|v| *v > 0.0)
            .fold(f64::INFINITY, f64::min);
        let parts_summary: Vec<String> = eligible
            .iter()
            .map(|(_, m, v)| format!("{}% {}", format_compact_num(*v), format_source_label(&m.group)))
            .collect();

        let display_text = if fam.id == "item_rarity" {
            format!("{}% Total Item Rarity", format_compact_num(total_value))
        } else {
            format_merged_mod_text(&members, total_value)
        };
        let count_min = distinct_active_domains.clamp(1, stat_entries.len().max(1)) as u32;

        out.push(CombinedModFilter {
            id: format!("combined_{}", fam.id),
            family: fam.id.clone(),
            label: fam.label.clone(),
            summary_text: display_text.clone(),
            member_mod_indices: indices,
            mode: "weight".to_string(),
            count_min,
            total_value,
            min: if total_value > 0.0 {
                Some(relax_filter_min(total_value, relax_pct))
            } else {
                None
            },
            max: None,
            per_stat_min: if min_member.is_finite() {
                Some(relax_filter_min(min_member, 0.15))
            } else {
                None
            },
            stat_entries,
            enabled: false,
            weight_score: 0.0,
            value_reason: format!(
                "{} ({})",
                fam.label,
                parts_summary.join(" + ")
            ),
            is_same_stat_merge: true,
            merged_tier_label: tier_label,
            merged_score_breakdown: None,
            score_5: 0.0,
            merged_display_text: Some(display_text),
            single_stat_id: None,
            pseudo_stat_id: None,
        });
    }

    // 2. Generic same-stat merges (requires resolved numeric stat_id, exact suffix + scope
    //    bucket, includes rune & qualifying enchant, withholds if unresolved conflict exists).
    let mut unresolved_skels: HashSet<String> = HashSet::new();
    for (idx, m) in item.mods.iter().enumerate() {
        if claimed_mod_indices.contains(&idx) || m.group == "skill" {
            continue;
        }
        if m.stat_id.is_none() {
            let skel = canonical_mod_skeleton(&m.text);
            if !skel.is_empty() && skel.contains('#') {
                unresolved_skels.insert(skel);
            }
        }
    }

    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, m) in item.mods.iter().enumerate() {
        if claimed_mod_indices.contains(&idx) || m.group == "skill" {
            continue;
        }
        let Some(ref sid) = m.stat_id else {
            continue;
        };
        if !matches!(
            m.value_capability,
            StatValueCapability::Numeric | StatValueCapability::NumericAndOption
        ) {
            continue;
        }
        if m.primary_value.filter(|v| v.is_finite()).is_none() {
            continue;
        }
        let skel = canonical_mod_skeleton(&m.text);
        if skel.is_empty() || !skel.contains('#') || unresolved_skels.contains(&skel) {
            continue;
        }
        let Some((_, suf)) = split_stat_domain_and_suffix(sid) else {
            continue;
        };
        groups.entry(suf.to_string()).or_default().push(idx);
    }

    for (suffix, indices) in groups {
        if indices.len() < 2 {
            continue;
        }
        let members: Vec<&ParsedItemMod> = indices.iter().map(|&i| &item.mods[i]).collect();
        let skel = canonical_mod_skeleton(&members[0].text);

        let mut raw_stat_ids: Vec<String> = Vec::new();
        let mut raw_seen: HashSet<String> = HashSet::new();
        let mut member_groups: HashSet<&str> = HashSet::new();
        for m in &members {
            member_groups.insert(normalize_domain_alias(&m.group));
            if let Some(ref sid) = m.stat_id {
                if raw_seen.insert(sid.clone()) {
                    raw_stat_ids.push(sid.clone());
                }
            }
        }

        let all_same_group = member_groups.len() == 1;
        let pseudo_stat_id =
            resolve_official_pseudo_stat(&skel, slot, known_stat_ids).map(str::to_string);

        // Build disjoint non-overlapping Trade2 `stat_entries` (NEVER add both `explicit.<suf>`
        // and `fractured|crafted|desecrated.<suf>` in one weighted group!).
        let mut stat_entries: Vec<CombinedStatEntry> = Vec::new();
        for m in &members {
            let Some(ref sid) = m.stat_id else {
                continue;
            };
            let norm_grp = normalize_domain_alias(&m.group);
            let roll = m.primary_value.map(f64::abs);
            let effective_id = if !all_same_group && is_inclusive_explicit_domain(norm_grp) {
                m.explicit_stat_id.as_deref().unwrap_or(sid.as_str())
            } else {
                sid.as_str()
            };
            if let Some(existing) = stat_entries.iter_mut().find(|e| e.id == effective_id) {
                if let (Some(prev), Some(add)) = (existing.member_value, roll) {
                    existing.member_value = Some(round2(prev + add));
                } else if existing.member_value.is_none() {
                    existing.member_value = roll;
                }
            } else {
                stat_entries.push(CombinedStatEntry {
                    id: effective_id.to_string(),
                    weight: 1.0,
                    label: m.stat_text.clone().unwrap_or_else(|| m.text.clone()),
                    member_value: roll,
                });
            }
        }
        if stat_entries.is_empty() {
            continue;
        }

        let total_value = round2(members.iter().filter_map(|m| m.primary_value).sum::<f64>());
        let min_member = members
            .iter()
            .filter_map(|m| m.primary_value)
            .map(f64::abs)
            .fold(f64::INFINITY, f64::min);

        let display_text = format_merged_mod_text(&members, total_value);
        let tier_label = build_merged_tier_label(&members);

        // Only set a non-pseudo `single_stat_id` when EVERY merged member shares the exact same
        // Trade2 stat group AND the exact same `stat_id` (e.g. Prefix + Suffix Explicit Attack Speed).
        let single_stat_id = if let Some(ref pid) = pseudo_stat_id {
            Some(pid.clone())
        } else if all_same_group && raw_stat_ids.len() == 1 {
            Some(raw_stat_ids[0].clone())
        } else {
            None
        };

        let domain_tag = if all_same_group {
            member_groups.iter().next().copied().unwrap_or("same")
        } else {
            "multi"
        };
        let slug = stable_merge_slug(domain_tag, &suffix);
        let parts_summary: Vec<String> = members
            .iter()
            .filter_map(|m| m.primary_value.map(format_compact_num))
            .collect();
        let count_min = stat_entries.len().max(1) as u32;

        out.push(CombinedModFilter {
            id: format!("merge_same_{slug}"),
            family: "same_stat_merge".to_string(),
            label: display_text.clone(),
            summary_text: display_text.clone(),
            member_mod_indices: indices.clone(),
            mode: "weight".to_string(),
            count_min,
            total_value,
            min: Some(relax_filter_min(total_value, relax_pct)),
            max: None,
            per_stat_min: if min_member.is_finite() {
                Some(relax_filter_min(min_member, 0.15))
            } else {
                None
            },
            stat_entries,
            enabled: false,
            weight_score: 0.0,
            value_reason: format!(
                "Merged {} matching rolls ({})",
                members.len(),
                parts_summary.join(" + ")
            ),
            is_same_stat_merge: true,
            merged_tier_label: tier_label,
            merged_score_breakdown: None,
            score_5: 0.0,
            merged_display_text: Some(display_text),
            single_stat_id,
            pseudo_stat_id,
        });
    }
    let _ = find_family_by_id;
    out
}

fn stable_merge_slug(domain_tag: &str, suffix: &str) -> String {
    let clean: String = suffix
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{domain_tag}_{clean}")
}

fn build_merged_tier_label(members: &[&ParsedItemMod]) -> Option<String> {
    let mut parts: Vec<String> = Vec::with_capacity(members.len());
    for m in members {
        let tag = if m.affix_kind.as_deref() == Some("Prefix") {
            match m.tier { Some(t) => format!("P{t}"), None => "P".to_string() }
        } else if m.affix_kind.as_deref() == Some("Suffix") {
            match m.tier { Some(t) => format!("S{t}"), None => "S".to_string() }
        } else {
            match m.group.as_str() {
                "fractured" => "F".to_string(),
                "desecrated" => "D".to_string(),
                "implicit" => "Im".to_string(),
                "enchant" => "En".to_string(),
                "crafted" => "C".to_string(),
                _ => match m.tier { Some(t) => format!("T{t}"), None => "E".to_string() },
            }
        };
        parts.push(tag);
    }
    if parts.is_empty() { None } else { Some(parts.join(" + ")) }
}

fn format_merged_mod_text(members: &[&ParsedItemMod], total_value: f64) -> String {
    let template_src = members
        .iter()
        .find(|m| m.group == "explicit")
        .or_else(|| members.first())
        .map(|m| m.text.as_str())
        .unwrap_or("");
    if members.iter().all(|m| m.values.len() >= 2)
        && template_src.to_ascii_lowercase().contains(" to ")
    {
        let sum_lo: f64 = members.iter().map(|m| m.values[0]).sum();
        let sum_hi: f64 = members.iter().map(|m| m.values[1]).sum();
        let replaced_first = replace_nth_number(template_src, 0, sum_lo);
        return replace_nth_number(&replaced_first, 1, sum_hi);
    }
    replace_nth_number(template_src, 0, total_value)
}

fn replace_nth_number(text: &str, target_idx: usize, new_val: f64) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let mut num_idx = 0usize;
    let mut out = String::with_capacity(text.len() + 8);
    while i < chars.len() {
        let is_sign = (chars[i] == '+' || chars[i] == '-')
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());
        if chars[i].is_ascii_digit() || is_sign {
            let had_plus = chars[i] == '+';
            let start = i;
            i += 1;
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.' && !seen_dot && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            if num_idx == target_idx {
                if had_plus && new_val >= 0.0 {
                    out.push('+');
                }
                out.push_str(&format_compact_num(new_val));
            } else {
                for ch in &chars[start..i] {
                    out.push(*ch);
                }
            }
            num_idx += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn format_compact_num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r.fract().abs() < 1e-6 {
        format!("{}", r.round() as i64)
    } else if (r * 10.0).fract().abs() < 1e-6 {
        format!("{:.1}", r)
    } else {
        format!("{:.2}", r)
    }
}

/// Returns true ONLY for genuine authentication/login-required errors (NOT plain signed-in
/// query complexity errors, network timeouts, or 429 rate limits).
pub fn is_unauth_weight_rejection(err_msg: &str) -> bool {
    is_genuine_auth_trade_error(err_msg, false)
}

pub fn is_genuine_auth_trade_error(err_msg: &str, has_session_cookie: bool) -> bool {
    let lower = err_msg.to_ascii_lowercase();
    let explicit_http_auth = lower.contains("(401)")
        || lower.contains("http 401")
        || lower.contains("unauthorized")
        || lower.contains("invalid session")
        || lower.contains("session expired");
    if explicit_http_auth {
        return true;
    }
    if has_session_cookie {
        // When already signed in, GGG's `code: 2` / "Query is too complex" is a complexity limit,
        // NOT a missing login!
        return false;
    }
    lower.contains("logging in will increase this limit")
        || lower.contains("requires authentication")
        || lower.contains("authentication required")
        || (lower.contains("weighted")
            && (lower.contains("logged in")
                || lower.contains("sign in")
                || lower.contains("auth")))
}

fn weight_to_score_5(weight: f64) -> f64 {
    (((weight / 20.0).clamp(0.0, 5.0)) * 10.0).round() / 10.0
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;

    #[test]
    fn total_attributes_works_for_one_roll_and_counts_only_player_stats() {
        let parse = |mods: &str| {
            parse_full_poe2_item(
                &format!("Item Class: Rings\nRarity: Rare\nSun Coil\nGold Ring\n--------\nItem Level: 80\n--------\n{mods}"),
                None,
            ).unwrap()
        };
        let single = parse("+28 to Strength");
        let row = synthesize_combined_mods(&single, 0.1).into_iter()
            .find(|c| c.family == "attributes").unwrap();
        assert_eq!(row.label, "Total Attributes");
        assert_eq!(row.total_value, 28.0);
        assert_eq!(row.min, Some(25.0));
        assert_eq!(row.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_ATTRIBUTES));
        assert_eq!(row.stat_entries.len(), 1);
        assert_eq!(row.stat_entries[0].id, STAT_STRENGTH);

        let item = parse("+10 to all Attributes (implicit)\n--------\n+15 to Strength (rune)\n--------\n+30 to Dexterity\n+20 to Intelligence\nMinions gain +70 to Strength\n15% reduced Attribute Requirements");
        let row = total_attributes(&item, 0.1, Some(&HashSet::new())).unwrap();
        assert_eq!(row.total_value, 80.0);
        assert_eq!(row.min, Some(72.0));
        assert_eq!(row.stat_entries.len(), 3);
        assert_eq!(row.count_min, 3);
        assert_eq!(row.mode, "count");
        assert_eq!(row.stat_entries[0].id, "implicit.stat_1379411836");
        assert_eq!(row.stat_entries[0].weight, 3.0);
        assert_eq!(row.per_stat_min, Some(9.0));
        assert!(row.pseudo_stat_id.is_none());
        let mut localized = single;
        localized.mods[0].text = "+28 zu Stärke".into();
        localized.mods[0].stat_id = Some(STAT_STRENGTH.into());
        assert_eq!(total_attributes(&localized, 0.0, None).unwrap().min, Some(28.0));
    }

    #[test]
    fn synthesizes_dual_ele_attack_ring_and_builds_real_weight_and_count_groups() {
        let raw = r#"Item Class: Rings
Rarity: Rare
Vortex Loop
Breach Ring
--------
Item Level: 82
--------
Adds 24 to 40 Fire Damage to Attacks
Adds 18 to 34 Cold Damage to Attacks
+38% to Fire Resistance
+36% to Lightning Resistance
+30 to Strength
+28 to Dexterity
"#;
        let item = parse_full_poe2_item(raw, None).expect("parse ring");
        let combined = synthesize_combined_mods(&item, 0.10);

        let ele_atk = combined
            .iter()
            .find(|c| c.id == "combined_ele_attack_dmg")
            .expect("must synthesize Combined Added Elemental Damage to Attacks");
        assert_eq!(ele_atk.member_mod_indices, vec![0, 1]);
        assert_eq!(ele_atk.count_min, 2);
        // Avg fire = 32, avg cold = 26 => total 58
        assert!((ele_atk.total_value - 58.0).abs() < 0.2);
        assert_eq!(ele_atk.stat_entries.len(), 3); // includes Lightning too!

        let weight_json = build_trade2_combined_stat_group(ele_atk, false);
        assert_eq!(weight_json["type"], "weight");
        assert_eq!(weight_json["filters"].as_array().unwrap().len(), 3);
        assert!(weight_json["value"]["min"].as_f64().unwrap() > 45.0);

        let count_json = build_trade2_combined_stat_group(ele_atk, true);
        assert_eq!(count_json["type"], "count");
        assert_eq!(count_json["value"]["min"], 2);
        assert_eq!(count_json["filters"].as_array().unwrap().len(), 3);

        // Also verifies Combined Ele Res & Combined Attributes backed by official live pseudo stats
        let ele_res = combined
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("combined_ele_res");
        assert_eq!(ele_res.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_ELE_RES));

        let attrs = combined
            .iter()
            .find(|c| c.id == "combined_attributes")
            .expect("combined_attributes");
        assert_eq!(attrs.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_ATTRIBUTES));
    }

    #[test]
    fn implicit_plus_explicit_ruby_ring_amulet_and_belt_use_pseudo_never_implicit_only() {
        // 1. Ruby Ring: +25% Fire Res (implicit) + +35% Fire Res (explicit) = +60%
        let ring_raw = r#"Item Class: Rings
Rarity: Rare
Ember Coil
Ruby Ring
--------
Item Level: 82
--------
+25% to Fire Resistance (implicit)
--------
+35% to Fire Resistance
+34% to Cold Resistance
"#;
        let mut ring = parse_full_poe2_item(ring_raw, None).expect("parse ruby ring");
        ring.mods[0].stat_id = Some("implicit.stat_3372524247".to_string());
        ring.mods[0].explicit_stat_id = Some("explicit.stat_3372524247".to_string());
        ring.mods[1].stat_id = Some("explicit.stat_3372524247".to_string());
        ring.mods[2].stat_id = Some("explicit.stat_4220027924".to_string());

        let combined = synthesize_combined_mods(&ring, 0.10);
        let fire_merge = combined
            .iter()
            .find(|c| c.is_same_stat_merge)
            .expect("same-stat fire res merge");
        assert_eq!(fire_merge.total_value, 60.0);
        assert_eq!(
            fire_merge.pseudo_stat_id.as_deref(),
            Some(PSEUDO_TOTAL_FIRE_RES)
        );
        assert_eq!(
            fire_merge.single_stat_id.as_deref(),
            Some(PSEUDO_TOTAL_FIRE_RES),
            "Must resolve to official pseudo Fire Res, NEVER implicit.stat_3372524247"
        );
        assert_ne!(
            fire_merge.single_stat_id.as_deref(),
            Some("implicit.stat_3372524247")
        );

        let ele_res = combined
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("combined ele res");
        assert_eq!(ele_res.total_value, 94.0);
        assert_eq!(ele_res.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_ELE_RES));

        // 2. Heavy Belt: +28 to Strength (implicit) + +32 to Strength (explicit) + Life
        let belt_raw = r#"Item Class: Belts
Rarity: Rare
Titan Buckle
Heavy Belt
--------
Item Level: 80
--------
+28 to Strength (implicit)
--------
+32 to Strength
+110 to maximum Life
"#;
        let mut belt = parse_full_poe2_item(belt_raw, None).expect("parse belt");
        belt.mods[0].stat_id = Some("implicit.stat_4080418644".to_string());
        belt.mods[0].explicit_stat_id = Some("explicit.stat_4080418644".to_string());
        belt.mods[1].stat_id = Some("explicit.stat_4080418644".to_string());
        belt.mods[2].stat_id = Some("explicit.stat_3299347043".to_string());

        let belt_comb = synthesize_combined_mods(&belt, 0.10);
        let str_merge = belt_comb
            .iter()
            .find(|c| c.is_same_stat_merge)
            .expect("same-stat strength merge");
        assert_eq!(str_merge.total_value, 60.0);
        assert_eq!(str_merge.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_STRENGTH));

        // 3. Coral Ring / Leather Belt: Implicit + Explicit Life -> pseudo_total_life
        let life_belt_raw = r#"Item Class: Belts
Rarity: Rare
Blood Sash
Leather Belt
--------
Item Level: 80
--------
+35 to maximum Life (implicit)
--------
+95 to maximum Life
"#;
        let mut life_belt = parse_full_poe2_item(life_belt_raw, None).expect("parse life belt");
        life_belt.mods[0].stat_id = Some("implicit.stat_3299347043".to_string());
        life_belt.mods[0].explicit_stat_id = Some("explicit.stat_3299347043".to_string());
        life_belt.mods[1].stat_id = Some("explicit.stat_3299347043".to_string());
        let life_comb = synthesize_combined_mods(&life_belt, 0.10);
        let life_merge = life_comb
            .iter()
            .find(|c| c.is_same_stat_merge)
            .expect("life merge");
        assert_eq!(life_merge.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_LIFE));
        assert_eq!(life_merge.total_value, 130.0);
    }

    #[test]
    fn non_pseudo_implicit_plus_explicit_never_collapses_single_stat_and_scales_count_proportionally() {
        // Gold Ring: 15% IIR (implicit, max roll on Gold Ring!) + 25% IIR (explicit) = 40%
        let raw = r#"Item Class: Rings
Rarity: Rare
Greed Band
Gold Ring
--------
Item Level: 82
--------
15% increased Rarity of Items found (implicit)
--------
25% increased Rarity of Items found
"#;
        let mut ring = parse_full_poe2_item(raw, None).expect("parse gold ring");
        ring.mods[0].stat_id = Some("implicit.stat_3917489142".to_string());
        ring.mods[0].explicit_stat_id = Some("explicit.stat_3917489142".to_string());
        ring.mods[1].stat_id = Some("explicit.stat_3917489142".to_string());

        let combined = synthesize_combined_mods(&ring, 0.10);
        let iir_merge = combined
            .iter()
            .find(|c| c.is_same_stat_merge)
            .expect("same-stat IIR merge");
        assert_eq!(iir_merge.total_value, 40.0);
        assert_eq!(iir_merge.min, Some(36.0));
        assert!(iir_merge.pseudo_stat_id.is_none());
        assert!(
            iir_merge.single_stat_id.is_none(),
            "Non-pseudo implicit+explicit MUST NEVER collapse onto single_stat_id (implicit-only bug)"
        );

        // Even if stat_matcher fell back implicit onto explicit.stat_*, cross-group must STILL never set single_stat_id!
        let mut fallback_ring = ring.clone();
        fallback_ring.mods[0].stat_id = Some("explicit.stat_3917489142".to_string());
        fallback_ring.mods[0].explicit_stat_id = None;
        let fb_comb = synthesize_combined_mods(&fallback_ring, 0.10);
        let fb_merge = fb_comb.iter().find(|c| c.is_same_stat_merge).unwrap();
        assert!(
            fb_merge.single_stat_id.is_none(),
            "Cross-group implicit+explicit fallback must NEVER collapse onto single explicit stat"
        );

        // Verified Trade2 Total Item Rarity weight schema: exact 4 disjoint terms
        // (explicit inclusive + implicit + rune + enchant, never adding fractured/crafted/desecrated).
        let weight_json = build_trade2_combined_stat_group(iir_merge, false);
        assert_eq!(weight_json["type"], "weight");
        assert_eq!(weight_json["value"]["min"], 36.0);
        let wf = weight_json["filters"].as_array().unwrap();
        assert_eq!(wf.len(), 4);
        assert_eq!(wf[0]["id"], "explicit.stat_3917489142");
        assert_eq!(wf[0]["value"]["weight"], 1.0);
        assert_eq!(wf[1]["id"], "implicit.stat_3917489142");
        assert_eq!(wf[1]["value"]["weight"], 1.0);
        assert_eq!(wf[2]["id"], "rune.stat_3917489142");
        assert_eq!(wf[2]["value"]["weight"], 1.0);
        assert_eq!(wf[3]["id"], "enchant.stat_3917489142");
        assert_eq!(wf[3]["value"]["weight"], 1.0);

        // Anonymous count fallback MUST scale proportionally (15 * 0.9 = 13 <= 15; 25 * 0.9 = 22 <= 25),
        // NEVER uniformly dividing 36 / 2 = 18 (which would exceed Gold Ring's 15% implicit cap!).
        let count_json = build_trade2_combined_stat_group(iir_merge, true);
        assert_eq!(count_json["type"], "count");
        assert_eq!(count_json["value"]["min"], 2);
        let cf = count_json["filters"].as_array().unwrap();
        assert_eq!(cf.len(), 4);
        let expl_min = cf[0]["value"]["min"].as_f64().unwrap();
        let impl_min = cf[1]["value"]["min"].as_f64().unwrap();
        assert_eq!(expl_min, 22.0, "explicit min must be floor(25 * 36/40) = 22 <= 25");
        assert_eq!(impl_min, 13.0, "implicit min must be floor(15 * 36/40) = 13 <= 15");

        // Verify live GGG unauthenticated code:2 error message triggers fallback cleanly
        assert!(is_unauth_weight_rejection(
            "pathofexile.com returned error (400): Query is too complex. Please reduce the amount of filters used.\nLogging in will increase this limit."
        ));
    }

    #[test]
    fn same_group_explicit_plus_explicit_still_collapses_into_single_stat() {
        let raw = r#"Item Class: Spears
Rarity: Rare
Golem Edge
Soaring Spear
--------
Item Level: 81
--------
14% increased Attack Speed
32% increased Attack Speed
"#;
        let mut spear = parse_full_poe2_item(raw, None).expect("parse spear");
        spear.mods[0].stat_id = Some("explicit.stat_210067635".to_string());
        spear.mods[1].stat_id = Some("explicit.stat_210067635".to_string());

        let combined = synthesize_combined_mods(&spear, 0.10);
        let as_merge = combined
            .iter()
            .find(|c| c.is_same_stat_merge)
            .expect("same-group attack speed merge");
        assert_eq!(
            as_merge.single_stat_id.as_deref(),
            Some("explicit.stat_210067635")
        );
        assert_eq!(as_merge.total_value, 46.0);
    }

    #[test]
    fn total_ele_res_synthesizes_for_single_res_single_all_res_and_excludes_chaos_res() {
        // 1. Single-res Boots (+38% to Fire Resistance only) -> MUST use singular
        //    `pseudo.pseudo_total_elemental_resistance` (NEVER `pseudo_total_all_elemental_resistances`)
        let boots_raw = r#"Item Class: Boots
Rarity: Rare
Ember Greaves
Fortress Sabatons
--------
Armour: 240
--------
Item Level: 82
--------
30% increased Movement Speed
+38% to Fire Resistance
+75 to maximum Life
"#;
        let boots = parse_full_poe2_item(boots_raw, None).expect("parse boots");
        let boots_comb = synthesize_combined_mods(&boots, 0.10);
        let boots_ele = boots_comb
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("single-res boots must synthesize combined_ele_res");
        assert_eq!(boots_ele.total_value, 38.0);
        assert_eq!(boots_ele.member_mod_indices, vec![1]);
        assert_eq!(
            boots_ele.pseudo_stat_id.as_deref(),
            Some(PSEUDO_TOTAL_ELE_RES)
        );
        assert_ne!(
            boots_ele.pseudo_stat_id.as_deref(),
            Some(PSEUDO_TOTAL_ALL_ELE_RES),
            "MUST NEVER emit pseudo_total_all_elemental_resistances for combined_ele_res"
        );
        assert_eq!(boots_ele.min, Some(34.0));
        assert!(boots_ele.weight_score >= 66.0);

        // 2. Single All-Res Ring (+15% to all Elemental Resistances only) -> 45% (15 x 3)
        //    using singular `pseudo.pseudo_total_elemental_resistance`
        let all_res_raw = r#"Item Class: Rings
Rarity: Rare
Prism Knot
Prismatic Ring
--------
Item Level: 82
--------
+15% to all Elemental Resistances
+70 to maximum Life
"#;
        let all_res_ring = parse_full_poe2_item(all_res_raw, None).expect("parse all-res ring");
        let all_res_comb = synthesize_combined_mods(&all_res_ring, 0.10);
        let all_ele = all_res_comb
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("single all-res ring must synthesize combined_ele_res");
        assert_eq!(all_ele.total_value, 45.0);
        assert_eq!(all_ele.member_mod_indices, vec![0]);
        assert_eq!(all_ele.pseudo_stat_id.as_deref(), Some(PSEUDO_TOTAL_ELE_RES));
        assert_ne!(
            all_ele.pseudo_stat_id.as_deref(),
            Some(PSEUDO_TOTAL_ALL_ELE_RES)
        );
        assert!(all_ele.weight_score >= 66.0);

        // 3. Multi-res + Chaos Res item -> Chaos Resistance is NEVER folded into combined_ele_res
        let chaos_raw = r#"Item Class: Rings
Rarity: Rare
Blight Loop
Amethyst Ring
--------
Item Level: 82
--------
+36% to Fire Resistance
+34% to Cold Resistance
+25% to Chaos Resistance
"#;
        let chaos_ring = parse_full_poe2_item(chaos_raw, None).expect("parse chaos ring");
        let chaos_comb = synthesize_combined_mods(&chaos_ring, 0.10);
        let chaos_ele = chaos_comb
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("multi-res + chaos ring must synthesize combined_ele_res");
        assert_eq!(chaos_ele.total_value, 70.0);
        assert_eq!(chaos_ele.member_mod_indices, vec![0, 1]);
        assert!(
            !chaos_ele.member_mod_indices.contains(&2),
            "Chaos Resistance (index 2) must NEVER be folded into Total Elemental Resistance"
        );
        assert_eq!(
            chaos_ele.pseudo_stat_id.as_deref(),
            Some(PSEUDO_TOTAL_ELE_RES)
        );
    }
}
