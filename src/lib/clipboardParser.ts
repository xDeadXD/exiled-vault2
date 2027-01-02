import {
  canonicalRarityForLocale,
  detectClipboardLocale,
  getLocaleProfile,
  labelMatchesAny,
  normalizeNumericToken,
  splitLocalizedKv,
  trimUnicodeSpaces,
  type ClientLocale,
  type ClientLocaleProfile,
} from "@/lib/clipboardLocales";
import type {
  DefenseStats,
  ModRollRange,
  ParsedItemMod,
  ParsedPoe2Item,
  RichItemMetadata,
  TooltipState,
  WaystoneStats,
  WeaponCombatStats,
} from "@/types/app";

type ClipboardPack = ClientLocaleProfile["clipboard"];

function recordInstruction(item: ParsedPoe2Item, line: string) {
  const lines = /^(right click|shift click|place into|place this item |can be used in|can only be equipped|travel to |take this item to the well of souls)/i.test(line)
    ? (item.instructions ??= []) : (item.descriptions ??= []);
  if (!lines.includes(line)) lines.push(line);
}

function recordProperty(item: ParsedPoe2Item, line: string, pack: ClipboardPack) {
  const kv = splitLocalizedKv(line);
  if (!kv) return;
  const fields: [string, readonly string[]][] = [
    ["physical_damage", pack.physicalDamageLabels],
    ["elemental_damage", pack.elementalDamageLabels],
    ["fire_damage", pack.fireDamageLabels],
    ["cold_damage", pack.coldDamageLabels],
    ["lightning_damage", pack.lightningDamageLabels],
    ["chaos_damage", pack.chaosDamageLabels],
    ["reload_time", pack.reloadTimeLabels],
    ["radius", pack.radiusLabels],
    ["limited_to", pack.limitedToLabels],
    ["area_level", pack.areaLevelLabels],
    ["stack_size", pack.stackSizeLabels],
    ["crit_chance", pack.critChanceLabels],
    ["attacks_per_second", pack.attacksPerSecondLabels],
    ["armour", pack.armourLabels],
    ["evasion", pack.evasionLabels],
    ["energy_shield", pack.energyShieldLabels],
    ["ward", pack.wardLabels],
    ["block", pack.blockLabels],
    ["spirit", pack.spiritLabels],
    ["sockets", pack.socketsLabels],
    ["level", pack.levelLabels],
    ["item_level", pack.itemLevelLabels],
    ["quality", pack.qualityLabels],
    ["waystone_tier", pack.waystoneTierLabels],
    ["waystone_monster_level", pack.waystoneMonsterLevelLabels],
    ["waystone_revives", pack.waystoneRevivesLabels],
    ["waystone_item_rarity", pack.waystoneItemRarityLabels],
    ["waystone_pack_size", pack.waystonePackSizeLabels],
    ["waystone_monster_rarity", pack.waystoneMonsterRarityLabels],
    ["waystone_monster_effectiveness", pack.waystoneMonsterEffectivenessLabels],
    ["waystone_drop_chance", pack.waystoneDropChanceLabels],
    ["waystone_magic_monsters", pack.waystoneMagicMonstersLabels],
    ["waystone_rare_monsters", pack.waystoneRareMonstersLabels],
    ["waystone_magic_pack_size", pack.waystoneMagicPackSizeLabels],
    ["waystone_delirious", pack.waystoneDeliriousLabels],
    ["remaining_uses", pack.remainingUsesLabels],
  ];
  const kind = parseQualityLineLocale(line, pack) ? "quality" :
    /^(?:support )?gem sockets$/i.test(kv[0]) ? "sockets" :
    fields.find(([, labels]) => labelMatchesAny(kv[0], labels))?.[0] ?? "other";
  (item.displayProperties ??= []).push({
    kind, text: line,
    augmented: pack.augmentedTokens.some((t) => t && kv[1].toLowerCase().includes(t.toLowerCase())),
  });
}

function specialStatus(t: string, pack: ClipboardPack) {
  return [pack.cultivatedLabels, pack.mutatedLabels, pack.vaalUniqueLabels]
    .some((labels) => labelMatchesAny(t, labels ?? []));
}

const MAX_REMINDER_LINES = 32;
const MAX_REMINDER_BYTES = 8192;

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

/** Keep in sync with ParsedPoe2Item::is_vaal_overroll. Sanctification alone also allows >100%. */
export function isVaalOverroll(item: ParsedPoe2Item, mod: ParsedItemMod): boolean {
  return (mod.rollPercentile ?? 0) > 100 && Number.isFinite(mod.primaryValue) &&
    mod.valueCapability !== "presenceOnly" && mod.valueCapability !== "optionOnly" &&
    mod.group !== "rune" && mod.group !== "skill" &&
    !!(item.corrupted || item.twiceCorrupted || item.vaalUnique || item.cultivated ||
      item.mutated || mod.cultivated || mod.mutated);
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

export function isNormalBase(item: ParsedPoe2Item): boolean {
  return item.rarity === "Normal" && item.tradeCategory !== "map.waystone" && item.tradeCategory !== "map.tablet";
}

export function priceCheckRarity(item: ParsedPoe2Item): string | null {
  return item.tradeCategory !== "map.waystone" && ["Normal", "Magic", "Rare", "Unique"].includes(item.rarity)
    ? item.rarity.toLowerCase() : null;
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

export function waystoneStatsHasAny(w: WaystoneStats): boolean {
  return (
    w.tier !== null ||
    w.revives !== null ||
    w.itemRarity !== null ||
    w.packSize !== null ||
    (w.monsterRarity !== null && w.monsterRarity !== undefined) ||
    (w.monsterEffectiveness !== null && w.monsterEffectiveness !== undefined) ||
    w.waystoneDropChance !== null ||
    (w.monsterLevel !== null && w.monsterLevel !== undefined) ||
    w.magicMonsters !== null ||
    w.rareMonsters !== null ||
    (w.monsterMagicPackSize !== null && w.monsterMagicPackSize !== undefined) ||
    (w.delirious !== null && w.delirious !== undefined) ||
    w.remainingUses !== null ||
    Boolean(w.ambiguousFields && w.ambiguousFields.length > 0)
  );
}

/**
 * Full TypeScript mirror of `src-tauri/src/clipboard/parser.rs` for Vite browser QA,
 * regression testing, and client-side preview (locale-aware, bounded balanced reminder scanner,
 * per-line property parsing, 12-field Waystone stats, and positive Unique flavour finalization).
 */
export function parseFullPoe2ClipboardText(
  raw: string,
  resolver?: TsItemBaseResolver | null,
  explicitLocale?: ClientLocale,
): ParsedPoe2Item | null {
  const det = explicitLocale ? null : detectClipboardLocale(raw, "auto");
  if (det && (det.kind === "ambiguousOrMixed" || det.kind === "overrideMismatch")) {
    return null;
  }
  const locale: ClientLocale =
    explicitLocale ?? (det && det.kind === "resolved" ? det.locale : "en");
  const pack = getLocaleProfile(locale).clipboard;
  const decComma = pack.decimalComma;

  const normalized = raw
    .replace(/^\uFEFF/, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .trim();
  if (!normalized) return null;

  const rawSections = splitSectionsPreservingBlanks(normalized);
  if (rawSections.length === 0) return null;

  const header = rawSections[0].map((l) => trimUnicodeSpaces(l)).filter(Boolean);
  let itemClass = "";
  let rarity = "";
  let seenItemClass = false;
  let seenRarity = false;
  const headerNames: string[] = [];

  for (const line of header) {
    const kv = splitLocalizedKv(line);
    if (kv) {
      const [k, v] = kv;
      if (labelMatchesAny(k, pack.itemClassLabels) || k.toLowerCase() === "item class") {
        if (seenItemClass && itemClass.toLowerCase() !== v.toLowerCase()) {
          return null;
        }
        seenItemClass = true;
        itemClass = v;
        continue;
      }
      if (labelMatchesAny(k, pack.rarityLabels) || k.toLowerCase() === "rarity") {
        const parsedRarity =
          canonicalRarityForLocale(locale, v) ??
          (locale === "en" ? tryNormalizeRarity(v) : null);
        if (!parsedRarity) return null;
        if (seenRarity && rarity.toLowerCase() !== parsedRarity.toLowerCase()) {
          return null;
        }
        seenRarity = true;
        rarity = parsedRarity;
        continue;
      }
    }
    headerNames.push(line);
  }

  if (!rarity && !itemClass) return null;
  if (!rarity) {
    const low = itemClass.toLowerCase();
    rarity =
      low.includes("currency") ||
      low.includes("währung") ||
      low.includes("monétaire") ||
      low.includes("валюта") ||
      low.includes("화폐") ||
      low.includes("カレンシー") ||
      low.includes("通貨") ||
      low.includes("通货")
        ? "Currency"
        : low.includes("gem") ||
            low.includes("gemme") ||
            low.includes("камни") ||
            low.includes("젬") ||
            low.includes("ジェム") ||
            low.includes("寶石") ||
            low.includes("宝石")
          ? "Gem"
          : "Normal";
  }

  const singleHeaderLine = headerNames.length === 1;
  const name = headerNames[0]?.trim() || "Unknown Item";
  let baseType = headerNames[1]?.trim() || name;
  if (singleHeaderLine && rarity === "Magic") {
    baseType = extractMagicBaseLocale(name, resolver, locale);
  } else if (singleHeaderLine && rarity === "Normal") {
    baseType = extractNormalBaseLocale(name, resolver, pack);
  }

  const resolved =
    resolver?.resolveBase(baseType) ??
    (rarity === "Magic" ? (resolver?.extractMagicBase(name) ?? null) : null);
  if (resolved) {
    if (rarity === "Magic" && resolved.baseType) baseType = resolved.baseType;
    if (!itemClass && resolved.itemClass) itemClass = resolved.itemClass;
  }

  let tradeCategory: string | null = pickMoreSpecificTradeCategory(
    inferTradeCategory(itemClass, rarity, name, baseType),
    resolved?.tradeCategory ?? null,
    itemClass.trim().length > 0,
  );
  if (!itemClass && tradeCategory) {
    itemClass = itemClassFromTradeCategory(tradeCategory);
  }

  const uiCategory =
    rarity === "Unique"
      ? "Uniques"
      : (resolved?.uiCategory ?? inferCategory(itemClass, rarity, name, baseType));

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
    requiresLevel: null,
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
    _pendingParenthesizedCandidates: [],
    _tentativeFlavourMods: [],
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
    monsterRarity: null,
    monsterEffectiveness: null,
    waystoneDropChance: null,
    monsterLevel: null,
    magicMonsters: null,
    rareMonsters: null,
    monsterMagicPackSize: null,
    delirious: null,
    remainingUses: null,
    ambiguousFields: [],
  };
  let explicitWaystoneLabelSeen = false;
  let seenAnyMechanicalSection = false;
  let headerSeqCounter = 0;

  const isStackableExchange =
    item.rarity === "Currency" ||
    item.itemClass.toLowerCase().includes("currency") ||
    item.category === "Verisium & Alloys" ||
    item.category === "Forgemarks";

  const recordWaystoneNum = (
    field: keyof WaystoneStats,
    fieldKey: string,
    val: number,
  ) => {
    if (!Number.isFinite(val)) return;
    const amb = waystone.ambiguousFields!;
    if (amb.includes(fieldKey)) {
      (waystone as unknown as Record<string, unknown>)[field] = null;
      return;
    }
    const prev = waystone[field] as number | null | undefined;
    if (prev === null || prev === undefined) {
      (waystone as unknown as Record<string, unknown>)[field] = val;
    } else if (Math.abs(prev - val) > 1e-6) {
      (waystone as unknown as Record<string, unknown>)[field] = null;
      amb.push(fieldKey);
    }
  };

  for (let secIdx = 1; secIdx < rawSections.length; secIdx++) {
    const rawSection = rawSections[secIdx];
    const { cleanedLines, singleLineCandidates } = stripBalancedRemindersFromSection(
      rawSection,
      secIdx,
      pack,
      item.rarity,
    );

    if (cleanedLines.length === 0) {
      for (const sc of singleLineCandidates) {
        item._pendingParenthesizedCandidates!.push({
          sectionIndex: secIdx,
          insertBeforeModCount: item.mods.length,
          group: "explicit",
          headerSeq: headerSeqCounter,
          rawLine: sc,
        });
      }
      continue;
    }

    const section = cleanedLines.map((l) => l.text);

    // 1. Requirements section
    if (isRequirementsHeaderLine(section[0], pack) && section.length > 1) {
      for (const req of section.slice(1)) {
        if (item.requiresLevel === null || item.requiresLevel === undefined) {
          const lvl = extractRequiresLevelToken(req, pack);
          if (lvl !== null) item.requiresLevel = lvl;
        }
        item.requirements.push(req);
      }
      continue;
    }
    if (section.length === 1) {
      const reqInline = stripRequiresInlinePrefix(section[0], pack);
      if (reqInline !== null) {
        for (const part of reqInline.split(/[,、]/)) {
          const clean = part.trim();
          if (!clean) continue;
          if (item.requiresLevel === null || item.requiresLevel === undefined) {
            const lvl = extractRequiresLevelToken(clean, pack);
            if (lvl !== null) item.requiresLevel = lvl;
          }
          item.requirements.push(clean);
        }
        continue;
      }
    }

    // 2. Pure status/footer section
    if (section.every((l) => isStatusOrFooterLine(l, pack))) {
      for (const line of section) consumeStatusOrFooterLine(line, pack, item);
      continue;
    }

    // 3. Grants Skill section (untagged only — tagged e.g. `(fractured)` flows to mod matcher)
    if (section.every((l) => isUntaggedGrantsSkillLine(l, pack))) {
      seenAnyMechanicalSection = true;
      for (const line of section) {
        pushGrantedSkillLine(line, secIdx, headerSeqCounter, decComma, item);
      }
      continue;
    }

    // 4. Instructional section
    if (isInstructionalSection(section)) {
      section.forEach((line) => recordInstruction(item, line));
      continue;
    }

    // 5. Property region (per-line recognition so one unknown label NEVER demotes the section!)
    const isGem = item.rarity === "Gem";
    const knownPropCount = section.filter(
      (l) =>
        isPropertyLineLocale(l, isGem, pack) ||
        isStatusOrFooterLine(l, pack) ||
        isUntaggedGrantsSkillLine(l, pack),
    ).length;
    const hasModSyntax = section.some((l) => {
      if (parseAdvancedHeaderLocale(l, pack) !== null) return true;
      const tg = stripKnownModTagLocale(l, pack).tagGroup;
      return (
        tg === "implicit" ||
        tg === "enchant" ||
        tg === "rune" ||
        tg === "fractured" ||
        tg === "desecrated" ||
        tg === "crafted"
      );
    });
    const isPropBlock =
      !hasModSyntax &&
      (knownPropCount === section.length ||
        (!seenAnyMechanicalSection &&
          (knownPropCount > 0 || section.every((l) => isUnknownPropertyShapedLine(l)))));

    if (isPropBlock) {
      for (const line of section) {
        if (isStatusOrFooterLine(line, pack)) {
          consumeStatusOrFooterLine(line, pack, item);
          continue;
        }
        if (isUntaggedGrantsSkillLine(line, pack)) {
          seenAnyMechanicalSection = true;
          pushGrantedSkillLine(line, secIdx, headerSeqCounter, decComma, item);
          continue;
        }
        if (isInstructionalLine(line)) { recordInstruction(item, line); continue; }

        const q = parseQualityLineLocale(line, pack);
        if (q || isPropertyLineLocale(line, isGem, pack)) recordProperty(item, line, pack);
        if (q) {
          item.quality = q.value;
          if (q.type) item.qualityType = q.type;
          item.properties.push(line);
          continue;
        }

        if (isPropertyLineLocale(line, isGem, pack)) {
          const kv = splitLocalizedKv(line);
          if (kv) {
            const [k, vRaw] = kv;
            const v = stripAugmentedTokens(vRaw, pack);
            const kLow = k.toLowerCase();
            if (labelMatchesAny(k, pack.stackSizeLabels) || kLow === "stack size") {
              const cleaned = normalizeNumericToken(v, false).replace(/,/g, "").trim();
              const [curStr, maxStr] = cleaned.split("/");
              const cur = Number.parseInt(curStr ?? "1", 10);
              const max = maxStr ? Number.parseInt(maxStr, 10) : null;
              item.stackSize = Number.isFinite(cur) && cur > 0 ? cur : 1;
              item.maxStackSize = max !== null && Number.isFinite(max) ? max : null;
            } else if (labelMatchesAny(k, pack.itemLevelLabels) || kLow === "item level") {
              const n = parseIntLeading(v);
              if (n !== null) item.itemLevel = n;
            } else if (
              labelMatchesAny(k, pack.waystoneMonsterLevelLabels) ||
              kLow === "monster level" ||
              kLow === "waystone area level"
            ) {
              const n = parseIntLeading(v);
              if (n !== null && n >= 0) {
                recordWaystoneNum("monsterLevel", "monsterLevel", n);
                item.areaLevel = waystone.monsterLevel ?? null;
              }
            } else if (labelMatchesAny(k, pack.areaLevelLabels) || kLow === "area level") {
              const n = parseIntLeading(v);
              if (n !== null) item.areaLevel = n;
            } else if (labelMatchesAny(k, pack.socketsLabels) || kLow === "sockets") {
              const c = countSockets(v);
              if (c > 0 || v.trim() === "0") {
                if (isGem) item.gemSockets ??= c;
                else item.sockets = c;
              }
            } else if (labelMatchesAny(k, pack.levelLabels) || kLow === "level") {
              const n = parseIntLeading(v);
              if (n !== null) item.gemLevel = Math.max(0, n);
            } else if (
              isGem &&
              (kLow === "gem sockets" || kLow === "support gem sockets")
            ) {
              const n = parseIntLeading(v);
              if (n !== null) item.gemSockets = Math.max(0, n);
            } else if (
              labelMatchesAny(k, pack.physicalDamageLabels) ||
              kLow === "physical damage"
            ) {
              physRanges.push(...extractDamageRanges(v, decComma));
            } else if (
              labelMatchesAny(k, pack.elementalDamageLabels) ||
              labelMatchesAny(k, pack.fireDamageLabels) ||
              labelMatchesAny(k, pack.coldDamageLabels) ||
              labelMatchesAny(k, pack.lightningDamageLabels) ||
              kLow === "elemental damage" ||
              kLow === "fire damage" ||
              kLow === "cold damage" ||
              kLow === "lightning damage"
            ) {
              eleRanges.push(...extractDamageRanges(v, decComma));
            } else if (labelMatchesAny(k, pack.chaosDamageLabels) || kLow === "chaos damage") {
              chaosRanges.push(...extractDamageRanges(v, decComma));
            } else if (
              labelMatchesAny(k, pack.attacksPerSecondLabels) ||
              kLow === "attacks per second"
            ) {
              aps = extractNumbers(v, decComma)[0] ?? aps;
            } else if (
              labelMatchesAny(k, pack.critChanceLabels) ||
              kLow === "critical hit chance"
            ) {
              critChance = extractNumbers(v, decComma)[0] ?? critChance;
            } else if (labelMatchesAny(k, pack.reloadTimeLabels) || kLow === "reload time") {
              reloadTime = extractNumbers(v, decComma)[0] ?? reloadTime;
            } else if (labelMatchesAny(k, pack.armourLabels) || kLow === "armour") {
              defense.armour = extractNumbers(v, decComma)[0] ?? defense.armour;
            } else if (labelMatchesAny(k, pack.evasionLabels) || kLow === "evasion rating") {
              defense.evasion = extractNumbers(v, decComma)[0] ?? defense.evasion;
            } else if (labelMatchesAny(k, pack.energyShieldLabels) || kLow === "energy shield") {
              defense.energyShield = extractNumbers(v, decComma)[0] ?? defense.energyShield;
            } else if (labelMatchesAny(k, pack.wardLabels) || kLow === "runic ward") {
              defense.runicWard = extractNumbers(v, decComma)[0] ?? defense.runicWard;
            } else if (labelMatchesAny(k, pack.blockLabels) || kLow === "block chance") {
              defense.blockChance = extractNumbers(v, decComma)[0] ?? defense.blockChance;
            } else if (labelMatchesAny(k, pack.spiritLabels) || kLow === "spirit") {
              defense.spirit = extractNumbers(v, decComma)[0] ?? defense.spirit;
            } else if (
              labelMatchesAny(k, pack.waystoneTierLabels) ||
              kLow === "waystone tier"
            ) {
              explicitWaystoneLabelSeen = true;
              const n = parseIntLeading(v);
              if (n !== null && n >= 0) recordWaystoneNum("tier", "tier", n);
            } else if (
              labelMatchesAny(k, pack.waystoneRevivesLabels) ||
              kLow === "revives available" ||
              kLow === "waystone revives"
            ) {
              const n = parseIntLeading(v);
              if (n !== null && n >= 0) recordWaystoneNum("revives", "revives", n);
            } else if (
              labelMatchesAny(k, pack.waystoneItemRarityLabels) ||
              kLow === "item rarity"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) recordWaystoneNum("itemRarity", "itemRarity", n);
            } else if (
              labelMatchesAny(k, pack.waystoneMagicPackSizeLabels) ||
              kLow === "monster magic pack size"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) {
                recordWaystoneNum("monsterMagicPackSize", "monsterMagicPackSize", n);
              }
            } else if (
              labelMatchesAny(k, pack.waystonePackSizeLabels) ||
              kLow === "monster pack size" ||
              kLow === "pack size"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) recordWaystoneNum("packSize", "packSize", n);
            } else if (
              labelMatchesAny(k, pack.waystoneMonsterRarityLabels) ||
              kLow === "monster rarity"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) recordWaystoneNum("monsterRarity", "monsterRarity", n);
            } else if (
              labelMatchesAny(k, pack.waystoneMonsterEffectivenessLabels) ||
              kLow === "monster effectiveness"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) {
                recordWaystoneNum("monsterEffectiveness", "monsterEffectiveness", n);
              }
            } else if (
              labelMatchesAny(k, pack.waystoneDropChanceLabels) ||
              kLow === "waystone drop chance"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) {
                recordWaystoneNum("waystoneDropChance", "waystoneDropChance", n);
              }
            } else if (
              labelMatchesAny(k, pack.waystoneMagicMonstersLabels) ||
              kLow === "magic monsters"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) recordWaystoneNum("magicMonsters", "magicMonsters", n);
            } else if (
              labelMatchesAny(k, pack.waystoneRareMonstersLabels) ||
              kLow === "rare monsters"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) recordWaystoneNum("rareMonsters", "rareMonsters", n);
            } else if (
              labelMatchesAny(k, pack.waystoneDeliriousLabels) ||
              kLow === "delirious"
            ) {
              const n = extractNumbers(v, decComma)[0];
              if (n !== undefined) recordWaystoneNum("delirious", "delirious", n);
            } else if (
              labelMatchesAny(k, pack.remainingUsesLabels) ||
              kLow === "remaining uses"
            ) {
              const n = parseIntLeading(v);
              if (n !== null && n >= 0) recordWaystoneNum("remainingUses", "remainingUses", n);
            } else if (
              labelMatchesAny(k, pack.limitedToLabels) ||
              kLow === "limited to" ||
              kLow === "limit"
            ) {
              const n = parseIntLeading(v);
              if (n !== null) item.limitedTo = Math.max(0, n);
            } else if (labelMatchesAny(k, pack.radiusLabels) || kLow === "radius") {
              item.radius = v.trim();
            } else {
              const unid = parseUnidentifiedLineLocale(line, pack);
              if (unid) {
                item.unidentified = true;
                if (unid.tier !== null) item.unidentifiedTier = unid.tier;
              }
            }
          } else {
            const unid = parseUnidentifiedLineLocale(line, pack);
            if (unid) {
              item.unidentified = true;
              if (unid.tier !== null) item.unidentifiedTier = unid.tier;
            }
          }
          item.properties.push(line);
          continue;
        }

        if (isUnknownPropertyShapedLine(line) || (isGem && looksLikeGemTagLine(line))) {
          item.properties.push(line);
        } else {
          seenAnyMechanicalSection = true;
          item.mods.push(
            buildParsedModFromLine(
              line,
              "explicit",
              null,
              secIdx,
              headerSeqCounter,
              false,
              pack,
              decComma,
              waystone,
            ),
          );
        }
      }
      continue;
    }

    // 5B. Stackable exchange descriptive prose
    if (isStackableExchange) {
      const hasExplicitModTag = section.some((l) => {
        const { clean: pre } = stripUnscalableSuffixLocale(l, pack);
        const tag = stripKnownModTagLocale(pre, pack).tagGroup;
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

    // 6. Conservative Unique flavour/lore check (after ANY mechanical section)
    if (
      item.rarity === "Unique" &&
      seenAnyMechanicalSection &&
      !hasModSyntax &&
      sectionIsPositiveUniqueFlavour(section)
    ) {
      for (const line of section) {
        item.flavourText.push(line);
        item._tentativeFlavourMods!.push(
          buildParsedModFromLine(
            line,
            "explicit",
            null,
            secIdx,
            headerSeqCounter,
            false,
            pack,
            decComma,
            waystone,
          ),
        );
      }
      continue;
    }

    // 7. Modifier section
    const propagatedGroup = detectDedicatedSectionGroupLocale(section, pack);
    let pendingHdr: ReturnType<typeof parseAdvancedHeaderLocale> = null;
    let sectionHadAnyMod = false;

    for (const sc of singleLineCandidates) {
      item._pendingParenthesizedCandidates!.push({
        sectionIndex: secIdx,
        insertBeforeModCount: item.mods.length,
        group: propagatedGroup ?? "explicit",
        headerSeq: headerSeqCounter,
        rawLine: sc,
      });
    }

    for (const cl of cleanedLines) {
      const line = cl.text;
      const adv = parseAdvancedHeaderLocale(line, pack);
      if (adv) {
        headerSeqCounter += 1;
        pendingHdr = adv;
        continue;
      }
      if (isStatusOrFooterLine(line, pack)) {
        consumeStatusOrFooterLine(line, pack, item);
        continue;
      }
      if (isInstructionalLine(line)) { recordInstruction(item, line); continue; }
      if (isUntaggedGrantsSkillLine(line, pack)) {
        seenAnyMechanicalSection = true;
        pushGrantedSkillLine(line, secIdx, headerSeqCounter, decComma, item);
        continue;
      }
      if (isVeiledPlaceholderLine(line, pack)) {
        item.unrevealed = item.desecrated = true;
        (item.veiledLines ??= []).push(line);
        item.properties.push(line);
        continue;
      }

      item.mods.push(
        buildParsedModFromLine(
          line,
          propagatedGroup ?? "explicit",
          pendingHdr,
          secIdx,
          headerSeqCounter,
          cl.hadReminderBefore,
          pack,
          decComma,
          waystone,
        ),
      );
      sectionHadAnyMod = true;
    }

    if (sectionHadAnyMod) seenAnyMechanicalSection = true;
  }

  // Unidentified base normalization
  if (item.unidentified) {
    if (singleHeaderLine) {
      const rawHdr = (headerNames[0] ?? "").trim();
      if (!isWaystoneText(rawHdr, item.itemClass, tradeCategory)) {
        const { base: cleanBase, tier: hdrTier } = stripTrailingItemTier(rawHdr);
        if (hdrTier !== null && item.unidentifiedTier === null) {
          item.unidentifiedTier = hdrTier;
        }
        item.baseType =
          item.rarity === "Normal" ? extractNormalBaseLocale(cleanBase, resolver, pack) : cleanBase;
        const resolvedUnid = resolver?.resolveBase(item.baseType) ?? null;
        if (resolvedUnid) {
          if (!item.itemClass && resolvedUnid.itemClass) item.itemClass = resolvedUnid.itemClass;
          tradeCategory = pickMoreSpecificTradeCategory(
            inferTradeCategory(item.itemClass, item.rarity, item.name, item.baseType),
            resolvedUnid.tradeCategory,
            item.itemClass.trim().length > 0,
          );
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
    } else if (!isWaystoneText(item.baseType, item.itemClass, tradeCategory)) {
      const { base: cleanBase, tier: hdrTier } = stripTrailingItemTier(item.baseType);
      if (hdrTier !== null) {
        if (item.unidentifiedTier === null) item.unidentifiedTier = hdrTier;
        item.baseType = cleanBase;
      }
    }
  }

  // Weapon combat stats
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

  // Defense stats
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
      if (
        armourQ20 !== null ||
        evasionQ20 !== null ||
        energyShieldQ20 !== null ||
        runicWardQ20 !== null
      ) {
        defense.armourQ20 = armourQ20;
        defense.evasionQ20 = evasionQ20;
        defense.energyShieldQ20 = energyShieldQ20;
        defense.runicWardQ20 = runicWardQ20;
        defense.q20Applied = true;
      }
    }
    item.defenseStats = defense;
  }

  // Waystone tier inference strictly for confirmed Waystones (never tablets, never ilvl, never clamping > 80)
  const isTablet = isTabletText(item.baseType, item.itemClass, tradeCategory);
  const isWaystoneItem =
    !isTablet &&
    (explicitWaystoneLabelSeen || isWaystoneText(item.baseType, item.itemClass, tradeCategory));
  if (
    isWaystoneItem &&
    waystone.tier === null &&
    !(waystone.ambiguousFields ?? []).includes("tier")
  ) {
    const { tier: baseTier } = stripTrailingItemTier(item.baseType);
    if (baseTier !== null) {
      waystone.tier = baseTier;
    } else {
      const alvl =
        waystone.monsterLevel !== null && waystone.monsterLevel !== undefined
          ? waystone.monsterLevel
          : item.areaLevel !== null && item.areaLevel > 0
            ? item.areaLevel
            : null;
      if (alvl !== null && alvl >= 65 && alvl <= 80) {
        waystone.tier = alvl - 64;
      }
    }
  }

  if (waystone.monsterLevel !== null && waystone.monsterLevel !== undefined && item.areaLevel === null) {
    item.areaLevel = waystone.monsterLevel;
  }

  // Promote coarse `map` or unset category to `map.waystone` for confirmed localized Waystones
  // (e.g. German `Wegsteine` / `Wegstein (Stufe 15)`), NEVER promoting Tablets.
  if (isWaystoneItem && (!tradeCategory || tradeCategory === "map")) {
    tradeCategory = "map.waystone";
    item.tradeCategory = tradeCategory;
    if (!item.itemClass) item.itemClass = "Waystones";
    item.category = "Waystones";
  }

  if (waystoneStatsHasAny(waystone)) {
    if (waystone.ambiguousFields && waystone.ambiguousFields.length === 0) {
      delete waystone.ambiguousFields;
    }
    item.waystoneStats = waystone;
  }

  item.mods.forEach((m, idx) => {
    m.key = `m${idx}`;
    if (isGrantsSkillLine(m.text, pack) && !item.grantedSkills.includes(m.text)) item.grantedSkills.push(m.text);
  });
  const runes = item.mods.filter(m => m.group === "rune");
  const bonded = runes.filter(m => m.isBonded).length;
  item.bondedRuneCount = bonded;
  item.socketedRuneCount = Math.min(item.sockets ?? Infinity, Math.max(bonded, runes.length - bonded));
  item.openAugmentSockets = item.sockets == null ? null : Math.max(0, item.sockets - item.socketedRuneCount);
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

export function rebuildRichMeta(item: ParsedPoe2Item): void {
  item.richMeta = buildRichMeta(item);
}

/**
 * Mirrors Rust `ParsedPoe2Item::finalize_unique_flavour_after_matching`:
 * after `StatMatcher` has annotated all real mechanics, moves an unmatched, positively
 * prose-evidenced terminal Unique section into `flavourText` and rebuilds `richMeta`.
 */
export function finalizeUniqueFlavourAfterMatching(item: ParsedPoe2Item): void {
  if (item.rarity !== "Unique" || item.mods.length === 0) return;
  let lastSec = -1;
  for (const m of item.mods) {
    const s = m._sectionIndex ?? 0;
    if (s > lastSec) lastSec = s;
  }
  if (lastSec <= 0) return;
  const hasEarlierMechanics =
    item.grantedSkills.length > 0 ||
    item.mods.some((m) => (m._sectionIndex ?? 0) < lastSec);
  if (!hasEarlierMechanics) return;

  const tailMods = item.mods.filter((m) => (m._sectionIndex ?? 0) === lastSec);
  if (tailMods.length === 0) return;
  if (
    tailMods.some(
      (m) =>
        m.statId !== null ||
        m.group !== "explicit" ||
        m.affixKind !== null ||
        m.tier !== null ||
        m.modName !== null ||
        m.tags.length > 0 ||
        m.rollRanges.length > 0 ||
        Boolean(m.unscalable),
    )
  ) {
    return;
  }

  const lines = tailMods.map((m) => m.rawText);
  if (sectionIsPositiveUniqueFlavour(lines)) {
    for (const line of lines) {
      if (!item.flavourText.includes(line)) item.flavourText.push(line);
    }
    item.mods = item.mods
      .filter((m) => (m._sectionIndex ?? 0) !== lastSec)
      .map((m, idx) => ({ ...m, key: `m${idx}` }));
    rebuildRichMeta(item);
  }
}

/** Official Path of Exile 2 Vaal Uniques that carry the Vaal nameplate crest in-game. */
export const VAAL_UNIQUE_NAMES: readonly string[] = [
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

const VAAL_UNIQUE_NAME_SET = new Set(VAAL_UNIQUE_NAMES.map((n) => n.toLowerCase()));

export function isVaalUniqueName(name: string | null | undefined): boolean {
  const trimmed = name?.trim();
  return Boolean(trimmed && VAAL_UNIQUE_NAME_SET.has(trimmed.toLowerCase()));
}

function buildRichMeta(item: ParsedPoe2Item): RichItemMetadata {
  const prefix = /^(runeforged|runemastered) /i.exec(item.baseType.trim())?.[1].toLowerCase();
  const forgeKind = item.rarity !== "Currency" && item.rarity !== "Gem" &&
    (prefix === "runeforged" || prefix === "runemastered") ? prefix : null;
  const footer = item._tooltipFooter ??= {
    fractured: !!item.fractured, sanctified: !!item.sanctified, mutated: !!item.mutated,
    cultivated: !!item.cultivated, vaalUnique: !!item.vaalUnique,
  };
  const cultivated = !!footer.cultivated || item.mods.some(m => m.cultivated);
  const mutated = !!footer.mutated || item.mods.some(m => m.mutated);
  const tooltipState: TooltipState = {
    forgeKind, isVerisium: !!forgeKind, foil: !!item.foil,
    cultivated,
    vaalUnique: !!footer.vaalUnique || (item.rarity === "Unique" && (cultivated || mutated || isVaalUniqueName(item.name))),
    mutated,
    sanctified: !!footer.sanctified || item.mods.some(m => m.sanctified),
    fractured: !!footer.fractured || item.mods.some(m => m.group === "fractured"),
    crafted: item.mods.some(m => m.group === "crafted"),
    desecrated: !!item.unrevealed || item.mods.some(m => m.group === "desecrated"),
    unrevealed: !!item.unrevealed,
    veiledLines: item.veiledLines ?? [],
    descriptions: item.descriptions ?? [], instructions: item.instructions ?? [],
    displayProperties: item.displayProperties ?? [],
    displayMods: item.mods.filter(m => m.group !== "skill").map(m => ({
      text: m.text, group: m.cultivated ? "cultivated" : m.mutated ? "mutated" : m.group,
    })),
  };
  Object.assign(item, tooltipState);
  const enchantMods: string[] = [];
  const runeMods: string[] = [];
  const implicitMods: string[] = [];
  const fracturedMods: string[] = [];
  const explicitMods: string[] = [];
  const craftedMods: string[] = [];
  const desecratedMods: string[] = [];

  // Resolve the footer and any changes from stat matching before measuring the rolls.
  const allowOverroll = item.corrupted || item.twiceCorrupted || tooltipState.sanctified ||
    tooltipState.vaalUnique || tooltipState.cultivated || tooltipState.mutated;
  for (const m of item.mods) {
    m.rollPercentile = computeRollPercentileTs(m.values, m.rollRanges, allowOverroll);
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
    tooltipState,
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

function splitSectionsPreservingBlanks(trimmed: string): string[][] {
  const sections: string[][] = [];
  let cur: string[] = [];
  for (const rawLine of trimmed.split("\n")) {
    const line = trimUnicodeSpaces(rawLine);
    if (/^-{4,}$/.test(line)) {
      if (cur.some((l) => l.length > 0)) {
        sections.push(cur);
      }
      cur = [];
      continue;
    }
    cur.push(line);
  }
  if (cur.some((l) => l.length > 0)) sections.push(cur);
  return sections;
}

function lineStartsWithSignedNumber(line: string): boolean {
  return /^[+\-−–＋－][0-9０-９]/.test(line.trimStart());
}

function stripBalancedRemindersFromSection(
  rawLines: string[],
  sectionIndex: number,
  pack: ClipboardPack,
  rarity: string,
): {
  cleanedLines: { text: string; hadReminderBefore: boolean }[];
  singleLineCandidates: string[];
} {
  const isGem = rarity === "Gem";
  const cleanedLines: { text: string; hadReminderBefore: boolean }[] = [];
  const singleLineCandidates: string[] = [];
  let pendingBoundary = false;
  let i = 0;

  while (i < rawLines.length) {
    const line = rawLines[i];
    if (!line) {
      i += 1;
      continue;
    }
    if (sectionIndex >= 1 && (line.startsWith("(") || line.startsWith("（"))) {
      const scan = tryScanBalancedReminder(rawLines, i, pack, isGem);
      if (scan) {
        if (scan.isSingleLine && line.length <= 256) {
          singleLineCandidates.push(line);
        }
        pendingBoundary = true;
        i = scan.endIdx + 1;
        continue;
      }
    }
    cleanedLines.push({ text: line, hadReminderBefore: pendingBoundary });
    pendingBoundary = false;
    i += 1;
  }

  return { cleanedLines, singleLineCandidates };
}

function tryScanBalancedReminder(
  rawLines: string[],
  start: number,
  pack: ClipboardPack,
  isGem: boolean,
): { endIdx: number; isSingleLine: boolean } | null {
  const first = rawLines[start];
  if (!(first.startsWith("(") || first.startsWith("（"))) return null;
  if (stripKnownModTagLocale(first, pack).tagGroup !== null) return null;
  if (pack.augmentedTokens.some((t) => t.toLowerCase() === first.toLowerCase())) return null;

  let depth = 0;
  let totalBytes = 0;
  let nonEmpty = 0;

  for (let offset = 0; offset < MAX_REMINDER_LINES; offset++) {
    const idx = start + offset;
    if (idx >= rawLines.length) return null;
    const line = rawLines[idx];
    totalBytes += line.length * 2 + 1;
    if (totalBytes > MAX_REMINDER_BYTES) return null;
    if (!line) continue;
    nonEmpty += 1;

    if (offset > 0) {
      if (
        /^-{4,}$/.test(line) ||
        parseAdvancedHeaderLocale(line, pack) !== null ||
        isStatusOrFooterLine(line, pack) ||
        isRequirementsHeaderLine(line, pack) ||
        stripRequiresInlinePrefix(line, pack) !== null ||
        isGrantsSkillLine(line, pack) ||
        isPropertyLineLocale(line, isGem, pack) ||
        stripKnownModTagLocale(line, pack).tagGroup !== null ||
        lineStartsWithSignedNumber(line) ||
        stripInlineRollRanges(line, pack.decimalComma).ranges.length > 0
      ) {
        return null;
      }
    }

    let closedAtZero = false;
    let trailingNonWs = false;
    for (const ch of line) {
      if (closedAtZero) {
        if (!/\s/.test(ch)) {
          trailingNonWs = true;
          break;
        }
        continue;
      }
      if (ch === "(" || ch === "（") {
        depth += 1;
      } else if (ch === ")" || ch === "）") {
        depth -= 1;
        if (depth < 0) return null;
        if (depth === 0) closedAtZero = true;
      }
    }
    if (trailingNonWs) return null;
    if (closedAtZero && depth === 0) {
      return { endIdx: idx, isSingleLine: offset === 0 && nonEmpty === 1 };
    }
  }
  return null;
}

function isTabletText(baseOrHdr: string, itemClass: string, tradeCategory: string | null): boolean {
  if (tradeCategory === "map.tablet") return true;
  const combined = `${itemClass} ${baseOrHdr}`.toLowerCase();
  return (
    combined.includes("tablet") ||
    combined.includes("tafel") ||
    combined.includes("tablette") ||
    combined.includes("tablilla") ||
    combined.includes("tabuleta") ||
    combined.includes("скрижаль") ||
    combined.includes("石板") ||
    combined.includes("석판") ||
    combined.includes("タブレット") ||
    combined.includes("แท็บเล็ต")
  );
}

/**
 * Mirror of Rust `clipboard::parser::is_tablet_usage_mod`: identifies discrete Precursor
 * Tablet remaining-uses modifiers (e.g. `10 uses remaining`, `implicit.stat_1714888636`,
 * or localized tablet usage implicits) so Broad search tolerance never lowers them.
 */
export function isTabletUsageMod(
  item: Pick<ParsedPoe2Item, "baseType" | "itemClass" | "tradeCategory" | "waystoneStats">,
  mod: Pick<ParsedItemMod, "text" | "group" | "statId" | "primaryValue">,
): boolean {
  const low = mod.text.toLowerCase();
  if (
    low.includes("uses remaining") ||
    low.includes("use remaining") ||
    low.includes("remaining uses") ||
    low.includes("remaining use")
  ) {
    return true;
  }
  if (!isTabletText(item.baseType, item.itemClass, item.tradeCategory)) {
    return false;
  }
  if (mod.group === "implicit") {
    if (mod.statId?.endsWith(".stat_1714888636")) {
      return true;
    }
    const rem = item.waystoneStats?.remainingUses;
    if (
      rem !== null &&
      rem !== undefined &&
      mod.primaryValue !== null &&
      mod.primaryValue !== undefined &&
      Math.abs(mod.primaryValue - rem) < 1e-6
    ) {
      return true;
    }
    if (
      low.includes("nutzungen") ||
      low.includes("残り使用") ||
      low.includes("남은 사용") ||
      low.includes("utilisations restantes") ||
      low.includes("usos restantes") ||
      low.includes("осталось использований") ||
      low.includes("剩餘使用次數") ||
      low.includes("剩余使用次数") ||
      low.includes("kalan kullanım") ||
      low.includes("เหลือการใช้งาน")
    ) {
      return true;
    }
  }
  return false;
}

function isWaystoneText(baseOrHdr: string, itemClass: string, tradeCategory: string | null): boolean {
  if (isTabletText(baseOrHdr, itemClass, tradeCategory)) return false;
  if (tradeCategory === "map.waystone") return true;
  const combined = `${itemClass} ${baseOrHdr}`.toLowerCase();
  return (
    combined.includes("waystone") ||
    combined.includes("wegstein") ||
    combined.includes("pierre de téléportation") ||
    combined.includes("piedra guía") ||
    combined.includes("pedra de guia") ||
    combined.includes("путевой камень") ||
    combined.includes("путевые камни") ||
    combined.includes("ウェイストーン") ||
    combined.includes("ศิลาวิถี") ||
    combined.includes("경로석") ||
    combined.includes("換界石") ||
    combined.includes("引路石") ||
    combined.includes("yoltaş")
  );
}

function isRequirementsHeaderLine(line: string, pack: ClipboardPack): boolean {
  const kv = splitLocalizedKv(line);
  if (!kv || kv[1].length > 0) return false;
  return labelMatchesAny(kv[0], pack.requirementsHeaders) || kv[0].toLowerCase() === "requirements";
}

function stripRequiresInlinePrefix(line: string, pack: ClipboardPack): string | null {
  const kv = splitLocalizedKv(line);
  if (!kv || !kv[1]) return null;
  if (labelMatchesAny(kv[0], pack.requiresLabels) || kv[0].toLowerCase() === "requires") {
    return kv[1];
  }
  return null;
}

export function extractRequiresLevelToken(token: string, pack: ClipboardPack): number | null {
  const trimmed = trimUnicodeSpaces(token);
  const kv = splitLocalizedKv(trimmed);
  if (kv && (labelMatchesAny(kv[0], pack.levelLabels) || kv[0].toLowerCase() === "level")) {
    return parseIntLeading(kv[1]);
  }
  const low = trimmed.toLowerCase();
  for (const lbl of [...pack.levelLabels, "Level"]) {
    const pref = `${lbl.toLowerCase()} `;
    if (low.startsWith(pref)) {
      return parseIntLeading(trimmed.slice(lbl.length));
    }
  }
  return null;
}

function isGrantsSkillLine(line: string, pack: ClipboardPack): boolean {
  const kv = splitLocalizedKv(line);
  if (!kv || !kv[1]) return false;
  return labelMatchesAny(kv[0], pack.grantsSkillLabels) || kv[0].toLowerCase() === "grants skill";
}

function isUntaggedGrantsSkillLine(line: string, pack: ClipboardPack): boolean {
  if (!isGrantsSkillLine(line, pack)) return false;
  const { clean } = stripUnscalableSuffixLocale(line, pack);
  return stripKnownModTagLocale(clean, pack).tagGroup === null;
}

function pushGrantedSkillLine(
  line: string,
  sectionIndex: number,
  headerSeq: number,
  decimalComma: boolean,
  item: ParsedPoe2Item,
) {
  if (!item.grantedSkills.includes(line)) item.grantedSkills.push(line);
  if (!item.properties.includes(line)) item.properties.push(line);
  const vals = extractNumbers(line, decimalComma);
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
    matchedGroup: null,
    matchProvenance: "unresolved",
    explicitStatId: null,
    statText: null,
    negated: false,
    _sectionIndex: sectionIndex,
    _headerSeq: headerSeq,
    _hadReminderBefore: false,
  });
}

function isStatusOrFooterLine(line: string, pack: ClipboardPack): boolean {
  const t = trimUnicodeSpaces(line);
  if (!t) return false;
  const low = t.toLowerCase();
  if (
    specialStatus(t, pack) ||
    labelMatchesAny(t, pack.corruptedLabels) ||
    low === "corrupted" ||
    labelMatchesAny(t, pack.twiceCorruptedLabels) ||
    low === "twice corrupted" ||
    labelMatchesAny(t, pack.mirroredLabels) ||
    low === "mirrored" ||
    labelMatchesAny(t, pack.sanctifiedLabels) ||
    low === "sanctified" ||
    labelMatchesAny(t, pack.fracturedItemLabels) ||
    low === "fractured item" ||
    labelMatchesAny(t, pack.foilUniqueLabels) ||
    low === "foil unique" ||
    labelMatchesAny(t, pack.unmodifiableLabels) ||
    low === "unmodifiable" ||
    parseUnidentifiedLineLocale(t, pack) !== null
  ) {
    return true;
  }
  if (pack.cannotUsePrefix && low.startsWith(pack.cannotUsePrefix.toLowerCase())) return true;
  if (low.startsWith("you cannot use this item")) return true;
  const kv = splitLocalizedKv(t);
  if (kv && (labelMatchesAny(kv[0], pack.noteLabels) || kv[0].toLowerCase() === "note")) {
    return true;
  }
  return false;
}

function consumeStatusOrFooterLine(line: string, pack: ClipboardPack, item: ParsedPoe2Item) {
  const t = trimUnicodeSpaces(line);
  const low = t.toLowerCase();
  item.fractured ||= labelMatchesAny(t, pack.fracturedItemLabels) || low === "fractured item";
  item.sanctified ||= labelMatchesAny(t, pack.sanctifiedLabels) || low === "sanctified";
  item.foil ||= labelMatchesAny(t, pack.foilUniqueLabels) || low === "foil unique";
  if (specialStatus(t, pack)) {
    item.mutated ||= labelMatchesAny(t, pack.mutatedLabels ?? []);
    if (item.rarity === "Unique") {
      item.cultivated ||= labelMatchesAny(t, pack.cultivatedLabels ?? []);
      item.vaalUnique ||= labelMatchesAny(t, pack.vaalUniqueLabels ?? []);
    }
    return;
  }
  if (labelMatchesAny(t, pack.twiceCorruptedLabels) || low === "twice corrupted") {
    item.corrupted = true;
    item.twiceCorrupted = true;
    return;
  }
  if (labelMatchesAny(t, pack.corruptedLabels) || low === "corrupted") {
    item.corrupted = true;
    return;
  }
  const unid = parseUnidentifiedLineLocale(t, pack);
  if (unid !== null) {
    item.unidentified = true;
    if (unid.tier !== null) item.unidentifiedTier = unid.tier;
    if (!item.properties.some((p) => p.toLowerCase() === low)) item.properties.push(t);
    return;
  }
  if (labelMatchesAny(t, pack.mirroredLabels) || low === "mirrored") {
    item.mirrored = true;
    if (!item.properties.includes(t)) item.properties.push(t);
    return;
  }
  if (
    labelMatchesAny(t, pack.fracturedItemLabels) ||
    low === "fractured item" ||
    labelMatchesAny(t, pack.sanctifiedLabels) ||
    low === "sanctified" ||
    labelMatchesAny(t, pack.foilUniqueLabels) ||
    low === "foil unique" ||
    labelMatchesAny(t, pack.unmodifiableLabels) ||
    low === "unmodifiable"
  ) {
    if (!item.properties.includes(t)) item.properties.push(t);
    return;
  }
  const kv = splitLocalizedKv(t);
  if (kv && (labelMatchesAny(kv[0], pack.noteLabels) || kv[0].toLowerCase() === "note")) {
    item.note = kv[1];
  }
}

function isVeiledPlaceholderLine(line: string, pack: ClipboardPack): boolean {
  const t = trimUnicodeSpaces(line);
  const low = t.toLowerCase();
  return (
    labelMatchesAny(t, pack.veiledPrefixLabels) ||
    labelMatchesAny(t, pack.veiledSuffixLabels) ||
    low === "desecrated prefix" ||
    low === "desecrated suffix"
  );
}

function isUnknownPropertyShapedLine(line: string): boolean {
  const kv = splitLocalizedKv(line);
  if (!kv || !kv[1] || kv[0].length > 48) return false;
  const kLow = kv[0].toLowerCase();
  const vLow = kv[1].toLowerCase();
  if (
    kLow === "bonded" ||
    kLow.includes("ring slot") ||
    kLow.includes("weapon set") ||
    kLow.includes("socketed") ||
    kLow.includes("equipped") ||
    kLow.startsWith("triggers ") ||
    kLow.startsWith("when ") ||
    kLow.startsWith("while ") ||
    kLow.startsWith("if ") ||
    kLow.includes("skills ") ||
    kLow.includes("attacks ") ||
    kLow.includes("spells ") ||
    kLow.includes("hits ") ||
    vLow.includes("projectiles ") ||
    vLow.includes("cannot ") ||
    vLow.includes("for 20 seconds")
  ) {
    return false;
  }
  if (/\((implicit|enchant|rune|fractured|desecrated|crafted)\)$/i.test(line.trim())) {
    return false;
  }
  return true;
}

function buildParsedModFromLine(
  line: string,
  defaultGroup: string,
  pendingHdr: ReturnType<typeof parseAdvancedHeaderLocale>,
  sectionIndex: number,
  headerSeq: number,
  hadReminderBefore: boolean,
  pack: ClipboardPack,
  decimalComma: boolean,
  waystone: WaystoneStats,
): ParsedItemMod {
  const pre = stripUnscalableSuffixLocale(line, pack);
  const tagged = stripKnownModTagLocale(pre.clean, pack);
  const post = stripUnscalableSuffixLocale(tagged.clean, pack);
  const unscalable = pre.unscalable || post.unscalable;
  const rawWithoutTag = post.clean;
  const hdrGroup = pendingHdr?.group ?? null;
  const group =
    hdrGroup === "fractured" || tagged.tagGroup === "fractured"
      ? "fractured"
      : (tagged.tagGroup === "explicit" && hdrGroup ? null : tagged.tagGroup) ??
        hdrGroup ??
        defaultGroup;

  if (waystone.remainingUses === null) {
    const lowLine = rawWithoutTag.toLowerCase();
    if (lowLine.endsWith("uses remaining") || lowLine.endsWith("use remaining")) {
      const uses = parseIntLeading(rawWithoutTag);
      if (uses !== null && uses > 0) waystone.remainingUses = uses;
    }
  }

  const isBonded = group === "rune" && rawWithoutTag.toLowerCase().startsWith("bonded:");
  const { text: canonical, ranges } = stripInlineRollRanges(rawWithoutTag, decimalComma);
  const values = extractNumbers(canonical, decimalComma);
  const primaryValue =
    values.length >= 2 && canonical.toLowerCase().includes(" to ")
      ? Math.round(((values[0] + values[1]) / 2) * 100) / 100
      : (values[0] ?? null);
  return {
    key: "",
    text: canonical,
    rawText: rawWithoutTag,
    cultivated: tagged.decoration.has("cultivated") || !!pendingHdr?.cultivated,
    mutated: tagged.decoration.has("mutated") || !!pendingHdr?.mutated,
    sanctified: tagged.decoration.has("sanctified") || !!pendingHdr?.sanctified,
    group,
    isBonded,
    unscalable,
    affixKind: pendingHdr?.affixKind ?? null,
    tier: pendingHdr?.tier ?? null,
    modLevel: pendingHdr?.modLevel ?? null,
    modName: pendingHdr?.modName ?? null,
    tags: pendingHdr?.tags ?? [],
    values,
    primaryValue,
    rollRanges: ranges,
    rollPercentile: null,
    statId: null,
    matchedGroup: null,
    matchProvenance: "unresolved",
    explicitStatId: null,
    statText: null,
    negated: false,
    _sectionIndex: sectionIndex,
    _headerSeq: headerSeq,
    _hadReminderBefore: hadReminderBefore,
  };
}

export function computeRollPercentileTs(values: number[], ranges: ModRollRange[], allowOverroll = false): number | null {
  if (values.length === 0 || ranges.length === 0) return null;
  const count = Math.min(values.length, ranges.length);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const lo = Math.min(ranges[i].min, ranges[i].max);
    const hi = Math.max(ranges[i].min, ranges[i].max);
    const v = lo >= 0 && hi >= 0 ? Math.abs(values[i]) : values[i];
    const pct = Math.abs(hi - lo) < 1e-6 ? 100 : Math.max(0, ((v - lo) / (hi - lo)) * 100);
    sum += allowOverroll ? pct : Math.min(100, pct);
  }
  return Math.round((sum / count) * 10) / 10;
}

function extractNormalBaseLocale(
  fullName: string,
  resolver: TsItemBaseResolver | null | undefined,
  pack: ClipboardPack,
): string {
  const trimmed = fullName.trim();
  if (resolver?.resolveBase(trimmed)) return resolver.resolveBase(trimmed)!.baseType;
  let cur = trimmed;
  for (;;) {
    const low = cur.toLowerCase();
    let changed = false;
    for (const pref of [...pack.exceptionalPrefixes, ...pack.superiorPrefixes]) {
      if (pref && low.startsWith(pref.toLowerCase())) {
        cur = cur.slice(pref.length).trim();
        changed = true;
        break;
      }
    }
    if (changed) continue;
    for (const suf of [...pack.exceptionalSuffixes, ...pack.superiorSuffixes]) {
      if (suf && low.endsWith(suf.toLowerCase())) {
        cur = cur.slice(0, cur.length - suf.length).trim();
        changed = true;
        break;
      }
    }
    if (!changed) break;
  }
  return resolver?.resolveBase(cur)?.baseType ?? cur;
}

function extractMagicBaseLocale(
  fullName: string,
  resolver: TsItemBaseResolver | null | undefined,
  locale: ClientLocale,
): string {
  const hit = resolver?.extractMagicBase(fullName);
  if (hit?.baseType) return hit.baseType;
  if (locale !== "en") return fullName.trim();
  let candidate = fullName.trim();
  const ofIdx = candidate.indexOf(" of ");
  if (ofIdx > 0) candidate = candidate.slice(0, ofIdx).trim();
  const words = candidate.split(/\s+/);
  if (words.length >= 3) return words.slice(1).join(" ");
  if (words.length === 2 && words[0].includes("'")) return words[1];
  return candidate;
}

function isInstructionalLine(line: string): boolean {
  return /^(right click|shift click|place into|place this item |can be used in|can only be equipped|travel to |take this item to the well of souls|randomises the numeric|augments a |upgrades a |removes a random|corrupts an item|creates a mirrored)/i.test(
    line,
  );
}

function isInstructionalSection(section: string[]): boolean {
  return section.length > 0 && section.every((l) => isInstructionalLine(l));
}

function detectDedicatedSectionGroupLocale(
  section: string[],
  pack: ClipboardPack,
): string | null {
  if (section.length < 2) return null;
  if (section.some((l) => parseAdvancedHeaderLocale(l, pack) !== null)) return null;
  let found: string | null = null;
  let hasUntagged = false;
  for (const line of section) {
    const { clean: pre } = stripUnscalableSuffixLocale(line, pack);
    const { tagGroup } = stripKnownModTagLocale(pre, pack);
    if (tagGroup === "implicit" || tagGroup === "enchant" || tagGroup === "rune") {
      if (found && found !== tagGroup) return null;
      found = tagGroup;
    } else if (tagGroup !== null) {
      return null;
    } else {
      hasUntagged = true;
    }
  }
  return hasUntagged ? found : null;
}

function looksLikeGemTagLine(line: string): boolean {
  const t = line.trim();
  if (!t || t.includes(":") || t.includes("：") || t.includes("%") || /\d/.test(t)) return false;
  const parts = t
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  if (parts.length === 0) return false;
  return parts.every((part) => {
    const words = part.split(/\s+/);
    return (
      words.length > 0 &&
      words.length <= 3 &&
      words.every((w) => (/^[A-Z]/.test(w) || w === "of") && /^[A-Za-z-]+$/.test(w))
    );
  });
}

function isFlaskDurationOrChargeProperty(line: string): boolean {
  const trimmed = line.trim();
  if (trimmed.startsWith("Consumes ")) {
    const rest = trimmed.slice("Consumes ".length);
    return /^\d/.test(rest) && rest.toLowerCase().includes(" of ") && rest.toLowerCase().includes("charge");
  }
  if (trimmed.startsWith("Lasts ")) {
    return /^\d/.test(trimmed.slice("Lasts ".length));
  }
  if (trimmed.startsWith("Currently has ")) {
    return /^\d/.test(trimmed.slice("Currently has ".length));
  }
  if (trimmed.startsWith("Recovers ")) {
    const rest = trimmed.slice("Recovers ".length);
    return /^\d/.test(rest) && rest.toLowerCase().includes(" over ");
  }
  return false;
}

function isPropertyLineLocale(line: string, isGem: boolean, pack: ClipboardPack): boolean {
  const low = line.toLowerCase();
  if (isGem && looksLikeGemTagLine(line)) return true;
  if (
    [
      "soul core",
      "rune",
      "idol",
      "talisman",
      "channelled",
      "support",
      "meta",
      "skill gem",
      "spirit gem",
    ].includes(low)
  ) {
    return true;
  }
  if (parseQualityLineLocale(line, pack) !== null || parseUnidentifiedLineLocale(line, pack) !== null) {
    return true;
  }
  if (isFlaskDurationOrChargeProperty(line)) return true;
  const kv = splitLocalizedKv(line);
  if (!kv) return false;
  const k = kv[0];
  const kLow = k.toLowerCase();
  return (
    labelMatchesAny(k, pack.stackSizeLabels) ||
    labelMatchesAny(k, pack.qualityLabels) ||
    labelMatchesAny(k, pack.socketsLabels) ||
    labelMatchesAny(k, pack.itemLevelLabels) ||
    labelMatchesAny(k, pack.areaLevelLabels) ||
    labelMatchesAny(k, pack.waystoneMonsterLevelLabels) ||
    labelMatchesAny(k, pack.levelLabels) ||
    labelMatchesAny(k, pack.armourLabels) ||
    labelMatchesAny(k, pack.evasionLabels) ||
    labelMatchesAny(k, pack.energyShieldLabels) ||
    labelMatchesAny(k, pack.wardLabels) ||
    labelMatchesAny(k, pack.blockLabels) ||
    labelMatchesAny(k, pack.spiritLabels) ||
    labelMatchesAny(k, pack.charmSlotsLabels) ||
    labelMatchesAny(k, pack.physicalDamageLabels) ||
    labelMatchesAny(k, pack.elementalDamageLabels) ||
    labelMatchesAny(k, pack.fireDamageLabels) ||
    labelMatchesAny(k, pack.coldDamageLabels) ||
    labelMatchesAny(k, pack.lightningDamageLabels) ||
    labelMatchesAny(k, pack.chaosDamageLabels) ||
    labelMatchesAny(k, pack.critChanceLabels) ||
    labelMatchesAny(k, pack.attacksPerSecondLabels) ||
    labelMatchesAny(k, pack.reloadTimeLabels) ||
    labelMatchesAny(k, pack.waystoneTierLabels) ||
    labelMatchesAny(k, pack.waystoneRevivesLabels) ||
    labelMatchesAny(k, pack.waystoneItemRarityLabels) ||
    labelMatchesAny(k, pack.waystonePackSizeLabels) ||
    labelMatchesAny(k, pack.waystoneMonsterRarityLabels) ||
    labelMatchesAny(k, pack.waystoneMonsterEffectivenessLabels) ||
    labelMatchesAny(k, pack.waystoneDropChanceLabels) ||
    labelMatchesAny(k, pack.waystoneMagicMonstersLabels) ||
    labelMatchesAny(k, pack.waystoneRareMonstersLabels) ||
    labelMatchesAny(k, pack.waystoneMagicPackSizeLabels) ||
    labelMatchesAny(k, pack.waystoneDeliriousLabels) ||
    labelMatchesAny(k, pack.remainingUsesLabels) ||
    labelMatchesAny(k, pack.limitedToLabels) ||
    labelMatchesAny(k, pack.radiusLabels) ||
    KNOWN_EN_PROP_KEYS.has(kLow)
  );
}

const KNOWN_EN_PROP_KEYS = new Set([
  "stack size",
  "quality",
  "sockets",
  "item level",
  "area level",
  "monster level",
  "waystone area level",
  "minimum modifier level",
  "level",
  "gem sockets",
  "support gem sockets",
  "armour",
  "evasion rating",
  "energy shield",
  "runic ward",
  "physical damage",
  "elemental damage",
  "fire damage",
  "cold damage",
  "lightning damage",
  "chaos damage",
  "critical hit chance",
  "attacks per second",
  "reload time",
  "weapon range",
  "block chance",
  "spirit",
  "charm slots",
  "waystone tier",
  "waystone drop chance",
  "revives available",
  "waystone revives",
  "item rarity",
  "item quantity",
  "monster rarity",
  "monster effectiveness",
  "monster pack size",
  "pack size",
  "monster magic pack size",
  "delirious",
  "gold",
  "magic monsters",
  "rare monsters",
  "remaining uses",
  "maps in range",
  "limited to",
  "limit",
  "radius",
  "cost",
  "mana cost",
  "reservation",
  "cast time",
  "cooldown time",
  "attack speed",
  "attack damage",
  "attack time",
  "effectiveness of added damage",
  "projectile speed",
  "experience",
  "tier",
  "unidentified tier",
]);

function parseUnidentifiedLineLocale(
  line: string,
  pack: ClipboardPack,
): { tier: number | null } | null {
  const trimmed = trimUnicodeSpaces(line);
  if (labelMatchesAny(trimmed, pack.unidentifiedLabels)) return { tier: null };
  const low = trimmed.toLowerCase();
  if (low === "unidentified") return { tier: null };
  if (low.startsWith("unidentified tier:")) {
    const n = parseIntLeading(trimmed.slice("unidentified tier:".length));
    return { tier: n !== null && n > 0 ? n : null };
  }
  const tierMatch = trimmed.match(
    /^unidentified\s*(?:\(\s*tier\s*:?\s*(\d+)\s*\)|tier\s*:?\s*(\d+))$/i,
  );
  if (tierMatch) {
    const n = Number.parseInt(tierMatch[1] ?? tierMatch[2] ?? "", 10);
    return { tier: Number.isFinite(n) && n > 0 ? n : null };
  }
  for (const lbl of pack.unidentifiedLabels) {
    if (lbl && low.startsWith(lbl.toLowerCase())) {
      const rest = trimmed.slice(lbl.length).trim();
      if (rest.startsWith("(") && rest.endsWith(")")) {
        const n = parseIntLeading(rest);
        if (n !== null && n > 0) return { tier: n };
      }
    }
  }
  return null;
}

function stripTrailingItemTier(input: string): { base: string; tier: number | null } {
  const trimmed = input.trim();
  const m = trimmed.match(
    /^(.*?)\s*[（(]\s*(?:[^)）]*?(?:tier|stufe|palier|grado|grau|уровень|ティア|ระดับ|등급|階級|阶级|kademe)[^)）]*?)[)）]$/i,
  );
  if (m && m[1].trim()) {
    const inner = trimmed.slice(m[1].length);
    const n = parseIntLeading(inner);
    if (n !== null && n > 0) {
      return { base: m[1].trim(), tier: n };
    }
  }
  return { base: trimmed, tier: null };
}

export function sectionIsPositiveUniqueFlavour(section: string[]): boolean {
  if (section.length === 0) return false;
  let hasQuotes = false;
  let hasAttribution = false;
  let hasSentencePunct = false;

  for (const rawLine of section) {
    const line = trimUnicodeSpaces(rawLine);
    if (!line) continue;
    if (lineStartsWithSignedNumber(line) || stripInlineRollRanges(line, false).ranges.length > 0) {
      return false;
    }
    if (/^[0-9０-９]/.test(line)) return false;
    if (/[0-9０-９][%％]/.test(line)) return false;
    const low = line.toLowerCase();
    if (
      low.startsWith("grants skill:") ||
      low.startsWith("allocates ") ||
      low.startsWith("passives in radius") ||
      low.startsWith("bonded:") ||
      low.startsWith("adds ") ||
      low.includes(" per 10 ") ||
      low.includes(" for 60 seconds")
    ) {
      return false;
    }
    if (/^["“«「『]|["”»」』]$/.test(line)) hasQuotes = true;
    if (/^[-—–]\s+/.test(line)) hasAttribution = true;
    if (/[.!?,;。！？…]$/.test(line)) hasSentencePunct = true;
  }

  if (hasQuotes || hasAttribution) return true;
  if (hasSentencePunct) {
    const firstLow = trimUnicodeSpaces(section[0]).toLowerCase();
    const mechPrefixes = [
      "your ",
      "skills ",
      "attacks ",
      "spells ",
      "hits ",
      "modifiers to ",
      "players ",
      "monsters ",
      "minions ",
      "allies ",
      "enemies ",
      "socketed ",
    ];
    if (section.length === 1 && mechPrefixes.some((p) => firstLow.startsWith(p))) {
      return false;
    }
    return true;
  }
  return false;
}

function parseAdvancedHeaderLocale(line: string, pack: ClipboardPack) {
  if (!(line.startsWith("{") && line.endsWith("}"))) return null;
  const inner = line.slice(1, -1).trim();
  if (!inner) return null;
  const dashSplit = inner.includes("—") ? inner.split("—") : inner.split(" - ");
  const left = dashSplit[0]?.trim() ?? "";
  const tagsPart = dashSplit[1]?.trim() ?? "";
  const low = left.toLowerCase();
  const headerPrefix = low.split(/["«「]/)[0];
  const hasAny = (labels: readonly string[]) =>
    labels.some((l) => l && headerPrefix.includes(l.toLowerCase()));

  const affixKind =
    headerPrefix.includes("prefix") || hasAny(pack.prefixModifierLabels)
      ? "Prefix"
      : headerPrefix.includes("suffix") || hasAny(pack.suffixModifierLabels)
        ? "Suffix"
        : null;

  const group =
    headerPrefix.includes("implicit") || hasAny(pack.implicitModifierLabels)
      ? "implicit"
      : headerPrefix.includes("enchant") ||
          headerPrefix.includes("enhancement") ||
          hasAny(pack.enchantModifierLabels) ||
          hasAny(pack.corruptedModifierLabels)
        ? "enchant"
        : headerPrefix.includes("fractured") || hasAny(pack.fracturedModifierLabels)
          ? "fractured"
          : headerPrefix.includes("desecrated") || hasAny(pack.desecratedModifierLabels)
            ? "desecrated"
            : headerPrefix.includes("rune") || headerPrefix.includes("augment")
              ? "rune"
              : headerPrefix.includes("crafted")
                ? "crafted"
                : headerPrefix.includes("forgemark") ||
                    headerPrefix.includes("bloodforged") ||
                    headerPrefix.includes("bloodmark") ||
                    headerPrefix.includes("sanctified") ||
                    headerPrefix.includes("mutated") ||
                    headerPrefix.includes("cultivated") ||
                    headerPrefix.includes("modifier") ||
                    affixKind !== null ||
                    hasAny(pack.uniqueModifierLabels)
                  ? "explicit"
                  : null;

  const nameMatch = left.match(/"([^"]+)"|«([^»]+)»|「([^」]+)」/);
  const tierMatch = left.match(
    /(?:tier|stufe|palier|grado|grau|уровень|ティア|ระดับ|등급|階級|阶级|kademe)\s*[:：]?\s*(\d+)/i,
  );
  const lvlMatch = left.match(/(?:level|ilvl)\s*[:：]\s*(\d+)/i);
  const tags = tagsPart
    ? tagsPart
        .split(/[,、]/)
        .map((t) => t.trim())
        .filter(Boolean)
    : [];

  const words = headerPrefix.split(/\s+/);
  const isVaalUniqueMod = headerPrefix.includes("vaal unique");
  return {
    cultivated: isVaalUniqueMod || words.includes("cultivated"),
    mutated: isVaalUniqueMod || words.includes("mutated"),
    sanctified: words.includes("sanctified"),
    affixKind,
    tier: tierMatch ? Number.parseInt(tierMatch[1], 10) : null,
    modLevel: lvlMatch ? Number.parseInt(lvlMatch[1], 10) : null,
    modName: nameMatch ? (nameMatch[1] ?? nameMatch[2] ?? nameMatch[3] ?? null) : null,
    tags,
    group,
  };
}

function stripUnscalableSuffixLocale(
  line: string,
  pack: ClipboardPack,
): { clean: string; unscalable: boolean } {
  const trimmed = line.trim();
  const low = trimmed.toLowerCase();
  const markers = [
    "— unscalable value",
    "– unscalable value",
    "- unscalable value",
    "(unscalable value)",
    ...pack.unscalableMarkers,
  ];
  for (const m of markers) {
    const mLow = m.toLowerCase();
    if (!mLow) continue;
    const pos = low.indexOf(mLow);
    if (pos >= 0) {
      const before = trimmed
        .slice(0, pos)
        .replace(/[\s—–-]+$/g, "");
      const after = trimmed.slice(pos + m.length).trimStart();
      return { clean: after ? `${before} ${after}` : before, unscalable: true };
    }
  }
  return { clean: trimmed, unscalable: false };
}

function stripAugmentedTokens(val: string, pack: ClipboardPack): string {
  let out = val;
  for (const tok of [...pack.augmentedTokens, "(augmented)"]) {
    if (!tok) continue;
    const pos = out.toLowerCase().indexOf(tok.toLowerCase());
    if (pos >= 0) {
      out = `${out.slice(0, pos).trimEnd()}${out.slice(pos + tok.length)}`;
    }
  }
  return out.trim();
}

function stripKnownModTagLocale(
  line: string,
  pack: ClipboardPack,
) {
  const decoration = new Set<string>();
  let current = line.trim();
  let tagGroup: string | null = null;
  const localeGroups: [readonly string[], string][] = [
    [pack.groupSuffixes.implicit, "implicit"],
    [pack.groupSuffixes.enchant, "enchant"],
    [pack.groupSuffixes.rune, "rune"],
    [pack.groupSuffixes.fractured, "fractured"],
    [pack.groupSuffixes.desecrated, "desecrated"],
    [pack.groupSuffixes.crafted, "crafted"],
  ];

  for (;;) {
    let stripped = false;
    const grpMatch = current.match(
      /\((implicit|crafted|fractured|desecrated|enchant|rune|augment)\)$/i,
    );
    if (grpMatch) {
      const normalized =
        grpMatch[1].toLowerCase() === "augment" ? "rune" : grpMatch[1].toLowerCase();
      if (normalized === "fractured" || !tagGroup || tagGroup === "explicit") tagGroup = normalized;
      current = current.slice(0, current.length - grpMatch[0].length).trim();
      continue;
    }

    const low = current.toLowerCase();
    for (const [suffixes, grp] of localeGroups) {
      for (const suf of suffixes) {
        if (suf && low.endsWith(suf.toLowerCase())) {
          if (grp === "fractured" || !tagGroup || tagGroup === "explicit") tagGroup = grp;
          current = current.slice(0, current.length - suf.length).trim();
          stripped = true;
          break;
        }
      }
      if (stripped) break;
    }
    if (stripped) continue;

    const auxMatch = current.match(
      /\((forgemark|bloodmark|bloodforged|sanctified|mutated|cultivated|augmented)\)$/i,
    );
    if (auxMatch) {
      decoration.add(auxMatch[1].toLowerCase());
      if (!tagGroup) tagGroup = "explicit";
      current = current.slice(0, current.length - auxMatch[0].length).trim();
      continue;
    }

    for (const aug of pack.augmentedTokens) {
      if (aug && low.endsWith(aug.toLowerCase())) {
        if (!tagGroup) tagGroup = "explicit";
        current = current.slice(0, current.length - aug.length).trim();
        stripped = true;
        break;
      }
    }
    if (!stripped) break;
  }

  return { clean: current, tagGroup, decoration };
}

export function stripInlineRollRanges(
  input: string,
  decimalComma = false,
): { text: string; ranges: ModRollRange[] } {
  const ranges: ModRollRange[] = [];
  const norm = input.replace(/−/g, "-");
  let out = "";
  let i = 0;
  while (i < norm.length) {
    if (norm[i] === "(") {
      const closeIdx = norm.indexOf(")", i + 1);
      if (closeIdx > i + 1) {
        const inside = normalizeNumericToken(norm.slice(i + 1, closeIdx).trim(), decimalComma);
        const pair = parseRollRangePairTs(inside);
        if (pair) {
          ranges.push({ min: Math.min(pair[0], pair[1]), max: Math.max(pair[0], pair[1]) });
          i = closeIdx + 1;
          continue;
        }
      }
    }
    out += norm[i];
    i += 1;
  }
  return { text: out, ranges };
}

function parseRollRangePairTs(s: string): [number, number] | null {
  if (!s) return null;
  for (let idx = 1; idx < s.length; idx++) {
    if (s[idx] === "-") {
      const left = s.slice(0, idx).trim();
      const right = s.slice(idx + 1).trim();
      if (/^[+-]?\d+(?:\.\d+)?$/.test(left) && /^[+-]?\d+(?:\.\d+)?$/.test(right)) {
        const a = Number.parseFloat(left);
        const b = Number.parseFloat(right);
        if (Number.isFinite(a) && Number.isFinite(b)) return [a, b];
      }
    }
  }
  return null;
}

export function extractNumbers(text: string, decimalComma = false): number[] {
  const out: number[] = [];
  const norm = normalizeNumericToken(text, decimalComma);
  const re = /(?:^|[^A-Za-z0-9])([+-]?\d+(?:\.\d+)?)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(norm)) !== null) {
    const n = Number.parseFloat(m[1]);
    if (Number.isFinite(n)) out.push(n);
  }
  return out;
}

function parseQualityLineLocale(
  line: string,
  pack: ClipboardPack,
): { type: string | null; value: number } | null {
  const kv = splitLocalizedKv(line);
  if (!kv) return null;
  const [k, v] = kv;
  const kTrim = trimUnicodeSpaces(k);
  if (labelMatchesAny(kTrim, pack.qualityLabels) || kTrim.toLowerCase() === "quality") {
    const n = parseIntLeading(v);
    return n !== null ? { type: null, value: Math.abs(n) } : null;
  }
  const openIdx = kTrim.indexOf("(");
  if (openIdx > 0 && kTrim.endsWith(")")) {
    const baseK = trimUnicodeSpaces(kTrim.slice(0, openIdx));
    if (labelMatchesAny(baseK, pack.qualityLabels) || baseK.toLowerCase() === "quality") {
      const qType = kTrim.slice(openIdx + 1, -1).trim();
      const n = parseIntLeading(v);
      return n !== null ? { type: qType || null, value: Math.abs(n) } : null;
    }
  }
  return null;
}

function parseIntLeading(rest: string): number | null {
  const norm = normalizeNumericToken(rest, false);
  const m = norm.match(/-?\d+/);
  return m ? Number.parseInt(m[0], 10) : null;
}

function countSockets(rest: string): number {
  const value = rest.trim();
  if (/^\+?\d+$/.test(value) && Number(value) <= 4294967295) return Number(value);
  return rest
    .trim()
    .split(/\s+/)
    .filter((t) => /^[A-Za-z]+$/.test(t)).length;
}

function extractDamageRanges(rest: string, decimalComma = false): [number, number][] {
  const out: [number, number][] = [];
  for (const seg of rest.split(",")) {
    const cleaned = normalizeNumericToken(seg, decimalComma);
    const m = cleaned.match(/(\d+(?:\.\d+)?)\s*-\s*(\d+(?:\.\d+)?)/);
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

function tryNormalizeRarity(raw: string): string | null {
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
    case "normal":
      return "Normal";
    default:
      return null;
  }
}

function isSpecificTradeCategory(tc: string): boolean {
  const t = tc.trim();
  return t.length > 0 && (t.includes(".") || t.toLowerCase() === "jewel");
}

export function pickMoreSpecificTradeCategory(
  inferred: string | null,
  resolved: string | null,
  hasItemClass: boolean,
): string | null {
  if (inferred && resolved) {
    const infSpec = isSpecificTradeCategory(inferred);
    const resSpec = isSpecificTradeCategory(resolved);
    if (infSpec && !resSpec) return inferred;
    if (resSpec && !infSpec) return resolved;
    if (hasItemClass && infSpec) return inferred;
    return resolved;
  }
  return inferred ?? resolved ?? null;
}

function inferTradeCategory(cls: string, rarity: string, name: string, base: string): string | null {
  const c = cls.toLowerCase();
  const b = base.toLowerCase();
  const full = `${c} ${b} ${name.toLowerCase()}`;
  if (c.includes("spear") || b.includes("spear")) return "weapon.spear";
  if (c.includes("sceptre") || b.includes("sceptre")) return "weapon.sceptre";
  if (c.includes("crossbow") || b.includes("crossbow")) return "weapon.crossbow";
  if (c.includes("bow") || b.endsWith(" bow")) return "weapon.bow";
  if (c.includes("quartersta") || b.includes("quarterstaff")) return "weapon.warstaff";
  if (c.includes("staff") || c.includes("staves") || b.endsWith(" staff")) return "weapon.staff";
  if (c.includes("wand") || b.endsWith(" wand")) return "weapon.wand";
  if (
    c.includes("two hand sword") ||
    c.includes("two-handed sword") ||
    b.includes("greatsword") ||
    b.includes("claymore") ||
    b.includes("zweihander")
  ) {
    return "weapon.twosword";
  }
  if (
    c.includes("sword") ||
    b.endsWith(" sword") ||
    b.endsWith(" blade") ||
    b.endsWith(" rapier") ||
    b.endsWith(" sabre") ||
    b.endsWith(" falchion") ||
    b.endsWith(" cutlass") ||
    b.endsWith(" foil")
  ) {
    return "weapon.onesword";
  }
  if (
    c.includes("two hand axe") ||
    c.includes("two-handed axe") ||
    b.includes("greataxe") ||
    b.includes("halberd")
  ) {
    return "weapon.twoaxe";
  }
  if (
    c.includes("axe") ||
    b.endsWith(" axe") ||
    b.endsWith(" hatchet") ||
    b.endsWith(" cleaver")
  ) {
    return "weapon.oneaxe";
  }
  if (
    c.includes("two hand mace") ||
    c.includes("two-handed mace") ||
    b.includes("greatmace") ||
    b.includes("maul") ||
    b.endsWith(" greatclub") ||
    b.endsWith(" greathammer")
  ) {
    return "weapon.twomace";
  }
  if (
    c.includes("mace") ||
    b.endsWith(" mace") ||
    b.endsWith(" hammer") ||
    b.endsWith(" club") ||
    b.endsWith(" morningstar")
  ) {
    return "weapon.onemace";
  }
  if (
    c.includes("dagger") ||
    b.endsWith(" dagger") ||
    b.endsWith(" knife") ||
    b.endsWith(" kris") ||
    b.endsWith(" shank") ||
    b.endsWith(" dirk") ||
    b.endsWith(" stiletto")
  ) {
    return "weapon.dagger";
  }
  if (
    c.includes("claw") ||
    b.endsWith(" claw") ||
    b.endsWith(" claws") ||
    b.endsWith(" talons")
  ) {
    return "weapon.claw";
  }
  if (c.includes("flail") || b.endsWith(" flail") || b.endsWith(" censer")) {
    return "weapon.flail";
  }
  if (c.includes("talisman") || b.endsWith(" talisman")) return "weapon.talisman";
  if (c === "traps" || (c.includes("trap") && !c.includes("gem")) || b.endsWith(" trap")) {
    return "weapon.trap";
  }
  if (c.includes("ring") || b.endsWith(" ring")) return "accessory.ring";
  if (c.includes("amulet") || b.endsWith(" amulet")) return "accessory.amulet";
  if (
    (c.includes("belt") && !c.includes("body armour")) ||
    b.endsWith(" belt") ||
    b.endsWith(" sash") ||
    b.endsWith(" obi")
  ) {
    return "accessory.belt";
  }
  if (c.includes("charm") || b.endsWith(" charm")) return "flask.charm";
  if (b.includes("life flask") || c.includes("life flask")) return "flask.life";
  if (b.includes("mana flask") || c.includes("mana flask")) return "flask.mana";
  if (c.includes("flask") || b.includes("flask")) return "flask";
  if (
    c.includes("jewel") ||
    [
      "diamond",
      "ruby",
      "emerald",
      "sapphire",
      "time-lost emerald",
      "time-lost ruby",
      "time-lost sapphire",
      "time-lost diamond",
    ].includes(b)
  ) {
    return "jewel";
  }
  if (isTabletText(base, cls, null)) return "map.tablet";
  if (isWaystoneText(base, cls, null)) return "map.waystone";
  if (c.includes("relic") || c.includes("sanctum") || b.endsWith(" relic")) return "sanctum.relic";
  // Match shield/buckler/quiver/focus BEFORE helmet so "Deified Crest Shield" never resolves as helmet!
  if (c.includes("quiver") || b.includes("quiver")) return "armour.quiver";
  if (c.includes("buckler") || b.includes("buckler")) return "armour.buckler";
  if (c.includes("shield") || b.includes("shield")) return "armour.shield";
  if (c.includes("focus") || c.includes("foci") || b.endsWith(" focus")) return "armour.focus";
  if (
    c.includes("helmet") ||
    b.includes("tiara") ||
    b.includes("helm") ||
    b.includes("hood") ||
    b.includes("crown") ||
    b.includes("mask") ||
    b.includes("circlet") ||
    b.endsWith(" cap") ||
    b.endsWith(" coif") ||
    b.endsWith(" casque") ||
    b.endsWith(" bascinet") ||
    b.endsWith(" visage")
  ) {
    return "armour.helmet";
  }
  if (
    c.includes("body armour") ||
    b.includes("regalia") ||
    b.includes("vest") ||
    b.includes("robe") ||
    b.includes("cuirass") ||
    b.includes("jacket") ||
    b.includes("coat") ||
    b.includes("plate") ||
    b.includes("raiment") ||
    b.includes("garb") ||
    b.includes("mantle") ||
    b.includes("tunic") ||
    b.includes("brigandine") ||
    b.includes("doublet") ||
    b.includes("hauberk") ||
    b.includes("jerkin") ||
    b.includes("shroud") ||
    b.endsWith(" mail") ||
    b.endsWith(" armour")
  ) {
    return "armour.chest";
  }
  if (
    c.includes("boot") ||
    b.includes("shoes") ||
    b.includes("boots") ||
    b.includes("greaves") ||
    b.includes("sandals") ||
    b.includes("slippers") ||
    b.includes("sabatons") ||
    b.includes("leggings")
  ) {
    return "armour.boots";
  }
  if (
    c.includes("glove") ||
    b.includes("gloves") ||
    b.includes("gauntlets") ||
    b.includes("mitts") ||
    b.includes("bracers") ||
    b.includes("wraps") ||
    b.includes("cuffs")
  ) {
    return "armour.gloves";
  }
  if (c.includes("support gem")) return "gem.supportgem";
  if (c.includes("meta gem")) return "gem.metagem";
  if (c.includes("skill gem") || c.includes("spirit gem")) return "gem.activegem";
  if (c.includes("gem") || rarity === "Gem") return "gem";
  if (full.includes("omen of")) return "currency.omen";
  if (full.includes("soul core")) return "currency.soulcore";
  if (b.includes("idol") && (!c || c.includes("currency") || c.includes("socketable") || c.includes("idol"))) {
    return "currency.idol";
  }
  if (
    b.includes("rune") &&
    !b.includes("runemastered") &&
    !b.includes("runeforged") &&
    (!c || c.includes("currency") || c.includes("socketable") || c.includes("rune"))
  ) {
    return "currency.rune";
  }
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
    "weapon.oneaxe": "One Hand Axes",
    "weapon.twoaxe": "Two Hand Axes",
    "weapon.onemace": "One Hand Maces",
    "weapon.twomace": "Two Hand Maces",
    "weapon.dagger": "Daggers",
    "weapon.claw": "Claws",
    "weapon.flail": "Flails",
    "weapon.talisman": "Talismans",
    "weapon.trap": "Traps",
    "armour.helmet": "Helmets",
    "armour.chest": "Body Armours",
    "armour.boots": "Boots",
    "armour.gloves": "Gloves",
    "armour.shield": "Shields",
    "armour.buckler": "Bucklers",
    "armour.focus": "Foci",
    "armour.quiver": "Quivers",
    "accessory.ring": "Rings",
    "accessory.amulet": "Amulets",
    "accessory.belt": "Belts",
    "flask.charm": "Charms",
    "flask.life": "Life Flasks",
    "flask.mana": "Mana Flasks",
    flask: "Flasks",
    jewel: "Jewels",
    "map.waystone": "Waystones",
    "map.tablet": "Tablets",
    "sanctum.relic": "Relics",
    gem: "Gems",
    "gem.activegem": "Gems",
    "gem.supportgem": "Gems",
    "gem.metagem": "Gems",
    currency: "Stackable Currency",
    "currency.omen": "Stackable Currency",
    "currency.rune": "Stackable Currency",
    "currency.soulcore": "Stackable Currency",
    "currency.idol": "Stackable Currency",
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
    c.includes("staves") ||
    c.includes("wand") ||
    c.includes("sword") ||
    c.includes("axe") ||
    c.includes("mace") ||
    c.includes("crossbow") ||
    c.includes("quarterstaff") ||
    c.includes("sceptre") ||
    c.includes("spear") ||
    c.includes("dagger") ||
    c.includes("claw") ||
    c.includes("flail") ||
    c.includes("talisman") ||
    (c.includes("trap") && !c.includes("gem")) ||
    c.includes("focus") ||
    c.includes("foci") ||
    c.includes("quiver")
  ) {
    return "Weapons";
  }
  if (
    c.includes("armour") ||
    c.includes("helmet") ||
    c.includes("glove") ||
    c.includes("boot") ||
    c.includes("shield") ||
    c.includes("buckler")
  ) {
    return "Armour";
  }
  if (isWaystoneText(base, cls, null) || n.includes("tablet")) {
    return "Waystones";
  }
  if (c.includes("gem") || rarity === "Gem" || n.includes("uncut ")) return "Gems";
  if (n.includes("essence")) return "Essences";
  if (n.includes("soul core")) return "Soul Cores";
  if (n.includes("idol") && (!c || c.includes("socketable") || c.includes("currency") || c.includes("idol"))) {
    return "Idols";
  }
  if (
    n.includes("rune") &&
    !n.includes("runemastered") &&
    !n.includes("runeforged") &&
    (!c || c.includes("socketable") || c.includes("currency") || c.includes("rune"))
  ) {
    return "Runes";
  }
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
      tooltipState: parsed.tooltipState,
      socketCount: parsed.socketCount,
      twiceCorrupted: parsed.twiceCorrupted,
      mirrored: parsed.mirrored,
      sanctified: parsed.sanctified,
      identified: parsed.identified,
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

export function extractHistorySourceLocale(rawJson: string): string | null {
  if (!rawJson || rawJson === "{}") return null;
  try {
    const parsed = JSON.parse(rawJson) as { sourceLocale?: string };
    return typeof parsed?.sourceLocale === "string" && parsed.sourceLocale.trim().length > 0
      ? parsed.sourceLocale.trim()
      : null;
  } catch {
    return null;
  }
}
