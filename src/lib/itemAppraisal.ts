import { hasExtraAugmentSockets, isVaalOverroll, isValueBearingBaseType } from "@/lib/clipboardParser";
import { classifyPoe2Slot } from "@/lib/modScorer";
import type { CouldValueSignal, ParsedItemMod, ParsedPoe2Item } from "@/types/app";
import rules from "../../data/build_advisor_rules.json";

export interface GearState {
  baseType: string;
  itemLevel: number | null;
  quality: number | null;
  sockets: number | null;
  locked: boolean;
  fractured: boolean;
}

export interface ItemAppraisal {
  grade: string;
  score: number;
  details: string[];
  power: number[];
  state: GearState;
  baseOnly: boolean;
  uniqueFactor: number;
}

const bounded = (x: number, max = 1) => Math.max(0, Math.min(x, max));
const overquality = (q: number | null) => bounded(((q ?? 0) - 20) / 10, 1.5);

// Some numeric rolls are costs or drawbacks. They can identify similar items
// without treating a larger number as a premium.
export function higherRollHelps(mod: ParsedItemMod) {
  return !mod.negated && (mod.primaryValue ?? 0) > 0 &&
    !/\b(?:reduced|less|lose|taken|costs?|penalty|requirements?)\b/i.test(mod.text);
}

// Compare unmodified attack bases only within their own weapon class. Caster
// bases and unknown localized names carry no inferred attack rating.
const weaponBases = new Map<string, { kind: string; dps: number }>();
const classPeak = new Map<string, number>();
for (const [name, entry] of Object.entries(rules.weapons)) {
  if (name.startsWith("Metadata/")) continue;
  const [kind, values] = entry as [string, number[]];
  const damage = [0, 4, 6, 8, 10].reduce((sum, i) => sum + (values[i] ?? 0) + (values[i+1] ?? 0), 0);
  const dps = damage * values[2] / 2;
  if (!(dps > 0)) continue;
  weaponBases.set(name.toLowerCase(), { kind, dps });
  classPeak.set(kind, Math.max(dps, classPeak.get(kind) ?? 0));
}

function basePotential(item: ParsedPoe2Item, state: GearState) {
  const level = bounded(((state.itemLevel ?? 60) - 60) / 24);
  const special = isValueBearingBaseType({ ...item, baseType: state.baseType, rarity: "Rare", unidentified: false });
  const weapon = weaponBases.get(state.baseType.toLowerCase());
  const attack = weapon ? weapon.dps / classPeak.get(weapon.kind)! : 0;
  return 0.6 * level ** 2 + 0.4 * Math.max(Number(special), attack);
}

function socketPotential(item: ParsedPoe2Item, n: number | null) {
  return 0.04 * bounded(n ?? 0, 3) + (hasExtraAugmentSockets({ ...item, sockets: n }) ? 0.28 : 0);
}

// These are bounded relative adjustments in log space, never currency amounts.
// A missing socket count on an older record is unknown, not zero sockets.
export function gearAdjustment(item: ParsedPoe2Item, profile: ItemAppraisal, other: GearState) {
  const own = profile.state;
  const quality = overquality(own.quality) - overquality(other.quality);
  const sockets = other.sockets == null ? 0 : socketPotential(item, own.sockets) - socketPotential(item, other.sockets);
  const base = basePotential(item, own) - basePotential(item, { ...other, itemLevel: other.itemLevel ?? own.itemLevel });
  const crafting = Number(!own.locked) - Number(!other.locked);
  const fracture = Number(own.fractured && !own.locked) - Number(other.fractured && !other.locked);
  if (profile.baseOnly) return sockets + quality * 0.46 + base * 0.6 + crafting * 0.38 + fracture * 0.3;
  return sockets + quality * 0.24 + base * 0.19 + crafting * 0.18 + fracture * 0.13;
}

// This pass has no dependency on the trade query, enabled filters, listings,
// currency quotes or the scorer's market-influenced overall tier.
export function appraiseItem(
  item: ParsedPoe2Item, signal: CouldValueSignal | null, baseOnly = false,
): ItemAppraisal | null {
  const slot = classifyPoe2Slot(item);
  if (item.unidentified || !["Normal", "Magic", "Rare", "Unique"].includes(item.rarity) ||
      ["Waystone", "Tablet", "FlaskOrCharm", "CurrencyOrGem", "Other"].includes(slot)) return null;
  baseOnly ||= item.rarity === "Normal";
  const unique = item.rarity === "Unique";
  const lockedBy = item.mirrored ? "Mirrored" : item.twiceCorrupted ? "Twice corrupted"
    : item.corrupted ? "Corrupted" : item.sanctified ? "Sanctified" : null;
  const state: GearState = {
    baseType: item.baseType, itemLevel: item.itemLevel, sockets: item.sockets, quality: item.quality,
    locked: !!lockedBy, fractured: !!item.fractured || item.mods.some(m => m.group === "fractured"),
  };
  const details = [[item.baseType, item.itemLevel != null && "Item level " + item.itemLevel,
    lockedBy ? lockedBy + " · Cannot modify" : "Modifiable", state.fractured && "Fractured"].filter(Boolean).join(" · ")];
  const weapon = weaponBases.get(state.baseType.toLowerCase());
  const finish = [
    weapon && Math.round(weapon.dps) + " base DPS",
    item.sockets != null && (item.sockets + (item.sockets === 1 ? " socket" : " sockets") +
      (hasExtraAugmentSockets(item) ? " (extra socket)" : "")),
    item.quality != null && (item.quality + "% quality" + (item.quality > 20 ? " (+" + (item.quality - 20) + "% over 20)" : "")),
  ].filter(Boolean);
  if (finish.length) details.push(finish.join(" · "));

  const scores = new Map(signal?.modScores.map(d => [d.modIndex, d]));
  let overrolls = 0;
  let rollQuality = 0;
  let rollWeight = 0;
  const power = item.mods.map((mod, i) => {
    const score = scores.get(i);
    if (mod.isBonded || ["rune", "skill"].includes(mod.group) || score?.isDeadMod ||
        score?.isRedundantWithAggregate || (baseOnly && !["implicit", "fractured"].includes(mod.group))) return 0;
    const tier = mod.tier && mod.tier > 0 ? 1 / mod.tier - 0.35 : 0;
    const pct = Number.isFinite(mod.rollPercentile) ? bounded(mod.rollPercentile! / 100, 1.25) : null;
    const vaal = isVaalOverroll(item, mod);
    const weight = bounded((score?.weight ?? 36) / 100);
    const beneficial = higherRollHelps(mod);
    if (vaal && beneficial) overrolls++;
    if (pct != null && mod.group !== "enchant" && beneficial) {
      rollQuality += (pct - 0.5) * weight;
      rollWeight += weight;
    }
    const rollBonus = beneficial ? 0.3 * ((pct ?? 0.5) - 0.5) + (vaal ? 0.2 : 0) : 0;
    return bounded(weight * (1 + 0.25 * tier + rollBonus), 1.25);
  });

  // Count the output of local damage/defence mods once. A locked item cannot
  // be valued as if it could still be taken to 20% quality.
  const strengths = power.map((p, i) => ({ p, label: item.mods[i].text })).filter(m => m.p > 0);
  if (!baseOnly) {
    for (const property of signal?.selectedProperties ?? []) {
      if (property.key === "sockets") continue;
      const actual: Record<string, number | null | undefined> = {
        dps: item.weaponStats?.totalDps, pdps: item.weaponStats?.physicalDps,
        edps: item.weaponStats?.elementalDps, ar: item.defenseStats?.armour,
        ev: item.defenseStats?.evasion, es: item.defenseStats?.energyShield,
        ward: item.defenseStats?.runicWard,
      };
      const value = state.locked ? actual[property.key] ?? property.minValue : property.minValue;
      const weight = signal?.propertyScores?.[property.key] ?? 3.5;
      strengths.push({ p: bounded(weight / 5 * value / Math.max(1, property.minValue)), label: Math.round(value) + " " + property.label });
    }
  }
  strengths.sort((a, b) => b.p - a.p);
  const best = strengths.filter(m => m.p >= 0.5).slice(0, 3);
  if (best.length) details.push(best.map(m => m.label).join(" · "));
  if (overrolls) details.push(overrolls === 1 ? "1 Vaal roll above its normal range" : overrolls + " Vaal rolls above their normal ranges");

  // Multiple strong affixes on one item matter more than one isolated high
  // tier. Diminishing contributions keep a long list of weak mods in check.
  const mods = strengths.slice(0, 6).reduce((sum, m, i) => sum + m.p ** 1.65 / (1 + 0.16 * i), 0);
  const base = basePotential(item, state);
  const sockets = socketPotential(item, state.sockets);
  const quality = overquality(state.quality);
  const finishScore = 22 * sockets + 9 * quality + (state.locked ? -6 : 4) + (state.fractured && !state.locked ? 6 : 0);
  const score = Math.round(bounded(finishScore + (baseOnly ? 48 * base + 24 * mods : 10 * base + 24 * mods), 100));
  const grade = score >= 80 ? "Exceptional" : score >= 57 ? "Strong" : score >= 32 ? "Promising" : "Modest";
  // The cached unique quote already accounts for its identity and fixed mods.
  // Only centre variable rolls and exceptional properties around that quote.
  const roll = rollWeight > 0 ? rollQuality / rollWeight : 0;
  const uniqueFactor = unique ? Math.exp(Math.max(-0.6, Math.min(0.9,
    roll * 0.75 + 0.24 * quality + (hasExtraAugmentSockets(item) ? 0.28 : 0) +
    0.12 * Math.min(overrolls, 2) - (state.locked && !item.vaalUnique ? 0.16 : 0)))) : 1;
  return { grade, score, details, power, state, baseOnly, uniqueFactor };
}
