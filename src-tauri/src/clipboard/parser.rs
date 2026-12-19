use serde::{Deserialize, Serialize};

use crate::clipboard::{infer_item_category, normalize_rarity, RichItemMetadata};
use crate::error::{AppError, AppResult};

/// Optional lookup interface passed into the parser by `trade::static_data::TradeItemsIndex`
/// so Magic base types and missing `Item Class:` headers resolve against live `trade2/data/items`.
pub trait ItemBaseResolver {
    fn resolve_base(&self, base_type: &str) -> Option<ResolvedBaseInfo>;
    fn extract_magic_base(&self, full_name: &str) -> Option<ResolvedBaseInfo>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBaseInfo {
    pub base_type: String,
    pub item_class: String,
    pub trade_category: String,
    pub ui_category: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeaponCombatStats {
    pub physical_dps: f64,
    pub elemental_dps: f64,
    pub chaos_dps: f64,
    pub total_dps: f64,
    pub attacks_per_second: f64,
    pub crit_chance: Option<f64>,
    pub reload_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_dps_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_dps_q20: Option<f64>,
    #[serde(default)]
    pub q20_applied: bool,
}

impl WeaponCombatStats {
    pub fn effective_physical_dps(&self) -> f64 {
        self.physical_dps_q20.unwrap_or(self.physical_dps)
    }

    pub fn effective_total_dps(&self) -> f64 {
        self.total_dps_q20.unwrap_or(self.total_dps)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DefenseStats {
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    pub runic_ward: Option<f64>,
    pub block_chance: Option<f64>,
    pub spirit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armour_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evasion_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy_shield_q20: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runic_ward_q20: Option<f64>,
    #[serde(default)]
    pub q20_applied: bool,
}

impl DefenseStats {
    pub fn effective_armour(&self) -> Option<f64> {
        self.armour_q20.or(self.armour)
    }

    pub fn effective_evasion(&self) -> Option<f64> {
        self.evasion_q20.or(self.evasion)
    }

    pub fn effective_energy_shield(&self) -> Option<f64> {
        self.energy_shield_q20.or(self.energy_shield)
    }

    pub fn effective_runic_ward(&self) -> Option<f64> {
        self.runic_ward_q20.or(self.runic_ward)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneStats {
    pub tier: Option<u32>,
    pub revives: Option<u32>,
    pub item_rarity: Option<f64>,
    pub pack_size: Option<f64>,
    pub waystone_drop_chance: Option<f64>,
    pub magic_monsters: Option<f64>,
    pub rare_monsters: Option<f64>,
    pub remaining_uses: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModRollRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedItemMod {
    /// Stable UI key within the item (`m0`, `m1`, ...).
    pub key: String,
    /// Canonical modifier text with `(tag)` and `Ctrl+Alt+C` inline `(min-max)` ranges stripped.
    pub text: String,
    /// Raw line as copied (excluding trailing tag).
    pub raw_text: String,
    /// PoE 2 group: `"implicit" | "explicit" | "enchant" | "rune" | "fractured" | "desecrated" | "crafted" | "skill"`.
    pub group: String,
    /// True when the line is a `Bonded: ... (rune)` augment modifier.
    pub is_bonded: bool,
    /// True when PoE 2 tagged the modifier with `— Unscalable Value`.
    #[serde(default)]
    pub unscalable: bool,
    /// Optional `Ctrl+Alt+C` affix kind: `"Prefix" | "Suffix"`.
    pub affix_kind: Option<String>,
    /// Optional `Ctrl+Alt+C` or `poe2_mod_levels.json` tier number (`Tier: 1` -> `Some(1)`).
    pub tier: Option<u32>,
    /// Optional total tiers in this modifier family (`Tier 1 of 9`).
    #[serde(default)]
    pub max_tier: Option<u32>,
    /// Optional required Item Level (`Mod Level`) parsed from `Ctrl+Alt+C` or `poe2_mod_levels.json`.
    #[serde(default)]
    pub mod_level: Option<u32>,
    /// Optional `Ctrl+Alt+C` or `poe2_mod_levels.json` affix display name (`"Merciless"`).
    pub mod_name: Option<String>,
    /// Optional `Ctrl+Alt+C` mod tags (`["Damage", "Physical", "Attack"]`).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Extracted numeric values in order of appearance.
    #[serde(default)]
    pub values: Vec<f64>,
    /// Primary numeric value for trade search filtering (midpoint for `Adds A to B`, single value otherwise).
    pub primary_value: Option<f64>,
    /// Optional `Ctrl+Alt+C` or `poe2_mod_levels.json` roll ranges `(min, max)`.
    #[serde(default)]
    pub roll_ranges: Vec<ModRollRange>,
    /// Optional roll percentile (`0.0..=100.0`) within the resolved tier range.
    #[serde(default)]
    pub roll_percentile: Option<f64>,
    /// Matched official PoE 2 `trade2/data/stats` ID (populated by `StatMatcher`).
    pub stat_id: Option<String>,
    /// Optional explicit-group equivalent ID for fractured/desecrated/crafted mods so users can toggle exact vs any.
    pub explicit_stat_id: Option<String>,
    /// Matched official stat template text.
    pub stat_text: Option<String>,
    /// True if polarity was inverted (e.g. `reduced` matched against an `increased` template).
    pub negated: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedPoe2Item {
    pub raw_text: String,
    pub item_class: String,
    pub trade_category: Option<String>,
    pub rarity: String,
    pub name: String,
    pub base_type: String,
    pub category: String,
    pub stack_size: i64,
    pub max_stack_size: Option<i64>,
    pub item_level: Option<i32>,
    #[serde(default)]
    pub requires_level: Option<i32>,
    pub area_level: Option<i32>,
    pub quality: Option<i32>,
    pub quality_type: Option<String>,
    pub sockets: Option<u32>,
    /// Deduplicated count of replaceable socketed Runes / Soul Cores / Idols (from `(rune)` / `Bonded:` lines).
    #[serde(default)]
    pub socketed_rune_count: u32,
    /// Count of `Bonded:` rune lines detected on the item.
    #[serde(default)]
    pub bonded_rune_count: u32,
    /// Open (unsocketed) augment sockets (`sockets - socketed_rune_count`).
    #[serde(default)]
    pub open_augment_sockets: Option<u32>,
    pub gem_level: Option<u32>,
    pub gem_sockets: Option<u32>,
    pub corrupted: bool,
    pub twice_corrupted: bool,
    pub unidentified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unidentified_tier: Option<u32>,
    pub mirrored: bool,
    pub limited_to: Option<u32>,
    pub radius: Option<String>,
    pub weapon_stats: Option<WeaponCombatStats>,
    pub defense_stats: Option<DefenseStats>,
    pub waystone_stats: Option<WaystoneStats>,
    #[serde(default)]
    pub granted_skills: Vec<String>,
    #[serde(default)]
    pub properties: Vec<String>,
    #[serde(default)]
    pub requirements: Vec<String>,
    #[serde(default)]
    pub mods: Vec<ParsedItemMod>,
    #[serde(default)]
    pub flavour_text: Vec<String>,
    pub note: Option<String>,
    pub rich_meta: RichItemMetadata,
}

#[derive(Debug, Clone, Default)]
struct PendingAdvancedHeader {
    affix_kind: Option<String>,
    mod_name: Option<String>,
    tier: Option<u32>,
    mod_level: Option<u32>,
    tags: Vec<String>,
    header_group: Option<String>,
}

/// Parses both standard `Ctrl+C` and advanced `Ctrl+Alt+C` PoE 2 clipboard item descriptions.
/// Normalizes `\r\n` -> `\n` at entry and supports items with or without an `Item Class:` header.
pub fn parse_full_poe2_item(
    raw: &str,
    resolver: Option<&dyn ItemBaseResolver>,
) -> AppResult<ParsedPoe2Item> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput(
            "Clipboard text is empty. Hover an item in PoE 2 and copy it first.".to_string(),
        ));
    }

    let sections = split_item_sections(trimmed);
    if sections.is_empty() {
        return Err(AppError::InvalidInput(
            "Could not detect a Path of Exile 2 item in clipboard text.".to_string(),
        ));
    }

    let header = &sections[0];
    let mut item_class = String::new();
    let mut rarity = String::new();
    let mut header_names: Vec<&str> = Vec::new();

    for line in header {
        if let Some(rest) = line.strip_prefix("Item Class:") {
            item_class = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("Rarity:") {
            rarity = normalize_rarity(rest.trim());
        } else {
            header_names.push(line);
        }
    }

    if rarity.is_empty() && item_class.is_empty() {
        return Err(AppError::InvalidInput(
            "Clipboard text does not appear to be a Path of Exile 2 item (missing Item Class / Rarity)."
                .to_string(),
        ));
    }

    if rarity.is_empty() {
        rarity = if item_class.to_ascii_lowercase().contains("currency") {
            "Currency".to_string()
        } else if item_class.to_ascii_lowercase().contains("gem") {
            "Gem".to_string()
        } else {
            "Normal".to_string()
        };
    }

    let single_header_line = header_names.len() == 1;
    let (name, mut base_type) = match header_names.as_slice() {
        [] => ("Unknown Item".to_string(), String::new()),
        [single] => {
            let s = (*single).trim().to_string();
            if rarity.eq_ignore_ascii_case("Magic") {
                let extracted = extract_magic_base_type(&s, resolver);
                (s, extracted)
            } else if rarity.eq_ignore_ascii_case("Normal") {
                let cleaned = extract_normal_base_type(&s, resolver);
                (s, cleaned)
            } else {
                (s.clone(), s)
            }
        }
        [first, second, ..] => ((*first).trim().to_string(), (*second).trim().to_string()),
    };

    // Resolve trade_category & missing item_class from live trade2/data/items or curated fallbacks
    let resolved_base = resolver
        .and_then(|r| r.resolve_base(&base_type))
        .or_else(|| {
            if rarity.eq_ignore_ascii_case("Magic") {
                resolver.and_then(|r| r.extract_magic_base(&name))
            } else {
                None
            }
        });

    if let Some(ref rb) = resolved_base {
        if rarity.eq_ignore_ascii_case("Magic") && !rb.base_type.is_empty() {
            base_type = rb.base_type.clone();
        }
        if item_class.is_empty() && !rb.item_class.is_empty() {
            item_class = rb.item_class.clone();
        }
    }

    let inferred_tc = infer_trade_category(&item_class, &rarity, &name, &base_type);
    let resolved_tc = resolved_base.as_ref().map(|rb| rb.trade_category.clone());
    let mut trade_category =
        pick_more_specific_trade_category(inferred_tc, resolved_tc, !item_class.trim().is_empty());

    if item_class.is_empty() {
        if let Some(ref tc) = trade_category {
            item_class = item_class_from_trade_category(tc).to_string();
        }
    }

    let ui_category = if rarity.eq_ignore_ascii_case("Unique") {
        "Uniques".to_string()
    } else if let Some(ref rb) = resolved_base {
        rb.ui_category.clone()
    } else {
        let inferred = infer_item_category(&item_class, &rarity, &name, &base_type);
        if inferred != "Other" {
            inferred
        } else if let Some(ref tc) = trade_category {
            ui_category_from_trade_category(tc).to_string()
        } else {
            inferred
        }
    };

    let mut item = ParsedPoe2Item {
        raw_text: trimmed.to_string(),
        item_class: item_class.clone(),
        trade_category: trade_category.clone(),
        rarity: rarity.clone(),
        name: name.clone(),
        base_type: base_type.clone(),
        category: ui_category,
        stack_size: 1,
        ..Default::default()
    };

    // Temporary accumulators for combat/defense/waystone math
    let mut phys_ranges: Vec<(f64, f64)> = Vec::new();
    let mut ele_ranges: Vec<(f64, f64)> = Vec::new();
    let mut chaos_ranges: Vec<(f64, f64)> = Vec::new();
    let mut aps: Option<f64> = None;
    let mut crit_chance: Option<f64> = None;
    let mut reload_time: Option<f64> = None;
    let mut defense = DefenseStats::default();
    let mut waystone = WaystoneStats::default();

    let mut seen_explicit_mod_section = false;

    for section in sections.iter().skip(1) {
        if section.is_empty() {
            continue;
        }

        // 1. Single-line status flags
        if section.len() == 1 {
            let line = section[0];
            if line.eq_ignore_ascii_case("Corrupted") {
                item.corrupted = true;
                continue;
            }
            if line.eq_ignore_ascii_case("Twice Corrupted") {
                item.corrupted = true;
                item.twice_corrupted = true;
                continue;
            }
            if let Some(tier_opt) = parse_unidentified_line(line) {
                item.unidentified = true;
                if let Some(t) = tier_opt {
                    item.unidentified_tier = Some(t);
                }
                if !item.properties.iter().any(|p| p.eq_ignore_ascii_case(line)) {
                    item.properties.push(line.to_string());
                }
                continue;
            }
            if line.eq_ignore_ascii_case("Mirrored") {
                item.mirrored = true;
                item.properties.push("Mirrored".to_string());
                continue;
            }
            if line.eq_ignore_ascii_case("Fractured Item") || line.eq_ignore_ascii_case("Sanctified") {
                item.properties.push(line.to_string());
                continue;
            }
            if let Some(rest) = line.strip_prefix("Note:") {
                item.note = Some(rest.trim().to_string());
                continue;
            }
            if let Some(rest) = line.strip_prefix("Item Level:") {
                if let Ok(ilvl) = parse_leading_i32(rest) {
                    item.item_level = Some(ilvl);
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("Area Level:") {
                if let Ok(alvl) = parse_leading_i32(rest) {
                    item.area_level = Some(alvl);
                }
                item.properties.push(line.to_string());
                continue;
            }
            if let Some(rest) = line.strip_prefix("Sockets:") {
                let count = count_poe2_sockets(rest);
                if count > 0 {
                    if item.rarity.eq_ignore_ascii_case("Gem") {
                        item.gem_sockets.get_or_insert(count);
                    } else {
                        item.sockets = Some(count);
                    }
                }
                item.properties.push(line.to_string());
                continue;
            }
        }

        // 2. Requirements section (both PoE 2 single-line "Requires: Level 70, 41 Str, 115 Dex"
        //    and multi-line "Requirements:\nLevel: 64\nStr: 41")
        if section[0].starts_with("Requirements:") {
            for req in section.iter().skip(1) {
                if item.requires_level.is_none() {
                    if let Some(lvl) = extract_requires_level_token(req) {
                        item.requires_level = Some(lvl);
                    }
                }
                item.requirements.push((*req).to_string());
            }
            continue;
        }
        if section.len() == 1 && section[0].starts_with("Requires:") {
            if let Some(rest) = section[0].strip_prefix("Requires:") {
                for part in rest.split(',') {
                    let clean = part.trim();
                    if !clean.is_empty() {
                        if item.requires_level.is_none() {
                            if let Some(lvl) = extract_requires_level_token(clean) {
                                item.requires_level = Some(lvl);
                            }
                        }
                        item.requirements.push(clean.to_string());
                    }
                }
            }
            continue;
        }

        // 3. Grants Skill section (e.g. "Grants Skill: Spear Throw" / "Grants Skill: Level 18 Purity of Fire")
        if section.iter().all(|l| l.starts_with("Grants Skill:")) {
            for line in section {
                item.granted_skills.push((*line).to_string());
                item.properties.push((*line).to_string());
                let vals = extract_numbers(line);
                item.mods.push(ParsedItemMod {
                    key: format!("m{}", item.mods.len()),
                    text: (*line).to_string(),
                    raw_text: (*line).to_string(),
                    group: "skill".to_string(),
                    values: vals.clone(),
                    primary_value: vals.first().copied(),
                    ..Default::default()
                });
            }
            continue;
        }

        // 4. Instructional description lines on Currency / Gems / Waystones / Tablets
        if is_instructional_section(section) {
            continue;
        }

        // 5. Property blocks (Weapons, Armours, Waystones, Tablets, Flasks, Charms, Jewels, Gems, Stacks)
        if is_property_section(section, &item.rarity) {
            for line in section {
                if let Some(rest) = line.strip_prefix("Stack Size:") {
                    let (cur, max) = parse_stack_size(rest.trim());
                    item.stack_size = cur;
                    item.max_stack_size = max;
                } else if let Some((q_type, q_val)) = parse_quality_line(line) {
                    item.quality = Some(q_val);
                    if q_type.is_some() {
                        item.quality_type = q_type;
                    }
                } else if let Some(rest) = line.strip_prefix("Item Level:") {
                    if let Ok(ilvl) = parse_leading_i32(rest) {
                        item.item_level = Some(ilvl);
                    }
                } else if let Some(rest) = line
                    .strip_prefix("Area Level:")
                    .or_else(|| line.strip_prefix("Monster Level:"))
                    .or_else(|| line.strip_prefix("Waystone Area Level:"))
                {
                    if let Ok(alvl) = parse_leading_i32(rest) {
                        item.area_level = Some(alvl);
                    }
                } else if let Some(rest) = line.strip_prefix("Sockets:") {
                    let count = count_poe2_sockets(rest);
                    if count > 0 {
                        if item.rarity.eq_ignore_ascii_case("Gem") {
                            item.gem_sockets.get_or_insert(count);
                        } else {
                            item.sockets = Some(count);
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("Level:") {
                    if let Ok(lvl) = parse_leading_i32(rest) {
                        item.gem_level = Some(lvl.max(0) as u32);
                    }
                } else if let Some(rest) = line
                    .strip_prefix("Gem Sockets:")
                    .or_else(|| line.strip_prefix("Support Gem Sockets:"))
                    .filter(|_| item.rarity.eq_ignore_ascii_case("Gem"))
                {
                    if let Ok(gs) = parse_leading_i32(rest) {
                        item.gem_sockets = Some(gs.max(0) as u32);
                    }
                } else if let Some(rest) = line.strip_prefix("Physical Damage:") {
                    phys_ranges.extend(extract_damage_ranges(rest));
                } else if let Some(rest) = line
                    .strip_prefix("Elemental Damage:")
                    .or_else(|| line.strip_prefix("Fire Damage:"))
                    .or_else(|| line.strip_prefix("Cold Damage:"))
                    .or_else(|| line.strip_prefix("Lightning Damage:"))
                {
                    ele_ranges.extend(extract_damage_ranges(rest));
                } else if let Some(rest) = line.strip_prefix("Chaos Damage:") {
                    chaos_ranges.extend(extract_damage_ranges(rest));
                } else if let Some(rest) = line.strip_prefix("Attacks per Second:") {
                    aps = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Critical Hit Chance:") {
                    crit_chance = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Reload Time:") {
                    reload_time = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Armour:") {
                    defense.armour = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Evasion Rating:") {
                    defense.evasion = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Energy Shield:") {
                    defense.energy_shield = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Runic Ward:") {
                    defense.runic_ward = parse_first_f64(rest);
                } else if let Some(rest) = strip_prefix_ignore_ascii_case(line, "Block chance:") {
                    defense.block_chance = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Spirit:") {
                    defense.spirit = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Waystone Tier:") {
                    waystone.tier = parse_leading_i32(rest).ok().map(|v| v.max(0) as u32);
                } else if let Some(rest) = line
                    .strip_prefix("Revives Available:")
                    .or_else(|| line.strip_prefix("Waystone Revives:"))
                {
                    waystone.revives = parse_leading_i32(rest).ok().map(|v| v.max(0) as u32);
                } else if let Some(rest) = line.strip_prefix("Item Rarity:") {
                    waystone.item_rarity = parse_first_f64(rest);
                } else if let Some(rest) = line
                    .strip_prefix("Monster Pack Size:")
                    .or_else(|| line.strip_prefix("Pack Size:"))
                {
                    waystone.pack_size = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Waystone Drop Chance:") {
                    waystone.waystone_drop_chance = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Magic Monsters:") {
                    waystone.magic_monsters = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Rare Monsters:") {
                    waystone.rare_monsters = parse_first_f64(rest);
                } else if let Some(rest) = line.strip_prefix("Remaining Uses:") {
                    waystone.remaining_uses = parse_leading_i32(rest).ok().map(|v| v.max(0) as u32);
                } else if let Some(rest) = line
                    .strip_prefix("Limited to:")
                    .or_else(|| line.strip_prefix("Limit:"))
                {
                    item.limited_to = parse_leading_i32(rest).ok().map(|v| v.max(0) as u32);
                } else if let Some(tier_opt) = parse_unidentified_line(line) {
                    item.unidentified = true;
                    if let Some(t) = tier_opt {
                        item.unidentified_tier = Some(t);
                    }
                } else if let Some(rest) = line.strip_prefix("Radius:") {
                    item.radius = Some(
                        rest.replace("(augmented)", "")
                            .trim()
                            .to_string(),
                    );
                }
                item.properties.push((*line).to_string());
            }
            continue;
        }

        // 5B. Currency / Socketable / Omen / Abyssal Bone / Verisium Alloy / Forgemark descriptive
        // prose blocks are NEVER Trade2 affix modifiers (keep them in flavour_text for tooltips only).
        let is_stackable_exchange_item = item.rarity.eq_ignore_ascii_case("Currency")
            || item.item_class.to_ascii_lowercase().contains("currency")
            || matches!(
                item.category.as_str(),
                "Verisium & Alloys" | "Forgemarks"
            );
        if is_stackable_exchange_item {
            let has_explicit_mod_tag = section.iter().any(|l| {
                let (pre, _) = strip_unscalable_suffix(l);
                matches!(
                    strip_known_mod_tag(&pre).1,
                    Some("implicit" | "enchant" | "rune" | "fractured" | "desecrated" | "crafted")
                )
            });
            if !has_explicit_mod_tag {
                for line in section {
                    item.flavour_text.push((*line).to_string());
                }
                continue;
            }
        }

        // 6. Unique flavour text detection (strictly poetic/quoted prose after explicit mods)
        if looks_like_unique_flavour(&item.rarity, seen_explicit_mod_section, section) {
            for line in section {
                item.flavour_text.push((*line).to_string());
            }
            continue;
        }

        // 7. Modifier section (supports both Ctrl+C and Ctrl+Alt+C advanced header blocks)
        // Propagate dedicated section group (`implicit` / `enchant` / `rune`) across untagged
        // lines of a multi-line mod in that dedicated section (e.g. PoE 2 1.0 Tablets:
        // "Adds a Kalguuran Expedition to a Map\n10 uses remaining (implicit)").
        let section_propagated_group = detect_dedicated_section_group(section);
        let mut pending_header: Option<PendingAdvancedHeader> = None;
        let mut section_had_explicit_like = false;

        for line in section {
            if let Some(adv) = parse_advanced_mod_header(line) {
                pending_header = Some(adv);
                continue;
            }
            if line.eq_ignore_ascii_case("Mirrored") {
                item.mirrored = true;
                continue;
            }
            if line.eq_ignore_ascii_case("Corrupted") {
                item.corrupted = true;
                continue;
            }
            if line.eq_ignore_ascii_case("Twice Corrupted") {
                item.corrupted = true;
                item.twice_corrupted = true;
                continue;
            }
            if let Some(tier_opt) = parse_unidentified_line(line) {
                item.unidentified = true;
                if let Some(t) = tier_opt {
                    item.unidentified_tier = Some(t);
                }
                if !item.properties.iter().any(|p| p.eq_ignore_ascii_case(line)) {
                    item.properties.push(line.to_string());
                }
                continue;
            }
            // Skip Ctrl+Alt+C helper reminder lines inside parentheses like "(Armour protects against...)"
            if line.starts_with('(') && line.ends_with(')') && line.len() > 24 {
                continue;
            }

            let (pre_clean, unscalable_a) = strip_unscalable_suffix(line);
            let (after_tag, explicit_tag_group) = strip_known_mod_tag(&pre_clean);
            let (raw_without_tag, unscalable_b) = strip_unscalable_suffix(&after_tag);
            let unscalable = unscalable_a || unscalable_b;
            let group = explicit_tag_group
                .map(str::to_string)
                .or_else(|| {
                    pending_header
                        .as_ref()
                        .and_then(|h| h.header_group.clone())
                })
                .or_else(|| section_propagated_group.map(str::to_string))
                .unwrap_or_else(|| "explicit".to_string());

            // Capture Tablet implicit "N uses remaining" into structured metadata
            if waystone.remaining_uses.is_none() {
                let low_line = raw_without_tag.to_ascii_lowercase();
                if low_line.ends_with("uses remaining") || low_line.ends_with("use remaining") {
                    if let Ok(uses) = parse_leading_i32(&raw_without_tag) {
                        if uses > 0 {
                            waystone.remaining_uses = Some(uses as u32);
                        }
                    }
                }
            }

            if matches!(
                group.as_str(),
                "explicit" | "fractured" | "desecrated" | "crafted"
            ) {
                section_had_explicit_like = true;
            }

            let is_bonded = group == "rune"
                && raw_without_tag
                    .to_ascii_lowercase()
                    .starts_with("bonded:");

            let (canonical_text, roll_ranges) = strip_inline_roll_ranges(&raw_without_tag);
            let values = extract_numbers(&canonical_text);
            let primary_value = compute_primary_value(&canonical_text, &values);

            let (affix_kind, tier, mod_level, mod_name, tags) = if let Some(ref hdr) = pending_header {
                (
                    hdr.affix_kind.clone(),
                    hdr.tier,
                    hdr.mod_level,
                    hdr.mod_name.clone(),
                    hdr.tags.clone(),
                )
            } else {
                (None, None, None, None, Vec::new())
            };

            let roll_percentile = compute_roll_percentile(&values, &roll_ranges);

            item.mods.push(ParsedItemMod {
                key: format!("m{}", item.mods.len()),
                text: canonical_text,
                raw_text: raw_without_tag,
                group,
                is_bonded,
                unscalable,
                affix_kind,
                tier,
                max_tier: None,
                mod_level,
                mod_name,
                tags,
                values,
                primary_value,
                roll_ranges,
                roll_percentile,
                stat_id: None,
                explicit_stat_id: None,
                stat_text: None,
                negated: false,
            });
        }

        if section_had_explicit_like {
            seen_explicit_mod_section = true;
        }
    }

    // Normalize unidentified items before combat/defense/rich metadata finalization:
    // - Unidentified non-Waystone items can carry a trailing `(Tier N)` on the header line
    //   (e.g. `Sapphire Ring (Tier 5)`); strip it so `base_type` stays clean for Trade2.
    // - Unidentified single-line Uniques (e.g. `Diamond`, `Heavy Belt`) keep `name` empty
    //   until disambiguated via `TradeItemsIndex::uniques_for_base_type` or the Select Item picker.
    if item.unidentified {
        if single_header_line {
            let raw_hdr = header_names[0].trim();
            if !raw_hdr.to_ascii_lowercase().contains("waystone") {
                let (clean_base, hdr_tier) = strip_trailing_item_tier(raw_hdr);
                if let Some(t) = hdr_tier {
                    if item.unidentified_tier.is_none() {
                        item.unidentified_tier = Some(t);
                    }
                }
                let final_base = if item.rarity.eq_ignore_ascii_case("Normal") {
                    extract_normal_base_type(clean_base, resolver)
                } else {
                    clean_base.to_string()
                };
                item.base_type = final_base;

                if let Some(rb) = resolver.and_then(|r| r.resolve_base(&item.base_type)) {
                    if item.item_class.is_empty() && !rb.item_class.is_empty() {
                        item.item_class = rb.item_class.clone();
                    }
                    let inferred = infer_trade_category(
                        &item.item_class,
                        &item.rarity,
                        &item.name,
                        &item.base_type,
                    );
                    trade_category = pick_more_specific_trade_category(
                        inferred,
                        Some(rb.trade_category.clone()),
                        !item.item_class.trim().is_empty(),
                    );
                    item.trade_category = trade_category.clone();
                    if !item.rarity.eq_ignore_ascii_case("Unique") {
                        item.category = rb.ui_category.clone();
                    }
                } else if trade_category.is_none() {
                    trade_category = infer_trade_category(
                        &item.item_class,
                        &item.rarity,
                        &item.name,
                        &item.base_type,
                    );
                    item.trade_category = trade_category.clone();
                }
            }
            if item.rarity.eq_ignore_ascii_case("Unique") {
                item.name.clear();
            }
        } else if !item.base_type.to_ascii_lowercase().contains("waystone") {
            let (clean_base, hdr_tier) = strip_trailing_item_tier(&item.base_type);
            if let Some(t) = hdr_tier {
                if item.unidentified_tier.is_none() {
                    item.unidentified_tier = Some(t);
                }
                item.base_type = clean_base.to_string();
            }
        }
    }

    // Finalize weapon combat math (with PoE 2 multiplicative Q20 Physical DPS projection on
    // uncorrupted, non-mirrored martial weapons with quality < 20%)
    let has_weapon_damage =
        !phys_ranges.is_empty() || !ele_ranges.is_empty() || !chaos_ranges.is_empty();
    if has_weapon_damage || aps.is_some() {
        let effective_aps = aps.unwrap_or(1.0);
        let avg_phys: f64 = phys_ranges.iter().map(|(a, b)| (a + b) * 0.5).sum();
        let avg_ele: f64 = ele_ranges.iter().map(|(a, b)| (a + b) * 0.5).sum();
        let avg_chaos: f64 = chaos_ranges.iter().map(|(a, b)| (a + b) * 0.5).sum();

        let pdps = round2(avg_phys * effective_aps);
        let edps = round2(avg_ele * effective_aps);
        let cdps = round2(avg_chaos * effective_aps);
        let total = round2(pdps + edps + cdps);

        let cur_q = item.quality.unwrap_or(0).max(0);
        let (physical_dps_q20, total_dps_q20, q20_applied) =
            if is_weapon_q20_eligible(&item, pdps) {
                let p20 = project_weapon_pdps_q20(pdps, cur_q);
                let t20 = round2(p20 + edps + cdps);
                (Some(p20), Some(t20), true)
            } else {
                (None, None, false)
            };

        item.weapon_stats = Some(WeaponCombatStats {
            physical_dps: pdps,
            elemental_dps: edps,
            chaos_dps: cdps,
            total_dps: total,
            attacks_per_second: round2(effective_aps),
            crit_chance: crit_chance.map(round2),
            reload_time: reload_time.map(round2),
            physical_dps_q20,
            total_dps_q20,
            q20_applied,
        });
    }

    // Finalize defense stats (with PoE 2 multiplicative Q20 projection on uncorrupted,
    // non-mirrored Armours/Shields/Bucklers/Foci with quality < 20%; Block & Spirit excluded)
    if defense.armour.is_some()
        || defense.evasion.is_some()
        || defense.energy_shield.is_some()
        || defense.runic_ward.is_some()
        || defense.block_chance.is_some()
        || defense.spirit.is_some()
    {
        if is_armour_q20_eligible(&item, &defense) {
            let cur_q = item.quality.unwrap_or(0).max(0);
            defense.armour_q20 = defense
                .armour
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.evasion_q20 = defense
                .evasion
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.energy_shield_q20 = defense
                .energy_shield
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.runic_ward_q20 = defense
                .runic_ward
                .filter(|v| *v > 0.0)
                .map(|v| project_armour_q20(v, cur_q));
            defense.q20_applied = defense.armour_q20.is_some()
                || defense.evasion_q20.is_some()
                || defense.energy_shield_q20.is_some()
                || defense.runic_ward_q20.is_some();
        }
        item.defense_stats = Some(defense);
    }

    // Derive PoE 2 1.0 Waystone tier from base type (`Waystone (Tier 15)`) or `Monster Level`
    // when the explicit `Waystone Tier:` property line is absent.
    let is_waystone_item = trade_category.as_deref() == Some("map.waystone")
        || item.item_class.to_ascii_lowercase().contains("waystone")
        || item.base_type.to_ascii_lowercase().contains("waystone");
    if is_waystone_item && waystone.tier.is_none() {
        if let (_, Some(t)) = strip_trailing_item_tier(&item.base_type) {
            waystone.tier = Some(t);
        } else if let Some(alvl) = item.area_level {
            if alvl >= 65 {
                waystone.tier = Some((alvl - 64).clamp(1, 16) as u32);
            }
        }
    }

    // Finalize waystone/tablet stats
    if waystone.tier.is_some()
        || waystone.revives.is_some()
        || waystone.item_rarity.is_some()
        || waystone.pack_size.is_some()
        || waystone.waystone_drop_chance.is_some()
        || waystone.remaining_uses.is_some()
    {
        if trade_category.is_none() && waystone.tier.is_some() {
            trade_category = Some("map.waystone".to_string());
            item.trade_category = trade_category.clone();
            if item.item_class.is_empty() {
                item.item_class = "Waystones".to_string();
            }
            item.category = "Waystones".to_string();
        }
        item.waystone_stats = Some(waystone);
    }

    // Compute deduplicated socketed/bonded rune counts vs total augmentable sockets
    let (socketed_runes, bonded_runes) = estimate_socketed_rune_counts(item.sockets, &item.mods);
    item.socketed_rune_count = socketed_runes;
    item.bonded_rune_count = bonded_runes;
    item.open_augment_sockets = item
        .sockets
        .map(|total| total.saturating_sub(socketed_runes));

    // Build embedded `RichItemMetadata` for PoEItemTooltip & Slice 2B compatibility
    item.rich_meta = build_rich_metadata(&item);

    Ok(item)
}

fn project_armour_q20(current_val: f64, current_quality: i32) -> f64 {
    let q = current_quality.max(0) as f64;
    (current_val * (1.20 / (1.0 + q / 100.0))).round()
}

fn project_weapon_pdps_q20(current_pdps: f64, current_quality: i32) -> f64 {
    let q = current_quality.max(0) as f64;
    round2(current_pdps * (1.20 / (1.0 + q / 100.0)))
}

fn is_armour_q20_eligible(item: &ParsedPoe2Item, defense: &DefenseStats) -> bool {
    if item.corrupted || item.twice_corrupted || item.mirrored || item.unidentified {
        return false;
    }
    if item.quality.unwrap_or(0) >= 20 {
        return false;
    }
    let has_scalable_defense = defense.armour.is_some_and(|v| v > 0.0)
        || defense.evasion.is_some_and(|v| v > 0.0)
        || defense.energy_shield.is_some_and(|v| v > 0.0)
        || defense.runic_ward.is_some_and(|v| v > 0.0);
    if !has_scalable_defense {
        return false;
    }
    let tc = item
        .trade_category
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if tc == "armour.quiver" {
        return false;
    }
    if matches!(
        tc.as_str(),
        "armour.chest"
            | "armour.helmet"
            | "armour.gloves"
            | "armour.boots"
            | "armour.shield"
            | "armour.buckler"
            | "armour.focus"
    ) {
        return true;
    }
    let cls = item.item_class.to_ascii_lowercase();
    !cls.contains("quiver")
        && (cls.contains("body armour")
            || cls.contains("helmet")
            || cls.contains("glove")
            || cls.contains("boot")
            || cls.contains("shield")
            || cls.contains("buckler")
            || cls.contains("focus")
            || cls.contains("foci"))
}

fn is_weapon_q20_eligible(item: &ParsedPoe2Item, pdps: f64) -> bool {
    if item.corrupted || item.twice_corrupted || item.mirrored || item.unidentified {
        return false;
    }
    if item.quality.unwrap_or(0) >= 20 || pdps <= 0.0 {
        return false;
    }
    let tc = item
        .trade_category
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(tc.as_str(), "weapon.wand" | "weapon.staff" | "weapon.sceptre") {
        return false;
    }
    let cls = item.item_class.to_ascii_lowercase();
    if cls.contains("wand")
        || cls.contains("sceptre")
        || (cls.contains("staves") && !cls.contains("quarter"))
    {
        return false;
    }
    tc.starts_with("weapon") || pdps > 0.0
}

fn build_rich_metadata(item: &ParsedPoe2Item) -> RichItemMetadata {
    let mut enchant_mods = Vec::new();
    let mut rune_mods = Vec::new();
    let mut implicit_mods = Vec::new();
    let mut fractured_mods = Vec::new();
    let mut explicit_mods = Vec::new();
    let mut crafted_mods = Vec::new();
    let mut desecrated_mods = Vec::new();

    for m in &item.mods {
        match m.group.as_str() {
            "enchant" => enchant_mods.push(m.text.clone()),
            "rune" => rune_mods.push(m.text.clone()),
            "implicit" => implicit_mods.push(m.text.clone()),
            "fractured" => fractured_mods.push(m.text.clone()),
            "crafted" => crafted_mods.push(m.text.clone()),
            "desecrated" => desecrated_mods.push(m.text.clone()),
            "skill" => {} // Already included in properties
            _ => explicit_mods.push(m.text.clone()),
        }
    }

    let mut props = item.properties.clone();
    if item.twice_corrupted && !props.iter().any(|p| p.eq_ignore_ascii_case("Twice Corrupted")) {
        props.push("Twice Corrupted".to_string());
    }

    RichItemMetadata {
        item_class: item.item_class.clone(),
        rarity: item.rarity.clone(),
        name: item.name.clone(),
        base_type: item.base_type.clone(),
        category: item.category.clone(),
        stack_size: item.stack_size,
        max_stack_size: item.max_stack_size,
        item_level: item.item_level,
        quality: item.quality,
        corrupted: item.corrupted,
        properties: props,
        requirements: item.requirements.clone(),
        enchant_mods,
        rune_mods,
        implicit_mods,
        fractured_mods,
        explicit_mods,
        crafted_mods,
        desecrated_mods,
        flavour_text: item.flavour_text.clone(),
        note: item.note.clone(),
    }
}

fn split_item_sections(trimmed: &str) -> Vec<Vec<&str>> {
    let mut sections: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();

    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.len() >= 4 && line.bytes().all(|b| b == b'-') {
            if !current.is_empty() {
                sections.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(line);
    }
    if !current.is_empty() {
        sections.push(current);
    }
    sections
}

/// Extracts the clean base type from a PoE 2 Magic item name (e.g.
/// `"Experimenter's Dousing Charm of the Perpetual"` -> `"Dousing Charm"`).
/// Strips PoE 2 Normal item prefixes (`"Exceptional "`, `"Superior "`) so Trade2 receives
/// the clean canonical base type (e.g. `"Exceptional Gemini Bow"` -> `"Gemini Bow"`).
pub fn extract_normal_base_type(full_name: &str, resolver: Option<&dyn ItemBaseResolver>) -> String {
    let trimmed = full_name.trim();
    if let Some(r) = resolver {
        if let Some(exact) = r.resolve_base(trimmed) {
            return exact.base_type;
        }
    }
    let mut cur = trimmed;
    loop {
        let lower = cur.to_ascii_lowercase();
        if lower.starts_with("exceptional ") {
            cur = cur["exceptional ".len()..].trim();
        } else if lower.starts_with("superior ") {
            cur = cur["superior ".len()..].trim();
        } else {
            break;
        }
    }
    if let Some(r) = resolver {
        if let Some(resolved) = r.resolve_base(cur) {
            return resolved.base_type;
        }
    }
    cur.to_string()
}

pub fn extract_magic_base_type(full_name: &str, resolver: Option<&dyn ItemBaseResolver>) -> String {
    if let Some(resolved) = resolver.and_then(|r| r.extract_magic_base(full_name)) {
        return resolved.base_type;
    }

    let mut candidate = full_name.trim();
    // Strip suffix " of ..." (case-sensitive PoE convention)
    if let Some(idx) = candidate.find(" of ") {
        candidate = candidate[..idx].trim();
    }
    // Strip leading prefix word if 3+ words (e.g. "Experimenter's Dousing Charm" -> "Dousing Charm")
    let words: Vec<&str> = candidate.split_whitespace().collect();
    if words.len() >= 3 {
        words[1..].join(" ")
    } else if words.len() == 2 && words[0].contains('\'') {
        words[1].to_string()
    } else {
        candidate.to_string()
    }
}

fn is_instructional_section(section: &[&str]) -> bool {
    section.iter().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("right click")
            || lower.starts_with("shift click")
            || lower.starts_with("place into")
            || lower.starts_with("can be used in")
            || lower.starts_with("can only be equipped")
            || lower.starts_with("travel to ")
            || lower.starts_with("randomises the numeric values")
            || lower.starts_with("augments a ")
            || lower.starts_with("upgrades a ")
            || lower.starts_with("removes a random modifier")
            || lower.starts_with("corrupts an item")
            || lower.starts_with("creates a mirrored copy")
    })
}

fn detect_dedicated_section_group(section: &[&str]) -> Option<&'static str> {
    if section.len() < 2 {
        return None;
    }
    if section.iter().any(|l| parse_advanced_mod_header(l).is_some()) {
        return None;
    }
    let mut found: Option<&'static str> = None;
    let mut has_untagged = false;
    for line in section {
        let (pre, _) = strip_unscalable_suffix(line);
        let (_, tag_opt) = strip_known_mod_tag(&pre);
        match tag_opt {
            Some(grp @ ("implicit" | "enchant" | "rune")) => {
                if let Some(prev) = found {
                    if prev != grp {
                        return None;
                    }
                } else {
                    found = Some(grp);
                }
            }
            Some(_) => return None,
            None => has_untagged = true,
        }
    }
    if has_untagged {
        found
    } else {
        None
    }
}

fn looks_like_gem_tag_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.contains(':') || trimmed.contains('%') || trimmed.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return false;
    }
    parts.iter().all(|part| {
        let words: Vec<&str> = part.split_whitespace().collect();
        !words.is_empty()
            && words.len() <= 3
            && words.iter().all(|w| {
                let first = w.chars().next().unwrap_or(' ');
                (first.is_ascii_uppercase() || *w == "of")
                    && w.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
            })
    })
}

fn is_property_line(line: &str, is_gem: bool) -> bool {
    let lower = line.to_ascii_lowercase();
    if is_gem && looks_like_gem_tag_line(line) {
        return true;
    }
    matches!(
        lower.as_str(),
        "soul core" | "rune" | "idol" | "talisman" | "channelled" | "support" | "meta" | "skill gem" | "spirit gem"
    ) || line.starts_with("Stack Size:")
        || line.starts_with("Quality:")
        || line.starts_with("Quality (")
        || line.starts_with("Sockets:")
        || line.starts_with("Item Level:")
        || line.starts_with("Area Level:")
        || line.starts_with("Monster Level:")
        || line.starts_with("Waystone Area Level:")
        || line.starts_with("Minimum Modifier Level:")
        || line.starts_with("Level:")
        || line.starts_with("Gem Sockets:")
        || line.starts_with("Support Gem Sockets:")
        || line.starts_with("Armour:")
        || line.starts_with("Evasion Rating:")
        || line.starts_with("Energy Shield:")
        || line.starts_with("Runic Ward:")
        || line.starts_with("Physical Damage:")
        || line.starts_with("Elemental Damage:")
        || line.starts_with("Fire Damage:")
        || line.starts_with("Cold Damage:")
        || line.starts_with("Lightning Damage:")
        || line.starts_with("Chaos Damage:")
        || line.starts_with("Critical Hit Chance:")
        || line.starts_with("Attacks per Second:")
        || line.starts_with("Reload Time:")
        || line.starts_with("Weapon Range:")
        || lower.starts_with("block chance:")
        || line.starts_with("Spirit:")
        || line.starts_with("Charm Slots:")
        || line.starts_with("Waystone Tier:")
        || line.starts_with("Waystone Drop Chance:")
        || line.starts_with("Revives Available:")
        || line.starts_with("Waystone Revives:")
        || line.starts_with("Item Rarity:")
        || line.starts_with("Item Quantity:")
        || line.starts_with("Monster Rarity:")
        || line.starts_with("Monster Effectiveness:")
        || line.starts_with("Monster Pack Size:")
        || line.starts_with("Pack Size:")
        || line.starts_with("Gold:")
        || line.starts_with("Magic Monsters:")
        || line.starts_with("Rare Monsters:")
        || line.starts_with("Remaining Uses:")
        || line.starts_with("Maps in Range:")
        || line.starts_with("Limited to:")
        || line.starts_with("Limit:")
        || line.starts_with("Radius:")
        || line.starts_with("Lasts ")
        || line.starts_with("Consumes ")
        || line.starts_with("Currently has ")
        || line.starts_with("Recovers ")
        || line.starts_with("Cost:")
        || line.starts_with("Mana Cost:")
        || line.starts_with("Reservation:")
        || line.starts_with("Cast Time:")
        || line.starts_with("Cooldown Time:")
        || line.starts_with("Attack Speed:")
        || line.starts_with("Attack Damage:")
        || line.starts_with("Attack Time:")
        || line.starts_with("Effectiveness of Added Damage:")
        || line.starts_with("Projectile Speed:")
        || line.starts_with("Experience:")
        || line.starts_with("Tier:")
        || lower.starts_with("unidentified tier:")
}

fn is_property_section(section: &[&str], rarity: &str) -> bool {
    let is_gem = rarity.eq_ignore_ascii_case("Gem");
    if section.is_empty() {
        return false;
    }
    // Single-line gem tag block without any colon property isn't a property block on its own
    if is_gem && section.len() == 1 && !section[0].contains(':') {
        return false;
    }
    section.iter().all(|line| is_property_line(line, is_gem))
}

/// Parses PoE 2 `Unidentified`, `Unidentified (Tier N)`, `Unidentified Tier N`, or
/// `Unidentified Tier: N` lines. Returns `Some(tier_opt)` when the line indicates an
/// unidentified item, or `None` otherwise.
fn parse_unidentified_line(line: &str) -> Option<Option<u32>> {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "unidentified" {
        return Some(None);
    }
    if let Some(rest) = lower.strip_prefix("unidentified tier:") {
        let tier = parse_leading_i32(rest).ok().filter(|v| *v > 0).map(|v| v as u32);
        return Some(tier);
    }
    if let Some(rest) = lower.strip_prefix("unidentified") {
        let rest = rest.trim();
        let inner = rest
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .map(str::trim)
            .unwrap_or(rest);
        if let Some(after_tier) = inner.strip_prefix("tier") {
            let num_part = after_tier.trim().trim_start_matches(':').trim();
            if let Ok(n) = parse_leading_i32(num_part) {
                if n > 0 {
                    return Some(Some(n as u32));
                }
            }
        }
    }
    None
}

/// Strips a trailing `(Tier N)` suffix from a non-Waystone base type name
/// (e.g. `"Sapphire Ring (Tier 5)"` -> `("Sapphire Ring", Some(5))`).
fn strip_trailing_item_tier(input: &str) -> (&str, Option<u32>) {
    let trimmed = input.trim();
    if let Some(open_idx) = trimmed.rfind('(') {
        if trimmed.ends_with(')') && open_idx > 0 {
            let inside = trimmed[open_idx + 1..trimmed.len() - 1].trim();
            let lower = inside.to_ascii_lowercase();
            if let Some(after_tier) = lower.strip_prefix("tier") {
                let num_part = after_tier.trim().trim_start_matches(':').trim();
                if let Ok(n) = parse_leading_i32(num_part) {
                    if n > 0 {
                        return (trimmed[..open_idx].trim(), Some(n as u32));
                    }
                }
            }
        }
    }
    (trimmed, None)
}

fn looks_like_unique_flavour(
    rarity: &str,
    seen_explicit_mod_section: bool,
    section: &[&str],
) -> bool {
    if !rarity.eq_ignore_ascii_case("Unique") || !seen_explicit_mod_section {
        return false;
    }
    let has_tagged_or_adv = section.iter().any(|l| {
        (l.starts_with('{') && l.ends_with('}'))
            || strip_known_mod_tag(l).1.is_some()
    });
    if has_tagged_or_adv {
        return false;
    }
    let looks_mechanical = section.iter().any(|l| {
        l.starts_with('+')
            || l.starts_with('-')
            || l.contains('%')
            || l.contains("Radius")
            || l.contains("Passive")
            || l.contains("Damage")
            || l.contains("Resistance")
            || l.contains("Skills")
            || l.contains("Flask")
            || l.contains("Charges")
            || l.contains("Enemies")
            || l.contains("Allies")
            || l.contains("Possessed by")
            || l.contains("Grants Skill")
    });
    !looks_mechanical
}

/// Parses PoE 2 `Ctrl+Alt+C` header blocks such as:
/// - `{ Prefix Modifier "Merciless" (Tier: 1) — Damage, Physical, Attack }`
/// - `{ Desecrated Suffix Modifier "of Celerity" (Tier: 2) — Speed }`
/// - `{ Implicit Modifier — Life }`
fn parse_advanced_mod_header(line: &str) -> Option<PendingAdvancedHeader> {
    let trimmed = line.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return None;
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return None;
    }

    let (left, tags_part) = if let Some((l, r)) = inner.split_once('—') {
        (l.trim(), Some(r.trim()))
    } else if let Some((l, r)) = inner.split_once(" - ") {
        (l.trim(), Some(r.trim()))
    } else {
        (inner, None)
    };

    let lower = left.to_ascii_lowercase();
    let affix_kind = if lower.contains("prefix") {
        Some("Prefix".to_string())
    } else if lower.contains("suffix") {
        Some("Suffix".to_string())
    } else {
        None
    };

    let header_group = if lower.contains("implicit") {
        Some("implicit".to_string())
    } else if lower.contains("enchant") {
        Some("enchant".to_string())
    } else if lower.contains("rune") || lower.contains("augment") {
        Some("rune".to_string())
    } else if lower.contains("fractured") {
        Some("fractured".to_string())
    } else if lower.contains("desecrated") {
        Some("desecrated".to_string())
    } else if lower.contains("crafted") {
        Some("crafted".to_string())
    } else if lower.contains("forgemark")
        || lower.contains("bloodforged")
        || lower.contains("bloodmark")
        || lower.contains("sanctified")
        || lower.contains("mutated")
        || lower.contains("modifier")
    {
        Some("explicit".to_string())
    } else {
        None
    };

    let mod_name = left.split('"').nth(1).map(|s| s.trim().to_string());

    let tier = lower.find("tier:").and_then(|idx| {
        let rest = &left[idx + "tier:".len()..];
        let digits: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<u32>().ok()
    });

    let mod_level = lower
        .find("level:")
        .or_else(|| lower.find("ilvl:"))
        .and_then(|idx| {
            let after_colon = left[idx..].split_once(':')?.1;
            let digits: String = after_colon
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse::<u32>().ok()
        });

    let tags = tags_part
        .map(|tp| {
            tp.split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    Some(PendingAdvancedHeader {
        affix_kind,
        mod_name,
        tier,
        mod_level,
        tags,
        header_group,
    })
}

fn extract_requires_level_token(token: &str) -> Option<i32> {
    let trimmed = token.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("level:") {
        return parse_leading_i32(&trimmed["level:".len()..]).ok();
    }
    if lower.starts_with("level ") {
        return parse_leading_i32(&trimmed["level ".len()..]).ok();
    }
    None
}

/// Strips PoE 2's `— Unscalable Value` marker so mods match Trade2 stat templates cleanly.
pub fn strip_unscalable_suffix(line: &str) -> (String, bool) {
    let trimmed = line.trim();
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
            let combined = if after.is_empty() {
                before.to_string()
            } else {
                format!("{before} {after}")
            };
            return (combined, true);
        }
    }
    (trimmed.to_string(), false)
}

fn compute_roll_percentile(values: &[f64], ranges: &[ModRollRange]) -> Option<f64> {
    if values.is_empty() || ranges.is_empty() {
        return None;
    }
    let count = values.len().min(ranges.len());
    let mut sum = 0.0;
    for i in 0..count {
        let lo = ranges[i].min;
        let hi = ranges[i].max;
        let v = if lo >= 0.0 && hi >= 0.0 {
            values[i].abs()
        } else {
            values[i]
        };
        let pct = if (hi - lo).abs() < 1e-6 {
            100.0
        } else {
            ((v - lo) / (hi - lo) * 100.0).clamp(0.0, 100.0)
        };
        sum += pct;
    }
    Some(((sum / count as f64) * 10.0).round() / 10.0)
}

/// Deduplicates PoE 2 `(rune)` and `Bonded: ... (rune)` lines to estimate how many sockets
/// currently hold replaceable Runes / Soul Cores / Idols vs open augmentable sockets.
/// In PoE 2, a single socketed rune/idol can emit both a base `(rune)` line and a `Bonded:` line
/// (or dual-stat lines), so we pair `Bonded:` lines against base lines and clamp by `total_sockets`.
fn estimate_socketed_rune_counts(total_sockets: Option<u32>, mods: &[ParsedItemMod]) -> (u32, u32) {
    let mut non_bonded_lines = 0u32;
    let mut bonded_lines = 0u32;
    for m in mods {
        if m.group == "rune" {
            if m.is_bonded {
                bonded_lines += 1;
            } else {
                non_bonded_lines += 1;
            }
        }
    }
    if non_bonded_lines == 0 && bonded_lines == 0 {
        return (0, 0);
    }
    // Bonded lines pair with their socketed rune; estimate socketed runes cleanly without double-counting
    let estimated = if non_bonded_lines > 0 {
        non_bonded_lines.max(bonded_lines)
    } else {
        bonded_lines
    };
    let clamped = match total_sockets {
        Some(total) => estimated.min(total),
        None => estimated,
    };
    (clamped, bonded_lines)
}

fn strip_known_mod_tag(line: &str) -> (String, Option<&'static str>) {
    // Tags that assign a specific PoE 2 trade2 stat group
    const GROUP_TAGS: [(&str, &str); 7] = [
        ("(implicit)", "implicit"),
        ("(enchant)", "enchant"),
        ("(rune)", "rune"),
        ("(augment)", "rune"),
        ("(fractured)", "fractured"),
        ("(desecrated)", "desecrated"),
        ("(crafted)", "crafted"),
    ];
    // PoE 2 1.0 cosmetic/origin suffix tags whose stats live in explicit/fractured/implicit/enchant
    const AUX_TAGS: [&str; 6] = [
        "(forgemark)",
        "(bloodmark)",
        "(bloodforged)",
        "(sanctified)",
        "(mutated)",
        "(augmented)",
    ];

    let mut current = line.trim().to_string();
    let mut detected_group: Option<&'static str> = None;

    loop {
        let lower = current.to_ascii_lowercase();
        let mut stripped_any = false;

        for (suffix, group) in GROUP_TAGS {
            if lower.ends_with(suffix) {
                let cut = current.len().saturating_sub(suffix.len());
                current = current[..cut].trim().to_string();
                if detected_group.is_none() || detected_group == Some("explicit") {
                    detected_group = Some(group);
                }
                stripped_any = true;
                break;
            }
        }
        if stripped_any {
            continue;
        }

        for suffix in AUX_TAGS {
            if lower.ends_with(suffix) {
                let cut = current.len().saturating_sub(suffix.len());
                current = current[..cut].trim().to_string();
                if detected_group.is_none() {
                    detected_group = Some("explicit");
                }
                stripped_any = true;
                break;
            }
        }
        if !stripped_any {
            break;
        }
    }

    (current, detected_group)
}

/// Strips inline `Ctrl+Alt+C` roll range annotations like `179(170-179)%` -> `179%`
/// or `Adds 24(20-26) to 48(42-52) Physical Damage` -> `Adds 24 to 48 Physical Damage`,
/// recording each `(min, max)` roll range.
pub fn strip_inline_roll_ranges(input: &str) -> (String, Vec<ModRollRange>) {
    let mut out = String::with_capacity(input.len());
    let mut ranges = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'(' {
            if let Some(close_rel) = input[i + 1..].find(')') {
                let inside = &input[i + 1..i + 1 + close_rel];
                if let Some((min, max)) = parse_roll_range_pair(inside) {
                    ranges.push(ModRollRange { min, max });
                    i += close_rel + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, ranges)
}

fn parse_roll_range_pair(inside: &str) -> Option<(f64, f64)> {
    let normalized = inside.trim().replace('−', "-");
    let s = normalized.as_str();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate().skip(1) {
        if b == b'-' {
            let left = s[..idx].trim();
            let right = s[idx + 1..].trim();
            if let (Ok(a), Ok(b)) = (left.parse::<f64>(), right.parse::<f64>()) {
                if a.is_finite() && b.is_finite() {
                    return Some((a, b));
                }
            }
        }
    }
    None
}

pub fn extract_numbers(text: &str) -> Vec<f64> {
    let normalized = text.replace('−', "-");
    let mut nums = Vec::new();
    let chars: Vec<char> = normalized.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let is_sign = (chars[i] == '+' || chars[i] == '-')
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());

        if chars[i].is_ascii_digit() || is_sign {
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
            let token: String = chars[start..i].iter().collect();
            if let Ok(v) = token.parse::<f64>() {
                if v.is_finite() {
                    nums.push(v);
                }
            }
        } else {
            i += 1;
        }
    }
    nums
}

fn compute_primary_value(text: &str, values: &[f64]) -> Option<f64> {
    match values {
        [] => None,
        [single] => Some(*single),
        [a, b, ..] => {
            let lower = text.to_ascii_lowercase();
            if lower.contains(" to ") {
                Some(round2((a + b) * 0.5))
            } else {
                Some(*a)
            }
        }
    }
}

fn parse_quality_line(line: &str) -> Option<(Option<String>, i32)> {
    if let Some(rest) = line.strip_prefix("Quality:") {
        let digits: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
        return digits.parse::<i32>().ok().map(|v| (None, v));
    }
    if let Some(rest) = line.strip_prefix("Quality (") {
        if let Some((q_type, after)) = rest.split_once("):") {
            let digits: String = after.chars().filter(|c| c.is_ascii_digit()).collect();
            return digits
                .parse::<i32>()
                .ok()
                .map(|v| (Some(q_type.trim().to_string()), v));
        }
    }
    None
}

fn parse_stack_size(raw: &str) -> (i64, Option<i64>) {
    let cleaned = raw.replace(',', "");
    let mut parts = cleaned.split('/');
    let cur = parts
        .next()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let max = parts.next().and_then(|s| s.trim().parse::<i64>().ok());
    (cur, max)
}

fn count_poe2_sockets(rest: &str) -> u32 {
    rest.split_whitespace()
        .filter(|tok| !tok.is_empty() && tok.chars().all(|c| c.is_ascii_alphabetic()))
        .count() as u32
}

fn extract_damage_ranges(rest: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for segment in rest.split(',') {
        let cleaned = segment
            .replace("(augmented)", "")
            .replace("(fire)", "")
            .replace("(cold)", "")
            .replace("(lightning)", "")
            .trim()
            .to_string();
        if let Some((a_s, b_s)) = cleaned.split_once('-') {
            if let (Ok(a), Ok(b)) = (a_s.trim().parse::<f64>(), b_s.trim().parse::<f64>()) {
                if a.is_finite() && b.is_finite() {
                    out.push((a, b));
                }
            }
        }
    }
    out
}

fn parse_leading_i32(rest: &str) -> Result<i32, std::num::ParseIntError> {
    let token: String = rest
        .trim()
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && *c != '-')
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    token.parse::<i32>()
}

fn parse_first_f64(rest: &str) -> Option<f64> {
    extract_numbers(rest).into_iter().next()
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Returns `true` for a leaf/specific Trade2 category (`weapon.onesword`, `armour.chest`,
/// `jewel`, `map.waystone`, `gem.activegem`, etc.) rather than a coarse parent (`weapon`, `armour`).
pub fn is_specific_trade_category(tc: &str) -> bool {
    let t = tc.trim();
    !t.is_empty() && (t.contains('.') || t.eq_ignore_ascii_case("jewel"))
}

/// Picks the most specific Trade2 category between clipboard-inferred (`Item Class:` / base)
/// and static-items-resolved category so coarse `"weapon"` / `"armour"` fallbacks NEVER overwrite
/// an exact `Item Class:` like `"One Hand Swords"` -> `"weapon.onesword"`.
pub fn pick_more_specific_trade_category(
    inferred: Option<String>,
    resolved: Option<String>,
    has_item_class: bool,
) -> Option<String> {
    match (inferred, resolved) {
        (Some(inf), Some(res)) => {
            let inf_spec = is_specific_trade_category(&inf);
            let res_spec = is_specific_trade_category(&res);
            if inf_spec && !res_spec {
                Some(inf)
            } else if res_spec && !inf_spec {
                Some(res)
            } else if has_item_class && inf_spec {
                Some(inf)
            } else {
                Some(res)
            }
        }
        (Some(inf), None) => Some(inf),
        (None, Some(res)) => Some(res),
        (None, None) => None,
    }
}

/// Curated fallback mapping when `trade2/data/items` hasn't been synced yet (or in offline tests).
pub fn infer_trade_category(
    item_class: &str,
    rarity: &str,
    name: &str,
    base_type: &str,
) -> Option<String> {
    let cls = item_class.to_ascii_lowercase();
    let base = base_type.to_ascii_lowercase();
    let full = format!("{cls} {base} {}", name.to_ascii_lowercase());

    if cls.contains("spear") || base.contains("spear") {
        return Some("weapon.spear".to_string());
    }
    if cls.contains("sceptre") || base.contains("sceptre") {
        return Some("weapon.sceptre".to_string());
    }
    if cls.contains("crossbow") || base.contains("crossbow") {
        return Some("weapon.crossbow".to_string());
    }
    if cls.contains("bow") || base.ends_with(" bow") {
        return Some("weapon.bow".to_string());
    }
    if cls.contains("quartersta") || base.contains("quarterstaff") {
        return Some("weapon.warstaff".to_string());
    }
    if cls.contains("staff") || cls.contains("staves") || base.ends_with(" staff") {
        return Some("weapon.staff".to_string());
    }
    if cls.contains("wand") || base.ends_with(" wand") {
        return Some("weapon.wand".to_string());
    }
    if cls.contains("two hand sword")
        || cls.contains("two-handed sword")
        || base.contains("greatsword")
        || base.contains("claymore")
        || base.contains("zweihander")
    {
        return Some("weapon.twosword".to_string());
    }
    if cls.contains("sword")
        || base.ends_with(" sword")
        || base.ends_with(" blade")
        || base.ends_with(" rapier")
        || base.ends_with(" sabre")
        || base.ends_with(" falchion")
        || base.ends_with(" cutlass")
        || base.ends_with(" foil")
    {
        return Some("weapon.onesword".to_string());
    }
    if cls.contains("two hand axe")
        || cls.contains("two-handed axe")
        || base.contains("greataxe")
        || base.contains("halberd")
    {
        return Some("weapon.twoaxe".to_string());
    }
    if cls.contains("axe") || base.ends_with(" axe") || base.ends_with(" hatchet") || base.ends_with(" cleaver") {
        return Some("weapon.oneaxe".to_string());
    }
    if cls.contains("two hand mace")
        || cls.contains("two-handed mace")
        || base.contains("greatmace")
        || base.contains("maul")
        || base.ends_with(" greatclub")
        || base.ends_with(" greathammer")
    {
        return Some("weapon.twomace".to_string());
    }
    if cls.contains("mace")
        || base.ends_with(" mace")
        || base.ends_with(" hammer")
        || base.ends_with(" club")
        || base.ends_with(" morningstar")
    {
        return Some("weapon.onemace".to_string());
    }
    if cls.contains("dagger")
        || base.ends_with(" dagger")
        || base.ends_with(" knife")
        || base.ends_with(" kris")
        || base.ends_with(" shank")
        || base.ends_with(" dirk")
        || base.ends_with(" stiletto")
    {
        return Some("weapon.dagger".to_string());
    }
    if cls.contains("claw") || base.ends_with(" claw") || base.ends_with(" claws") || base.ends_with(" talons") {
        return Some("weapon.claw".to_string());
    }
    if cls.contains("flail") || base.ends_with(" flail") || base.ends_with(" censer") {
        return Some("weapon.flail".to_string());
    }
    if cls.contains("talisman") || base.ends_with(" talisman") {
        return Some("weapon.talisman".to_string());
    }
    if cls == "traps"
        || (cls.contains("trap") && !cls.contains("gem"))
        || base.ends_with(" trap")
    {
        return Some("weapon.trap".to_string());
    }
    if cls.contains("ring") || base.ends_with(" ring") {
        return Some("accessory.ring".to_string());
    }
    if cls.contains("amulet") || base.ends_with(" amulet") {
        return Some("accessory.amulet".to_string());
    }
    if (cls.contains("belt") && !cls.contains("body armour"))
        || base.ends_with(" belt")
        || base.ends_with(" sash")
        || base.ends_with(" obi")
    {
        return Some("accessory.belt".to_string());
    }
    if cls.contains("charm") || base.ends_with(" charm") {
        return Some("flask.charm".to_string());
    }
    if base.contains("life flask") || cls.contains("life flask") {
        return Some("flask.life".to_string());
    }
    if base.contains("mana flask") || cls.contains("mana flask") {
        return Some("flask.mana".to_string());
    }
    if cls.contains("flask") || base.contains("flask") {
        return Some("flask".to_string());
    }
    if cls.contains("jewel")
        || matches!(
            base.as_str(),
            "diamond"
                | "ruby"
                | "emerald"
                | "sapphire"
                | "time-lost ruby"
                | "time-lost emerald"
                | "time-lost sapphire"
                | "time-lost diamond"
        )
    {
        return Some("jewel".to_string());
    }
    if cls.contains("waystone") || base.contains("waystone") {
        return Some("map.waystone".to_string());
    }
    if cls.contains("tablet") || base.contains("tablet") {
        return Some("map.tablet".to_string());
    }
    if cls.contains("helmet")
        || base.contains("tiara")
        || base.contains("helm")
        || base.contains("hood")
        || base.contains("crown")
        || base.contains("mask")
        || base.contains("circlet")
        || base.ends_with(" cap")
        || base.ends_with(" coif")
        || base.ends_with(" casque")
        || base.ends_with(" bascinet")
        || base.ends_with(" visage")
    {
        return Some("armour.helmet".to_string());
    }
    if cls.contains("body armour")
        || base.contains("regalia")
        || base.contains("vest")
        || base.contains("robe")
        || base.contains("cuirass")
        || base.contains("jacket")
        || base.contains("coat")
        || base.contains("plate")
        || base.contains("raiment")
        || base.contains("garb")
        || base.contains("mantle")
        || base.contains("tunic")
        || base.contains("brigandine")
        || base.contains("doublet")
        || base.contains("hauberk")
        || base.contains("jerkin")
        || base.contains("shroud")
        || base.ends_with(" mail")
        || base.ends_with(" armour")
    {
        return Some("armour.chest".to_string());
    }
    if cls.contains("boot")
        || base.contains("shoes")
        || base.contains("boots")
        || base.contains("greaves")
        || base.contains("sandals")
        || base.contains("slippers")
        || base.contains("sabatons")
        || base.contains("leggings")
    {
        return Some("armour.boots".to_string());
    }
    if cls.contains("glove")
        || base.contains("gloves")
        || base.contains("gauntlets")
        || base.contains("mitts")
        || base.contains("bracers")
        || base.contains("wraps")
        || base.contains("cuffs")
    {
        return Some("armour.gloves".to_string());
    }
    if cls.contains("quiver") || base.contains("quiver") {
        return Some("armour.quiver".to_string());
    }
    if cls.contains("buckler") || base.contains("buckler") {
        return Some("armour.buckler".to_string());
    }
    if cls.contains("shield") || base.contains("shield") {
        return Some("armour.shield".to_string());
    }
    if cls.contains("focus") || cls.contains("foci") || base.ends_with(" focus") {
        return Some("armour.focus".to_string());
    }
    if cls.contains("support gem") {
        return Some("gem.supportgem".to_string());
    }
    if cls.contains("meta gem") {
        return Some("gem.metagem".to_string());
    }
    if cls.contains("skill gem") || cls.contains("spirit gem") {
        return Some("gem.activegem".to_string());
    }
    if cls.contains("gem") || rarity.eq_ignore_ascii_case("Gem") {
        return Some("gem".to_string());
    }
    if full.contains("omen of") {
        return Some("currency.omen".to_string());
    }
    if full.contains("soul core") {
        return Some("currency.soulcore".to_string());
    }
    if cls.contains("currency") || rarity.eq_ignore_ascii_case("Currency") {
        return Some("currency".to_string());
    }
    None
}

pub fn item_class_from_trade_category(tc: &str) -> &'static str {
    match tc {
        "weapon.spear" => "Spears",
        "weapon.sceptre" => "Sceptres",
        "weapon.bow" => "Bows",
        "weapon.crossbow" => "Crossbows",
        "weapon.warstaff" => "Quarterstaves",
        "weapon.staff" => "Staves",
        "weapon.wand" => "Wands",
        "weapon.onesword" => "One Hand Swords",
        "weapon.twosword" => "Two Hand Swords",
        "weapon.oneaxe" => "One Hand Axes",
        "weapon.twoaxe" => "Two Hand Axes",
        "weapon.onemace" => "One Hand Maces",
        "weapon.twomace" => "Two Hand Maces",
        "weapon.dagger" => "Daggers",
        "weapon.claw" => "Claws",
        "weapon.flail" => "Flails",
        "weapon.talisman" => "Talismans",
        "weapon.trap" => "Traps",
        "armour.helmet" => "Helmets",
        "armour.chest" => "Body Armours",
        "armour.gloves" => "Gloves",
        "armour.boots" => "Boots",
        "armour.shield" => "Shields",
        "armour.buckler" => "Bucklers",
        "armour.focus" => "Foci",
        "armour.quiver" => "Quivers",
        "accessory.ring" => "Rings",
        "accessory.amulet" => "Amulets",
        "accessory.belt" => "Belts",
        "flask.charm" => "Charms",
        "flask.life" => "Life Flasks",
        "flask.mana" => "Mana Flasks",
        "flask" => "Flasks",
        "jewel" => "Jewels",
        "map.waystone" => "Waystones",
        "map.tablet" => "Tablets",
        "map.fragment" | "map.bosskey" | "map.breachstone" => "Map Fragments",
        "gem" | "gem.activegem" | "gem.supportgem" | "gem.metagem" => "Gems",
        "currency" | "currency.omen" | "currency.rune" | "currency.soulcore" | "currency.idol" => {
            "Stackable Currency"
        }
        _ => "",
    }
}

pub fn ui_category_from_trade_category(tc: &str) -> &'static str {
    if tc.starts_with("weapon") {
        "Weapons"
    } else if tc.starts_with("armour") {
        "Armour"
    } else if tc.starts_with("accessory") {
        "Accessories"
    } else if tc.starts_with("flask") {
        "Flasks"
    } else if tc == "jewel" {
        "Jewels"
    } else if tc.starts_with("map") {
        "Waystones"
    } else if tc.starts_with("gem") {
        "Gems"
    } else if tc.starts_with("currency") {
        "Currency"
    } else {
        "Other"
    }
}

/// Sign-aware `-10%` roll relax math so positive bounds loosen downward (e.g. `100 -> 90`)
/// and negative bounds loosen further negative (e.g. `-8 -> -8.8`) for `min` filters,
/// while `max` filters loosen upward (`+10%` of `abs(val)`).
pub fn relax_filter_min(value: f64, pct: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let delta = value.abs() * pct;
    let relaxed = value - delta;
    if value.abs() >= 10.0 && (value.fract().abs() < 1e-6) {
        (relaxed + 1e-9).floor()
    } else {
        ((relaxed * 100.0) + 1e-9).floor() / 100.0
    }
}

pub fn relax_filter_max(value: f64, pct: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let delta = value.abs() * pct;
    let relaxed = value + delta;
    if value.abs() >= 10.0 && (value.fract().abs() < 1e-6) {
        (relaxed - 1e-9).ceil()
    } else {
        ((relaxed * 100.0) - 1e-9).ceil() / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split_sample_items(raw: &str) -> Vec<String> {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        let mut items = Vec::new();
        let mut current = String::new();
        for line in normalized.lines() {
            if line.trim().starts_with("Rarity:") && !current.trim().is_empty() {
                items.push(std::mem::take(&mut current));
            }
            if !line.trim().is_empty() || !current.is_empty() {
                current.push_str(line);
                current.push('\n');
            }
        }
        if !current.trim().is_empty() {
            items.push(current);
        }
        items
    }

    #[test]
    fn parses_all_21_real_poe2_items_from_samples_txt() {
        let raw = include_str!("../../../references/sample_items/Samples.txt");
        let chunks = split_sample_items(raw);
        assert_eq!(chunks.len(), 21, "expected 21 real PoE 2 items in Samples.txt");

        let parsed: Vec<ParsedPoe2Item> = chunks
            .iter()
            .enumerate()
            .map(|(idx, txt)| {
                parse_full_poe2_item(txt, None)
                    .unwrap_or_else(|e| panic!("failed to parse Samples.txt item #{}: {e}", idx + 1))
            })
            .collect();

        // #1 Golem Edge — Soaring Spear (Twice Corrupted, Bonded rune, fractured/desecrated/crafted)
        let spear1 = &parsed[0];
        assert_eq!(spear1.name, "Golem Edge");
        assert_eq!(spear1.base_type, "Soaring Spear");
        assert_eq!(spear1.rarity, "Rare");
        assert_eq!(spear1.trade_category.as_deref(), Some("weapon.spear"));
        assert_eq!(spear1.item_level, Some(81));
        assert_eq!(spear1.quality, Some(5));
        assert_eq!(spear1.sockets, Some(3));
        assert!(spear1.corrupted && spear1.twice_corrupted);
        let ws1 = spear1.weapon_stats.as_ref().expect("weapon stats");
        assert!((ws1.physical_dps - 153.83).abs() < 0.05, "got {}", ws1.physical_dps);
        assert!((ws1.attacks_per_second - 2.93).abs() < 1e-6);
        assert!(spear1.mods.iter().any(|m| m.group == "rune" && m.is_bonded));
        assert!(spear1.mods.iter().any(|m| m.group == "fractured"));
        assert!(spear1.mods.iter().any(|m| m.group == "desecrated"));
        assert!(spear1.mods.iter().any(|m| m.group == "crafted"));

        // #3 Blight Choker — Catalyst quality "(Defence Modifiers): +40%"
        let amulet = &parsed[2];
        assert_eq!(amulet.name, "Blight Choker");
        assert_eq!(amulet.base_type, "Gold Amulet");
        assert_eq!(amulet.quality, Some(40));
        assert_eq!(amulet.quality_type.as_deref(), Some("Defence Modifiers"));

        // #4 Morior Invictus — 5 sockets, 12 rune lines incl. 5 Bonded, Twice Corrupted
        let chest = &parsed[3];
        assert_eq!(chest.name, "Morior Invictus");
        assert_eq!(chest.rarity, "Unique");
        assert_eq!(chest.sockets, Some(5));
        assert!(chest.twice_corrupted);
        let def = chest.defense_stats.as_ref().expect("defense stats");
        assert_eq!(def.armour, Some(1024.0));
        assert_eq!(def.evasion, Some(942.0));
        assert_eq!(def.energy_shield, Some(290.0));
        assert_eq!(chest.mods.iter().filter(|m| m.is_bonded).count(), 5);

        // #7 Grim Edge — Akoyan Spear high pDPS
        let spear2 = &parsed[6];
        let ws2 = spear2.weapon_stats.as_ref().expect("grim edge dps");
        assert!((ws2.physical_dps - 722.4).abs() < 0.1, "got {}", ws2.physical_dps);
        assert_eq!(ws2.crit_chance, Some(11.98));

        // #8 Sacred Flame — Spirit: 100 + Grants Skill
        let sceptre = &parsed[7];
        assert_eq!(
            sceptre.defense_stats.as_ref().and_then(|d| d.spirit),
            Some(100.0)
        );
        assert_eq!(sceptre.granted_skills, vec!["Grants Skill: Level 18 Purity of Fire"]);

        // #10 Rune Goad — Runic Ward: 233
        let boots = &parsed[9];
        assert_eq!(boots.trade_category.as_deref(), Some("armour.boots"));
        let bdef = boots.defense_stats.as_ref().expect("boots def");
        assert_eq!(bdef.runic_ward, Some(233.0));
        assert_eq!(bdef.evasion, Some(126.0));
        assert_eq!(bdef.energy_shield, Some(38.0));

        // #12 Magic Charm base extraction
        let charm = &parsed[11];
        assert_eq!(charm.rarity, "Magic");
        assert_eq!(charm.base_type, "Dousing Charm");
        assert_eq!(charm.trade_category.as_deref(), Some("flask.charm"));
        assert_eq!(charm.mods.len(), 3); // 1 implicit + 2 explicit; flask charges NOT in mods!

        // #16 Controlled Metamorphosis — negative resistance + Limited to + Radius
        let cm = &parsed[15];
        assert_eq!(cm.limited_to, Some(1));
        assert_eq!(cm.radius.as_deref(), Some("Variable"));
        assert!(cm.mods.iter().any(|m| m.primary_value == Some(-8.0)));

        // #21 Damnation Hope — Time-Lost Emerald
        let tl = &parsed[20];
        assert_eq!(tl.base_type, "Time-Lost Emerald");
        assert_eq!(tl.radius.as_deref(), Some("Very Large"));
        assert_eq!(tl.mods.len(), 5);
    }

    #[test]
    fn parses_ctrl_alt_c_advanced_tiers_waystone_tablet_gem_and_currency() {
        let adv_raw = "\
Item Class: Spears
Rarity: Rare
Grim Edge
Akoyan Spear
--------
Quality: +24% (augmented)
Physical Damage: 311-592 (augmented)
Elemental Damage: 20-40 (augmented), 10-50 (augmented)
Critical Hit Chance: 11.98% (augmented)
Attacks per Second: 1.60
--------
Item Level: 82
--------
{ Fractured Suffix Modifier \"of Incision\" (Tier: 1) — Attack, Critical }
+4.98(4.5-5.0)% to Critical Hit Chance (fractured)
{ Prefix Modifier \"Merciless\" (Tier: 1) — Damage, Physical, Attack }
179(170-179)% increased Physical Damage
{ Prefix Modifier \"Flaring\" (Tier: 1) — Damage, Physical, Attack }
Adds 24(20-26) to 48(42-52) Physical Damage";

        let adv = parse_full_poe2_item(adv_raw, None).expect("parse ctrl+alt+c spear");
        let ws = adv.weapon_stats.as_ref().expect("weapon stats");
        assert!((ws.physical_dps - 722.4).abs() < 0.1);
        assert!((ws.elemental_dps - 96.0).abs() < 0.1);
        assert!((ws.total_dps - 818.4).abs() < 0.1);
        assert_eq!(adv.mods.len(), 3);
        assert_eq!(adv.mods[0].group, "fractured");
        assert_eq!(adv.mods[0].tier, Some(1));
        assert_eq!(adv.mods[0].affix_kind.as_deref(), Some("Suffix"));
        assert_eq!(adv.mods[0].text, "+4.98% to Critical Hit Chance");
        assert_eq!(adv.mods[0].roll_ranges[0], ModRollRange { min: 4.5, max: 5.0 });
        assert_eq!(adv.mods[2].text, "Adds 24 to 48 Physical Damage");
        assert_eq!(adv.mods[2].primary_value, Some(36.0));
        assert_eq!(adv.mods[2].roll_ranges.len(), 2);

        let waystone_raw = "\
Item Class: Waystones
Rarity: Rare
Blighted Path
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
Monsters deal 31% of Damage as Extra Fire
32% increased Monster Movement Speed";

        let ws_item = parse_full_poe2_item(waystone_raw, None).expect("parse waystone");
        assert_eq!(ws_item.trade_category.as_deref(), Some("map.waystone"));
        let w = ws_item.waystone_stats.as_ref().expect("waystone stats");
        assert_eq!(w.tier, Some(15));
        assert_eq!(w.revives, Some(2));
        assert_eq!(w.item_rarity, Some(92.0));
        assert_eq!(w.pack_size, Some(28.0));
        assert_eq!(w.waystone_drop_chance, Some(210.0));

        let gem_raw = "\
Item Class: Skill Gems
Rarity: Gem
Lightning Spear
--------
Level: 20 (Max)
Quality: +20% (augmented)
Gem Sockets: 5
--------
Corrupted";
        let gem = parse_full_poe2_item(gem_raw, None).expect("parse gem");
        assert_eq!(gem.rarity, "Gem");
        assert_eq!(gem.gem_level, Some(20));
        assert_eq!(gem.quality, Some(20));
        assert_eq!(gem.gem_sockets, Some(5));
        assert!(gem.corrupted);
    }

    #[test]
    fn relax_filter_math_is_sign_aware() {
        assert_eq!(relax_filter_min(100.0, 0.10), 90.0);
        assert_eq!(relax_filter_min(4.98, 0.10), 4.48);
        // Negative stat (-8% all res) relaxes LOOSER (-8.8%), never tighter (-7.2%)!
        assert!((relax_filter_min(-8.0, 0.10) - (-8.8)).abs() < 1e-6);
        assert_eq!(relax_filter_max(50.0, 0.10), 55.0);
        assert!((relax_filter_max(-8.0, 0.10) - (-7.2)).abs() < 1e-6);
    }

    #[test]
    fn projects_q20_for_armours_and_martial_weapons_with_strict_guards() {
        // 1. 0% Quality uncorrupted ES chest: 500 ES -> 600 ES Q20 (raw preserved in properties & defense.energy_shield)
        let chest_0 = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Rare\nAstral Shroud\nFlowing Raiment\n--------\nEnergy Shield: 500 (augmented)\n--------\nItem Level: 82",
            None,
        )
        .unwrap();
        let d0 = chest_0.defense_stats.as_ref().unwrap();
        assert!(d0.q20_applied);
        assert_eq!(d0.energy_shield, Some(500.0));
        assert_eq!(d0.energy_shield_q20, Some(600.0));
        assert_eq!(d0.effective_energy_shield(), Some(600.0));
        assert!(chest_0.rich_meta.properties.iter().any(|p| p == "Energy Shield: 500 (augmented)"));

        // 2. 10% Quality uncorrupted Armour/Evasion piece: 550 -> 600 Q20
        let helm_10 = parse_full_poe2_item(
            "Item Class: Helmets\nRarity: Rare\nIron Visage\nBarbute Helm\n--------\nQuality: +10% (augmented)\nArmour: 550 (augmented)\nEvasion Rating: 550 (augmented)\n--------\nItem Level: 81",
            None,
        )
        .unwrap();
        let d10 = helm_10.defense_stats.as_ref().unwrap();
        assert!(d10.q20_applied);
        assert_eq!(d10.armour, Some(550.0));
        assert_eq!(d10.armour_q20, Some(600.0));
        assert_eq!(d10.evasion, Some(550.0));
        assert_eq!(d10.evasion_q20, Some(600.0));

        // 3. 0% Quality Runic Ward armour: 448 AR / 126 Ward -> 538 AR / 151 Ward (Block & Spirit untouched)
        let shield_0 = parse_full_poe2_item(
            "Item Class: Shields\nRarity: Rare\nRunic Wall\nTower Shield\n--------\nBlock chance: 26%\nArmour: 448 (augmented)\nRunic Ward: 126 (augmented)\nSpirit: 40\n--------\nItem Level: 80",
            None,
        )
        .unwrap();
        let ds = shield_0.defense_stats.as_ref().unwrap();
        assert!(ds.q20_applied);
        assert_eq!(ds.armour_q20, Some(538.0));
        assert_eq!(ds.runic_ward_q20, Some(151.0));
        assert_eq!(ds.block_chance, Some(26.0));
        assert_eq!(ds.spirit, Some(40.0));

        // 4. 23% Exceptional Quality piece -> unchanged (never scaled down!)
        let chest_23 = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Rare\nExceptional Vest\nFlowing Raiment\n--------\nQuality: +23% (augmented)\nEnergy Shield: 700 (augmented)\n--------\nItem Level: 84",
            None,
        )
        .unwrap();
        let d23 = chest_23.defense_stats.as_ref().unwrap();
        assert!(!d23.q20_applied);
        assert_eq!(d23.energy_shield_q20, None);
        assert_eq!(d23.effective_energy_shield(), Some(700.0));

        // 5. 0% Quality Corrupted / Twice Corrupted / Mirrored pieces -> unchanged (never scaled up!)
        for tag in ["Corrupted", "Twice Corrupted", "Mirrored"] {
            let item = parse_full_poe2_item(
                &format!(
                    "Item Class: Body Armours\nRarity: Rare\nLocked Plate\nFull Plate\n--------\nArmour: 500 (augmented)\n--------\nItem Level: 82\n--------\n{tag}"
                ),
                None,
            )
            .unwrap();
            let d = item.defense_stats.as_ref().unwrap();
            assert!(!d.q20_applied, "{tag} armour must NOT scale to Q20");
            assert_eq!(d.armour_q20, None);
            assert_eq!(d.effective_armour(), Some(500.0));
        }

        // 6. 0% Quality uncorrupted Bow (Phys + Ele): only Physical DPS scales ×1.20; eDPS untouched!
        let bow_0 = parse_full_poe2_item(
            "Item Class: Bows\nRarity: Rare\nStorm String\nWarmonger Bow\n--------\nPhysical Damage: 97-146 (augmented)\nElemental Damage: 3-90 (augmented)\nAttacks per Second: 1.20\n--------\nItem Level: 80",
            None,
        )
        .unwrap();
        let w0 = bow_0.weapon_stats.as_ref().unwrap();
        assert!(w0.q20_applied);
        assert_eq!(w0.physical_dps, 145.8);
        assert_eq!(w0.elemental_dps, 55.8);
        assert_eq!(w0.physical_dps_q20, Some(174.96));
        assert_eq!(w0.total_dps_q20, Some(230.76));

        // 7. 10% Quality uncorrupted Spear -> 550 pDPS -> 600 pDPS Q20
        let spear_10 = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nKeen Lance\nAkoyan Spear\n--------\nQuality: +10% (augmented)\nPhysical Damage: 250-300 (augmented)\nAttacks per Second: 2.00\n--------\nItem Level: 82",
            None,
        )
        .unwrap();
        let w10 = spear_10.weapon_stats.as_ref().unwrap();
        assert!(w10.q20_applied);
        assert_eq!(w10.physical_dps, 550.0);
        assert_eq!(w10.physical_dps_q20, Some(600.0));
        assert_eq!(w10.total_dps_q20, Some(600.0));

        // 8. 24% Exceptional Spear & 0% Corrupted Spear -> unchanged
        let spear_24 = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nGilded Lance\nAkoyan Spear\n--------\nQuality: +24% (augmented)\nPhysical Damage: 250-300 (augmented)\nAttacks per Second: 2.00\n--------\nItem Level: 82",
            None,
        )
        .unwrap();
        assert!(!spear_24.weapon_stats.as_ref().unwrap().q20_applied);
        assert_eq!(spear_24.weapon_stats.as_ref().unwrap().physical_dps_q20, None);

        let spear_corr = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nVaal Lance\nAkoyan Spear\n--------\nPhysical Damage: 250-300 (augmented)\nAttacks per Second: 2.00\n--------\nItem Level: 82\n--------\nCorrupted",
            None,
        )
        .unwrap();
        assert!(!spear_corr.weapon_stats.as_ref().unwrap().q20_applied);
        assert_eq!(spear_corr.weapon_stats.as_ref().unwrap().physical_dps_q20, None);
    }

    #[test]
    fn parses_unidentified_unique_rare_tiered_and_skips_q20_projection() {
        // 1. Unidentified Unique Diamond (1 header line -> base_type="Diamond", name="")
        let unid_diamond = parse_full_poe2_item(
            "Item Class: Jewels\nRarity: Unique\nDiamond\n--------\nItem Level: 80\n--------\nUnidentified",
            None,
        )
        .expect("parse unidentified diamond");
        assert!(unid_diamond.unidentified);
        assert_eq!(unid_diamond.unidentified_tier, None);
        assert_eq!(unid_diamond.rarity, "Unique");
        assert_eq!(unid_diamond.base_type, "Diamond");
        assert_eq!(unid_diamond.name, "");
        assert_eq!(unid_diamond.item_level, Some(80));

        // 2. Unidentified Unique Heavy Belt (1 header line + implicit mod)
        let unid_belt = parse_full_poe2_item(
            "Item Class: Belts\nRarity: Unique\nHeavy Belt\n--------\nRequires: Level 50\n--------\nItem Level: 82\n--------\n+26 to Strength (implicit)\n--------\nUnidentified",
            None,
        )
        .expect("parse unidentified heavy belt");
        assert!(unid_belt.unidentified);
        assert_eq!(unid_belt.name, "");
        assert_eq!(unid_belt.base_type, "Heavy Belt");
        assert_eq!(unid_belt.mods.len(), 1);
        assert_eq!(unid_belt.mods[0].group, "implicit");

        // 3. Unidentified Tiered Rare forms: header `(Tier 5)`, `Unidentified (Tier 4)`, `Unidentified Tier: 3`
        let tiered_hdr = parse_full_poe2_item(
            "Item Class: Rings\nRarity: Rare\nSapphire Ring (Tier 5)\n--------\nItem Level: 81\n--------\n+25% to Cold Resistance (implicit)\n--------\nUnidentified",
            None,
        )
        .expect("parse tiered header rare");
        assert!(tiered_hdr.unidentified);
        assert_eq!(tiered_hdr.base_type, "Sapphire Ring");
        assert_eq!(tiered_hdr.unidentified_tier, Some(5));

        let tiered_line = parse_full_poe2_item(
            "Item Class: Belts\nRarity: Rare\nHeavy Belt\n--------\nItem Level: 80\n--------\nUnidentified (Tier 4)",
            None,
        )
        .expect("parse unidentified (tier 4)");
        assert!(tiered_line.unidentified);
        assert_eq!(tiered_line.unidentified_tier, Some(4));

        let tiered_prop = parse_full_poe2_item(
            "Item Class: Spears\nRarity: Rare\nAkoyan Spear\n--------\nPhysical Damage: 250-300\nAttacks per Second: 2.00\nUnidentified Tier: 3\n--------\nItem Level: 80",
            None,
        )
        .expect("parse unidentified tier property");
        assert!(tiered_prop.unidentified);
        assert_eq!(tiered_prop.unidentified_tier, Some(3));
        // Q20 guard: unidentified martial weapon MUST NOT project Q20!
        assert!(!tiered_prop.weapon_stats.as_ref().unwrap().q20_applied);
        assert_eq!(tiered_prop.weapon_stats.as_ref().unwrap().physical_dps_q20, None);

        // 4. Q20 guard on unidentified armour vs identified uncorrupted Unique armour
        let unid_chest = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Unique\nFlowing Raiment\n--------\nEnergy Shield: 500\n--------\nItem Level: 82\n--------\nUnidentified",
            None,
        )
        .expect("parse unidentified unique armour");
        assert!(unid_chest.unidentified);
        assert_eq!(unid_chest.name, "");
        assert!(!unid_chest.defense_stats.as_ref().unwrap().q20_applied);
        assert_eq!(unid_chest.defense_stats.as_ref().unwrap().energy_shield_q20, None);

        let id_unique_chest = parse_full_poe2_item(
            "Item Class: Body Armours\nRarity: Unique\nMorior Invictus\nGrand Regalia\n--------\nArmour: 500 (augmented)\n--------\nItem Level: 82",
            None,
        )
        .expect("parse identified uncorrupted unique armour");
        assert!(!id_unique_chest.unidentified);
        assert!(id_unique_chest.defense_stats.as_ref().unwrap().q20_applied);
        assert_eq!(id_unique_chest.defense_stats.as_ref().unwrap().armour_q20, Some(600.0));
    }

    #[test]
    fn utf8_multibyte_property_lines_never_panic_in_prefix_strip() {
        // P1-1: Cyrillic/Turkish/em-dash lines where byte 13 ("Block chance:".len()) splits a char
        assert_eq!(strip_prefix_ignore_ascii_case("Уклонение: 500", "Block chance:"), None);
        assert_eq!(strip_prefix_ignore_ascii_case("Hasar Türü: ğşüöç", "Block chance:"), None);
        assert_eq!(strip_prefix_ignore_ascii_case("Damage: 120—240", "Block chance:"), None);
        assert_eq!(
            strip_prefix_ignore_ascii_case("Block Chance: 32%", "Block chance:"),
            Some(" 32%")
        );

        let raw = "Item Class: Shields\nRarity: Rare\nAegis Guard\nTower Shield\n--------\nУклонение: 500\nHasar Türü: ğşüöç\nDamage: 120—240\n--------\nItem Level: 80";
        let parsed = parse_full_poe2_item(raw, None).expect("parse item with utf-8 property lines");
        assert_eq!(parsed.base_type, "Tower Shield");
    }
}
