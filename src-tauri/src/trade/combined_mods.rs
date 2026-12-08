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

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::clipboard::{relax_filter_min, ParsedPoe2Item};
use crate::trade::mod_scorer::{classify_poe2_slot, Poe2ItemSlot};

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
}

/// Scans an inspected PoE 2 item's intrinsic modifiers (excluding replaceable socketed runes/enchants)
/// and synthesizes all applicable Combined Complex-Query rows.
pub fn synthesize_combined_mods(item: &ParsedPoe2Item, relax_pct: f64) -> Vec<CombinedModFilter> {
    if item.rarity.eq_ignore_ascii_case("Unique")
        || item.rarity.eq_ignore_ascii_case("Currency")
        || item.rarity.eq_ignore_ascii_case("Gem")
    {
        return Vec::new();
    }

    let slot = classify_poe2_slot(item);
    if matches!(
        slot,
        Poe2ItemSlot::Waystone | Poe2ItemSlot::Tablet | Poe2ItemSlot::FlaskOrCharm
    ) {
        return Vec::new();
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

    let mut out: Vec<CombinedModFilter> = Vec::new();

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

/// Returns true if a GGG error string indicates unauthenticated `weight` query rejection (`code: 2`).
pub fn is_unauth_weight_rejection(err_msg: &str) -> bool {
    let lower = err_msg.to_ascii_lowercase();
    (lower.contains("\"code\":2") || lower.contains("code: 2") || lower.contains("code\": 2"))
        || (lower.contains("weighted") && (lower.contains("logged in") || lower.contains("sign in")))
        || (lower.contains("invalid query") && lower.contains("400"))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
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
