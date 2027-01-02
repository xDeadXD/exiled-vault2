use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::clipboard::{is_tablet_usage_mod, relax_filter_min, ParsedItemMod, ParsedPoe2Item};
use crate::trade::combined_mods::{
    synthesize_combined_mods_with_known_stats, CombinedModFilter,
};
use crate::trade::search::PriceCheckFilterState;
use crate::trade::{is_exceptional_crafting_base, relaxed_bounds_for_mod, QuickValuation};

/// Maximum combined non-redundant filters (aggregate properties + combined rows + modifiers)
/// auto-selected on open. Zero junk filler: if 0 mods clear the market-value bar, 0 are selected!
const MAX_AUTO_SELECTED_FILTERS: usize = 4;
/// Minimum weight a single modifier must clear to be genuinely auto-selected (zero junk filler).
const MIN_VALUABLE_MOD_WEIGHT: f64 = 64.0;
/// Minimum weight a synthesized Combined row must clear to be auto-selected over member rows.
const MIN_VALUABLE_COMBINED_WEIGHT: f64 = 66.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poe2ItemSlot {
    Boots,
    AttackWeapon,
    CasterWeapon,
    Focus,
    Shield,
    Quiver,
    BodyArmour,
    Helmet,
    Gloves,
    Amulet,
    Ring,
    Belt,
    Jewel,
    Waystone,
    Tablet,
    FlaskOrCharm,
    CurrencyOrGem,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModScoreDetail {
    pub mod_index: usize,
    pub filter_index: Option<usize>,
    pub weight: f64,
    #[serde(default)]
    pub score_5: f64,
    pub auto_selected: bool,
    pub reason: Option<String>,
    pub is_redundant_with_aggregate: bool,
    pub is_dead_mod: bool,
    pub discrete_exact_min: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoSelectPropertySuggestion {
    /// `"pdps" | "edps" | "dps" | "es" | "ev" | "ar" | "ward" | "spirit" | "sockets" | "waystone_tier" | "waystone_iir" | "waystone_pack"`
    pub key: String,
    pub label: String,
    pub min_value: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CouldValueSignal {
    /// `"High Potential" | "Decent / Sellable" | "Crafting Base" | "Niche / Check" | "Likely Low Value"`
    pub tier: String,
    pub score: u8,
    pub reasons: Vec<String>,
    pub selected_mod_indices: Vec<usize>,
    pub selected_properties: Vec<AutoSelectPropertySuggestion>,
    pub mod_scores: Vec<ModScoreDetail>,
    #[serde(default)]
    pub combined_mods: Vec<CombinedModFilter>,
    #[serde(default)]
    pub property_scores: HashMap<String, f64>,
}

pub fn weight_to_score_5(weight: f64) -> f64 {
    (((weight / 20.0).clamp(0.0, 5.0)) * 10.0).round() / 10.0
}

/// Classifies a parsed PoE 2 item into its exact equipment/endgame slot.
pub fn classify_poe2_slot(item: &ParsedPoe2Item) -> Poe2ItemSlot {
    if item.rarity.eq_ignore_ascii_case("Currency") || item.rarity.eq_ignore_ascii_case("Gem") {
        return Poe2ItemSlot::CurrencyOrGem;
    }
    let tc = item
        .trade_category
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let cls = item.item_class.to_ascii_lowercase();
    let base = item.base_type.to_ascii_lowercase();

    if tc == "map.waystone" || cls.contains("waystone") || item.waystone_stats.is_some() && !tc.contains("tablet") {
        return Poe2ItemSlot::Waystone;
    }
    if tc == "map.tablet" || cls.contains("tablet") || base.contains("tablet") {
        return Poe2ItemSlot::Tablet;
    }
    if tc == "jewel" || cls.contains("jewel") {
        return Poe2ItemSlot::Jewel;
    }
    if tc == "armour.boots" || cls.contains("boot") {
        return Poe2ItemSlot::Boots;
    }
    if tc == "armour.helmet" || cls.contains("helmet") {
        return Poe2ItemSlot::Helmet;
    }
    if tc == "armour.chest" || cls.contains("body armour") {
        return Poe2ItemSlot::BodyArmour;
    }
    if tc == "armour.gloves" || cls.contains("glove") {
        return Poe2ItemSlot::Gloves;
    }
    if tc == "armour.focus" || cls.contains("focus") || cls.contains("foci") {
        return Poe2ItemSlot::Focus;
    }
    if tc == "armour.shield" || tc == "armour.buckler" || cls.contains("shield") || cls.contains("buckler") {
        return Poe2ItemSlot::Shield;
    }
    if tc == "armour.quiver" || cls.contains("quiver") {
        return Poe2ItemSlot::Quiver;
    }
    if tc == "accessory.amulet" || cls.contains("amulet") {
        return Poe2ItemSlot::Amulet;
    }
    if tc == "accessory.ring" || cls.contains("ring") {
        return Poe2ItemSlot::Ring;
    }
    if tc == "accessory.belt" || cls.contains("belt") {
        return Poe2ItemSlot::Belt;
    }
    if tc.starts_with("flask") || cls.contains("flask") || cls.contains("charm") {
        return Poe2ItemSlot::FlaskOrCharm;
    }
    if matches!(tc.as_str(), "weapon.wand" | "weapon.staff" | "weapon.sceptre")
        || cls.contains("wand")
        || cls.contains("sceptre")
        || (cls.contains("staves") && !cls.contains("quarter"))
    {
        return Poe2ItemSlot::CasterWeapon;
    }
    if tc.starts_with("weapon") || item.weapon_stats.is_some() {
        return Poe2ItemSlot::AttackWeapon;
    }
    Poe2ItemSlot::Other
}

/// Evaluates a parsed PoE 2 item deterministically and returns a transparent `CouldValueSignal`
/// with slot-aware modifier weights, anti-redundancy aggregate property selections, and top 2–4
/// auto-selected filter indices.
#[allow(dead_code)]
pub fn score_and_select_item(
    item: &ParsedPoe2Item,
    quick_val: Option<&QuickValuation>,
) -> CouldValueSignal {
    score_and_select_item_with_known_stats(item, quick_val, None)
}

/// Same as `score_and_select_item`, verifying official `pseudo` stat availability against the
/// live-synced `trade2/data/stats` ID set when provided.
pub fn score_and_select_item_with_known_stats(
    item: &ParsedPoe2Item,
    quick_val: Option<&QuickValuation>,
    known_stat_ids: Option<&HashSet<String>>,
) -> CouldValueSignal {
    score_and_select_item_with_known_stats_and_relax(item, quick_val, known_stat_ids, 0.10)
}

/// Same as `score_and_select_item_with_known_stats`, applying the caller's configured Broad
/// tolerance (`relax_pct`) to synthesized combined modifier floors.
pub fn score_and_select_item_with_known_stats_and_relax(
    item: &ParsedPoe2Item,
    quick_val: Option<&QuickValuation>,
    known_stat_ids: Option<&HashSet<String>>,
    relax_pct: f64,
) -> CouldValueSignal {
    let slot = classify_poe2_slot(item);

    // Map each parsed mod index -> its index inside `filters.mods` (only matched stat_id mods)
    let mut filter_idx_by_mod: Vec<Option<usize>> = Vec::with_capacity(item.mods.len());
    let mut f_cursor = 0usize;
    for m in &item.mods {
        if m.stat_id.is_some() {
            filter_idx_by_mod.push(Some(f_cursor));
            f_cursor += 1;
        } else {
            filter_idx_by_mod.push(None);
        }
    }

    // Fast path for Currency / Gems — anchor transparently to cached poe.ninja valuation
    if slot == Poe2ItemSlot::CurrencyOrGem {
        return score_currency_or_gem(item, quick_val, &filter_idx_by_mod);
    }

    // Fast path for Uniques — anchor transparently to poe2scout market valuation + variant/corruption/socket flags,
    // while still synthesizing display-only family/same-stat totals (disabled by default so Unique search defaults never change).
    if item.rarity.eq_ignore_ascii_case("Unique") {
        let mut sig = score_unique_item(item, quick_val, &filter_idx_by_mod);
        let mut display_totals =
            synthesize_combined_mods_with_known_stats(item, relax_pct, known_stat_ids);
        for cf in &mut display_totals {
            cf.enabled = false;
        }
        sig.combined_mods = display_totals;
        return sig;
    }

    // 1. Evaluate aggregate properties & 0.0–5.0 property scores
    let (
        selected_properties,
        suppress_local_weapon_dmg,
        suppress_local_armour_def,
        prop_score_bonus,
        property_scores,
    ) = select_aggregate_properties(item, slot);

    // 2. Synthesize Same-Stat Merged (`⟑`) + Cross-Element Combined Complex-Query rows
    let mut combined_mods =
        synthesize_combined_mods_with_known_stats(item, relax_pct, known_stat_ids);

    // 3. Score every modifier with PoE 2 slot-aware rules (supporting BOTH Ctrl+Alt+C and plain Ctrl+C!)
    let mut mod_scores: Vec<ModScoreDetail> = Vec::with_capacity(item.mods.len());
    for (idx, m) in item.mods.iter().enumerate() {
        let mut detail = score_single_mod(
            item,
            m,
            idx,
            filter_idx_by_mod[idx],
            slot,
            suppress_local_weapon_dmg,
            suppress_local_armour_def,
        );
        if m.group == "rune" {
            detail.weight = 0.0;
            detail.score_5 = 0.0;
            detail.auto_selected = false;
            detail.reason = Some("Socketed augment — excluded from item pricing".to_string());
        } else if detail.reason.is_none() {
            detail.reason = Some(if detail.weight >= MIN_VALUABLE_MOD_WEIGHT {
                "High-value PoE 2 modifier".to_string()
            } else {
                "Modest roll — check manually to narrow results".to_string()
            });
        }
        detail.score_5 = weight_to_score_5(detail.weight);
        mod_scores.push(detail);
    }

    // 3B. Calibrate Same-Stat Merged (`⟑`) rows & transparent `3.8 + 5.0` score breakdowns
    let mut ele_res_covered: HashSet<usize> = combined_mods
        .iter()
        .find(|cf| cf.id == "combined_ele_res")
        .map(|cf| cf.member_mod_indices.iter().copied().collect())
        .unwrap_or_default();

    let mut max_ele_merge_w = 0.0_f64;
    for cf in &mut combined_mods {
        if cf.is_same_stat_merge {
            let members: Vec<&ModScoreDetail> = cf
                .member_mod_indices
                .iter()
                .filter_map(|&m_idx| mod_scores.get(m_idx))
                .collect();
            let all_redundant = !members.is_empty() && members.iter().all(|d| d.is_redundant_with_aggregate);
            let all_dead = !members.is_empty() && members.iter().all(|d| d.is_dead_mod);
            if all_redundant {
                cf.weight_score = 22.0;
                cf.score_5 = weight_to_score_5(22.0);
                cf.merged_score_breakdown = None;
            } else if all_dead {
                cf.weight_score = 8.0;
                cf.score_5 = weight_to_score_5(8.0);
                cf.merged_score_breakdown = None;
            } else {
                let merged_text = cf
                    .merged_display_text
                    .as_deref()
                    .unwrap_or(&cf.summary_text)
                    .to_ascii_lowercase();
                let (merged_w, _, _) = classify_mod_for_slot(&merged_text, cf.total_value, slot);
                let max_member_w = members.iter().map(|d| d.weight).fold(0.0_f64, f64::max);
                let final_w = merged_w.max(max_member_w).clamp(0.0, 100.0);
                cf.weight_score = final_w;
                cf.score_5 = weight_to_score_5(final_w);
                let parts: Vec<String> = members.iter().map(|d| format!("{:.1}", d.score_5)).collect();
                if parts.len() >= 2 {
                    cf.merged_score_breakdown = Some(parts.join(" + "));
                }
                if !ele_res_covered.is_empty()
                    && !cf.member_mod_indices.is_empty()
                    && cf
                        .member_mod_indices
                        .iter()
                        .all(|m_idx| ele_res_covered.contains(m_idx))
                {
                    max_ele_merge_w = max_ele_merge_w.max(final_w);
                }
            }
        } else {
            cf.score_5 = weight_to_score_5(cf.weight_score);
        }
    }

    // Calibrate `combined_ele_res` with member tier/roll/fractured weight & single-element merge
    // weight so strong single-res or implicit+explicit Fire Res items auto-select `Total Elemental
    // Resistance` while low rolls stay unchecked under the zero-junk rule.
    if let Some(ele_cf) = combined_mods.iter_mut().find(|cf| cf.id == "combined_ele_res") {
        let max_member_w = ele_cf
            .member_mod_indices
            .iter()
            .filter_map(|&m_idx| mod_scores.get(m_idx))
            .filter(|d| !d.is_dead_mod && !d.is_redundant_with_aggregate)
            .map(|d| d.weight)
            .fold(0.0_f64, f64::max);
        let final_w = ele_cf
            .weight_score
            .max(max_member_w)
            .max(max_ele_merge_w)
            .clamp(0.0, 100.0);
        ele_cf.weight_score = final_w;
        ele_cf.score_5 = weight_to_score_5(final_w);
    }

    // 4. Precision Zero-Junk Selection Budget:
    // NEVER pad with filler mods to reach a fixed count! If 1 mod is valuable, select 1;
    // if 0 mods are valuable, select 0 explicit mods cleanly.
    // Prefer valuable Combined rows over rigid single-element member rows (with mutual exclusion).
    let prop_budget_used = selected_properties.len();
    let max_constraints_left = match slot {
        Poe2ItemSlot::Waystone => 0,
        Poe2ItemSlot::Jewel => 3,
        _ => MAX_AUTO_SELECTED_FILTERS.saturating_sub(prop_budget_used),
    };

    // A total can be met by a different stat. Reserve individual Vaal rolls before
    // choosing totals so the search actually requires the exceptional modifier.
    let mut selected_mod_indices = Vec::new();
    for d in mod_scores
        .iter_mut()
        .filter(|d| d.filter_index.is_some() && item.is_vaal_overroll(&item.mods[d.mod_index]))
        .take(max_constraints_left)
    {
        d.auto_selected = true;
        d.reason = Some("Vaal roll above the normal range".to_string());
        selected_mod_indices.push(d.mod_index);
    }
    // If the total cannot be used, the other resistances can compete for their own slots.
    if selected_mod_indices.iter().any(|i| ele_res_covered.contains(i)) {
        ele_res_covered.clear();
    }
    let mut covered_by_combined: HashSet<usize> = HashSet::new();
    let mut selected_combined_count = 0usize;

    // Sort combined candidates by weight_score descending, preferring `combined_ele_res` over
    // single-element resistance merges when both cover elemental resistances.
    let mut combined_order: Vec<usize> = (0..combined_mods.len()).collect();
    combined_order.sort_by(|&a, &b| {
        combined_mods[b]
            .weight_score
            .partial_cmp(&combined_mods[a].weight_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                (combined_mods[b].id == "combined_ele_res")
                    .cmp(&(combined_mods[a].id == "combined_ele_res"))
            })
            .then_with(|| {
                combined_mods[b]
                    .member_mod_indices
                    .len()
                    .cmp(&combined_mods[a].member_mod_indices.len())
            })
    });

    for c_idx in combined_order {
        if selected_combined_count + selected_mod_indices.len() >= max_constraints_left {
            break;
        }
        let cf = &combined_mods[c_idx];
        if cf.member_mod_indices.iter().any(|i| selected_mod_indices.contains(i)) {
            continue;
        }
        // Tuck single-element resistance same-stat merges (e.g. Ruby Ring Imp+Exp Fire Res) under
        // Hidden Mods whenever `Total Elemental Resistance` covers them.
        if cf.is_same_stat_merge
            && !ele_res_covered.is_empty()
            && !cf.member_mod_indices.is_empty()
            && cf
                .member_mod_indices
                .iter()
                .all(|m_idx| ele_res_covered.contains(m_idx))
        {
            continue;
        }
        if cf.weight_score < MIN_VALUABLE_COMBINED_WEIGHT {
            continue;
        }
        // Avoid overlapping two combined groups covering the same member rows
        if cf
            .member_mod_indices
            .iter()
            .any(|m_idx| covered_by_combined.contains(m_idx))
        {
            continue;
        }
        let members = cf.member_mod_indices.clone();
        combined_mods[c_idx].enabled = true;
        selected_combined_count += 1;
        for m_idx in members {
            covered_by_combined.insert(m_idx);
            if let Some(ms) = mod_scores.get_mut(m_idx) {
                ms.auto_selected = false;
                ms.reason = Some(format!(
                    "Included in {} above",
                    combined_mods[c_idx].label
                ));
            }
        }
    }

    let remaining_mod_slots = max_constraints_left.saturating_sub(selected_combined_count);
    let mut ranked_candidates: Vec<(usize, f64)> = mod_scores
        .iter()
        .enumerate()
        .filter(|(_, d)| {
            !d.auto_selected
                && !d.is_dead_mod
                && !d.is_redundant_with_aggregate
                && !covered_by_combined.contains(&d.mod_index)
                && !ele_res_covered.contains(&d.mod_index)
                && d.weight >= MIN_VALUABLE_MOD_WEIGHT
                && !matches!(item.mods[d.mod_index].group.as_str(), "rune" | "enchant" | "skill")
        })
        .map(|(idx, d)| (idx, d.weight))
        .collect();

    ranked_candidates.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    for (idx, weight) in ranked_candidates {
        if selected_mod_indices.len() >= remaining_mod_slots {
            break;
        }
        let total_so_far = prop_budget_used + selected_combined_count + selected_mod_indices.len();
        if total_so_far >= 3 && weight < 72.0 {
            continue;
        }
        mod_scores[idx].auto_selected = true;
        selected_mod_indices.push(idx);
    }

    // 5. Compute composite 0..100 CouldValue score & top 2–3 concise human-readable reasons
    let mut reasons_with_priority: Vec<(f64, String)> = Vec::new();
    for p in &selected_properties {
        let prio = if p.key == "pdps" || p.key == "edps" || p.key == "dps" {
            88.0
        } else if p.key == "spirit" {
            84.0
        } else {
            72.0
        };
        reasons_with_priority.push((prio, p.reason.clone()));
    }
    for cf in &combined_mods {
        if cf.enabled {
            reasons_with_priority.push((cf.weight_score, cf.summary_text.clone()));
        }
    }
    for &idx in &selected_mod_indices {
        if let Some(ref r) = mod_scores[idx].reason {
            reasons_with_priority.push((mod_scores[idx].weight, r.clone()));
        }
    }

    // Also credit high-value Fractured / Enchant / Extra-Socket crafting value even if not selected
    let has_high_ilvl = item.item_level.unwrap_or(0) >= 81;
    let has_strong_fracture = mod_scores
        .iter()
        .any(|d| item.mods[d.mod_index].group == "fractured" && d.weight >= 65.0);
    let extra_sockets = has_extra_sockets(item, slot);
    if extra_sockets && !selected_properties.iter().any(|p| p.key == "sockets") {
        reasons_with_priority.push((
            64.0,
            format!("{} Augment Sockets", item.sockets.unwrap_or(0)),
        ));
    }
    if item.twice_corrupted {
        reasons_with_priority.push((68.0, "Twice Corrupted".to_string()));
    }

    let mut sorted_weights: Vec<f64> = mod_scores
        .iter()
        .filter(|d| !d.is_dead_mod && !d.is_redundant_with_aggregate)
        .map(|d| d.weight)
        .collect();
    sorted_weights.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));

    let strong_mod_count = sorted_weights.iter().filter(|&&w| w >= 60.0).count();
    let avg_top3 = if sorted_weights.is_empty() {
        0.0
    } else {
        let take = sorted_weights.iter().take(3);
        let cnt = sorted_weights.len().min(3) as f64;
        take.sum::<f64>() / cnt
    };

    let mut raw_score = prop_score_bonus + avg_top3 * 0.68 + (strong_mod_count as f64) * 8.5;
    if has_strong_fracture {
        raw_score += 12.0;
    }
    if has_high_ilvl && !item.corrupted {
        raw_score += 4.0;
    }
    if extra_sockets {
        raw_score += 6.0;
    }
    // Waystone scoring relies on Tier + IIR + Pack Size
    if slot == Poe2ItemSlot::Waystone {
        if let Some(ref w) = item.waystone_stats {
            let tier_pts = (w.tier.unwrap_or(1) as f64 / 16.0) * 35.0;
            let iir_pts = (w.item_rarity.unwrap_or(0.0) / 140.0).min(1.0) * 35.0;
            let pack_pts = (w.pack_size.unwrap_or(0.0) / 40.0).min(1.0) * 20.0;
            let drop_pts = (w.waystone_drop_chance.unwrap_or(0.0) / 300.0).min(1.0) * 10.0;
            raw_score = tier_pts + iir_pts + pack_pts + drop_pts;
        }
    }

    let score = raw_score.round().clamp(0.0, 100.0) as u8;

    // Classify transparent tier
    let is_exceptional = is_exceptional_crafting_base(item);
    let is_crafting_base = is_exceptional
        || (!item.corrupted
            && (item.rarity.eq_ignore_ascii_case("Normal")
                || item.rarity.eq_ignore_ascii_case("Magic")
                || (has_strong_fracture && strong_mod_count <= 2))
            && (has_high_ilvl || has_strong_fracture || extra_sockets));

    let score = if is_exceptional {
        score.max(66)
    } else {
        score
    };

    let tier = if is_crafting_base && score < 72 {
        if reasons_with_priority.is_empty() {
            if let Some(q) = item.quality.filter(|&q| q > 20) {
                reasons_with_priority.push((68.0, format!("Exceptional +{q}% Quality Base")));
            }
            if let Some(ilvl) = item.item_level {
                reasons_with_priority.push((60.0, format!("iLvl {ilvl} Uncorrupted Base")));
            }
        }
        "Crafting Base"
    } else if score >= 72 {
        "High Potential"
    } else if score >= 48 {
        "Decent / Sellable"
    } else if slot == Poe2ItemSlot::Waystone || slot == Poe2ItemSlot::Tablet || score >= 30 {
        "Niche / Check"
    } else {
        "Likely Low Value"
    };

    reasons_with_priority.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut reasons: Vec<String> = Vec::new();
    for (_, r) in reasons_with_priority {
        if !reasons.iter().any(|existing| existing.eq_ignore_ascii_case(&r)) {
            reasons.push(r);
        }
        if reasons.len() >= 3 {
            break;
        }
    }
    if reasons.is_empty() {
        if tier == "Likely Low Value" {
            reasons.push("Low-impact or low-tier modifiers".to_string());
        } else {
            reasons.push("Check live listings for exact comps".to_string());
        }
    }

    CouldValueSignal {
        tier: tier.to_string(),
        score,
        reasons,
        selected_mod_indices,
        selected_properties,
        mod_scores,
        combined_mods,
        property_scores,
    }
}

/// Applies the `CouldValueSignal`'s auto-selected properties, combined complex-query rows, and
/// individual modifiers onto a `PriceCheckFilterState` with smart relaxed bounds (`relax_pct`).
/// Enforces mutual exclusion between enabled combined rows and their individual member mods.
pub fn apply_could_value_to_filters(
    item: &ParsedPoe2Item,
    signal: &CouldValueSignal,
    filters: &mut PriceCheckFilterState,
    relax_pct: f64,
) {
    // 1. Apply aggregate properties
    for prop in &signal.selected_properties {
        let relaxed = match prop.key.as_str() {
            "waystone_tier" | "sockets" => prop.min_value,
            _ => relax_filter_min(prop.min_value, relax_pct),
        };
        match prop.key.as_str() {
            "pdps" => filters.min_pdps = Some(relaxed),
            "edps" => filters.min_edps = Some(relaxed),
            "dps" => filters.min_dps = Some(relaxed),
            "aps" => filters.min_aps = Some(relaxed),
            "crit" => filters.min_crit = Some(relaxed),
            "es" => filters.min_energy_shield = Some(relaxed),
            "ev" => filters.min_evasion = Some(relaxed),
            "ar" => filters.min_armour = Some(relaxed),
            "ward" => filters.min_runic_ward = Some(relaxed),
            "spirit" => filters.min_spirit = Some(relaxed),
            "sockets" => filters.min_sockets = Some(relaxed.round().max(1.0) as u32),
            "waystone_tier" => filters.min_waystone_tier = Some(relaxed.round().max(1.0) as u32),
            "waystone_iir" => filters.min_waystone_iir = Some(relaxed),
            "waystone_pack" => filters.min_waystone_pack_size = Some(relaxed),
            _ => {}
        }
    }

    // 2. Apply synthesized Combined Complex-Query rows
    let mut covered_members: HashSet<usize> = HashSet::new();
    filters.combined_mods = signal
        .combined_mods
        .iter()
        .map(|cf| {
            let mut copy = cf.clone();
            copy.min = Some(relax_filter_min(cf.total_value, relax_pct));
            if copy.enabled {
                for &m_idx in &copy.member_mod_indices {
                    covered_members.insert(m_idx);
                }
            }
            copy
        })
        .collect();

    // 3. Apply auto-selected individual modifiers (skipping members covered by an enabled combined row)
    for detail in &signal.mod_scores {
        let Some(f_idx) = detail.filter_index else {
            continue;
        };
        let Some(mf) = filters.mods.get_mut(f_idx) else {
            continue;
        };
        if detail.auto_selected && !covered_members.contains(&detail.mod_index) {
            mf.enabled = true;
            let src_mod = &item.mods[detail.mod_index];
            let (min_b, max_b) = relaxed_bounds_for_mod(
                src_mod.primary_value,
                src_mod.negated,
                detail.discrete_exact_min
                    || is_tablet_usage_mod(item, src_mod)
                    || item.is_vaal_overroll(src_mod),
                relax_pct,
            );
            mf.min = min_b;
            mf.max = max_b;
        } else if covered_members.contains(&detail.mod_index) {
            mf.enabled = false;
        }
    }
}

fn score_currency_or_gem(
    item: &ParsedPoe2Item,
    quick_val: Option<&QuickValuation>,
    filter_idx_by_mod: &[Option<usize>],
) -> CouldValueSignal {
    let mod_scores: Vec<ModScoreDetail> = item
        .mods
        .iter()
        .enumerate()
        .map(|(i, _)| ModScoreDetail {
            mod_index: i,
            filter_index: filter_idx_by_mod[i],
            weight: 0.0,
            score_5: 0.0,
            auto_selected: false,
            reason: None,
            is_redundant_with_aggregate: false,
            is_dead_mod: false,
            discrete_exact_min: false,
        })
        .collect();

    if let Some(qv) = quick_val {
        let (tier, score) = if qv.unit_divine >= 1.0 || qv.stack_divine >= 1.0 {
            ("High Potential", 90u8)
        } else if qv.unit_exalt >= 15.0 || qv.stack_exalt >= 30.0 {
            ("Decent / Sellable", 68u8)
        } else if qv.unit_exalt >= 2.0 {
            ("Niche / Check", 45u8)
        } else {
            ("Likely Low Value", 22u8)
        };
        let mut reasons = vec![format!("Market rate via {}", qv.source)];
        if item.stack_size > 1 {
            reasons.push(format!("{}× stack", item.stack_size));
        }
        return CouldValueSignal {
            tier: tier.to_string(),
            score,
            reasons,
            selected_mod_indices: Vec::new(),
            selected_properties: Vec::new(),
            mod_scores,
            combined_mods: Vec::new(),
            property_scores: HashMap::new(),
        };
    }

    let mut reasons = Vec::new();
    let (tier, score) = if item.rarity.eq_ignore_ascii_case("Gem") {
        let lvl = item.gem_level.unwrap_or(0);
        let q = item.quality.unwrap_or(0);
        let gs = item.gem_sockets.unwrap_or(0);
        if lvl >= 20 || gs >= 5 || q >= 20 {
            if lvl >= 20 {
                reasons.push(format!("Level {lvl} Gem"));
            }
            if gs >= 5 {
                reasons.push(format!("{gs} Support Sockets"));
            }
            if q >= 20 {
                reasons.push(format!("+{q}% Quality"));
            }
            ("High Potential", 78u8)
        } else {
            reasons.push("Check Gem level & sockets".to_string());
            ("Niche / Check", 40u8)
        }
    } else {
        reasons.push("Live market lookup".to_string());
        ("Niche / Check", 45u8)
    };

    CouldValueSignal {
        tier: tier.to_string(),
        score,
        reasons,
        selected_mod_indices: Vec::new(),
        selected_properties: Vec::new(),
        mod_scores,
        combined_mods: Vec::new(),
        property_scores: HashMap::new(),
    }
}

fn score_unique_item(
    item: &ParsedPoe2Item,
    quick_val: Option<&QuickValuation>,
    filter_idx_by_mod: &[Option<usize>],
) -> CouldValueSignal {
    let slot = classify_poe2_slot(item);
    let mut selected_mod_indices = Vec::new();
    let mut selected_properties: Vec<AutoSelectPropertySuggestion> = Vec::new();
    let mut property_scores: HashMap<String, f64> = HashMap::new();
    let mut mod_scores = Vec::with_capacity(item.mods.len());
    let mut reasons: Vec<String> = Vec::new();
    let mut score: f64 = 45.0; // Uniques start at Niche / Check — never falsely "Likely Low Value" unless verified cheap!

    // High-socket Uniques (e.g. 4/5-socket Morior Invictus, 2-socket Tangletongue/Helmets/Gloves)
    let is_high_socket_unique = match slot {
        Poe2ItemSlot::BodyArmour => item.sockets.unwrap_or(0) >= 3,
        Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::CasterWeapon => {
            let tc = item.trade_category.as_deref().unwrap_or("");
            let is_2h = matches!(
                tc,
                "weapon.bow"
                    | "weapon.crossbow"
                    | "weapon.warstaff"
                    | "weapon.staff"
                    | "weapon.twosword"
                    | "weapon.twoaxe"
                    | "weapon.twomace"
                    | "weapon.talisman"
            );
            if is_2h {
                item.sockets.unwrap_or(0) >= 3
            } else {
                item.sockets.unwrap_or(0) >= 2
            }
        }
        Poe2ItemSlot::Helmet
        | Poe2ItemSlot::Gloves
        | Poe2ItemSlot::Boots
        | Poe2ItemSlot::Shield
        | Poe2ItemSlot::Focus => item.sockets.unwrap_or(0) >= 2,
        _ => false,
    };
    if is_high_socket_unique {
        if let Some(s) = item.sockets {
            selected_properties.push(AutoSelectPropertySuggestion {
                key: "sockets".to_string(),
                label: "Augment Sockets".to_string(),
                min_value: s as f64,
                reason: format!("{s} Sockets"),
            });
            property_scores.insert("sockets".to_string(), if s >= 4 { 4.8 } else { 4.0 });
        }
    }

    let mut per_socket_selected = 0usize;
    let mut standout_roll_selected = 0usize;

    for (idx, m) in item.mods.iter().enumerate() {
        let low = m.text.to_ascii_lowercase();
        let val = m.primary_value.unwrap_or(0.0);
        let is_pipe_variant = m.stat_id.as_deref().map(|s| s.contains('|')).unwrap_or(false);
        let is_hh_steal_enchant = m
            .stat_id
            .as_deref()
            .is_some_and(crate::trade::stat_matcher::is_headhunter_stealing_enchant_id);
        let is_desecrated = m.group == "desecrated";
        let is_per_socket_variant = low.contains("per socket filled") && m.group != "rune";
        let has_variable_range = m.roll_ranges.iter().any(|r| (r.max - r.min).abs() > 1e-6);
        let is_high_roll_pct = has_variable_range
            && m.roll_percentile.is_some_and(|p| p >= 70.0)
            && !matches!(m.group.as_str(), "rune" | "enchant" | "skill");
        let is_key_unique_spread = !matches!(m.group.as_str(), "rune" | "enchant" | "skill")
            && ((low.contains("bonuses gained from") && low.contains("equipped ring") && val >= 25.0)
                || (slot == Poe2ItemSlot::AttackWeapon
                    && low.contains("to critical hit chance")
                    && val >= 3.5)
                || (slot == Poe2ItemSlot::Belt
                    && low.contains("charm slot")
                    && val >= 3.0));

        let mut auto_sel = false;
        let mut discrete_exact = is_tablet_usage_mod(item, m);
        let mut reason = None;
        let weight = if m.stat_id.is_some() && item.is_vaal_overroll(m) {
            auto_sel = true;
            reason = Some("Vaal roll above the normal range".to_string());
            92.0
        } else if is_pipe_variant {
            auto_sel = true;
            reason = Some("Variant-defining Unique mod".to_string());
            92.0
        } else if is_hh_steal_enchant {
            auto_sel = true;
            reason = Some("Corrupted Headhunter stealing enchant".to_string());
            90.0
        } else if is_per_socket_variant && per_socket_selected < 3 {
            auto_sel = true;
            per_socket_selected += 1;
            reason = Some("Random per-socket Unique mod".to_string());
            88.0
        } else if is_desecrated && selected_mod_indices.len() < 2 {
            auto_sel = true;
            reason = Some("Desecrated Unique mod".to_string());
            76.0
        } else if (is_key_unique_spread || is_high_roll_pct)
            && standout_roll_selected < 2
            && selected_mod_indices.len() < 3
        {
            auto_sel = true;
            standout_roll_selected += 1;
            if low.contains("charm slot") {
                discrete_exact = true;
            }
            reason = Some(if is_high_roll_pct {
                format!("High Unique roll ({:.0}%)", m.roll_percentile.unwrap_or(0.0))
            } else {
                "Key high-variance Unique roll".to_string()
            });
            78.0
        } else {
            40.0
        };

        if auto_sel {
            selected_mod_indices.push(idx);
        }
        mod_scores.push(ModScoreDetail {
            mod_index: idx,
            filter_index: filter_idx_by_mod[idx],
            weight,
            score_5: weight_to_score_5(weight),
            auto_selected: auto_sel,
            reason,
            is_redundant_with_aggregate: false,
            is_dead_mod: false,
            discrete_exact_min: discrete_exact,
        });
    }

    if let Some(qv) = quick_val {
        if qv.unit_divine >= 1.0 {
            score = 92.0;
            reasons.push(format!("{:.1} Div cached ({})", qv.unit_divine, qv.source));
        } else if qv.unit_exalt >= 25.0 {
            score = 70.0;
            reasons.push(format!("{:.0} Ex cached ({})", qv.unit_exalt, qv.source));
        } else if qv.unit_exalt >= 5.0 {
            score = 48.0;
            reasons.push(format!("{:.0} Ex cached ({})", qv.unit_exalt, qv.source));
        } else {
            score = 26.0;
            reasons.push(format!("{:.1} Ex cached ({})", qv.unit_exalt, qv.source));
        }
    }

    if item.twice_corrupted {
        score = (score + 20.0).max(78.0);
        reasons.push("Twice Corrupted".to_string());
    }
    if item.sockets.unwrap_or(0) >= 3 {
        score = (score + 12.0).max(74.0);
        reasons.push(format!("{} Augment Sockets", item.sockets.unwrap_or(0)));
    }
    if !selected_mod_indices.is_empty() {
        score = (score + 10.0).max(62.0);
        reasons.push("Variant-specific Unique roll".to_string());
    }
    if item.mods.iter().any(|m| m.group == "enchant") {
        score += 8.0;
        reasons.push("Corrupted Enchantment".to_string());
    }

    let final_score = score.round().clamp(0.0, 100.0) as u8;
    let tier = if final_score >= 72 {
        "High Potential"
    } else if final_score >= 48 {
        "Decent / Sellable"
    } else if final_score >= 30 || quick_val.is_none() {
        "Niche / Check"
    } else {
        "Likely Low Value"
    };

    if reasons.is_empty() {
        reasons.push("Check Unique roll & corruption comps".to_string());
    }
    reasons.truncate(3);

    CouldValueSignal {
        tier: tier.to_string(),
        score: final_score,
        reasons,
        selected_mod_indices,
        selected_properties,
        mod_scores,
        combined_mods: Vec::new(),
        property_scores,
    }
}

fn select_aggregate_properties(
    item: &ParsedPoe2Item,
    slot: Poe2ItemSlot,
) -> (
    Vec<AutoSelectPropertySuggestion>,
    bool,
    bool,
    f64,
    HashMap<String, f64>,
) {
    let mut props = Vec::new();
    let mut prop_scores: HashMap<String, f64> = HashMap::new();
    let mut suppress_local_weapon_dmg = false;
    let mut suppress_local_armour_def = false;
    let mut bonus = 0.0;

    // Attack Weapons -> score DPS / APS / Crit transparently using Q20-normalized pDPS/Total DPS
    // with separate 1H vs 2H thresholds so 1H Swords/Daggers/Traps/Maces/Axes select pDPS cleanly.
    if slot == Poe2ItemSlot::AttackWeapon {
        if let Some(ref ws) = item.weapon_stats {
            let tc = item.trade_category.as_deref().unwrap_or("");
            let is_one_hand = matches!(
                tc,
                "weapon.onesword"
                    | "weapon.oneaxe"
                    | "weapon.onemace"
                    | "weapon.dagger"
                    | "weapon.claw"
                    | "weapon.flail"
                    | "weapon.trap"
            );
            let (pdps_thresh, edps_thresh, total_thresh, scale_ref) = if is_one_hand {
                (170.0, 170.0, 210.0, 420.0)
            } else {
                (250.0, 250.0, 300.0, 620.0)
            };

            let eff_pdps = ws.effective_physical_dps();
            let eff_total = ws.effective_total_dps();
            if eff_pdps >= pdps_thresh {
                prop_scores.insert("pdps".to_string(), (((eff_pdps / scale_ref) * 5.0).clamp(2.2, 5.0) * 10.0).round() / 10.0);
            }
            if ws.elemental_dps >= edps_thresh {
                prop_scores.insert("edps".to_string(), (((ws.elemental_dps / scale_ref) * 5.0).clamp(2.2, 5.0) * 10.0).round() / 10.0);
            }
            if eff_total >= total_thresh {
                prop_scores.insert("dps".to_string(), (((eff_total / (scale_ref + 60.0)) * 5.0).clamp(2.4, 5.0) * 10.0).round() / 10.0);
            }
            if ws.attacks_per_second >= 1.9 {
                let aps_s = if ws.attacks_per_second >= 2.5 { 5.0 } else if ws.attacks_per_second >= 2.2 { 4.5 } else if ws.attacks_per_second >= 2.0 { 3.9 } else { 3.2 };
                prop_scores.insert("aps".to_string(), aps_s);
            }
            if let Some(crit) = ws.crit_chance {
                if crit >= 8.5 {
                    let cs = if crit >= 11.5 { 4.8 } else if crit >= 10.0 { 4.2 } else { 3.5 };
                    prop_scores.insert("crit".to_string(), cs);
                }
            }
            if eff_pdps >= pdps_thresh && eff_pdps >= eff_total * 0.65 {
                props.push(AutoSelectPropertySuggestion {
                    key: "pdps".to_string(),
                    label: "Physical DPS".to_string(),
                    min_value: eff_pdps,
                    reason: format!("{:.0} pDPS", eff_pdps),
                });
                suppress_local_weapon_dmg = true;
                bonus += if eff_pdps >= scale_ref * 0.95 {
                    38.0
                } else if eff_pdps >= scale_ref * 0.68 {
                    26.0
                } else {
                    15.0
                };
            } else if ws.elemental_dps >= edps_thresh && ws.elemental_dps >= eff_total * 0.65 {
                props.push(AutoSelectPropertySuggestion {
                    key: "edps".to_string(),
                    label: "Elemental DPS".to_string(),
                    min_value: ws.elemental_dps,
                    reason: format!("{:.0} eDPS", ws.elemental_dps),
                });
                suppress_local_weapon_dmg = true;
                bonus += if ws.elemental_dps >= scale_ref * 0.95 {
                    36.0
                } else if ws.elemental_dps >= scale_ref * 0.68 {
                    24.0
                } else {
                    14.0
                };
            } else if eff_total >= total_thresh {
                props.push(AutoSelectPropertySuggestion {
                    key: "dps".to_string(),
                    label: "Total DPS".to_string(),
                    min_value: eff_total,
                    reason: format!("{:.0} Total DPS", eff_total),
                });
                suppress_local_weapon_dmg = true;
                bonus += if eff_total >= scale_ref * 1.05 {
                    36.0
                } else if eff_total >= scale_ref * 0.72 {
                    24.0
                } else {
                    14.0
                };
            } else if ws.attacks_per_second >= 2.2 {
                props.push(AutoSelectPropertySuggestion {
                    key: "aps".to_string(),
                    label: "Attacks per Second".to_string(),
                    min_value: ws.attacks_per_second,
                    reason: format!("{:.2} APS", ws.attacks_per_second),
                });
                bonus += if ws.attacks_per_second >= 2.6 { 30.0 } else { 18.0 };
            }
        }
    }

    // Armour / Shields / Foci -> prefer aggregate Q20-normalized defense filter over redundant local mods
    if matches!(
        slot,
        Poe2ItemSlot::BodyArmour
            | Poe2ItemSlot::Helmet
            | Poe2ItemSlot::Gloves
            | Poe2ItemSlot::Boots
            | Poe2ItemSlot::Shield
            | Poe2ItemSlot::Focus
    ) {
        if let Some(ref d) = item.defense_stats {
            let (es_thresh, ev_thresh, ar_thresh, ward_thresh) = match slot {
                Poe2ItemSlot::BodyArmour => (380.0, 900.0, 1000.0, 220.0),
                Poe2ItemSlot::Helmet => (220.0, 420.0, 460.0, 120.0),
                Poe2ItemSlot::Shield | Poe2ItemSlot::Focus => (220.0, 420.0, 500.0, 90.0),
                Poe2ItemSlot::Gloves | Poe2ItemSlot::Boots => (140.0, 280.0, 320.0, 100.0),
                _ => (9999.0, 9999.0, 9999.0, 9999.0),
            };

            let mut best_def: Option<(&str, &str, f64, f64)> = None;
            if let Some(es) = d.effective_energy_shield() {
                if es >= es_thresh {
                    best_def = Some(("es", "Energy Shield", es, es / es_thresh));
                }
            }
            if let Some(ward) = d.effective_runic_ward() {
                if ward >= ward_thresh {
                    let ratio = ward / ward_thresh;
                    if best_def.map(|b| ratio > b.3).unwrap_or(true) {
                        best_def = Some(("ward", "Runic Ward", ward, ratio));
                    }
                }
            }
            if let Some(ev) = d.effective_evasion() {
                if ev >= ev_thresh {
                    let ratio = ev / ev_thresh;
                    if best_def.map(|b| ratio > b.3).unwrap_or(true) {
                        best_def = Some(("ev", "Evasion", ev, ratio));
                    }
                }
            }
            if let Some(ar) = d.effective_armour() {
                if ar >= ar_thresh {
                    let ratio = ar / ar_thresh;
                    if best_def.map(|b| ratio > b.3).unwrap_or(true) {
                        best_def = Some(("ar", "Armour", ar, ratio));
                    }
                }
            }

            if let Some((key, label, val, ratio)) = best_def {
                // On Boots, Movement Speed is king so only auto-select defense if it's genuinely high (ratio >= 1.25)
                if slot != Poe2ItemSlot::Boots || ratio >= 1.25 {
                    props.push(AutoSelectPropertySuggestion {
                        key: key.to_string(),
                        label: label.to_string(),
                        min_value: val,
                        reason: format!("{:.0} {label}", val),
                    });
                    suppress_local_armour_def = true;
                    prop_scores.insert(key.to_string(), ((ratio * 3.2).clamp(2.5, 5.0) * 10.0).round() / 10.0);
                    bonus += (ratio * 14.0).clamp(12.0, 28.0);
                }
            }

            if slot == Poe2ItemSlot::BodyArmour {
                if let Some(sp) = d.spirit {
                    if sp >= 30.0 {
                        props.push(AutoSelectPropertySuggestion {
                            key: "spirit".to_string(),
                            label: "Spirit".to_string(),
                            min_value: sp,
                            reason: format!("+{:.0} Spirit", sp),
                        });
                        bonus += 22.0;
                    }
                }
            }
        }
    }

    // Sceptres -> Spirit property
    if slot == Poe2ItemSlot::CasterWeapon {
        if let Some(sp) = item.defense_stats.as_ref().and_then(|d| d.spirit) {
            if sp >= 120.0 {
                props.push(AutoSelectPropertySuggestion {
                    key: "spirit".to_string(),
                    label: "Spirit".to_string(),
                    min_value: sp,
                    reason: format!("{:.0} Spirit", sp),
                });
                bonus += if sp >= 160.0 { 26.0 } else { 15.0 };
            }
        }
    }

    // Extra Rune Sockets (e.g., 3 sockets on chest/2H, 2+ on helm/boots/gloves)
    if has_extra_sockets(item, slot) && props.len() < 2 && slot != Poe2ItemSlot::Waystone {
        if let Some(s) = item.sockets {
            props.push(AutoSelectPropertySuggestion {
                key: "sockets".to_string(),
                label: "Augment Sockets".to_string(),
                min_value: s as f64,
                reason: format!("{s} Sockets"),
            });
            bonus += 10.0;
        }
    }

    // Waystones -> Tier + IIR / Pack Size (never negative danger mods!)
    if slot == Poe2ItemSlot::Waystone {
        if let Some(ref w) = item.waystone_stats {
            if let Some(tier) = w.tier {
                props.push(AutoSelectPropertySuggestion {
                    key: "waystone_tier".to_string(),
                    label: "Waystone Tier".to_string(),
                    min_value: tier as f64,
                    reason: format!("Tier {tier} Waystone"),
                });
            }
            if let Some(iir) = w.item_rarity {
                if iir >= 60.0 {
                    props.push(AutoSelectPropertySuggestion {
                        key: "waystone_iir".to_string(),
                        label: "Item Rarity".to_string(),
                        min_value: iir,
                        reason: format!("+{:.0}% Item Rarity", iir),
                    });
                }
            }
            if let Some(pack) = w.pack_size {
                if pack >= 20.0 {
                    props.push(AutoSelectPropertySuggestion {
                        key: "waystone_pack".to_string(),
                        label: "Pack Size".to_string(),
                        min_value: pack,
                        reason: format!("+{:.0}% Pack Size", pack),
                    });
                }
            }
        }
    }

    for p in &props {
        if p.key == "spirit" {
            prop_scores.entry("spirit".to_string()).or_insert(4.4);
        } else if p.key == "sockets" {
            prop_scores.entry("sockets".to_string()).or_insert(3.6);
        }
    }
    (props, suppress_local_weapon_dmg, suppress_local_armour_def, bonus, prop_scores)
}

fn has_extra_sockets(item: &ParsedPoe2Item, slot: Poe2ItemSlot) -> bool {
    let s = item.sockets.unwrap_or(0);
    match slot {
        Poe2ItemSlot::BodyArmour => s >= 3,
        Poe2ItemSlot::Helmet | Poe2ItemSlot::Boots | Poe2ItemSlot::Gloves | Poe2ItemSlot::Shield | Poe2ItemSlot::Focus => s >= 2,
        Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::CasterWeapon => s >= 3,
        _ => false,
    }
}

fn score_single_mod(
    item: &ParsedPoe2Item,
    m: &ParsedItemMod,
    mod_index: usize,
    filter_index: Option<usize>,
    slot: Poe2ItemSlot,
    suppress_local_weapon_dmg: bool,
    suppress_local_armour_def: bool,
) -> ModScoreDetail {
    let low = m.text.to_ascii_lowercase();
    let val = m.primary_value.unwrap_or(0.0);
    let tablet_usage = is_tablet_usage_mod(item, m);

    // Waystone explicit mods are difficulty/danger modifiers, never positive gear value filters
    if slot == Poe2ItemSlot::Waystone {
        return ModScoreDetail {
            mod_index,
            filter_index,
            weight: 0.0,
            score_5: 0.0,
            auto_selected: false,
            reason: None,
            is_redundant_with_aggregate: false,
            is_dead_mod: true,
            discrete_exact_min: false,
        };
    }

    // 1. Redundancy check against aggregate DPS / Defense filters
    if suppress_local_weapon_dmg && is_local_weapon_damage_mod(&low) {
        return ModScoreDetail {
            mod_index,
            filter_index,
            weight: 22.0,
            score_5: 1.1,
            auto_selected: false,
            reason: Some("Covered by aggregate DPS filter".to_string()),
            is_redundant_with_aggregate: true,
            is_dead_mod: false,
            discrete_exact_min: false,
        };
    }
    if suppress_local_armour_def && is_local_armour_defense_mod(&low) {
        return ModScoreDetail {
            mod_index,
            filter_index,
            weight: 20.0,
            score_5: 1.0,
            auto_selected: false,
            reason: Some("Covered by aggregate Defense filter".to_string()),
            is_redundant_with_aggregate: true,
            is_dead_mod: false,
            discrete_exact_min: false,
        };
    }

    // 2. Dead / low-impact mod penalties
    if !tablet_usage && is_dead_or_low_impact_mod(&low, val, slot) {
        return ModScoreDetail {
            mod_index,
            filter_index,
            weight: 5.0,
            score_5: 0.3,
            auto_selected: false,
            reason: Some("Low-impact modifier".to_string()),
            is_redundant_with_aggregate: false,
            is_dead_mod: true,
            discrete_exact_min: false,
        };
    }

    // 3. Base slot-aware importance + plain Ctrl+C numeric roll thresholds
    let (mut weight, mut reason, base_discrete) = classify_mod_for_slot(&low, val, slot);
    let discrete_exact_min = base_discrete || tablet_usage;

    // 4. Ctrl+Alt+C Tier & Roll Percentile bonuses when present
    if let Some(tier) = m.tier {
        match tier {
            1 => {
                weight += 16.0;
                if let Some(ref r) = reason {
                    if !r.starts_with("T1 ") {
                        reason = Some(format!("T1 {r}"));
                    }
                }
            }
            2 => weight += 9.0,
            3 => weight += 3.0,
            4 | 5 => {}
            _ => weight -= 10.0,
        }
    }
    if let Some(pct) = compute_roll_percentile(m) {
        if pct >= 0.85 {
            weight += 6.0;
        } else if pct <= 0.20 {
            weight -= 4.0;
        }
    }

    // 5. Fractured / Desecrated / Rune group adjustments
    match m.group.as_str() {
        "fractured" if weight >= 45.0 => {
            weight += 12.0;
            if let Some(ref r) = reason {
                reason = Some(format!("Fractured {r}"));
            }
        }
        "desecrated" if weight >= 45.0 => {
            weight += 6.0;
        }
        "rune" | "enchant" | "skill" => {
            // Informational score only — replaceable runes & anoints should not hard-filter trade comps
            weight = weight.min(40.0);
        }
        _ => {}
    }

    let clamped = weight.clamp(0.0, 100.0);
    ModScoreDetail {
        mod_index,
        filter_index,
        weight: clamped,
        score_5: weight_to_score_5(clamped),
        auto_selected: false,
        reason,
        is_redundant_with_aggregate: false,
        is_dead_mod: false,
        discrete_exact_min,
    }
}

fn compute_roll_percentile(m: &ParsedItemMod) -> Option<f64> {
    if m.roll_ranges.is_empty() || m.values.is_empty() {
        return None;
    }
    let mut sum = 0.0;
    let mut count = 0usize;
    for (v, r) in m.values.iter().zip(m.roll_ranges.iter()) {
        let span = r.max - r.min;
        if span.abs() > 1e-6 {
            sum += ((v - r.min) / span).clamp(0.0, 1.0);
            count += 1;
        }
    }
    if count > 0 {
        Some(sum / count as f64)
    } else {
        None
    }
}

fn is_local_weapon_damage_mod(low: &str) -> bool {
    if low.contains("to attacks") || low.contains("for spells") || low.contains("as extra") {
        return false;
    }
    // Note: `#% increased Elemental Damage with Attacks` is GLOBAL (verified via live PoE 2 1.0
    // `extended.edps`), NEVER local weapon DPS!
    (low.starts_with("adds ") && low.contains(" damage"))
        || (low.contains("increased physical damage") && !low.contains("global"))
}

fn is_local_armour_defense_mod(low: &str) -> bool {
    if low.contains("global ") || low.contains("from equipped") {
        return false;
    }
    (low.contains("to armour") && !low.contains("break") && !low.contains("applies"))
        || low.contains("increased armour")
        || low.contains("to evasion rating")
        || low.contains("increased evasion")
        || (low.contains("to maximum energy shield") && !low.contains("per "))
        || low.contains("increased energy shield")
        || low.contains("increased maximum energy shield")
        || low.contains("to runic ward")
        || low.contains("increased runic ward")
}

fn is_dead_or_low_impact_mod(low: &str, val: f64, slot: Poe2ItemSlot) -> bool {
    low.contains("light radius")
        || low.contains("reduced attribute requirements")
        || (low.contains("thorns damage") && val < 80.0)
        || (low.contains("stun threshold") && !low.contains("additional stun threshold equal"))
        || low.contains("stun recovery")
        || (low.contains("life per enemy killed") && val < 8.0)
        || (low.contains("mana per enemy killed") && val < 8.0)
        || ((low.contains("regenerate") && low.contains("life per second")
            || low.contains("life regeneration per second"))
            && !low.contains('%')
            && val < 12.0)
        || (low.contains("to accuracy rating")
            && val < 250.0
            && !matches!(slot, Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::Quiver))
}

/// Core PoE 2 slot-aware modifier weighting with realistic plain-`Ctrl+C` numeric roll thresholds.
/// Returns `(weight_0_to_100, concise_reason, discrete_exact_min)`.
fn classify_mod_for_slot(low: &str, val: f64, slot: Poe2ItemSlot) -> (f64, Option<String>, bool) {
    // -----------------------------------------------------------------------
    // Universal S-Tier PoE 2 Modifiers
    // -----------------------------------------------------------------------
    // 1. + to Level of all ... Skills (top priority on Caster Weapons, Amulets, Gloves, Helm, Focus, Attack Weapons)
    if low.contains("to level of all") && low.contains("skill") {
        let lvl = val.round() as i32;
        let base_w = match slot {
            Poe2ItemSlot::CasterWeapon | Poe2ItemSlot::Amulet | Poe2ItemSlot::Focus => {
                if lvl >= 4 {
                    95.0
                } else if lvl >= 3 {
                    90.0
                } else if lvl >= 2 {
                    82.0
                } else {
                    68.0
                }
            }
            Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::Gloves | Poe2ItemSlot::Helmet | Poe2ItemSlot::Quiver => {
                if lvl >= 3 {
                    88.0
                } else if lvl >= 2 {
                    80.0
                } else {
                    64.0
                }
            }
            _ => 72.0,
        };
        return (base_w, Some(format!("+{lvl} Skill Levels")), true);
    }

    // 2. Movement Speed on Boots (absolute #1 priority — discrete 5% tiers, keep exact!)
    if slot == Poe2ItemSlot::Boots && low.contains("increased movement speed") && !low.contains("while sprinting") {
        let w = if val >= 35.0 {
            96.0
        } else if val >= 30.0 {
            91.0
        } else if val >= 25.0 {
            82.0
        } else if val >= 20.0 {
            70.0
        } else {
            42.0
        };
        return (w, Some(format!("{:.0}% Movement Speed", val)), true);
    }

    // 3. Charm Slots on Belts
    if slot == Poe2ItemSlot::Belt && low.contains("charm slot") {
        let slots = val.round() as i32;
        let w = if slots >= 3 {
            92.0
        } else if slots >= 2 {
            78.0
        } else {
            45.0
        };
        return (w, Some(format!("{slots} Charm Slots")), true);
    }

    // 4. Spirit (Amulets, Body Armour, Sceptres, Helmets)
    if low.contains("to spirit") && !low.contains("less spirit") {
        let w = match slot {
            Poe2ItemSlot::Amulet | Poe2ItemSlot::BodyArmour | Poe2ItemSlot::CasterWeapon => {
                if val >= 45.0 {
                    90.0
                } else if val >= 35.0 {
                    80.0
                } else if val >= 25.0 {
                    68.0
                } else {
                    52.0
                }
            }
            _ => 62.0,
        };
        return (w, Some(format!("+{:.0} Spirit", val)), false);
    }

    // 5. Additional Arrows / Projectiles
    if (low.contains("additional arrow") || low.contains("additional projectile"))
        && matches!(slot, Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::Quiver)
    {
        return (86.0, Some(format!("+{:.0} Projectiles", val.max(1.0))), true);
    }

    // 6. Gain % of Damage as Extra [Element/Chaos/Physical]
    if low.contains("of damage as extra") {
        let w = match slot {
            Poe2ItemSlot::CasterWeapon | Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::Focus | Poe2ItemSlot::Jewel => {
                if val >= 25.0 {
                    84.0
                } else if val >= 15.0 {
                    74.0
                } else if val >= 10.0 {
                    66.0
                } else {
                    52.0
                }
            }
            _ => 60.0,
        };
        return (w, Some(format!("{:.0}% Extra Damage", val)), false);
    }

    // 7. Item Rarity (IIR) — huge in PoE 2 on Rings, Amulets, Helmets, Boots, Gloves.
    // Exclude conditional, map/area, monster, and suppressor rarity lines.
    if low.contains("increased rarity of items found")
        && !low.contains("in this area")
        && !low.contains("map boss")
        && !low.contains("low life")
        && !low.contains("per socket")
        && !low.contains("critical")
        && !low.contains("monster")
        && !low.contains("other modifier")
        && !low.contains("prevent")
        && !low.contains("cannot be increased")
    {
        let w = match slot {
            Poe2ItemSlot::Ring | Poe2ItemSlot::Amulet | Poe2ItemSlot::Helmet | Poe2ItemSlot::Boots | Poe2ItemSlot::Gloves => {
                if val >= 25.0 {
                    82.0
                } else if val >= 18.0 {
                    72.0
                } else if val >= 14.0 {
                    62.0
                } else {
                    44.0
                }
            }
            _ => 48.0,
        };
        return (w, Some(format!("{:.0}% Item Rarity", val)), false);
    }

    // 8. Critical Hit Chance & Critical Damage Bonus
    if low.contains("to critical hit chance") {
        let w = if val >= 4.0 {
            86.0
        } else if val >= 2.5 {
            76.0
        } else {
            60.0
        };
        return (w, Some(format!("+{:.2}% Base Crit", val)), false);
    }
    if low.contains("critical damage bonus") {
        let w = match slot {
            Poe2ItemSlot::Jewel => {
                if val >= 25.0 {
                    84.0
                } else if val >= 12.0 {
                    74.0
                } else {
                    58.0
                }
            }
            Poe2ItemSlot::Amulet | Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::CasterWeapon | Poe2ItemSlot::Gloves | Poe2ItemSlot::Quiver => {
                if val >= 30.0 {
                    80.0
                } else if val >= 20.0 {
                    70.0
                } else {
                    56.0
                }
            }
            _ => 54.0,
        };
        return (w, Some(format!("{:.0}% Crit Bonus", val)), false);
    }
    if low.contains("increased critical hit chance") {
        let w = if val >= 55.0 {
            74.0
        } else if val >= 25.0 {
            64.0
        } else if slot == Poe2ItemSlot::Jewel && val >= 12.0 {
            66.0
        } else {
            46.0
        };
        return (w, Some(format!("{:.0}% Crit Chance", val)), false);
    }

    // 9. Attack Speed & Cast Speed
    if low.contains("increased attack speed") {
        let w = match slot {
            Poe2ItemSlot::AttackWeapon => {
                if val >= 22.0 {
                    84.0
                } else if val >= 15.0 {
                    72.0
                } else {
                    56.0
                }
            }
            Poe2ItemSlot::Gloves | Poe2ItemSlot::Ring | Poe2ItemSlot::Quiver => {
                if val >= 11.0 {
                    78.0
                } else if val >= 7.0 {
                    66.0
                } else {
                    48.0
                }
            }
            Poe2ItemSlot::Jewel => {
                if val >= 4.0 {
                    76.0
                } else if val >= 2.0 {
                    66.0
                } else {
                    52.0
                }
            }
            _ => 56.0,
        };
        return (w, Some(format!("{:.0}% Attack Speed", val)), false);
    }
    if low.contains("increased cast speed") {
        let w = match slot {
            Poe2ItemSlot::CasterWeapon | Poe2ItemSlot::Focus => {
                if val >= 24.0 {
                    82.0
                } else if val >= 16.0 {
                    72.0
                } else {
                    56.0
                }
            }
            Poe2ItemSlot::Ring | Poe2ItemSlot::Amulet => {
                if val >= 12.0 {
                    76.0
                } else if val >= 8.0 {
                    64.0
                } else {
                    48.0
                }
            }
            Poe2ItemSlot::Jewel => {
                if val >= 4.0 {
                    74.0
                } else {
                    58.0
                }
            }
            _ => 54.0,
        };
        return (w, Some(format!("{:.0}% Cast Speed", val)), false);
    }

    // 10. Spell / Elemental / Chaos Damage (including PoE 2 1.0 `more Spell Damage` crafted/essence mods)
    if matches!(slot, Poe2ItemSlot::CasterWeapon | Poe2ItemSlot::Focus)
        && (low.contains("more spell")
            || low.contains("increased spell damage")
            || low.contains("increased fire damage")
            || low.contains("increased cold damage")
            || low.contains("increased lightning damage")
            || low.contains("increased chaos damage")
            || low.contains("increased elemental damage"))
    {
        let w = if low.contains("more spell") {
            if val >= 50.0 {
                86.0
            } else if val >= 30.0 {
                76.0
            } else {
                66.0
            }
        } else if val >= 80.0 {
            80.0
        } else if val >= 55.0 {
            70.0
        } else if val >= 35.0 {
            58.0
        } else {
            42.0
        };
        return (w, Some(format!("{:.0}% Spell/Ele Damage", val)), false);
    }

    // 10B. Global Elemental Damage with Attacks on Attack Weapons / Rings / Belts / Gloves / Quivers
    if low.contains("increased elemental damage with attacks") {
        let w = if val >= 65.0 {
            76.0
        } else if val >= 40.0 {
            66.0
        } else {
            48.0
        };
        return (w, Some(format!("{:.0}% Ele Damage with Attacks", val)), false);
    }

    // 11. High Flat Added Damage on Rings / Gloves / Quivers
    if low.starts_with("adds ")
        && low.contains(" damage")
        && matches!(slot, Poe2ItemSlot::Ring | Poe2ItemSlot::Gloves | Poe2ItemSlot::Quiver | Poe2ItemSlot::Amulet)
    {
        let w = if val >= 28.0 {
            80.0
        } else if val >= 18.0 {
            70.0
        } else if val >= 10.0 {
            58.0
        } else {
            38.0
        };
        return (w, Some(format!("Flat Added Damage ({:.0} avg)", val)), false);
    }

    // 12. Maximum Life & % Maximum Energy Shield
    if low.contains("to maximum life") && !low.contains("per ") {
        let (high_t, med_t) = match slot {
            Poe2ItemSlot::BodyArmour => (130.0, 90.0),
            Poe2ItemSlot::Belt => (120.0, 75.0),
            Poe2ItemSlot::Helmet | Poe2ItemSlot::Boots | Poe2ItemSlot::Gloves | Poe2ItemSlot::Shield => (95.0, 65.0),
            _ => (75.0, 50.0),
        };
        let w = if val >= high_t {
            80.0
        } else if val >= med_t {
            68.0
        } else if val >= med_t * 0.65 {
            52.0
        } else {
            32.0
        };
        return (w, Some(format!("+{:.0} Max Life", val)), false);
    }
    if low.contains("increased maximum energy shield") {
        let w = match slot {
            Poe2ItemSlot::Amulet => {
                if val >= 45.0 {
                    82.0
                } else if val >= 30.0 {
                    70.0
                } else {
                    54.0
                }
            }
            Poe2ItemSlot::Jewel => {
                if val >= 14.0 {
                    78.0
                } else if val >= 9.0 {
                    66.0
                } else {
                    50.0
                }
            }
            _ => 64.0,
        };
        return (w, Some(format!("{:.0}% Max ES", val)), false);
    }

    // 13. Maximum Mana (strong on Rings, Amulets, Caster Weapons, Focus)
    if low.contains("to maximum mana") && !low.contains("per ") {
        let w = match slot {
            Poe2ItemSlot::CasterWeapon | Poe2ItemSlot::Focus | Poe2ItemSlot::Ring | Poe2ItemSlot::Amulet => {
                if val >= 120.0 {
                    74.0
                } else if val >= 85.0 {
                    62.0
                } else if val >= 55.0 {
                    48.0
                } else {
                    30.0
                }
            }
            _ => {
                if val >= 110.0 {
                    56.0
                } else {
                    30.0
                }
            }
        };
        return (w, Some(format!("+{:.0} Max Mana", val)), false);
    }

    // 14. Chaos Resistance, All Elemental Resistances, and High Single Elemental Resistances
    if low.contains("to chaos resistance") {
        let w = if val >= 23.0 {
            80.0
        } else if val >= 17.0 {
            72.0
        } else if val >= 12.0 {
            65.0
        } else {
            38.0
        };
        return (w, Some(format!("+{:.0}% Chaos Res", val)), false);
    }
    if low.contains("to all elemental resistances") {
        let w = if val >= 14.0 {
            80.0
        } else if val >= 10.0 {
            70.0
        } else if val >= 7.0 {
            56.0
        } else {
            38.0
        };
        return (w, Some(format!("+{:.0}% All Ele Res", val)), false);
    }
    if low.contains("to fire resistance")
        || low.contains("to cold resistance")
        || low.contains("to lightning resistance")
    {
        let w = if val >= 38.0 {
            74.0
        } else if val >= 30.0 {
            64.0
        } else if val >= 22.0 {
            50.0
        } else {
            30.0
        };
        let ele = if low.contains("fire") {
            "Fire"
        } else if low.contains("cold") {
            "Cold"
        } else {
            "Lightning"
        };
        return (w, Some(format!("+{:.0}% {ele} Res", val)), false);
    }

    // 15. All Attributes & High Single Attributes
    if low.contains("to all attributes") {
        let w = if val >= 20.0 {
            76.0
        } else if val >= 12.0 {
            64.0
        } else {
            46.0
        };
        return (w, Some(format!("+{:.0} All Attributes", val)), false);
    }
    if low.contains("to strength") || low.contains("to dexterity") || low.contains("to intelligence") {
        let w = if val >= 28.0 {
            66.0
        } else if val >= 20.0 {
            54.0
        } else {
            34.0
        };
        return (w, Some(format!("+{:.0} Attribute", val)), false);
    }

    // 16. Special Jewel / Time-Lost / Precursor Tablet PoE 2 Endgame Modifiers
    if slot == Poe2ItemSlot::Jewel {
        if low.contains("notable passive skills in radius") || low.contains("upgrades radius") {
            return (82.0, Some("Time-Lost Radius Notable".to_string()), false);
        }
        if low.contains("small passive skills in radius also grant") {
            let w = if low.contains("damage")
                || low.contains("critical")
                || low.contains("speed")
                || low.contains("energy shield")
                || low.contains("evasion")
                || low.contains("armour")
                || low.contains("resistance")
                || low.contains("attribute")
            {
                72.0
            } else {
                64.0
            };
            return (w, Some("Time-Lost Small Passive".to_string()), false);
        }
        if low.contains("increased ")
            && (low.contains("damage")
                || low.contains("magnitude of")
                || low.contains("chance to inflict")
                || low.contains("energy shield")
                || low.contains("evasion")
                || low.contains("armour")
                || low.contains("block")
                || low.contains("effect of")
                || low.contains("area of effect")
                || low.contains("minion"))
        {
            let w = if val >= 12.0 {
                72.0
            } else if val >= 8.0 {
                66.0
            } else {
                58.0
            };
            return (w, Some("Jewel Damage / Synergy".to_string()), false);
        }
    }

    if slot == Poe2ItemSlot::Tablet
        && (low.contains("duplicate")
            || low.contains("additional")
            || low.contains("quantity")
            || low.contains("rarity of items")
            || low.contains("pack size")
            || low.contains("rare monsters")
            || low.contains("splinter")
            || low.contains("boss")
            || low.contains("waystone"))
    {
        return (72.0, Some("High-Value Tablet Mod".to_string()), false);
    }

    // 17. Skill Quality / Explicit Modifier Magnitudes / Augment Effect / Weapon Accuracy / Life on Kill
    if low.contains("to quality of all skills") {
        return (80.0, Some(format!("+{:.0}% Skill Quality", val)), false);
    }
    if low.contains("explicit speed modifier magnitudes") {
        return (88.0, Some(format!("{:.0}% Speed Modifier Magnitudes", val)), false);
    }
    if low.contains("explicit ") && low.contains("modifier magnitudes") {
        return (76.0, Some("Explicit Modifier Magnitudes".to_string()), false);
    }
    if low.contains("not remove charges") {
        return (72.0, Some("High-Demand Utility Mod".to_string()), false);
    }
    if low.contains("effect of socketed augment") {
        return (30.0, Some(format!("{:.0}% Socketed Augment Effect", val)), false);
    }
    if low.contains("to accuracy rating") && matches!(slot, Poe2ItemSlot::AttackWeapon | Poe2ItemSlot::Quiver) {
        let w = if val >= 450.0 { 76.0 } else if val >= 250.0 { 56.0 } else { 28.0 };
        return (w, Some(format!("+{:.0} Accuracy", val)), false);
    }
    if low.contains("life per enemy killed") {
        let w = if val >= 40.0 { 44.0 } else { 32.0 };
        return (w, Some(format!("+{:.0} Life on Kill", val)), false);
    }
    if low.contains("mana per enemy killed") {
        return (30.0, Some(format!("+{:.0} Mana on Kill", val)), false);
    }

    // Default neutral modifier
    (36.0, None, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::parse_full_poe2_item;
    use crate::trade::build_suggested_filters;

    fn attach_fake_stat_ids(item: &mut ParsedPoe2Item) {
        for (i, m) in item.mods.iter_mut().enumerate() {
            m.stat_id = Some(format!("{}.stat_test_{i}", m.group));
        }
    }

    #[test]
    fn boots_with_35_ms_t1_life_and_chaos_res_score_high_potential() {
        let raw = "\
Item Class: Boots
Rarity: Rare
Storm Stride
Sekhema Sandals
--------
Energy Shield: 92
--------
Item Level: 82
--------
{ Prefix Modifier \"Cheetah's\" (Tier: 1) — Speed }
35(35-35)% increased Movement Speed
{ Prefix Modifier \"Athlete's\" (Tier: 1) — Life }
+98(90-99) to maximum Life
{ Suffix Modifier \"of Bameth\" (Tier: 1) — Chaos, Resistance }
+25(23-27)% to Chaos Resistance
{ Suffix Modifier \"of the Kiln\" (Tier: 2) — Elemental, Fire, Resistance }
+36(35-40)% to Fire Resistance
{ Suffix Modifier \"of the Lynx\" (Tier: 8) — Vision }
15% increased Light Radius";

        let mut item = parse_full_poe2_item(raw, None).unwrap();
        attach_fake_stat_ids(&mut item);
        let sig = score_and_select_item(&item, None);

        assert_eq!(sig.tier, "High Potential");
        assert!(sig.score >= 72, "score was {}", sig.score);
        assert!(sig.selected_mod_indices.contains(&0), "must select 35% MS");
        assert!(sig.selected_mod_indices.contains(&1), "must select T1 Life");
        assert!(sig.selected_mod_indices.contains(&2), "must select Chaos Res");
        assert!(!sig.selected_mod_indices.contains(&4), "must NEVER select Light Radius");
        assert!(sig.mod_scores[4].is_dead_mod);
        assert!(sig.selected_mod_indices.len() <= 4);
    }

    #[test]
    fn high_pdps_spear_selects_aggregate_pdps_without_redundant_local_phys_mods() {
        let raw = "\
Rarity: Rare
Grim Edge
Akoyan Spear
--------
Quality: +24% (augmented)
Physical Damage: 311-592 (augmented)
Critical Hit Chance: 11.98% (augmented)
Attacks per Second: 1.60
--------
Sockets: S S
--------
Item Level: 82
--------
40% increased Physical Damage (rune)
--------
+4.98% to Critical Hit Chance (fractured)
179% increased Physical Damage
Adds 24 to 48 Physical Damage
79% increased Physical Damage (desecrated)
+194 to Accuracy Rating (desecrated)
+2 to Level of all Attack Skills (crafted)";

        let mut item = parse_full_poe2_item(raw, None).unwrap();
        attach_fake_stat_ids(&mut item);
        let sig = score_and_select_item(&item, None);
        let mut filters = build_suggested_filters(&item);
        apply_could_value_to_filters(&item, &sig, &mut filters, 0.10);

        assert_eq!(sig.tier, "High Potential");
        assert!(
            sig.selected_properties.iter().any(|p| p.key == "pdps"),
            "must select aggregate pDPS"
        );
        assert!(filters.min_pdps.is_some());

        // Local flat/increased physical damage mods MUST be marked redundant & NOT selected!
        for (idx, m) in item.mods.iter().enumerate() {
            let low = m.text.to_ascii_lowercase();
            if low.contains("179% increased physical")
                || low.contains("adds 24 to 48 physical")
                || low.contains("79% increased physical")
            {
                assert!(
                    sig.mod_scores[idx].is_redundant_with_aggregate,
                    "local phys mod '{}' must be marked redundant",
                    m.text
                );
                assert!(!sig.selected_mod_indices.contains(&idx));
            }
        }
        // High-value non-DPS suffixes (+Crit & +2 Attack Skills) MUST be selected, with exact min=2 on skills!
        let skill_idx = item
            .mods
            .iter()
            .position(|m| m.text.contains("+2 to Level of all Attack Skills"))
            .unwrap();
        assert!(sig.selected_mod_indices.contains(&skill_idx));
        let skill_f_idx = sig.mod_scores[skill_idx].filter_index.unwrap();
        assert_eq!(filters.mods[skill_f_idx].min, Some(2.0), "discrete +Skills must keep exact min");
    }

    #[test]
    fn caster_wand_prioritizes_skill_levels_extra_damage_and_cast_speed() {
        let raw = "\
Item Class: Wands
Rarity: Rare
Brimstone Spire
Siphoning Wand
--------
Item Level: 81
--------
+4 to Level of all Lightning Spell Skills
Gain 28% of Damage as Extra Lightning Damage
26% increased Cast Speed
92% increased Spell Damage
+110 to maximum Mana";

        let mut item = parse_full_poe2_item(raw, None).unwrap();
        attach_fake_stat_ids(&mut item);
        let sig = score_and_select_item(&item, None);
        let mut filters = build_suggested_filters(&item);
        apply_could_value_to_filters(&item, &sig, &mut filters, 0.10);

        assert_eq!(sig.tier, "High Potential");
        assert!(sig.selected_mod_indices.contains(&0));
        assert!(sig.selected_mod_indices.contains(&1));
        assert!(sig.selected_mod_indices.contains(&2));
        assert!(sig.selected_mod_indices.len() <= 4);
        assert_eq!(filters.mods[0].min, Some(4.0), "+4 Skills must not be relaxed to 3");
    }

    #[test]
    fn spirit_and_skill_amulet_and_charm_belt_and_iir_ring_and_jewel_score_accurately() {
        // 1. Amulet (Blight Choker plain Ctrl+C)
        let ammy_raw = "\
Rarity: Rare
Blight Choker
Gold Amulet
--------
Item Level: 79
--------
20% increased Rarity of Items found (implicit)
--------
+50 to Spirit (fractured)
63% increased maximum Energy Shield
+3 to Level of all Projectile Skills
39% increased Critical Damage Bonus";
        let mut ammy = parse_full_poe2_item(ammy_raw, None).unwrap();
        attach_fake_stat_ids(&mut ammy);
        let ammy_sig = score_and_select_item(&ammy, None);
        assert_eq!(ammy_sig.tier, "High Potential");
        assert!(ammy_sig.selected_mod_indices.contains(&1)); // +50 Spirit
        assert!(ammy_sig.selected_mod_indices.contains(&3)); // +3 Skills

        // 2. Charm-slot Belt
        let belt_raw = "\
Item Class: Belts
Rarity: Rare
Viper Strap
Fine Belt
--------
Item Level: 80
--------
Has 3 Charm Slots (implicit)
--------
+142 to maximum Life
+24% to Chaos Resistance
+39% to Cold Resistance
+32 to Strength";
        let mut belt = parse_full_poe2_item(belt_raw, None).unwrap();
        attach_fake_stat_ids(&mut belt);
        let belt_sig = score_and_select_item(&belt, None);
        assert_eq!(belt_sig.tier, "High Potential");
        assert!(belt_sig.selected_mod_indices.contains(&0), "must prioritize 3 Charm Slots");
        assert!(belt_sig.selected_mod_indices.contains(&1), "must prioritize Max Life");

        // 3. High-IIR Attack Ring (Agony Whorl plain Ctrl+C)
        let ring_raw = "\
Rarity: Rare
Agony Whorl
Gold Ring
--------
Item Level: 79
--------
15% increased Rarity of Items found (implicit)
--------
Adds 12 to 27 Physical Damage to Attacks
Adds 2 to 84 Lightning damage to Attacks
+16% to all Elemental Resistances
+40% to Lightning Resistance
26% increased Rarity of Items found (desecrated)";
        let mut ring = parse_full_poe2_item(ring_raw, None).unwrap();
        attach_fake_stat_ids(&mut ring);
        let ring_sig = score_and_select_item(&ring, None);
        assert_eq!(ring_sig.tier, "High Potential");
        let active_combined = ring_sig.combined_mods.iter().filter(|c| c.enabled).count();
        assert!(
            active_combined >= 1,
            "Agony Whorl should synthesize & prefer Combined Flat Attack / Ele Res"
        );
        assert!(ring_sig.selected_mod_indices.len() + active_combined >= 2);

        // 4. Jewel (Carrion Delirium)
        let jewel_raw = "\
Rarity: Rare
Carrion Delirium
Emerald
--------
Item Level: 80
--------
33% increased Critical Damage Bonus for Attack Damage
8% increased Attack Damage
34% increased Critical Damage Bonus with Spears
5% increased Attack Speed with Spears (desecrated)";
        let mut jewel = parse_full_poe2_item(jewel_raw, None).unwrap();
        attach_fake_stat_ids(&mut jewel);
        let jewel_sig = score_and_select_item(&jewel, None);
        assert!(jewel_sig.selected_mod_indices.len() >= 2 && jewel_sig.selected_mod_indices.len() <= 3);
    }

    #[test]
    fn waystone_never_checks_negative_danger_mods_and_vendor_trash_scores_low() {
        let ws_raw = "\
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
Monster Damage Penetrates 15% Elemental Resistances
Area has patches of Ignited Ground";
        let mut ws = parse_full_poe2_item(ws_raw, None).unwrap();
        attach_fake_stat_ids(&mut ws);
        let ws_sig = score_and_select_item(&ws, None);
        assert!(ws_sig.selected_mod_indices.is_empty(), "Waystone must never auto-select negative explicit mods");
        assert!(ws_sig.selected_properties.iter().any(|p| p.key == "waystone_tier"));
        assert!(ws_sig.selected_properties.iter().any(|p| p.key == "waystone_iir"));

        // Vendor-trash low-tier Rare
        let trash_raw = "\
Item Class: Gloves
Rarity: Rare
Bramble Fist
Iron Gauntlets
--------
Armour: 44
--------
Item Level: 64
--------
{ Suffix Modifier \"of the Glow\" (Tier: 7) }
10% increased Light Radius
{ Prefix Modifier \"of the Newt\" (Tier: 8) }
Regenerate 3.2 Life per second
{ Suffix Modifier \"of Spikes\" (Tier: 7) }
4 to 8 Physical Thorns damage
{ Suffix Modifier \"of Precision\" (Tier: 7) }
+45 to Accuracy Rating";
        let mut trash = parse_full_poe2_item(trash_raw, None).unwrap();
        attach_fake_stat_ids(&mut trash);
        let trash_sig = score_and_select_item(&trash, None);
        assert_eq!(trash_sig.tier, "Likely Low Value");
        assert!(trash_sig.selected_mod_indices.is_empty());
        assert!(trash_sig.score < 28);
    }

    #[test]
    fn chase_unique_uses_cached_valuation_and_corruption_flags_cleanly() {
        let hh_raw = "\
Rarity: Unique
Headhunter
Heavy Belt
--------
Item Level: 80
--------
+55 to maximum Life
+36 to Strength
When you kill a Rare monster, you gain its Modifiers for 60 seconds
--------
Twice Corrupted";
        let mut hh = parse_full_poe2_item(hh_raw, None).unwrap();
        attach_fake_stat_ids(&mut hh);

        let qv = QuickValuation {
            source: "market".to_string(),
            unit_exalt: 4500.0,
            unit_divine: 45.0,
            unit_chaos: None,
            unit_annul: None,
            exalt_per_divine: Some(100.0),
            stack_size: 1,
            stack_exalt: 4500.0,
            stack_divine: 45.0,
            sparkline_7d: Vec::new(),
            change_7d_percent: 0.0,
            volume_24h: None,
            fetched_at: None,
            category: "Uniques".to_string(),
            icon_url: String::new(),
            is_exchange_fast_path: false,
        };
        let sig = score_and_select_item(&hh, Some(&qv));
        assert_eq!(sig.tier, "High Potential");
        assert!(sig.score >= 90);
    }

    #[test]
    fn v2_zero_junk_auto_select_and_samples_txt_audit() {
        // 1. Mediocre rare with filler rolls (+22% Fire Res, +45 Mana, +16 Str) must select 0 mods!
        let mediocre_raw = "\
Item Class: Rings
Rarity: Rare
Dull Band
Iron Ring
--------
Item Level: 74
--------
+22% to Fire Resistance
+45 to maximum Mana
+16 to Strength";
        let mut mediocre = parse_full_poe2_item(mediocre_raw, None).unwrap();
        attach_fake_stat_ids(&mut mediocre);
        let med_sig = score_and_select_item(&mediocre, None);
        assert!(
            med_sig.selected_mod_indices.is_empty(),
            "Zero junk auto-select: mediocre filler mods must NOT be auto-selected, got {:?}",
            med_sig.selected_mod_indices
        );
        assert!(med_sig.combined_mods.iter().all(|c| !c.enabled));

        // 2. Single valuable mod item (+35% MS Boots with junk fillers) selects ONLY that 1 mod!
        let single_good_boots = "\
Item Class: Boots
Rarity: Rare
Swift Treads
Sandsworn Sandals
--------
Energy Shield: 62
--------
Item Level: 82
--------
35% increased Movement Speed
+14% to Cold Resistance
+32 to maximum Mana
Regenerate 4.5 Life per second";
        let mut boots = parse_full_poe2_item(single_good_boots, None).unwrap();
        attach_fake_stat_ids(&mut boots);
        let boots_sig = score_and_select_item(&boots, None);
        assert_eq!(boots_sig.selected_mod_indices, vec![0]);

        // 3. Dual Ele-Attack Breach Ring prefers Combined Added Elemental Damage to Attacks & excludes member rows!
        let breach_ring_raw = "\
Item Class: Rings
Rarity: Rare
Storm Knot
Breach Ring
--------
Item Level: 82
--------
Adds 26 to 43 Fire Damage to Attacks
Adds 20 to 36 Cold Damage to Attacks
+28% to Chaos Resistance
+19 to Strength";
        let mut breach = parse_full_poe2_item(breach_ring_raw, None).unwrap();
        attach_fake_stat_ids(&mut breach);
        let breach_sig = score_and_select_item(&breach, None);
        let ele_combined = breach_sig
            .combined_mods
            .iter()
            .find(|c| c.id == "combined_ele_attack_dmg")
            .expect("must synthesize Combined Added Elemental Damage to Attacks");
        assert!(ele_combined.enabled, "Combined dual ele-attack must be auto-selected");
        assert!(!breach_sig.selected_mod_indices.contains(&0), "member 0 must be mutually excluded");
        assert!(!breach_sig.selected_mod_indices.contains(&1), "member 1 must be mutually excluded");
        assert!(breach_sig.selected_mod_indices.contains(&2), "high Chaos Res must be auto-selected");
        assert!(!breach_sig.selected_mod_indices.contains(&3), "+19 Str filler must NOT be selected");

        // 4. All 21 items in references/sample_items/Samples.txt parse, annotate mod levels, deduplicate sockets, and never auto-select rune mods!
        let samples_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("references")
            .join("sample_items")
            .join("Samples.txt");
        let raw_all = std::fs::read_to_string(&samples_path).expect("read Samples.txt");
        let chunks: Vec<String> = raw_all
            .split("Rarity:")
            .skip(1)
            .map(|s| format!("Rarity:{}", s.trim_end()))
            .filter(|s| s.len() > 20)
            .collect();
        assert_eq!(chunks.len(), 21, "expected all 21 real PoE 2 sample items in Samples.txt");
        for full in chunks {
            let mut item = parse_full_poe2_item(&full, None).expect("parse sample item");
            crate::trade::mod_levels::annotate_item_mod_levels(&mut item);
            attach_fake_stat_ids(&mut item);
            let sig = score_and_select_item(&item, None);
            for &sel_idx in &sig.selected_mod_indices {
                assert_ne!(
                    item.mods[sel_idx].group, "rune",
                    "Socketed rune mod must NEVER be auto-selected on {}",
                    item.name
                );
            }
            if let Some(total) = item.sockets {
                assert!(item.socketed_rune_count <= total);
                assert_eq!(
                    item.open_augment_sockets,
                    Some(total.saturating_sub(item.socketed_rune_count))
                );
            }
        }
    }

    #[test]
    fn total_ele_res_scoring_auto_selects_single_res_keeps_chaos_visible_and_preserves_fractured() {
        // 1. Single-res Boots (+38% Fire Res + 30% MS) -> auto-selects `combined_ele_res` (NOT raw Fire Res)
        let boots_raw = "\
Item Class: Boots
Rarity: Rare
Flame Stride
Fortress Sabatons
--------
Armour: 240
--------
Item Level: 82
--------
30% increased Movement Speed
+38% to Fire Resistance
+65 to maximum Life";
        let mut boots = parse_full_poe2_item(boots_raw, None).unwrap();
        attach_fake_stat_ids(&mut boots);
        let boots_sig = score_and_select_item(&boots, None);
        let ele_cf = boots_sig
            .combined_mods
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("combined_ele_res must exist for single Fire Res");
        assert!(ele_cf.enabled, "T1 +38% Fire Res must auto-select Total Elemental Resistance");
        assert_eq!(
            ele_cf.pseudo_stat_id.as_deref(),
            Some("pseudo.pseudo_total_elemental_resistance")
        );
        assert!(
            !boots_sig.selected_mod_indices.contains(&1),
            "Individual Fire Resistance must not auto-select alongside Total Elemental Resistance"
        );
        assert!(boots_sig.selected_mod_indices.contains(&0), "30% MS stays selected");

        // 2. Multi-res + Chaos Res + Ruby Ring Implicit+Explicit Fire Res:
        //    `combined_ele_res` wins over single-element Fire merge AND Chaos Res stays selected visibly!
        let ruby_raw = "\
Item Class: Rings
Rarity: Rare
Blight Coil
Ruby Ring
--------
Item Level: 82
--------
+25% to Fire Resistance (implicit)
--------
+35% to Fire Resistance
+25% to Chaos Resistance";
        let mut ruby = parse_full_poe2_item(ruby_raw, None).unwrap();
        ruby.mods[0].stat_id = Some("implicit.stat_3372524247".to_string());
        ruby.mods[0].explicit_stat_id = Some("explicit.stat_3372524247".to_string());
        ruby.mods[1].stat_id = Some("explicit.stat_3372524247".to_string());
        ruby.mods[2].stat_id = Some("explicit.stat_2923486259".to_string());
        let ruby_sig = score_and_select_item(&ruby, None);
        let ruby_ele = ruby_sig
            .combined_mods
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("combined_ele_res on Ruby Ring");
        assert!(ruby_ele.enabled, "Total Elemental Resistance (+60%) must win on Ruby Ring");
        assert!(
            ruby_sig
                .combined_mods
                .iter()
                .filter(|c| c.is_same_stat_merge)
                .all(|c| !c.enabled),
            "Single-element Fire merge must stay tucked under Hidden Mods when Total Ele Res is present"
        );
        assert!(
            ruby_sig.selected_mod_indices.contains(&2),
            "Chaos Resistance must remain its own independent visible & selected mod"
        );

        // 3. Fractured Fire Resistance item retains fractured group & stat IDs for Crafting Base
        let frac_raw = "\
Item Class: Boots
Rarity: Rare
Shattered Treads
Fortress Sabatons
--------
Item Level: 82
--------
+38% to Fire Resistance (fractured)
+65 to maximum Life";
        let mut frac = parse_full_poe2_item(frac_raw, None).unwrap();
        frac.mods[0].stat_id = Some("fractured.stat_3372524247".to_string());
        frac.mods[0].explicit_stat_id = Some("explicit.stat_3372524247".to_string());
        frac.mods[1].stat_id = Some("explicit.stat_3299347043".to_string());
        assert_eq!(frac.mods[0].group, "fractured");
        let frac_sig = score_and_select_item(&frac, None);
        let frac_ele = frac_sig
            .combined_mods
            .iter()
            .find(|c| c.id == "combined_ele_res")
            .expect("combined_ele_res on fractured Fire Res boots");
        assert!(frac_ele.enabled);
        assert_eq!(frac.mods[0].stat_id.as_deref(), Some("fractured.stat_3372524247"));
        assert_eq!(
            frac.mods[0].explicit_stat_id.as_deref(),
            Some("explicit.stat_3372524247")
        );
    }
}
