import localesManifest from "../../data/poe2_client_locales.json";

export type GameLanguageSetting =
  | "auto"
  | "en"
  | "de"
  | "fr"
  | "es"
  | "pt-BR"
  | "ru"
  | "ja"
  | "th"
  | "ko"
  | "zh-TW"
  | "tr"
  | "zh-CN";

export type ClientLocale = Exclude<GameLanguageSetting, "auto">;
export type TradeMarket = "global" | "taiwan" | "tencent" | "none";

export interface LocaleCapabilities {
  headerRecognition: boolean;
  clipboardGrammar: boolean;
  staticFeed: boolean;
  marketSearch: boolean;
  messageEnvelopes: boolean;
  buyoutWhispers: boolean;
  bulkWhispers: boolean;
  systemEvents: boolean;
}

export interface ClientLocaleProfile {
  code: ClientLocale;
  label: string;
  market: TradeMarket;
  provenance: string;
  capabilities: LocaleCapabilities;
  capabilityNote: string | null;
  sentinel: { filterId: string; expectedText: string } | null;
  clipboard: {
    itemClassLabels: string[];
    rarityLabels: string[];
    rarities: Record<"normal" | "magic" | "rare" | "unique" | "gem" | "currency", string[]>;
    itemLevelLabels: string[];
    areaLevelLabels: string[];
    qualityLabels: string[];
    stackSizeLabels: string[];
    socketsLabels: string[];
    levelLabels: string[];
    requiresLabels: string[];
    requirementsHeaders: string[];
    grantsSkillLabels: string[];
    noteLabels: string[];
    radiusLabels: string[];
    limitedToLabels: string[];
    charmSlotsLabels: string[];
    spiritLabels: string[];
    armourLabels: string[];
    evasionLabels: string[];
    energyShieldLabels: string[];
    wardLabels: string[];
    blockLabels: string[];
    physicalDamageLabels: string[];
    elementalDamageLabels: string[];
    fireDamageLabels: string[];
    coldDamageLabels: string[];
    lightningDamageLabels: string[];
    chaosDamageLabels: string[];
    critChanceLabels: string[];
    attacksPerSecondLabels: string[];
    reloadTimeLabels: string[];
    waystoneTierLabels: string[];
    waystoneMonsterLevelLabels: string[];
    waystoneRevivesLabels: string[];
    waystoneItemRarityLabels: string[];
    waystonePackSizeLabels: string[];
    waystoneMonsterRarityLabels: string[];
    waystoneMonsterEffectivenessLabels: string[];
    waystoneDropChanceLabels: string[];
    waystoneMagicMonstersLabels: string[];
    waystoneRareMonstersLabels: string[];
    waystoneMagicPackSizeLabels: string[];
    waystoneDeliriousLabels: string[];
    remainingUsesLabels: string[];
    corruptedLabels: string[];
    twiceCorruptedLabels: string[];
    mirroredLabels: string[];
    cultivatedLabels?: string[];
    mutatedLabels?: string[];
    vaalUniqueLabels?: string[];
    sanctifiedLabels: string[];
    fracturedItemLabels: string[];
    foilUniqueLabels: string[];
    unidentifiedLabels: string[];
    unmodifiableLabels: string[];
    cannotUsePrefix: string;
    prefixModifierLabels: string[];
    suffixModifierLabels: string[];
    implicitModifierLabels: string[];
    enchantModifierLabels: string[];
    corruptedModifierLabels: string[];
    fracturedModifierLabels: string[];
    desecratedModifierLabels: string[];
    uniqueModifierLabels: string[];
    veiledPrefixLabels: string[];
    veiledSuffixLabels: string[];
    unscalableMarkers: string[];
    augmentedTokens: string[];
    groupSuffixes: Record<
      "implicit" | "enchant" | "rune" | "fractured" | "desecrated" | "crafted" | "scourge",
      string[]
    >;
    superiorPrefixes: string[];
    superiorSuffixes: string[];
    exceptionalPrefixes: string[];
    exceptionalSuffixes: string[];
    decimalComma: boolean;
    rangeSeparator: string;
  };
  clientLog: {
    whisperFromPrefixes: string[];
    whisperToPrefixes: string[];
    levelUpSuffix: string;
    levelUpTrailing: string;
    levelUpSpaceAfterClass: boolean;
    zoneEnteredPrefixes: string[];
    playerSlainSuffixes: string[];
    playerSuicideSuffixes: string[];
    playerJoinedSuffixes: string[];
    playerLeftSuffixes: string[];
    uiSceneSentinels: string[];
  };
}

const PROFILES = localesManifest.locales as unknown as ClientLocaleProfile[];
const PROFILE_MAP = new Map<ClientLocale, ClientLocaleProfile>(PROFILES.map((p) => [p.code, p]));

/** Compiled fixed HTTPS origins (locale JSON never supplies URLs). */
const COMPILED_STATIC_ORIGINS: Record<ClientLocale, string | null> = {
  en: "https://www.pathofexile.com",
  de: "https://de.pathofexile.com",
  fr: "https://fr.pathofexile.com",
  es: "https://es.pathofexile.com",
  "pt-BR": "https://br.pathofexile.com",
  ru: "https://ru.pathofexile.com",
  ja: "https://jp.pathofexile.com",
  th: "https://th.pathofexile.com",
  ko: "https://poe.kakaogames.com",
  "zh-TW": "https://pathofexile.tw",
  tr: null,
  "zh-CN": "https://poe.game.qq.com",
};

export interface GameLanguageOption {
  value: GameLanguageSetting;
  label: string;
  capabilityNote: string | null;
  marketSearchSupported: boolean;
}

export const GAME_LANGUAGE_OPTIONS: GameLanguageOption[] = [
  {
    value: "auto",
    label: "Auto-Detect (Recommended)",
    capabilityNote: null,
    marketSearchSupported: true,
  },
  ...PROFILES.map((p) => ({
    value: p.code as GameLanguageSetting,
    label: p.label,
    capabilityNote: p.capabilityNote,
    marketSearchSupported: p.market === "global" && p.capabilities.marketSearch,
  })),
];

export function allLocaleProfiles(): readonly ClientLocaleProfile[] {
  return PROFILES;
}

export function getLocaleProfile(locale: ClientLocale): ClientLocaleProfile {
  return PROFILE_MAP.get(locale) ?? PROFILES[0];
}

export function normalizeGameLanguageSetting(raw?: string | null): GameLanguageSetting {
  const cleaned = (raw ?? "").trim().replace(/_/g, "-").toLowerCase();
  switch (cleaned) {
    case "en":
    case "en-us":
    case "en-gb":
      return "en";
    case "de":
    case "de-de":
      return "de";
    case "fr":
    case "fr-fr":
      return "fr";
    case "es":
    case "es-es":
      return "es";
    case "pt":
    case "pt-br":
    case "br":
      return "pt-BR";
    case "ru":
    case "ru-ru":
      return "ru";
    case "ja":
    case "jp":
    case "ja-jp":
      return "ja";
    case "th":
    case "th-th":
      return "th";
    case "ko":
    case "kr":
    case "ko-kr":
      return "ko";
    case "zh-tw":
    case "tw":
    case "cmn-hant":
    case "zh-hant":
      return "zh-TW";
    case "tr":
    case "tr-tr":
      return "tr";
    case "zh-cn":
    case "cn":
    case "cmn-hans":
    case "zh-hans":
      return "zh-CN";
    default:
      return "auto";
  }
}

export function trade2StaticOriginForLocale(locale: ClientLocale): string | null {
  return COMPILED_STATIC_ORIGINS[locale] ?? null;
}

export function globalTrade2SearchOriginForLocale(locale: ClientLocale): string | null {
  const profile = getLocaleProfile(locale);
  if (profile.market !== "global" || !profile.capabilities.marketSearch) {
    return null;
  }
  return trade2StaticOriginForLocale(locale);
}

export function unsupportedSearchMessage(locale: ClientLocale): string | null {
  if (locale === "tr") {
    return "Price Check can't search Turkish item text yet. Copy the item in English to check its price.";
  }
  if (locale === "zh-TW") {
    return "Traditional Chinese items use the separate Taiwan Trade market. Copy the item in English to search your global league.";
  }
  if (locale === "zh-CN") {
    return "Simplified Chinese items use the separate Tencent Trade market. Copy the item in English to search your global league.";
  }
  const profile = getLocaleProfile(locale);
  if (profile.market === "global" && profile.capabilities.marketSearch) {
    return null;
  }
  return `Price Check can't search ${profile.label} item text yet. Copy the item in English to check its price.`;
}

export function trimUnicodeSpaces(s: string): string {
  return s.replace(/^[\s\u00A0\u202F\uFEFF]+|[\s\u00A0\u202F\uFEFF]+$/g, "");
}

export function splitLocalizedKv(line: string): [string, string] | null {
  const trimmed = trimUnicodeSpaces(line);
  if (!trimmed) return null;
  let idx = -1;
  for (let i = 0; i < trimmed.length; i++) {
    const ch = trimmed[i];
    if (ch === ":" || ch === "：") {
      idx = i;
      break;
    }
  }
  if (idx <= 0) return null;
  const key = trimUnicodeSpaces(trimmed.slice(0, idx));
  const val = trimUnicodeSpaces(trimmed.slice(idx + 1));
  return key ? [key, val] : null;
}

export function labelMatchesAny(candidate: string, labels: readonly string[]): boolean {
  const norm = trimUnicodeSpaces(candidate).normalize("NFC").toLowerCase();
  if (!norm) return false;
  return labels.some((l) => trimUnicodeSpaces(l).normalize("NFC").toLowerCase() === norm);
}

export function canonicalRarityForLocale(
  locale: ClientLocale,
  rawVal: string,
): "Normal" | "Magic" | "Rare" | "Unique" | "Gem" | "Currency" | null {
  const r = getLocaleProfile(locale).clipboard.rarities;
  if (labelMatchesAny(rawVal, r.unique)) return "Unique";
  if (labelMatchesAny(rawVal, r.rare)) return "Rare";
  if (labelMatchesAny(rawVal, r.magic)) return "Magic";
  if (labelMatchesAny(rawVal, r.currency)) return "Currency";
  if (labelMatchesAny(rawVal, r.gem)) return "Gem";
  if (labelMatchesAny(rawVal, r.normal)) return "Normal";
  return null;
}

export function normalizeNumericToken(token: string, decimalComma: boolean): string {
  let out = "";
  for (const ch of token) {
    const code = ch.charCodeAt(0);
    if (code >= 0xff10 && code <= 0xff19) {
      out += String.fromCharCode(0x30 + (code - 0xff10));
    } else if (ch === "−" || ch === "–" || ch === "﹣" || ch === "－") {
      out += "-";
    } else if (ch === "＋") {
      out += "+";
    } else if (ch === "％") {
      out += "%";
    } else if (ch === "．") {
      out += ".";
    } else if (ch === "," && decimalComma) {
      out += ".";
    } else {
      out += ch;
    }
  }
  return out;
}

export type LocaleDetectionResult =
  | {
      kind: "resolved";
      locale: ClientLocale;
      viaOverride: boolean;
      headerClassMatched: boolean;
      headerRarityMatched: boolean;
    }
  | {
      kind: "overrideMismatch";
      expected: ClientLocale;
      detected: ClientLocale;
      message: string;
    }
  | {
      kind: "ambiguousOrMixed";
      message: string;
    }
  | {
      kind: "notAnItem";
    };

export function detectClipboardLocale(
  raw: string,
  setting: GameLanguageSetting = "auto",
): LocaleDetectionResult {
  const normalized = raw
    .replace(/^\uFEFF/, "")
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n");

  const lines = normalized.split("\n");
  const firstSection: string[] = [];
  for (const line of lines) {
    if (line.trim().startsWith("--------")) break;
    const t = trimUnicodeSpaces(line);
    if (t) firstSection.push(t);
  }
  if (firstSection.length === 0) return { kind: "notAnItem" };

  let classLine: [string, string] | null = null;
  let rarityLine: [string, string] | null = null;

  for (const line of firstSection) {
    const kv = splitLocalizedKv(line);
    if (!kv) continue;
    const [k, v] = kv;
    const isClass = PROFILES.some((p) => labelMatchesAny(k, p.clipboard.itemClassLabels));
    const isRarity = PROFILES.some((p) => labelMatchesAny(k, p.clipboard.rarityLabels));
    if (isClass) {
      if (classLine && classLine[1].toLowerCase() !== v.toLowerCase()) {
        return {
          kind: "ambiguousOrMixed",
          message:
            "Copied item contains duplicate conflicting Item Class headers. Copy the item directly from Path of Exile 2.",
        };
      }
      if (!classLine) classLine = [k, v];
    } else if (isRarity) {
      if (rarityLine && rarityLine[1].toLowerCase() !== v.toLowerCase()) {
        return {
          kind: "ambiguousOrMixed",
          message:
            "Copied item contains duplicate conflicting Rarity headers. Copy the item directly from Path of Exile 2.",
        };
      }
      if (!rarityLine) rarityLine = [k, v];
    }
  }

  if (!classLine && !rarityLine) return { kind: "notAnItem" };

  const exactBoth: ClientLocale[] = [];
  const rarityOnly: ClientLocale[] = [];
  const classOnly: ClientLocale[] = [];

  for (const p of PROFILES) {
    const clsOk = Boolean(classLine && labelMatchesAny(classLine[0], p.clipboard.itemClassLabels));
    const rarOk = Boolean(
      rarityLine &&
        labelMatchesAny(rarityLine[0], p.clipboard.rarityLabels) &&
        canonicalRarityForLocale(p.code, rarityLine[1]) !== null,
    );
    if (classLine && rarityLine) {
      if (clsOk && rarOk) exactBoth.push(p.code);
    } else if (rarityLine && rarOk) {
      rarityOnly.push(p.code);
    } else if (classLine && clsOk) {
      classOnly.push(p.code);
    }
  }

  if (classLine && rarityLine && exactBoth.length === 0) {
    return {
      kind: "ambiguousOrMixed",
      message:
        "Copied item has mixed or unrecognized language headers. Copy the complete item directly from Path of Exile 2.",
    };
  }

  if (rarityLine && exactBoth.length === 0 && rarityOnly.length === 0) {
    return {
      kind: "ambiguousOrMixed",
      message:
        "Copied item has an unrecognized Rarity header. Copy the complete item directly from Path of Exile 2.",
    };
  }

  const candidates =
    exactBoth.length > 0 ? exactBoth : rarityOnly.length > 0 ? rarityOnly : classOnly;
  if (candidates.length === 0) return { kind: "notAnItem" };

  let resolved = candidates;
  if (candidates.length > 1) {
    const sepIdx = lines.findIndex((l) => l.trim().startsWith("--------"));
    const restLines =
      sepIdx >= 0
        ? lines
            .slice(sepIdx + 1)
            .map(trimUnicodeSpaces)
            .filter((l) => l && !l.startsWith("--------"))
        : [];
    let bestScore = 0;
    let bestList: ClientLocale[] = [];
    for (const loc of candidates) {
      const cb = getLocaleProfile(loc).clipboard;
      let score = 0;
      for (const l of restLines) {
        const kv = splitLocalizedKv(l);
        if (kv) {
          if (
            labelMatchesAny(kv[0], cb.itemLevelLabels) ||
            labelMatchesAny(kv[0], cb.qualityLabels) ||
            labelMatchesAny(kv[0], cb.socketsLabels) ||
            labelMatchesAny(kv[0], cb.requiresLabels) ||
            labelMatchesAny(kv[0], cb.waystoneTierLabels)
          ) {
            score++;
          }
        } else if (
          labelMatchesAny(l, cb.corruptedLabels) ||
          labelMatchesAny(l, cb.unidentifiedLabels) ||
          labelMatchesAny(l, cb.mirroredLabels)
        ) {
          score++;
        }
      }
      if (score > bestScore) {
        bestScore = score;
        bestList = [loc];
      } else if (score === bestScore) {
        bestList.push(loc);
      }
    }
    if (bestScore > 0) resolved = bestList;
  }

  const normSetting = normalizeGameLanguageSetting(setting);
  if (normSetting !== "auto") {
    if (resolved.includes(normSetting)) {
      return {
        kind: "resolved",
        locale: normSetting,
        viaOverride: true,
        headerClassMatched: Boolean(classLine),
        headerRarityMatched: Boolean(rarityLine),
      };
    }
    const detected = resolved[0];
    return {
      kind: "overrideMismatch",
      expected: normSetting,
      detected,
      message: `Copied item is in ${getLocaleProfile(detected).label}, but Game Language is set to ${getLocaleProfile(normSetting).label}. Switch Game Language to Auto-Detect in Settings.`,
    };
  }

  if (resolved.length === 1) {
    return {
      kind: "resolved",
      locale: resolved[0],
      viaOverride: false,
      headerClassMatched: Boolean(classLine),
      headerRarityMatched: Boolean(rarityLine),
    };
  }

  return {
    kind: "ambiguousOrMixed",
    message:
      "Could not uniquely detect the item's game language. Copy the full item (including Item Class) or select your Game Language in Settings.",
  };
}
