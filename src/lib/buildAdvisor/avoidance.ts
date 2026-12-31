import type { Comparison, Gear, Values } from "@/types/buildAdvisor";

// Mirrors evaluator/avoidance.rs. Anchor the two PoB2 curves to imported
// chances, preserving the configured enemy and rounding the complement.
function chance(start: number, rating: number, next: number, ceiling: number) {
  if (next === rating || start === 0 || start > 95) return start;
  if (next < 1) return 0;
  return rounded(
    (ceiling * next) / (next + (rating * (ceiling - start)) / start),
  );
}
const rounded = (raw: number) =>
  Math.min(95, Math.max(0, 100 - Math.round(100 - raw)));
const valid = (v: number) => v >= 0 && v <= 100;
const evades = [
  ["EvadeChance", "Chance to Evade"],
  ["MeleeEvadeChance", "Melee Evade"],
  ["ProjectileEvadeChance", "Projectile Evade"],
  ["SpellEvadeChance", "Spell Evade"],
  ["SpellProjectileEvadeChance", "Spell Proj. Evade"],
];
const EV = "Evasion to Deflection",
  AR = "Armour to Deflection",
  FLAT = "Deflection Rating";

export function projectAvoidance(
  c: Comparison,
  s: Values,
  base: Values,
  current: Values,
  old: Gear,
  item: Gear,
  row: (metric: string, before: number, after: number) => unknown,
) {
  const affected = (key: string) => key in old.raw || key in item.raw;
  const conversion = [EV, AR, FLAT].some(affected);
  const affectsEv = affected("Evasion") || affected("Global Evasion");
  if (
    !affectsEv &&
    !conversion &&
    !(current[AR] > 0 && (affected("Armour") || affected("Global Armour")))
  )
    return;
  const totals = (key: string) => {
    const r = c.rows.find((r) => r.total && r.metric === key);
    return r && [r.before, r.after];
  };
  const ev = s.Evasion ?? 0,
    ar = s.Armour ?? 0;
  const armour = totals("Armour") ?? [ar, ar];
  const projected = totals("Evasion");
  const evasion = projected ?? [ev, ev];
  if (!projected && affectsEv) {
    c.assumptions?.push("Not enough equipped Evasion to estimate avoidance.");
    return;
  }
  let evade = false;
  const generic = s.EvadeChance;
  if (ev > 0) {
    for (const [key, label] of evades) {
      const start = s[key];
      if (!valid(start) || (key !== "EvadeChance" && start === generic))
        continue;
      const [a, z] = evasion.map((x) => chance(start, ev, x, 95));
      row(label, a, z);
      evade = true;
    }
  }
  const rate = (key: string, i: number) =>
    (current[key] ?? 0) +
    (i === 0 ? 0 : (item.raw[key] ?? 0) - (old.raw[key] ?? 0));
  const d = s.DeflectionRating,
    start = s.DeflectChance;
  let shown = false;
  if (d >= 0) {
    const known =
      (base[FLAT] ?? 0) + (ev * (base[EV] ?? 0) + ar * (base[AR] ?? 0)) / 100;
    const gearScale = known > d ? d / known : 1;
    const remainder = Math.max(0, d - known);
    const ratings = evasion.map((e, i) => {
      const passive = ev > 0 ? remainder * (e / ev) : remainder;
      const gear =
        rate(FLAT, i) + (e * rate(EV, i) + armour[i] * rate(AR, i)) / 100;
      return Math.max(0, passive + gear * gearScale);
    });
    if (d > 0 || ratings.some((v) => v > 0)) row(FLAT, ratings[0], ratings[1]);
    if (remainder > 0 && ev > 0 && evasion[0] !== evasion[1])
      c.assumptions?.push(
        "Deflection from other sources is assumed to scale with Evasion.",
      );
    let chances: number[] | undefined;
    if (valid(start) && (d > 0 || ratings.every((v) => v === 0))) {
      chances = ratings.map((x) => chance(start, d, x, 150));
    } else if (start === 0 && ev > 0 && generic > 0 && generic < 95) {
      const accuracy = (ev * (95 - generic)) / (4 * generic);
      chances = ratings.map((x) =>
        x < 1 ? 0 : rounded(150 - (150 * accuracy) / (accuracy + 0.12 * x)),
      );
    }
    if (chances) {
      row("Deflect Chance", chances[0], chances[1]);
      shown = true;
    }
  } else if (valid(start) && !conversion && ev > 0) {
    const [a, z] = evasion.map((x) => chance(start, ev, x, 150));
    row("Deflect Chance", a, z);
    if (start > 0)
      c.assumptions?.push("Deflection is assumed to scale with Evasion.");
    shown = true;
  }
  if (evade || shown)
    c.assumptions?.push(
      "Avoidance uses the same enemy accuracy as the imported build. Special chance modifiers may differ.",
    );
  if (!evade && ev > 0)
    c.assumptions?.push("Chance to Evade unavailable for this build.");
  if (!shown) c.assumptions?.push("Deflect Chance unavailable for this swap.");
}
