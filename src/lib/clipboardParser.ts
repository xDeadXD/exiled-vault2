import type {
  DefenseStats,
  ModRollRange,
  ParsedPoe2Item,
  RichItemMetadata,
  WaystoneStats,
  WeaponCombatStats,
} from "@/types/app";

export interface TsBaseInfo {
  baseType: string;
  itemClass: string;
  tradeCategory: string;
  uiCategory: string;
}

export interface TsItemBaseResolver {
  resolveBase: (baseType: string) => TsBaseInfo | null;
  extractMagicBase: (fullName: string) => TsBaseInfo | null;
}

/**
 * Sign-aware `-10%` roll relax math mirroring Rust `clipboard::parser::relax_filter_min`:
 * positive values loosen downward (`100 -> 90`), negative values loosen further negative (`-8 -> -8.8`).
 */
export function relaxFilterMin(value: number, pct = 0.1): number {
  if (!Number.isFinite(value)) return value;
  const relaxed = value - Math.abs(value) * pct;
  if (Math.abs(value) >= 10 && Math.abs(value % 1) < 1e-6) {
    return Math.floor(relaxed + 1e-9);
  }
  return Math.floor(relaxed * 100 + 1e-9) / 100;
}

export function relaxFilterMax(value: number, pct = 0.1): number {
  if (!Number.isFinite(value)) return value;
  const relaxed = value + Math.abs(value) * pct;
  if (Math.abs(value) >= 10 && Math.abs(value % 1) < 1e-6) {
    return Math.ceil(relaxed - 1e-9);
  }
  return Math.ceil(relaxed * 100 - 1e-9) / 100;
}

/**
 * Polarity-correct filter bounds mirroring Rust `trade::relaxed_bounds_for_mod`:
 * negated negative rolls (e.g. "reduced Attribute Requirements" / "reduced Duration" stored
 * as negative values against an "increased" stat) set `max` (loosening upward via `relaxFilterMax`)
 * instead of `min`.
 */
export function relaxedBoundsForMod(
  primaryValue: number | null | undefined,
  negated: boolean,
  discreteExact: boolean,
  relaxPct = 0.1,
): { min: number | null; max: number | null } {
  if (primaryValue === null || primaryValue === undefined || !Number.isFinite(primaryValue)) {
    return { min: null, max: null };
  }
  if (negated && primaryValue < 0) {
    const bound =
      relaxPct <= 0 || discreteExact ? primaryValue : relaxFilterMax(primaryValue, relaxPct);
    return { min: null, max: bound };
  }
  const bound =
    relaxPct <= 0 || discreteExact ? primaryValue : relaxFilterMin(primaryValue, relaxPct);
  return { min: bound, max: null };
}

export function hasExtraAugmentSockets(item: ParsedPoe2Item): boolean {
  if (item.rarity === "Gem") return false;
  const s = item.sockets ?? 0;
  if (s <= 0) return false;
  const tc = (item.tradeCategory ?? "").toLowerCase();
  const cls = (item.itemClass ?? "").toLowerCase();
  const isThreeSocketMaxBase =
    tc === "armour.chest" ||
    tc === "weapon.spear" ||
    tc === "weapon.bow" ||
    tc === "weapon.crossbow" ||
    tc === "weapon.warstaff" ||
    tc === "weapon.staff" ||
    tc === "weapon.twosword" ||
    tc === "weapon.twoaxe" ||
    tc === "weapon.twomace" ||
    tc === "weapon.trap" ||
    tc === "weapon.talisman" ||
    cls.includes("body armour") ||
    cls.includes("two hand") ||
    cls.includes("spear") ||
    cls.includes("bow") ||
    cls.includes("quartersta") ||
    cls.includes("staves") ||
    cls.includes("talisman") ||
    (cls.includes("trap") && !cls.includes("gem"));
  return isThreeSocketMaxBase ? s >= 3 : s >= 2;
}

/** Keep the base locked when it carries distinct market value. */
export function isValueBearingBaseType(item: ParsedPoe2Item): boolean {
  const tc = (item.tradeCategory ?? "").toLowerCase();
  if (tc === "map.waystone") return false;
  const rarity = item.rarity.toLowerCase();
  if (
    rarity === "unique" ||
    rarity === "gem" ||
    rarity === "currency" ||
    rarity === "normal" ||
    item.unidentified
  ) {
    return true;
  }
  if (tc === "jewel" || tc.startsWith("jewel.") || tc === "map.tablet") {
    return true;
  }
  if (
    !item.corrupted &&
    (rarity === "normal" || rarity === "magic") &&
    ((item.quality !== null && item.quality > 20) ||
      item.name.toLowerCase().startsWith("exceptional ") ||
      item.baseType.toLowerCase().startsWith("exceptional "))
  ) {
    return true;
  }
  const baseLow = item.baseType.trim().toLowerCase();
  if (
    baseLow === "breach ring" ||
    baseLow === "stellar amulet" ||
    baseLow === "solar amulet" ||
    baseLow === "gold ring" ||
    baseLow === "gold amulet" ||
    baseLow === "heavy belt" ||
    baseLow === "utility belt" ||
    baseLow === "gemini bow" ||
    baseLow === "dualstring bow" ||
    baseLow.startsWith("runeforged ") ||
    baseLow.startsWith("runemastered ")
  ) {
    return true;
  }
  return false;
}

/**
 * Full TypeScript mirror of `src-tauri/src/clipboard/parser.rs` for instant Vite browser QA
 * and client-side preview (handles Ctrl+C and Ctrl+Alt+C PoE 2 items, Twice Corrupted,
 * Runic Ward, Catalyst Quality, Bonded runes, single-line Requires, Charms/Flasks, Waystones).
 */
export function parseFullPoe2ClipboardText(
  raw: string,
  resolver?: TsItemBaseResolver | null,
): ParsedPoe2Item | null {
  const normalized = raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n").trim();
  if (!normalized) return null;

  const sections = splitSections(normalized);
  if (sections.length === 0) return null;

  let itemClass = "";
  let rarity = "";
  const headerNames: string[] = [];

  for (const line of sections[0]) {
    if (line.startsWith("Item Class:")) {
      itemClass = line.slice("Item Class:".length).trim();
    } else if (line.startsWith("Rarity:")) {
      rarity = normalizeRarity(line.slice("Rarity:".length).trim());
    } else {
      headerNames.push(line);
    }
  }

  if (!rarity && !itemClass) return null;
  if (!rarity) {
    const low = itemClass.toLowerCase();
    rarity = low.includes("currency") ? "Currency" : low.includes("gem") ? "Gem" : "Normal";
  }

  const singleHeaderLine = headerNames.length === 1;
  const name = headerNames[0]?.trim() || "Unknown Item";
  let baseType = headerNames[1]?.trim() || name;
  if (singleHeaderLine && rarity === "Magic") {
    baseType = extractMagicBase(name, resolver);
  }

  const resolved =
    resolver?.resolveBase(baseType) ??
    (rarity === "Magic" ? resolver?.extractMagicBase(name) ?? null : null);
  if (resolved) {
    if (rarity === "Magic" && resolved.baseType) baseType = resolved.baseType;
    if (!itemClass && resolved.itemClass) itemClass = resolved.itemClass;
  }

  let tradeCategory: string | null =
    resolved?.tradeCategory ?? inferTradeCategory(itemClass, rarity, name, baseType);
  if (!itemClass && tradeCategory) {
    itemClass = itemClassFromTradeCategory(tradeCategory);
  }

  const uiCategory =
    rarity === "Unique"
      ? "Uniques"
      : resolved?.uiCategory ?? inferCategory(itemClass, rarity, name, baseType);

  const item: ParsedPoe2Item = {
    rawText: normalized,
    itemClass,
    tradeCategory,
    rarity,
    name,
    baseType,
    category: uiCategory,
    stackSize: 1,
    maxStackSize: null,
    itemLevel: null,
    areaLevel: null,
    quality: null,
    qualityType: null,
    sockets: null,
    gemLevel: null,
    gemSockets: null,
    corrupted: false,
    twiceCorrupted: false,
    unidentified: false,
    unidentifiedTier: null,
    mirrored: false,
    limitedTo: null,
    radius: null,
    weaponStats: null,
    defenseStats: null,
    waystoneStats: null,
    grantedSkills: [],
    properties: [],
    requirements: [],
    mods: [],
    flavourText: [],
    note: null,
    richMeta: {
      itemClass,
      rarity,
      name,
      baseType,
      category: uiCategory,
      stackSize: 1,
      maxStackSize: null,
      itemLevel: null,
      quality: null,
      corrupted: false,
      properties: [],
      requirements: [],
      enchantMods: [],
      runeMods: [],
      implicitMods: [],
      fracturedMods: [],
      explicitMods: [],
      craftedMods: [],
      desecratedMods: [],
      flavourText: [],
      note: null,
    },
  };

  const physRanges: [number, number][] = [];
  const eleRanges: [number, number][] = [];
  const chaosRanges: [number, number][] = [];
  let aps: number | null = null;
  let critChance: number | null = null;
  let reloadTime: number | null = null;
  const defense: DefenseStats = {
    armour: null,
    evasion: null,
    energyShield: null,
    runicWard: null,
    blockChance: null,
    spirit: null,
  };
  const waystone: WaystoneStats = {
    tier: null,
    revives: null,
    itemRarity: null,
    packSize: null,
    waystoneDropChance: null,
    magicMonsters: null,
    rareMonsters: null,
    remainingUses: null,
  };

  let seenExplicit = false;

  for (const section of sections.slice(1)) {
    if (section.length === 0) continue;

    if (section.length === 1) {
      const line = section[0];
      const low = line.toLowerCase();
      if (low === "corrupted") {
        item.corrupted = true;
        continue;
      }
      if (low === "twice corrupted") {
        item.corrupted = true;
        item.twiceCorrupted = true;
        continue;
      }
      const unid = parseUnidentifiedLine(line);
      if (unid !== null) {
        item.unidentified = true;
        if (unid.tier !== null) item.unidentifiedTier = unid.tier;
        item.properties.push(line);
        continue;
      }
      if (low === "mirrored") {
        item.mirrored = true;
        item.properties.push("Mirrored");
        continue;
      }
      if (low === "fractured item" || low === "sanctified") {
        item.properties.push(line);
        continue;
      }
      if (line.startsWith("Note:")) {
        item.note = line.slice("Note:".length).trim();
        continue;
      }
      if (line.startsWith("Item Level:")) {
        const n = parseIntLeading(line.slice("Item Level:".length));
        if (n !== null) item.itemLevel = n;
        continue;
      }
      if (line.startsWith("Area Level:")) {
        const n = parseIntLeading(line.slice("Area Level:".length));
        if (n !== null) item.areaLevel = n;
        item.properties.push(line);
        continue;
      }
      if (line.startsWith("Sockets:")) {
        const count = countSockets(line.slice("Sockets:".length));
        if (count > 0) {
          if (item.rarity === "Gem") item.gemSockets ??= count;
          else item.sockets = count;
        }
        item.properties.push(line);
        continue;
      }
    }

    if (section[0].startsWith("Requirements:")) {
      item.requirements.push(...section.slice(1));
      continue;
    }
    if (section.length === 1 && section[0].startsWith("Requires:")) {
      const rest = section[0].slice("Requires:".length);
      item.requirements.push(
        ...rest
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
      );
      continue;
    }

    if (section.every((l) => l.startsWith("Grants Skill:"))) {
      for (const line of section) {
        item.grantedSkills.push(line);
        item.properties.push(line);
        const vals = extractNumbers(line);
        item.mods.push({
          key: `m${item.mods.length}`,
          text: line,
          rawText: line,
          group: "skill",
          isBonded: false,
          affixKind: null,
          tier: null,
          modName: null,
          tags: [],
          values: vals,
          primaryValue: vals[0] ?? null,
          rollRanges: [],
          statId: null,
          explicitStatId: null,
          statText: null,
          negated: false,
        });
      }
      continue;
    }

    if (isInstructionalSection(section)) continue;

    if (isPropertySection(section)) {
      for (const line of section) {
        if (line.startsWith("Stack Size:")) {
          const cleaned = line.slice("Stack Size:".length).replace(/,/g, "").trim();
          const [curStr, maxStr] = cleaned.split("/");
          const cur = Number.parseInt(curStr ?? "1", 10);
          const max = maxStr ? Number.parseInt(maxStr, 10) : null;
          item.stackSize = Number.isFinite(cur) && cur > 0 ? cur : 1;
          item.maxStackSize = max && Number.isFinite(max) ? max : null;
        } else if (line.startsWith("Quality:") || line.startsWith("Quality (")) {
          const q = parseQualityLine(line);
          if (q) {
            item.quality = q.value;
            if (q.type) item.qualityType = q.type;
          }
        } else if (line.startsWith("Item Level:")) {
          const n = parseIntLeading(line.slice("Item Level:".length));
          if (n !== null) item.itemLevel = n;
        } else if (line.startsWith("Area Level:")) {
          const n = parseIntLeading(line.slice("Area Level:".length));
          if (n !== null) item.areaLevel = n;
        } else if (line.startsWith("Sockets:")) {
          const c = countSockets(line.slice("Sockets:".length));
          if (c > 0) {
            if (item.rarity === "Gem") item.gemSockets ??= c;
            else item.sockets = c;
          }
        } else if (line.startsWith("Level:")) {
          const n = parseIntLeading(line.slice("Level:".length));
          if (n !== null) item.gemLevel = Math.max(0, n);
        } else if (line.startsWith("Gem Sockets:") || line.startsWith("Support Gem Sockets:")) {
          const n = parseIntLeading(line.split(":")[1] ?? "");
          if (item.rarity === "Gem" && n !== null) item.gemSockets = Math.max(0, n);
        } else if (line.startsWith("Physical Damage:")) {
          physRanges.push(...extractDamageRanges(line.slice("Physical Damage:".length)));
        } else if (
          line.startsWith("Elemental Damage:") ||
          line.startsWith("Fire Damage:") ||
          line.startsWith("Cold Damage:") ||
          line.startsWith("Lightning Damage:")
        ) {
          eleRanges.push(...extractDamageRanges(line.split(":")[1] ?? ""));
        } else if (line.startsWith("Chaos Damage:")) {
          chaosRanges.push(...extractDamageRanges(line.slice("Chaos Damage:".length)));
        } else if (line.startsWith("Attacks per Second:")) {
          aps = extractNumbers(line.slice("Attacks per Second:".length))[0] ?? aps;
        } else if (line.startsWith("Critical Hit Chance:")) {
          critChance = extractNumbers(line.slice("Critical Hit Chance:".length))[0] ?? critChance;
        } else if (line.startsWith("Reload Time:")) {
          reloadTime = extractNumbers(line.slice("Reload Time:".length))[0] ?? reloadTime;
        } else if (line.startsWith("Armour:")) {
          defense.armour = extractNumbers(line.slice("Armour:".length))[0] ?? defense.armour;
        } else if (line.startsWith("Evasion Rating:")) {
          defense.evasion =
            extractNumbers(line.slice("Evasion Rating:".length))[0] ?? defense.evasion;
        } else if (line.startsWith("Energy Shield:")) {
          defense.energyShield =
            extractNumbers(line.slice("Energy Shield:".length))[0] ?? defense.energyShield;
        } else if (line.startsWith("Runic Ward:")) {
          defense.runicWard =
            extractNumbers(line.slice("Runic Ward:".length))[0] ?? defense.runicWard;
        } else if (/^block chance:/i.test(line)) {
          defense.blockChance =
            extractNumbers(line.slice("Block chance:".length))[0] ?? defense.blockChance;
        } else if (line.startsWith("Spirit:")) {
          defense.spirit = extractNumbers(line.slice("Spirit:".length))[0] ?? defense.spirit;
        } else if (line.startsWith("Waystone Tier:")) {
          const n = parseIntLeading(line.slice("Waystone Tier:".length));
          if (n !== null) waystone.tier = Math.max(0, n);
        } else if (line.startsWith("Revives Available:") || line.startsWith("Waystone Revives:")) {
          const n = parseIntLeading(line.split(":")[1] ?? "");
          if (n !== null) waystone.revives = Math.max(0, n);
        } else if (line.startsWith("Item Rarity:")) {
          waystone.itemRarity =
            extractNumbers(line.slice("Item Rarity:".length))[0] ?? waystone.itemRarity;
        } else if (line.startsWith("Monster Pack Size:")) {
          waystone.packSize =
            extractNumbers(line.slice("Monster Pack Size:".length))[0] ?? waystone.packSize;
        } else if (line.startsWith("Waystone Drop Chance:")) {
          waystone.waystoneDropChance =
            extractNumbers(line.slice("Waystone Drop Chance:".length))[0] ??
            waystone.waystoneDropChance;
        } else if (line.startsWith("Magic Monsters:")) {
          waystone.magicMonsters =
            extractNumbers(line.slice("Magic Monsters:".length))[0] ?? waystone.magicMonsters;
        } else if (line.startsWith("Rare Monsters:")) {
          waystone.rareMonsters =
            extractNumbers(line.slice("Rare Monsters:".length))[0] ?? waystone.rareMonsters;
        } else if (line.startsWith("Remaining Uses:")) {
          const n = parseIntLeading(line.slice("Remaining Uses:".length));
          if (n !== null) waystone.remainingUses = Math.max(0, n);
        } else if (line.startsWith("Limited to:") || line.startsWith("Limit:")) {
          const n = parseIntLeading(line.split(":")[1] ?? "");
          if (n !== null) item.limitedTo = Math.max(0, n);
        } else if (parseUnidentifiedLine(line) !== null) {
          const unid = parseUnidentifiedLine(line)!;
          item.unidentified = true;
          if (unid.tier !== null) item.unidentifiedTier = unid.tier;
        } else if (line.startsWith("Radius:")) {
          item.radius = line
            .slice("Radius:".length)
            .replace(/\(augmented\)/gi, "")
            .trim();
        }
        item.properties.push(line);
      }
      continue;
    }

    const isStackableExchange =
      item.rarity === "Currency" ||
      item.itemClass.toLowerCase().includes("currency") ||
      item.category === "Verisium & Alloys" ||
      item.category === "Forgemarks";
    if (isStackableExchange) {
      const hasExplicitModTag = section.some((l) => {
        const tag = stripKnownModTag(l).tagGroup;
        return (
          tag === "implicit" ||
          tag === "enchant" ||
          tag === "rune" ||
          tag === "fractured" ||
          tag === "desecrated" ||
          tag === "crafted"
        );
      });
      if (!hasExplicitModTag) {
        item.flavourText.push(...section);
        continue;
      }
    }

    if (looksLikeFlavour(item.rarity, seenExplicit, section)) {
      item.flavourText.push(...section);
      continue;
    }

    let pendingHdr: {
      affixKind: string | null;
      tier: number | null;
      modName: string | null;
      tags: string[];
      group: string | null;
    } | null = null;
    let hadExplicit = false;

    for (const line of section) {
      const adv = parseAdvancedHeader(line);
      if (adv) {
        pendingHdr = adv;
        continue;
      }
      const low = line.toLowerCase();
      if (low === "corrupted") {
        item.corrupted = true;
        continue;
      }
      if (low === "twice corrupted") {
        item.corrupted = true;
        item.twiceCorrupted = true;
        continue;
      }
      if (low === "mirrored") {
        item.mirrored = true;
        continue;
      }
      const unidModLine = parseUnidentifiedLine(line);
      if (unidModLine !== null) {
        item.unidentified = true;
        if (unidModLine.tier !== null) item.unidentifiedTier = unidModLine.tier;
        if (!item.properties.some((p) => p.toLowerCase() === low)) {
          item.properties.push(line);
        }
        continue;
      }
      if (line.startsWith("(") && line.endsWith(")") && line.length > 24) {
        continue;
      }

      const { clean, tagGroup } = stripKnownModTag(line);
      const group = tagGroup ?? pendingHdr?.group ?? "explicit";
      if (["explicit", "fractured", "desecrated", "crafted"].includes(group)) {
        hadExplicit = true;
      }
      const isBonded = group === "rune" && clean.toLowerCase().startsWith("bonded:");
      const { text: canonical, ranges } = stripInlineRollRanges(clean);
      const values = extractNumbers(canonical);
      const primaryValue =
        values.length >= 2 && canonical.toLowerCase().includes(" to ")
          ? Math.round(((values[0] + values[1]) / 2) * 100) / 100
          : (values[0] ?? null);

      item.mods.push({
        key: `m${item.mods.length}`,
        text: canonical,
        rawText: clean,
        group,
        isBonded,
        affixKind: pendingHdr?.affixKind ?? null,
        tier: pendingHdr?.tier ?? null,
        modName: pendingHdr?.modName ?? null,
        tags: pendingHdr?.tags ?? [],
        values,
        primaryValue,
        rollRanges: ranges,
        statId: null,
        explicitStatId: null,
        statText: null,
        negated: false,
      });
    }

    if (hadExplicit) seenExplicit = true;
  }

  if (item.unidentified) {
    if (singleHeaderLine) {
      const rawHdr = (headerNames[0] ?? "").trim();
      if (!rawHdr.toLowerCase().includes("waystone")) {
        const { base: cleanBase, tier: hdrTier } = stripTrailingItemTier(rawHdr);
        if (hdrTier !== null && item.unidentifiedTier === null) {
          item.unidentifiedTier = hdrTier;
        }
        item.baseType =
          item.rarity === "Normal"
            ? cleanBase.replace(/^(?:exceptional|superior)\s+/i, "").trim()
            : cleanBase;
        const resolvedUnid = resolver?.resolveBase(item.baseType) ?? null;
        if (resolvedUnid) {
          if (!item.itemClass && resolvedUnid.itemClass) item.itemClass = resolvedUnid.itemClass;
          tradeCategory = resolvedUnid.tradeCategory;
          item.tradeCategory = tradeCategory;
          if (item.rarity !== "Unique") item.category = resolvedUnid.uiCategory;
        } else if (!tradeCategory) {
          tradeCategory = inferTradeCategory(item.itemClass, item.rarity, item.name, item.baseType);
          item.tradeCategory = tradeCategory;
        }
      }
      if (item.rarity === "Unique") {
        item.name = "";
      }
    } else if (!item.baseType.toLowerCase().includes("waystone")) {
      const { base: cleanBase, tier: hdrTier } = stripTrailingItemTier(item.baseType);
      if (hdrTier !== null) {
        if (item.unidentifiedTier === null) item.unidentifiedTier = hdrTier;
        item.baseType = cleanBase;
      }
    }
  }

  if (physRanges.length > 0 || eleRanges.length > 0 || chaosRanges.length > 0 || aps !== null) {
    const effAps = aps ?? 1.0;
    const avg = (arr: [number, number][]) =>
      arr.reduce((sum, [a, b]) => sum + (a + b) * 0.5, 0);
    const pdps = round2(avg(physRanges) * effAps);
    const edps = round2(avg(eleRanges) * effAps);
    const cdps = round2(avg(chaosRanges) * effAps);
    const totalDps = round2(pdps + edps + cdps);
    const curQ = Math.max(0, item.quality ?? 0);
    const tcLow = (item.tradeCategory ?? "").toLowerCase();
    const clsLow = item.itemClass.toLowerCase();
    const isCasterWep =
      tcLow === "weapon.wand" ||
      tcLow === "weapon.staff" ||
      tcLow === "weapon.sceptre" ||
      clsLow.includes("wand") ||
      clsLow.includes("sceptre") ||
      (clsLow.includes("staves") && !clsLow.includes("quarter"));
    const weaponQ20Eligible =
      !item.corrupted &&
      !item.twiceCorrupted &&
      !item.mirrored &&
      !item.unidentified &&
      curQ < 20 &&
      pdps > 0 &&
      !isCasterWep;
    const physicalDpsQ20 = weaponQ20Eligible
      ? round2(pdps * (1.2 / (1 + curQ / 100)))
      : null;
    const totalDpsQ20 =
      physicalDpsQ20 !== null ? round2(physicalDpsQ20 + edps + cdps) : null;
    const ws: WeaponCombatStats = {
      physicalDps: pdps,
      elementalDps: edps,
      chaosDps: cdps,
      totalDps,
      attacksPerSecond: round2(effAps),
      critChance: critChance !== null ? round2(critChance) : null,
      reloadTime: reloadTime !== null ? round2(reloadTime) : null,
      ...(weaponQ20Eligible
        ? { physicalDpsQ20, totalDpsQ20, q20Applied: true }
        : { q20Applied: false }),
    };
    item.weaponStats = ws;
  }

  if (
    defense.armour !== null ||
    defense.evasion !== null ||
    defense.energyShield !== null ||
    defense.runicWard !== null ||
    defense.blockChance !== null ||
    defense.spirit !== null
  ) {
    const curQ = Math.max(0, item.quality ?? 0);
    const tcLow = (item.tradeCategory ?? "").toLowerCase();
    const clsLow = item.itemClass.toLowerCase();
    const isArmourSlot =
      tcLow !== "armour.quiver" &&
      ([
        "armour.chest",
        "armour.helmet",
        "armour.gloves",
        "armour.boots",
        "armour.shield",
        "armour.buckler",
        "armour.focus",
      ].includes(tcLow) ||
        (!clsLow.includes("quiver") &&
          (clsLow.includes("body armour") ||
            clsLow.includes("helmet") ||
            clsLow.includes("glove") ||
            clsLow.includes("boot") ||
            clsLow.includes("shield") ||
            clsLow.includes("buckler") ||
            clsLow.includes("focus") ||
            clsLow.includes("foci"))));
    const armourQ20Eligible =
      !item.corrupted &&
      !item.twiceCorrupted &&
      !item.mirrored &&
      !item.unidentified &&
      curQ < 20 &&
      isArmourSlot;
    if (armourQ20Eligible) {
      const scale = 1.2 / (1 + curQ / 100);
      const proj = (v: number | null) => (v !== null && v > 0 ? Math.round(v * scale) : null);
      const armourQ20 = proj(defense.armour);
      const evasionQ20 = proj(defense.evasion);
      const energyShieldQ20 = proj(defense.energyShield);
      const runicWardQ20 = proj(defense.runicWard);
      const applied =
        armourQ20 !== null ||
        evasionQ20 !== null ||
        energyShieldQ20 !== null ||
        runicWardQ20 !== null;
      if (applied) {
        defense.armourQ20 = armourQ20;
        defense.evasionQ20 = evasionQ20;
        defense.energyShieldQ20 = energyShieldQ20;
        defense.runicWardQ20 = runicWardQ20;
        defense.q20Applied = true;
      }
    }
    item.defenseStats = defense;
  }

  if (
    waystone.tier !== null ||
    waystone.revives !== null ||
    waystone.itemRarity !== null ||
    waystone.packSize !== null ||
    waystone.waystoneDropChance !== null ||
    waystone.remainingUses !== null
  ) {
    if (!tradeCategory && waystone.tier !== null) {
      tradeCategory = "map.waystone";
      item.tradeCategory = tradeCategory;
      if (!item.itemClass) item.itemClass = "Waystones";
      item.category = "Waystones";
    }
    item.waystoneStats = waystone;
  }

  item.richMeta = buildRichMeta(item);
  return item;
}

/**
 * Pure TypeScript `RichItemMetadata` parser used by Slice 2B Purchase Capture & tooltips,
 * delegating to the full Slice 3 PoE 2 parser.
 */
export function parsePoe2ClipboardText(raw: string): RichItemMetadata | null {
  return parseFullPoe2ClipboardText(raw)?.richMeta ?? null;
}

function buildRichMeta(item: ParsedPoe2Item): RichItemMetadata {
  const enchantMods: string[] = [];
  const runeMods: string[] = [];
  const implicitMods: string[] = [];
  const fracturedMods: string[] = [];
  const explicitMods: string[] = [];
  const craftedMods: string[] = [];
  const desecratedMods: string[] = [];

  for (const m of item.mods) {
    switch (m.group) {
      case "enchant":
        enchantMods.push(m.text);
        break;
      case "rune":
        runeMods.push(m.text);
        break;
      case "implicit":
        implicitMods.push(m.text);
        break;
      case "fractured":
        fracturedMods.push(m.text);
        break;
      case "crafted":
        craftedMods.push(m.text);
        break;
      case "desecrated":
        desecratedMods.push(m.text);
        break;
      case "skill":
        break;
      default:
        explicitMods.push(m.text);
        break;
    }
  }

  const props = [...item.properties];
  if (item.twiceCorrupted && !props.some((p) => p.toLowerCase() === "twice corrupted")) {
    props.push("Twice Corrupted");
  }

  return {
    itemClass: item.itemClass,
    rarity: item.rarity,
    name: item.name,
    baseType: item.baseType,
    category: item.category,
    stackSize: item.stackSize,
    maxStackSize: item.maxStackSize,
    itemLevel: item.itemLevel,
    quality: item.quality,
    corrupted: item.corrupted,
    properties: props,
    requirements: [...item.requirements],
    enchantMods,
    runeMods,
    implicitMods,
    fracturedMods,
    explicitMods,
    craftedMods,
    desecratedMods,
    flavourText: [...item.flavourText],
    note: item.note,
  };
}

function splitSections(trimmed: string): string[][] {
  const sections: string[][] = [];
  let cur: string[] = [];
  for (const rawLine of trimmed.split("\n")) {
    const line = rawLine.trim();
    if (!line) continue;
    if (/^-{4,}$/.test(line)) {
      if (cur.length > 0) {
        sections.push(cur);
        cur = [];
      }
      continue;
    }
    cur.push(line);
  }
  if (cur.length > 0) sections.push(cur);
  return sections;
}

function extractMagicBase(fullName: string, resolver?: TsItemBaseResolver | null): string {
  const hit = resolver?.extractMagicBase(fullName);
  if (hit?.baseType) return hit.baseType;
  let candidate = fullName.trim();
  const ofIdx = candidate.indexOf(" of ");
  if (ofIdx > 0) candidate = candidate.slice(0, ofIdx).trim();
  const words = candidate.split(/\s+/);
  if (words.length >= 3) return words.slice(1).join(" ");
  if (words.length === 2 && words[0].includes("'")) return words[1];
  return candidate;
}

function isInstructionalSection(section: string[]): boolean {
  return section.some((l) =>
    /^(right click|shift click|place into|can be used in|can only be equipped|travel to |randomises the numeric|augments a |upgrades a |removes a random|corrupts an item|creates a mirrored)/i.test(
      l,
    ),
  );
}

function isPropertySection(section: string[]): boolean {
  return section.every((l) =>
    /^(Stack Size:|Quality:|Quality \(|Sockets:|Item Level:|Area Level:|Level:|Gem Sockets:|Support Gem Sockets:|Armour:|Evasion Rating:|Energy Shield:|Runic Ward:|Physical Damage:|Elemental Damage:|Fire Damage:|Cold Damage:|Lightning Damage:|Chaos Damage:|Critical Hit Chance:|Attacks per Second:|Reload Time:|Weapon Range:|Block chance:|Spirit:|Charm Slots:|Waystone Tier:|Waystone Drop Chance:|Revives Available:|Waystone Revives:|Item Rarity:|Monster Pack Size:|Magic Monsters:|Rare Monsters:|Remaining Uses:|Maps in Range:|Limited to:|Limit:|Radius:|Lasts |Consumes |Currently has |Recovers |Cost:|Mana Cost:|Reservation:|Cast Time:|Cooldown Time:|Attack Speed:|Attack Damage:|Experience:|Tier:|Unidentified Tier:)/i.test(
      l,
    ),
  );
}

function parseUnidentifiedLine(line: string): { tier: number | null } | null {
  const trimmed = line.trim();
  const low = trimmed.toLowerCase();
  if (low === "unidentified") return { tier: null };
  if (low.startsWith("unidentified tier:")) {
    const n = parseIntLeading(trimmed.slice("unidentified tier:".length));
    return { tier: n !== null && n > 0 ? n : null };
  }
  const tierMatch = trimmed.match(/^unidentified\s*(?:\(\s*tier\s*:?\s*(\d+)\s*\)|tier\s*:?\s*(\d+))$/i);
  if (tierMatch) {
    const n = Number.parseInt(tierMatch[1] ?? tierMatch[2] ?? "", 10);
    return { tier: Number.isFinite(n) && n > 0 ? n : null };
  }
  return null;
}

function stripTrailingItemTier(input: string): { base: string; tier: number | null } {
  const trimmed = input.trim();
  const m = trimmed.match(/^(.*?)\s*\(\s*tier\s*:?\s*(\d+)\s*\)$/i);
  if (m && m[1].trim()) {
    const n = Number.parseInt(m[2], 10);
    if (Number.isFinite(n) && n > 0) {
      return { base: m[1].trim(), tier: n };
    }
  }
  return { base: trimmed, tier: null };
}

function looksLikeFlavour(rarity: string, seenExplicit: boolean, section: string[]): boolean {
  if (rarity !== "Unique" || !seenExplicit) return false;
  if (section.some((l) => /^\{.*\}$/.test(l) || stripKnownModTag(l).tagGroup !== null)) return false;
  if (
    section.some((l) =>
      /(^[+-]|%|Radius|Passive|Damage|Resistance|Skills|Flask|Charges|Enemies|Allies|Possessed by|Grants Skill)/.test(
        l,
      ),
    )
  ) {
    return false;
  }
  return true;
}

function parseAdvancedHeader(line: string) {
  if (!(line.startsWith("{") && line.endsWith("}"))) return null;
  const inner = line.slice(1, -1).trim();
  if (!inner) return null;
  const dashSplit = inner.includes("—") ? inner.split("—") : inner.split(" - ");
  const left = dashSplit[0]?.trim() ?? "";
  const tagsPart = dashSplit[1]?.trim() ?? "";
  const low = left.toLowerCase();
  const affixKind = low.includes("prefix")
    ? "Prefix"
    : low.includes("suffix")
      ? "Suffix"
      : null;
  const group = low.includes("implicit")
    ? "implicit"
    : low.includes("enchant")
      ? "enchant"
      : low.includes("rune") || low.includes("augment")
        ? "rune"
        : low.includes("fractured")
          ? "fractured"
          : low.includes("desecrated")
            ? "desecrated"
            : low.includes("crafted")
              ? "crafted"
              : low.includes("modifier")
                ? "explicit"
                : null;
  const nameMatch = left.match(/"([^"]+)"/);
  const tierMatch = left.match(/tier:\s*(\d+)/i);
  const tags = tagsPart
    ? tagsPart
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean)
    : [];
  return {
    affixKind,
    tier: tierMatch ? Number.parseInt(tierMatch[1], 10) : null,
    modName: nameMatch ? nameMatch[1] : null,
    tags,
    group,
  };
}

function stripKnownModTag(line: string): { clean: string; tagGroup: string | null } {
  let current = line.trim();
  let tagGroup: string | null = null;
  for (;;) {
    const grpMatch = current.match(
      /\((implicit|crafted|fractured|desecrated|enchant|rune|augment)\)$/i,
    );
    if (grpMatch) {
      const normalized = grpMatch[1].toLowerCase() === "augment" ? "rune" : grpMatch[1].toLowerCase();
      if (!tagGroup || tagGroup === "explicit") tagGroup = normalized;
      current = current.slice(0, current.length - grpMatch[0].length).trim();
      continue;
    }
    const auxMatch = current.match(
      /\((forgemark|bloodmark|bloodforged|sanctified|mutated|augmented)\)$/i,
    );
    if (auxMatch) {
      if (!tagGroup) tagGroup = "explicit";
      current = current.slice(0, current.length - auxMatch[0].length).trim();
      continue;
    }
    break;
  }
  return { clean: current, tagGroup };
}

function stripInlineRollRanges(input: string): { text: string; ranges: ModRollRange[] } {
  const ranges: ModRollRange[] = [];
  const norm = input.replace(/−/g, "-");
  const text = norm.replace(/\((-?\d+(?:\.\d+)?)\s*-\s*(-?\d+(?:\.\d+)?)\)/g, (_, a, b) => {
    const min = Number.parseFloat(a);
    const max = Number.parseFloat(b);
    if (Number.isFinite(min) && Number.isFinite(max)) {
      ranges.push({ min, max });
    }
    return "";
  });
  return { text, ranges };
}

export function extractNumbers(text: string): number[] {
  const out: number[] = [];
  const norm = text.replace(/−/g, "-");
  const re = /(?:^|[^A-Za-z0-9])([+-]?\d+(?:\.\d+)?)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(norm)) !== null) {
    const n = Number.parseFloat(m[1]);
    if (Number.isFinite(n)) out.push(n);
  }
  return out;
}

function parseQualityLine(line: string): { type: string | null; value: number } | null {
  const mCat = line.match(/^Quality \(([^)]+)\):\s*\+?(\d+)%/i);
  if (mCat) return { type: mCat[1].trim(), value: Number.parseInt(mCat[2], 10) };
  const mPlain = line.match(/^Quality:\s*\+?(\d+)%/i);
  if (mPlain) return { type: null, value: Number.parseInt(mPlain[1], 10) };
  return null;
}

function parseIntLeading(rest: string): number | null {
  const m = rest.match(/-?\d+/);
  return m ? Number.parseInt(m[0], 10) : null;
}

function countSockets(rest: string): number {
  return rest
    .trim()
    .split(/\s+/)
    .filter((t) => /^[A-Za-z]+$/.test(t)).length;
}

function extractDamageRanges(rest: string): [number, number][] {
  const out: [number, number][] = [];
  for (const seg of rest.split(",")) {
    const m = seg.match(/(\d+(?:\.\d+)?)\s*-\s*(\d+(?:\.\d+)?)/);
    if (m) {
      const a = Number.parseFloat(m[1]);
      const b = Number.parseFloat(m[2]);
      if (Number.isFinite(a) && Number.isFinite(b)) out.push([a, b]);
    }
  }
  return out;
}

function round2(n: number): number {
  return Math.round(n * 100) / 100;
}

function normalizeRarity(raw: string): string {
  switch (raw.trim().toLowerCase()) {
    case "currency":
    case "stackable currency":
      return "Currency";
    case "unique":
      return "Unique";
    case "rare":
      return "Rare";
    case "magic":
      return "Magic";
    case "gem":
    case "skill gem":
    case "support gem":
      return "Gem";
    default:
      return "Normal";
  }
}

function inferTradeCategory(cls: string, rarity: string, name: string, base: string): string | null {
  const c = cls.toLowerCase();
  const b = base.toLowerCase();
  const full = `${c} ${b} ${name.toLowerCase()}`;
  if (c.includes("spear") || b.includes("spear")) return "weapon.spear";
  if (c.includes("sceptre") || b.includes("sceptre")) return "weapon.sceptre";
  if (c.includes("crossbow") || b.includes("crossbow")) return "weapon.crossbow";
  if (c.includes("bow") || b.endsWith(" bow")) return "weapon.bow";
  if (c.includes("quarterstaff") || b.includes("quarterstaff")) return "weapon.warstaff";
  if (c.includes("staff") || b.endsWith(" staff")) return "weapon.staff";
  if (c.includes("wand") || b.endsWith(" wand")) return "weapon.wand";
  if (c.includes("two hand sword") || c.includes("two-handed sword")) return "weapon.twosword";
  if (c.includes("sword")) return "weapon.onesword";
  if (c.includes("dagger")) return "weapon.dagger";
  if (c.includes("talisman")) return "weapon.talisman";
  if (c === "traps" || (c.includes("trap") && !c.includes("gem"))) return "weapon.trap";
  if (c.includes("ring") || b.endsWith(" ring")) return "accessory.ring";
  if (c.includes("amulet") || b.endsWith(" amulet")) return "accessory.amulet";
  if (c.includes("belt") || b.endsWith(" belt")) return "accessory.belt";
  if (c.includes("charm") || b.endsWith(" charm")) return "flask.charm";
  if (b.includes("life flask")) return "flask.life";
  if (b.includes("mana flask")) return "flask.mana";
  if (c.includes("flask") || b.includes("flask")) return "flask";
  if (
    c.includes("jewel") ||
    ["diamond", "ruby", "emerald", "sapphire", "time-lost emerald", "time-lost ruby", "time-lost sapphire", "time-lost diamond"].includes(
      b,
    )
  ) {
    return "jewel";
  }
  if (c.includes("waystone") || b.includes("waystone")) return "map.waystone";
  if (c.includes("tablet") || b.includes("tablet")) return "map.tablet";
  if (c.includes("helmet") || b.includes("tiara") || b.includes("helm") || b.includes("hood")) {
    return "armour.helmet";
  }
  if (c.includes("body armour") || b.includes("regalia") || b.includes("vest") || b.includes("robe")) {
    return "armour.chest";
  }
  if (c.includes("boot") || b.includes("shoes") || b.includes("boots") || b.includes("greaves")) {
    return "armour.boots";
  }
  if (c.includes("glove") || b.includes("gloves") || b.includes("gauntlets")) {
    return "armour.gloves";
  }
  if (c.includes("quiver") || b.includes("quiver")) return "armour.quiver";
  if (c.includes("shield") || b.includes("shield")) return "armour.shield";
  if (c.includes("gem") || rarity === "Gem") return "gem";
  if (full.includes("omen of")) return "currency.omen";
  if (c.includes("currency") || rarity === "Currency") return "currency";
  return null;
}

function itemClassFromTradeCategory(tc: string): string {
  const map: Record<string, string> = {
    "weapon.spear": "Spears",
    "weapon.sceptre": "Sceptres",
    "weapon.bow": "Bows",
    "weapon.crossbow": "Crossbows",
    "weapon.warstaff": "Quarterstaves",
    "weapon.staff": "Staves",
    "weapon.wand": "Wands",
    "weapon.onesword": "One Hand Swords",
    "weapon.twosword": "Two Hand Swords",
    "weapon.dagger": "Daggers",
    "weapon.talisman": "Talismans",
    "weapon.trap": "Traps",
    "armour.helmet": "Helmets",
    "armour.chest": "Body Armours",
    "armour.boots": "Boots",
    "armour.gloves": "Gloves",
    "armour.shield": "Shields",
    "armour.quiver": "Quivers",
    "accessory.ring": "Rings",
    "accessory.amulet": "Amulets",
    "accessory.belt": "Belts",
    "flask.charm": "Charms",
    "flask.life": "Life Flasks",
    "flask.mana": "Mana Flasks",
    jewel: "Jewels",
    "map.waystone": "Waystones",
    "map.tablet": "Tablets",
    gem: "Gems",
    currency: "Stackable Currency",
  };
  return map[tc] ?? "";
}

function inferCategory(cls: string, rarity: string, name: string, base: string): string {
  const c = cls.toLowerCase();
  const n = `${name} ${base}`.toLowerCase();
  if (rarity === "Unique") return "Uniques";
  if (c.includes("ring") || c.includes("amulet") || c.includes("belt")) return "Accessories";
  if (c.includes("jewel")) return "Jewels";
  if (c.includes("flask") || c.includes("charm")) return "Flasks";
  if (
    c.includes("bow") ||
    c.includes("staff") ||
    c.includes("wand") ||
    c.includes("sword") ||
    c.includes("axe") ||
    c.includes("mace") ||
    c.includes("crossbow") ||
    c.includes("quarterstaff") ||
    c.includes("sceptre") ||
    c.includes("spear") ||
    c.includes("focus") ||
    c.includes("quiver")
  ) {
    return "Weapons";
  }
  if (
    c.includes("armour") ||
    c.includes("helmet") ||
    c.includes("glove") ||
    c.includes("boot") ||
    c.includes("shield")
  ) {
    return "Armour";
  }
  if (c.includes("waystone") || n.includes("waystone") || n.includes("tablet")) {
    return "Waystones";
  }
  if (c.includes("gem") || rarity === "Gem" || n.includes("uncut ")) return "Gems";
  if (n.includes("essence")) return "Essences";
  if (n.includes("soul core")) return "Soul Cores";
  if (n.includes("rune")) return "Runes";
  if (n.includes("omen of")) return "Ritual";
  if (n.includes("distilled ") || n.includes("simulacrum")) return "Delirium";
  if (n.includes("breach") || n.includes("catalyst")) return "Breach";
  if (n.includes("splinter") || n.includes("fragment") || n.includes("reliquary key")) {
    return "Fragments";
  }
  if (
    n.includes("verisium") ||
    n.includes("alloy") ||
    n.includes("starlit ore") ||
    n.includes("crest of the ")
  ) {
    return "Verisium & Alloys";
  }
  if (
    n.includes("bloodvial") ||
    n.includes("bloodstone") ||
    n.includes("forgemark") ||
    n.includes("crimson iron") ||
    n.includes("sanguine iron") ||
    n.includes("sovereign iron") ||
    n.includes("crimson copper") ||
    n.includes("crimson silver") ||
    n.includes("crimson leather") ||
    n.includes("scarlet hide") ||
    n.includes("incurable hide") ||
    n.includes("undying hide") ||
    n.includes("vermilion gold") ||
    n.includes("auric gold") ||
    n.includes("eternal gold")
  ) {
    return "Forgemarks";
  }
  if (
    n.includes("logbook") ||
    n.includes("artifact") ||
    n.includes("coinage") ||
    n.includes("blazing flux") ||
    n.includes("chilling flux") ||
    n.includes("crackling flux") ||
    n.includes("void flux") ||
    n.includes("perfect flux") ||
    n.includes("thaumaturgic flux")
  ) {
    return "Expedition";
  }
  if (c.includes("currency") || rarity === "Currency") return "Currency";
  return "Other";
}

export function parseRichItemJson(rawJson: string): RichItemMetadata | null {
  if (!rawJson || rawJson === "{}") return null;
  try {
    const parsed = JSON.parse(rawJson) as Partial<RichItemMetadata>;
    if (!parsed || typeof parsed !== "object") return null;
    return {
      itemClass: parsed.itemClass ?? "",
      rarity: parsed.rarity ?? "Normal",
      name: parsed.name ?? "",
      baseType: parsed.baseType ?? "",
      category: parsed.category ?? "Other",
      stackSize: parsed.stackSize ?? 1,
      maxStackSize: parsed.maxStackSize ?? null,
      itemLevel: parsed.itemLevel ?? null,
      quality: parsed.quality ?? null,
      corrupted: Boolean(parsed.corrupted),
      properties: Array.isArray(parsed.properties) ? parsed.properties : [],
      requirements: Array.isArray(parsed.requirements) ? parsed.requirements : [],
      enchantMods: Array.isArray(parsed.enchantMods) ? parsed.enchantMods : [],
      runeMods: Array.isArray(parsed.runeMods) ? parsed.runeMods : [],
      implicitMods: Array.isArray(parsed.implicitMods) ? parsed.implicitMods : [],
      fracturedMods: Array.isArray(parsed.fracturedMods) ? parsed.fracturedMods : [],
      explicitMods: Array.isArray(parsed.explicitMods) ? parsed.explicitMods : [],
      craftedMods: Array.isArray(parsed.craftedMods) ? parsed.craftedMods : [],
      desecratedMods: Array.isArray(parsed.desecratedMods) ? parsed.desecratedMods : [],
      flavourText: Array.isArray(parsed.flavourText) ? parsed.flavourText : [],
      note: parsed.note ?? null,
    };
  } catch {
    return null;
  }
}

export function extractRawTextFromHistoryJson(rawJson: string): string | null {
  if (!rawJson || rawJson === "{}") return null;
  try {
    const parsed = JSON.parse(rawJson) as { rawText?: string };
    return typeof parsed?.rawText === "string" && parsed.rawText.trim().length > 0
      ? parsed.rawText
      : null;
  } catch {
    return null;
  }
}
