use super::{val, Comparison, Gear, PreparedBuild};

// PoB2 CalcDefence: evade = 95 E / (E + 4 A), deflect = 150 D / (D + A / 0.12).
// Eliminate enemy accuracy A using the imported chance at the original rating.
// PoB rounds the complementary chance first, then caps the result.
fn chance(start: f64, rating: f64, next: f64, ceiling: f64) -> f64 {
    if next == rating || start == 0. || start > 95. {
        return start;
    }
    if next < 1. {
        return 0.;
    }
    let raw = ceiling * next / (next + rating * (ceiling - start) / start);
    (100. - (100. - raw).round()).clamp(0., 95.)
}

pub(super) fn project(c: &mut Comparison, b: &PreparedBuild, old: &Gear, new: &Gear) {
    const EV: &str = "Evasion to Deflection";
    const AR: &str = "Armour to Deflection";
    const FLAT: &str = "Deflection Rating";
    let s = &b.base.stats;
    let affected = |k: &str| old.raw.contains_key(k) || new.raw.contains_key(k);
    let conversion = [EV, AR, FLAT].into_iter().any(affected);
    if !(affected("Evasion")
        || affected("Global Evasion")
        || conversion
        || (val(&b.totals, AR) > 0. && (affected("Armour") || affected("Global Armour"))))
    {
        return;
    }
    let totals = |k: &str| {
        c.rows
            .iter()
            .find(|r| r.total && r.metric == k)
            .map(|r| [r.before, r.after])
    };
    let ev = val(s, "Evasion");
    let ar = val(s, "Armour");
    let armour = totals("Armour").unwrap_or([ar; 2]);
    let projected = totals("Evasion");
    let evasion = projected.unwrap_or([ev; 2]);
    if projected.is_none() && (affected("Evasion") || affected("Global Evasion")) {
        c.assumptions
            .push("Not enough equipped Evasion to estimate avoidance.".into());
        return;
    }
    let mut evade = false;
    let generic = s.get("EvadeChance").copied();
    if ev > 0. {
        for (key, label) in [
            ("EvadeChance", "Chance to Evade"),
            ("MeleeEvadeChance", "Melee Evade"),
            ("ProjectileEvadeChance", "Projectile Evade"),
            ("SpellEvadeChance", "Spell Evade"),
            ("SpellProjectileEvadeChance", "Spell Proj. Evade"),
        ] {
            let Some(&start) = s.get(key).filter(|v| (0.0..=100.).contains(*v)) else {
                continue;
            };
            if key != "EvadeChance" && Some(start) == generic {
                continue;
            }
            let [a, z] = evasion.map(|x| chance(start, ev, x, 95.));
            c.row(label, a, z, true);
            evade = true;
        }
    }
    let rate = |key: &str, i: usize| {
        let delta = if i == 0 {
            0.
        } else {
            val(&new.raw, key) - val(&old.raw, key)
        };
        val(&b.totals, key) + delta
    };
    let deflect = s
        .get("DeflectChance")
        .copied()
        .filter(|v| (0.0..=100.).contains(v));
    let mut shown = false;
    if let Some(&d) = s.get("DeflectionRating").filter(|v| **v >= 0.) {
        // Remove known gear sources before scaling the remaining (e.g. passive) share.
        let known = val(&b.sums, FLAT) + (ev * val(&b.sums, EV) + ar * val(&b.sums, AR)) / 100.;
        // A reduced rating can be lower than the visible gear contributions.
        // Keep the equipped side anchored to the export in both directions.
        let gear_scale = if known > d { d / known } else { 1. };
        let remainder = (d - known).max(0.);
        let ratings = [0, 1].map(|i| {
            let passive = if ev > 0. {
                remainder * (evasion[i] / ev)
            } else {
                remainder
            };
            let gear = rate(FLAT, i) + (evasion[i] * rate(EV, i) + armour[i] * rate(AR, i)) / 100.;
            (passive + gear * gear_scale).max(0.)
        });
        if d > 0. || ratings.iter().any(|v| *v > 0.) {
            c.row(FLAT, ratings[0], ratings[1], true);
        }
        if remainder > 0. && ev > 0. && evasion[0] != evasion[1] {
            c.assumptions
                .push("Deflection from other sources is assumed to scale with Evasion.".into());
        }
        let chances = match deflect {
            Some(start) if d > 0. || ratings == [0.; 2] => {
                Some(ratings.map(|x| chance(start, d, x, 150.)))
            }
            // A first source of deflection has no previous chance to calibrate against.
            // Infer the same enemy's accuracy only from a usable, uncapped evade chance.
            Some(0.) if ev > 0. => generic.filter(|p| *p > 0. && *p < 95.).map(|p| {
                let accuracy = ev * (95. - p) / (4. * p);
                ratings.map(|x| {
                    if x < 1. {
                        0.
                    } else {
                        (100. - (150. * accuracy / (accuracy + 0.12 * x) - 50.).round())
                            .clamp(0., 95.)
                    }
                })
            }),
            _ => None,
        };
        if let Some([a, z]) = chances {
            c.row("Deflect Chance", a, z, true);
            shown = true;
        }
    } else if let Some(start) = deflect.filter(|_| !conversion && ev > 0.) {
        let [a, z] = evasion.map(|x| chance(start, ev, x, 150.));
        c.row("Deflect Chance", a, z, true);
        if start > 0. {
            c.assumptions
                .push("Deflection is assumed to scale with Evasion.".into());
        }
        shown = true;
    }
    if evade || shown {
        c.assumptions.push("Avoidance uses the same enemy accuracy as the imported build. Special chance modifiers may differ.".into());
    }
    if !evade && ev > 0. {
        c.assumptions
            .push("Chance to Evade unavailable for this build.".into());
    }
    if !shown {
        c.assumptions
            .push("Deflect Chance unavailable for this swap.".into());
    }
}
