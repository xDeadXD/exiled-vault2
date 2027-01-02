use super::locales::{label_matches_any, split_localized_kv, ClipboardLocalePack};
use super::parser::ParsedPoe2Item;
use serde::{Deserialize, Serialize};

/// Official Path of Exile 2 Vaal Uniques that carry the Vaal nameplate crest in-game.
pub const VAAL_UNIQUE_NAMES: &[&str] = &[
    "Apep's Supremacy",
    "Atziri's Acuity",
    "Atziri's Contempt",
    "Atziri's Disdain",
    "Atziri's Rule",
    "Atziri's Splendour",
    "Atziri's Step",
    "Belly of the Beast",
    "Bloodbarrier",
    "Collapsing Horizon",
    "Constricting Command",
    "Cornathaum",
    "Corona of the Red Sun",
    "Coward's Legacy",
    "Demon Stitcher",
    "Doryani's Prototype",
    "Dream Fragments",
    "Drillneck",
    "Flesh Crucible",
    "Glimpse of Chaos",
    "Greed's Embrace",
    "Hateforge",
    "Idle Hands",
    "Mahuxotl's Machination",
    "Mask of the Stitched Demon",
    "Plaguefinger",
    "Powertread",
    "Quatl's Molt",
    "Quecholli",
    "Rathpith Globe",
    "Rearguard",
    "Redflare Conduit",
    "Rise of the Phoenix",
    "Saitha's Spear",
    "Seed of Cataclysm",
    "Serpent's Egg",
    "Serpent's Lesson",
    "Shackles of the Wretched",
    "Snakebite",
    "Snakepit",
    "Soul Mantle",
    "Soul Tether",
    "Spiteful Floret",
    "Tetzlapokal's Desire",
    "The Adorned",
    "The Covenant",
    "The Flesh Poppet",
    "The Vertex",
    "Viper's Pledge",
    "Zalatl's Ire",
    "Zerphi's Genesis",
    "Zerphi's Serape",
];

pub fn is_vaal_unique_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && VAAL_UNIQUE_NAMES
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct TooltipState {
    pub forge_kind: Option<String>,
    pub is_verisium: bool,
    pub foil: bool,
    pub sanctified: bool,
    pub fractured: bool,
    pub desecrated: bool,
    pub crafted: bool,
    pub cultivated: bool,
    pub mutated: bool,
    pub vaal_unique: bool,
    pub unrevealed: bool,
    pub veiled_lines: Vec<String>,
    pub descriptions: Vec<String>,
    pub instructions: Vec<String>,
    pub display_properties: Vec<DisplayProperty>,
    pub display_mods: Vec<DisplayMod>,
    // Capture item-level evidence once, before deriving flags from the current mod list.
    #[serde(skip)]
    pub footer: Option<FooterEvidence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FooterEvidence {
    fractured: bool,
    sanctified: bool,
    cultivated: bool,
    mutated: bool,
    vaal_unique: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayProperty {
    pub kind: String,
    pub text: String,
    pub augmented: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayMod {
    pub group: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Decoration {
    pub cultivated: bool,
    pub mutated: bool,
    pub sanctified: bool,
}

impl Decoration {
    pub fn record(&mut self, token: &str) {
        match token {
            "cultivated" => self.cultivated = true,
            "mutated" => self.mutated = true,
            "sanctified" => self.sanctified = true,
            _ => {}
        }
    }
}

impl TooltipState {
    pub fn set_base(&mut self, base: &str, rarity: &str) {
        let prefix = base
            .trim()
            .split_once(' ')
            .map(|(word, _)| word.to_ascii_lowercase());
        self.forge_kind = prefix.filter(|p| {
            !matches!(rarity, "Currency" | "Gem")
                && matches!(p.as_str(), "runeforged" | "runemastered")
        });
        self.is_verisium = self.forge_kind.is_some();
    }

    pub fn instruction(&mut self, line: &str) {
        let lower = line.to_ascii_lowercase();
        let target = if [
            "right click",
            "shift click",
            "place into",
            "place this item ",
            "can be used in",
            "can only be equipped",
            "travel to ",
            "take this item to the well of souls",
        ]
        .iter()
        .any(|s| lower.starts_with(s))
        {
            &mut self.instructions
        } else {
            &mut self.descriptions
        };
        if !target.iter().any(|text| text == line) {
            target.push(line.to_string());
        }
    }

    pub fn property(&mut self, line: &str, pack: &ClipboardLocalePack) {
        let Some((label, value)) = split_localized_kv(line) else {
            return;
        };
        let fields = [
            ("physical_damage", &pack.physical_damage_labels),
            ("elemental_damage", &pack.elemental_damage_labels),
            ("fire_damage", &pack.fire_damage_labels),
            ("cold_damage", &pack.cold_damage_labels),
            ("lightning_damage", &pack.lightning_damage_labels),
            ("chaos_damage", &pack.chaos_damage_labels),
            ("reload_time", &pack.reload_time_labels),
            ("radius", &pack.radius_labels),
            ("limited_to", &pack.limited_to_labels),
            ("area_level", &pack.area_level_labels),
            ("stack_size", &pack.stack_size_labels),
            ("crit_chance", &pack.crit_chance_labels),
            ("attacks_per_second", &pack.attacks_per_second_labels),
            ("armour", &pack.armour_labels),
            ("evasion", &pack.evasion_labels),
            ("energy_shield", &pack.energy_shield_labels),
            ("ward", &pack.ward_labels),
            ("block", &pack.block_labels),
            ("spirit", &pack.spirit_labels),
            ("sockets", &pack.sockets_labels),
            ("level", &pack.level_labels),
            ("item_level", &pack.item_level_labels),
            ("quality", &pack.quality_labels),
            ("waystone_tier", &pack.waystone_tier_labels),
            (
                "waystone_monster_level",
                &pack.waystone_monster_level_labels,
            ),
            ("waystone_revives", &pack.waystone_revives_labels),
            ("waystone_item_rarity", &pack.waystone_item_rarity_labels),
            ("waystone_pack_size", &pack.waystone_pack_size_labels),
            (
                "waystone_monster_rarity",
                &pack.waystone_monster_rarity_labels,
            ),
            (
                "waystone_monster_effectiveness",
                &pack.waystone_monster_effectiveness_labels,
            ),
            ("waystone_drop_chance", &pack.waystone_drop_chance_labels),
            (
                "waystone_magic_monsters",
                &pack.waystone_magic_monsters_labels,
            ),
            (
                "waystone_rare_monsters",
                &pack.waystone_rare_monsters_labels,
            ),
            (
                "waystone_magic_pack_size",
                &pack.waystone_magic_pack_size_labels,
            ),
            ("waystone_delirious", &pack.waystone_delirious_labels),
            ("remaining_uses", &pack.remaining_uses_labels),
        ];
        let stem = label
            .split_once('(')
            .map(|(prefix, _)| prefix.trim())
            .unwrap_or(label);
        let kind = if label_matches_any(stem, &pack.quality_labels) {
            "quality"
        } else if matches!(
            label.to_ascii_lowercase().as_str(),
            "gem sockets" | "support gem sockets"
        ) {
            "sockets"
        } else {
            fields
                .iter()
                .find(|(_, labels)| label_matches_any(label, labels))
                .map(|(name, _)| *name)
                .unwrap_or("other")
        };
        let lower = value.to_lowercase();
        self.display_properties.push(DisplayProperty {
            kind: kind.to_owned(),
            text: line.to_string(),
            augmented: pack
                .augmented_tokens
                .iter()
                .any(|t| !t.is_empty() && lower.contains(&t.to_lowercase())),
        });
    }
}

impl ParsedPoe2Item {
    pub(super) fn refresh_tooltip(&mut self) {
        let state = &mut self.tooltip_state;
        state.set_base(&self.base_type, &self.rarity);
        let source = *state.footer.get_or_insert(FooterEvidence {
            fractured: state.fractured,
            sanctified: state.sanctified,
            cultivated: state.cultivated,
            mutated: state.mutated,
            vaal_unique: state.vaal_unique,
        });
        state.fractured = source.fractured;
        state.sanctified = source.sanctified;
        state.mutated = source.mutated;
        state.cultivated = source.cultivated;
        state.vaal_unique = source.vaal_unique;
        state.crafted = false;
        state.desecrated = state.unrevealed;
        state.display_mods.clear();
        for m in &self.mods {
            state.fractured |= m.group == "fractured";
            state.desecrated |= m.group == "desecrated";
            state.crafted |= m.group == "crafted";
            state.sanctified |= m.sanctified;
            state.cultivated |= m.cultivated;
            state.mutated |= m.mutated;
            if m.group != "skill" {
                let group = if m.cultivated {
                    "cultivated"
                } else if m.mutated {
                    "mutated"
                } else {
                    &m.group
                };
                state.display_mods.push(DisplayMod {
                    group: group.to_string(),
                    text: m.text.clone(),
                });
            }
        }
        state.vaal_unique |= self.rarity == "Unique"
            && (state.cultivated || state.mutated || is_vaal_unique_name(&self.name));
    }
}
