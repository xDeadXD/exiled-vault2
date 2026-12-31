use super::{Gear, Result, Values};
use crate::clipboard::{self, ParsedPoe2Item, RichItemMetadata};
use regex::{Captures, Regex};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
pub struct Skill {
    pub kind: String,
    pub tags: Vec<String>,
    pub weapons: Vec<String>,
    pub levels: Vec<f64>,
}
#[derive(Deserialize)]
pub struct Rules {
    pub skills: BTreeMap<String, Skill>,
    pub weapons: BTreeMap<String, (String, Vec<f64>)>,
    pub slots: BTreeMap<String, String>,
    pub one: Vec<String>,
    pub two: Vec<String>,
    pub guards: BTreeMap<String, [f64; 2]>,
    pub metrics: Vec<String>,
    pub tiers: Vec<(f64, String)>,
    targets: BTreeMap<String, Vec<String>>,
}
pub static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../data/build_advisor_rules.json"))
        .expect("advisor rules")
});
const INVALID: &str = "Paste one identified piece of equipment copied from the game.";
static MOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([+-]?\d+(?:\.\d+)?)(%?) (to|increased|reduced) (.+)$").unwrap()
});
static DEFLECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^gain deflection rating equal to (\d{1,3})% of (evasion rating|armour)$").unwrap()
});
static REQ: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(str(?:ength)?|int(?:elligence)?|dex(?:terity)?|level):?\s*(\d+)|(\d+)\s*(str|dex|int)\b").unwrap()
});
static ROLL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((-?\d+)-(-?\d+)\)").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([^{}]+)\}").unwrap());

pub fn slot_supported(name: &str) -> bool {
    matches!(
        name,
        "Weapon 1"
            | "Weapon 2"
            | "Ring 1"
            | "Ring 2"
            | "Ring 3"
            | "Helmet"
            | "Body Armour"
            | "Gloves"
            | "Boots"
            | "Amulet"
            | "Belt"
            | "Flask 1"
            | "Flask 2"
            | "Charm 1"
            | "Charm 2"
            | "Charm 3"
            | "Charm 4"
            | "Charm 5"
            | "Charm 6"
    )
}
fn add(m: &mut Values, k: &str, v: f64) {
    *m.entry(k.into()).or_default() += v
}
fn apply(g: &mut Gear, s: &str) {
    let text = s.trim().to_lowercase();
    if let Some(c) = DEFLECTION.captures(&text) {
        let key = if &c[2] == "armour" {
            "Armour to Deflection"
        } else {
            "Evasion to Deflection"
        };
        if let Ok(amount) = c[1].parse() {
            add(&mut g.raw, key, amount);
        }
        return;
    }
    let sensitive = [
        "resist",
        "strength",
        "dexterity",
        "intelligence",
        "attribute",
        "spirit",
        "reserve",
        "maximum life",
        "deflect",
        "chance to evade",
        "bonded:",
        "grants skill",
    ]
    .iter()
    .any(|k| text.contains(k));
    let Some(c) = MOD.captures(&text) else {
        g.uncertain |= sensitive;
        return;
    };
    let Ok(mut v) = c[1].parse::<f64>() else {
        return;
    };
    if v.abs() > 1e6 {
        g.uncertain = true;
        return;
    }
    if &c[3] == "reduced" {
        v = -v
    }
    let mut target = c[4].to_owned();
    if let Some(skill) = target
        .strip_prefix("level of ")
        .or_else(|| target.strip_prefix("levels of "))
    {
        if skill.len() > 96 || g.raw.len() >= 64 {
            g.uncertain = true;
            return;
        }
        if skill.ends_with("skills") || skill.ends_with("skill gems") {
            add(&mut g.raw, &format!("Levels: {skill}"), v)
        }
        return;
    }
    if &c[2] == "%" && &c[3] != "to" {
        let global = matches!(g.kind.as_str(), "Ring" | "Belt" | "Amulet" | "Quiver");
        if target == "global armour" || global && target == "armour" {
            add(&mut g.raw, "Global Armour", v);
            return;
        }
        if target == "global evasion rating" || global && target == "evasion rating" {
            add(&mut g.raw, "Global Evasion", v);
            return;
        }
    }
    let maximum = target.starts_with("maximum ") && target.contains("resistance");
    if maximum {
        target = target[8..].to_owned()
    }
    let mut matched = false;
    for part in target.split(" and ") {
        let mut key = part.to_owned();
        if target.contains("resistance") && !part.contains("resistance") {
            key.push_str(" resistance")
        }
        if target.contains(" and ") && key.ends_with(" resistances") {
            key.pop();
        }
        if let Some(keys) = RULES.targets.get(&key) {
            for k in keys {
                let res = k.ends_with("Resist");
                let spell = matches!(
                    k.as_str(),
                    "Spell Damage" | "Elemental Damage" | "Cast Speed" | "Spell Crit"
                );
                if (res || spell) != (&c[2] == "%") || spell == (&c[3] == "to") {
                    g.uncertain |= sensitive;
                    continue;
                }
                matched = true;
                if matches!(
                    k.as_str(),
                    "Armour" | "Evasion" | "EnergyShield" | "Ward" | "Spirit"
                ) && g.q20.contains_key(k)
                {
                    continue;
                }
                add(
                    &mut g.raw,
                    &if maximum {
                        format!("{k}Max")
                    } else {
                        k.clone()
                    },
                    v,
                )
            }
        }
    }
    g.uncertain |= sensitive && !matched
}

pub fn clipboard(raw: &str) -> Result<Gear> {
    if raw.contains('\0') || raw.encode_utf16().count() > clipboard::MAX_CLIPBOARD_UTF16_UNITS {
        return Err(INVALID);
    }
    let parsed = clipboard::parse_full_poe2_item(raw, None).map_err(|_| INVALID)?;
    let mut g = parsed_gear(&parsed);
    if g.kind.is_empty() || parsed.unidentified || parsed.tooltip_state.unrevealed {
        return Err(INVALID);
    }
    if let clipboard::LocaleDetectionResult::Resolved { locale, .. } =
        clipboard::detect_clipboard_locale(raw, clipboard::GameLanguageSetting::Auto)
    {
        if locale != clipboard::ClientLocale::En && !parsed.mods.is_empty() {
            g.uncertain = true
        }
    }
    Ok(g)
}
fn parsed_gear(p: &ParsedPoe2Item) -> Gear {
    let tc = p.trade_category.as_deref().unwrap_or("");
    let kind = RULES
        .slots
        .get(tc)
        .cloned()
        .or_else(|| tc.strip_prefix("weapon.").map(str::to_string))
        .unwrap_or_else(|| {
            match tc {
                "flask.charm" => "Charm",
                s if s.starts_with("flask") => "Flask",
                _ => "",
            }
            .to_owned()
        });
    let mut g = Gear {
        kind,
        name: if p.name.is_empty() {
            p.base_type.clone()
        } else {
            p.name.clone()
        },
        ..Default::default()
    };
    if let Some((kind, _)) = RULES.weapons.get(&p.base_type) {
        g.kind = kind.clone();
    } else if g.kind.is_empty() && p.base_type.ends_with(" Shortsword") {
        g.kind = "onesword".into();
    }
    if let Some(d) = &p.defense_stats {
        for (k, a, b) in [
            ("Armour", d.armour, d.effective_armour()),
            ("Evasion", d.evasion, d.effective_evasion()),
            ("EnergyShield", d.energy_shield, d.effective_energy_shield()),
            ("Ward", d.runic_ward, d.effective_runic_ward()),
            ("Block", d.block_chance, d.block_chance),
            ("Spirit", d.spirit, d.spirit),
        ] {
            if let (Some(a), Some(b)) = (a, b) {
                g.raw.insert(k.into(), a);
                g.q20.insert(k.into(), b);
            }
        }
    }
    if let Some(w) = &p.weapon_stats {
        let aps = clipboard::all_locale_profiles().iter().any(|profile| {
            profile
                .clipboard
                .attacks_per_second_labels
                .iter()
                .any(|k| p.raw_text.lines().any(|l| l.starts_with(k)))
        });
        if aps && w.attacks_per_second > 0. && w.total_dps > 0. {
            for (k, v) in [
                ("pDPS", w.physical_dps),
                ("eDPS", w.elemental_dps),
                ("cDPS", w.chaos_dps),
                ("Weapon DPS", w.total_dps),
                ("APS", w.attacks_per_second),
            ] {
                g.raw.insert(k.into(), v);
            }
            g.q20.insert("pDPS".into(), w.effective_physical_dps());
            g.q20.insert("Weapon DPS".into(), w.effective_total_dps());
        }
        if let Some(c) = w.crit_chance {
            g.raw.insert("Crit Chance".into(), c);
        }
        if let Some(c) = w.reload_time {
            g.raw.insert("Reload".into(), c);
        }
    }
    if let Some(s) = p.sockets {
        g.raw.insert("Sockets".into(), s.into());
    }
    for req in &p.requirements {
        for c in REQ.captures_iter(req) {
            let key = c
                .get(1)
                .or_else(|| c.get(4))
                .unwrap()
                .as_str()
                .to_ascii_lowercase();
            let value = c.get(2).or_else(|| c.get(3)).unwrap().as_str();
            if let Ok(n) = value.parse() {
                g.requirements.insert(
                    match &key[..3] {
                        "str" => "Str",
                        "int" => "Int",
                        "dex" => "Dex",
                        _ => "Level",
                    }
                    .into(),
                    n,
                );
            }
        }
    }
    if let Some(l) = p.requires_level {
        g.requirements.insert("Level".into(), l.into());
    }
    for m in &p.mods {
        apply(&mut g, &m.text)
    }
    for l in p.raw_text.lines() {
        if let Some(v) = l.strip_prefix("Charm Slots: ").and_then(|s| s.parse().ok()) {
            g.raw.insert("Charm Slots".into(), v);
        }
    }
    g
}

pub fn from_export(raw: &str, slot: &str) -> Result<Gear> {
    let lines: Vec<_> = raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let rarity = lines
        .first()
        .and_then(|l| l.strip_prefix("Rarity: "))
        .ok_or(INVALID)?;
    let n = if matches!(
        rarity.to_ascii_uppercase().as_str(),
        "RARE" | "UNIQUE" | "RELIC"
    ) {
        3
    } else {
        2
    };
    if lines.len() < n {
        return Err(INVALID);
    }
    let mut head = lines[..n].join("\n");
    if !slot.starts_with("Weapon") {
        let class = match slot.split(' ').next().unwrap() {
            "Ring" => "Rings",
            "Charm" => "Charms",
            "Flask" => "Flasks",
            _ => slot,
        };
        head = format!("Item Class: {class}\n{head}");
    }
    let mut props = vec![];
    let mut mods = vec![];
    let mut states = vec![];
    let mut req = vec![];
    let mut uncertain = false;
    let mut missing_property = false;
    let mut implicit = 0;
    let mut variant = "";
    for &l in &lines[n..] {
        let (k, v) = l.split_once(": ").unwrap_or(("", l));
        match k {
            "Item Level"
            | "Armour"
            | "Evasion Rating"
            | "Energy Shield"
            | "Runic Ward"
            | "Spirit"
            | "Charm Slots"
            | "Physical Damage"
            | "Elemental Damage"
            | "Fire Damage"
            | "Cold Damage"
            | "Lightning Damage"
            | "Chaos Damage"
            | "Attacks per Second"
            | "Critical Hit Chance"
            | "Critical Strike Chance"
            | "Sockets"
            | "Reload Time" => props.push(l.to_owned()),
            "Evasion" => props.push(format!("Evasion Rating: {v}")),
            "Quality" => props.push(format!("Quality: +{}%", v.trim_matches(['+', '%']))),
            "LevelReq" => req.push(format!("Level: {v}")),
            "Variant" => variant = v,
            "Implicits" => implicit = v.parse::<usize>().map_err(|_| INVALID)?,
            "Unique ID" | "Crafted" | "Prefix" | "Suffix" | "Rune" | "Source" | "Base Type Id"
            | "League" | "Variant Alt" | "Version" | "Selected Variant" | "Base Variant" => {
                continue
            }
            "CatalystQuality" | "Catalyst" | "QualityType" => {
                uncertain = true;
                missing_property = true;
            }
            _ if matches!(
                l,
                "Corrupted" | "Mirrored" | "Twice Corrupted" | "Unidentified"
            ) =>
            {
                states.push(l.to_owned())
            }
            _ => {
                let mut roll = vec![];
                let mut skip = false;
                let mut suffix = if implicit > 0 { " (implicit)" } else { "" };
                implicit = implicit.saturating_sub(1);
                for c in TAG.captures_iter(l) {
                    if let Some(r) = c[1].strip_prefix("range:") {
                        roll = r.split(',').filter_map(|n| n.parse::<f64>().ok()).collect()
                    }
                    if let Some(ids) = c[1].strip_prefix("variant:") {
                        skip = !ids.split(',').any(|id| id == variant);
                        uncertain |= variant.is_empty()
                    }
                    if &c[1] == "rune" {
                        suffix = " (rune)"
                    }
                }
                if skip {
                    continue;
                }
                let stripped = TAG.replace_all(l, "");
                let mut index = 0;
                let mut missing = false;
                let text = ROLL.replace_all(&stripped, |c: &Captures| {
                    let r = roll.get(if roll.len() == 1 { 0 } else { index }).copied();
                    index += 1;
                    if let (Some(r), Ok(a), Ok(b)) = (r, c[1].parse::<i32>(), c[2].parse::<i32>()) {
                        if (0.0..=1.0).contains(&r) {
                            return ((a as f64 + r * (b as f64 - a as f64) + 0.5).floor())
                                .to_string();
                        }
                    }
                    missing = true;
                    String::new()
                });
                missing_property |= missing && !text.contains("Bonded:");
                if missing || text.contains("Bonded:") {
                    uncertain = true;
                    continue;
                }
                mods.push(format!("{text}{suffix}"))
            }
        }
    }
    let rebuilt = if slot.starts_with("Weapon") && !states.iter().any(|s| s == "Unidentified") {
        super::weapon::reconstruct(
            lines[n - 1],
            &lines[n..],
            &mut props,
            &mods,
            missing_property,
        )
    } else {
        None
    };
    for part in [props, req, mods, states] {
        if !part.is_empty() {
            head.push_str("\n--------\n");
            head.push_str(&part.join("\n"))
        }
    }
    let p = clipboard::parse_full_poe2_item_with_locale(&head, None, clipboard::ClientLocale::En)
        .map_err(|_| INVALID)?;
    let mut g = parsed_gear(&p);
    if !slot.starts_with("Weapon") {
        g.kind = slot.trim_end_matches(char::is_numeric).trim().to_owned()
    }
    if let Some(kind) = rebuilt {
        g.kind = kind;
        g.reconstructed = true;
    }
    if g.kind.is_empty() {
        g.kind = "unknown".into()
    }
    g.uncertain |= uncertain || p.unidentified;
    Ok(g)
}

pub fn listing(json: &str, twice: bool) -> Result<Gear> {
    if json.len() > 131072 {
        return Err(INVALID);
    }
    let m: RichItemMetadata = serde_json::from_str(json).map_err(|_| INVALID)?;
    if m.base_type.is_empty()
        || m.properties
            .iter()
            .any(|s| s.to_lowercase().starts_with("unidentified"))
        || m.tooltip_state.as_ref().is_some_and(|s| s.unrevealed)
    {
        return Err(INVALID);
    }
    let mut text = format!("Rarity: {}\n", m.rarity);
    if matches!(m.rarity.to_ascii_lowercase().as_str(), "rare" | "unique") {
        text.push_str(&format!(
            "{}\n",
            if m.name.is_empty() {
                &m.base_type
            } else {
                &m.name
            }
        ))
    }
    text.push_str(&m.base_type);
    if !m.item_class.is_empty() {
        text = format!("Item Class: {}\n{text}", m.item_class);
    }
    let mut props = m.properties;
    if let Some(q) = m.quality {
        if !props.iter().any(|s| s.starts_with("Quality:")) {
            props.push(format!("Quality: +{q}%"))
        }
    }
    for (lines, tag) in [
        (props, ""),
        (m.requirements, ""),
        (m.enchant_mods, " (enchant)"),
        (m.rune_mods, " (rune)"),
        (m.implicit_mods, " (implicit)"),
        (m.fractured_mods, " (fractured)"),
        (m.explicit_mods, ""),
        (m.crafted_mods, " (crafted)"),
        (m.desecrated_mods, " (desecrated)"),
    ] {
        if !lines.is_empty() {
            text.push_str("\n--------");
            for line in lines {
                text.push_str(&format!("\n{line}{tag}"))
            }
        }
    }
    if twice || m.corrupted {
        text.push_str("\n--------\nCorrupted")
    }
    clipboard(&text)
}
