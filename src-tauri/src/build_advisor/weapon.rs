//! Recover ordinary, local weapon properties omitted by PoB's serialized Items.
//! Never supplement a partial clipboard read or apply a modifier twice.
use super::facts::RULES;
use regex::Regex;
use std::sync::LazyLock;

static FLAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^Adds (\d+) to (\d+) (Physical|Fire|Cold|Lightning|Chaos) Damage$").unwrap()
});
static INC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([+-]?\d+(?:\.\d+)?)% (increased|reduced|to) (.+)$").unwrap());

pub(super) fn reconstruct(
    name: &str,
    lines: &[&str],
    props: &mut Vec<String>,
    mods: &[String],
    unresolved: bool,
) -> Option<String> {
    let id = lines.iter().find_map(|l| l.strip_prefix("Base Type Id: "));
    let (kind, base) = id
        .and_then(|i| RULES.weapons.get(i))
        .or_else(|| RULES.weapons.get(name))?;
    let q = lines
        .iter()
        .find_map(|l| l.strip_prefix("Quality: "))?
        .trim_matches(['+', '%'])
        .parse::<f64>()
        .ok()?;
    if unresolved
        || !(0.0..=100.).contains(&q)
        || props
            .iter()
            .any(|l| l.contains(" Damage:") || l.starts_with("Attacks per Second:"))
    {
        return None;
    }
    let mut data = [0.; 13];
    data[..base.len()].copy_from_slice(base);
    let mut inc = [0.; 5];
    let mut speed = 0.;
    let mut crit = 0.;
    let mut crit_flat = 0.;
    let mut reload = 0.;
    let types = ["Physical", "Fire", "Cold", "Lightning", "Chaos"];
    let indexes = [0, 4, 6, 8, 10];
    for raw in mods {
        let line = raw.split(" (").next()?.trim();
        if let Some(c) = FLAT.captures(line) {
            let i = indexes[types.iter().position(|k| *k == &c[3])?];
            data[i] += c[1].parse::<u32>().ok()? as f64;
            data[i + 1] += c[2].parse::<u32>().ok()? as f64;
        } else if let Some(c) = INC.captures(line) {
            let n = c[1].parse::<f64>().ok()? * if &c[2] == "reduced" { -1. } else { 1. };
            if n.abs() > 10000. {
                return None;
            }
            match &c[3] {
                "Attack Speed" => speed += n,
                "Reload Speed" => reload += n,
                "Critical Hit Chance" | "Critical Strike Chance" => {
                    if &c[2] == "to" {
                        crit_flat += n
                    } else {
                        crit += n
                    }
                }
                "Physical Damage" => inc[0] += n,
                "Elemental Damage" => {
                    for v in &mut inc[1..4] {
                        *v += n
                    }
                }
                "Fire Damage" => inc[1] += n,
                "Cold Damage" => inc[2] += n,
                "Lightning Damage" => inc[3] += n,
                _ => {}
            }
        } else if line.contains("per Quality")
            || line.contains("instead of Physical Damage")
            || line.contains("No Physical Damage")
            || line.contains("Deals no Physical Damage")
        {
            return None;
        }
    }
    let aps = data[2] * (1. + speed / 100.);
    if aps <= 0. || (data[12] > 0. && reload + speed <= -100.) {
        return None;
    }
    let mut result = vec![];
    let mut elemental = vec![];
    for (i, &j) in indexes.iter().enumerate() {
        let factor = (1. + inc[i] / 100.) * if i == 0 { 1. + q / 100. } else { 1. };
        let lo = (data[j] * factor).round();
        let hi = (data[j + 1] * factor).round();
        if hi <= 0. {
            continue;
        }
        let range = format!("{lo}-{hi}");
        if i == 0 || i == 4 {
            result.push(format!("{} Damage: {range}", types[i]))
        } else {
            elemental.push(range)
        }
    }
    if !elemental.is_empty() {
        result.push(format!("Elemental Damage: {}", elemental.join(", ")))
    }
    let round = |n: f64| (n * 100.).round() / 100.;
    result.push(format!("Attacks per Second: {:.2}", round(aps)));
    if !props.iter().any(|p| p.starts_with("Critical ")) {
        result.push(format!(
            "Critical Hit Chance: {:.2}%",
            round((data[3] + crit_flat) * (1. + crit / 100.))
        ));
    }
    if data[12] > 0. && !props.iter().any(|p| p.starts_with("Reload Time:")) {
        result.push(format!(
            "Reload Time: {:.2}",
            round(data[12] / (1. + (reload + speed) / 100.))
        ));
    }
    props.extend(result);
    Some(kind.clone())
}
