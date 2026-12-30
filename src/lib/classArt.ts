export interface BaseClassArtDef {
  id: string;
  name: string;
  splashUrl: string;
  crestUrl: string;
  /** Default focal crop for hero banners */
  objectPosition: string;
}

export interface AscendancyArtDef {
  id: string;
  name: string;
  baseClass: string;
  splashUrl: string;
  objectPosition: string;
}

export const CLASS_OVERRIDE_STORAGE_KEY_V1 = "exilevault2.class_override.v1";
export const CLASS_OVERRIDE_STORAGE_KEY = "exilevault2.class_override.v2";
export const CLASS_OVERRIDE_EVENT = "exilevault-class-override";

export interface ScopedClassOverrideRecord {
  v: 2;
  className: string;
  league: string;
  characterKey: string;
  observedClassCanonical: string | null;
  updatedAt: number;
}

export interface ResolvedCharacterArt {
  splashUrl: string;
  parentSplashUrl: string | null;
  crestUrl: string;
  objectPosition: string;
  displayLabel: string;
  canonicalId: string | null;
  isAscended: boolean;
  isNeutral: boolean;
}

export interface ResolvedPortraitState extends ResolvedCharacterArt {
  mode: "auto" | "manual";
  manualClassName: string | null;
}

/**
 * Modular PoE 2 Base Class Registry (all remote `cdn.poe2db.tw` URLs — zero local art files).
 * To update for PoE 2 1.0 (Duelist & Shadow + 4 Ascendancies), simply swap their verified URLs here.
 */
export const POE2_BASE_CLASSES: BaseClassArtDef[] = [
  { id: "mercenary", name: "Mercenary", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/mercenarybaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonMercenaryNormal.webp", objectPosition: "50% 20%" },
  { id: "warrior", name: "Warrior", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/warriorbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonWarriorNormal.webp", objectPosition: "50% 18%" },
  { id: "ranger", name: "Ranger", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/rangerbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonRangerNormal.webp", objectPosition: "50% 18%" },
  { id: "sorceress", name: "Sorceress", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/sorceressbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonSorceressNormal.webp", objectPosition: "50% 18%" },
  { id: "witch", name: "Witch", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/witchbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonWitchNormal.webp", objectPosition: "50% 18%" },
  { id: "monk", name: "Monk", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/monkbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonMonkNormal.webp", objectPosition: "50% 18%" },
  { id: "huntress", name: "Huntress", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/huntressbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonHuntressNormal.webp", objectPosition: "50% 18%" },
  { id: "druid", name: "Druid", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/druidbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonDruidNormal.webp", objectPosition: "50% 18%" },
  { id: "duelist", name: "Duelist", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/duelistbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonDuelistNormal.webp", objectPosition: "50% 18%" },
  { id: "shadow", name: "Shadow", splashUrl: "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/shadowbaseillustration.webp", crestUrl: "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/CharacterCreation/ClassButtons/4K/ClassButtonShadowNormal.webp", objectPosition: "50% 18%" },
];

export const POE2_ASCENDANCIES: AscendancyArtDef[] = [
  {
    "id": "gemling legionnaire",
    "name": "Gemling Legionnaire",
    "baseClass": "mercenary",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/GemlingAscendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "witchhunter",
    "name": "Witchhunter",
    "baseClass": "mercenary",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/witchhunterascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "tactician",
    "name": "Tactician",
    "baseClass": "mercenary",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/tacticianascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "titan",
    "name": "Titan",
    "baseClass": "warrior",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/titanascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "warbringer",
    "name": "Warbringer",
    "baseClass": "warrior",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/warbringerascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "smith of kitava",
    "name": "Smith of Kitava",
    "baseClass": "warrior",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/smithofkitavaascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "deadeye",
    "name": "Deadeye",
    "baseClass": "ranger",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/deadeyeascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "pathfinder",
    "name": "Pathfinder",
    "baseClass": "ranger",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/pathfinderascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "stormweaver",
    "name": "Stormweaver",
    "baseClass": "sorceress",
    "splashUrl": "https://cdn.poe2db.tw/image/poe2/stormweaver.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "chronomancer",
    "name": "Chronomancer",
    "baseClass": "sorceress",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/chronomancerascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "disciple of varashta",
    "name": "Disciple of Varashta",
    "baseClass": "sorceress",
    "splashUrl": "https://cdn.poe2db.tw/image/classes/varashta1.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "infernalist",
    "name": "Infernalist",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/infernalistascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "blood mage",
    "name": "Blood Mage",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/bloodmageascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "lich",
    "name": "Lich",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/lichascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "abyssal lich",
    "name": "Abyssal Lich",
    "baseClass": "witch",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/lichascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "invoker",
    "name": "Invoker",
    "baseClass": "monk",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/invokerascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "acolyte of chayula",
    "name": "Acolyte of Chayula",
    "baseClass": "monk",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/acolyteofchayulaascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "amazon",
    "name": "Amazon",
    "baseClass": "huntress",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/amazonascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "ritualist",
    "name": "Ritualist",
    "baseClass": "huntress",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/PrimalistAscendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "oracle",
    "name": "Oracle",
    "baseClass": "druid",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/oracleascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "shaman",
    "name": "Shaman",
    "baseClass": "druid",
    "splashUrl": "https://cdn.poe2db.tw/image/art/2dart/baseclassillustrations/shamanascendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "knight",
    "name": "Knight",
    "baseClass": "duelist",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/KnightAscendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "master at arms",
    "name": "Master at Arms",
    "baseClass": "duelist",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/WeaponmasterAscendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "infiltrator",
    "name": "Infiltrator",
    "baseClass": "shadow",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/ShadowInfiltratorAscendancy.webp",
    "objectPosition": "50% 20%"
  },
  {
    "id": "assassin",
    "name": "Assassin",
    "baseClass": "shadow",
    "splashUrl": "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/ShadowAssassinAscendancy.webp",
    "objectPosition": "50% 20%"
  }
];

/**
 * Verified (HTTP 200) distinct, subtitle-free high-resolution official GGG PoE 2
 * environment artwork for Acts 1–6 (`web.poecdn.com/public/news/`; 1837px–4354px wide,
 * < 1.6 MB each, zero local PoE art files, cached via `evasset://localhost`).
 */
export const POE2_ACT_MAP_BACKGROUNDS: Record<string, string> = {
  "act-1": "https://web.poecdn.com/public/news/2021-04-29/MaxBedulenko(3).jpg",
  "act-2": "https://web.poecdn.com/public/news/2021-04-29/RomanKupriianov(2).jpg",
  "act-3": "https://web.poecdn.com/public/news/2025-05-28/Bruce2.jpg",
  "act-4": "https://web.poecdn.com/public/news/2025-05-28/Nick1.jpg",
  "act-5": "https://web.poecdn.com/public/news/2025-05-28/Patrick1.jpg",
  "act-6": "https://web.poecdn.com/public/news/2025-05-28/Bruce1.jpg",
};

const BASE_BY_ID = new Map(POE2_BASE_CLASSES.map((c) => [c.id, c]));
const ASC_BY_ID = new Map(POE2_ASCENDANCIES.map((a) => [a.id, a]));

/**
 * NFKC-normalizes, case-folds, normalizes Unicode dash punctuation (`\u2010`–`\u2015`, `\u2212`,
 * `\uFE58`, `\uFE63`, `\uFF0D`) and apostrophes (`\u2018`, `\u2019`, `\u201B`, `\u02BC`, `\uFF07`),
 * collapses underscores/hyphens/whitespace into single spaces.
 */
export function normalizeClassKey(raw?: string | null): string {
  return (raw ?? "")
    .normalize("NFKC")
    .trim()
    .toLowerCase()
    .replace(/[\u2018\u2019\u201B\u02BC\uFF07]/g, "'")
    .replace(/[\u2010-\u2015\u2212\uFE58\uFE63\uFF0D_-]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function normalizeScopeCharacterKey(raw?: string | null): string | null {
  const t = (raw ?? "").trim();
  if (!t) return null;
  let out = "";
  for (const ch of t) out += ch.toLowerCase();
  return out;
}

function matchExactClassToken(normToken: string): ResolvedCharacterArt | null {
  if (!normToken) return null;
  const asc = ASC_BY_ID.get(normToken);
  if (asc) {
    const parent = BASE_BY_ID.get(asc.baseClass) ?? POE2_BASE_CLASSES[0];
    return {
      splashUrl: asc.splashUrl || parent.splashUrl,
      parentSplashUrl: parent.splashUrl,
      crestUrl: parent.crestUrl,
      objectPosition: asc.objectPosition,
      displayLabel: asc.name,
      canonicalId: asc.id,
      isAscended: true,
      isNeutral: false,
    };
  }
  const base = BASE_BY_ID.get(normToken);
  if (base) {
    return {
      splashUrl: base.splashUrl,
      parentSplashUrl: null,
      crestUrl: base.crestUrl,
      objectPosition: base.objectPosition,
      displayLabel: base.name,
      canonicalId: base.id,
      isAscended: false,
      isNeutral: false,
    };
  }
  return null;
}

/**
 * Resolves class/ascendancy art deterministically:
 * 1. Exact Ascendancy or Base Class match after NFKC + dash/apostrophe normalization.
 * 2. Explicitly parsed composite labels (e.g. `"Witch (Lich)"`, `"Duelist / Master-at-Arms"`,
 *    `"Sorceress: Stormweaver"`) checking Ascendancy tokens first, then Base tokens.
 * 3. NEVER uses reverse substring matching (`"Witch"` NEVER maps to `"Witchhunter"`, `"Lich"`
 *    NEVER maps to `"Abyssal Lich"`).
 * 4. Unknown or empty labels return neutral art without faking Mercenary, keeping original display text.
 */
export function resolveCharacterArt(className?: string | null): ResolvedCharacterArt {
  const rawTrimmed = (className ?? "").trim();
  const norm = normalizeClassKey(rawTrimmed);
  if (norm) {
    // 1. Exact Ascendancy or Base Class match
    const exact = matchExactClassToken(norm);
    if (exact) return exact;

    // 2. Explicitly parsed composite labels (`Base (Ascendancy)`, `Base / Ascendancy`, `Base: Ascendancy`, `Base — Ascendancy`)
    // Require surrounding spaces around dashes so hyphen/en-dash words like `Master–at–Arms` stay intact!
    const compositeParts = rawTrimmed
      .normalize("NFKC")
      .split(/(?:\s*[/:|]\s*|\s*\(\s*|\s*\)\s*|\s+[-–—]\s+)/)
      .map((part) => normalizeClassKey(part))
      .filter(Boolean);

    if (compositeParts.length > 1) {
      // Prefer exact ascendancy token in composite label
      for (const part of compositeParts) {
        const ascHit = ASC_BY_ID.get(part);
        if (ascHit) {
          const hit = matchExactClassToken(ascHit.id);
          if (hit) return hit;
        }
      }
      // Fall back to exact base token in composite label (parent art for unknown ascendancy)
      for (const part of compositeParts) {
        const baseHit = BASE_BY_ID.get(part);
        if (baseHit) {
          return {
            splashUrl: baseHit.splashUrl,
            parentSplashUrl: null,
            crestUrl: baseHit.crestUrl,
            objectPosition: baseHit.objectPosition,
            displayLabel: rawTrimmed,
            canonicalId: baseHit.id,
            isAscended: false,
            isNeutral: false,
          };
        }
      }
    }

    // 3. Unknown localized or custom label: preserve original display text with neutral art
    return {
      splashUrl: "",
      parentSplashUrl: null,
      crestUrl: "",
      objectPosition: "50% 20%",
      displayLabel: rawTrimmed,
      canonicalId: null,
      isAscended: false,
      isNeutral: true,
    };
  }

  // No profile / no class observed yet -> neutral art (never carries over or fakes Mercenary)
  return {
    splashUrl: "",
    parentSplashUrl: null,
    crestUrl: "",
    objectPosition: "50% 20%",
    displayLabel: "Unassigned",
    canonicalId: null,
    isAscended: false,
    isNeutral: true,
  };
}

export function resolveActMapBackgroundUrl(actId?: string | null): string {
  if (actId && POE2_ACT_MAP_BACKGROUNDS[actId]) {
    return POE2_ACT_MAP_BACKGROUNDS[actId];
  }
  const low = (actId ?? "").toLowerCase();
  if (low.includes("2")) return POE2_ACT_MAP_BACKGROUNDS["act-2"];
  if (low.includes("3")) return POE2_ACT_MAP_BACKGROUNDS["act-3"];
  if (low.includes("4")) return POE2_ACT_MAP_BACKGROUNDS["act-4"];
  if (low.includes("5")) return POE2_ACT_MAP_BACKGROUNDS["act-5"];
  if (low.includes("6")) return POE2_ACT_MAP_BACKGROUNDS["act-6"];
  return POE2_ACT_MAP_BACKGROUNDS["act-1"];
}

function getSafeStorage(): Storage | null {
  try {
    if (typeof window === "undefined" || !window.localStorage) return null;
    return window.localStorage;
  } catch {
    return null;
  }
}

/**
 * Clears any legacy unscoped `exilevault2.class_override.v1` key without assigning it to any
 * character (safe no-op if storage is unavailable or denied).
 */
export function migrateLegacyClassOverrideV1(): void {
  const storage = getSafeStorage();
  if (!storage) return;
  try {
    if (storage.getItem(CLASS_OVERRIDE_STORAGE_KEY_V1) !== null) {
      storage.removeItem(CLASS_OVERRIDE_STORAGE_KEY_V1);
    }
  } catch {
    // ignore denied storage
  }
}

export function getScopedClassOverride(): ScopedClassOverrideRecord | null {
  migrateLegacyClassOverrideV1();
  const storage = getSafeStorage();
  if (!storage) return null;
  try {
    const raw = storage.getItem(CLASS_OVERRIDE_STORAGE_KEY);
    if (!raw || !raw.trim()) return null;
    const parsed = JSON.parse(raw) as Partial<ScopedClassOverrideRecord>;
    if (
      parsed &&
      parsed.v === 2 &&
      typeof parsed.className === "string" &&
      parsed.className.trim() &&
      typeof parsed.league === "string" &&
      typeof parsed.characterKey === "string" &&
      parsed.characterKey.trim()
    ) {
      return {
        v: 2,
        className: parsed.className.trim(),
        league: parsed.league.trim().toLowerCase(),
        characterKey: parsed.characterKey.trim().toLowerCase(),
        observedClassCanonical:
          typeof parsed.observedClassCanonical === "string" && parsed.observedClassCanonical.trim()
            ? parsed.observedClassCanonical.trim()
            : null,
        updatedAt: typeof parsed.updatedAt === "number" ? parsed.updatedAt : 0,
      };
    }
    return null;
  } catch {
    return null;
  }
}

export interface PortraitScopeContext {
  league?: string | null;
  characterName?: string | null;
  observedClassName?: string | null;
  pinConflict?: boolean;
}

export function setScopedClassOverride(
  className: string | null,
  ctx: PortraitScopeContext,
): void {
  migrateLegacyClassOverrideV1();
  const storage = getSafeStorage();
  const cleanClass = className?.trim() || null;
  const charKey = normalizeScopeCharacterKey(ctx.characterName);
  const leagueKey = (ctx.league ?? "").trim().toLowerCase();
  const observedCanon = resolveCharacterArt(ctx.observedClassName).canonicalId;

  if (storage) {
    try {
      if (cleanClass && charKey && !ctx.pinConflict) {
        const rec: ScopedClassOverrideRecord = {
          v: 2,
          className: cleanClass,
          league: leagueKey,
          characterKey: charKey,
          observedClassCanonical: observedCanon,
          updatedAt: Date.now(),
        };
        storage.setItem(CLASS_OVERRIDE_STORAGE_KEY, JSON.stringify(rec));
      } else {
        storage.removeItem(CLASS_OVERRIDE_STORAGE_KEY);
      }
    } catch {
      // ignore denied storage
    }
  }
  try {
    if (typeof window !== "undefined") {
      window.dispatchEvent(new CustomEvent(CLASS_OVERRIDE_EVENT, { detail: cleanClass }));
    }
  } catch {
    // ignore in non-DOM test environments
  }
}

/**
 * Shared reactive portrait resolver used identically by HomeScreen and CharacterMappingScreen.
 * Applies a v2 manual override ONLY when league, normalized character key, and canonical observed
 * class all match (auto-invalidating on identity change, pin conflict, removal, new trusted class
 * such as ascending, or explicit Auto reset). Never reads unscoped v1.
 */
export function resolveCharacterPortrait(
  ctx: PortraitScopeContext,
  overrideRec: ScopedClassOverrideRecord | null = getScopedClassOverride(),
): ResolvedPortraitState {
  const charKey = normalizeScopeCharacterKey(ctx.characterName);
  const leagueKey = (ctx.league ?? "").trim().toLowerCase();

  if (!charKey || ctx.pinConflict) {
    return {
      ...resolveCharacterArt(null),
      mode: "auto",
      manualClassName: null,
    };
  }

  const autoArt = resolveCharacterArt(ctx.observedClassName);
  const observedCanon = autoArt.canonicalId;

  if (
    overrideRec &&
    overrideRec.league === leagueKey &&
    overrideRec.characterKey === charKey &&
    overrideRec.observedClassCanonical === observedCanon
  ) {
    return {
      ...resolveCharacterArt(overrideRec.className),
      mode: "manual",
      manualClassName: overrideRec.className,
    };
  }

  return {
    ...autoArt,
    mode: "auto",
    manualClassName: null,
  };
}

/** Legacy compatibility exports (v2-backed; never reads unscoped v1). */
export function getStoredClassOverride(): string | null {
  return getScopedClassOverride()?.className ?? null;
}

export function setStoredClassOverride(
  className: string | null,
  ctx?: PortraitScopeContext,
): void {
  if (ctx) {
    setScopedClassOverride(className, ctx);
  } else {
    setScopedClassOverride(null, {});
  }
}
