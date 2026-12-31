// Shared by the import preview, saved build and shopping comparisons.
export const avoidanceLabels: Record<string, string> = {
  EvadeChance: "Chance to Evade",
  DeflectChance: "Deflect Chance",
  DeflectionRating: "Deflection Rating",
  MeleeEvadeChance: "Melee Evade",
  ProjectileEvadeChance: "Projectile Evade",
  SpellEvadeChance: "Spell Evade",
  SpellProjectileEvadeChance: "Spell Proj. Evade",
};
export const avoidanceMetrics = Object.values(avoidanceLabels);

export function statTone(key: string) {
  const metric = avoidanceLabels[key] ?? key;
  if (metric.startsWith("Fire")) return "fire";
  if (metric.startsWith("Cold")) return "cold";
  if (metric.startsWith("Lightning")) return "lightning";
  if (metric.startsWith("Chaos") || metric === "cDPS") return "chaos";
  if (metric.startsWith("Physical") || metric === "pDPS") return "physical";
  if (
    metric === "EnergyShield" ||
    metric === "Int" ||
    metric === "Intelligence"
  )
    return "es";
  if (
    metric === "Armour" ||
    metric === "Global Armour" ||
    metric === "Str" ||
    metric === "Strength"
  )
    return "armour";
  if (
    metric === "Evasion" ||
    metric === "Global Evasion" ||
    metric === "Dex" ||
    metric === "Dexterity" ||
    metric.endsWith("to Deflection") ||
    avoidanceMetrics.includes(metric)
  )
    return "evasion";
}
