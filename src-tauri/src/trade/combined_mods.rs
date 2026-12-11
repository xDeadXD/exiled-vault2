//! Inline Combined Complex-Query / Pseudo-Mod Synthesis for `Ctrl+D` Price Check.
//!
//! Automatically detects groups of 2+ related intrinsic modifiers on an inspected PoE 2 item
//! and synthesizes Combined Complex-Query rows backed by REAL PoE 2 Trade2 `weight` and `count`
//! stat groups (`query.stats[]`):
//!
//! 1. **Combined Added Elemental Damage to Attacks** (2+ Fire/Cold/Lightning flat attack mods)
//! 2. **Combined Flat Attack Damage (Physical + Elemental)** (Rings, Gloves, Quivers with 2+ flat attack mods incl. Phys)
//! 3. **Combined Total Elemental Resistances** (Fire=1, Cold=1, Lightning=1, AllEle=3)
//! 4. **Combined Total Attributes** (Str=1, Dex=1, Int=1, AllAttr=3)
//! 5. **Combined "Gain % as Extra Elemental Damage"** (Extra Fire/Cold/Lightning)
//!
//! Supports inline `weight` (SUM) vs `count` (>=K) mode switching, mutual exclusion with member
//! rows, lossless `"Edit in Complex Query"` JSON handoff, and automatic fallback from `weight` to
//! `count` when unauthenticated GGG Trade2 returns `code: 2`.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::clipboard::{relax_filter_min, ParsedItemMod, ParsedPoe2Item};
use crate::trade::mod_scorer::{classify_poe2_slot, Poe2ItemSlot};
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CombinedStatEntry {
    pub id: String,
    pub weight: f64,
    pub label: String,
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
    /// When all merged members share ONE exact Trade2 stat ID, emit directly into `stats[0]` (`and`).
    #[serde(default)]
    pub single_stat_id: Option<String>,
}

/// Scans an inspected PoE 2 item's intrinsic modifiers (excluding replaceable socketed runes/enchants)
/// and synthesizes all applicable Combined Complex-Query rows.
pub fn synthesize_combined_mods(item: &ParsedPoe2Item, relax_pct: f64) -> Vec<CombinedModFilter> {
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

    let mut out: Vec<CombinedModFilter> = synthesize_same_stat_merges(item, relax_pct);
    if item.rarity.eq_ignore_ascii_case("Unique") {
        return out;
    }

    let mut ele_atk_members: Vec<(usize, f64)> = Vec::new();
    let mut phys_atk_members: Vec<(usize, f64)> = Vec::new();
    let mut ele_res_members: Vec<(usize, f64)> = Vec::new();
    let mut attr_members: Vec<(usize, f64)> = Vec::new();
    let mut extra_ele_members: Vec<(usize, f64)> = Vec::new();

    for (idx, m) in item.mods.iter().enumerate() {
        // Strictly exclude replaceable socketed runes, enchants, and granted skills
        if matches!(m.group.as_str(), "rune" | "enchant" | "skill") {
            continue;
        }
        let lower = m.text.to_ascii_lowercase();
        let val = m.primary_value.unwrap_or(0.0).abs();
        if val <= 0.0 {
            continue;
        }

        // 1. Flat Added Damage to Attacks (skip local weapon damage which is captured by pDPS/eDPS)
        if lower.contains("to attacks") && lower.starts_with("adds ") && lower.contains(" damage") {
            if lower.contains("fire") || lower.contains("cold") || lower.contains("lightning") {
                ele_atk_members.push((idx, val));
            } else if lower.contains("physical") {
                phys_atk_members.push((idx, val));
            }
            continue;
        }

        // 2. Elemental Resistances (single + all ele weighted 3x)
        if lower.contains("resistance") && !lower.contains("chaos") && !lower.contains("maximum") {
            if lower.contains("to all elemental resistances") {
                ele_res_members.push((idx, val * 3.0));
            } else if lower.contains("to fire resistance")
                || lower.contains("to cold resistance")
                || lower.contains("to lightning resistance")
            {
                ele_res_members.push((idx, val));
            }
            continue;
        }

        // 3. Attributes (Str/Dex/Int + All Attributes weighted 3x)
        if lower.ends_with("to all attributes") {
            attr_members.push((idx, val * 3.0));
            continue;
        }
        if lower.ends_with("to strength")
            || lower.ends_with("to dexterity")
            || lower.ends_with("to intelligence")
        {
            attr_members.push((idx, val));
            continue;
        }

        // 4. Gain % of Damage as Extra Fire/Cold/Lightning Damage
        if lower.contains("as extra ")
            && lower.contains("damage")
            && (lower.contains("extra fire")
                || lower.contains("extra cold")
                || lower.contains("extra lightning"))
        {
            extra_ele_members.push((idx, val));
        }
    }

    // A. Combined Added Elemental Damage to Attacks (2+ Fire/Cold/Lightning attack mods)
    if ele_atk_members.len() >= 2 {
        let total: f64 = ele_atk_members.iter().map(|(_, v)| *v).sum();
        let min_member = ele_atk_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let count_min = ele_atk_members.len() as u32;
        let score = if total >= 55.0 {
            86.0
        } else if total >= 38.0 {
            76.0
        } else if total >= 26.0 {
            66.0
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
            stat_entries: vec![
                CombinedStatEntry {
                    id: STAT_ADDS_FIRE_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Fire Damage to Attacks".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ADDS_COLD_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Cold Damage to Attacks".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ADDS_LIGHTNING_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Lightning Damage to Attacks".to_string(),
                },
            ],
            enabled: false,
            weight_score: score,
            value_reason: reason,
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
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
        let count_min = all_atk.len() as u32;
        let score = if total >= 55.0 {
            87.0
        } else if total >= 38.0 {
            77.0
        } else if total >= 26.0 {
            66.0
        } else {
            46.0
        };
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
            stat_entries: vec![
                CombinedStatEntry {
                    id: STAT_ADDS_PHYS_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Physical Damage to Attacks".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ADDS_FIRE_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Fire Damage to Attacks".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ADDS_COLD_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Cold Damage to Attacks".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ADDS_LIGHTNING_ATTACK.to_string(),
                    weight: 1.0,
                    label: "Adds # to # Lightning Damage to Attacks".to_string(),
                },
            ],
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
        });
    }

    // C. Combined Total Elemental Resistances (2+ resistance mods)
    if ele_res_members.len() >= 2 {
        let total: f64 = ele_res_members.iter().map(|(_, v)| *v).sum();
        let min_member = ele_res_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let count_min = ele_res_members.len() as u32;
        let score = if total >= 100.0 {
            82.0
        } else if total >= 72.0 {
            70.0
        } else if total >= 55.0 {
            56.0
        } else {
            38.0
        };
        out.push(CombinedModFilter {
            id: "combined_ele_res".to_string(),
            family: "ele_res".to_string(),
            label: "Combined Total Elemental Resistances".to_string(),
            summary_text: format!(
                "Combined Total Elemental Resistances ({} mods · +{:.0}%)",
                ele_res_members.len(),
                total
            ),
            member_mod_indices: ele_res_members.iter().map(|(i, _)| *i).collect(),
            mode: "weight".to_string(),
            count_min,
            total_value: round1(total),
            min: Some(relax_filter_min(total, relax_pct)),
            max: None,
            per_stat_min: Some(relax_filter_min(min_member.min(45.0), 0.15)),
            stat_entries: vec![
                CombinedStatEntry {
                    id: STAT_FIRE_RES.to_string(),
                    weight: 1.0,
                    label: "+#% to Fire Resistance".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_COLD_RES.to_string(),
                    weight: 1.0,
                    label: "+#% to Cold Resistance".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_LIGHTNING_RES.to_string(),
                    weight: 1.0,
                    label: "+#% to Lightning Resistance".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ALL_ELE_RES.to_string(),
                    weight: 3.0,
                    label: "+#% to all Elemental Resistances".to_string(),
                },
            ],
            enabled: false,
            weight_score: score,
            value_reason: if score >= 68.0 {
                format!("High combined Elemental Resistance (+{total:.0}%) across {} mods", ele_res_members.len())
            } else {
                format!("Combined Elemental Resistance (+{total:.0}%) — below high-value threshold")
            },
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
        });
    }

    // D. Combined Total Attributes (2+ attribute mods)
    if attr_members.len() >= 2 {
        let total: f64 = attr_members.iter().map(|(_, v)| *v).sum();
        let min_member = attr_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let count_min = attr_members.len() as u32;
        let score = if total >= 75.0 {
            78.0
        } else if total >= 55.0 {
            67.0
        } else {
            42.0
        };
        out.push(CombinedModFilter {
            id: "combined_attributes".to_string(),
            family: "attributes".to_string(),
            label: "Combined Total Attributes".to_string(),
            summary_text: format!(
                "Combined Total Attributes ({} mods · +{:.0})",
                attr_members.len(),
                total
            ),
            member_mod_indices: attr_members.iter().map(|(i, _)| *i).collect(),
            mode: "weight".to_string(),
            count_min,
            total_value: round1(total),
            min: Some(relax_filter_min(total, relax_pct)),
            max: None,
            per_stat_min: Some(relax_filter_min(min_member.min(35.0), 0.15)),
            stat_entries: vec![
                CombinedStatEntry {
                    id: STAT_STRENGTH.to_string(),
                    weight: 1.0,
                    label: "+# to Strength".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_DEXTERITY.to_string(),
                    weight: 1.0,
                    label: "+# to Dexterity".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_INTELLIGENCE.to_string(),
                    weight: 1.0,
                    label: "+# to Intelligence".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_ALL_ATTRIBUTES.to_string(),
                    weight: 3.0,
                    label: "+# to all Attributes".to_string(),
                },
            ],
            enabled: false,
            weight_score: score,
            value_reason: if score >= 66.0 {
                format!("High combined Attributes (+{total:.0}) across {} mods", attr_members.len())
            } else {
                format!("Combined Attributes (+{total:.0}) — below high-value threshold")
            },
            is_same_stat_merge: false,
            merged_tier_label: None,
            merged_score_breakdown: None,
            score_5: weight_to_score_5(score),
            merged_display_text: None,
            single_stat_id: None,
        });
    }

    // E. Combined "Gain % as Extra Elemental Damage" (2+ extra ele mods)
    if extra_ele_members.len() >= 2 {
        let total: f64 = extra_ele_members.iter().map(|(_, v)| *v).sum();
        let min_member = extra_ele_members
            .iter()
            .map(|(_, v)| *v)
            .fold(f64::INFINITY, f64::min);
        let count_min = extra_ele_members.len() as u32;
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
            stat_entries: vec![
                CombinedStatEntry {
                    id: STAT_GAIN_EXTRA_FIRE.to_string(),
                    weight: 1.0,
                    label: "Gain #% of Damage as Extra Fire Damage".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_GAIN_EXTRA_COLD.to_string(),
                    weight: 1.0,
                    label: "Gain #% of Damage as Extra Cold Damage".to_string(),
                },
                CombinedStatEntry {
                    id: STAT_GAIN_EXTRA_LIGHTNING.to_string(),
                    weight: 1.0,
                    label: "Gain #% of Damage as Extra Lightning Damage".to_string(),
                },
            ],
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
        });
    }

    out
}

/// Serializes an enabled `CombinedModFilter` into an official PoE 2 Trade2 `query.stats[]` group
/// (`type: "weight"` or `type: "count"`).
pub fn build_trade2_combined_stat_group(cf: &CombinedModFilter, force_count_mode: bool) -> Value {
    let use_count = force_count_mode || cf.mode.eq_ignore_ascii_case("count");

    if use_count {
        let filters: Vec<Value> = cf
            .stat_entries
            .iter()
            .map(|entry| {
                let mut val = serde_json::Map::new();
                if let Some(pmin) = cf.per_stat_min.filter(|v| v.is_finite() && *v > 0.0) {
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

        json!({
            "type": "count",
            "value": { "min": cf.count_min.max(1) },
            "filters": filters,
            "disabled": false
        })
    } else {
        let filters: Vec<Value> = cf
            .stat_entries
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

/// Detects 2+ intrinsic modifiers on the same item sharing an identical underlying stat
/// (e.g. Prefix + Suffix Attack Speed -> `46% increased Attack Speed` with `P + S1`).
pub fn synthesize_same_stat_merges(
    item: &ParsedPoe2Item,
    relax_pct: f64,
) -> Vec<CombinedModFilter> {
    let mut groups: BTreeMap<(String, bool), Vec<usize>> = BTreeMap::new();
    for (idx, m) in item.mods.iter().enumerate() {
        if matches!(m.group.as_str(), "rune" | "skill") || m.primary_value.is_none() {
            continue;
        }
        let skel = canonical_mod_skeleton(&m.text);
        if skel.is_empty() || !skel.contains('#') {
            continue;
        }
        groups.entry((skel, m.negated)).or_default().push(idx);
    }

    let mut out = Vec::new();
    for ((skel, _), indices) in groups {
        if indices.len() < 2 {
            continue;
        }
        let members: Vec<&ParsedItemMod> = indices.iter().map(|&i| &item.mods[i]).collect();

        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut stat_entries: Vec<CombinedStatEntry> = Vec::new();
        let mut raw_stat_ids: Vec<String> = Vec::new();
        for m in &members {
            if let Some(ref sid) = m.stat_id {
                if seen_ids.insert(sid.clone()) {
                    raw_stat_ids.push(sid.clone());
                    stat_entries.push(CombinedStatEntry {
                        id: sid.clone(),
                        weight: 1.0,
                        label: m.stat_text.clone().unwrap_or_else(|| m.text.clone()),
                    });
                }
            }
            if let Some(ref eid) = m.explicit_stat_id {
                if seen_ids.insert(eid.clone()) {
                    stat_entries.push(CombinedStatEntry {
                        id: eid.clone(),
                        weight: 1.0,
                        label: m.stat_text.clone().unwrap_or_else(|| m.text.clone()),
                    });
                }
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
        let single_stat_id = if raw_stat_ids.len() == 1 {
            Some(raw_stat_ids[0].clone())
        } else {
            None
        };
        let slug = base_stat_slug(raw_stat_ids.first().map(String::as_str).unwrap_or(&skel));
        let parts_summary: Vec<String> = members
            .iter()
            .filter_map(|m| m.primary_value.map(format_compact_num))
            .collect();

        out.push(CombinedModFilter {
            id: format!("merge_same_{slug}"),
            family: "same_stat_merge".to_string(),
            label: display_text.clone(),
            summary_text: display_text.clone(),
            member_mod_indices: indices.clone(),
            mode: "weight".to_string(),
            count_min: indices.len() as u32,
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
        });
    }
    out
}

fn base_stat_slug(stat_id: &str) -> String {
    let tail = stat_id.split('.').next_back().unwrap_or(stat_id);
    let clean: String = tail
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if clean.len() > 36 { clean[..36].to_string() } else { clean }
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

/// Returns true if a GGG error string indicates unauthenticated `weight` query rejection (`code: 2`).
pub fn is_unauth_weight_rejection(err_msg: &str) -> bool {
    let lower = err_msg.to_ascii_lowercase();
    if lower.contains("too complex") {
        return false;
    }
    (lower.contains("\"code\":2") || lower.contains("code: 2") || lower.contains("code\": 2"))
        || (lower.contains("weighted") && (lower.contains("logged in") || lower.contains("sign in")))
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

        // Also verifies Combined Ele Res & Combined Attributes
        assert!(combined.iter().any(|c| c.id == "combined_ele_res"));
        assert!(combined.iter().any(|c| c.id == "combined_attributes"));
    }
}
