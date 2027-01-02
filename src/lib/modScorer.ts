import { isTabletUsageMod, isVaalOverroll, relaxedBoundsForMod, relaxFilterMin } from "@/lib/clipboardParser";
import {
  isFamilyExcludedStat,
  isFamilySuppressorStat,
  isInclusiveExplicitDomain,
  normalizeDomainAlias,
  splitStatDomainAndSuffix,
  TRADE_STAT_FAMILY_MANIFEST,
} from "@/lib/tradeStatFamilies";
import type {
  AutoSelectPropertySuggestion,
  CombinedModFilter,
  CombinedStatEntry,
  CouldValueSignal,
  ModScoreDetail,
  ParsedItemMod,
  ParsedPoe2Item,
  PriceCheckFilterState,
  QuickValuation,
} from "@/types/app";

type Poe2Slot =
  | "Boots"
  | "AttackWeapon"
  | "CasterWeapon"
  | "Focus"
  | "Shield"
  | "Quiver"
  | "BodyArmour"
  | "Helmet"
  | "Gloves"
  | "Amulet"
  | "Ring"
  | "Belt"
  | "Jewel"
  | "Waystone"
  | "Tablet"
  | "FlaskOrCharm"
  | "CurrencyOrGem"
  | "Other";

const MAX_AUTO_FILTERS = 4;

export function classifyPoe2Slot(item: ParsedPoe2Item): Poe2Slot {
  if (item.rarity === "Currency" || item.rarity === "Gem") return "CurrencyOrGem";
  const tc = (item.tradeCategory ?? "").toLowerCase();
  const cls = (item.itemClass ?? "").toLowerCase();
  const base = (item.baseType ?? "").toLowerCase();

  if (tc === "map.waystone" || cls.includes("waystone") || (item.waystoneStats && !tc.includes("tablet"))) {
    return "Waystone";
  }
  if (tc === "map.tablet" || cls.includes("tablet") || base.includes("tablet")) return "Tablet";
  if (tc === "jewel" || cls.includes("jewel")) return "Jewel";
  if (tc === "armour.boots" || cls.includes("boot")) return "Boots";
  if (tc === "armour.helmet" || cls.includes("helmet")) return "Helmet";
  if (tc === "armour.chest" || cls.includes("body armour")) return "BodyArmour";
  if (tc === "armour.gloves" || cls.includes("glove")) return "Gloves";
  if (tc === "armour.focus" || cls.includes("focus") || cls.includes("foci")) return "Focus";
  if (tc === "armour.shield" || tc === "armour.buckler" || cls.includes("shield") || cls.includes("buckler")) {
    return "Shield";
  }
  if (tc === "armour.quiver" || cls.includes("quiver")) return "Quiver";
  if (tc === "accessory.amulet" || cls.includes("amulet")) return "Amulet";
  if (tc === "accessory.ring" || cls.includes("ring")) return "Ring";
  if (tc === "accessory.belt" || cls.includes("belt")) return "Belt";
  if (tc.startsWith("flask") || cls.includes("flask") || cls.includes("charm")) return "FlaskOrCharm";
  if (
    tc === "weapon.wand" ||
    tc === "weapon.staff" ||
    tc === "weapon.sceptre" ||
    cls.includes("wand") ||
    cls.includes("sceptre") ||
    (cls.includes("staves") && !cls.includes("quarter"))
  ) {
    return "CasterWeapon";
  }
  if (tc.startsWith("weapon") || item.weaponStats) return "AttackWeapon";
  return "Other";
}

function hasExtraSockets(item: ParsedPoe2Item, slot: Poe2Slot): boolean {
  const s = item.sockets ?? 0;
  if (slot === "BodyArmour" || slot === "AttackWeapon" || slot === "CasterWeapon") return s >= 3;
  if (["Helmet", "Boots", "Gloves", "Shield", "Focus"].includes(slot)) return s >= 2;
  return false;
}

function isLocalWeaponDmg(low: string): boolean {
  if (low.includes("to attacks") || low.includes("for spells") || low.includes("as extra")) return false;
  return (
    (low.startsWith("adds ") && low.includes(" damage")) ||
    (low.includes("increased physical damage") && !low.includes("global")) ||
    low.includes("increased elemental damage with attacks")
  );
}

function isLocalArmourDef(low: string): boolean {
  if (low.includes("global ") || low.includes("from equipped")) return false;
  return (
    (low.includes("to armour") && !low.includes("break") && !low.includes("applies")) ||
    low.includes("increased armour") ||
    low.includes("to evasion rating") ||
    low.includes("increased evasion") ||
    (low.includes("to maximum energy shield") && !low.includes("per ")) ||
    low.includes("increased energy shield") ||
    low.includes("increased maximum energy shield") ||
    low.includes("to runic ward") ||
    low.includes("increased runic ward")
  );
}

function isDeadMod(low: string, val: number, slot: Poe2Slot): boolean {
  return (
    low.includes("light radius") ||
    low.includes("reduced attribute requirements") ||
    (low.includes("thorns damage") && val < 80) ||
    (low.includes("stun threshold") && !low.includes("additional stun threshold equal")) ||
    low.includes("stun recovery") ||
    (low.includes("life per enemy killed") && val < 40) ||
    (low.includes("mana per enemy killed") && val < 30) ||
    (low.includes("regenerate") && low.includes("life per second") && !low.includes("%") && val < 12) ||
    (low.includes("to accuracy rating") && val < 250 && slot !== "AttackWeapon" && slot !== "Quiver")
  );
}

function classifyMod(
  low: string,
  val: number,
  slot: Poe2Slot,
): { weight: number; reason: string | null; discrete: boolean } {
  if (low.includes("to level of all") && low.includes("skill")) {
    const lvl = Math.round(val);
    const w =
      slot === "CasterWeapon" || slot === "Amulet" || slot === "Focus"
        ? lvl >= 4
          ? 95
          : lvl >= 3
            ? 90
            : lvl >= 2
              ? 82
              : 68
        : lvl >= 3
          ? 88
          : lvl >= 2
            ? 80
            : 64;
    return { weight: w, reason: `+${lvl} Skill Levels`, discrete: true };
  }
  if (slot === "Boots" && low.includes("increased movement speed") && !low.includes("while sprinting")) {
    const w = val >= 35 ? 96 : val >= 30 ? 91 : val >= 25 ? 82 : val >= 20 ? 70 : 42;
    return { weight: w, reason: `${Math.round(val)}% Movement Speed`, discrete: false };
  }
  if (slot === "Belt" && low.includes("charm slot")) {
    const n = Math.round(val);
    return { weight: n >= 3 ? 92 : n >= 2 ? 78 : 45, reason: `${n} Charm Slots`, discrete: true };
  }
  if (low.includes("to spirit") && !low.includes("less spirit")) {
    const w =
      slot === "Amulet" || slot === "BodyArmour" || slot === "CasterWeapon"
        ? val >= 45
          ? 90
          : val >= 35
            ? 80
            : val >= 25
              ? 68
              : 52
        : 62;
    return { weight: w, reason: `+${Math.round(val)} Spirit`, discrete: false };
  }
  if (
    (low.includes("additional arrow") || low.includes("additional projectile")) &&
    (slot === "AttackWeapon" || slot === "Quiver")
  ) {
    return { weight: 86, reason: `+${Math.max(1, Math.round(val))} Projectiles`, discrete: true };
  }
  if (low.includes("of damage as extra")) {
    const w = val >= 25 ? 84 : val >= 15 ? 74 : val >= 10 ? 66 : 52;
    return { weight: w, reason: `${Math.round(val)}% Extra Damage`, discrete: false };
  }
  if (
    low.includes("increased rarity of items found") &&
    !low.includes("in this area") &&
    !low.includes("map boss") &&
    !low.includes("low life") &&
    !low.includes("per socket") &&
    !low.includes("critical") &&
    !low.includes("monster") &&
    !low.includes("other modifier") &&
    !low.includes("prevent") &&
    !low.includes("cannot be increased")
  ) {
    const highSlot = ["Ring", "Amulet", "Helmet", "Boots", "Gloves"].includes(slot);
    const w = highSlot ? (val >= 25 ? 82 : val >= 18 ? 72 : val >= 14 ? 62 : 44) : 48;
    return { weight: w, reason: `${Math.round(val)}% Item Rarity`, discrete: false };
  }
  if (low.includes("to critical hit chance")) {
    return {
      weight: val >= 4 ? 86 : val >= 2.5 ? 76 : 60,
      reason: `+${val.toFixed(2)}% Base Crit`,
      discrete: false,
    };
  }
  if (low.includes("critical damage bonus")) {
    const w =
      slot === "Jewel"
        ? val >= 25
          ? 84
          : val >= 12
            ? 74
            : 58
        : val >= 30
          ? 80
          : val >= 20
            ? 70
            : 56;
    return { weight: w, reason: `${Math.round(val)}% Crit Bonus`, discrete: false };
  }
  if (low.includes("increased critical hit chance")) {
    const w = val >= 55 ? 74 : val >= 25 ? 64 : slot === "Jewel" && val >= 12 ? 66 : 46;
    return { weight: w, reason: `${Math.round(val)}% Crit Chance`, discrete: false };
  }
  if (low.includes("increased attack speed")) {
    const w =
      slot === "AttackWeapon"
        ? val >= 22
          ? 84
          : val >= 15
            ? 72
            : 56
        : slot === "Jewel"
          ? val >= 4
            ? 76
            : val >= 2
              ? 66
              : 52
          : val >= 11
            ? 78
            : val >= 7
              ? 66
              : 48;
    return { weight: w, reason: `${Math.round(val)}% Attack Speed`, discrete: false };
  }
  if (low.includes("increased cast speed")) {
    const w =
      slot === "CasterWeapon" || slot === "Focus"
        ? val >= 24
          ? 82
          : val >= 16
            ? 72
            : 56
        : val >= 12
          ? 76
          : val >= 8
            ? 64
            : 48;
    return { weight: w, reason: `${Math.round(val)}% Cast Speed`, discrete: false };
  }
  if (
    (slot === "CasterWeapon" || slot === "Focus") &&
    (low.includes("increased spell damage") ||
      low.includes("increased fire damage") ||
      low.includes("increased cold damage") ||
      low.includes("increased lightning damage") ||
      low.includes("increased chaos damage") ||
      low.includes("increased elemental damage"))
  ) {
    return {
      weight: val >= 80 ? 80 : val >= 55 ? 70 : val >= 35 ? 58 : 42,
      reason: `${Math.round(val)}% Spell/Ele Damage`,
      discrete: false,
    };
  }
  if (low.startsWith("adds ") && low.includes(" damage") && ["Ring", "Gloves", "Quiver", "Amulet"].includes(slot)) {
    return {
      weight: val >= 30 ? 78 : val >= 18 ? 68 : val >= 10 ? 56 : 36,
      reason: `Flat Added Damage (${Math.round(val)} avg)`,
      discrete: false,
    };
  }
  if (low.includes("to maximum life") && !low.includes("per ")) {
    const hi = slot === "BodyArmour" || slot === "Belt" ? 130 : ["Helmet", "Boots", "Gloves", "Shield"].includes(slot) ? 95 : 75;
    const med = slot === "BodyArmour" || slot === "Belt" ? 90 : ["Helmet", "Boots", "Gloves", "Shield"].includes(slot) ? 65 : 50;
    return {
      weight: val >= hi ? 80 : val >= med ? 68 : val >= med * 0.65 ? 52 : 32,
      reason: `+${Math.round(val)} Max Life`,
      discrete: false,
    };
  }
  if (low.includes("increased maximum energy shield")) {
    const w = slot === "Amulet" ? (val >= 45 ? 82 : val >= 30 ? 70 : 54) : slot === "Jewel" ? (val >= 14 ? 78 : 66) : 64;
    return { weight: w, reason: `${Math.round(val)}% Max ES`, discrete: false };
  }
  if (low.includes("to maximum mana") && !low.includes("per ")) {
    const casterSlot = ["CasterWeapon", "Focus", "Ring", "Amulet"].includes(slot);
    return {
      weight: casterSlot ? (val >= 120 ? 74 : val >= 85 ? 62 : val >= 55 ? 48 : 30) : val >= 110 ? 56 : 30,
      reason: `+${Math.round(val)} Max Mana`,
      discrete: false,
    };
  }
  if (low.includes("to chaos resistance")) {
    return {
      weight: val >= 23 ? 80 : val >= 17 ? 70 : val >= 11 ? 58 : 38,
      reason: `+${Math.round(val)}% Chaos Res`,
      discrete: false,
    };
  }
  if (low.includes("to all elemental resistances")) {
    return {
      weight: val >= 14 ? 80 : val >= 10 ? 70 : val >= 7 ? 56 : 38,
      reason: `+${Math.round(val)}% All Ele Res`,
      discrete: false,
    };
  }
  if (low.includes("to fire resistance") || low.includes("to cold resistance") || low.includes("to lightning resistance")) {
    const ele = low.includes("fire") ? "Fire" : low.includes("cold") ? "Cold" : "Lightning";
    return {
      weight: val >= 38 ? 74 : val >= 30 ? 64 : val >= 22 ? 50 : 30,
      reason: `+${Math.round(val)}% ${ele} Res`,
      discrete: false,
    };
  }
  if (low.includes("to all attributes")) {
    return { weight: val >= 20 ? 76 : val >= 12 ? 64 : 46, reason: `+${Math.round(val)} All Attributes`, discrete: false };
  }
  if (low.includes("to strength") || low.includes("to dexterity") || low.includes("to intelligence")) {
    return { weight: val >= 28 ? 66 : val >= 20 ? 54 : 34, reason: `+${Math.round(val)} Attribute`, discrete: false };
  }
  if (slot === "Jewel" && (low.includes("notable passive skills in radius") || low.includes("upgrades radius"))) {
    return { weight: 80, reason: "Time-Lost Radius Notable", discrete: false };
  }
  if (low.includes("to quality of all skills")) {
    return { weight: 80, reason: `+${Math.round(val)}% Skill Quality`, discrete: false };
  }
  if (low.includes("explicit speed modifier magnitudes") || low.includes("not remove charges")) {
    return { weight: 72, reason: "High-Demand Utility Mod", discrete: false };
  }
  return { weight: 36, reason: null, discrete: false };
}

function rollPercentile(m: ParsedItemMod): number | null {
  if (!m.rollRanges.length || !m.values.length) return null;
  let sum = 0;
  let n = 0;
  for (let i = 0; i < Math.min(m.values.length, m.rollRanges.length); i++) {
    const span = m.rollRanges[i].max - m.rollRanges[i].min;
    if (Math.abs(span) > 1e-6) {
      sum += Math.max(0, Math.min(1, (m.values[i] - m.rollRanges[i].min) / span));
      n += 1;
    }
  }
  return n > 0 ? sum / n : null;
}

const PSEUDO_BY_SKEL: Record<string, { id: string; excludeArmour?: boolean }> = {
  "#% to fire resistance": { id: "pseudo.pseudo_total_fire_resistance" },
  "#% to cold resistance": { id: "pseudo.pseudo_total_cold_resistance" },
  "#% to lightning resistance": { id: "pseudo.pseudo_total_lightning_resistance" },
  "#% to chaos resistance": { id: "pseudo.pseudo_total_chaos_resistance" },
  "#% to all elemental resistances": { id: "pseudo.pseudo_total_all_elemental_resistances" },
  "# to strength": { id: "pseudo.pseudo_total_strength" },
  "# to dexterity": { id: "pseudo.pseudo_total_dexterity" },
  "# to intelligence": { id: "pseudo.pseudo_total_intelligence" },
  "# to all attributes": { id: "pseudo.pseudo_total_all_attributes" },
  "# to maximum life": { id: "pseudo.pseudo_total_life" },
  "# to maximum mana": { id: "pseudo.pseudo_total_mana" },
  "# to maximum energy shield": { id: "pseudo.pseudo_total_energy_shield", excludeArmour: true },
  "#% increased maximum energy shield": { id: "pseudo.pseudo_increased_energy_shield", excludeArmour: true },
  "#% increased movement speed": { id: "pseudo.pseudo_increased_movement_speed" },
};

function canonicalSkeletonTs(text: string): string {
  return text
    .trim()
    .toLowerCase()
    .replace(/[+-]?\d+(?:\.\d+)?/g, "#")
    .replace(/\s+/g, " ")
    .replace(/^\+#/, "#");
}

function formatCompactNumTs(v: number): string {
  const r = Math.round(v * 100) / 100;
  if (Math.abs(r - Math.round(r)) < 1e-6) return String(Math.round(r));
  if (Math.abs(r * 10 - Math.round(r * 10)) < 1e-6) return r.toFixed(1);
  return r.toFixed(2);
}

function formatSourceLabelTs(group: string): string {
  switch (normalizeDomainAlias(group)) {
    case "implicit":
      return "Implicit";
    case "explicit":
      return "Explicit";
    case "fractured":
      return "Fractured";
    case "crafted":
      return "Crafted";
    case "desecrated":
      return "Desecrated";
    case "rune":
      return "Rune";
    case "enchant":
      return "Enchant";
    default:
      return "Mod";
  }
}

function looksLikeRaritySuppressorTs(lower: string): boolean {
  return (
    lower.includes("rarity of items found") &&
    (lower.includes("other modifier") ||
      lower.includes("do not apply") ||
      lower.includes("cannot be increased") ||
      lower.includes("prevent") ||
      lower.includes("unaffected"))
  );
}

function looksLikeExcludedRarityTs(lower: string): boolean {
  return (
    lower.includes("in this area") ||
    lower.includes("map boss") ||
    lower.includes("low life") ||
    lower.includes("per socket") ||
    lower.includes("critical") ||
    lower.includes("monster")
  );
}

function buildMergedTierLabelTs(members: ParsedItemMod[]): string | null {
  const parts = members.map((m) => {
    if (m.affixKind === "Prefix") return m.tier !== null ? `P${m.tier}` : "P";
    if (m.affixKind === "Suffix") return m.tier !== null ? `S${m.tier}` : "S";
    switch (normalizeDomainAlias(m.group)) {
      case "fractured":
        return "F";
      case "desecrated":
        return "D";
      case "implicit":
        return "Im";
      case "enchant":
        return "En";
      case "crafted":
        return "C";
      case "rune":
        return "R";
      default:
        return m.tier !== null ? `T${m.tier}` : "E";
    }
  });
  return parts.length > 0 ? parts.join(" + ") : null;
}

function replaceFirstNumberTs(text: string, val: number): string {
  return text.replace(/([+-]?)\d+(?:\.\d+)?/, (_m, sign: string) => {
    const prefix = sign === "+" && val >= 0 ? "+" : "";
    return `${prefix}${formatCompactNumTs(val)}`;
  });
}

export function synthesizeSameStatMergesTs(
  item: ParsedPoe2Item,
  relaxPct: number,
  slot: Poe2Slot,
): CombinedModFilter[] {
  if (
    item.rarity === "Currency" ||
    item.rarity === "Gem" ||
    slot === "Waystone" ||
    slot === "Tablet" ||
    slot === "FlaskOrCharm"
  ) {
    return [];
  }

  const out: CombinedModFilter[] = [];
  const claimed = new Set<number>();
  const isArmourSlot = ["BodyArmour", "Helmet", "Gloves", "Boots", "Shield", "Focus"].includes(slot);

  // 1. Verified multi-domain additive families (`data/trade_stat_families.json`, e.g. Total Item Rarity)
  for (const fam of TRADE_STAT_FAMILY_MANIFEST.families) {
    let hasSuppressor = false;
    let hasUnresolvedConflict = false;
    const eligible: { idx: number; mod: ParsedItemMod; val: number }[] = [];
    const touched: number[] = [];

    item.mods.forEach((m, idx) => {
      if (m.group === "skill") return;
      const lower = m.text.toLowerCase();
      if (m.statId) {
        if (isFamilySuppressorStat(fam, m.statId)) {
          hasSuppressor = true;
          touched.push(idx);
          return;
        }
        if (isFamilyExcludedStat(fam, m.statId)) return;
        const parts = splitStatDomainAndSuffix(m.statId);
        if (parts && parts[1] === fam.suffix) {
          touched.push(idx);
          const normGrp = normalizeDomainAlias(m.group);
          const cap = m.valueCapability ?? (m.primaryValue !== null ? "numeric" : "presenceOnly");
          const numericOk = cap === "numeric" || cap === "numericAndOption";
          if (!numericOk || !fam.includedSourceGroups.includes(normGrp)) {
            hasUnresolvedConflict = true;
            return;
          }
          if (typeof m.primaryValue === "number" && Number.isFinite(m.primaryValue)) {
            eligible.push({ idx, mod: m, val: m.primaryValue });
          } else {
            hasUnresolvedConflict = true;
          }
        }
      } else if (fam.id === "item_rarity") {
        if (looksLikeRaritySuppressorTs(lower)) {
          hasSuppressor = true;
          touched.push(idx);
        } else if (lower.includes("rarity of items found") && !looksLikeExcludedRarityTs(lower)) {
          hasUnresolvedConflict = true;
          touched.push(idx);
        }
      }
    });

    if (hasSuppressor || hasUnresolvedConflict) {
      for (const idx of touched) claimed.add(idx);
      continue;
    }
    // Count contributing item lines, not the number of possible Trade filters.
    if (eligible.length < 2) continue;

    const totalValue = Math.round(eligible.reduce((acc, e) => acc + e.val, 0) * 100) / 100;

    for (const e of eligible) claimed.add(e.idx);

    const domainTotals = new Map<string, number>();
    for (const e of eligible) {
      const normGrp = normalizeDomainAlias(e.mod.group);
      const targetDom =
        normGrp === "explicit" || isInclusiveExplicitDomain(normGrp) ? "explicit" : normGrp;
      domainTotals.set(
        targetDom,
        Math.round(((domainTotals.get(targetDom) ?? 0) + e.val) * 100) / 100,
      );
    }

    const statEntries: CombinedStatEntry[] = [];
    let distinctActive = 0;
    for (const tid of fam.totalGroupTermIds) {
      const dom = splitStatDomainAndSuffix(tid)?.[0] ?? "";
      const present = domainTotals.has(dom);
      const realVal = present ? (domainTotals.get(dom) ?? 0) : null;
      if (present) distinctActive += 1;
      statEntries.push({
        id: tid,
        weight: 1,
        label: `${fam.displayTemplate} (${formatSourceLabelTs(dom)})`,
        memberValue: realVal !== null && realVal > 0 ? realVal : null,
      });
    }

    const members = eligible.map((e) => e.mod);
    const positiveAbs = eligible.map((e) => Math.abs(e.val)).filter((v) => v > 0);
    const minMember = positiveAbs.length > 0 ? Math.min(...positiveAbs) : null;
    const partsSummary = eligible.map(
      (e) => `${formatCompactNumTs(e.val)}% ${formatSourceLabelTs(e.mod.group)}`,
    );
    const displayText =
      fam.id === "item_rarity"
        ? `${formatCompactNumTs(totalValue)}% Total Item Rarity`
        : replaceFirstNumberTs(members[0].text, totalValue);

    out.push({
      id: `combined_${fam.id}`,
      family: fam.id,
      label: fam.label,
      summaryText: displayText,
      memberModIndices: eligible.map((e) => e.idx),
      mode: "weight",
      countMin: Math.max(1, Math.min(statEntries.length, distinctActive)),
      totalValue,
      min: totalValue > 0 ? relaxFilterMin(totalValue, relaxPct) : null,
      max: null,
      perStatMin: minMember !== null ? relaxFilterMin(minMember, 0.15) : null,
      statEntries,
      enabled: false,
      weightScore: 0,
      valueReason: `${fam.label} (${partsSummary.join(" + ")})`,
      isSameStatMerge: true,
      mergedTierLabel: buildMergedTierLabelTs(members),
      mergedScoreBreakdown: null,
      score5: 0,
      mergedDisplayText: displayText,
      singleStatId: null,
      pseudoStatId: null,
    });
  }

  // 2. Generic same-stat merges (resolved numeric statId only, exact suffix, includes rune & enchant)
  const unresolvedSkels = new Set<string>();
  item.mods.forEach((m, idx) => {
    if (claimed.has(idx) || m.group === "skill") return;
    if (!m.statId) {
      const sk = canonicalSkeletonTs(m.text);
      if (sk && sk.includes("#")) unresolvedSkels.add(sk);
    }
  });

  const groups = new Map<string, number[]>();
  item.mods.forEach((m, idx) => {
    if (claimed.has(idx) || m.group === "skill" || !m.statId) return;
    const cap = m.valueCapability ?? (m.primaryValue !== null ? "numeric" : "presenceOnly");
    if (cap !== "numeric" && cap !== "numericAndOption") return;
    if (typeof m.primaryValue !== "number" || !Number.isFinite(m.primaryValue)) return;
    const sk = canonicalSkeletonTs(m.text);
    if (!sk || !sk.includes("#") || unresolvedSkels.has(sk)) return;
    const parts = splitStatDomainAndSuffix(m.statId);
    if (!parts) return;
    const list = groups.get(parts[1]) ?? [];
    list.push(idx);
    groups.set(parts[1], list);
  });

  for (const [suffix, indices] of groups.entries()) {
    if (indices.length < 2) continue;
    const members = indices.map((i) => item.mods[i]);
    const skel = canonicalSkeletonTs(members[0].text);
    const memberGroups = new Set(members.map((m) => normalizeDomainAlias(m.group)));
    const rawStatIds = [...new Set(members.map((m) => m.statId!).filter(Boolean))];
    const allSameGroup = memberGroups.size === 1;

    const pseudoSpec = PSEUDO_BY_SKEL[skel];
    const pseudoStatId =
      pseudoSpec && !(pseudoSpec.excludeArmour && isArmourSlot) ? pseudoSpec.id : null;

    const statEntries: CombinedStatEntry[] = [];
    for (const m of members) {
      const sid = m.statId!;
      const normGrp = normalizeDomainAlias(m.group);
      const roll = typeof m.primaryValue === "number" ? Math.abs(m.primaryValue) : null;
      const effectiveId =
        !allSameGroup && isInclusiveExplicitDomain(normGrp) ? (m.explicitStatId ?? sid) : sid;
      const existing = statEntries.find((e) => e.id === effectiveId);
      if (existing) {
        if (roll !== null) {
          existing.memberValue =
            Math.round(((existing.memberValue ?? 0) + roll) * 100) / 100;
        }
      } else {
        statEntries.push({
          id: effectiveId,
          weight: 1,
          label: m.statText ?? m.text,
          memberValue: roll,
        });
      }
    }
    if (statEntries.length === 0) continue;

    const totalValue =
      Math.round(members.reduce((acc, m) => acc + (m.primaryValue ?? 0), 0) * 100) / 100;
    const absVals = members
      .map((m) => Math.abs(m.primaryValue ?? 0))
      .filter((v) => v > 0);
    const minMember = absVals.length > 0 ? Math.min(...absVals) : null;
    const templateMod = members.find((m) => m.group === "explicit") ?? members[0];
    const displayText = replaceFirstNumberTs(templateMod.text, totalValue);
    const singleStatId =
      pseudoStatId ?? (allSameGroup && rawStatIds.length === 1 ? rawStatIds[0] : null);
    const domainTag = allSameGroup ? [...memberGroups][0] : "multi";
    const slug = `${domainTag}_${suffix.replace(/[^a-zA-Z0-9]/g, "_")}`;

    out.push({
      id: `merge_same_${slug}`,
      family: "same_stat_merge",
      label: displayText,
      summaryText: displayText,
      memberModIndices: indices,
      mode: "weight",
      countMin: Math.max(1, statEntries.length),
      totalValue,
      min: relaxFilterMin(totalValue, relaxPct),
      max: null,
      perStatMin: minMember !== null ? relaxFilterMin(minMember, 0.15) : null,
      statEntries,
      enabled: false,
      weightScore: 0,
      valueReason: `Merged ${members.length} matching rolls (${members
        .map((m) => formatCompactNumTs(m.primaryValue ?? 0))
        .join(" + ")})`,
      isSameStatMerge: true,
      mergedTierLabel: buildMergedTierLabelTs(members),
      mergedScoreBreakdown: null,
      score5: 0,
      mergedDisplayText: displayText,
      singleStatId,
      pseudoStatId,
    });
  }

  return out;
}

const HEADHUNTER_STEALING_ENCHANT_ID_SET = new Set([
  "enchant.stat_1030618737",
  "enchant.stat_507999380",
  "enchant.stat_4029996157",
  "enchant.stat_1263439668",
  "enchant.stat_3139889462",
]);

const attributeStats = new Map([
  ["# to strength", "stat_4080418644"],
  ["# to dexterity", "stat_3261801346"],
  ["# to intelligence", "stat_328541901"],
  ["# to all attributes", "stat_1379411836"],
]);
const attributeIds = new Set([...attributeStats.values(), "stat_2897413282"]);

// Keep in sync with total_attributes in trade/combined_mods.rs.
function totalAttributes(item: ParsedPoe2Item, relaxPct: number, known?: Set<string>): CombinedModFilter | null {
  const members: number[] = [];
  const statEntries: CombinedStatEntry[] = [];
  let total = 0;
  item.mods.forEach((mod, index) => {
    const roll = mod.primaryValue;
    if (!roll || !Number.isFinite(roll) || mod.isBonded || ["skill", "rune", "enchant"].includes(mod.group)) return;
    const suffix = mod.statId?.split(".")[1];
    const attribute = suffix && attributeIds.has(suffix) ? suffix : attributeStats.get(canonicalSkeletonTs(mod.text));
    if (!attribute) return;
    const weight = attribute === "stat_1379411836" || attribute === "stat_2897413282" ? 3 : 1;
    const id = (mod.group === "implicit" ? "implicit." : "explicit.") + (suffix || attribute);
    total += roll * weight;
    members.push(index);
    const entry = statEntries.find(e => e.id === id);
    if (entry) entry.memberValue = (entry.memberValue ?? 0) + roll;
    else statEntries.push({ id, weight, label: mod.text, memberValue: roll });
  });
  if (total <= 0) return null;
  const pseudo = "pseudo.pseudo_total_attributes";
  const direct = !known || known.has(pseudo);
  const weightScore = !direct || members.length === 1 ? 42 : total >= 75 ? 78 : total >= 55 ? 67 : 42;
  return {
    id: "combined_attributes", family: "attributes", label: "Total Attributes",
    summaryText: `+${total} Total Attributes`, memberModIndices: members,
    mode: direct ? "weight" : "count", countMin: statEntries.length, totalValue: total,
    min: relaxFilterMin(total, relaxPct), max: null,
    perStatMin: relaxFilterMin(Math.min(...statEntries.map(e => e.memberValue!)), relaxPct),
    statEntries, enabled: false, weightScore, score5: Math.round(weightScore / 2) / 10,
    valueReason: "Strength + Dexterity + Intelligence. All Attributes counts three times.",
    isSameStatMerge: false, pseudoStatId: direct ? pseudo : null,
  };
}

export function scoreItemDev(
  item: ParsedPoe2Item,
  quickVal: QuickValuation | null,
  relaxPct = 0.1,
  knownStatIds?: Set<string>,
): CouldValueSignal {
  const slot = classifyPoe2Slot(item);
  const filterIdxByMod: (number | null)[] = [];
  let cursor = 0;
  for (const m of item.mods) {
    if (m.statId) {
      filterIdxByMod.push(cursor++);
    } else {
      filterIdxByMod.push(null);
    }
  }

  if (slot === "CurrencyOrGem") {
    const modScores: ModScoreDetail[] = item.mods.map((_, i) => ({
      modIndex: i,
      filterIndex: filterIdxByMod[i],
      weight: 0,
      autoSelected: false,
      reason: null,
      isRedundantWithAggregate: false,
      isDeadMod: false,
      discreteExactMin: false,
    }));
    if (quickVal) {
      const score =
        quickVal.unitDivine >= 1 || quickVal.stackDivine >= 1
          ? 90
          : quickVal.unitExalt >= 15 || quickVal.stackExalt >= 30
            ? 68
            : quickVal.unitExalt >= 2
              ? 45
              : 22;
      const tier =
        score >= 72
          ? "High Potential"
          : score >= 48
            ? "Decent / Sellable"
            : score >= 30
              ? "Niche / Check"
              : "Likely Low Value";
      const reasons = [`Market rate via ${quickVal.source}`];
      if (item.stackSize > 1) reasons.push(`${item.stackSize}× stack`);
      return { tier, score, reasons, selectedModIndices: [], selectedProperties: [], modScores };
    }
    return {
      tier: "Niche / Check",
      score: 45,
      reasons: ["Live market lookup"],
      selectedModIndices: [],
      selectedProperties: [],
      modScores,
    };
  }

  if (item.rarity === "Unique") {
    const selectedModIndices: number[] = [];
    const modScores: ModScoreDetail[] = [];
    const reasons: string[] = [];
    let score = 45;
    item.mods.forEach((m, idx) => {
      const isPipe = Boolean(m.statId?.includes("|"));
      const isHhSteal = Boolean(m.statId && HEADHUNTER_STEALING_ENCHANT_ID_SET.has(m.statId));
      const isDes = m.group === "desecrated";
      const overroll = !!m.statId && isVaalOverroll(item, m);
      const autoSel = overroll || isPipe || isHhSteal || (isDes && selectedModIndices.length < 2);
      if (autoSel) selectedModIndices.push(idx);
      modScores.push({
        modIndex: idx,
        filterIndex: filterIdxByMod[idx],
        weight: overroll || isPipe ? 92 : isHhSteal ? 90 : isDes ? 76 : 40,
        autoSelected: autoSel,
        reason: overroll ? "Vaal roll above the normal range" : isPipe
          ? "Variant-defining Unique mod"
          : isHhSteal
            ? "Headhunter Corruption Enchant"
            : isDes
              ? "Desecrated Unique mod"
              : null,
        isRedundantWithAggregate: false,
        isDeadMod: false,
        discreteExactMin: isTabletUsageMod(item, m),
      });
    });
    if (quickVal) {
      if (quickVal.unitDivine >= 1) {
        score = 92;
        reasons.push(`${quickVal.unitDivine.toFixed(1)} Div cached (${quickVal.source})`);
      } else if (quickVal.unitExalt >= 25) {
        score = 70;
        reasons.push(`${Math.round(quickVal.unitExalt)} Ex cached (${quickVal.source})`);
      } else if (quickVal.unitExalt >= 5) {
        score = 48;
        reasons.push(`${Math.round(quickVal.unitExalt)} Ex cached (${quickVal.source})`);
      } else {
        score = 26;
        reasons.push(`${quickVal.unitExalt.toFixed(1)} Ex cached (${quickVal.source})`);
      }
    }
    if (item.twiceCorrupted) {
      score = Math.max(78, score + 20);
      reasons.push("Twice Corrupted");
    }
    if ((item.sockets ?? 0) >= 3) {
      score = Math.max(74, score + 12);
      reasons.push(`${item.sockets} Augment Sockets`);
    }
    if (selectedModIndices.length > 0) {
      score = Math.max(62, score + 10);
      reasons.push("Variant-specific Unique roll");
    }
    if (item.mods.some((m) => m.group === "enchant")) {
      score += 8;
      reasons.push("Corrupted Enchantment");
    }
    const finalScore = Math.max(0, Math.min(100, Math.round(score)));
    const tier =
      finalScore >= 72
        ? "High Potential"
        : finalScore >= 48
          ? "Decent / Sellable"
          : finalScore >= 30 || !quickVal
            ? "Niche / Check"
            : "Likely Low Value";
    const displayTotals = synthesizeSameStatMergesTs(item, relaxPct, slot).map((c) => ({
      ...c,
      enabled: false,
    }));
    if (!["Waystone", "Tablet", "FlaskOrCharm"].includes(slot)) {
      const attributes = totalAttributes(item, relaxPct, knownStatIds);
      if (attributes) displayTotals.push(attributes);
    }
    return {
      tier,
      score: finalScore,
      reasons: reasons.length ? reasons.slice(0, 3) : ["Check Unique roll & corruption comps"],
      selectedModIndices,
      selectedProperties: [],
      modScores,
      combinedMods: displayTotals,
    };
  }

  // Aggregate properties
  const selectedProperties: AutoSelectPropertySuggestion[] = [];
  let suppressLocalWeapon = false;
  let suppressLocalArmour = false;
  let propBonus = 0;

  if (slot === "AttackWeapon" && item.weaponStats) {
    const ws = item.weaponStats;
    const effPdps = ws.physicalDpsQ20 ?? ws.physicalDps;
    const effTotal = ws.totalDpsQ20 ?? ws.totalDps;
    if (effPdps >= 250 && effPdps >= effTotal * 0.65) {
      selectedProperties.push({
        key: "pdps",
        label: "Physical DPS",
        minValue: effPdps,
        reason: `${Math.round(effPdps)} pDPS`,
      });
      suppressLocalWeapon = true;
      propBonus += effPdps >= 600 ? 38 : effPdps >= 420 ? 26 : 15;
    } else if (ws.elementalDps >= 250 && ws.elementalDps >= effTotal * 0.65) {
      selectedProperties.push({
        key: "edps",
        label: "Elemental DPS",
        minValue: ws.elementalDps,
        reason: `${Math.round(ws.elementalDps)} eDPS`,
      });
      suppressLocalWeapon = true;
      propBonus += ws.elementalDps >= 600 ? 36 : ws.elementalDps >= 420 ? 24 : 14;
    } else if (effTotal >= 300) {
      selectedProperties.push({
        key: "dps",
        label: "Total DPS",
        minValue: effTotal,
        reason: `${Math.round(effTotal)} Total DPS`,
      });
      suppressLocalWeapon = true;
      propBonus += effTotal >= 650 ? 36 : effTotal >= 450 ? 24 : 14;
    }
  }

  if (["BodyArmour", "Helmet", "Gloves", "Boots", "Shield", "Focus"].includes(slot) && item.defenseStats) {
    const d = item.defenseStats;
    const thresh =
      slot === "BodyArmour"
        ? { es: 380, ev: 900, ar: 1000, ward: 260 }
        : slot === "Helmet"
          ? { es: 220, ev: 420, ar: 460, ward: 150 }
          : slot === "Shield" || slot === "Focus"
            ? { es: 220, ev: 420, ar: 500, ward: 140 }
            : { es: 140, ev: 280, ar: 320, ward: 130 };
    let best: { key: string; label: string; val: number; ratio: number } | null = null;
    const consider = (key: string, label: string, val: number | null, t: number) => {
      if (val && val >= t) {
        const ratio = val / t;
        if (!best || ratio > best.ratio) best = { key, label, val, ratio };
      }
    };
    consider("es", "Energy Shield", d.energyShieldQ20 ?? d.energyShield, thresh.es);
    consider("ward", "Runic Ward", d.runicWardQ20 ?? d.runicWard, thresh.ward);
    consider("ev", "Evasion", d.evasionQ20 ?? d.evasion, thresh.ev);
    consider("ar", "Armour", d.armourQ20 ?? d.armour, thresh.ar);

    if (best && (slot !== "Boots" || (best as { ratio: number }).ratio >= 1.25)) {
      const b = best as { key: string; label: string; val: number; ratio: number };
      selectedProperties.push({
        key: b.key,
        label: b.label,
        minValue: b.val,
        reason: `${Math.round(b.val)} ${b.label}`,
      });
      suppressLocalArmour = true;
      propBonus += Math.max(12, Math.min(28, b.ratio * 14));
    }
    if (slot === "BodyArmour" && d.spirit && d.spirit >= 30) {
      selectedProperties.push({
        key: "spirit",
        label: "Spirit",
        minValue: d.spirit,
        reason: `+${Math.round(d.spirit)} Spirit`,
      });
      propBonus += 22;
    }
  }

  if (slot === "CasterWeapon" && item.defenseStats?.spirit && item.defenseStats.spirit >= 120) {
    selectedProperties.push({
      key: "spirit",
      label: "Spirit",
      minValue: item.defenseStats.spirit,
      reason: `${Math.round(item.defenseStats.spirit)} Spirit`,
    });
    propBonus += item.defenseStats.spirit >= 160 ? 26 : 15;
  }

  if (hasExtraSockets(item, slot) && selectedProperties.length < 2 && slot !== "Waystone" && item.sockets) {
    selectedProperties.push({
      key: "sockets",
      label: "Augment Sockets",
      minValue: item.sockets,
      reason: `${item.sockets} Sockets`,
    });
    propBonus += 10;
  }

  if (slot === "Waystone" && item.waystoneStats) {
    const w = item.waystoneStats;
    if (w.tier !== null) {
      selectedProperties.push({
        key: "waystone_tier",
        label: "Waystone Tier",
        minValue: w.tier,
        reason: `Tier ${w.tier} Waystone`,
      });
    }
    if (w.itemRarity && w.itemRarity >= 60) {
      selectedProperties.push({
        key: "waystone_iir",
        label: "Item Rarity",
        minValue: w.itemRarity,
        reason: `+${Math.round(w.itemRarity)}% Item Rarity`,
      });
    }
    if (w.packSize && w.packSize >= 20) {
      selectedProperties.push({
        key: "waystone_pack",
        label: "Pack Size",
        minValue: w.packSize,
        reason: `+${Math.round(w.packSize)}% Pack Size`,
      });
    }
  }

  // Score each modifier
  const modScores: ModScoreDetail[] = item.mods.map((m, idx) => {
    const low = m.text.toLowerCase();
    const val = m.primaryValue ?? 0;
    if (slot === "Waystone") {
      return {
        modIndex: idx,
        filterIndex: filterIdxByMod[idx],
        weight: 0,
        autoSelected: false,
        reason: null,
        isRedundantWithAggregate: false,
        isDeadMod: true,
        discreteExactMin: false,
      };
    }
    if (suppressLocalWeapon && isLocalWeaponDmg(low)) {
      return {
        modIndex: idx,
        filterIndex: filterIdxByMod[idx],
        weight: 22,
        autoSelected: false,
        reason: "Covered by aggregate DPS filter",
        isRedundantWithAggregate: true,
        isDeadMod: false,
        discreteExactMin: false,
      };
    }
    if (suppressLocalArmour && isLocalArmourDef(low)) {
      return {
        modIndex: idx,
        filterIndex: filterIdxByMod[idx],
        weight: 20,
        autoSelected: false,
        reason: "Covered by aggregate Defense filter",
        isRedundantWithAggregate: true,
        isDeadMod: false,
        discreteExactMin: false,
      };
    }
    if (!isTabletUsageMod(item, m) && isDeadMod(low, val, slot)) {
      return {
        modIndex: idx,
        filterIndex: filterIdxByMod[idx],
        weight: 5,
        autoSelected: false,
        reason: "Low-impact modifier",
        isRedundantWithAggregate: false,
        isDeadMod: true,
        discreteExactMin: false,
      };
    }

    const base = classifyMod(low, val, slot);
    let weight = base.weight;
    let reason = base.reason;
    if (m.tier !== null) {
      if (m.tier === 1) {
        weight += 16;
        if (reason && !reason.startsWith("T1 ")) reason = `T1 ${reason}`;
      } else if (m.tier === 2) {
        weight += 9;
      } else if (m.tier === 3) {
        weight += 3;
      } else if (m.tier >= 6) {
        weight -= 10;
      }
    }
    const pct = rollPercentile(m);
    if (pct !== null) {
      if (pct >= 0.85) weight += 6;
      else if (pct <= 0.2) weight -= 4;
    }
    if (m.group === "fractured" && weight >= 45) {
      weight += 12;
      if (reason) reason = `Fractured ${reason}`;
    } else if (m.group === "desecrated" && weight >= 45) {
      weight += 6;
    } else if (["rune", "enchant", "skill"].includes(m.group)) {
      weight = Math.min(40, weight);
    }

    return {
      modIndex: idx,
      filterIndex: filterIdxByMod[idx],
      weight: Math.max(0, Math.min(100, weight)),
      autoSelected: false,
      reason,
      isRedundantWithAggregate: false,
      isDeadMod: false,
      discreteExactMin: base.discrete || isTabletUsageMod(item, m),
    };
  });

  const eleResMembers: [number, number][] = [];
  if (item.rarity.toLowerCase() !== "unique") {
    item.mods.forEach((m, idx) => {
      if (["rune", "enchant", "skill"].includes(m.group)) return;
      const low = m.text.toLowerCase();
      const val = Math.abs(m.primaryValue ?? 0);
      if (val <= 0) return;
      if (low.includes("resistance") && !low.includes("chaos") && !low.includes("maximum")) {
        if (low.includes("to all elemental resistances")) {
          eleResMembers.push([idx, val * 3]);
        } else if (
          low.includes("to fire resistance") ||
          low.includes("to cold resistance") ||
          low.includes("to lightning resistance")
        ) {
          eleResMembers.push([idx, val]);
        }
      }
    });
  }

  const combinedMods: CombinedModFilter[] = synthesizeSameStatMergesTs(item, relaxPct, slot);
  if (!["Waystone", "Tablet", "FlaskOrCharm"].includes(slot)) {
    const attributes = totalAttributes(item, relaxPct, knownStatIds);
    if (attributes) combinedMods.push(attributes);
  }
  const eleResCovered = new Set<number>();
  if (eleResMembers.length > 0) {
    const total = Math.round(eleResMembers.reduce((acc, [, v]) => acc + v, 0) * 10) / 10;
    const singleAll =
      eleResMembers.length === 1 &&
      item.mods[eleResMembers[0][0]].text.toLowerCase().includes("to all elemental resistances");
    let eleWeight =
      eleResMembers.length === 1
        ? singleAll
          ? total >= 42
            ? 80
            : total >= 30
              ? 70
              : total >= 21
                ? 56
                : 38
          : total >= 38
            ? 74
            : total >= 30
              ? 64
              : total >= 22
                ? 50
                : 30
        : total >= 100
          ? 84
          : total >= 72
            ? 74
            : total >= 55
              ? 58
              : 38;
    for (const [mIdx] of eleResMembers) {
      eleResCovered.add(mIdx);
      const ms = modScores[mIdx];
      if (ms && !ms.isDeadMod && !ms.isRedundantWithAggregate) {
        eleWeight = Math.max(eleWeight, ms.weight);
      }
    }
    eleWeight = Math.max(0, Math.min(100, eleWeight));
    const shouldEnableEleRes = slot !== "Waystone" && eleWeight >= 66;
    const resEntries: CombinedStatEntry[] = [
      { id: "explicit.stat_3372524247", weight: 1, label: "+#% to Fire Resistance" },
      { id: "explicit.stat_4220027924", weight: 1, label: "+#% to Cold Resistance" },
      { id: "explicit.stat_1671376347", weight: 1, label: "+#% to Lightning Resistance" },
      { id: "explicit.stat_2901986750", weight: 3, label: "+#% to all Elemental Resistances" },
    ];
    const activeResIds = new Set<string>();
    for (const [mIdx] of eleResMembers) {
      const m = item.mods[mIdx];
      const low = m.text.toLowerCase();
      const roll = Math.abs(m.primaryValue ?? 0);
      if (normalizeDomainAlias(m.group) === "implicit" && m.statId) {
        const w = low.includes("to all elemental resistances") ? 3 : 1;
        const ex = resEntries.find((e) => e.id === m.statId);
        if (ex) ex.memberValue = Math.round(((ex.memberValue ?? 0) + roll) * 100) / 100;
        else resEntries.push({ id: m.statId, weight: w, label: m.statText ?? m.text, memberValue: roll });
        activeResIds.add(m.statId);
      } else {
        const expId = low.includes("to all elemental resistances")
          ? "explicit.stat_2901986750"
          : low.includes("to fire resistance")
            ? "explicit.stat_3372524247"
            : low.includes("to cold resistance")
              ? "explicit.stat_4220027924"
              : "explicit.stat_1671376347";
        const ex = resEntries.find((e) => e.id === expId);
        if (ex) ex.memberValue = Math.round(((ex.memberValue ?? 0) + roll) * 100) / 100;
        activeResIds.add(expId);
      }
    }
    combinedMods.push({
      id: "combined_ele_res",
      family: "ele_res",
      label: "Total Elemental Resistance",
      summaryText:
        eleResMembers.length === 1
          ? `+${Math.round(total)}% Total Elemental Resistance`
          : `+${Math.round(total)}% Total Elemental Resistance (${eleResMembers.length} mods)`,
      memberModIndices: eleResMembers.map(([i]) => i),
      mode: "weight",
      countMin: Math.max(1, Math.min(resEntries.length, activeResIds.size)),
      totalValue: total,
      min: relaxFilterMin(total, 0.1),
      max: null,
      perStatMin: relaxFilterMin(Math.min(...eleResMembers.map(([, v]) => v), 45), 0.15),
      statEntries: resEntries,
      enabled: shouldEnableEleRes,
      weightScore: eleWeight,
      valueReason: `Total Elemental Resistance (+${Math.round(total)}%)`,
      isSameStatMerge: false,
      score5: Math.round(Math.min(5, Math.max(0, eleWeight / 20)) * 10) / 10,
      pseudoStatId: "pseudo.pseudo_total_elemental_resistance",
    });
  }

  // Reserve individual Vaal rolls before totals, as in the native scorer.
  const budget = slot === "Waystone" ? 0 : slot === "Jewel" ? 3 : Math.max(0, MAX_AUTO_FILTERS - selectedProperties.length);
  const selectedModIndices: number[] = [];
  for (const detail of modScores) {
    if (selectedModIndices.length >= budget) break;
    if (detail.filterIndex == null || !isVaalOverroll(item, item.mods[detail.modIndex])) continue;
    detail.autoSelected = true;
    detail.reason = "Vaal roll above the normal range";
    selectedModIndices.push(detail.modIndex);
  }
  if (selectedModIndices.some(i => eleResCovered.has(i))) eleResCovered.clear();
  // Calibrate same-stat merges & verified family totals against strongest member (never summing importance scores)
  const coveredByEnabledCombined = new Set<number>(eleResCovered);
  for (const cf of combinedMods) {
    if (cf.memberModIndices.some(i => selectedModIndices.includes(i)) || selectedModIndices.length >= budget) {
      cf.enabled = false;
      continue;
    }
    if (cf.family === "attributes") {
      if (cf.weightScore >= 66 && !cf.memberModIndices.some(i => coveredByEnabledCombined.has(i)) &&
          selectedModIndices.length + combinedMods.filter(c => c.enabled).length < budget) {
        cf.enabled = true;
        for (const i of cf.memberModIndices) coveredByEnabledCombined.add(i);
      }
      continue;
    }
    if (!cf.isSameStatMerge) continue;
    const members = cf.memberModIndices.map((idx) => modScores[idx]).filter(Boolean);
    const mergedText = (cf.mergedDisplayText ?? cf.summaryText).toLowerCase();
    const mergedCls = classifyMod(mergedText, cf.totalValue, slot);
    const maxMemberW = members.reduce((m, d) => Math.max(m, d.weight), 0);
    const finalW = Math.max(0, Math.min(100, Math.max(mergedCls.weight, maxMemberW)));
    cf.weightScore = finalW;
    cf.score5 = Math.round((finalW / 20) * 10) / 10;
    const parts = members.map((d) => (Math.round((d.weight / 20) * 10) / 10).toFixed(1));
    if (parts.length >= 2) cf.mergedScoreBreakdown = parts.join(" + ");
    const coveredByEleRes =
      eleResCovered.size > 0 &&
      cf.memberModIndices.length > 0 &&
      cf.memberModIndices.every((mIdx) => eleResCovered.has(mIdx));
    if (
      !coveredByEleRes &&
      slot !== "Waystone" &&
      finalW >= 66 &&
      !cf.memberModIndices.some((mIdx) => coveredByEnabledCombined.has(mIdx)) &&
      selectedModIndices.length + combinedMods.filter((c) => c.enabled).length < budget
    ) {
      cf.enabled = true;
      for (const mIdx of cf.memberModIndices) coveredByEnabledCombined.add(mIdx);
    }
  }

  const propUsed = selectedProperties.length + combinedMods.filter((c) => c.enabled).length;
  const maxMods =
    slot === "Waystone" ? 0 : slot === "Jewel" ? 3 : Math.max(0, Math.min(4, MAX_AUTO_FILTERS - propUsed));
  const candidates = modScores
    .filter(
      (d) =>
        !d.autoSelected &&
        !d.isDeadMod &&
        !d.isRedundantWithAggregate &&
        !coveredByEnabledCombined.has(d.modIndex) &&
        d.weight >= 44 &&
        !["rune", "enchant", "skill"].includes(item.mods[d.modIndex].group),
    )
    .sort((a, b) => b.weight - a.weight || a.modIndex - b.modIndex);

  for (const c of candidates) {
    if (selectedModIndices.length >= maxMods) break;
    if (propUsed + selectedModIndices.length >= 3 && c.weight < 62) continue;
    modScores[c.modIndex].autoSelected = true;
    selectedModIndices.push(c.modIndex);
  }

  const reasonsPrio: [number, string][] = [];
  for (const p of selectedProperties) {
    reasonsPrio.push([p.key === "pdps" || p.key === "edps" || p.key === "dps" ? 88 : 74, p.reason]);
  }
  for (const cf of combinedMods) {
    if (cf.enabled) {
      reasonsPrio.push([cf.weightScore, cf.summaryText]);
    }
  }
  for (const idx of selectedModIndices) {
    const r = modScores[idx].reason;
    if (r) reasonsPrio.push([modScores[idx].weight, r]);
  }
  const hasHighIlvl = (item.itemLevel ?? 0) >= 81;
  const hasStrongFrac = modScores.some(
    (d) => item.mods[d.modIndex].group === "fractured" && d.weight >= 65,
  );
  const extraSocks = hasExtraSockets(item, slot);
  if (extraSocks && !selectedProperties.some((p) => p.key === "sockets")) {
    reasonsPrio.push([64, `${item.sockets} Augment Sockets`]);
  }
  if (item.twiceCorrupted) reasonsPrio.push([68, "Twice Corrupted"]);

  const weights = modScores
    .filter((d) => !d.isDeadMod && !d.isRedundantWithAggregate)
    .map((d) => d.weight)
    .sort((a, b) => b - a);
  const strongCount = weights.filter((w) => w >= 60).length;
  const top3 = weights.slice(0, 3);
  const avgTop3 = top3.length ? top3.reduce((a, b) => a + b, 0) / top3.length : 0;

  let rawScore = propBonus + avgTop3 * 0.68 + strongCount * 8.5;
  if (hasStrongFrac) rawScore += 12;
  if (hasHighIlvl && !item.corrupted) rawScore += 4;
  if (extraSocks) rawScore += 6;
  if (slot === "Waystone" && item.waystoneStats) {
    const w = item.waystoneStats;
    rawScore =
      ((w.tier ?? 1) / 16) * 35 +
      Math.min(1, (w.itemRarity ?? 0) / 140) * 35 +
      Math.min(1, (w.packSize ?? 0) / 40) * 20 +
      Math.min(1, (w.waystoneDropChance ?? 0) / 300) * 10;
  }

  const score = Math.max(0, Math.min(100, Math.round(rawScore)));
  const isCraftingBase =
    !item.corrupted &&
    (item.rarity === "Normal" || item.rarity === "Magic" || (hasStrongFrac && strongCount <= 2)) &&
    (hasHighIlvl || hasStrongFrac || extraSocks);

  const tier =
    isCraftingBase && score < 72
      ? "Crafting Base"
      : score >= 72
        ? "High Potential"
        : score >= 48
          ? "Decent / Sellable"
          : slot === "Waystone" || slot === "Tablet" || score >= 30
            ? "Niche / Check"
            : "Likely Low Value";

  reasonsPrio.sort((a, b) => b[0] - a[0]);
  const reasons: string[] = [];
  for (const [, r] of reasonsPrio) {
    if (!reasons.some((x) => x.toLowerCase() === r.toLowerCase())) reasons.push(r);
    if (reasons.length >= 3) break;
  }
  if (!reasons.length) {
    reasons.push(
      tier === "Likely Low Value"
        ? "Low-impact or low-tier modifiers"
        : "Check live listings for exact comps",
    );
  }

  return {
    tier,
    score,
    reasons,
    selectedModIndices,
    selectedProperties,
    modScores,
    combinedMods,
  };
}

export function applyCouldValueToFiltersTs(
  item: ParsedPoe2Item,
  signal: CouldValueSignal,
  filters: PriceCheckFilterState,
  relaxPct: number,
): PriceCheckFilterState {
  const next: PriceCheckFilterState = {
    ...filters,
    mods: filters.mods.map((m) => ({ ...m })),
    combinedMods: (signal.combinedMods ?? filters.combinedMods ?? []).map((c) => ({
      ...c,
      memberModIndices: [...c.memberModIndices],
      statEntries: c.statEntries.map((e) => ({ ...e })),
      min: relaxPct <= 0 ? c.totalValue : relaxFilterMin(c.totalValue, relaxPct),
      max: null,
    })),
  };

  for (const p of signal.selectedProperties) {
    const val =
      p.key === "waystone_tier" || p.key === "sockets"
        ? Math.round(p.minValue)
        : relaxFilterMin(p.minValue, relaxPct);
    switch (p.key) {
      case "pdps":
        next.minPdps = val;
        break;
      case "edps":
        next.minEdps = val;
        break;
      case "dps":
        next.minDps = val;
        break;
      case "es":
        next.minEnergyShield = val;
        break;
      case "ev":
        next.minEvasion = val;
        break;
      case "ar":
        next.minArmour = val;
        break;
      case "ward":
        next.minRunicWard = val;
        break;
      case "spirit":
        next.minSpirit = val;
        break;
      case "sockets":
        next.minSockets = val;
        break;
      case "waystone_tier":
        next.minWaystoneTier = val;
        break;
      case "waystone_iir":
        next.minWaystoneIir = val;
        break;
      case "waystone_pack":
        next.minWaystonePackSize = val;
        break;
    }
  }

  for (const d of signal.modScores) {
    if (d.filterIndex === null || !next.mods[d.filterIndex]) continue;
    if (d.autoSelected) {
      next.mods[d.filterIndex].enabled = true;
      const mod = item.mods[d.modIndex];
      const cap = mod?.valueCapability ?? next.mods[d.filterIndex].valueCapability;
      const rawVal =
        cap === "presenceOnly" || cap === "optionOnly" ? null : (mod?.primaryValue ?? null);
      if (rawVal !== null) {
        const bounds = relaxedBoundsForMod(
          rawVal,
          Boolean(mod?.negated),
          d.discreteExactMin || Boolean(mod && (isTabletUsageMod(item, mod) || isVaalOverroll(item, mod))),
          relaxPct,
        );
        next.mods[d.filterIndex].min = bounds.min;
        next.mods[d.filterIndex].max = bounds.max;
      }
    }
  }

  return next;
}
