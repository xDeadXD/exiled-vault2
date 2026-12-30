//! Shared PoE 2 multi-domain Trade2 stat family semantics & pure weighted-group planner.
//!
//! Loaded once from `data/trade_stat_families.json` (mirrored identically by
//! `src/lib/tradeStatFamilies.ts`) so Price Check, Complex Query Builder, Raw JSON validation,
//! Live Search, and Listing Scorer share a single authoritative contract for Trade2's
//! inclusive-explicit overlap semantics.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::trade::query_builder::{ComplexStatFilterRow, ComplexStatGroup};

const FAMILIES_JSON: &str = include_str!("../../../data/trade_stat_families.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeStatFamilyManifest {
    pub version: String,
    pub inclusive_explicit_domains: Vec<String>,
    pub families: Vec<TradeStatFamilySpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeStatFamilySpec {
    pub id: String,
    pub label: String,
    pub display_template: String,
    pub suffix: String,
    pub inclusive_explicit_id: String,
    pub covered_by_explicit_ids: Vec<String>,
    pub independent_ids: Vec<String>,
    pub total_group_term_ids: Vec<String>,
    pub included_source_groups: Vec<String>,
    pub excluded_suffixes: Vec<String>,
    pub suppressor_suffixes: Vec<String>,
    pub search_aliases: Vec<String>,
    pub verified_delta_overlap: bool,
    pub negative_delta_supported: bool,
}

static REGISTRY: OnceLock<TradeStatFamilyManifest> = OnceLock::new();

pub fn get_stat_family_manifest() -> &'static TradeStatFamilyManifest {
    REGISTRY.get_or_init(|| {
        serde_json::from_str(FAMILIES_JSON)
            .expect("data/trade_stat_families.json must be valid JSON")
    })
}

pub fn is_inclusive_explicit_domain(domain: &str) -> bool {
    let norm = normalize_domain_alias(domain);
    get_stat_family_manifest()
        .inclusive_explicit_domains
        .iter()
        .any(|d| d.eq_ignore_ascii_case(norm))
}

pub fn normalize_domain_alias(domain: &str) -> &str {
    match domain.trim() {
        "augment" | "Augment" | "socketed" | "Socketed" => "rune",
        "enchantment" | "Enchantment" => "enchant",
        other => other,
    }
}

pub fn split_stat_domain_and_suffix(stat_id: &str) -> Option<(&str, &str)> {
    let clean = stat_id.trim();
    let (dom, suf) = clean.split_once('.')?;
    if dom.is_empty() || suf.is_empty() {
        return None;
    }
    Some((dom, suf))
}

pub fn find_family_by_id(family_id: &str) -> Option<&'static TradeStatFamilySpec> {
    get_stat_family_manifest()
        .families
        .iter()
        .find(|f| f.id == family_id)
}

pub fn find_family_by_stat_id(stat_id: &str) -> Option<&'static TradeStatFamilySpec> {
    let (_, suf) = split_stat_domain_and_suffix(stat_id)?;
    get_stat_family_manifest()
        .families
        .iter()
        .find(|f| f.suffix == suf)
}

pub fn find_family_by_suffix(suffix: &str) -> Option<&'static TradeStatFamilySpec> {
    get_stat_family_manifest()
        .families
        .iter()
        .find(|f| f.suffix == suffix.trim())
}

pub fn is_family_suppressor_stat(family: &TradeStatFamilySpec, stat_id: &str) -> bool {
    let Some((_, suf)) = split_stat_domain_and_suffix(stat_id) else {
        return false;
    };
    family.suppressor_suffixes.iter().any(|s| s == suf)
}

pub fn is_family_excluded_stat(family: &TradeStatFamilySpec, stat_id: &str) -> bool {
    let Some((_, suf)) = split_stat_domain_and_suffix(stat_id) else {
        return false;
    };
    family.excluded_suffixes.iter().any(|s| s == suf)
}

/// Builds the exact canonical Trade2 weighted terms for a verified family total.
/// For `item_rarity`, emits strictly `explicit`, `implicit`, `rune`, `enchant`
/// (`stat_3917489142`) at weight `w` once each, with NO per-term bounds and NO
/// overlapping `fractured`/`crafted`/`desecrated` terms.
pub fn build_family_total_weighted_rows(
    family_id: &str,
    weight: f64,
) -> AppResult<Vec<ComplexStatFilterRow>> {
    if !weight.is_finite() {
        return Err(AppError::InvalidInput(
            "Weighted total coefficient must be a finite number.".to_string(),
        ));
    }
    let family = find_family_by_id(family_id).ok_or_else(|| {
        AppError::InvalidInput(format!("Unknown verified stat family '{family_id}'."))
    })?;
    Ok(family
        .total_group_term_ids
        .iter()
        .map(|id| ComplexStatFilterRow {
            id: id.clone(),
            min: None,
            max: None,
            weight: Some(weight),
            option: None,
            disabled: false,
        })
        .collect())
}

/// Custom *absolute* desired coefficients for a verified scalar family inside one weighted group.
/// `explicit_weight` is the coefficient applied to ordinary explicit rolls (E), and
/// `subtype_weights` maps subtype domain (`"fractured" | "crafted" | "desecrated"`) to the
/// desired total absolute coefficient `S`. Trade2 evaluates `E * inclusive + (S - E) * subtype`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbsoluteFamilyWeightSpec {
    pub family_id: String,
    pub group_type: String,
    pub explicit_weight: f64,
    #[serde(default)]
    pub subtype_weights: BTreeMap<String, f64>,
    #[serde(default)]
    pub independent_weights: BTreeMap<String, f64>,
}

/// Compiles desired *absolute* coefficients for a verified scalar family into exact non-double-
/// counting Trade2 wire rows (`E * inclusive + (S - E) * subtype`, emitting only nonzero deltas).
/// Blocks negative deltas when `negative_delta_supported` is false for that family/group type.
pub fn compile_absolute_family_weights(
    spec: &AbsoluteFamilyWeightSpec,
) -> AppResult<Vec<ComplexStatFilterRow>> {
    let family = find_family_by_id(&spec.family_id).ok_or_else(|| {
        AppError::InvalidInput(format!("Unknown verified stat family '{}'.", spec.family_id))
    })?;
    if !family.verified_delta_overlap {
        return Err(AppError::InvalidInput(format!(
            "Custom subtype weight compilation is not verified for '{}'.",
            family.label
        )));
    }
    if !spec.explicit_weight.is_finite() {
        return Err(AppError::InvalidInput(
            "Explicit weight must be a finite number.".to_string(),
        ));
    }

    let mut rows: Vec<ComplexStatFilterRow> = Vec::new();
    let e = spec.explicit_weight;

    if e.abs() > 1e-12 {
        rows.push(ComplexStatFilterRow {
            id: family.inclusive_explicit_id.clone(),
            min: None,
            max: None,
            weight: Some(round_weight(e)),
            option: None,
            disabled: false,
        });
    }

    for (raw_dom, &desired_s) in &spec.subtype_weights {
        if !desired_s.is_finite() {
            return Err(AppError::InvalidInput(
                "Subtype weight must be a finite number.".to_string(),
            ));
        }
        let dom = raw_dom.trim().to_ascii_lowercase();
        let target_id = format!("{dom}.{}", family.suffix);
        if !family.covered_by_explicit_ids.iter().any(|id| id == &target_id) {
            return Err(AppError::InvalidInput(format!(
                "Domain '{raw_dom}' is not an inclusive-explicit subtype for '{}'.",
                family.label
            )));
        }
        let delta = round_weight(desired_s - e);
        if delta.abs() <= 1e-12 {
            // Already exactly covered by inclusive explicit weight E — omit zero delta.
            continue;
        }
        if delta < 0.0 && !family.negative_delta_supported {
            return Err(AppError::InvalidInput(format!(
                "Setting {dom} weight ({desired_s}) below Explicit weight ({e}) requires a negative delta ({delta}), which is not verified for '{}' weighted groups. Lower the Explicit weight or use separate subtype weights.",
                spec.group_type
            )));
        }
        rows.push(ComplexStatFilterRow {
            id: target_id,
            min: None,
            max: None,
            weight: Some(delta),
            option: None,
            disabled: false,
        });
    }

    // Preserve deterministic canonical order for independent domains (`implicit`, `rune`, `enchant`).
    for ind_id in &family.independent_ids {
        let Some((dom, _)) = split_stat_domain_and_suffix(ind_id) else {
            continue;
        };
        if let Some(&w) = spec
            .independent_weights
            .get(dom)
            .or_else(|| spec.independent_weights.get(ind_id))
        {
            if !w.is_finite() {
                return Err(AppError::InvalidInput(
                    "Independent weight must be a finite number.".to_string(),
                ));
            }
            if w.abs() > 1e-12 {
                rows.push(ComplexStatFilterRow {
                    id: ind_id.clone(),
                    min: None,
                    max: None,
                    weight: Some(round_weight(w)),
                    option: None,
                    disabled: false,
                });
            }
        }
    }

    Ok(rows)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeightedOverlapNotice {
    pub suffix: String,
    pub family_id: Option<String>,
    pub family_label: Option<String>,
    pub verified: bool,
    pub explicit_id: String,
    pub explicit_weight: f64,
    pub overlapping_subtypes: Vec<WeightedOverlapSubtype>,
    pub has_per_term_constraints: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeightedOverlapSubtype {
    pub stat_id: String,
    pub domain: String,
    pub wire_weight: f64,
    pub effective_weight: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeightedGroupAnalysis {
    pub is_weight_group: bool,
    pub recognized_total_family_id: Option<String>,
    pub recognized_total_weight: Option<f64>,
    pub duplicate_enabled_ids: Vec<String>,
    pub overlaps: Vec<WeightedOverlapNotice>,
    pub has_inclusive_explicit_row: bool,
}

/// Pure analyzer inspecting a single `ComplexStatGroup` without mutating wire values.
pub fn analyze_weighted_group(group: &ComplexStatGroup) -> WeightedGroupAnalysis {
    let is_weight = matches!(group.group_type.as_str(), "weight" | "weight2");
    if !is_weight {
        return WeightedGroupAnalysis {
            is_weight_group: false,
            recognized_total_family_id: None,
            recognized_total_weight: None,
            duplicate_enabled_ids: Vec::new(),
            overlaps: Vec::new(),
            has_inclusive_explicit_row: false,
        };
    }

    let mut seen_enabled: HashSet<String> = HashSet::new();
    let mut dupes: Vec<String> = Vec::new();
    let mut enabled_rows: Vec<&ComplexStatFilterRow> = Vec::new();
    let mut explicit_by_suffix: HashMap<&str, (&ComplexStatFilterRow, f64)> = HashMap::new();
    let mut subtypes_by_suffix: HashMap<&str, Vec<(&ComplexStatFilterRow, &str, f64)>> =
        HashMap::new();
    let mut has_inclusive_explicit_row = false;

    for row in &group.filters {
        if row.disabled {
            continue;
        }
        let sid = row.id.trim();
        if sid.is_empty() {
            continue;
        }
        if !seen_enabled.insert(sid.to_string()) && !dupes.iter().any(|d| d == sid) {
            dupes.push(sid.to_string());
        }
        enabled_rows.push(row);
        let w = row.weight.filter(|v| v.is_finite()).unwrap_or(1.0);
        if let Some((dom, suf)) = split_stat_domain_and_suffix(sid) {
            if dom == "explicit" {
                has_inclusive_explicit_row = true;
                explicit_by_suffix.entry(suf).or_insert((row, w));
            } else if is_inclusive_explicit_domain(dom) {
                subtypes_by_suffix
                    .entry(suf)
                    .or_default()
                    .push((row, dom, w));
            }
        }
    }

    // Detect exact recognized total family shape (no private keys needed).
    let mut recognized_total_family_id: Option<String> = None;
    let mut recognized_total_weight: Option<f64> = None;
    if dupes.is_empty() {
        for fam in &get_stat_family_manifest().families {
            if enabled_rows.len() == fam.total_group_term_ids.len() {
                let row_ids: HashSet<&str> = enabled_rows.iter().map(|r| r.id.trim()).collect();
                let all_match = fam
                    .total_group_term_ids
                    .iter()
                    .all(|tid| row_ids.contains(tid.as_str()));
                let unconstrained = enabled_rows
                    .iter()
                    .all(|r| r.min.is_none() && r.max.is_none() && r.option.is_none());
                if all_match && unconstrained {
                    let first_w = enabled_rows[0]
                        .weight
                        .filter(|v| v.is_finite())
                        .unwrap_or(1.0);
                    let same_w = enabled_rows.iter().all(|r| {
                        let rw = r.weight.filter(|v| v.is_finite()).unwrap_or(1.0);
                        (rw - first_w).abs() <= 1e-9
                    });
                    if same_w {
                        recognized_total_family_id = Some(fam.id.clone());
                        recognized_total_weight = Some(round_weight(first_w));
                        break;
                    }
                }
            }
        }
    }

    // Detect explicit + covered subtype overlap in the same weighted group.
    let mut overlaps: Vec<WeightedOverlapNotice> = Vec::new();
    for (suf, (exp_row, exp_w)) in &explicit_by_suffix {
        let Some(subs) = subtypes_by_suffix.get(suf) else {
            continue;
        };
        let fam = find_family_by_suffix(suf);
        let has_constraints = exp_row.min.is_some()
            || exp_row.max.is_some()
            || exp_row.option.is_some()
            || subs
                .iter()
                .any(|(r, _, _)| r.min.is_some() || r.max.is_some() || r.option.is_some());
        let overlapping_subtypes = subs
            .iter()
            .map(|(r, dom, sub_w)| WeightedOverlapSubtype {
                stat_id: r.id.trim().to_string(),
                domain: (*dom).to_string(),
                wire_weight: round_weight(*sub_w),
                effective_weight: round_weight(*exp_w + *sub_w),
            })
            .collect();
        overlaps.push(WeightedOverlapNotice {
            suffix: (*suf).to_string(),
            family_id: fam.map(|f| f.id.clone()),
            family_label: fam.map(|f| f.label.clone()),
            verified: fam.is_some_and(|f| f.verified_delta_overlap),
            explicit_id: exp_row.id.trim().to_string(),
            explicit_weight: round_weight(*exp_w),
            overlapping_subtypes,
            has_per_term_constraints: has_constraints,
        });
    }
    overlaps.sort_by(|a, b| a.suffix.cmp(&b.suffix));

    WeightedGroupAnalysis {
        is_weight_group: true,
        recognized_total_family_id,
        recognized_total_weight,
        duplicate_enabled_ids: dupes,
        overlaps,
        has_inclusive_explicit_row,
    }
}

/// Deliberate user-triggered conversion of an overlapping weighted group to clean non-overlapping
/// terms (keeps constrained rows intact and refuses to silently drop constraints).
pub fn convert_overlapping_group_to_family_total(
    group: &ComplexStatGroup,
    family_id: &str,
    weight: f64,
) -> AppResult<ComplexStatGroup> {
    if !matches!(group.group_type.as_str(), "weight" | "weight2") {
        return Err(AppError::InvalidInput(
            "Family total conversion applies only to Weighted Sum groups.".to_string(),
        ));
    }
    let family = find_family_by_id(family_id).ok_or_else(|| {
        AppError::InvalidInput(format!("Unknown verified stat family '{family_id}'."))
    })?;
    let mut next = group.clone();
    let mut kept_rows: Vec<ComplexStatFilterRow> = Vec::new();
    let mut family_disabled_rows: Vec<ComplexStatFilterRow> = Vec::new();
    for row in &group.filters {
        let sid = row.id.trim();
        let belongs = split_stat_domain_and_suffix(sid)
            .is_some_and(|(_, suf)| suf == family.suffix);
        if belongs {
            if !row.disabled
                && (row.min.is_some() || row.max.is_some() || row.option.is_some())
            {
                return Err(AppError::InvalidInput(
                    "Cannot auto-convert rows with per-stat min/max or option constraints; clear those constraints first or keep custom weights."
                        .to_string(),
                ));
            }
            if row.disabled {
                family_disabled_rows.push(row.clone());
            }
        } else {
            kept_rows.push(row.clone());
        }
    }
    let total_rows = build_family_total_weighted_rows(family_id, weight)?;
    let mut final_rows = total_rows;
    final_rows.extend(kept_rows);
    final_rows.extend(family_disabled_rows);
    next.filters = final_rows;
    Ok(next)
}

fn round_weight(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
