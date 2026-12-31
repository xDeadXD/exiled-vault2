use super::{facts::RULES, Build, Gear, Preferences, Values};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, future::Future};

mod avoidance;

fn global_key(k: &str) -> Option<&'static str> {
    match k {
        "Armour" => Some("Global Armour"),
        "Evasion" => Some("Global Evasion"),
        _ => None,
    }
}

pub type Slots = BTreeMap<String, Gear>;
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PreparedBuild {
    pub base: Build,
    pub current: Slots,
    pub preferences: Preferences,
    pub sums: Values,
    pub totals: Values,
    pub normalized: Values,
    pub primary: String,
}
#[derive(Debug, Serialize, Clone)]
pub struct Row {
    pub metric: String,
    pub total: bool,
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    pub percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scaling: Option<[f64; 2]>,
}
#[derive(Debug, Serialize, Clone, Default)]
pub struct Comparison {
    pub slot: String,
    pub equipped: String,
    pub skill: String,
    pub assumptions: Vec<String>,
    pub legal: bool,
    pub warnings: Vec<String>,
    pub rows: Vec<Row>,
    pub metric: Option<String>,
    pub gain: Option<f64>,
    pub tier: Option<String>,
    pub actual: bool,
    pub basis: Option<String>,
    #[serde(skip)]
    severe: usize,
    #[serde(skip)]
    uncertain: usize,
}
pub trait BuildUpgradeEvaluator: Send + Sync {
    fn evaluate(&self, build: &PreparedBuild, candidate: &Gear, actual: bool) -> Vec<Comparison>;
}
pub struct EstimateEvaluator;
pub struct OwnedSwap {
    pub revision: u64,
    pub slot: String,
    pub xml: String,
    pub candidate: String,
    pub actual: bool,
}
pub struct ExactPair {
    pub before: Values,
    pub after: Values,
}
pub trait ExactRefiner: Send + Sync {
    fn refine(
        &self,
        swap: OwnedSwap,
        cancel: tokio::sync::watch::Receiver<bool>,
    ) -> impl Future<Output = super::Result<ExactPair>> + Send;
}
fn val(values: &Values, k: &str) -> f64 {
    values.get(k).copied().unwrap_or_default()
}
fn value(g: &Gear, k: &str, actual: bool) -> f64 {
    if !actual {
        if let Some(v) = g.q20.get(k) {
            return *v;
        }
    }
    val(&g.raw, k)
}
fn sum(slots: &Slots, actual: bool) -> Values {
    let mut out = Values::new();
    for (name, g) in slots {
        if name.starts_with("Charm") || name.starts_with("Flask") || name == "Ring 3" {
            continue;
        }
        for k in g.raw.keys() {
            *out.entry(k.clone()).or_default() += value(g, k, actual)
        }
    }
    out
}
impl PreparedBuild {
    pub fn new(base: Build, overrides: Slots, mut preferences: Preferences) -> Self {
        if preferences.offence.is_empty() {
            preferences.offence.clone_from(&base.inferred_offence);
        }
        let mut current = base.gear.clone();
        current.extend(overrides);
        let sums = sum(&base.gear, true);
        let totals = sum(&current, true);
        let normalized = sum(&current, false);
        let mut primary = "Life";
        let mut best = 0.;
        for k in ["EnergyShield", "Armour", "Evasion", "Ward"] {
            let t = val(&base.stats, k);
            if t > 0. {
                let share = (val(&sums, k) / t).min(1.);
                if share > best {
                    primary = k;
                    best = share
                }
            }
        }
        let primary = if RULES.guards.contains_key(&preferences.primary) {
            preferences.primary.clone()
        } else {
            primary.to_owned()
        };
        Self {
            base,
            current,
            preferences,
            sums,
            totals,
            normalized,
            primary,
        }
    }
    fn adjusted(&self, k: &str) -> Option<f64> {
        Some(self.base.stats.get(k)? + val(&self.totals, k) - val(&self.sums, k))
    }
}
fn one(k: &str) -> bool {
    RULES.one.iter().any(|s| s == k)
}
fn two(k: &str) -> bool {
    RULES.two.iter().any(|s| s == k)
}
fn off(k: &str) -> bool {
    matches!(k, "Focus" | "Shield" | "Buckler" | "Quiver" | "sceptre")
}
pub fn slots(k: &str) -> Vec<&str> {
    match k {
        "Ring" => vec!["Ring 1", "Ring 2"],
        "Flask" => vec!["Flask 1", "Flask 2"],
        "Charm" => vec![
            "Charm 1", "Charm 2", "Charm 3", "Charm 4", "Charm 5", "Charm 6",
        ],
        "wand" | "spear" => vec!["Weapon 1"],
        _ if one(k) => vec!["Weapon 1", "Weapon 2"],
        _ if two(k) || k == "trap" => vec!["Weapon 1"],
        _ if off(k) => vec!["Weapon 2"],
        _ if RULES.slots.values().any(|s| s == k) => vec![k],
        _ => vec![],
    }
}
pub fn legal(current: &Slots, slot: &str, k: &str) -> bool {
    if !slots(k).contains(&slot) {
        return false;
    }
    if !slot.starts_with("Weapon") {
        return true;
    }
    let hand = |name: &str| {
        if slot == name {
            k
        } else {
            current.get(name).map_or("", |g| g.kind.as_str())
        }
    };
    let (a, b) = (hand("Weapon 1"), hand("Weapon 2"));
    if a == "bow" {
        return matches!(b, "" | "Quiver");
    }
    if two(a) {
        return b.is_empty();
    }
    if !one(a) && !a.is_empty() {
        return false;
    }
    b.is_empty()
        || b != "Quiver"
            && (off(b)
                || one(b)
                    && !matches!(b, "spear" | "wand")
                    && !matches!(a, "wand" | "sceptre" | ""))
}
pub fn tier(g: f64, warning: bool) -> &'static str {
    let g = (g * 1e6).round() / 1e6;
    if warning && g >= 0.5 {
        return "Sidegrade";
    }
    RULES
        .tiers
        .iter()
        .find(|(t, _)| g >= *t)
        .map_or("Downgrade", |(_, name)| name)
}
impl Comparison {
    fn row(&mut self, k: &str, a: f64, b: f64, total: bool) -> Option<f64> {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        let percent = (a > 0.)
            .then(|| 100. * (b - a) / a)
            .filter(|p| p.is_finite());
        self.rows.push(Row {
            metric: k.into(),
            before: a,
            after: b,
            delta: b - a,
            percent,
            scaling: None,
            total,
        });
        percent
    }
    fn warn(&mut self, message: &str, confirmed: bool) {
        self.warnings.push(message.into());
        if confirmed {
            self.severe += 1
        } else {
            self.uncertain += 1
        }
    }
    // Keep the exported max hit as the anchor. Scale the life/ES pool once,
    // then apply the change in armour or in the appropriate resistance.
    fn max_hits(&mut self, b: &PreparedBuild) {
        let stats = &b.base.stats;
        let Some(life) = stats
            .get("LifeRecoverable")
            .or_else(|| stats.get("LifeUnreserved"))
            .or_else(|| stats.get("Life"))
            .copied()
        else {
            return;
        };
        let es = val(stats, "EnergyShield");
        let base_pool = life + es;
        if base_pool <= 0. {
            return;
        }
        let pair = |metric: &str, initial: f64| {
            self.rows
                .iter()
                .find(|r| r.total && r.metric == metric)
                .map_or([initial; 2], |r| [r.before, r.after])
        };
        let life_delta = pair("Life", val(stats, "Life")).map(|v| v - val(stats, "Life"));
        let shields = pair("EnergyShield", es);
        let pool = [
            life + life_delta[0] + shields[0],
            life + life_delta[1] + shields[1],
        ];
        if pool.iter().any(|v| *v <= 0.) {
            return;
        }
        let armour = val(stats, "Armour");
        let armours = pair("Armour", armour);
        let mut result = Vec::new();
        if let Some(&start) = stats.get("PhysicalMaximumHitTaken").filter(|n| **n > 0.) {
            // Solve H * (1 - A / (A + 10 H)) = pool, up to the 90% cap.
            let phys =
                |p: f64, a: f64| ((p + (p * p + 0.4 * p * a.max(0.)).sqrt()) * 0.5).min(p * 10.);
            let anchor = phys(base_pool, armour);
            let projected = [0, 1].map(|i| start * (phys(pool[i], armours[i]) / anchor));
            result.push(("Physical Max Hit", projected));
        }
        let mut elements = vec![];
        for (key, label) in [
            ("Fire", "Fire Max Hit"),
            ("Cold", "Cold Max Hit"),
            ("Lightning", "Lightning Max Hit"),
        ] {
            let stat = format!("{key}MaximumHitTaken");
            let Some(&start) = stats
                .get(&stat)
                .or_else(|| stats.get("ElementalMaximumHitTaken"))
                .filter(|v| **v > 0.)
            else {
                continue;
            };
            let k = format!("{key}Resist");
            let Some(&resist) = stats.get(&k) else {
                continue;
            };
            if self
                .warnings
                .iter()
                .any(|w| w.contains(&format!("{key} resistance may")))
            {
                continue;
            }
            let resists = pair(&k, resist);
            if resist >= 100. || resists.iter().any(|v| *v >= 100.) {
                continue;
            }
            let projected = [0, 1]
                .map(|i| start * (pool[i] / base_pool) * ((100. - resist) / (100. - resists[i])));
            elements.push((label, projected));
        }
        if elements.len() == 3 {
            let minimum = [0, 1].map(|i| {
                elements
                    .iter()
                    .map(|(_, pair)| pair[i])
                    .fold(f64::INFINITY, f64::min)
            });
            result.push(("Elemental Max Hit", minimum));
            if elements.iter().all(|(_, p)| *p == minimum) {
                elements.clear()
            }
        }
        result.extend(elements);
        if !result.is_empty() {
            self.assumptions.push("Max hit uses your imported limits, Life, ES, armour and resistances. Other mitigation stays fixed. Elemental shows the weakest element.".into());
        }
        for (metric, [before, after]) in result {
            self.row(metric, before, after, true);
        }
    }
    fn safety(&mut self, b: &PreparedBuild, old: &Gear, new: &Gear) {
        let net = |k: &str| value(new, k, true) - value(old, k, true);
        if old.uncertain
            || new.uncertain
            || b.base.conflict
            || b.current.iter().any(|(s, g)| {
                s == "Ring 3" || g.active && (s.starts_with("Flask") || s.starts_with("Charm"))
            })
        {
            self.warn("Check conditional bonuses", false)
        }
        for name in ["Fire", "Cold", "Lightning", "Chaos"] {
            let k = format!("{name}Resist");
            let max = format!("{k}Max");
            let change = net(&k);
            let extra = net(&max);
            let uncertain = format!("Check {name} resistance");
            let Some(display) = b.base.stats.get(&k) else {
                if change < 0. || extra < 0. {
                    self.warn(&uncertain, false)
                }
                continue;
            };
            let over = b
                .base
                .stats
                .get(&format!("{k}OverCap"))
                .filter(|s| **s >= 0.);
            let cap = b
                .base
                .stats
                .get(&max)
                .copied()
                .unwrap_or(if over.is_some_and(|v| *v > 0.) {
                    *display
                } else {
                    75.
                })
                + val(&b.totals, &max)
                - val(&b.sums, &max);
            let drift = val(&b.totals, &k) - val(&b.sums, &k);
            let raw = b
                .base
                .stats
                .get(&format!("{k}Total"))
                .copied()
                .or_else(|| over.map(|x| x + display))
                .or_else(|| (*display < cap).then_some(*display));
            let Some(raw) = raw else {
                if change < 0. || extra < 0. || drift < 0. {
                    self.warn(&format!("{name} resistance may fall below cap"), false)
                }
                continue;
            };
            let a = (raw + drift).min(cap);
            let after = (raw + drift + change).min(cap + extra);
            self.row(&k, a, after, true);
            if extra < 0. || after < a && after < cap + extra {
                self.warn(&format!("{name} resistance drops"), true)
            }
        }
        for k in ["Str", "Dex", "Int"] {
            let req = val(&new.requirements, k);
            let Some(a) = b.adjusted(k) else {
                if req > 0. || net(k) < 0. {
                    self.warn(&format!("Check {k}"), false)
                }
                continue;
            };
            let after = a + net(k);
            self.row(k, a, after, true);
            let lost = b.current.iter().any(|(s, g)| {
                *s != self.slot && {
                    let required = val(&g.requirements, k) + value(g, k, true);
                    required > a.min(after) && required <= a
                }
            });
            if req > 0. && a - value(old, k, true) < req || lost {
                self.warn(&format!("Needs more {k}"), true)
            } else if after < a
                && b.base
                    .stats
                    .get(&format!("Req{k}"))
                    .is_none_or(|v| after < *v)
            {
                self.warn(&format!("Check {k} requirements"), false)
            }
        }
        if let Some(l) = new.requirements.get("Level") {
            if b.base.level.is_none_or(|v| (v as f64) < *l) {
                self.warn("Check level requirement", b.base.level.is_some())
            }
        }
        if net("Spirit") < 0. {
            if let Some(free) = b.base.stats.get("SpiritUnreserved") {
                let free = free + val(&b.totals, "Spirit") - val(&b.sums, "Spirit");
                self.row("Free Spirit", free, free + net("Spirit"), true);
                if free + net("Spirit") < 0. {
                    self.warn("Not enough Spirit", true)
                }
            } else {
                self.warn("Check Spirit reservation", false)
            }
        }
        if net("Charm Slots") < 0. {
            self.warn("Check charm slots", false)
        }
    }
}

const CHANNELS: [(&str, &str); 3] = [
    ("pDPS", "PhysicalDPS"),
    ("eDPS", "ElementalDPS"),
    ("cDPS", "ChaosDPS"),
];
fn has_channels(s: &Values) -> bool {
    let total = val(s, "TotalDPS");
    let sum: f64 = CHANNELS.iter().map(|(_, k)| val(s, k)).sum();
    total > 0.
        && (total - sum).abs() <= 0.01 * total
        && CHANNELS
            .iter()
            .all(|(_, k)| s.contains_key(*k) && val(s, k) >= 0.)
}
fn ratio(s: &Values, old: &Values, new: &Values) -> Option<f64> {
    if has_channels(s) {
        let sum: f64 = CHANNELS.iter().map(|(_, k)| val(s, k)).sum();
        let mut r = 0.;
        for (k, p) in CHANNELS {
            if val(old, k) <= 0. {
                if val(s, p) > 0. || val(new, k) > 0. {
                    return None;
                }
            } else {
                r += val(s, p) / sum * val(new, k) / val(old, k)
            }
        }
        Some(r)
    } else {
        let before = val(old, "Weapon DPS");
        (before > 0.).then(|| val(new, "Weapon DPS") / before)
    }
}
fn applicable_levels(vals: &Values, skill: &super::facts::Skill) -> f64 {
    vals.iter()
        .filter_map(|(k, v)| {
            let target = k.strip_prefix("Levels: ")?;
            let target = target.strip_prefix("all ").unwrap_or(target);
            let tag = target
                .strip_suffix(" skills")
                .or_else(|| target.strip_suffix(" skill gems"))
                .unwrap_or(target);
            (matches!(tag, "skills" | "skill gems")
                || tag == skill.kind
                || skill.tags.iter().any(|k| k == tag))
            .then_some(*v)
        })
        .sum()
}
fn level_factors(
    b: &PreparedBuild,
    old: &Gear,
    new: &Gear,
    c: &mut Comparison,
) -> Option<(f64, f64)> {
    let changed = old
        .raw
        .keys()
        .chain(new.raw.keys())
        .any(|k| k.starts_with("Levels:") && val(&old.raw, k) != val(&new.raw, k));
    let Some(skill) = RULES.skills.get(&b.base.skill) else {
        return (!changed).then_some((1., 1.));
    };
    if changed && (skill.kind == "spell") != (b.preferences.offence == "spell") {
        return None;
    }
    let original = applicable_levels(&b.sums, skill);
    let before = applicable_levels(&b.totals, skill);
    let after = before + applicable_levels(&new.raw, skill) - applicable_levels(&old.raw, skill);
    if before == original && after == original {
        return Some((1., 1.));
    }
    let base = b.base.skill_level? as f64;
    let at = |plus: f64| {
        let level = base + plus;
        if level.fract() != 0. || level < 1. {
            return None;
        }
        skill
            .levels
            .get((level as usize) - 1)
            .copied()
            .filter(|n| *n > 0.)
    };
    let anchor = at(original)?;
    let factors = (at(before)? / anchor, at(after)? / anchor);
    c.row("Skill Level", base + before, base + after, true);
    c.assumptions
        .push("Uses the selected skill’s base damage at each gem level.".into());
    Some(factors)
}
fn offence(
    b: &PreparedBuild,
    old: &Gear,
    new: &Gear,
    actual: bool,
    c: &mut Comparison,
) -> Option<[f64; 4]> {
    if b.base.conflict
        || old.kind == "unknown"
        || b.preferences.offence == "off"
        || old.kind != new.kind
            && (!one(&old.kind) || !one(&new.kind))
            && b.preferences.offence != "spell"
    {
        return None;
    }
    let s = &b.base.stats;
    let hit = s
        .get("TotalDPS")
        .copied()
        .unwrap_or_else(|| val(s, "AverageDamage") * val(s, "Speed"));
    if hit <= 0. {
        return None;
    }
    let mut baseline = val(s, "CombinedDPS").max(hit);
    if b.base.single_skill {
        baseline = baseline.max(val(s, "FullDPS"))
    }
    let current = if actual { &b.totals } else { &b.normalized };
    let (la, lz) = level_factors(b, old, new, c)?;
    let (before, after) = match b.preferences.offence.as_str() {
        "attack" | "alternating" if !one(&new.kind) && !two(&new.kind) && la != lz => {
            let anchor = if b.sums.contains_key("Weapon DPS") {
                &b.sums
            } else {
                &b.totals
            };
            let factor = ratio(s, anchor, current).unwrap_or(1.);
            (factor, factor)
        }
        "attack" | "alternating" => {
            if RULES.skills.get(&b.base.skill).is_some_and(|skill| {
                skill.kind == "attack"
                    && !skill.weapons.is_empty()
                    && !skill.weapons.contains(&new.kind)
            }) {
                return None;
            }
            if !old.raw.contains_key("Weapon DPS")
                || !new.raw.contains_key("Weapon DPS")
                || value(old, "Reload", true) != value(new, "Reload", true)
            {
                return None;
            }
            if b.current
                .get("Weapon 2")
                .is_some_and(|g| one(&g.kind) && !off(&g.kind))
                && (b.preferences.offence != "alternating"
                    || !b.current["Weapon 2"].raw.contains_key("Weapon DPS"))
            {
                return None;
            }
            if b.preferences.offence == "alternating"
                && !b
                    .current
                    .get("Weapon 1")
                    .is_some_and(|g| g.raw.contains_key("Weapon DPS"))
            {
                return None;
            }
            let mut next = current.clone();
            for k in ["pDPS", "eDPS", "cDPS", "Weapon DPS"] {
                next.insert(
                    k.into(),
                    val(current, k) + value(new, k, actual) - value(old, k, actual),
                );
            }
            // Missing local ranges in a PoB export can be supplied by a manual
            // paste of the currently equipped weapon. Never substitute the candidate.
            let anchor = if b.sums.contains_key("Weapon DPS") {
                &b.sums
            } else {
                &b.totals
            };
            if old.reconstructed {
                c.assumptions
                    .push("Equipped damage uses the weapon base and local modifiers.".into());
            }
            let a = ratio(s, anchor, current)?;
            let mut z = ratio(s, anchor, &next)?;
            if b.preferences.offence == "attack" {
                let chance = val(s, "CritChance");
                let mult = val(s, "CritMultiplier");
                let prev = val(&old.raw, "Crit Chance");
                let next = val(&new.raw, "Crit Chance");
                if chance > 0.
                    && chance < 100.
                    && mult > 1.
                    && prev > 0.
                    && next > 0.
                    && prev != next
                {
                    let expected = |v: f64| 1. + v.min(100.) / 100. * (mult - 1.);
                    z *= expected(chance * next / prev) / expected(chance);
                }
            }
            (a, z)
        }
        "spell" => {
            let mut partial = ["Spell Crit", "Elemental Damage"]
                .iter()
                .any(|k| val(&old.raw, k) != val(&new.raw, k));
            let (mut a, mut z) = (1., 1.);
            let mut changed = la != lz;
            for (k, stat) in [
                ("Spell Damage", "SpellDamageInc"),
                ("Cast Speed", "CastSpeedInc"),
            ] {
                let d = val(&new.raw, k) - val(&old.raw, k);
                let drift = val(current, k) - val(&b.sums, k);
                if d == 0. && drift == 0. {
                    continue;
                }
                let Some(value) = s.get(stat) else {
                    partial = true;
                    continue;
                };
                let pool = 100. + value;
                if pool <= 0. || pool + drift + d <= 0. {
                    return None;
                }
                changed = true;
                a *= (pool + drift) / pool;
                z *= (pool + drift + d) / pool;
            }
            if !changed {
                return None;
            }
            if partial {
                c.warn("Partial DPS · some spell bonuses are unknown", false)
            }
            (a, z)
        }
        _ => return None,
    };
    let source = hit * before * la;
    let target = hit * after * lz;
    Some([
        baseline - hit + source,
        baseline - hit + target,
        source,
        target,
    ])
}

impl BuildUpgradeEvaluator for EstimateEvaluator {
    fn evaluate(&self, b: &PreparedBuild, new: &Gear, actual: bool) -> Vec<Comparison> {
        if matches!(new.kind.as_str(), "Charm" | "Flask") {
            return vec![];
        }
        let mut out = Vec::new();
        for slot in slots(&new.kind) {
            let empty = Gear::default();
            let old = b.current.get(slot).unwrap_or(&empty);
            let mut c = Comparison {
                slot: slot.into(),
                legal: legal(&b.current, slot, &new.kind),
                actual,
                equipped: old.name.clone(),
                skill: b.base.skill.clone(),
                ..Default::default()
            };
            for k in RULES.metrics.iter().chain(
                old.raw
                    .keys()
                    .chain(new.raw.keys())
                    .filter(|k| k.starts_with("Levels:") || k.ends_with("ResistMax")),
            ) {
                if !old.raw.contains_key(k) && !new.raw.contains_key(k)
                    || c.rows.iter().any(|r| r.metric == *k)
                {
                    continue;
                }
                if matches!(
                    k.as_str(),
                    "pDPS" | "eDPS" | "cDPS" | "Weapon DPS" | "APS" | "Crit Chance" | "Reload"
                ) && (!old.raw.contains_key(k) || !new.raw.contains_key(k))
                {
                    continue;
                }
                c.row(k, value(old, k, actual), value(new, k, actual), false);
            }
            if !c.legal {
                c.warn("Check weapon setup and offhand", true);
                out.push(c);
                continue;
            }
            c.safety(b, old, new);
            let affects = |k: &str| {
                old.raw.contains_key(k)
                    || new.raw.contains_key(k)
                    || global_key(k)
                        .is_some_and(|key| old.raw.contains_key(key) || new.raw.contains_key(key))
            };
            let mut primary = b.primary.as_str();
            if b.preferences.primary.is_empty() && !affects(primary) {
                // The strongest gear share can be unrelated to this slot.
                if let Some(k) = ["EnergyShield", "Armour", "Evasion", "Ward"]
                    .into_iter()
                    .find(|k| {
                        affects(k)
                            && val(&b.base.stats, k) > 0.
                            && val(&b.sums, k) >= RULES.guards[*k][0]
                    })
                {
                    primary = k;
                }
            }
            for (k, [min, max]) in &RULES.guards {
                let Some(t) = b.base.stats.get(k).filter(|x| **x > 0.) else {
                    continue;
                };
                let sum = val(&b.sums, k);
                if sum < *min {
                    continue;
                }
                let factor = if k == "Spirit" { 1. } else { t / sum };
                let m = factor.clamp(0.5, *max);
                let current = if actual { &b.totals } else { &b.normalized };
                let (global, extra) = global_key(k).map_or((0., 0.), |key| {
                    (
                        (val(current, key) - val(&b.sums, key)) / 100.,
                        (val(&new.raw, key) - val(&old.raw, key)) / 100.,
                    )
                });
                let a = t + m * (val(current, k) - sum) + val(current, k) * global;
                let delta = value(new, k, actual) - value(old, k, actual);
                let z = t
                    + m * (val(current, k) + delta - sum)
                    + (val(current, k) + delta) * (global + extra);
                if a <= 0. || z < 0. {
                    continue;
                }
                let pct = c.row(k, a, z, true);
                if let Some(row) = c.rows.last_mut() {
                    row.scaling = Some([factor, m]);
                }
                if k == primary && affects(k) {
                    if factor == m {
                        c.gain = pct;
                        c.metric = Some(k.clone())
                    } else {
                        c.warn("Limited scaling estimate", false)
                    }
                }
            }
            avoidance::project(&mut c, b, old, new);
            c.max_hits(b);
            let weapon = slot.starts_with("Weapon") && (one(&new.kind) || two(&new.kind));
            let skill_mod = old.raw.keys().chain(new.raw.keys()).any(|k| {
                k.starts_with("Levels:") || matches!(k.as_str(), "Spell Damage" | "Cast Speed")
            });
            if weapon || skill_mod {
                if let Some([a, z, hit_before, hit_after]) = offence(b, old, new, actual, &mut c) {
                    c.row("Main Skill DPS", hit_before, hit_after, true);
                    let gain = c.row("DPS", a, z, true);
                    if weapon || c.gain.is_none() {
                        c.gain = gain;
                        c.metric = Some("DPS".into());
                    }
                    c.basis = Some(
                        if b.preferences.offence == "spell" {
                            "Uses supported spell bonuses and skill levels."
                        } else if !b.sums.contains_key("Weapon DPS") {
                            "Uses your pasted weapon as the damage baseline."
                        } else if has_channels(&b.base.stats) {
                            "Uses your build’s damage mix."
                        } else {
                            "Assumes equal scaling across weapon damage types."
                        }
                        .into(),
                    )
                } else if weapon && old.kind != "sceptre" && b.preferences.offence != "off" {
                    let reason = if slot == "Weapon 2" && old.kind.is_empty() {
                        "Adding a second weapon changes the attack pattern"
                    } else if !old.raw.contains_key("Weapon DPS")
                        && new.raw.contains_key("Weapon DPS")
                    {
                        "Paste equipped weapon to compare DPS"
                    } else if b.preferences.offence.is_empty() {
                        "Choose a damage profile in Builds"
                    } else {
                        "Main skill DPS unavailable for this swap"
                    };
                    c.warnings.push(reason.into());
                }
            }
            if b.base.conflict || old.kind == "unknown" {
                c.gain = None;
                c.metric = None
            }
            c.tier = c.gain.map(|g| tier(g, c.severe + c.uncertain > 0).into());
            out.push(c)
        }
        // Adding a second weapon changes the attack pattern. Prefer a swap
        // against the equipped hand even when it carries a safety warning.
        let priority = |r: &Comparison| {
            (
                !r.legal,
                r.slot == "Weapon 2" && one(&new.kind) && !b.current.contains_key("Weapon 2"),
                r.severe,
                r.uncertain,
                r.gain.is_none(),
            )
        };
        out.sort_by(|a, b| {
            priority(a)
                .cmp(&priority(b))
                .then_with(|| {
                    b.gain
                        .unwrap_or_default()
                        .total_cmp(&a.gain.unwrap_or_default())
                })
                .then_with(|| a.slot.cmp(&b.slot))
        });
        out
    }
}
