use std::collections::{HashMap, HashSet};

use serde::Deserialize;

use crate::clipboard::locales::{get_locale_profile, normalize_numeric_token, ClientLocale};
use crate::clipboard::parser::{RollKind, RollTarget};
use crate::clipboard::{
    ParsedItemMod, ParsedPoe2Item, StatAlternativeMatch, StatMatchProvenance, StatOptionEntry,
    StatValueCapability,
};
use crate::error::{AppError, AppResult};

/// The five live-verified PoE 2 `1.0` Headhunter `"When stealing #..."` corruption enchant IDs.
/// Each template is compiled directly from the active locale's own `trade2/data/stats` feed
/// around its single `#` text-capture slot and serialized as presence-only (plain full enchant ID,
/// no `value`, no numeric bounds, no pipe suffix, no `value.option`).
pub const HEADHUNTER_STEALING_ENCHANT_IDS: [&str; 5] = [
    "enchant.stat_1030618737",
    "enchant.stat_507999380",
    "enchant.stat_4029996157",
    "enchant.stat_1263439668",
    "enchant.stat_3139889462",
];

pub fn is_headhunter_stealing_enchant_id(id: &str) -> bool {
    HEADHUNTER_STEALING_ENCHANT_IDS.contains(&id.trim())
}

/// Returns true for internal GGG `"DNT"` / `"DNT-UNUSED"` / `"[DNT]"` placeholder stat templates
/// (e.g. `explicit.stat_3614871769`, `skill.poison_coating`) that should be suppressed from normal
/// player-facing search UI without destroying imported raw IDs.
pub fn is_internal_dnt_stat_text(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    upper.contains("DNT-UNUSED")
        || upper.contains("[DNT]")
        || upper
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == "DNT")
}

/// Normalizes balanced PoE 2 listing/clipboard markup (`[Key|Display]` -> `Display`,
/// `[Display]` -> `Display`). Returns `None` on unbalanced, nested, or malformed brackets so
/// broken markup fails closed instead of silently matching.
pub fn normalize_poe2_bracket_markup(raw: &str) -> Option<String> {
    if !raw.contains('[') && !raw.contains(']') {
        return Some(raw.to_string());
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '[' => {
                let mut inner = String::new();
                let mut closed = false;
                for ic in chars.by_ref() {
                    if ic == '[' {
                        return None;
                    }
                    if ic == ']' {
                        closed = true;
                        break;
                    }
                    inner.push(ic);
                }
                if !closed || inner.trim().is_empty() {
                    return None;
                }
                if let Some((key, display)) = inner.split_once('|') {
                    if key.trim().is_empty() || display.trim().is_empty() || display.contains('|') {
                        return None;
                    }
                    out.push_str(display.trim());
                } else {
                    out.push_str(inner.trim());
                }
            }
            ']' => return None,
            other => out.push(other),
        }
    }
    Some(out)
}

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

#[derive(Debug, Clone, Deserialize)]
pub struct RawTradeStatOption {
    #[serde(default)]
    pub options: Vec<StatOptionEntry>,
}

#[derive(Debug, Deserialize)]
pub struct TradeStatEntry {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub option: Option<RawTradeStatOption>,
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

impl StatScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "",
            Self::Local => "Local",
            Self::Global => "Global",
            Self::Jewel => "Jewel",
            Self::Tablets => "Tablets",
            Self::Flask => "Flask",
            Self::Charm => "Charm",
            Self::Weapons => "Weapons",
            Self::Armour => "Armour",
            Self::Jewellery => "Jewellery",
            Self::GoldPiles => "Gold Piles",
        }
    }
}

#[derive(Debug, Clone)]
struct CompiledStat {
    id: String,
    group: String,
    text: String,
    scope: StatScope,
    placeholder_slots: Vec<bool>,
    literal_numbers: Vec<(usize, f64)>,
    is_single_numeric_range: bool,
    value_capability: StatValueCapability,
    options: Vec<StatOptionEntry>,
    is_text_capture: bool,
}

#[derive(Debug, Clone)]
struct TextCaptureTemplate {
    stat_idx: usize,
    group: String,
    prefix_lower: String,
    suffix_lower: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchedStat {
    pub roll_target: Option<RollTarget>,
    pub stat_id: String,
    pub source_group: String,
    pub matched_group: String,
    pub match_provenance: StatMatchProvenance,
    pub explicit_stat_id: Option<String>,
    pub stat_text: String,
    pub values: Vec<f64>,
    pub primary_value: Option<f64>,
    pub negated: bool,
    pub value_capability: StatValueCapability,
    pub captured_text: Option<String>,
    pub stat_options: Vec<StatOptionEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StatMatchOutcome {
    Matched(MatchedStat),
    Ambiguous(Vec<StatAlternativeMatch>),
    Unmatched,
}

enum CandidateSelection<'a> {
    Unique(&'a CompiledStat),
    Ambiguous(Vec<StatAlternativeMatch>),
    None,
}

const MAX_CATALOG_JOIN_LINES: usize = 32;
const MAX_CATALOG_JOIN_BYTES: usize = 8 * 1024;
const MAX_TEXT_CAPTURE_CHARS: usize = 160;

/// Deterministic O(1) skeleton-indexed matcher compiled from live `trade2/data/stats`.
/// Supports all 10 PoE 2 groups, pipe-ID variants, catalog-derived multi-line joins (up to
/// 32 lines / 8 KiB), locale-agnostic Headhunter stealing text-capture enchants, strict
/// literal-digit & slot-arity verification, order-independent ambiguity surfacing, and ID-aware
/// weighted scalar extraction.
pub struct StatMatcher {
    stats: Vec<CompiledStat>,
    known_stat_ids: HashSet<String>,
    by_id: HashMap<String, Vec<usize>>,
    by_group_skeleton: HashMap<(String, String), Vec<usize>>,
    by_group_collapsed: HashMap<(String, String), Vec<usize>>,
    text_capture_templates: Vec<TextCaptureTemplate>,
    max_line_span: usize,
}

impl StatMatcher {
    pub fn from_json(raw_json: &str) -> AppResult<Self> {
        let parsed: TradeStatsResponse = serde_json::from_str(raw_json)
            .map_err(|e| AppError::Network(format!("Invalid trade2/data/stats JSON: {e}")))?;
        Ok(Self::from_response(parsed))
    }

    pub fn from_response(resp: TradeStatsResponse) -> Self {
        let mut stats = Vec::new();
        let mut known_stat_ids: HashSet<String> = HashSet::new();
        let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_group_skeleton: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_group_collapsed: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut text_capture_templates: Vec<TextCaptureTemplate> = Vec::new();
        let mut max_line_span: usize = 1;

        for group in resp.result {
            let group_id = normalize_stat_group(&group.id);
            for entry in group.entries {
                if !entry.id.trim().is_empty() {
                    known_stat_ids.insert(entry.id.clone());
                }
                let raw_text = entry.text.replace("\r\n", "\n").replace('\r', "\n");
                let trimmed = raw_text.trim();
                let cleaned_unscalable = strip_unscalable_marker(trimmed);
                let (clean_text, scope) = split_scope_suffix(&cleaned_unscalable);
                let (skeleton, placeholder_slots, literal_numbers, is_single_numeric_range) =
                    compile_template_skeleton_detailed(clean_text);
                if skeleton.is_empty() {
                    continue;
                }
                let line_count = clean_text.lines().count().clamp(1, MAX_CATALOG_JOIN_LINES);
                if line_count > max_line_span {
                    max_line_span = line_count;
                }
                let collapsed = skeleton.replace('\n', " ");

                let options = entry.option.map(|o| o.options).unwrap_or_default();
                let is_text_capture = is_headhunter_stealing_enchant_id(&entry.id)
                    && clean_text.matches('#').count() == 1;
                let placeholder_count = placeholder_slots.iter().filter(|&&b| b).count();
                let value_capability = if is_text_capture {
                    StatValueCapability::PresenceOnly
                } else if !options.is_empty() {
                    if placeholder_count > 1 {
                        StatValueCapability::NumericAndOption
                    } else {
                        StatValueCapability::OptionOnly
                    }
                } else if placeholder_count > 0 {
                    StatValueCapability::Numeric
                } else {
                    StatValueCapability::PresenceOnly
                };

                let idx = stats.len();
                let id_clone = entry.id.clone();
                stats.push(CompiledStat {
                    id: entry.id,
                    group: group_id.clone(),
                    text: trimmed.to_string(),
                    scope,
                    placeholder_slots,
                    literal_numbers,
                    is_single_numeric_range,
                    value_capability,
                    options,
                    is_text_capture,
                });

                by_id.entry(id_clone).or_default().push(idx);

                if is_text_capture {
                    if let Some((pref, suf)) = clean_text.split_once('#') {
                        let prefix_lower = collapse_ws_lower(pref);
                        let suffix_lower = collapse_ws_lower(suf);
                        if !prefix_lower.is_empty() && !suffix_lower.is_empty() {
                            text_capture_templates.push(TextCaptureTemplate {
                                stat_idx: idx,
                                group: group_id.clone(),
                                prefix_lower,
                                suffix_lower,
                            });
                        }
                    }
                } else {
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
        }

        Self {
            stats,
            known_stat_ids,
            by_id,
            by_group_skeleton,
            by_group_collapsed,
            text_capture_templates,
            max_line_span,
        }
    }

    pub fn stat_count(&self) -> usize {
        self.stats.len()
    }

    pub fn max_line_span(&self) -> usize {
        self.max_line_span
    }

    pub fn known_stat_ids(&self) -> &HashSet<String> {
        &self.known_stat_ids
    }

    #[allow(dead_code)]
    pub fn has_stat_id(&self, id: &str) -> bool {
        self.known_stat_ids.contains(id)
    }

    /// Direct catalog resolution for `pseudo.*` stats by exact full ID (pseudos are derived query
    /// controls and never inferred from raw clipboard lines).
    pub fn resolve_pseudo_by_id(&self, id: &str) -> Option<&str> {
        let indices = self.by_id.get(id.trim())?;
        indices
            .iter()
            .filter_map(|&idx| self.stats.get(idx))
            .find(|s| s.group == "pseudo")
            .map(|s| s.text.as_str())
    }

    /// Returns `true` iff `stat_id` can produce a deterministic local numeric scalar from a
    /// listing's mod line (one numeric placeholder or a proven single numeric range; never
    /// presence-only, text-capture, option-only, pseudo, or multi-slot non-range stats).
    pub fn is_stat_supported_for_local_weighted_score(&self, stat_id: &str) -> bool {
        let Some(indices) = self.by_id.get(stat_id.trim()) else {
            return false;
        };
        indices.iter().any(|&idx| {
            let stat = &self.stats[idx];
            if stat.group == "pseudo"
                || stat.is_text_capture
                || matches!(
                    stat.value_capability,
                    StatValueCapability::PresenceOnly | StatValueCapability::OptionOnly
                )
            {
                return false;
            }
            let placeholder_count = stat.placeholder_slots.iter().filter(|&&b| b).count();
            placeholder_count == 1 || stat.is_single_numeric_range
        })
    }

    /// ID-aware scalar extraction for weighted scoring on listing mod text:
    /// looks up the exact `stat_id`'s template(s), normalizes `[Key|Display]` markup, verifies
    /// literal digits & slot arity, and derives a scalar ONLY from 1 placeholder roll or a proven
    /// single numeric range (`# to #`, `#% to #%`, `# - #`, `#% - #%`). Returns `None` for
    /// presence-only stats (including Headhunter 20s enchants & 60s explicit), multi-slot
    /// non-range stats, or unmatched text — never scraping prose digits!
    pub fn extract_scalar_for_stat_id(
        &self,
        stat_id: &str,
        mod_text: &str,
        decimal_comma: bool,
    ) -> Option<f64> {
        let indices = self.by_id.get(stat_id.trim())?;
        let unbracketed = normalize_poe2_bracket_markup(mod_text)?;
        let clean_mod = strip_unscalable_marker(&unbracketed);
        let (skeleton, mod_numbers) =
            compile_mod_skeleton_and_numbers_locale(&clean_mod, decimal_comma);
        if skeleton.is_empty() {
            return None;
        }
        let collapsed = skeleton.replace('\n', " ");

        for &idx in indices {
            let stat = &self.stats[idx];
            if stat.group == "pseudo"
                || stat.is_text_capture
                || matches!(
                    stat.value_capability,
                    StatValueCapability::PresenceOnly | StatValueCapability::OptionOnly
                )
            {
                return None;
            }
            let stat_unscalable = strip_unscalable_marker(&stat.text);
            let (stat_clean, _) = split_scope_suffix(&stat_unscalable);
            let (stat_skel, _, _, _) = compile_template_skeleton_detailed(stat_clean);
            let stat_collapsed = stat_skel.replace('\n', " ");

            let mut matched_negated: Option<bool> = None;
            if stat_skel == skeleton
                || stat_collapsed == collapsed
                || singular_plural_variants(&skeleton)
                    .iter()
                    .any(|v| v == &stat_skel || v.replace('\n', " ") == stat_collapsed)
            {
                matched_negated = Some(false);
            } else if let Some(flipped) = flip_polarity_skeleton(&skeleton) {
                if flipped == stat_skel
                    || flipped.replace('\n', " ") == stat_collapsed
                    || singular_plural_variants(&flipped)
                        .iter()
                        .any(|v| v == &stat_skel || v.replace('\n', " ") == stat_collapsed)
                {
                    matched_negated = Some(true);
                }
            }

            let Some(negated) = matched_negated else {
                continue;
            };
            if !slot_arity_and_literals_match(stat, &mod_numbers) {
                continue;
            }
            let placeholder_vals =
                extract_placeholder_values(&stat.placeholder_slots, &mod_numbers);
            let (_, primary) = finalize_matched_values_strict(
                &placeholder_vals,
                stat.is_single_numeric_range,
                negated,
            );
            return primary;
        }
        None
    }

    /// Annotates every modifier on a `ParsedPoe2Item` with official PoE 2 `trade2` stat IDs
    /// (English locale default), using catalog-derived longest multi-line spans bounded by
    /// 32 lines / 8 KiB strictly within section, domain, header, and reminder boundaries.
    pub fn annotate_item(&self, item: &mut ParsedPoe2Item) {
        self.annotate_item_with_locale(item, ClientLocale::En);
    }

    pub fn annotate_item_with_locale(&self, item: &mut ParsedPoe2Item, locale: ClientLocale) {
        let trade_cat = item.trade_category.as_deref().unwrap_or("").to_string();
        let dec_comma = get_locale_profile(locale).clipboard.decimal_comma;
        let max_span = self.max_line_span.clamp(1, MAX_CATALOG_JOIN_LINES);

        // 1. Verify tentative Unique flavour sections BEFORE discarding them.
        let tentative = std::mem::take(&mut item.tentative_flavour_mods);
        if !tentative.is_empty() {
            let mut tentative_matched = false;
            'outer: for i in 0..tentative.len() {
                let top = max_span.min(tentative.len() - i);
                for span in (1..=top).rev() {
                    if !tentative[i..i + span]
                        .iter()
                        .all(|m| m.section_index == tentative[i].section_index)
                    {
                        continue;
                    }
                    let comb = tentative[i..i + span]
                        .iter()
                        .map(|m| m.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if comb.len() > MAX_CATALOG_JOIN_BYTES {
                        continue;
                    }
                    if !matches!(
                        self.match_mod_text_detailed(&comb, &tentative[i].group, &trade_cat, dec_comma),
                        StatMatchOutcome::Unmatched
                    ) {
                        tentative_matched = true;
                        break 'outer;
                    }
                }
            }
            if tentative_matched {
                let restored_raws: HashSet<String> =
                    tentative.iter().map(|m| m.raw_text.clone()).collect();
                item.flavour_text.retain(|l| !restored_raws.contains(l));
                item.mods.extend(tentative);
            }
        }

        // 2. Restore any single-line balanced `(...)` candidate that directly matches an official
        //    catalog stat template (otherwise discard cleanly as a reminder).
        let paren_cands = std::mem::take(&mut item.pending_parenthesized_candidates);
        if !paren_cands.is_empty() {
            let mut offset = 0usize;
            for cand in paren_cands {
                if !matches!(
                    self.match_mod_text_detailed(&cand.raw_line, &cand.group, &trade_cat, dec_comma),
                    StatMatchOutcome::Unmatched
                ) {
                    let pos = (cand.insert_before_mod_count + offset).min(item.mods.len());
                    item.mods.insert(
                        pos,
                        ParsedItemMod {
                            key: String::new(),
                            text: cand.raw_line.clone(),
                            raw_text: cand.raw_line,
                            group: cand.group,
                            section_index: cand.section_index,
                            header_seq: cand.header_seq,
                            ..Default::default()
                        },
                    );
                    offset += 1;
                }
            }
        }

        let old_mods = std::mem::take(&mut item.mods);
        let mut merged: Vec<ParsedItemMod> = Vec::with_capacity(old_mods.len());

        let mut i = 0usize;
        while i < old_mods.len() {
            let mut matched_span: Option<(usize, String, String, StatMatchOutcome)> = None;

            // Catalog-derived longest multi-line joins (bounded by 32 lines / 8 KiB) strictly
            // within ONE section, compatible group, same advanced header, never crossing reminders.
            let top_span = max_span.min(old_mods.len() - i);
            if top_span >= 2 {
                for span in (2..=top_span).rev() {
                    let first = &old_mods[i];
                    let slice = &old_mods[i..i + span];
                    let boundary_ok = slice.iter().all(|m| {
                        m.group == first.group
                            && m.section_index == first.section_index
                            && m.cultivated == first.cultivated
                            && m.mutated == first.mutated
                            && m.sanctified == first.sanctified
                            && m.header_seq == first.header_seq
                    }) && slice[1..].iter().all(|m| !m.had_reminder_before);
                    if !boundary_ok {
                        continue;
                    }
                    let combined_text = slice
                        .iter()
                        .map(|m| m.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if combined_text.len() > MAX_CATALOG_JOIN_BYTES {
                        continue;
                    }
                    let outcome = self.match_mod_text_detailed(
                        &combined_text,
                        &first.group,
                        &trade_cat,
                        dec_comma,
                    );
                    if !matches!(outcome, StatMatchOutcome::Unmatched) {
                        let combined_raw = slice
                            .iter()
                            .map(|m| m.raw_text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                        matched_span = Some((span, combined_text, combined_raw, outcome));
                        break;
                    }
                }
            }

            if let Some((span, combined_text, combined_raw, outcome)) = matched_span {
                let slice = &old_mods[i..i + span];
                let mut m = slice[0].clone();
                m.raw_text = combined_raw;
                m.text = combined_text;
                m.unscalable = slice.iter().any(|x| x.unscalable);
                m.sanctified = slice.iter().any(|x| x.sanctified);
                m.roll_ranges = slice
                    .iter()
                    .flat_map(|x| x.roll_ranges.iter().cloned())
                    .collect();
                let mut seen_tags: HashSet<String> = HashSet::new();
                m.tags = slice
                    .iter()
                    .flat_map(|x| x.tags.iter().cloned())
                    .filter(|t| seen_tags.insert(t.clone()))
                    .collect();
                if m.affix_kind.is_none() {
                    m.affix_kind = slice.iter().find_map(|x| x.affix_kind.clone());
                }
                if m.tier.is_none() {
                    m.tier = slice.iter().find_map(|x| x.tier);
                }
                if m.mod_level.is_none() {
                    m.mod_level = slice.iter().find_map(|x| x.mod_level);
                }
                if m.mod_name.is_none() {
                    m.mod_name = slice.iter().find_map(|x| x.mod_name.clone());
                }
                apply_match_outcome_to_mod(&mut m, outcome);
                merged.push(m);
                i += span;
                continue;
            }

            let mut m = old_mods[i].clone();
            let mut outcome =
                self.match_mod_text_detailed(&m.text, &m.group, &trade_cat, dec_comma);

            if matches!(outcome, StatMatchOutcome::Unmatched) && m.group == "enchant" {
                let candidate_text = if m.unscalable {
                    strip_trailing_empty_parens(&m.text).unwrap_or(&m.text)
                } else {
                    m.text.as_str()
                };
                if let Some(unique_hit) =
                    self.lookup_unique_enchant_option(candidate_text, &trade_cat, dec_comma)
                {
                    m.text = candidate_text.to_string();
                    outcome = StatMatchOutcome::Matched(unique_hit);
                }
            }

            if matches!(outcome, StatMatchOutcome::Unmatched) {
                if let Some(prefix) = split_proven_inline_reminder(&m.text) {
                    let prefix_out =
                        self.match_mod_text_detailed(prefix, &m.group, &trade_cat, dec_comma);
                    if !matches!(prefix_out, StatMatchOutcome::Unmatched) {
                        m.text = prefix.to_string();
                        outcome = prefix_out;
                    }
                }
            }

            apply_match_outcome_to_mod(&mut m, outcome);

            if m.group == "skill"
                && m.stat_id.is_none()
                && m.ambiguous_matches.is_empty()
                && m.values.is_empty()
            {
                i += 1;
                continue;
            }

            merged.push(m);
            i += 1;
        }

        for (idx, m) in merged.iter_mut().enumerate() {
            m.key = format!("m{idx}");
        }
        item.mods = merged;

        item.finalize_unique_flavour_after_matching();
        item.rebuild_rich_metadata();
    }

    fn lookup_unique_enchant_option(
        &self,
        stripped_text: &str,
        _trade_category: &str,
        decimal_comma: bool,
    ) -> Option<MatchedStat> {
        if let Some(hh_hit) = self.match_text_capture_enchant(stripped_text) {
            return Some(hh_hit);
        }

        let unbracketed = normalize_poe2_bracket_markup(stripped_text)?;
        let (skeleton, mod_numbers) =
            compile_mod_skeleton_and_numbers_locale(&unbracketed, decimal_comma);
        if skeleton.is_empty() {
            return None;
        }
        let key = ("enchant".to_string(), skeleton.clone());
        let indices = self.by_group_skeleton.get(&key).or_else(|| {
            let collapsed = skeleton.replace('\n', " ");
            self.by_group_collapsed
                .get(&("enchant".to_string(), collapsed))
        })?;
        let valid: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| slot_arity_and_literals_match(&self.stats[i], &mod_numbers))
            .collect();
        let distinct_ids: HashSet<&str> =
            valid.iter().map(|&i| self.stats[i].id.as_str()).collect();
        if distinct_ids.len() != 1 {
            return None;
        }
        let stat = self.stats.get(valid[0])?;
        let placeholder_values = extract_placeholder_values(&stat.placeholder_slots, &mod_numbers);
        let (values, primary) = finalize_matched_values_strict(
            &placeholder_values,
            stat.is_single_numeric_range,
            false,
        );
        let explicit_eq = None;
        Some(MatchedStat {
            stat_id: stat.id.clone(),
            source_group: "enchant".to_string(),
            matched_group: stat.group.clone(),
            match_provenance: if stat.group == "enchant" {
                StatMatchProvenance::SameGroup
            } else {
                StatMatchProvenance::Fallback
            },
            explicit_stat_id: explicit_eq,
            stat_text: stat.text.clone(),
            values,
            roll_target: roll_target(stat),
            primary_value: primary,
            negated: false,
            value_capability: stat.value_capability,
            captured_text: None,
            stat_options: stat.options.clone(),
        })
    }

    fn match_text_capture_enchant(&self, mod_text: &str) -> Option<MatchedStat> {
        if self.text_capture_templates.is_empty() {
            return None;
        }
        let unbracketed = normalize_poe2_bracket_markup(mod_text)?;
        let clean = strip_unscalable_marker(&unbracketed);
        let clean = strip_trailing_empty_parens(&clean).unwrap_or(&clean);
        if clean.contains('\n') || clean.contains('\r') || clean.contains("--------") {
            return None;
        }
        let collapsed_display = collapse_ws_preserve_case(clean);
        let collapsed_lower = collapsed_display.to_lowercase();

        let mut matches: Vec<(&CompiledStat, String)> = Vec::new();
        for tmpl in &self.text_capture_templates {
            if tmpl.group != "enchant" {
                continue;
            }
            if !collapsed_lower.starts_with(&tmpl.prefix_lower)
                || !collapsed_lower.ends_with(&tmpl.suffix_lower)
            {
                continue;
            }
            let pref_chars = tmpl.prefix_lower.chars().count();
            let suf_chars = tmpl.suffix_lower.chars().count();
            let disp_chars: Vec<char> = collapsed_display.chars().collect();
            if pref_chars + suf_chars >= disp_chars.len() {
                continue;
            }
            let captured: String = disp_chars[pref_chars..disp_chars.len() - suf_chars]
                .iter()
                .collect();
            let captured = captured.trim().to_string();
            if !is_valid_text_capture(&captured) {
                continue;
            }
            if let Some(stat) = self.stats.get(tmpl.stat_idx) {
                if !matches.iter().any(|(s, _)| s.id == stat.id) {
                    matches.push((stat, captured));
                }
            }
        }
        if matches.len() != 1 {
            return None;
        }
        let (stat, captured) = matches.remove(0);
        Some(MatchedStat {
            stat_id: stat.id.clone(),
            source_group: "enchant".to_string(),
            matched_group: stat.group.clone(),
            match_provenance: StatMatchProvenance::SameGroup,
            explicit_stat_id: None,
            stat_text: stat.text.clone(),
            values: Vec::new(),
            roll_target: None,
            primary_value: None,
            negated: false,
            value_capability: StatValueCapability::PresenceOnly,
            captured_text: Some(captured),
            stat_options: Vec::new(),
        })
    }

    /// Resolves an inclusive `explicit.<exact_suffix>` equivalent strictly for verified
    /// inclusive-explicit subtypes (`fractured`, `crafted`, `desecrated`). Requires a live
    /// catalog entry with the exact full suffix (preserving any pipe variant), compatible scope,
    /// value capability, options, and scalar semantics. Never falls back to loose text lookup.
    fn resolve_explicit_equivalent(
        &self,
        stat: &CompiledStat,
        allow_presence_count: bool,
    ) -> Option<String> {
        if stat.is_text_capture
            || (!allow_presence_count
                && stat.value_capability == StatValueCapability::PresenceOnly)
            || !crate::trade::stat_families::is_inclusive_explicit_domain(&stat.group)
        {
            return None;
        }
        let (_, suf) = stat.id.split_once('.')?;
        let candidate_id = format!("explicit.{suf}");
        let indices = self.by_id.get(&candidate_id)?;
        let compatible = indices.iter().filter_map(|&idx| self.stats.get(idx)).any(|exp| {
            !exp.is_text_capture
                && exp.value_capability == stat.value_capability
                && exp.scope == stat.scope
                && exp.placeholder_slots == stat.placeholder_slots
                && exp.is_single_numeric_range == stat.is_single_numeric_range
                && exp.options == stat.options
        });
        if compatible {
            Some(candidate_id)
        } else {
            None
        }
    }

    /// Matches a single canonical modifier line against the compiled PoE 2 stat index.
    pub fn match_mod_text(
        &self,
        mod_text: &str,
        mod_group: &str,
        trade_category: &str,
    ) -> Option<MatchedStat> {
        self.match_mod_text_locale(mod_text, mod_group, trade_category, false)
    }

    pub fn match_mod_text_locale(
        &self,
        mod_text: &str,
        mod_group: &str,
        trade_category: &str,
        decimal_comma: bool,
    ) -> Option<MatchedStat> {
        match self.match_mod_text_detailed(mod_text, mod_group, trade_category, decimal_comma) {
            StatMatchOutcome::Matched(m) => Some(m),
            StatMatchOutcome::Ambiguous(_) | StatMatchOutcome::Unmatched => None,
        }
    }

    pub fn match_mod_text_detailed(
        &self,
        mod_text: &str,
        mod_group: &str,
        trade_category: &str,
        decimal_comma: bool,
    ) -> StatMatchOutcome {
        let group = normalize_stat_group(mod_group);
        if group == "pseudo" {
            return StatMatchOutcome::Unmatched;
        }

        let Some(unbracketed) = normalize_poe2_bracket_markup(mod_text) else {
            return StatMatchOutcome::Unmatched;
        };

        if group == "enchant" {
            if let Some(hh_hit) = self.match_text_capture_enchant(&unbracketed) {
                return StatMatchOutcome::Matched(hh_hit);
            }
        }

        let clean_mod = strip_unscalable_marker(&unbracketed);
        let (skeleton, mod_numbers) =
            compile_mod_skeleton_and_numbers_locale(&clean_mod, decimal_comma);
        if skeleton.is_empty() {
            return StatMatchOutcome::Unmatched;
        }

        let candidate_groups = candidate_group_order(&group, trade_category);
        for grp in &candidate_groups {
            match self.lookup_with_variants_detailed(grp, &skeleton, &mod_numbers, trade_category) {
                VariantLookup::Unique(stat, negated, match_kind) => {
                    if stat.is_text_capture {
                        continue;
                    }
                    let (values, primary, resolved_roll_target, resolved_capability, allow_presence_eq) =
                        match match_kind {
                            VariantMatchKind::Direct => {
                                let placeholder_values = extract_placeholder_values(
                                    &stat.placeholder_slots,
                                    &mod_numbers,
                                );
                                let (vals, prim) = finalize_matched_values_strict(
                                    &placeholder_values,
                                    stat.is_single_numeric_range,
                                    negated,
                                );
                                (vals, prim, roll_target(stat), stat.value_capability, false)
                            }
                            VariantMatchKind::SingularArticleCount { token_idx, value } => {
                                let val = if negated { -value } else { value };
                                let rt = u16::try_from(token_idx).ok().map(|idx| RollTarget {
                                    kind: RollKind::Single,
                                    first_token: idx,
                                    last_token: idx,
                                });
                                (
                                    vec![val],
                                    Some(val),
                                    rt,
                                    StatValueCapability::Numeric,
                                    true,
                                )
                            }
                            VariantMatchKind::SynthesizedOne { insert_idx } => {
                                let mut synth = Vec::with_capacity(mod_numbers.len() + 1);
                                let pos = insert_idx.min(mod_numbers.len());
                                synth.extend_from_slice(&mod_numbers[..pos]);
                                synth.push(1.0);
                                synth.extend_from_slice(&mod_numbers[pos..]);
                                let placeholder_values =
                                    extract_placeholder_values(&stat.placeholder_slots, &synth);
                                let (vals, prim) = finalize_matched_values_strict(
                                    &placeholder_values,
                                    stat.is_single_numeric_range,
                                    negated,
                                );
                                (vals, prim, None, stat.value_capability, false)
                            }
                        };

                    let provenance = if *grp == group.as_str() {
                        StatMatchProvenance::SameGroup
                    } else {
                        StatMatchProvenance::Fallback
                    };
                    let explicit_eq = if provenance == StatMatchProvenance::SameGroup
                        && crate::trade::stat_families::is_inclusive_explicit_domain(&group)
                    {
                        self.resolve_explicit_equivalent(stat, allow_presence_eq)
                    } else {
                        None
                    };

                    return StatMatchOutcome::Matched(MatchedStat {
                        stat_id: stat.id.clone(),
                        source_group: group.clone(),
                        matched_group: stat.group.clone(),
                        match_provenance: provenance,
                        explicit_stat_id: explicit_eq,
                        stat_text: stat.text.clone(),
                        values,
                        roll_target: resolved_roll_target,
                        primary_value: primary,
                        negated,
                        value_capability: resolved_capability,
                        captured_text: None,
                        stat_options: stat.options.clone(),
                    });
                }
                VariantLookup::Ambiguous(alts) => {
                    return StatMatchOutcome::Ambiguous(alts);
                }
                VariantLookup::None => {}
            }
        }

        StatMatchOutcome::Unmatched
    }

    fn lookup_with_variants_detailed(
        &self,
        group: &str,
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> VariantLookup<'_> {
        let primary = self.lookup_core_with_variants_detailed(
            group,
            skeleton,
            mod_numbers,
            trade_category,
        );
        if !matches!(primary, VariantLookup::None) {
            return primary;
        }

        // Map <-> Area fallback strictly for map.* items (Tablets & Waystones) when GGG's
        // static stats catalog only publishes one wording (`in Area` vs `in Map`).
        let tc = trade_category.trim().to_ascii_lowercase();
        if tc.starts_with("map") {
            for mapped in map_area_variants(skeleton) {
                let hit = self.lookup_core_with_variants_detailed(
                    group,
                    &mapped,
                    mod_numbers,
                    trade_category,
                );
                if !matches!(hit, VariantLookup::None) {
                    return hit;
                }
            }
        }

        // Legacy Sanctum wording fallback (`Honour` -> `Resolve`) strictly in the `sanctum` group.
        if group == "sanctum" && skeleton.contains("honour") {
            let resolve_skel = skeleton.replace("honour", "resolve");
            if resolve_skel != skeleton {
                let hit = self.lookup_core_with_variants_detailed(
                    group,
                    &resolve_skel,
                    mod_numbers,
                    trade_category,
                );
                if !matches!(hit, VariantLookup::None) {
                    return hit;
                }
            }
        }

        VariantLookup::None
    }

    fn lookup_core_with_variants_detailed(
        &self,
        group: &str,
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> VariantLookup<'_> {
        match self.lookup_direct_detailed(group, skeleton, mod_numbers, trade_category) {
            CandidateSelection::Unique(stat) => {
                return VariantLookup::Unique(stat, false, VariantMatchKind::Direct);
            }
            CandidateSelection::Ambiguous(alts) => return VariantLookup::Ambiguous(alts),
            CandidateSelection::None => {}
        }

        for variant in singular_plural_variants(skeleton) {
            match self.lookup_direct_detailed(group, &variant, mod_numbers, trade_category) {
                CandidateSelection::Unique(stat) => {
                    return VariantLookup::Unique(stat, false, VariantMatchKind::Direct);
                }
                CandidateSelection::Ambiguous(alts) => return VariantLookup::Ambiguous(alts),
                CandidateSelection::None => {}
            }
        }

        if let Some(flipped) = flip_polarity_skeleton(skeleton) {
            match self.lookup_direct_detailed(group, &flipped, mod_numbers, trade_category) {
                CandidateSelection::Unique(stat) => {
                    return VariantLookup::Unique(stat, true, VariantMatchKind::Direct);
                }
                CandidateSelection::Ambiguous(alts) => return VariantLookup::Ambiguous(alts),
                CandidateSelection::None => {}
            }
            for variant in singular_plural_variants(&flipped) {
                match self.lookup_direct_detailed(group, &variant, mod_numbers, trade_category) {
                    CandidateSelection::Unique(stat) => {
                        return VariantLookup::Unique(stat, true, VariantMatchKind::Direct);
                    }
                    CandidateSelection::Ambiguous(alts) => return VariantLookup::Ambiguous(alts),
                    CandidateSelection::None => {}
                }
            }
        }

        if group == "rune" {
            if let Some(stripped) = skeleton.strip_prefix("bonded: ") {
                match self.lookup_direct_detailed(group, stripped, mod_numbers, trade_category) {
                    CandidateSelection::Unique(stat) => {
                        return VariantLookup::Unique(stat, false, VariantMatchKind::Direct);
                    }
                    CandidateSelection::Ambiguous(alts) => return VariantLookup::Ambiguous(alts),
                    CandidateSelection::None => {}
                }
            }
        }

        let singular_hit =
            self.lookup_singular_article_fallbacks(group, skeleton, mod_numbers, trade_category);
        if !matches!(singular_hit, VariantLookup::None) {
            return singular_hit;
        }

        let lit_one_hit =
            self.lookup_singular_literal_one_fallbacks(group, skeleton, mod_numbers, trade_category);
        if !matches!(lit_one_hit, VariantLookup::None) {
            return lit_one_hit;
        }

        VariantLookup::None
    }

    /// Fallback matching between numeric counts (`3 additional times`, `3 additional Rare Chests`,
    /// `2 additional Rooms are ...`) and GGG's singular-article templates (`an additional time`,
    /// `an additional Rare Chest`, `An additional Room is ...`), plus the reverse (`an additional
    /// Arrow` -> `# additional Arrows`). Runs strictly after direct/plural/polarity lookups fail.
    fn lookup_singular_article_fallbacks(
        &self,
        group: &str,
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> VariantLookup<'_> {
        // Subcase A: item has numeric `#` count -> catalog template has singular `an additional` /
        // `an extra` (priority 1) or `a` / `an` (priority 2) with 0 template `#` placeholders.
        if !mod_numbers.is_empty() {
            let mut priority1: Vec<(usize, f64, String, usize)> = Vec::new();
            let mut priority2: Vec<(usize, f64, String, usize)> = Vec::new();
            let bytes = skeleton.as_bytes();
            let mut slot_idx = 0usize;

            for (pos, ch) in skeleton.char_indices() {
                if ch != '#' {
                    continue;
                }
                let cur_slot = slot_idx;
                slot_idx += 1;
                let Some(&val) = mod_numbers.get(cur_slot) else {
                    continue;
                };
                if pos > 0 && bytes[pos - 1].is_ascii_alphanumeric() {
                    continue;
                }
                if bytes.get(pos + 1) != Some(&b' ') {
                    continue;
                }
                let after = &skeleton[pos + 2..];
                if after.starts_with("additional ") {
                    let base = format!("{}an {after}", &skeleton[..pos]);
                    let anchor = pos + "an additional ".len();
                    priority1.push((cur_slot, val, base, anchor));
                } else if after.starts_with("extra ") {
                    let base = format!("{}an {after}", &skeleton[..pos]);
                    let anchor = pos + "an extra ".len();
                    priority1.push((cur_slot, val, base, anchor));
                } else if let Some(word1) = leading_ascii_lower_word(after) {
                    if is_countable_article_head(word1) {
                        for art in ["a ", "an "] {
                            let base = format!("{}{art}{after}", &skeleton[..pos]);
                            let anchor = pos + art.len();
                            priority2.push((cur_slot, val, base, anchor));
                        }
                    }
                }
            }

            for list in [priority1, priority2] {
                for (cur_slot, val, base, anchor) in list {
                    let mut remaining = Vec::with_capacity(mod_numbers.len().saturating_sub(1));
                    remaining.extend_from_slice(&mod_numbers[..cur_slot]);
                    remaining.extend_from_slice(&mod_numbers[cur_slot + 1..]);

                    let mut candidates = Vec::with_capacity(12);
                    candidates.push(base.clone());
                    candidates.extend(word_inflection_variants_from(&base, anchor));

                    for cand in candidates {
                        match self.lookup_direct_detailed_filtered(
                            group,
                            &cand,
                            &remaining,
                            trade_category,
                            |s| {
                                !s.is_text_capture
                                    && s.options.is_empty()
                                    && s.placeholder_slots.iter().all(|&p| !p)
                            },
                        ) {
                            CandidateSelection::Unique(stat) => {
                                return VariantLookup::Unique(
                                    stat,
                                    false,
                                    VariantMatchKind::SingularArticleCount {
                                        token_idx: cur_slot,
                                        value: val,
                                    },
                                );
                            }
                            CandidateSelection::Ambiguous(mut alts) => {
                                let rt = u16::try_from(cur_slot).ok().map(|idx| RollTarget {
                                    kind: RollKind::Single,
                                    first_token: idx,
                                    last_token: idx,
                                });
                                for alt in &mut alts {
                                    alt.value_capability = StatValueCapability::Numeric;
                                    alt.roll_target = rt.clone();
                                }
                                return VariantLookup::Ambiguous(alts);
                            }
                            CandidateSelection::None => {}
                        }
                    }
                }
            }
        }

        // Subcase B (reverse): item has `an additional` / `an extra` (rolled 1) -> catalog
        // template has `# additional` / `# extra` placeholder slot.
        let bytes = skeleton.as_bytes();
        for needle in ["an additional ", "an extra "] {
            let mut search_from = 0usize;
            while let Some(rel) = skeleton[search_from..].find(needle) {
                let pos = search_from + rel;
                search_from = pos + needle.len();
                if pos > 0 && bytes[pos - 1].is_ascii_alphanumeric() {
                    continue;
                }
                let insert_idx = skeleton[..pos].bytes().filter(|&b| b == b'#').count();
                let base = format!("{}# {}", &skeleton[..pos], &skeleton[pos + 3..]);
                let mut synth = Vec::with_capacity(mod_numbers.len() + 1);
                let idx = insert_idx.min(mod_numbers.len());
                synth.extend_from_slice(&mod_numbers[..idx]);
                synth.push(1.0);
                synth.extend_from_slice(&mod_numbers[idx..]);

                let mut candidates = Vec::with_capacity(12);
                candidates.push(base.clone());
                candidates.extend(singular_plural_variants(&base));

                for cand in candidates {
                    match self.lookup_direct_detailed_filtered(
                        group,
                        &cand,
                        &synth,
                        trade_category,
                        |s| {
                            !s.is_text_capture
                                && s.placeholder_slots.get(insert_idx) == Some(&true)
                        },
                    ) {
                        CandidateSelection::Unique(stat) => {
                            return VariantLookup::Unique(
                                stat,
                                false,
                                VariantMatchKind::SynthesizedOne { insert_idx },
                            );
                        }
                        CandidateSelection::Ambiguous(alts) => {
                            return VariantLookup::Ambiguous(alts);
                        }
                        CandidateSelection::None => {}
                    }
                }
            }
        }

        VariantLookup::None
    }

    /// Fallback matching when GGG's static catalog exports a rollable singular `1` template with
    /// zero `#` placeholders (e.g., `Expeditions contain 1 Vaal Relic in Map`, `Expeditions
    /// contain 1 buried Strongbox in Map`, `Expeditions contain 1 Additional Verisium Sentry in
    /// Map`, `Slaying Rare Monsters in Map pauses the Delirium Mirror Timer for 1 second`,
    /// `Inherent Rage loss starts 1 second later`) while rolled items display `2 Vaal Relics`,
    /// `2 buried Strongboxes`, `2 Additional Verisium Sentries`, `2 seconds`, etc.
    /// Strictly relaxes ONLY a single countable literal `1.0` slot (never `20`, `60`, `per 1`,
    /// `is 1`, or percentage literals) and runs strictly after direct/plural/polarity/article
    /// lookups fail.
    fn lookup_singular_literal_one_fallbacks(
        &self,
        group: &str,
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> VariantLookup<'_> {
        if mod_numbers.is_empty() {
            return VariantLookup::None;
        }
        let mut candidates = Vec::with_capacity(12);
        candidates.push(skeleton.to_string());
        candidates.extend(singular_plural_variants(skeleton));

        for cand in candidates {
            for (target_slot, &val) in mod_numbers.iter().enumerate() {
                if !val.is_finite() || val <= 0.0 || (val - 1.0).abs() <= 1e-6 {
                    continue;
                }
                if !is_countable_literal_one_position(&cand, target_slot) {
                    continue;
                }
                match self.lookup_direct_detailed_custom(group, &cand, trade_category, |s| {
                    singular_literal_one_matches_slot(s, mod_numbers, target_slot)
                }) {
                    CandidateSelection::Unique(stat) => {
                        return VariantLookup::Unique(
                            stat,
                            false,
                            VariantMatchKind::SingularArticleCount {
                                token_idx: target_slot,
                                value: val,
                            },
                        );
                    }
                    CandidateSelection::Ambiguous(mut alts) => {
                        let rt = u16::try_from(target_slot).ok().map(|idx| RollTarget {
                            kind: RollKind::Single,
                            first_token: idx,
                            last_token: idx,
                        });
                        for alt in &mut alts {
                            alt.value_capability = StatValueCapability::Numeric;
                            alt.roll_target = rt.clone();
                        }
                        return VariantLookup::Ambiguous(alts);
                    }
                    CandidateSelection::None => {}
                }
            }
        }

        VariantLookup::None
    }

    fn lookup_direct_detailed(
        &self,
        group: &str,
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
    ) -> CandidateSelection<'_> {
        self.lookup_direct_detailed_filtered(group, skeleton, mod_numbers, trade_category, |_| true)
    }

    fn lookup_direct_detailed_filtered<F>(
        &self,
        group: &str,
        skeleton: &str,
        mod_numbers: &[f64],
        trade_category: &str,
        predicate: F,
    ) -> CandidateSelection<'_>
    where
        F: Fn(&CompiledStat) -> bool,
    {
        self.lookup_direct_detailed_custom(group, skeleton, trade_category, |s| {
            predicate(s) && slot_arity_and_literals_match(s, mod_numbers)
        })
    }

    fn lookup_direct_detailed_custom<F>(
        &self,
        group: &str,
        skeleton: &str,
        trade_category: &str,
        matcher: F,
    ) -> CandidateSelection<'_>
    where
        F: Fn(&CompiledStat) -> bool,
    {
        let key = (group.to_string(), skeleton.to_string());
        let Some(indices) = self.by_group_skeleton.get(&key).or_else(|| {
            let collapsed = skeleton.replace('\n', " ");
            self.by_group_collapsed
                .get(&(group.to_string(), collapsed))
        }) else {
            return CandidateSelection::None;
        };
        self.select_best_candidate_custom(indices, skeleton, trade_category, matcher)
    }

    fn select_best_candidate_custom<F>(
        &self,
        indices: &[usize],
        skeleton: &str,
        trade_category: &str,
        matcher: F,
    ) -> CandidateSelection<'_>
    where
        F: Fn(&CompiledStat) -> bool,
    {
        let mut dedup_by_id: HashMap<&str, usize> = HashMap::new();
        for &i in indices {
            if !matcher(&self.stats[i]) {
                continue;
            }
            dedup_by_id.entry(self.stats[i].id.as_str()).or_insert(i);
        }
        let valid: Vec<usize> = dedup_by_id.into_values().collect();
        if valid.is_empty() {
            return CandidateSelection::None;
        }
        if valid.len() == 1 {
            return CandidateSelection::Unique(&self.stats[valid[0]]);
        }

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
            return CandidateSelection::Unique(&self.stats[top_literal[0]]);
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
                return CandidateSelection::Unique(&self.stats[matching_scope[0]]);
            }
            if let Some(chosen) = disambiguate_unlabelled_duplicate_stat(
                &self.stats,
                &matching_scope,
                skeleton,
                trade_category,
            ) {
                return CandidateSelection::Unique(chosen);
            }
            return CandidateSelection::Ambiguous(build_sorted_alternatives(
                &self.stats,
                &matching_scope,
            ));
        }
        if let Some(chosen) = disambiguate_unlabelled_duplicate_stat(
            &self.stats,
            &top_literal,
            skeleton,
            trade_category,
        ) {
            return CandidateSelection::Unique(chosen);
        }
        CandidateSelection::Ambiguous(build_sorted_alternatives(&self.stats, &top_literal))
    }
}

enum VariantMatchKind {
    Direct,
    SingularArticleCount { token_idx: usize, value: f64 },
    SynthesizedOne { insert_idx: usize },
}

enum VariantLookup<'a> {
    Unique(&'a CompiledStat, bool, VariantMatchKind),
    Ambiguous(Vec<StatAlternativeMatch>),
    None,
}

fn roll_target(stat: &CompiledStat) -> Option<RollTarget> {
    let mut slots = stat.placeholder_slots.iter().enumerate()
        .filter_map(|(i, variable)| variable.then_some(i));
    let first = slots.next()?;
    let last = slots.next().unwrap_or(first);
    if slots.next().is_some() || (first != last && !stat.is_single_numeric_range) {
        return None;
    }
    Some(RollTarget {
        kind: if first == last { RollKind::Single } else { RollKind::Midpoint },
        first_token: first.try_into().ok()?,
        last_token: last.try_into().ok()?,
    })
}

fn build_sorted_alternatives(
    stats: &[CompiledStat],
    indices: &[usize],
) -> Vec<StatAlternativeMatch> {
    let mut alts: Vec<StatAlternativeMatch> = indices
        .iter()
        .filter_map(|&i| stats.get(i))
        .map(|s| StatAlternativeMatch {
            group: s.group.clone(),
            value_capability: s.value_capability,
            options: s.options.clone(),
            stat_id: s.id.clone(),
            stat_text: s.text.clone(),
            scope: s.scope.label().to_string(),
            roll_target: roll_target(s),
        })
        .collect();
    alts.sort_by(|a, b| a.stat_id.cmp(&b.stat_id));
    alts.dedup_by(|a, b| a.stat_id == b.stat_id);
    alts
}

fn apply_match_outcome_to_mod(m: &mut ParsedItemMod, outcome: StatMatchOutcome) {
    match outcome {
        StatMatchOutcome::Matched(hit) => {
            m.roll_target = hit.roll_target;
            m.values = hit.values;
            m.primary_value = hit.primary_value;
            m.stat_id = Some(hit.stat_id);
            m.matched_group = Some(hit.matched_group);
            m.match_provenance = hit.match_provenance;
            m.explicit_stat_id = hit.explicit_stat_id;
            m.stat_text = Some(hit.stat_text);
            m.negated = hit.negated;
            m.value_capability = hit.value_capability;
            m.captured_text = hit.captured_text;
            m.ambiguous_matches.clear();
            m.stat_options = hit.stat_options;
        }
        StatMatchOutcome::Ambiguous(alts) => {
            m.stat_id = None;
            m.matched_group = None;
            m.match_provenance = StatMatchProvenance::Unresolved;
            m.explicit_stat_id = None;
            m.stat_text = None;
            m.ambiguous_matches = alts;
        }
        StatMatchOutcome::Unmatched => {
            m.matched_group = None;
            m.match_provenance = StatMatchProvenance::Unresolved;
        }
    }
}

fn collapse_ws_preserve_case(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collapse_ws_lower(s: &str) -> String {
    collapse_ws_preserve_case(s).to_lowercase()
}

fn is_valid_text_capture(captured: &str) -> bool {
    let trimmed = captured.trim();
    if trimmed.is_empty() {
        return false;
    }
    let char_len = trimmed.chars().count();
    if char_len > MAX_TEXT_CAPTURE_CHARS {
        return false;
    }
    if trimmed.contains("--------") {
        return false;
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '[' | ']' | '{' | '}'))
    {
        return false;
    }
    trimmed.chars().any(char::is_alphabetic)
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

fn slot_arity_and_literals_match(stat: &CompiledStat, mod_numbers: &[f64]) -> bool {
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

fn is_countable_literal_one_position(skeleton: &str, target_slot: usize) -> bool {
    let bytes = skeleton.as_bytes();
    let mut slot = 0usize;
    for (pos, ch) in skeleton.char_indices() {
        if ch != '#' {
            continue;
        }
        if slot == target_slot {
            if bytes.get(pos + 1) != Some(&b' ') {
                return false;
            }
            if leading_ascii_lower_word(&skeleton[pos + 2..]).is_none() {
                return false;
            }
            let before = skeleton[..pos].trim_end();
            if let Some(prev_word) = before.rsplit(|c: char| !c.is_ascii_alphanumeric()).next() {
                if matches!(
                    prev_word,
                    "is" | "are" | "was" | "were" | "per" | "to" | "of" | "than"
                ) {
                    return false;
                }
            }
            return true;
        }
        slot += 1;
    }
    false
}

fn singular_literal_one_matches_slot(
    stat: &CompiledStat,
    mod_numbers: &[f64],
    target_slot: usize,
) -> bool {
    if stat.is_text_capture
        || !stat.options.is_empty()
        || mod_numbers.len() != stat.placeholder_slots.len()
        || stat.placeholder_slots.is_empty()
        || !stat.placeholder_slots.iter().all(|&p| !p)
    {
        return false;
    }
    let mut matched_target = false;
    for &(slot_idx, expected) in &stat.literal_numbers {
        let Some(&actual) = mod_numbers.get(slot_idx) else {
            return false;
        };
        if slot_idx == target_slot {
            if (expected - 1.0).abs() > 1e-6 || !actual.is_finite() || actual <= 0.0 {
                return false;
            }
            matched_target = true;
        } else if (actual - expected).abs() > 1e-6 {
            return false;
        }
    }
    matched_target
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
/// - `skeleton`: Unicode lowercase canonical string where both `#` placeholders and literal digits become `#`
/// - `placeholder_slots`: `true` for `#` placeholder slots, `false` for fixed literal digits
/// - `literal_numbers`: `(slot_index, value)` pairs for strict verification on match
/// - `is_single_numeric_range`: `true` ONLY when there are exactly 2 `#` placeholder slots
///   separated directly by `" to "`, `"% to "`, `" - "`, or `"% - "` (never prose `"to deal"`).
fn compile_template_skeleton_detailed(
    template: &str,
) -> (String, Vec<bool>, Vec<(usize, f64)>, bool) {
    let clean = strip_unscalable_marker(template).replace('−', "-");
    let mut out = String::with_capacity(clean.len());
    let mut placeholder_slots = Vec::new();
    let mut literal_numbers = Vec::new();
    let mut placeholder_byte_positions: Vec<usize> = Vec::new();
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
            if !last_was_space && !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
                last_was_space = true;
            }
            i += 1;
            continue;
        }
        if (ch == '+' || ch == '-') && i + 1 < chars.len() && chars[i + 1] == '#' {
            i += 1;
            continue;
        }
        if ch == '#' {
            placeholder_slots.push(true);
            placeholder_byte_positions.push(out.len());
            out.push('#');
            last_was_space = false;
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
                    let slot_idx = placeholder_slots.len();
                    placeholder_slots.push(false);
                    literal_numbers.push((slot_idx, val));
                    out.push('#');
                    last_was_space = false;
                    continue;
                }
            }
            for c in token.chars() {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
            last_was_space = false;
            continue;
        }

        for lc in ch.to_lowercase() {
            out.push(lc);
        }
        last_was_space = false;
        i += 1;
    }

    let is_single_numeric_range = if placeholder_byte_positions.len() == 2 {
        let between = &out[placeholder_byte_positions[0] + 1..placeholder_byte_positions[1]];
        matches!(between, " to " | "% to " | " - " | "% - ")
    } else {
        false
    };

    (
        out.trim().to_string(),
        placeholder_slots,
        literal_numbers,
        is_single_numeric_range,
    )
}

/// Converts a `trade2/data/stats` template into its canonical `#` skeleton.
#[allow(dead_code)]
pub fn canonical_template_skeleton(template: &str) -> String {
    compile_template_skeleton_detailed(template).0
}

/// Converts a concrete clipboard mod line into the exact same canonical `#` skeleton as
/// `compile_template_skeleton`, returning every numeric token in exact slot order.
fn compile_mod_skeleton_and_numbers_locale(
    mod_text: &str,
    decimal_comma: bool,
) -> (String, Vec<f64>) {
    let clean = normalize_numeric_token(&strip_unscalable_marker(mod_text), decimal_comma);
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
            if !last_was_space && !out.is_empty() && !out.ends_with('\n') {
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
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
            last_was_space = false;
            continue;
        }

        for lc in ch.to_lowercase() {
            out.push(lc);
        }
        last_was_space = false;
        i += 1;
    }

    (out.trim().to_string(), numbers)
}

#[allow(dead_code)]
pub fn canonical_mod_skeleton(mod_text: &str) -> String {
    compile_mod_skeleton_and_numbers_locale(mod_text, false).0
}

fn strip_trailing_empty_parens(text: &str) -> Option<&str> {
    let trimmed = text.trim_end();
    for suffix in ["()", "( )", "（）"] {
        if let Some(before) = trimmed.strip_suffix(suffix) {
            let clean = before.trim_end();
            if !clean.is_empty() {
                return Some(clean);
            }
        }
    }
    None
}

fn split_proven_inline_reminder(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    let (open_ch, close_ch) = if trimmed.ends_with(')') {
        ('(', ')')
    } else if trimmed.ends_with('）') {
        ('（', '）')
    } else {
        return None;
    };
    let mut depth = 0i32;
    let mut open_idx = None;
    for (idx, ch) in trimmed.char_indices().rev() {
        if ch == close_ch {
            depth += 1;
        } else if ch == open_ch {
            depth -= 1;
            if depth == 0 {
                open_idx = Some(idx);
                break;
            }
        }
    }
    let start = open_idx?;
    if start == 0 {
        return None;
    }
    let prefix = trimmed[..start].trim_end();
    if prefix.is_empty() {
        return None;
    }
    let inside = trimmed[start + open_ch.len_utf8()..trimmed.len() - close_ch.len_utf8()].trim();
    // Require genuine explanatory prose (at least 3 words or sentence punctuation) and never strip
    // known scopes `(Local)` / `(Gold Piles)` or roll ranges `(10-20)`.
    let low_in = inside.to_ascii_lowercase();
    if matches!(
        low_in.as_str(),
        "local"
            | "global"
            | "jewel"
            | "tablets"
            | "flask"
            | "charm"
            | "weapons"
            | "armour"
            | "jewellery"
            | "gold piles"
    ) {
        return None;
    }
    let word_count = inside.split_whitespace().count();
    let has_prose_punct = inside.contains('.') || inside.contains(',') || inside.contains(':');
    if word_count >= 3 || (word_count >= 2 && has_prose_punct) {
        Some(prefix)
    } else {
        None
    }
}

fn replace_word_once(text: &str, from: &str, to: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = text[search_from..].find(from) {
        let pos = search_from + rel;
        let end = pos + from.len();
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return Some(format!("{}{to}{}", &text[..pos], &text[end..]));
        }
        search_from = pos + 1;
    }
    None
}

fn flip_polarity_skeleton(skeleton: &str) -> Option<String> {
    const PAIRS: [(&str, &str); 10] = [
        ("reduced", "increased"),
        ("increased", "reduced"),
        ("less", "more"),
        ("more", "less"),
        ("slower", "faster"),
        ("faster", "slower"),
        ("later", "sooner"),
        ("sooner", "later"),
        ("shorter", "longer"),
        ("longer", "shorter"),
    ];
    for (from, to) in PAIRS {
        if let Some(flipped) = replace_word_once(skeleton, from, to) {
            return Some(flipped);
        }
    }
    None
}

fn leading_ascii_lower_word(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut end = 0usize;
    while end < bytes.len() && bytes[end].is_ascii_lowercase() {
        end += 1;
    }
    if end >= 3 {
        Some(&s[..end])
    } else {
        None
    }
}

fn is_countable_article_head(word: &str) -> bool {
    !matches!(
        word,
        "additional"
            | "extra"
            | "to"
            | "of"
            | "or"
            | "and"
            | "per"
            | "for"
            | "in"
            | "at"
            | "on"
            | "by"
            | "with"
            | "from"
            | "over"
            | "out"
            | "into"
            | "more"
            | "less"
            | "increased"
            | "reduced"
            | "faster"
            | "slower"
            | "sooner"
            | "later"
            | "shorter"
            | "longer"
            | "second"
            | "seconds"
            | "metre"
            | "metres"
            | "meter"
            | "meters"
            | "level"
            | "levels"
    )
}

fn push_word_inflections(
    prefix: &str,
    word: &str,
    suffix: &str,
    push: &mut dyn FnMut(String),
) {
    if word.len() < 3 {
        return;
    }
    let mut emit_with_verb_agreement = |form: String, to_singular: bool| {
        if to_singular {
            if let Some(rest) = suffix.strip_prefix(" are ") {
                push(format!("{prefix}{form} is {rest}"));
            } else if let Some(rest) = suffix.strip_prefix(" were ") {
                push(format!("{prefix}{form} was {rest}"));
            }
        } else if let Some(rest) = suffix.strip_prefix(" is ") {
            push(format!("{prefix}{form} are {rest}"));
        } else if let Some(rest) = suffix.strip_prefix(" was ") {
            push(format!("{prefix}{form} were {rest}"));
        }
        push(format!("{prefix}{form}{suffix}"));
    };

    if word.ends_with("ies") && word.len() > 4 {
        emit_with_verb_agreement(format!("{}y", &word[..word.len() - 3]), true);
    } else if word.ends_with("shes")
        || word.ends_with("ches")
        || word.ends_with("sses")
        || word.ends_with("xes")
        || word.ends_with("zes")
    {
        emit_with_verb_agreement(word[..word.len() - 2].to_string(), true);
        emit_with_verb_agreement(word[..word.len() - 1].to_string(), true);
    } else if word.ends_with('s') && !word.ends_with("ss") {
        emit_with_verb_agreement(word[..word.len() - 1].to_string(), true);
    } else if word.ends_with("sh")
        || word.ends_with("ch")
        || word.ends_with("ss")
        || word.ends_with('x')
        || word.ends_with('z')
    {
        emit_with_verb_agreement(format!("{word}es"), false);
    } else if word.ends_with('y')
        && !matches!(
            word.as_bytes()[word.len() - 2],
            b'a' | b'e' | b'i' | b'o' | b'u'
        )
    {
        emit_with_verb_agreement(format!("{}ies", &word[..word.len() - 1]), false);
    } else {
        emit_with_verb_agreement(format!("{word}s"), false);
    }
}

fn word_inflection_variants_from(skeleton: &str, start_pos: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |cand: String| {
        if cand != skeleton && seen.insert(cand.clone()) {
            out.push(cand);
        }
    };
    let bytes = skeleton.as_bytes();
    let mut cur = start_pos;
    for _ in 0..4 {
        if cur >= bytes.len() {
            break;
        }
        let mut end = cur;
        while end < bytes.len() && bytes[end].is_ascii_lowercase() {
            end += 1;
        }
        if end == cur {
            break;
        }
        push_word_inflections(
            &skeleton[..cur],
            &skeleton[cur..end],
            &skeleton[end..],
            &mut push_unique,
        );
        if end < bytes.len() && bytes[end] == b' ' {
            cur = end + 1;
        } else {
            break;
        }
    }
    out
}

fn map_area_variants(skeleton: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |cand: String| {
        if cand != skeleton && seen.insert(cand.clone()) {
            out.push(cand);
        }
    };

    // Safely swap `Map` <-> `Area` in Tablet/Waystone templates without corrupting
    // `Area of Effect`, `Area Damage`, `Area Penalties`, `Map Boss`, or `Trial Map`.
    if let Some(rest) = skeleton.strip_prefix("map contains ") {
        push_unique(format!("area contains {rest}"));
    } else if let Some(rest) = skeleton.strip_prefix("map has ") {
        push_unique(format!("area has {rest}"));
    } else if let Some(rest) = skeleton.strip_prefix("map is ") {
        push_unique(format!("area is {rest}"));
    } else if let Some(rest) = skeleton.strip_prefix("area contains ") {
        push_unique(format!("map contains {rest}"));
    } else if let Some(rest) = skeleton.strip_prefix("area has ") {
        push_unique(format!("map has {rest}"));
    } else if let Some(rest) = skeleton.strip_prefix("area is ") {
        push_unique(format!("map is {rest}"));
    }

    let bytes = skeleton.as_bytes();
    for (from, replacements) in [
        (" in map", &[" in area", " in this area"][..]),
        (" in this area", &[" in map"][..]),
        (" in area", &[" in map"][..]),
    ] {
        let mut search_from = 0usize;
        while let Some(rel) = skeleton[search_from..].find(from) {
            let pos = search_from + rel;
            let end = pos + from.len();
            let tail = &skeleton[end..];
            let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
            let blocked_phrase = tail.starts_with(" of ")
                || tail.starts_with(" damage")
                || tail.starts_with(" boss")
                || tail.starts_with(" device");
            if right_ok && !blocked_phrase {
                for rep in replacements {
                    push_unique(format!("{}{rep}{tail}", &skeleton[..pos]));
                }
            }
            search_from = pos + 1;
        }
    }

    out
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

    // Generic singular/plural flip on up to 4 words following `# ` (handles `-s`, `-es`, `-ies`,
    // multi-word phrases like `# additional bloodbound rogue exiles`, and `is`/`are` agreement).
    let mut search_from = 0usize;
    while let Some(rel) = skeleton[search_from..].find("# ") {
        let w1_start = search_from + rel + 2;
        for cand in word_inflection_variants_from(skeleton, w1_start) {
            push_unique(cand);
        }
        search_from = w1_start;
    }

    out
}

/// Derives a scalar strictly from ONE placeholder roll OR a proven single adjacent numeric range
/// (`# to #`, `#% to #%`, `# - #`, `#% - #%`). Never averages independent slots separated by prose
/// (e.g. `"remove #% ... to deal #% more"` or 3-slot / 2-range stats).
fn finalize_matched_values_strict(
    placeholder_values: &[f64],
    is_single_numeric_range: bool,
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
        [a, b] if is_single_numeric_range => Some(((a + b) * 50.0).round() / 100.0),
        _ => None,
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
