import type { ParsedItemMod } from "@/types/app";
import uniqueIconManifestRaw from "../../data/unique_icon_urls_poe2.json";
import { isAllowedAssetUrl } from "@/lib/assets";
import {
  detectClipboardLocale,
  getLocaleProfile,
  globalTrade2SearchOriginForLocale,
  normalizeGameLanguageSetting,
  normalizeNumericToken,
  unsupportedSearchMessage,
  type ClientLocale,
} from "@/lib/clipboardLocales";
import {
  extractNumbers,
  finalizeUniqueFlavourAfterMatching,
  hasExtraAugmentSockets,
  isNormalBase,
  isTabletUsageMod,
  isVaalOverroll,
  isVaalUniqueName,
  isValueBearingBaseType,
  parseFullPoe2ClipboardText,
  pickMoreSpecificTradeCategory,
  priceCheckRarity,
  rebuildRichMeta,
  relaxedBoundsForMod,
  type TsBaseInfo,
  type TsItemBaseResolver,
} from "@/lib/clipboardParser";
import { applyCouldValueToFiltersTs, scoreItemDev } from "@/lib/modScorer";
import { detectDangerousWaystoneModsLocal } from "@/lib/slice6";
import { isTauriRuntime } from "@/lib/tauri";
import { loadSavedSaleMode } from "@/lib/tradePrefs";
import { isInclusiveExplicitDomain } from "@/lib/tradeStatFamilies";
import { useAppStore } from "@/store/useAppStore";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import type {
  CurrencyRates,
  ParsedPoe2Item,
  PriceCheckFilterState,
  PriceCheckHistoryRecord,
  PriceCheckModFilter,
  PriceCheckSearchRequest,
  PriceCheckSearchResponse,
  PriceCheckStats,
  QuickPriceCheckResult,
  QuickValuation,
  RollTarget,
  StatAlternativeMatch,
  StatMatchProvenance,
  StatOptionEntry,
  StatValueCapability,
  TradeListingRow,
  TradeStaticStatus,
  UnidentifiedUniqueCandidate,
} from "@/types/app";

const DEV_HISTORY_KEY = "exilevault2.price_check_history.v1";

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

// ---------------------------------------------------------------------------
// Public API (Tauri Native + Standalone Vite Dev Preview Live Bridge)
// ---------------------------------------------------------------------------

export async function getTradeStaticStatus(locale: ClientLocale = "en"): Promise<TradeStaticStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeStaticStatus>("trade_get_static_status", { locale });
  }
  const cache = await ensureDevStaticCache(locale);
  return cache.status;
}

export async function syncTradeStaticData(
  force = false,
  locale: ClientLocale = "en",
): Promise<TradeStaticStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeStaticStatus>("trade_sync_static_data", { force, locale });
  }
  const cache = await ensureDevStaticCache(locale, force);
  return cache.status;
}

export async function parsePriceCheckItem(
  league: string,
  rawText: string,
): Promise<QuickPriceCheckResult> {
  const trimmed = rawText?.trim() ?? "";
  if (!trimmed) {
    throw new Error(
      "No item text provided. Hover an item in Path of Exile 2 and press Ctrl+D, or paste item text below.",
    );
  }
  if (isTauriRuntime()) {
    return tauriInvoke<QuickPriceCheckResult>("price_check_parse_item", {
      league,
      rawText: trimmed,
    });
  }
  return devQuickParseAndValue(league, trimmed);
}

export async function executePriceCheckSearch(
  request: PriceCheckSearchRequest,
): Promise<PriceCheckSearchResponse> {
  if (isTauriRuntime()) {
    return tauriInvoke<PriceCheckSearchResponse>("price_check_search", { request });
  }
  return devExecuteLiveSearch(request);
}

export async function cancelPriceCheckSearch(): Promise<void> {
  if (isTauriRuntime()) {
    try {
      await tauriInvoke<void>("price_check_cancel_search");
    } catch {
      // ignore cancel errors if no search is active
    }
    return;
  }
  if (activeDevSearchAbort) {
    activeDevSearchAbort.abort();
    activeDevSearchAbort = null;
  }
}

export async function getTradeRateLimitWait(scope = "trade2:search"): Promise<number> {
  if (isTauriRuntime()) {
    try {
      return await tauriInvoke<number>("trade_get_rate_limit_wait", { scope });
    } catch {
      return 0;
    }
  }
  return 0;
}

export async function listPriceCheckHistory(
  league?: string,
  search?: string,
  limit = 200,
): Promise<PriceCheckHistoryRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<PriceCheckHistoryRecord[]>("price_check_list_history", {
      league: league ?? null,
      search: search ?? null,
      limit,
    });
  }
  const all = loadDevHistory();
  const q = (search ?? "").trim().toLowerCase();
  return all
    .filter((r) => (!league || r.league === league))
    .filter(
      (r) =>
        !q ||
        r.itemName.toLowerCase().includes(q) ||
        r.baseType.toLowerCase().includes(q) ||
        r.rarity.toLowerCase().includes(q),
    )
    .slice(0, limit);
}

export async function deletePriceCheckHistoryEntry(id: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("price_check_delete_history", { id });
    return;
  }
  const next = loadDevHistory().filter((r) => r.id !== id);
  saveDevHistory(next);
}

export async function clearPriceCheckHistory(league?: string): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("price_check_clear_history", { league: league ?? null });
    return;
  }
  if (!league) {
    saveDevHistory([]);
  } else {
    saveDevHistory(loadDevHistory().filter((r) => r.league !== league));
  }
}

export async function copyTextToClipboard(text: string): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("clipboard_write_text", { text });
    return;
  }
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
  }
}

const APPROVED_TRADE2_HOSTS = new Set([
  "www.pathofexile.com",
  "pathofexile.com",
  "de.pathofexile.com",
  "fr.pathofexile.com",
  "es.pathofexile.com",
  "br.pathofexile.com",
  "ru.pathofexile.com",
  "jp.pathofexile.com",
  "th.pathofexile.com",
  "poe.kakaogames.com",
]);

export function validateApprovedTrade2Url(url: string): URL {
  const parsed = new URL(url.trim());
  if (
    parsed.protocol !== "https:" ||
    !APPROVED_TRADE2_HOSTS.has(parsed.hostname.toLowerCase()) ||
    parsed.port !== "" ||
    parsed.username !== "" ||
    parsed.password !== "" ||
    !parsed.pathname.startsWith("/trade2/")
  ) {
    throw new Error("Only official PoE 2 Trade2 HTTPS URLs can be opened.");
  }
  return parsed;
}

export async function openTradeUrlExternal(url: string): Promise<void> {
  const parsed = validateApprovedTrade2Url(url);
  if (isTauriRuntime()) {
    await tauriInvoke("trade_open_url", { url: parsed.toString() });
    return;
  }
  window.open(parsed.toString(), "_blank", "noopener,noreferrer");
}

// ---------------------------------------------------------------------------
// Dev-Only Real Sample Loader (Reads references/sample_items/Samples.txt)
// ---------------------------------------------------------------------------

export interface DevSampleFixture {
  id: string;
  label: string;
  rarity: string;
  rawText: string;
}

const BUILTIN_ARCHETYPE_FIXTURES: DevSampleFixture[] = [
  {
    id: "divine-orb",
    label: "Divine Orb (×40 Stack)",
    rarity: "Currency",
    rawText: [
      "Item Class: Stackable Currency",
      "Rarity: Currency",
      "Divine Orb",
      "--------",
      "Stack Size: 40/20",
      "--------",
      "Randomises the numeric values of the random modifiers on an item",
      "Right click this item then left click a magic, rare or unique item to apply it.",
    ].join("\n"),
  },
  {
    id: "soaring-spear-eval",
    label: "Soaring Spear (2.93 APS)",
    rarity: "Rare",
    rawText: [
      "Item Class: Spears",
      "Rarity: Rare",
      "Golem Edge",
      "Soaring Spear",
      "--------",
      "Quality: +5% (augmented)",
      "Physical Damage: 37-68",
      "Critical Hit Chance: 5.00%",
      "Attacks per Second: 2.93 (augmented)",
      "--------",
      "Requires: Level 70, 41 Str, 115 Dex",
      "--------",
      "Sockets: S S S",
      "--------",
      "Item Level: 81",
      "--------",
      '{ Prefix Modifier "Speedcraft" (Tier: 1) — Speed }',
      "37(35-40)% increased Explicit Speed Modifier magnitudes — Unscalable Value",
      '{ Prefix Modifier "Hybrid" }',
      "14% increased Attack Speed",
      '{ Suffix Modifier "of Celebration" (Tier: 1) — Speed }',
      "32(30-35)% increased Attack Speed",
      '{ Suffix Modifier "of the Glutton" (Tier: 6) — Life }',
      "Gain 11 Life per enemy killed",
      '{ Suffix Modifier "of Augments" }',
      "30% increased effect of Socketed Augment Items — Unscalable Value (crafted)",
      "--------",
      "Twice Corrupted",
    ].join("\n"),
  },
  {
    id: "morior-invictus-eval",
    label: "Morior Invictus (Unique Roll %)",
    rarity: "Unique",
    rawText: [
      "Item Class: Body Armours",
      "Rarity: Unique",
      "Morior Invictus",
      "Grand Regalia",
      "--------",
      "Armour: 1024 (augmented)",
      "Evasion Rating: 942 (augmented)",
      "Energy Shield: 290 (augmented)",
      "--------",
      "Requires: Level 65, 41 Str, 41 Dex, 41 Int",
      "--------",
      "Sockets: S S S S S",
      "--------",
      "Item Level: 84",
      "--------",
      "11(10-20)% of Damage taken Recouped as Life (enchant)",
      "--------",
      "383(300-400)% increased Armour, Evasion and Energy Shield",
      "12(8-12)% increased Global Armour, Evasion and Energy Shield per Socket filled",
      "12(10-13)% to Chaos Resistance per Socket filled",
      "+9(8-10)% to all Elemental Resistances per Socket filled",
      "--------",
      "Twice Corrupted",
    ].join("\n"),
  },
  {
    id: "waystone-t15",
    label: "Waystone (Tier 15 · Deadly)",
    rarity: "Rare",
    rawText: [
      "Item Class: Waystones",
      "Rarity: Rare",
      "Blighted Horizon",
      "Waystone (Tier 15)",
      "--------",
      "Waystone Tier: 15",
      "Revives Available: 2",
      "Item Rarity: +92% (augmented)",
      "Monster Pack Size: +28% (augmented)",
      "Waystone Drop Chance: +210% (augmented)",
      "--------",
      "Item Level: 80",
      "--------",
      "Monster Damage Penetrates 15% Elemental Resistances",
      "-11% maximum Player Resistances",
      "Area has patches of Ignited Ground",
      "Monsters deal 31% of Damage as Extra Fire",
      "Map has 42% increased number of Rare Monsters",
    ].join("\n"),
  },
  {
    id: "magic-charm",
    label: "Dousing Charm (Magic)",
    rarity: "Magic",
    rawText: [
      "Rarity: Magic",
      "Experimenter's Dousing Charm of the Perpetual",
      "--------",
      "Lasts 4.20 Seconds",
      "Consumes 30 of 40 Charges on use",
      "Currently has 40 Charges",
      "--------",
      "Requires: Level 62",
      "--------",
      "Item Level: 79",
      "--------",
      "Used when you become Ignited (implicit)",
      "--------",
      "39% increased Duration",
      "56% increased Charges gained",
    ].join("\n"),
  },
  {
    id: "boots-35ms",
    label: "Storm Stride (35% MS Boots)",
    rarity: "Rare",
    rawText: [
      "Item Class: Boots",
      "Rarity: Rare",
      "Storm Stride",
      "Sekhema Sandals",
      "--------",
      "Energy Shield: 96 (augmented)",
      "--------",
      "Requires: Level 75, 102 Int",
      "--------",
      "Item Level: 82",
      "--------",
      '{ Prefix Modifier "Cheetah\'s" (Tier: 1) — Speed }',
      "35(35-35)% increased Movement Speed",
      '{ Prefix Modifier "Athlete\'s" (Tier: 1) — Life }',
      "+98(90-99) to maximum Life",
      '{ Suffix Modifier "of Bameth" (Tier: 1) — Chaos, Resistance }',
      "+25(23-27)% to Chaos Resistance",
      '{ Suffix Modifier "of the Kiln" (Tier: 2) — Elemental, Fire, Resistance }',
      "+38(35-40)% to Fire Resistance",
      '{ Suffix Modifier "of the Lynx" (Tier: 8) — Vision }',
      "15% increased Light Radius",
    ].join("\n"),
  },
  {
    id: "unidentified-diamond",
    label: "Unidentified Diamond (Unique)",
    rarity: "Unique",
    rawText: [
      "Item Class: Jewels",
      "Rarity: Unique",
      "Diamond",
      "--------",
      "Item Level: 80",
      "--------",
      "Unidentified",
      "--------",
      "Corrupted",
    ].join("\n"),
  },
  {
    id: "unidentified-heavy-belt",
    label: "Unidentified Heavy Belt (Unique)",
    rarity: "Unique",
    rawText: [
      "Item Class: Belts",
      "Rarity: Unique",
      "Heavy Belt",
      "--------",
      "Requires: Level 50",
      "--------",
      "Item Level: 82",
      "--------",
      "+26 to Strength (implicit)",
      "--------",
      "Unidentified",
    ].join("\n"),
  },
  {
    id: "unidentified-sapphire-ring-t5",
    label: "Unidentified Sapphire Ring (Tier 5)",
    rarity: "Rare",
    rawText: [
      "Item Class: Rings",
      "Rarity: Rare",
      "Sapphire Ring (Tier 5)",
      "--------",
      "Item Level: 81",
      "--------",
      "+25% to Cold Resistance (implicit)",
      "--------",
      "Unidentified",
    ].join("\n"),
  },
];

let cachedDevSamples: DevSampleFixture[] | null = null;

export async function loadDevSampleFixtures(): Promise<DevSampleFixture[]> {
  if (cachedDevSamples) return cachedDevSamples;
  const out: DevSampleFixture[] = [...BUILTIN_ARCHETYPE_FIXTURES];
  if (isTauriRuntime()) return out;

  try {
    const resp = await fetch("/ev-dev-sample-items");
    if (resp.ok) {
      const txt = await resp.text();
      const chunks = splitSampleFile(txt);
      // Surface diverse highlights from real Samples.txt (Headhunter, Grim Edge, Morior, Rune Goad, From Nothing, Time-Lost Emerald)
      const preferredNames = [
        "Golem Cowl",
        "Headhunter",
        "Grim Edge",
        "Morior Invictus",
        "Rune Goad",
        "From Nothing",
        "Damnation Hope",
      ];
      for (const chunk of chunks) {
        const parsed = parseFullPoe2ClipboardText(chunk);
        if (!parsed) continue;
        if (preferredNames.includes(parsed.name)) {
          out.push({
            id: `sample-${parsed.name.toLowerCase().replace(/\s+/g, "-")}`,
            label: `${parsed.name} (${parsed.baseType})`,
            rarity: parsed.rarity,
            rawText: chunk.trim(),
          });
        }
      }
    }
  } catch {
    // Ignore if unavailable outside Vite dev server
  }
  cachedDevSamples = out;
  return out;
}

function splitSampleFile(raw: string): string[] {
  const norm = raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  const out: string[] = [];
  let cur = "";
  for (const line of norm.split("\n")) {
    if (line.trim().startsWith("Rarity:") && cur.trim()) {
      out.push(cur.trim());
      cur = "";
    }
    if (line.trim() || cur) {
      cur += `${line}\n`;
    }
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

// ---------------------------------------------------------------------------
// Browser Dev Preview Live Trade2 Engine (Uses Cached /ev-dev-trade-static)
// ---------------------------------------------------------------------------

export const HEADHUNTER_STEALING_ENCHANT_IDS = [
  "enchant.stat_1030618737",
  "enchant.stat_507999380",
  "enchant.stat_4029996157",
  "enchant.stat_1263439668",
  "enchant.stat_3139889462",
] as const;

const HEADHUNTER_STEALING_ENCHANT_SET = new Set<string>(HEADHUNTER_STEALING_ENCHANT_IDS);
const MAX_CATALOG_JOIN_LINES = 32;
const MAX_CATALOG_JOIN_BYTES = 8 * 1024;
const MAX_TEXT_CAPTURE_CHARS = 160;
const UTF8_ENCODER = new TextEncoder();

export function isHeadhunterStealingEnchantId(id: string | null | undefined): boolean {
  return Boolean(id && HEADHUNTER_STEALING_ENCHANT_SET.has(id.trim()));
}

export function isInternalDntStatText(text: string): boolean {
  const t = text.trim();
  if (!t) return false;
  return /\bDNT\b/i.test(t) || /^DNT[-_:\s]/i.test(t);
}

/**
 * Normalizes balanced PoE 2 bracket markup (`[Key|Display]` -> `Display`, `[Display]` -> `Display`)
 * in copied/listing text only. Returns `null` on unbalanced or malformed brackets so corrupted
 * markup is rejected rather than silently accepted.
 */
export function normalizePoe2BracketMarkup(raw: string): string | null {
  let out = "";
  let i = 0;
  while (i < raw.length) {
    const ch = raw[i];
    if (ch === "]") return null;
    if (ch === "[") {
      const close = raw.indexOf("]", i + 1);
      if (close < 0) return null;
      const inner = raw.slice(i + 1, close);
      if (inner.includes("[")) return null;
      const pipe = inner.lastIndexOf("|");
      const display = (pipe >= 0 ? inner.slice(pipe + 1) : inner).trim();
      if (!display) return null;
      out += display;
      i = close + 1;
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

export interface DevCompiledStat {
  id: string;
  group: string;
  text: string;
  scope: string;
  placeholderSlots: boolean[];
  literalNumbers: [number, number][];
  isSingleNumericRange: boolean;
  valueCapability: StatValueCapability;
  options: StatOptionEntry[];
  isTextCapture: boolean;
}

export interface DevTextCaptureTemplate {
  stat: DevCompiledStat;
  group: string;
  prefixLower: string;
  suffixLower: string;
}

export interface DevStatsIndex {
  statsByGroupSkel: Map<string, DevCompiledStat[]>;
  statsByGroupCollapsed: Map<string, DevCompiledStat[]>;
  statsById: Map<string, DevCompiledStat[]>;
  textCaptureTemplates: DevTextCaptureTemplate[];
  knownStatIds: Set<string>;
  maxLineSpan: number;
  statCount: number;
}

interface DevStaticCache {
  status: TradeStaticStatus;
  locale: ClientLocale;
  isComplete: boolean;
  statsIndex: DevStatsIndex;
  statsByGroupSkel: Map<string, DevCompiledStat[]>;
  statsByGroupCollapsed: Map<string, DevCompiledStat[]>;
  knownStatIds: Set<string>;
  resolver: TsItemBaseResolver;
  uniquesByKey: Map<string, { name: string; baseType: string; tradeCategory: string; disc?: string | null }>;
  uniquesByBase: Map<string, { name: string; baseType: string; tradeCategory: string; disc?: string | null }[]>;
  uniquesByBaseWithLegacy: Map<
    string,
    { name: string; baseType: string; tradeCategory: string; disc?: string | null }[]
  >;
  mapFilterIds: Set<string>;
  miscFilterIds: Set<string>;
}

export function getDevCachedStatsIndex(locale: ClientLocale = "en"): DevStatsIndex | null {
  return lastValidDevStaticCache.get(locale)?.statsIndex ?? null;
}

function collapseWsLowerTs(raw: string): string {
  return raw.replace(/\s+/g, " ").trim().toLowerCase();
}

export function compileDevStatsIndex(statsJson: {
  result?: {
    id: string;
    entries: {
      id: string;
      text: string;
      option?: { options?: { id: string | number; text: string }[] };
    }[];
  }[];
}): DevStatsIndex {
  const statsByGroupSkel = new Map<string, DevCompiledStat[]>();
  const statsByGroupCollapsed = new Map<string, DevCompiledStat[]>();
  const statsById = new Map<string, DevCompiledStat[]>();
  const textCaptureTemplates: DevTextCaptureTemplate[] = [];
  const knownStatIds = new Set<string>();
  let maxLineSpan = 1;
  let statCount = 0;

  for (const grp of statsJson.result ?? []) {
    const gId = grp.id === "augment" ? "rune" : grp.id.toLowerCase();
    for (const e of grp.entries ?? []) {
      const id = (e.id ?? "").trim();
      if (id) knownStatIds.add(id);
      const rawText = (e.text ?? "").replace(/\r\n/g, "\n").replace(/\r/g, "\n").trim();
      const { clean, scope } = splitScope(stripUnscalableText(rawText));
      const compiled = compileDevTemplateSkeleton(clean);
      if (!compiled.skeleton) continue;

      const lineCount = Math.max(1, Math.min(MAX_CATALOG_JOIN_LINES, clean.split("\n").length));
      if (lineCount > maxLineSpan) maxLineSpan = lineCount;

      const options: StatOptionEntry[] = (e.option?.options ?? [])
        .filter((o) => o && (typeof o.id === "string" || typeof o.id === "number") && typeof o.text === "string")
        .map((o) => ({ id: o.id, text: o.text }));
      const hashCount = (clean.match(/#/g) ?? []).length;
      const isTextCapture = isHeadhunterStealingEnchantId(id) && hashCount === 1;
      const placeholderCount = compiled.placeholderSlots.filter(Boolean).length;
      const valueCapability: StatValueCapability = isTextCapture
        ? "presenceOnly"
        : options.length > 0
          ? placeholderCount > 1
            ? "numericAndOption"
            : "optionOnly"
          : placeholderCount > 0
            ? "numeric"
            : "presenceOnly";

      const entry: DevCompiledStat = {
        id,
        group: gId,
        text: rawText,
        scope,
        placeholderSlots: compiled.placeholderSlots,
        literalNumbers: compiled.literalNumbers,
        isSingleNumericRange: compiled.isSingleNumericRange,
        valueCapability,
        options,
        isTextCapture,
      };
      const idArr = statsById.get(id) ?? [];
      idArr.push(entry);
      statsById.set(id, idArr);

      if (isTextCapture) {
        const hashPos = clean.indexOf("#");
        if (hashPos >= 0) {
          const prefixLower = collapseWsLowerTs(clean.slice(0, hashPos));
          const suffixLower = collapseWsLowerTs(clean.slice(hashPos + 1));
          if (prefixLower && suffixLower) {
            textCaptureTemplates.push({
              stat: entry,
              group: gId,
              prefixLower,
              suffixLower,
            });
          }
        }
      } else {
        const key = `${gId}::${compiled.skeleton}`;
        const arr = statsByGroupSkel.get(key) ?? [];
        arr.push(entry);
        statsByGroupSkel.set(key, arr);

        const collapsedKey = `${gId}::${compiled.skeleton.replace(/\n/g, " ")}`;
        const cArr = statsByGroupCollapsed.get(collapsedKey) ?? [];
        cArr.push(entry);
        statsByGroupCollapsed.set(collapsedKey, cArr);
      }

      statCount += 1;
    }
  }
  return {
    statsByGroupSkel,
    statsByGroupCollapsed,
    statsById,
    textCaptureTemplates,
    knownStatIds,
    maxLineSpan,
    statCount,
  };
}

export function resolveDevPseudoById(index: DevStatsIndex, id: string): string | null {
  const entries = index.statsById.get(id.trim());
  if (!entries) return null;
  const hit = entries.find((s) => s.group === "pseudo");
  return hit ? hit.text : null;
}

export function isDevStatSupportedForWeightedScore(index: DevStatsIndex, statId: string): boolean {
  const entries = index.statsById.get(statId.trim());
  if (!entries) return false;
  return entries.some((stat) => {
    if (
      stat.group === "pseudo" ||
      stat.isTextCapture ||
      stat.valueCapability === "presenceOnly" ||
      stat.valueCapability === "optionOnly"
    ) {
      return false;
    }
    const placeholderCount = stat.placeholderSlots.filter(Boolean).length;
    return placeholderCount === 1 || stat.isSingleNumericRange;
  });
}

export function extractDevScalarForStatId(
  index: DevStatsIndex,
  statId: string,
  modText: string,
  decimalComma = false,
): number | null {
  const entries = index.statsById.get(statId.trim());
  if (!entries || entries.length === 0) return null;
  const unbracketed = normalizePoe2BracketMarkup(modText);
  if (unbracketed === null) return null;
  const cleanMod = stripUnscalableText(unbracketed);
  const skel = canonicalModSkeleton(cleanMod, decimalComma);
  if (!skel) return null;
  const collapsed = skel.replace(/\n/g, " ");
  const rawVals = extractNumbers(cleanMod, decimalComma);

  for (const stat of entries) {
    if (
      stat.group === "pseudo" ||
      stat.isTextCapture ||
      stat.valueCapability === "presenceOnly" ||
      stat.valueCapability === "optionOnly"
    ) {
      return null;
    }
    const { clean: statClean } = splitScope(stripUnscalableText(stat.text));
    const statSkel = compileDevTemplateSkeleton(statClean).skeleton;
    const statCollapsed = statSkel.replace(/\n/g, " ");

    let matchedNegated: boolean | null = null;
    if (statSkel === skel || statCollapsed === collapsed) {
      matchedNegated = false;
    } else if (
      singularPluralVariantsTs(skel).some(
        (v) => v === statSkel || v.replace(/\n/g, " ") === statCollapsed,
      )
    ) {
      matchedNegated = false;
    } else {
      const flipped = flipPolarity(skel);
      if (
        flipped &&
        (flipped === statSkel ||
          flipped.replace(/\n/g, " ") === statCollapsed ||
          singularPluralVariantsTs(flipped).some(
            (v) => v === statSkel || v.replace(/\n/g, " ") === statCollapsed,
          ))
      ) {
        matchedNegated = true;
      }
    }

    if (matchedNegated === null) continue;
    if (!literalNumbersMatchDev(stat, rawVals)) continue;
    const placeholderVals: number[] = [];
    stat.placeholderSlots.forEach((isPlaceholder, idx) => {
      if (isPlaceholder && idx < rawVals.length) placeholderVals.push(rawVals[idx]);
    });
    const { primary } = finalizeMatchedValuesStrictTs(
      placeholderVals,
      stat.isSingleNumericRange,
      matchedNegated,
    );
    return primary;
  }
  return null;
}

const devStaticPromises = new Map<ClientLocale, Promise<DevStaticCache>>();
const lastValidDevStaticCache = new Map<ClientLocale, DevStaticCache>();

function hasNonLatinLocaleScript(locale: ClientLocale, text: string): boolean {
  if (locale === "ja") return /[\u3040-\u30FF\u4E00-\u9FFF]/.test(text);
  if (locale === "ko") return /[\uAC00-\uD7AF\u1100-\u11FF]/.test(text);
  if (locale === "ru") return /[\u0400-\u04FF]/.test(text);
  if (locale === "th") return /[\u0E00-\u0E7F]/.test(text);
  if (locale === "zh-TW" || locale === "zh-CN") return /[\u4E00-\u9FFF]/.test(text);
  return true;
}

function validateDevStatsLocaleEvidence(
  locale: ClientLocale,
  statsJson: { result?: { id: string; entries: { id: string; text: string }[] }[] },
): boolean {
  const groups = new Set(
    (statsJson.result ?? []).map((g) => {
      const id = g.id.trim().toLowerCase();
      return id === "augment" ? "rune" : id;
    }),
  );
  if (!groups.has("explicit") || !groups.has("implicit") || !groups.has("enchant")) {
    return false;
  }
  if (locale === "en") return true;

  const englishCanonical = new Map<string, string>([
    ["explicit.stat_3299347043", "+# to maximum life"],
    ["explicit.stat_1050105434", "+# to maximum mana"],
    ["explicit.stat_3372524247", "+#% to fire resistance"],
    ["explicit.stat_4220027924", "+#% to cold resistance"],
    ["explicit.stat_1671376347", "+#% to lightning resistance"],
    ["explicit.stat_2901986750", "+#% to all elemental resistances"],
    ["explicit.stat_2250533757", "#% increased movement speed"],
    ["explicit.stat_3695891184", "+# to level of all skill gems"],
    ["explicit.stat_1379411836", "+# to all attributes"],
  ]);

  let checked = 0;
  let enHits = 0;
  let phraseHits = 0;
  let scriptHits = 0;
  let total = 0;
  for (const grp of statsJson.result ?? []) {
    for (const e of grp.entries ?? []) {
      total += 1;
      const t = (e.text ?? "").trim();
      const low = t.toLowerCase();
      if (hasNonLatinLocaleScript(locale, t)) scriptHits += 1;
      const expectedEn = englishCanonical.get((e.id ?? "").trim());
      if (expectedEn) {
        checked += 1;
        if (low === expectedEn) enHits += 1;
      }
      if (
        low.includes("increased movement speed") ||
        low.includes("to maximum life") ||
        low.includes("to fire resistance") ||
        low.includes("to all elemental resistances")
      ) {
        phraseHits += 1;
      }
    }
  }
  if (total === 0) return false;
  if (["ja", "ko", "ru", "th", "zh-TW", "zh-CN"].includes(locale) && scriptHits === 0) {
    return false;
  }
  if ((checked > 0 && enHits * 2 >= checked) || (phraseHits >= 2 && phraseHits * 4 >= Math.min(total, 20))) {
    return false;
  }
  return true;
}

function validateDevItemsLocaleEvidence(
  locale: ClientLocale,
  itemsJson: {
    result?: {
      id: string;
      label: string;
      entries: { type: string; name?: string; disc?: string; flags?: { unique?: boolean } }[];
    }[];
  },
): boolean {
  if ((itemsJson.result ?? []).length === 0) return false;
  if (locale === "en") return true;
  const enGroups = new Set([
    "accessories",
    "armour",
    "weapons",
    "flasks",
    "jewels",
    "maps",
    "gems",
    "currency",
  ]);
  const enBases = new Set([
    "heavy belt",
    "breach ring",
    "gold ring",
    "stellar amulet",
    "waystone (tier 15)",
    "divine orb",
    "exalted orb",
    "diamond",
  ]);
  let enGroupHits = 0;
  let nonEmptyGroups = 0;
  let enBaseHits = 0;
  let scriptHits = 0;
  for (const grp of itemsJson.result ?? []) {
    const lbl = (grp.label ?? "").trim();
    if (lbl) {
      nonEmptyGroups += 1;
      if (enGroups.has(lbl.toLowerCase())) enGroupHits += 1;
      if (hasNonLatinLocaleScript(locale, lbl)) scriptHits += 1;
    }
    for (const e of grp.entries ?? []) {
      const t = (e.type ?? "").trim();
      if (enBases.has(t.toLowerCase())) enBaseHits += 1;
      if (hasNonLatinLocaleScript(locale, t) || (e.name && hasNonLatinLocaleScript(locale, e.name))) {
        scriptHits += 1;
      }
    }
  }
  if (["ja", "ko", "ru", "th", "zh-TW", "zh-CN"].includes(locale) && scriptHits === 0) {
    return false;
  }
  if ((nonEmptyGroups >= 2 && enGroupHits * 2 >= nonEmptyGroups) || enBaseHits >= 2) {
    return false;
  }
  return true;
}

function ensureDevStaticCache(locale: ClientLocale = "en", force = false): Promise<DevStaticCache> {
  if (!force) {
    const existing = devStaticPromises.get(locale);
    if (existing) return existing;
  } else {
    devStaticPromises.delete(locale);
  }
  const promise = (async () => {
    const baseByLower = new Map<string, TsBaseInfo>();
    const uniquesByKey = new Map<
      string,
      { name: string; baseType: string; tradeCategory: string; disc?: string | null }
    >();
    const uniquesByNameAll = new Map<
      string,
      { name: string; baseType: string; tradeCategory: string; disc?: string | null }[]
    >();
    const uniquesByBase = new Map<
      string,
      { name: string; baseType: string; tradeCategory: string; disc?: string | null }[]
    >();
    const uniquesByBaseWithLegacy = new Map<
      string,
      { name: string; baseType: string; tradeCategory: string; disc?: string | null }[]
    >();
    const seenUniquePairs = new Set<string>();
    const seenUniquePairsAll = new Set<string>();
    const mapFilterIds = new Set<string>();
    const miscFilterIds = new Set<string>();

    const q = `?locale=${encodeURIComponent(locale)}${force ? "&force=1" : ""}`;
    const [statsResp, itemsResp, filtersResp] = await Promise.all([
      fetch(`/ev-dev-trade-static/stats${q}`),
      fetch(`/ev-dev-trade-static/items${q}`),
      fetch(`/ev-dev-trade-static/filters${q}`),
    ]);
    if (!statsResp.ok || !itemsResp.ok || !filtersResp.ok) {
      throw new Error(`Incomplete trade static catalog for '${locale}'.`);
    }

    const [statsJson, itemsJson, filtersJson] = (await Promise.all([
      statsResp.json(),
      itemsResp.json(),
      filtersResp.json(),
    ])) as [
      { result?: { id: string; entries: { id: string; text: string }[] }[] },
      {
        result?: {
          id: string;
          label: string;
          entries: { type: string; name?: string; disc?: string; flags?: { unique?: boolean } }[];
        }[];
      },
      { result?: { id: string; filters?: { id: string; text?: string }[] }[] },
    ];

    const filterGroups = new Set((filtersJson.result ?? []).map((g) => g.id));
    const sentinel = getLocaleProfile(locale).sentinel;
    let sentinelMatched = !sentinel;
    for (const grp of filtersJson.result ?? []) {
      for (const f of grp.filters ?? []) {
        if (grp.id === "map_filters") mapFilterIds.add(f.id);
        if (grp.id === "misc_filters") miscFilterIds.add(f.id);
        if (
          sentinel &&
          f.id === sentinel.filterId &&
          (f.text ?? "").trim().toLowerCase() === sentinel.expectedText.trim().toLowerCase()
        ) {
          sentinelMatched = true;
        }
      }
    }
    if (
      !sentinelMatched ||
      !filterGroups.has("type_filters") ||
      !filterGroups.has("misc_filters") ||
      !filterGroups.has("trade_filters") ||
      !validateDevStatsLocaleEvidence(locale, statsJson) ||
      !validateDevItemsLocaleEvidence(locale, itemsJson)
    ) {
      throw new Error(`Trade static catalog validation failed for '${locale}'.`);
    }

    const compiledIdx = compileDevStatsIndex(statsJson);
    const { statsByGroupSkel, statsByGroupCollapsed, knownStatIds, statCount } = compiledIdx;
    if (statCount === 0) {
      throw new Error(`Trade static stats feed for '${locale}' was empty.`);
    }

    for (const grp of itemsJson.result ?? []) {
      const gid = grp.id.toLowerCase();
      for (const e of grp.entries ?? []) {
        const base = (e.type ?? "").trim();
        if (!base) continue;
        const low = base.toLowerCase();
        const tc = refineCategory(gid, base);
        const disc = typeof e.disc === "string" && e.disc.trim() ? e.disc.trim() : null;
        const isLegacy = disc?.toLowerCase() === "legacy";
        if (e.flags?.unique && e.name) {
          const uName = e.name.trim();
          if (!uName || uName.toUpperCase() === "INCOMPLETE") continue;
          const uLow = uName.toLowerCase();
          const pairKey = `${uLow}::${low}`;
          const pairDiscKey = `${uLow}::${low}::${(disc ?? "").toLowerCase()}`;
          const info = {
            name: uName,
            baseType: base,
            tradeCategory: tc,
            disc,
          };
          const prevPair = uniquesByKey.get(pairKey);
          if (!prevPair || (prevPair.disc?.toLowerCase() === "legacy" && !isLegacy)) {
            uniquesByKey.set(pairKey, info);
          }
          if (!isLegacy) {
            const nArr = uniquesByNameAll.get(uLow) ?? [];
            if (!nArr.some((x) => x.baseType.toLowerCase() === low && x.disc === disc)) {
              nArr.push(info);
              uniquesByNameAll.set(uLow, nArr);
            }
            if (!seenUniquePairs.has(pairDiscKey)) {
              seenUniquePairs.add(pairDiscKey);
              const arr = uniquesByBase.get(low) ?? [];
              arr.push(info);
              uniquesByBase.set(low, arr);
            }
          }
          if (!seenUniquePairsAll.has(pairDiscKey)) {
            seenUniquePairsAll.add(pairDiscKey);
            const arr = uniquesByBaseWithLegacy.get(low) ?? [];
            arr.push(info);
            uniquesByBaseWithLegacy.set(low, arr);
          }
        } else if (!baseByLower.has(low)) {
          baseByLower.set(low, {
            baseType: base,
            itemClass: itemClassFromTradeCat(tc) || grp.label || gid,
            tradeCategory: tc,
            uiCategory: grp.label || "Other",
          });
        }
      }
    }
    for (const [uLow, list] of uniquesByNameAll.entries()) {
      if (list.length === 1 && !uniquesByKey.has(uLow)) {
        uniquesByKey.set(uLow, list[0]);
      }
    }
    if (baseByLower.size === 0 && uniquesByKey.size === 0) {
      throw new Error(`Trade static items feed for '${locale}' was empty.`);
    }

    for (const list of uniquesByBase.values()) {
      list.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    }
    for (const list of uniquesByBaseWithLegacy.values()) {
      list.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    }

    const sortedBases = [...baseByLower.entries()].sort((a, b) => b[0].length - a[0].length);
    const resolver: TsItemBaseResolver = {
      resolveBase: (baseType) => baseByLower.get(baseType.trim().toLowerCase()) ?? null,
      extractMagicBase: (fullName) => {
        const low = fullName.trim().toLowerCase();
        const exact = baseByLower.get(low);
        if (exact) return exact;
        for (const [k, info] of sortedBases) {
          const nonSpaced = /[\u0E00-\u0E7F\u3040-\u30FF\u4E00-\u9FFF\uAC00-\uD7AF]/.test(k);
          if ((!nonSpaced && k.length < 3) || k.length < 2) continue;
          const idx = low.indexOf(k);
          if (idx >= 0) {
            const leftCh = idx > 0 ? low[idx - 1] : "";
            const end = idx + k.length;
            const rightCh = end < low.length ? low[end] : "";
            const leftOk = !leftCh || (nonSpaced ? !/[a-z0-9]/i.test(leftCh) : !/[\p{L}\p{N}]/u.test(leftCh));
            const rightOk = !rightCh || (nonSpaced ? !/[a-z0-9]/i.test(rightCh) : !/[\p{L}\p{N}]/u.test(rightCh));
            if (leftOk && rightOk) return info;
          }
        }
        return null;
      },
    };

    const nowSec = Math.floor(Date.now() / 1000);
    const built: DevStaticCache = {
      locale,
      isComplete: true,
      status: {
        statsLoaded: statCount > 0,
        itemsLoaded: baseByLower.size > 0,
        statCount,
        baseTypeCount: baseByLower.size,
        uniqueCount: uniquesByKey.size,
        statsFetchedAt: statCount > 0 ? nowSec : null,
        itemsFetchedAt: baseByLower.size > 0 ? nowSec : null,
      },
      statsIndex: compiledIdx,
      statsByGroupSkel,
      statsByGroupCollapsed,
      knownStatIds,
      resolver,
      uniquesByKey,
      uniquesByBase,
      uniquesByBaseWithLegacy,
      mapFilterIds,
      miscFilterIds,
    };
    lastValidDevStaticCache.set(locale, built);
    return built;
  })().catch((err) => {
    // Clear failed flight immediately so partial/failed promises never persist!
    if (devStaticPromises.get(locale) === promise) {
      devStaticPromises.delete(locale);
    }
    const fallback = lastValidDevStaticCache.get(locale);
    if (fallback) return fallback;
    throw err;
  });
  devStaticPromises.set(locale, promise);
  return promise;
}

interface UniqueIconManifestEntry {
  name: string;
  baseType: string;
  disc?: string | null;
  urls: string[];
  provenance?: string;
}

const UNIQUE_ICON_MAX_URLS_PER_PAIR = 3;

export function normalizeUniqueLookupKey(raw: string): string {
  return raw
    .normalize("NFC")
    .replace(/[\u2018\u2019\u02BC`]/g, "'")
    .replace(/[\u2010-\u2015]/g, "-")
    .replace(/[\u00A0\u202F\uFEFF\s]+/g, " ")
    .trim()
    .toLowerCase();
}

export function reviewedBaseArtAlias(normBase: string): string | null {
  if (normBase.startsWith("runemastered ")) return normBase.slice("runemastered ".length);
  if (normBase.startsWith("runeforged ")) return normBase.slice("runeforged ".length);
  if (normBase === "threaded shoes") return "velour shoes";
  if (normBase === "knight armour") return "vagabond armour";
  if (normBase.endsWith(" tablet") && !normBase.includes("precursor")) {
    return `${normBase.slice(0, -" tablet".length)} precursor tablet`;
  }
  return null;
}

export function pinnedVariantIconUrls(normName: string, normBase: string): readonly string[] | null {
  if (normName === "grand spectrum") {
    if (normBase === "ruby") {
      return ["https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/GrandSpectrum_Ruby.webp"];
    }
    if (normBase === "sapphire") {
      return ["https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/GrandSpectrum_Sapphire.webp"];
    }
    if (normBase === "emerald") {
      return ["https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/GrandSpectrum_Emerald.webp"];
    }
  }
  return null;
}

export function isInconsistentUpstreamIcon(normName: string, normBase: string, url: string): boolean {
  if (normName === "grand spectrum") {
    const low = url.toLowerCase();
    if (normBase === "ruby" && (low.includes("emerald") || low.includes("sapphire"))) return true;
    if (normBase === "sapphire" && (low.includes("emerald") || low.includes("ruby"))) return true;
    if (normBase === "emerald" && (low.includes("ruby") || low.includes("sapphire"))) return true;
  }
  return false;
}

export function validateUniqueIconUrl(raw: string | null | undefined): string | null {
  if (!raw) return null;
  let cleaned = raw.trim();
  if (!cleaned) return null;
  if (cleaned.startsWith("//")) cleaned = `https:${cleaned}`;
  else if (cleaned.startsWith("/")) cleaned = `https://web.poecdn.com${cleaned}`;
  cleaned = cleaned.replace("web.poecdn.com//gen/image/", "web.poecdn.com/gen/image/");
  return isAllowedAssetUrl(cleaned) ? cleaned : null;
}

interface CompiledUniqueManifest {
  byExact: Map<string, string[]>;
  byPair: Map<string, string[]>;
  byUnambiguousName: Map<string, string[]>;
}

let compiledManifestCache: CompiledUniqueManifest | null = null;

function getUniqueIconManifest(): CompiledUniqueManifest {
  if (compiledManifestCache) return compiledManifestCache;
  const byExact = new Map<string, string[]>();
  const byPair = new Map<string, string[]>();
  const byNameSets = new Map<string, Set<string>>();
  const byNameFirst = new Map<string, string[]>();

  const entries = ((uniqueIconManifestRaw as { entries?: UniqueIconManifestEntry[] }).entries ?? []);
  for (const entry of entries) {
    const nk = normalizeUniqueLookupKey(entry.name);
    const bk = normalizeUniqueLookupKey(entry.baseType);
    const dk = entry.disc ? normalizeUniqueLookupKey(entry.disc) : "";
    if (!nk || !bk) continue;
    const validUrls = (entry.urls ?? [])
      .map((u) => validateUniqueIconUrl(u))
      .filter((u): u is string => Boolean(u) && !isInconsistentUpstreamIcon(nk, bk, u!));
    if (validUrls.length === 0) continue;

    byExact.set(`${nk}::${bk}::${dk}`, validUrls);
    const pairKey = `${nk}::${bk}`;
    if (!dk || !byPair.has(pairKey)) {
      byPair.set(pairKey, validUrls);
    }
    const set = byNameSets.get(nk) ?? new Set<string>();
    set.add(validUrls[0]);
    byNameSets.set(nk, set);
    if (!byNameFirst.has(nk)) byNameFirst.set(nk, validUrls);
  }

  const byUnambiguousName = new Map<string, string[]>();
  for (const [nk, set] of byNameSets.entries()) {
    if (set.size === 1) {
      const urls = byNameFirst.get(nk);
      if (urls) byUnambiguousName.set(nk, urls);
    }
  }

  compiledManifestCache = { byExact, byPair, byUnambiguousName };
  return compiledManifestCache;
}

export function lookupManifestIconUrls(
  name: string,
  baseType: string,
  disc?: string | null,
): string[] {
  const idx = getUniqueIconManifest();
  const nk = normalizeUniqueLookupKey(name);
  const bk = normalizeUniqueLookupKey(baseType);
  const dk = disc ? normalizeUniqueLookupKey(disc) : "";

  const out: string[] = [];
  const push = (u: string | null | undefined) => {
    const valid = validateUniqueIconUrl(u);
    if (valid && out.length < UNIQUE_ICON_MAX_URLS_PER_PAIR && !out.includes(valid)) {
      out.push(valid);
    }
  };

  const pinned = pinnedVariantIconUrls(nk, bk);
  if (pinned) {
    for (const u of pinned) push(u);
  }
  for (const u of idx.byExact.get(`${nk}::${bk}::${dk}`) ?? []) push(u);
  for (const u of idx.byPair.get(`${nk}::${bk}`) ?? []) push(u);
  if (out.length === 0) {
    const alias = reviewedBaseArtAlias(bk);
    if (alias) {
      for (const u of idx.byPair.get(`${nk}::${alias}`) ?? []) push(u);
    }
  }
  if (out.length === 0 && !pinned) {
    for (const u of idx.byUnambiguousName.get(nk) ?? []) push(u);
  }
  return out;
}

export interface DevScoutUniqueRow {
  name: string;
  baseType: string;
  iconUrl: string;
  priceExalt: number | null;
}

const devScoutCategoryCache = new Map<
  string,
  { fetchedAt: number; items: DevScoutUniqueRow[]; complete: boolean }
>();

function inferDevScoutCategory(tradeCategory: string | null | undefined, itemClass: string): string | null {
  const tc = (tradeCategory ?? "").toLowerCase();
  const cls = itemClass.toLowerCase();
  if (tc === "jewel" || cls.includes("jewel")) return "jewel";
  if (tc.startsWith("accessory") || cls.includes("ring") || cls.includes("amulet") || cls.includes("belt")) {
    return "accessory";
  }
  if (
    tc.startsWith("armour") ||
    cls.includes("armour") ||
    cls.includes("helmet") ||
    cls.includes("boot") ||
    cls.includes("glove") ||
    cls.includes("shield") ||
    cls.includes("buckler") ||
    cls.includes("focus") ||
    cls.includes("foci") ||
    cls.includes("quiver")
  ) {
    return "armour";
  }
  if (
    tc.startsWith("weapon") ||
    cls.includes("bow") ||
    cls.includes("spear") ||
    cls.includes("wand") ||
    cls.includes("staff") ||
    cls.includes("sceptre") ||
    cls.includes("sword") ||
    cls.includes("dagger") ||
    cls.includes("mace") ||
    cls.includes("axe") ||
    cls.includes("claw") ||
    cls.includes("flail") ||
    cls.includes("crossbow") ||
    cls.includes("quarterstaff") ||
    cls.includes("trap")
  ) {
    return "weapon";
  }
  if (tc.startsWith("flask") || cls.includes("flask") || cls.includes("charm")) return "flask";
  if (tc.startsWith("map") || cls.includes("waystone") || cls.includes("tablet")) return "map";
  if (tc.startsWith("sanctum") || cls.includes("relic")) return "sanctum";
  return null;
}

export async function fetchDevScoutCategoryAllPages(
  league: string,
  category: string | null,
  fetchFn: typeof fetch = fetch,
  deadlineMs = 10_000,
): Promise<{ items: DevScoutUniqueRow[]; complete: boolean }> {
  if (!category) return { items: [], complete: true };
  const cacheKey = `${league.toLowerCase()}::${category}`;
  const hit = devScoutCategoryCache.get(cacheKey);
  if (hit && hit.complete && Date.now() - hit.fetchedAt < 60 * 60 * 1000 && fetchFn === fetch) {
    return { items: hit.items, complete: true };
  }

  const MAX_PAGES = 50;
  const items: DevScoutUniqueRow[] = [];
  const seenPageFingerprints = new Set<string>();
  let totalPages = 1;
  let complete = true;
  const encLeague = encodeURIComponent(league);

  for (let page = 1; page <= Math.min(totalPages, MAX_PAGES); page++) {
    const ctrl = new AbortController();
    const timer =
      typeof setTimeout === "function" ? setTimeout(() => ctrl.abort(), deadlineMs) : null;
    try {
      const resp = await fetchFn(
        `/ev-proxy/poe2scout/poe2/Leagues/${encLeague}/Uniques/ByCategory?category=${encodeURIComponent(category)}&page=${page}&perPage=100&referenceCurrency=exalted`,
        { signal: ctrl.signal },
      );
      if (!resp.ok) {
        complete = false;
        break;
      }
      const data = (await resp.json()) as {
        Pages?: number;
        pages?: number;
        Items?: Record<string, unknown>[];
        items?: Record<string, unknown>[];
      };
      const declaredPages = Number(data.Pages ?? data.pages ?? 1);
      if (Number.isFinite(declaredPages) && declaredPages >= 1) {
        totalPages = Math.min(Math.floor(declaredPages), MAX_PAGES);
      }
      const rawList = data.Items ?? data.items ?? [];
      if (rawList.length === 0) break;

      const fingerprint = rawList
        .map((raw) => `${String(raw.Name ?? raw.name ?? "").trim()}::${String(raw.Type ?? raw.type ?? "").trim()}`)
        .join("|");
      if (seenPageFingerprints.has(fingerprint)) {
        complete = false;
        break;
      }
      seenPageFingerprints.add(fingerprint);

      for (const raw of rawList) {
        const name = String(raw.Name ?? raw.name ?? "").trim();
        if (!name) continue;
        const rawType = String(raw.Type ?? raw.type ?? "").trim();
        const rawIcon = validateUniqueIconUrl(String(raw.IconUrl ?? raw.iconUrl ?? "")) ?? "";
        const rawPrice = raw.CurrentPrice ?? raw.currentPrice;
        const priceExalt =
          typeof rawPrice === "number" && Number.isFinite(rawPrice) && rawPrice > 0
            ? rawPrice
            : null;
        // Preserve unpriced rows so icons are NEVER dropped by price filtering
        if (rawIcon || priceExalt !== null) {
          items.push({ name, baseType: rawType, iconUrl: rawIcon, priceExalt });
        }
      }
    } catch {
      complete = false;
      break;
    } finally {
      if (timer !== null) clearTimeout(timer);
    }
  }

  if (items.length > 0 && fetchFn === fetch) {
    devScoutCategoryCache.set(cacheKey, { fetchedAt: Date.now(), items, complete });
  }
  return { items, complete };
}

export async function hydrateDevUnidentifiedCandidates(
  league: string,
  parsed: ParsedPoe2Item,
  rawCandidates: { name: string; baseType: string; tradeCategory: string; disc?: string | null }[],
  fetchFn: typeof fetch = fetch,
): Promise<UnidentifiedUniqueCandidate[]> {
  if (rawCandidates.length === 0) return [];
  const cat = inferDevScoutCategory(
    parsed.tradeCategory || rawCandidates[0]?.tradeCategory,
    parsed.itemClass,
  );
  const { items: scoutRows } = await fetchDevScoutCategoryAllPages(league, cat, fetchFn);
  const econ = useEconomyStore.getState();
  const d2e = econ.ratesByLeague[league]?.divineToExalt ?? null;
  const validD2e = d2e && d2e > 0 ? d2e : null;

  const byPair = new Map<string, DevScoutUniqueRow>();
  const scoutNameIcons = new Map<string, Set<string>>();
  const scoutNameRow = new Map<string, DevScoutUniqueRow>();
  for (const row of scoutRows) {
    const nk = normalizeUniqueLookupKey(row.name);
    const bk = normalizeUniqueLookupKey(row.baseType);
    if (bk) byPair.set(`${nk}::${bk}`, row);
    if (row.iconUrl) {
      const set = scoutNameIcons.get(nk) ?? new Set<string>();
      set.add(row.iconUrl);
      scoutNameIcons.set(nk, set);
      if (!scoutNameRow.has(nk)) scoutNameRow.set(nk, row);
    }
  }

  const history = loadDevHistory();
  const historyIconByPair = new Map<string, string>();
  for (const h of history) {
    if (h.rarity === "Unique" && h.iconUrl && h.itemName && h.baseType) {
      const valid = validateUniqueIconUrl(h.iconUrl);
      if (!valid) continue;
      const pk = `${normalizeUniqueLookupKey(h.itemName)}::${normalizeUniqueLookupKey(h.baseType)}`;
      if (!historyIconByPair.has(pk)) historyIconByPair.set(pk, valid);
    }
  }

  return rawCandidates.map((c) => {
    const nk = normalizeUniqueLookupKey(c.name);
    const bk = normalizeUniqueLookupKey(c.baseType);
    const exactScout = byPair.get(`${nk}::${bk}`) ?? null;
    const aliasBase = reviewedBaseArtAlias(bk);
    const aliasScout = !exactScout && aliasBase ? (byPair.get(`${nk}::${aliasBase}`) ?? null) : null;
    const pinned = pinnedVariantIconUrls(nk, bk);

    const iconUrls: string[] = [];
    const manifestUrls = lookupManifestIconUrls(c.name, c.baseType, c.disc);
    const preManifestCap =
      manifestUrls.length > 0 && UNIQUE_ICON_MAX_URLS_PER_PAIR > 1
        ? UNIQUE_ICON_MAX_URLS_PER_PAIR - 1
        : UNIQUE_ICON_MAX_URLS_PER_PAIR;
    const pushUrl = (u: string | null | undefined, cap = UNIQUE_ICON_MAX_URLS_PER_PAIR) => {
      const valid = validateUniqueIconUrl(u);
      if (
        valid &&
        !isInconsistentUpstreamIcon(nk, bk, valid) &&
        iconUrls.length < cap &&
        !iconUrls.includes(valid)
      ) {
        iconUrls.push(valid);
      }
    };

    // 1. Proven variant pins (e.g. Grand Spectrum Ruby/Sapphire/Emerald)
    if (pinned) {
      for (const u of pinned) pushUrl(u, UNIQUE_ICON_MAX_URLS_PER_PAIR);
    }
    // 2. Paginated Scout exact pair -> reviewed art alias -> unambiguous name (reserves slot for manifest)
    if (exactScout?.iconUrl) pushUrl(exactScout.iconUrl, preManifestCap);
    if (aliasScout?.iconUrl) pushUrl(aliasScout.iconUrl, preManifestCap);
    if (!pinned && scoutNameIcons.get(nk)?.size === 1) {
      pushUrl(scoutNameRow.get(nk)?.iconUrl, preManifestCap);
    }
    // 3. Audited URL-only manifest (guaranteed fallback slot!)
    for (const u of manifestUrls) pushUrl(u, UNIQUE_ICON_MAX_URLS_PER_PAIR);
    // 4. Exact-pair verified Unique history icon fallback
    pushUrl(historyIconByPair.get(`${nk}::${bk}`), UNIQUE_ICON_MAX_URLS_PER_PAIR);

    // Price strictly from exact (name, baseType) match with no discriminator mismatch — NEVER
    // transfer price across bases, art aliases, or legacy discriminators!
    const hasDisc = Boolean(c.disc?.trim());
    const priceExalt =
      !hasDisc && exactScout?.priceExalt && exactScout.priceExalt > 0
        ? exactScout.priceExalt
        : null;
    const priceDivine = priceExalt !== null && validD2e ? priceExalt / validD2e : null;

    return {
      name: c.name,
      baseType: c.baseType,
      tradeCategory: c.tradeCategory,
      disc: c.disc ?? null,
      iconUrl: iconUrls[0] ?? "",
      iconUrls,
      priceExalt,
      priceDivine,
    };
  });
}

export function leagueAllowsLegacyVariantsTs(league: string): boolean {
  const low = league.trim().toLowerCase();
  return (
    low === "standard" ||
    low === "hardcore" ||
    low === "ssf standard" ||
    low === "ssf hardcore" ||
    low === "standard (ssf)" ||
    low === "hardcore (ssf)" ||
    low === "ruthless" ||
    low === "hardcore ruthless" ||
    low === "ssf ruthless" ||
    low === "ssf hardcore ruthless"
  );
}

async function devQuickParseAndValue(
  league: string,
  rawText: string,
): Promise<QuickPriceCheckResult> {
  const langSetting = normalizeGameLanguageSetting(useAppStore.getState().settings.gameLanguage);
  const det = detectClipboardLocale(rawText, langSetting);
  if (det.kind === "overrideMismatch" || det.kind === "ambiguousOrMixed") {
    throw new Error(det.message);
  }
  if (det.kind === "notAnItem") {
    throw new Error("Could not detect a Path of Exile 2 item in clipboard text.");
  }
  const sourceLocale = det.locale;
  const profile = getLocaleProfile(sourceLocale);
  const market = profile.market;
  const localeWarning = unsupportedSearchMessage(sourceLocale);
  const canSearchGlobal = globalTrade2SearchOriginForLocale(sourceLocale) !== null;

  const cache = canSearchGlobal ? await ensureDevStaticCache(sourceLocale).catch(() => null) : null;
  const parsed = parseFullPoe2ClipboardText(rawText, cache?.resolver, sourceLocale);
  if (!parsed) {
    throw new Error("Could not detect a Path of Exile 2 item in clipboard text.");
  }

  let unidentifiedUniqueCandidates: UnidentifiedUniqueCandidate[] = [];
  if (cache && parsed.rarity === "Unique") {
    if (parsed.unidentified && !parsed.name.trim()) {
      const allowLegacy = leagueAllowsLegacyVariantsTs(league);
      const table = allowLegacy ? cache.uniquesByBaseWithLegacy : cache.uniquesByBase;
      const rawCandidates = table.get(parsed.baseType.trim().toLowerCase()) ?? [];
      unidentifiedUniqueCandidates = await hydrateDevUnidentifiedCandidates(
        league,
        parsed,
        rawCandidates,
      );
      if (unidentifiedUniqueCandidates.length === 1) {
        const only = unidentifiedUniqueCandidates[0];
        parsed.name = only.name;
        parsed.disc = only.disc ?? null;
        if (!parsed.tradeCategory && only.tradeCategory) {
          parsed.tradeCategory = only.tradeCategory;
        }
        parsed.richMeta.name = only.name;
      }
    } else {
      const exactHit = cache.uniquesByKey.get(
        `${parsed.name.toLowerCase()}::${parsed.baseType.toLowerCase()}`,
      );
      // Never use name-only fallback to overwrite a conflicting supplied baseType!
      const nameHit = !parsed.baseType.trim()
        ? cache.uniquesByKey.get(parsed.name.toLowerCase())
        : undefined;
      const hit = exactHit ?? nameHit;
      if (hit) {
        parsed.name = hit.name;
        parsed.baseType = hit.baseType;
        parsed.tradeCategory = pickMoreSpecificTradeCategory(
          parsed.tradeCategory,
          hit.tradeCategory,
          Boolean(parsed.itemClass.trim()),
        );
      }
    }
  } else if (cache && parsed.rarity === "Normal") {
    const stripped = parsed.baseType.replace(/^(?:exceptional|superior)\s+/i, "").trim();
    if (stripped !== parsed.baseType) {
      parsed.baseType = stripped;
      const info = cache.resolver.resolveBase(stripped);
      if (info) {
        parsed.tradeCategory = info.tradeCategory;
        parsed.itemClass = info.itemClass;
      }
    }
  }

  if (cache) {
    annotateDevMods(parsed, cache.statsIndex, sourceLocale);
  }

  const quickValuation = sourceLocale === "en" ? await resolveDevFastValuation(league, parsed) : null;
  const appSettings = useAppStore.getState().settings;
  const autoSelectEnabled = appSettings.priceCheckAutoSelect;
  const relaxPct = Math.min(50, Math.max(1, Math.round(appSettings.priceCheckBroadPercent ?? 5))) / 100;
  const baseFilters = buildDevSuggestedFilters(parsed, relaxPct);
  const couldValue = scoreItemDev(parsed, quickValuation, relaxPct, cache?.statsIndex.knownStatIds);
  baseFilters.combinedMods = couldValue.combinedMods?.map(c => ({ ...c, enabled: false }));
  const suggestedFilters = autoSelectEnabled && !isNormalBase(parsed)
    ? applyCouldValueToFiltersTs(parsed, couldValue, baseFilters, relaxPct)
    : baseFilters;
  const waystoneDanger = detectDangerousWaystoneModsLocal(parsed);
  const awaitingUniqueDisambiguation =
    parsed.rarity === "Unique" &&
    parsed.unidentified &&
    !parsed.name.trim() &&
    unidentifiedUniqueCandidates.length > 1;
  const exchangeUnavailable =
    sourceLocale === "en" && !quickValuation && inferDevExchangeCategory(parsed) !== null;
  const shouldAutoSearch =
    canSearchGlobal &&
    Boolean(cache && cache.isComplete) &&
    !exchangeUnavailable &&
    !awaitingUniqueDisambiguation &&
    !(quickValuation?.isExchangeFastPath ?? false);

  return {
    requestId: `dev-pc-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
    league,
    parsedItem: parsed,
    suggestedFilters,
    couldValue,
    waystoneDanger,
    autoSelectEnabled,
    quickValuation,
    canUseWeightedSum: false,
    exchangeUnavailable,
    shouldAutoSearch,
    supportedMiscFilters: [...(cache?.miscFilterIds ?? [])],
    supportedMapFilters: [...(cache?.mapFilterIds ?? [])],
    staticDataReady: cache?.status.statsLoaded ?? false,
    iconUrl:
      quickValuation?.iconUrl ||
      (unidentifiedUniqueCandidates.length === 1 ? unidentifiedUniqueCandidates[0].iconUrl : ""),
    unidentifiedUniqueCandidates,
    sourceLocale,
    market,
    localeWarning,
  };
}

function rollTarget(stat: DevCompiledStat): ParsedItemMod["rollTarget"] {
  const slots = stat.placeholderSlots.flatMap((variable, i) => variable ? [i] : []);
  if (slots.length !== 1 && !(slots.length === 2 && stat.isSingleNumericRange)) return null;
  return { kind: slots.length === 1 ? "single" : "midpoint", firstToken: slots[0], lastToken: slots[slots.length - 1] };
}

export interface DevMatchedStat {
  rollTarget?: ParsedItemMod["rollTarget"];
  statId: string;
  sourceGroup: string;
  matchedGroup: string;
  matchProvenance: StatMatchProvenance;
  explicitStatId: string | null;
  statText: string;
  negated: boolean;
  values: number[];
  primaryValue: number | null;
  valueCapability: StatValueCapability;
  capturedText: string | null;
  statOptions: StatOptionEntry[];
}

export type DevStatMatchOutcome =
  | { kind: "matched"; match: DevMatchedStat }
  | { kind: "ambiguous"; alternatives: StatAlternativeMatch[] }
  | { kind: "unmatched" };

function isDevStatsIndex(x: DevStatsIndex | Map<string, DevCompiledStat[]>): x is DevStatsIndex {
  return !(x instanceof Map) && "statsByGroupSkel" in x;
}

function normalizeStatsIndexArg(
  statsOrMap: DevStatsIndex | Map<string, DevCompiledStat[]>,
  byGroupCollapsed?: Map<string, DevCompiledStat[]>,
  knownStatIds?: Set<string>,
): DevStatsIndex {
  if (isDevStatsIndex(statsOrMap)) return statsOrMap;
  const statsById = new Map<string, DevCompiledStat[]>();
  const textCaptureTemplates: DevTextCaptureTemplate[] = [];
  let maxLineSpan = 1;
  for (const list of statsOrMap.values()) {
    for (const s of list) {
      const arr = statsById.get(s.id) ?? [];
      arr.push(s);
      statsById.set(s.id, arr);
      const lc = Math.max(1, Math.min(MAX_CATALOG_JOIN_LINES, s.text.split("\n").length));
      if (lc > maxLineSpan) maxLineSpan = lc;
      if (s.isTextCapture) {
        const { clean } = splitScope(stripUnscalableText(s.text));
        const pos = clean.indexOf("#");
        if (pos >= 0) {
          const prefixLower = collapseWsLowerTs(clean.slice(0, pos));
          const suffixLower = collapseWsLowerTs(clean.slice(pos + 1));
          if (prefixLower && suffixLower) {
            textCaptureTemplates.push({ stat: s, group: s.group, prefixLower, suffixLower });
          }
        }
      }
    }
  }
  return {
    statsByGroupSkel: statsOrMap,
    statsByGroupCollapsed: byGroupCollapsed ?? new Map(),
    statsById,
    textCaptureTemplates,
    knownStatIds: knownStatIds ?? new Set(),
    maxLineSpan,
    statCount: statsById.size,
  };
}

function finalizeMatchedValuesStrictTs(
  placeholderVals: number[],
  isSingleNumericRange: boolean,
  negated: boolean,
): { values: number[]; primary: number | null } {
  const vals = negated ? placeholderVals.map((v) => -v) : [...placeholderVals];
  let primary: number | null = null;
  if (vals.length === 1) {
    primary = vals[0];
  } else if (vals.length === 2 && isSingleNumericRange) {
    primary = Math.round(((vals[0] + vals[1]) / 2) * 100) / 100;
  }
  return { values: vals, primary };
}

function matchDevTextCaptureEnchant(
  index: DevStatsIndex,
  rawText: string,
): DevMatchedStat | null {
  if (index.textCaptureTemplates.length === 0) return null;
  const unbracketed = normalizePoe2BracketMarkup(rawText);
  if (unbracketed === null) return null;
  const clean = stripUnscalableText(unbracketed);
  if (clean.includes("\n") || clean.includes("\r") || /[\u0000-\u001F\u007F]/.test(clean)) {
    return null;
  }
  const collapsed = clean.replace(/\s+/g, " ").trim();
  const collapsedLower = collapsed.toLowerCase();

  let matched: { stat: DevCompiledStat; captured: string } | null = null;
  for (const tpl of index.textCaptureTemplates) {
    if (!collapsedLower.startsWith(tpl.prefixLower) || !collapsedLower.endsWith(tpl.suffixLower)) {
      continue;
    }
    const startIdx = tpl.prefixLower.length;
    const endIdx = collapsedLower.length - tpl.suffixLower.length;
    if (endIdx <= startIdx) continue;
    const cap = collapsed.slice(startIdx, endIdx).trim();
    const charLen = Array.from(cap).length;
    if (charLen < 1 || charLen > MAX_TEXT_CAPTURE_CHARS) continue;
    if (/[\u0000-\u001F\u007F]/.test(cap)) continue;
    // Must contain at least one non-numeric, non-punctuation character (rejects numeric-only captures)
    if (!/[\p{L}]/u.test(cap)) continue;
    if (matched && matched.stat.id !== tpl.stat.id) {
      // Conflicting distinct outcomes — reject rather than guessing
      return null;
    }
    matched = { stat: tpl.stat, captured: cap };
  }
  if (!matched) return null;
  return {
    statId: matched.stat.id,
    sourceGroup: "enchant",
    matchedGroup: matched.stat.group,
    matchProvenance: "sameGroup",
    explicitStatId: null,
    statText: matched.stat.text,
    negated: false,
    values: [],
    primaryValue: null,
    valueCapability: "presenceOnly",
    capturedText: matched.captured,
    statOptions: [],
  };
}

export function annotateDevMods(
  item: ParsedPoe2Item,
  statsOrMap: DevStatsIndex | Map<string, DevCompiledStat[]>,
  locale: ClientLocale = "en",
  byGroupCollapsed?: Map<string, DevCompiledStat[]>,
  knownStatIds?: Set<string>,
) {
  const index = normalizeStatsIndexArg(statsOrMap, byGroupCollapsed, knownStatIds);
  const tc = item.tradeCategory ?? "";
  const decComma = getLocaleProfile(locale).clipboard.decimalComma;
  const maxSpan = Math.max(1, Math.min(MAX_CATALOG_JOIN_LINES, index.maxLineSpan));

  // 1. Verify tentative Unique flavour mods using catalog-derived longest spans (<= 32 lines / 8 KiB)
  const tentative = item._tentativeFlavourMods ?? [];
  item._tentativeFlavourMods = [];
  if (tentative.length > 0) {
    let matchedTentative = false;
    for (let i = 0; i < tentative.length && !matchedTentative; i++) {
      const top = Math.min(maxSpan, tentative.length - i);
      for (let span = top; span >= 1; span--) {
        if (
          tentative
            .slice(i, i + span)
            .every((m) => (m._sectionIndex ?? 0) === (tentative[i]._sectionIndex ?? 0))
        ) {
          const comb = tentative
            .slice(i, i + span)
            .map((m) => m.text)
            .join("\n");
          if (UTF8_ENCODER.encode(comb).length > MAX_CATALOG_JOIN_BYTES) continue;
          const out = matchDevStatDetailed(index, comb, tentative[i].group, tc, decComma);
          if (out.kind !== "unmatched") {
            matchedTentative = true;
            break;
          }
        }
      }
    }
    if (matchedTentative) {
      const restoredRaws = new Set(tentative.map((m) => m.rawText));
      item.flavourText = item.flavourText.filter((l) => !restoredRaws.has(l));
      item.mods.push(...tentative);
    }
  }

  // 2. Restore any single-line balanced `(...)` candidate that directly matches an official stat
  const parenCands = item._pendingParenthesizedCandidates ?? [];
  item._pendingParenthesizedCandidates = [];
  if (parenCands.length > 0) {
    let offset = 0;
    for (const cand of parenCands) {
      if (
        matchDevStatDetailed(index, cand.rawLine, cand.group, tc, decComma).kind !== "unmatched"
      ) {
        const pos = Math.min(cand.insertBeforeModCount + offset, item.mods.length);
        item.mods.splice(pos, 0, {
          key: "",
          text: cand.rawLine,
          rawText: cand.rawLine,
          group: cand.group,
          isBonded: false,
          affixKind: null,
          tier: null,
          modName: null,
          tags: [],
          values: [],
          primaryValue: null,
          rollRanges: [],
          statId: null,
          explicitStatId: null,
          statText: null,
          negated: false,
          _sectionIndex: cand.sectionIndex,
          _headerSeq: cand.headerSeq,
          _hadReminderBefore: false,
        });
        offset += 1;
      }
    }
  }

  const merged = [];
  let i = 0;
  while (i < item.mods.length) {
    let matchedSpan = 0;
    const topSpan = Math.min(maxSpan, item.mods.length - i);
    for (let span = topSpan; span >= 2; span--) {
      const first = item.mods[i];
      const slice = item.mods.slice(i, i + span);
      const boundaryOk =
        slice.every(
          (x) =>
            x.group === first.group &&
            !!x.cultivated === !!first.cultivated && !!x.mutated === !!first.mutated &&
            !!x.sanctified === !!first.sanctified &&
            (x._sectionIndex ?? 0) === (first._sectionIndex ?? 0) &&
            (x._headerSeq ?? 0) === (first._headerSeq ?? 0),
        ) && slice.slice(1).every((x) => !x._hadReminderBefore);
      if (!boundaryOk) continue;
      const comb = slice.map((x) => x.text).join("\n");
      if (UTF8_ENCODER.encode(comb).length > MAX_CATALOG_JOIN_BYTES) continue;
      const outcome = matchDevStatDetailed(index, comb, first.group, tc, decComma);
      if (outcome.kind !== "unmatched") {
        const mergedRanges = slice.flatMap((x) => x.rollRanges);
        const tagSet = new Set<string>();
        const mergedTags: string[] = [];
        for (const x of slice) {
          for (const t of x.tags) {
            if (!tagSet.has(t)) {
              tagSet.add(t);
              mergedTags.push(t);
            }
          }
        }
        const base = {
          ...first,
          text: comb,
          rawText: slice.map((x) => x.rawText).join("\n"),
          unscalable: slice.some((x) => Boolean(x.unscalable)),
          sanctified: slice.some((x) => x.sanctified),
          rollRanges: mergedRanges,
          tags: mergedTags,
          affixKind: slice.find((x) => x.affixKind)?.affixKind ?? null,
          tier: slice.find((x) => x.tier !== null)?.tier ?? null,
          modLevel: slice.find((x) => x.modLevel !== null && x.modLevel !== undefined)?.modLevel ?? null,
          modName: slice.find((x) => x.modName)?.modName ?? null,
        };
        if (outcome.kind === "matched") {
          const hit = outcome.match;
          merged.push({
            ...base,
            statId: hit.statId,
            matchedGroup: hit.matchedGroup,
            matchProvenance: hit.matchProvenance,
            explicitStatId: hit.explicitStatId,
            statText: hit.statText,
            negated: hit.negated,
            values: hit.values,
            rollTarget: hit.rollTarget,
            primaryValue: hit.primaryValue,
            valueCapability: hit.valueCapability,
            capturedText: hit.capturedText,
            statOptions: hit.statOptions,
            ambiguousMatches: [],
          });
        } else {
          merged.push({
            ...base,
            statId: null,
            matchedGroup: null,
            matchProvenance: "unresolved" as const,
            explicitStatId: null,
            statText: null,
            negated: false,
            ambiguousMatches: outcome.alternatives,
          });
        }
        matchedSpan = span;
        break;
      }
    }
    if (matchedSpan > 0) {
      i += matchedSpan;
      continue;
    }

    const m = { ...item.mods[i], text: stripUnscalableText(item.mods[i].text) };
    let outcome = matchDevStatDetailed(index, m.text, m.group, tc, decComma);

    if (outcome.kind === "unmatched" && m.group === "enchant" && m.unscalable) {
      const stripped = stripTrailingEmptyParensTs(m.text);
      if (stripped) {
        const uHit = lookupUniqueDevEnchantOption(index, stripped, tc, decComma);
        if (uHit) {
          m.text = stripped;
          outcome = { kind: "matched", match: uHit };
        }
      }
    }

    if (outcome.kind === "unmatched") {
      const prefix = splitProvenInlineReminderTs(m.text);
      if (prefix) {
        const pOut = matchDevStatDetailed(index, prefix, m.group, tc, decComma);
        if (pOut.kind !== "unmatched") {
          m.text = prefix;
          outcome = pOut;
        }
      }
    }

    if (outcome.kind === "matched") {
      const hit = outcome.match;
      m.statId = hit.statId;
      m.matchedGroup = hit.matchedGroup;
      m.matchProvenance = hit.matchProvenance;
      m.explicitStatId = hit.explicitStatId;
      m.statText = hit.statText;
      m.negated = hit.negated;
      m.values = hit.values;
      m.rollTarget = hit.rollTarget;
      m.primaryValue = hit.primaryValue;
      m.valueCapability = hit.valueCapability;
      m.capturedText = hit.capturedText;
      m.statOptions = hit.statOptions;
      m.ambiguousMatches = [];
    } else if (outcome.kind === "ambiguous") {
      m.statId = null;
      m.matchedGroup = null;
      m.matchProvenance = "unresolved";
      m.explicitStatId = null;
      m.statText = null;
      m.ambiguousMatches = outcome.alternatives;
    } else {
      m.matchedGroup = null;
      m.matchProvenance = "unresolved";
    }

    // Unlevelled unsupported `Grants Skill:` stays strictly in `grantedSkills` & `properties`
    if (m.group === "skill" && !m.statId && !(m.ambiguousMatches?.length) && m.values.length === 0) {
      i += 1;
      continue;
    }

    merged.push(m);
    i += 1;
  }

  item.mods = merged.map((m, idx) => ({ ...m, key: `m${idx}` }));
  finalizeUniqueFlavourAfterMatching(item);
  rebuildRichMeta(item);
}

function optionsEqualTs(a: StatOptionEntry[], b: StatOptionEntry[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i].id !== b[i].id || a[i].text !== b[i].text) return false;
  }
  return true;
}

function resolveDevExplicitEquivalent(
  index: DevStatsIndex,
  picked: DevCompiledStat,
  allowPresenceCount = false,
): string | null {
  if (
    picked.isTextCapture ||
    (!allowPresenceCount && picked.valueCapability === "presenceOnly") ||
    !isInclusiveExplicitDomain(picked.group)
  ) {
    return null;
  }
  const dotIdx = picked.id.indexOf(".");
  if (dotIdx <= 0) return null;
  const suffix = picked.id.slice(dotIdx + 1);
  const exactExp = `explicit.${suffix}`;
  const candidates = index.statsById.get(exactExp);
  if (!candidates || candidates.length === 0) return null;
  const compatible = candidates.some(
    (exp) =>
      !exp.isTextCapture &&
      exp.valueCapability === picked.valueCapability &&
      exp.scope === picked.scope &&
      exp.isSingleNumericRange === picked.isSingleNumericRange &&
      exp.placeholderSlots.length === picked.placeholderSlots.length &&
      exp.placeholderSlots.every((v, i) => v === picked.placeholderSlots[i]) &&
      optionsEqualTs(exp.options, picked.options),
  );
  return compatible ? exactExp : null;
}

function lookupUniqueDevEnchantOption(
  index: DevStatsIndex,
  strippedText: string,
  _tc: string,
  decComma: boolean,
): DevMatchedStat | null {
  const hhHit = matchDevTextCaptureEnchant(index, strippedText);
  if (hhHit) return hhHit;

  const unbracketed = normalizePoe2BracketMarkup(strippedText);
  if (unbracketed === null) return null;
  const skel = canonicalModSkeleton(unbracketed, decComma);
  if (!skel) return null;
  const rawVals = extractNumbers(unbracketed, decComma);
  const list =
    index.statsByGroupSkel.get(`enchant::${skel}`) ??
    index.statsByGroupCollapsed.get(`enchant::${skel.replace(/\n/g, " ")}`);
  if (!list || list.length === 0) return null;
  const valid = list.filter((s) => literalNumbersMatchDev(s, rawVals));
  const distinctIds = new Set(valid.map((s) => s.id));
  if (distinctIds.size !== 1) return null;
  const picked = valid[0];
  const placeholderVals: number[] = [];
  picked.placeholderSlots.forEach((isPlaceholder, idx) => {
    if (isPlaceholder && idx < rawVals.length) placeholderVals.push(rawVals[idx]);
  });
  const { values, primary } = finalizeMatchedValuesStrictTs(
    placeholderVals,
    picked.isSingleNumericRange,
    false,
  );
  return {
    statId: picked.id,
    sourceGroup: "enchant",
    matchedGroup: picked.group,
    matchProvenance: picked.group === "enchant" ? "sameGroup" : "fallback",
    explicitStatId: null,
    statText: picked.text,
    negated: false,
    values,
    rollTarget: rollTarget(picked),
    primaryValue: primary,
    valueCapability: picked.valueCapability,
    capturedText: null,
    statOptions: picked.options,
  };
}

type DevVariantMatchKind =
  | { kind: "direct" }
  | { kind: "singularArticleCount"; tokenIdx: number; value: number }
  | { kind: "synthesizedOne"; insertIdx: number };

type DevVariantLookup =
  | { kind: "unique"; stat: DevCompiledStat; negated: boolean; matchKind: DevVariantMatchKind }
  | { kind: "ambiguous"; alternatives: StatAlternativeMatch[] }
  | { kind: "none" };

const COUNTABLE_ARTICLE_STOPWORDS = new Set([
  "additional",
  "extra",
  "to",
  "of",
  "or",
  "and",
  "per",
  "for",
  "in",
  "at",
  "on",
  "by",
  "with",
  "from",
  "over",
  "out",
  "into",
  "more",
  "less",
  "increased",
  "reduced",
  "faster",
  "slower",
  "sooner",
  "later",
  "shorter",
  "longer",
  "second",
  "seconds",
  "metre",
  "metres",
  "meter",
  "meters",
  "level",
  "levels",
]);

function isAsciiAlnumCode(ch: number): boolean {
  return (ch >= 48 && ch <= 57) || (ch >= 65 && ch <= 90) || (ch >= 97 && ch <= 122);
}

function isAsciiLowerCode(ch: number): boolean {
  return ch >= 97 && ch <= 122;
}

function leadingAsciiLowerWordTs(s: string): string | null {
  let end = 0;
  while (end < s.length && isAsciiLowerCode(s.charCodeAt(end))) end += 1;
  return end >= 3 ? s.slice(0, end) : null;
}

function pushWordInflectionsTs(
  prefix: string,
  word: string,
  suffix: string,
  push: (cand: string) => void,
): void {
  if (word.length < 3) return;
  const emitWithVerb = (form: string, toSingular: boolean) => {
    if (toSingular) {
      if (suffix.startsWith(" are ")) push(`${prefix}${form} is ${suffix.slice(5)}`);
      else if (suffix.startsWith(" were ")) push(`${prefix}${form} was ${suffix.slice(6)}`);
    } else {
      if (suffix.startsWith(" is ")) push(`${prefix}${form} are ${suffix.slice(4)}`);
      else if (suffix.startsWith(" was ")) push(`${prefix}${form} were ${suffix.slice(5)}`);
    }
    push(`${prefix}${form}${suffix}`);
  };
  if (word.endsWith("ies") && word.length > 4) {
    emitWithVerb(`${word.slice(0, -3)}y`, true);
  } else if (
    word.endsWith("shes") ||
    word.endsWith("ches") ||
    word.endsWith("sses") ||
    word.endsWith("xes") ||
    word.endsWith("zes")
  ) {
    emitWithVerb(word.slice(0, -2), true);
    emitWithVerb(word.slice(0, -1), true);
  } else if (word.endsWith("s") && !word.endsWith("ss")) {
    emitWithVerb(word.slice(0, -1), true);
  } else if (
    word.endsWith("sh") ||
    word.endsWith("ch") ||
    word.endsWith("ss") ||
    word.endsWith("x") ||
    word.endsWith("z")
  ) {
    emitWithVerb(`${word}es`, false);
  } else if (word.endsWith("y") && !/[aeiou]y$/.test(word)) {
    emitWithVerb(`${word.slice(0, -1)}ies`, false);
  } else {
    emitWithVerb(`${word}s`, false);
  }
}

function wordInflectionVariantsFromTs(skeleton: string, startPos: number): string[] {
  const out: string[] = [];
  const seen = new Set<string>([skeleton]);
  const push = (cand: string) => {
    if (!seen.has(cand)) {
      seen.add(cand);
      out.push(cand);
    }
  };
  let cur = startPos;
  for (let w = 0; w < 4; w += 1) {
    if (cur >= skeleton.length) break;
    let end = cur;
    while (end < skeleton.length && isAsciiLowerCode(skeleton.charCodeAt(end))) end += 1;
    if (end === cur) break;
    pushWordInflectionsTs(skeleton.slice(0, cur), skeleton.slice(cur, end), skeleton.slice(end), push);
    if (end < skeleton.length && skeleton.charCodeAt(end) === 32) {
      cur = end + 1;
    } else {
      break;
    }
  }
  return out;
}

function mapAreaVariantsTs(skeleton: string): string[] {
  const out: string[] = [];
  const seen = new Set<string>([skeleton]);
  const push = (cand: string) => {
    if (!seen.has(cand)) {
      seen.add(cand);
      out.push(cand);
    }
  };
  if (skeleton.startsWith("map contains ")) push(`area contains ${skeleton.slice("map contains ".length)}`);
  else if (skeleton.startsWith("map has ")) push(`area has ${skeleton.slice("map has ".length)}`);
  else if (skeleton.startsWith("map is ")) push(`area is ${skeleton.slice("map is ".length)}`);
  else if (skeleton.startsWith("area contains ")) push(`map contains ${skeleton.slice("area contains ".length)}`);
  else if (skeleton.startsWith("area has ")) push(`map has ${skeleton.slice("area has ".length)}`);
  else if (skeleton.startsWith("area is ")) push(`map is ${skeleton.slice("area is ".length)}`);

  const rules: [string, string[]][] = [
    [" in map", [" in area", " in this area"]],
    [" in this area", [" in map"]],
    [" in area", [" in map"]],
  ];
  for (const [from, reps] of rules) {
    let fromIdx = 0;
    while ((fromIdx = skeleton.indexOf(from, fromIdx)) >= 0) {
      const end = fromIdx + from.length;
      const tail = skeleton.slice(end);
      const rightOk = end === skeleton.length || !isAsciiAlnumCode(skeleton.charCodeAt(end));
      const blocked =
        tail.startsWith(" of ") ||
        tail.startsWith(" damage") ||
        tail.startsWith(" boss") ||
        tail.startsWith(" device");
      if (rightOk && !blocked) {
        for (const rep of reps) {
          push(`${skeleton.slice(0, fromIdx)}${rep}${tail}`);
        }
      }
      fromIdx += 1;
    }
  }
  return out;
}

function lookupDevSingularArticleFallbacks(
  index: DevStatsIndex,
  grp: string,
  skel: string,
  rawVals: number[],
  tc: string,
): DevVariantLookup {
  if (rawVals.length > 0) {
    const priority1: { slot: number; val: number; base: string; anchor: number }[] = [];
    const priority2: { slot: number; val: number; base: string; anchor: number }[] = [];
    let slotIdx = 0;
    for (let pos = 0; pos < skel.length; pos += 1) {
      if (skel.charCodeAt(pos) !== 35) continue; // '#'
      const curSlot = slotIdx;
      slotIdx += 1;
      if (curSlot >= rawVals.length) continue;
      if (pos > 0 && isAsciiAlnumCode(skel.charCodeAt(pos - 1))) continue;
      if (skel.charCodeAt(pos + 1) !== 32) continue; // ' '
      const after = skel.slice(pos + 2);
      if (after.startsWith("additional ")) {
        priority1.push({
          slot: curSlot,
          val: rawVals[curSlot],
          base: `${skel.slice(0, pos)}an ${after}`,
          anchor: pos + "an additional ".length,
        });
      } else if (after.startsWith("extra ")) {
        priority1.push({
          slot: curSlot,
          val: rawVals[curSlot],
          base: `${skel.slice(0, pos)}an ${after}`,
          anchor: pos + "an extra ".length,
        });
      } else {
        const w1 = leadingAsciiLowerWordTs(after);
        if (w1 && !COUNTABLE_ARTICLE_STOPWORDS.has(w1)) {
          for (const art of ["a ", "an "]) {
            priority2.push({
              slot: curSlot,
              val: rawVals[curSlot],
              base: `${skel.slice(0, pos)}${art}${after}`,
              anchor: pos + art.length,
            });
          }
        }
      }
    }

    for (const list of [priority1, priority2]) {
      for (const item of list) {
        const remaining = [...rawVals.slice(0, item.slot), ...rawVals.slice(item.slot + 1)];
        const candidates = [item.base, ...wordInflectionVariantsFromTs(item.base, item.anchor)];
        for (const cand of candidates) {
          const sel = lookupDevCandidateDetailed(
            index.statsByGroupSkel,
            grp,
            cand,
            remaining,
            tc,
            index.statsByGroupCollapsed,
            (s) =>
              !s.isTextCapture &&
              s.options.length === 0 &&
              s.placeholderSlots.every((p) => !p),
          );
          if (sel.kind === "unique") {
            return {
              kind: "unique",
              stat: sel.stat,
              negated: false,
              matchKind: { kind: "singularArticleCount", tokenIdx: item.slot, value: item.val },
            };
          }
          if (sel.kind === "ambiguous") {
            const rt: RollTarget | null =
              item.slot <= 65535 ? { kind: "single", firstToken: item.slot, lastToken: item.slot } : null;
            return {
              kind: "ambiguous",
              alternatives: sel.alternatives.map((a) => ({
                ...a,
                valueCapability: "numeric",
                rollTarget: rt,
              })),
            };
          }
        }
      }
    }
  }

  for (const needle of ["an additional ", "an extra "]) {
    let from = 0;
    while ((from = skel.indexOf(needle, from)) >= 0) {
      const pos = from;
      from = pos + needle.length;
      if (pos > 0 && isAsciiAlnumCode(skel.charCodeAt(pos - 1))) continue;
      let insertIdx = 0;
      for (let i = 0; i < pos; i += 1) {
        if (skel.charCodeAt(i) === 35) insertIdx += 1;
      }
      const base = `${skel.slice(0, pos)}# ${skel.slice(pos + 3)}`;
      const clampedIdx = Math.min(insertIdx, rawVals.length);
      const synth = [...rawVals.slice(0, clampedIdx), 1, ...rawVals.slice(clampedIdx)];
      const candidates = [base, ...singularPluralVariantsTs(base)];
      for (const cand of candidates) {
        const sel = lookupDevCandidateDetailed(
          index.statsByGroupSkel,
          grp,
          cand,
          synth,
          tc,
          index.statsByGroupCollapsed,
          (s) => !s.isTextCapture && s.placeholderSlots[insertIdx] === true,
        );
        if (sel.kind === "unique") {
          return {
            kind: "unique",
            stat: sel.stat,
            negated: false,
            matchKind: { kind: "synthesizedOne", insertIdx },
          };
        }
        if (sel.kind === "ambiguous") {
          return { kind: "ambiguous", alternatives: sel.alternatives };
        }
      }
    }
  }

  return { kind: "none" };
}

const LITERAL_ONE_BLOCKED_PREPOSITIONS = new Set([
  "is",
  "are",
  "was",
  "were",
  "per",
  "to",
  "of",
  "than",
]);

function isCountableLiteralOnePositionTs(skeleton: string, targetSlot: number): boolean {
  let slot = 0;
  for (let pos = 0; pos < skeleton.length; pos += 1) {
    if (skeleton.charCodeAt(pos) !== 35) continue;
    if (slot === targetSlot) {
      if (skeleton.charCodeAt(pos + 1) !== 32) return false;
      if (!leadingAsciiLowerWordTs(skeleton.slice(pos + 2))) return false;
      const before = skeleton.slice(0, pos).trimEnd();
      const m = /[a-z0-9]+$/i.exec(before);
      if (m && LITERAL_ONE_BLOCKED_PREPOSITIONS.has(m[0].toLowerCase())) return false;
      return true;
    }
    slot += 1;
  }
  return false;
}

function singularLiteralOneMatchesSlotDev(
  s: DevCompiledStat,
  modNumbers: number[],
  targetSlot: number,
): boolean {
  if (
    s.isTextCapture ||
    s.options.length > 0 ||
    modNumbers.length !== s.placeholderSlots.length ||
    s.placeholderSlots.length === 0 ||
    !s.placeholderSlots.every((p) => !p)
  ) {
    return false;
  }
  let matchedTarget = false;
  for (const [slotIdx, expected] of s.literalNumbers) {
    if (slotIdx >= modNumbers.length) return false;
    const actual = modNumbers[slotIdx];
    if (slotIdx === targetSlot) {
      if (Math.abs(expected - 1) > 1e-6 || !Number.isFinite(actual) || actual <= 0) {
        return false;
      }
      matchedTarget = true;
    } else if (Math.abs(actual - expected) > 1e-6) {
      return false;
    }
  }
  return matchedTarget;
}

function lookupDevSingularLiteralOneFallbacks(
  index: DevStatsIndex,
  grp: string,
  skel: string,
  rawVals: number[],
  tc: string,
): DevVariantLookup {
  if (rawVals.length === 0) return { kind: "none" };
  const candidates = [skel, ...singularPluralVariantsTs(skel)];
  for (const cand of candidates) {
    for (let targetSlot = 0; targetSlot < rawVals.length; targetSlot += 1) {
      const val = rawVals[targetSlot];
      if (!Number.isFinite(val) || val <= 0 || Math.abs(val - 1) <= 1e-6) continue;
      if (!isCountableLiteralOnePositionTs(cand, targetSlot)) continue;
      const sel = lookupDevCandidateDetailed(
        index.statsByGroupSkel,
        grp,
        cand,
        rawVals,
        tc,
        index.statsByGroupCollapsed,
        (s) => singularLiteralOneMatchesSlotDev(s, rawVals, targetSlot),
        true,
      );
      if (sel.kind === "unique") {
        return {
          kind: "unique",
          stat: sel.stat,
          negated: false,
          matchKind: { kind: "singularArticleCount", tokenIdx: targetSlot, value: val },
        };
      }
      if (sel.kind === "ambiguous") {
        const rt: RollTarget | null =
          targetSlot <= 65535 ? { kind: "single", firstToken: targetSlot, lastToken: targetSlot } : null;
        return {
          kind: "ambiguous",
          alternatives: sel.alternatives.map((a) => ({
            ...a,
            valueCapability: "numeric",
            rollTarget: rt,
          })),
        };
      }
    }
  }
  return { kind: "none" };
}

function lookupDevCoreWithVariantsDetailed(
  index: DevStatsIndex,
  grp: string,
  skel: string,
  rawVals: number[],
  tc: string,
): DevVariantLookup {
  let sel = lookupDevCandidateDetailed(
    index.statsByGroupSkel,
    grp,
    skel,
    rawVals,
    tc,
    index.statsByGroupCollapsed,
  );
  if (sel.kind === "unique") {
    return { kind: "unique", stat: sel.stat, negated: false, matchKind: { kind: "direct" } };
  }
  if (sel.kind === "ambiguous") {
    return { kind: "ambiguous", alternatives: sel.alternatives };
  }

  for (const variant of singularPluralVariantsTs(skel)) {
    sel = lookupDevCandidateDetailed(
      index.statsByGroupSkel,
      grp,
      variant,
      rawVals,
      tc,
      index.statsByGroupCollapsed,
    );
    if (sel.kind === "unique") {
      return { kind: "unique", stat: sel.stat, negated: false, matchKind: { kind: "direct" } };
    }
    if (sel.kind === "ambiguous") {
      return { kind: "ambiguous", alternatives: sel.alternatives };
    }
  }

  const flipped = flipPolarity(skel);
  if (flipped) {
    sel = lookupDevCandidateDetailed(
      index.statsByGroupSkel,
      grp,
      flipped,
      rawVals,
      tc,
      index.statsByGroupCollapsed,
    );
    if (sel.kind === "unique") {
      return { kind: "unique", stat: sel.stat, negated: true, matchKind: { kind: "direct" } };
    }
    if (sel.kind === "ambiguous") {
      return { kind: "ambiguous", alternatives: sel.alternatives };
    }
    for (const variant of singularPluralVariantsTs(flipped)) {
      sel = lookupDevCandidateDetailed(
        index.statsByGroupSkel,
        grp,
        variant,
        rawVals,
        tc,
        index.statsByGroupCollapsed,
      );
      if (sel.kind === "unique") {
        return { kind: "unique", stat: sel.stat, negated: true, matchKind: { kind: "direct" } };
      }
      if (sel.kind === "ambiguous") {
        return { kind: "ambiguous", alternatives: sel.alternatives };
      }
    }
  }

  if (grp === "rune" && skel.startsWith("bonded: ")) {
    sel = lookupDevCandidateDetailed(
      index.statsByGroupSkel,
      grp,
      skel.slice("bonded: ".length),
      rawVals,
      tc,
      index.statsByGroupCollapsed,
    );
    if (sel.kind === "unique") {
      return { kind: "unique", stat: sel.stat, negated: false, matchKind: { kind: "direct" } };
    }
    if (sel.kind === "ambiguous") {
      return { kind: "ambiguous", alternatives: sel.alternatives };
    }
  }

  const singularHit = lookupDevSingularArticleFallbacks(index, grp, skel, rawVals, tc);
  if (singularHit.kind !== "none") return singularHit;

  return lookupDevSingularLiteralOneFallbacks(index, grp, skel, rawVals, tc);
}

function lookupDevWithVariantsDetailed(
  index: DevStatsIndex,
  grp: string,
  skel: string,
  rawVals: number[],
  tc: string,
): DevVariantLookup {
  const primary = lookupDevCoreWithVariantsDetailed(index, grp, skel, rawVals, tc);
  if (primary.kind !== "none") return primary;

  if (tc.trim().toLowerCase().startsWith("map")) {
    for (const mapped of mapAreaVariantsTs(skel)) {
      const hit = lookupDevCoreWithVariantsDetailed(index, grp, mapped, rawVals, tc);
      if (hit.kind !== "none") return hit;
    }
  }

  if (grp === "sanctum" && skel.includes("honour")) {
    const resolveSkel = skel.split("honour").join("resolve");
    if (resolveSkel !== skel) {
      const hit = lookupDevCoreWithVariantsDetailed(index, grp, resolveSkel, rawVals, tc);
      if (hit.kind !== "none") return hit;
    }
  }

  return { kind: "none" };
}

export function matchDevStatDetailed(
  index: DevStatsIndex,
  modText: string,
  modGroup: string,
  tc: string,
  decComma = false,
): DevStatMatchOutcome {
  const g = modGroup === "augment" ? "rune" : modGroup.toLowerCase();
  if (g === "pseudo") return { kind: "unmatched" };

  if (g === "enchant") {
    const hhHit = matchDevTextCaptureEnchant(index, modText);
    if (hhHit) return { kind: "matched", match: hhHit };
  }

  const unbracketed = normalizePoe2BracketMarkup(modText);
  if (unbracketed === null) return { kind: "unmatched" };
  const cleanMod = stripUnscalableText(unbracketed);
  const skel = canonicalModSkeleton(cleanMod, decComma);
  if (!skel) return { kind: "unmatched" };
  const groups =
    g === "explicit"
      ? tc.startsWith("sanctum")
        ? ["sanctum", "explicit", "implicit", "desecrated"]
        : ["explicit", "implicit", "desecrated", "enchant", "crafted", "sanctum"]
      : [g, "explicit"];
  const rawVals = extractNumbers(cleanMod, decComma);

  for (const grp of groups) {
    const outcome = lookupDevWithVariantsDetailed(index, grp, skel, rawVals, tc);
    if (outcome.kind === "ambiguous") {
      return { kind: "ambiguous", alternatives: outcome.alternatives };
    }
    if (outcome.kind === "unique") {
      const picked = outcome.stat;
      const negated = outcome.negated;
      let values: number[];
      let primary: number | null;
      let resolvedRollTarget: RollTarget | null;
      let resolvedCapability: StatValueCapability;
      let allowPresenceEq = false;

      if (outcome.matchKind.kind === "direct") {
        const placeholderVals: number[] = [];
        picked.placeholderSlots.forEach((isPlaceholder, idx) => {
          if (isPlaceholder && idx < rawVals.length) {
            placeholderVals.push(rawVals[idx]);
          }
        });
        const fin = finalizeMatchedValuesStrictTs(
          placeholderVals,
          picked.isSingleNumericRange,
          negated,
        );
        values = fin.values;
        primary = fin.primary;
        resolvedRollTarget = rollTarget(picked) ?? null;
        resolvedCapability = picked.valueCapability;
      } else if (outcome.matchKind.kind === "singularArticleCount") {
        const val = negated ? -outcome.matchKind.value : outcome.matchKind.value;
        values = [val];
        primary = val;
        resolvedRollTarget =
          outcome.matchKind.tokenIdx <= 65535
            ? {
                kind: "single",
                firstToken: outcome.matchKind.tokenIdx,
                lastToken: outcome.matchKind.tokenIdx,
              }
            : null;
        resolvedCapability = "numeric";
        allowPresenceEq = true;
      } else {
        const clampedIdx = Math.min(outcome.matchKind.insertIdx, rawVals.length);
        const synth = [...rawVals.slice(0, clampedIdx), 1, ...rawVals.slice(clampedIdx)];
        const placeholderVals: number[] = [];
        picked.placeholderSlots.forEach((isPlaceholder, idx) => {
          if (isPlaceholder && idx < synth.length) {
            placeholderVals.push(synth[idx]);
          }
        });
        const fin = finalizeMatchedValuesStrictTs(
          placeholderVals,
          picked.isSingleNumericRange,
          negated,
        );
        values = fin.values;
        primary = fin.primary;
        resolvedRollTarget = null;
        resolvedCapability = picked.valueCapability;
      }

      const matchProvenance: StatMatchProvenance = grp === g ? "sameGroup" : "fallback";
      const explicitStatId =
        matchProvenance === "sameGroup" && isInclusiveExplicitDomain(g)
          ? resolveDevExplicitEquivalent(index, picked, allowPresenceEq)
          : null;
      return {
        kind: "matched",
        match: {
          statId: picked.id,
          sourceGroup: g,
          matchedGroup: picked.group,
          matchProvenance,
          explicitStatId,
          statText: picked.text,
          negated,
          values,
          rollTarget: resolvedRollTarget,
          primaryValue: primary,
          valueCapability: resolvedCapability,
          capturedText: null,
          statOptions: picked.options,
        },
      };
    }
  }

  // Fallback for unlabelled Headhunter stealing enchants parsed in an explicit block
  if (g === "explicit") {
    const hhHit = matchDevTextCaptureEnchant(index, modText);
    if (hhHit) return { kind: "matched", match: hhHit };
  }
  return { kind: "unmatched" };
}

function singularPluralVariantsTs(skeleton: string): string[] {
  const out: string[] = [];
  const seen = new Set<string>([skeleton]);
  const push = (cand: string) => {
    if (!seen.has(cand)) {
      seen.add(cand);
      out.push(cand);
    }
  };
  const pairs: [string, string][] = [
    ["# second", "# seconds"],
    ["# seconds", "# second"],
    ["# charge", "# charges"],
    ["# charges", "# charge"],
    ["# charm slot", "# charm slots"],
    ["# charm slots", "# charm slot"],
    ["# skill", "# skills"],
    ["# skills", "# skill"],
    ["# level", "# levels"],
    ["# levels", "# level"],
    ["# target", "# targets"],
    ["# targets", "# target"],
    ["# projectile", "# projectiles"],
    ["# projectiles", "# projectile"],
    ["# arrow", "# arrows"],
    ["# arrows", "# arrow"],
    ["# bolt", "# bolts"],
    ["# bolts", "# bolt"],
    ["# chain", "# chains"],
    ["# chains", "# chain"],
    ["# time", "# times"],
    ["# times", "# time"],
    ["# stack", "# stacks"],
    ["# stacks", "# stack"],
    ["# metre", "# metres"],
    ["# metres", "# metre"],
    ["# socket", "# sockets"],
    ["# sockets", "# socket"],
    ["# use", "# uses"],
    ["# uses", "# use"],
    ["# totem", "# totems"],
    ["# totems", "# totem"],
    ["# trap", "# traps"],
    ["# traps", "# trap"],
    ["# enemy", "# enemies"],
    ["# enemies", "# enemy"],
  ];
  for (const [from, to] of pairs) {
    if (skeleton.includes(from)) push(skeleton.split(from).join(to));
  }
  let pos = 0;
  while ((pos = skeleton.indexOf("# ", pos)) >= 0) {
    const w1Start = pos + 2;
    for (const cand of wordInflectionVariantsFromTs(skeleton, w1Start)) {
      push(cand);
    }
    pos = w1Start;
  }
  return out;
}

function stripTrailingEmptyParensTs(text: string): string | null {
  const trimmed = text.trimEnd();
  for (const suf of ["()", "( )", "（）"]) {
    if (trimmed.endsWith(suf)) {
      const clean = trimmed.slice(0, trimmed.length - suf.length).trimEnd();
      if (clean) return clean;
    }
  }
  return null;
}

function splitProvenInlineReminderTs(text: string): string | null {
  const trimmed = text.trim();
  const isFullwidth = trimmed.endsWith("）");
  if (!isFullwidth && !trimmed.endsWith(")")) return null;
  const openCh = isFullwidth ? "（" : "(";
  const closeCh = isFullwidth ? "）" : ")";
  let depth = 0;
  let openIdx = -1;
  for (let idx = trimmed.length - 1; idx >= 0; idx--) {
    const ch = trimmed[idx];
    if (ch === closeCh) depth += 1;
    else if (ch === openCh) {
      depth -= 1;
      if (depth === 0) {
        openIdx = idx;
        break;
      }
    }
  }
  if (openIdx <= 0) return null;
  const prefix = trimmed.slice(0, openIdx).trimEnd();
  if (!prefix) return null;
  const inside = trimmed.slice(openIdx + 1, -1).trim();
  const scopes = new Set([
    "local",
    "global",
    "jewel",
    "tablets",
    "flask",
    "charm",
    "weapons",
    "armour",
    "jewellery",
    "gold piles",
  ]);
  if (scopes.has(inside.toLowerCase())) return null;
  const words = inside.split(/\s+/).filter(Boolean).length;
  const hasPunct = /[.,:]/.test(inside);
  return words >= 3 || (words >= 2 && hasPunct) ? prefix : null;
}

function literalNumbersMatchDev(s: DevCompiledStat, modNumbers: number[]): boolean {
  if (modNumbers.length !== s.placeholderSlots.length) return false;
  if (s.literalNumbers.length === 0) return true;
  return s.literalNumbers.every(
    ([slotIdx, expected]) =>
      slotIdx < modNumbers.length && Math.abs(modNumbers[slotIdx] - expected) <= 1e-6,
  );
}

function disambiguateUnlabelledDuplicateStatTs(
  candidates: DevCompiledStat[],
  skel: string,
  tcRaw: string,
): DevCompiledStat | null {
  const tc = tcRaw.trim().toLowerCase();
  const isWeapon = tc.startsWith("weapon");
  const isSceptre = tc === "weapon.sceptre";
  const isArmour = tc.startsWith("armour") && tc !== "armour.quiver";
  let preferredSuffix: string | null = null;
  switch (skel.trim()) {
    case "#% increased critical hit chance":
      preferredSuffix =
        isWeapon && !["weapon.wand", "weapon.staff", "weapon.sceptre"].includes(tc)
          ? "stat_2375316951"
          : "stat_587431675";
      break;
    case "# to spirit":
      preferredSuffix = isSceptre ? "stat_2704225257" : "stat_3981240776";
      break;
    case "#% increased spirit":
      preferredSuffix = isSceptre ? "stat_3984865854" : "stat_1416406066";
      break;
    case "has # charm slot":
    case "has # charm slots":
      preferredSuffix = "stat_1416292992";
      break;
    case "# to maximum runic ward":
      preferredSuffix = isArmour ? "stat_774059442" : "stat_3336230913";
      break;
    case "# to all attributes":
      preferredSuffix = "stat_1379411836";
      break;
    case "#% more spell damage":
      preferredSuffix = "stat_2886964002";
      break;
  }
  if (preferredSuffix) {
    const found = candidates.find((c) => {
      const dot = c.id.indexOf(".");
      return dot > 0 && c.id.slice(dot + 1) === preferredSuffix;
    });
    if (found) return found;
  }
  return null;
}

function classifyLocalStatDomain(skel: string): "weapon_only" | "armour_only" | "category_default" {
  const s = skel.trim();
  if (
    s === "#% increased attack speed" ||
    s === "# to accuracy rating" ||
    s === "#% increased accuracy rating" ||
    s === "#% increased physical damage" ||
    s === "#% to critical hit chance" ||
    s === "#% increased critical hit chance" ||
    (s.startsWith("adds # to # ") &&
      s.endsWith(" damage") &&
      !s.includes("to attacks") &&
      !s.includes("to spells"))
  ) {
    return "weapon_only";
  }
  if (
    s === "# to armour" ||
    s === "#% increased armour" ||
    s === "# to evasion rating" ||
    s === "#% increased evasion rating" ||
    s === "# to maximum energy shield" ||
    s === "#% increased energy shield" ||
    s === "#% increased maximum energy shield" ||
    s === "#% increased block chance" ||
    s === "# to block chance" ||
    s === "# to ward" ||
    s === "#% increased ward" ||
    s === "# to runic ward" ||
    s === "#% increased runic ward" ||
    s.startsWith("#% increased armour,") ||
    s.startsWith("#% increased armour and ") ||
    s.startsWith("#% increased evasion and ")
  ) {
    return "armour_only";
  }
  return "category_default";
}

function preferredScopesForStat(skel: string, tc: string): string[] {
  const domain = classifyLocalStatDomain(skel);
  const isWeapon = tc.startsWith("weapon");
  const isArmour = tc.startsWith("armour") && tc !== "armour.quiver";
  if (domain === "weapon_only") {
    return isWeapon
      ? ["Local", "Weapons", "Default", "Global"]
      : tc.startsWith("accessory") || tc === "armour.quiver"
        ? ["Default", "Global", "Jewellery", "Local"]
        : tc === "jewel"
          ? ["Jewel", "Default", "Global", "Local"]
          : tc === "flask.charm"
            ? ["Charm", "Default", "Global", "Local"]
            : tc.startsWith("flask")
              ? ["Flask", "Default", "Global", "Local"]
              : ["Default", "Global", "Armour", "Local"];
  }
  if (domain === "armour_only") {
    return isArmour
      ? ["Local", "Armour", "Default", "Global"]
      : tc.startsWith("accessory") || tc === "armour.quiver"
        ? ["Default", "Global", "Jewellery", "Local"]
        : tc === "jewel"
          ? ["Jewel", "Default", "Global", "Local"]
          : isWeapon
            ? ["Default", "Global", "Weapons", "Local"]
            : ["Default", "Global", "Local"];
  }
  return isWeapon
    ? ["Local", "Weapons", "Default", "Global"]
    : isArmour
      ? ["Local", "Armour", "Default", "Global"]
      : tc.startsWith("accessory") || tc === "armour.quiver"
        ? ["Jewellery", "Global", "Default", "Local"]
        : tc === "jewel"
          ? ["Jewel", "Default", "Global"]
          : tc === "flask.charm"
            ? ["Charm", "Default", "Flask"]
            : tc.startsWith("flask")
              ? ["Flask", "Default"]
              : tc === "map.tablet"
                ? ["Tablets", "Default", "Gold Piles"]
                : ["Global", "Default", "Gold Piles", "Local"];
}

type DevCandidateSelection =
  | { kind: "unique"; stat: DevCompiledStat }
  | { kind: "ambiguous"; alternatives: StatAlternativeMatch[] }
  | { kind: "none" };

function buildSortedAlternativesTs(cands: DevCompiledStat[]): StatAlternativeMatch[] {
  const byId = new Map<string, StatAlternativeMatch>();
  for (const c of cands) {
    if (!byId.has(c.id)) {
      byId.set(c.id, {
        statId: c.id,
        explicitStatId: null,
        statText: c.text,
        rollTarget: rollTarget(c),
        group: c.group,
        scope: c.scope === "Default" ? null : c.scope,
        valueCapability: c.valueCapability,
        options: c.options,
      });
    }
  }
  return [...byId.values()].sort((a, b) => a.statId.localeCompare(b.statId));
}

function dedupeByStatIdTs(cands: DevCompiledStat[]): DevCompiledStat[] {
  const seen = new Set<string>();
  const out: DevCompiledStat[] = [];
  for (const c of cands) {
    if (!seen.has(c.id)) {
      seen.add(c.id);
      out.push(c);
    }
  }
  return out;
}

function lookupDevCandidateDetailed(
  map: Map<string, DevCompiledStat[]>,
  group: string,
  skel: string,
  modNumbers: number[],
  tc: string,
  collapsedMap?: Map<string, DevCompiledStat[]>,
  predicate?: (s: DevCompiledStat) => boolean,
  skipDefaultLiteralCheck = false,
): DevCandidateSelection {
  const list =
    map.get(`${group}::${skel}`) ??
    collapsedMap?.get(`${group}::${skel.replace(/\n/g, " ")}`);
  if (!list || list.length === 0) return { kind: "none" };
  const valid = dedupeByStatIdTs(
    list.filter(
      (s) =>
        (!predicate || predicate(s)) &&
        (skipDefaultLiteralCheck || literalNumbersMatchDev(s, modNumbers)),
    ),
  );
  if (valid.length === 0) return { kind: "none" };
  if (valid.length === 1) return { kind: "unique", stat: valid[0] };
  const maxLit = Math.max(...valid.map((s) => s.literalNumbers.length));
  const top = valid.filter((s) => s.literalNumbers.length === maxLit);
  if (top.length === 1) return { kind: "unique", stat: top[0] };
  const order = preferredScopesForStat(skel, tc);
  for (const sc of order) {
    const scopeHits = top.filter((s) => s.scope === sc);
    if (scopeHits.length === 0) continue;
    if (scopeHits.length === 1) return { kind: "unique", stat: scopeHits[0] };
    const disamb = disambiguateUnlabelledDuplicateStatTs(scopeHits, skel, tc);
    if (disamb) return { kind: "unique", stat: disamb };
    return { kind: "ambiguous", alternatives: buildSortedAlternativesTs(scopeHits) };
  }
  const disamb = disambiguateUnlabelledDuplicateStatTs(top, skel, tc);
  if (disamb) return { kind: "unique", stat: disamb };
  return { kind: "ambiguous", alternatives: buildSortedAlternativesTs(top) };
}

async function ensureDevCurrencyRatesLoaded(league: string): Promise<void> {
  const econ = useEconomyStore.getState();
  const key = categoryCacheKey(league, "currency");
  const snap = econ.categories[key];
  const rate = snap?.rates.divineToExalt;
  if (!snap || snap.isStale || Date.now() / 1000 - snap.fetchedAt >= 1800 || !rate || !Number.isFinite(rate) || rate <= 0) {
    await econ.loadCategory(league, "currency", Boolean(snap));
  }
}

export function isEquipmentItemTs(item: ParsedPoe2Item): boolean {
  const tc = (item.tradeCategory ?? "").trim().toLowerCase();
  if (
    tc.startsWith("armour.") ||
    tc.startsWith("weapon.") ||
    tc.startsWith("accessory.") ||
    tc.startsWith("flask.") ||
    tc.startsWith("map.") ||
    tc.startsWith("sanctum.") ||
    ["armour", "weapon", "accessory", "flask", "jewel", "map", "sanctum"].includes(tc)
  ) {
    return true;
  }
  const cls = item.itemClass.trim().toLowerCase();
  if (
    cls.includes("armour") ||
    cls.includes("helmet") ||
    cls.includes("glove") ||
    cls.includes("boot") ||
    cls.includes("shield") ||
    cls.includes("buckler") ||
    cls.includes("focus") ||
    cls.includes("foci") ||
    cls.includes("quiver") ||
    cls.includes("ring") ||
    cls.includes("amulet") ||
    cls.includes("belt") ||
    cls.includes("jewel") ||
    cls.includes("flask") ||
    cls.includes("charm") ||
    cls.includes("sword") ||
    cls.includes("axe") ||
    cls.includes("mace") ||
    cls.includes("dagger") ||
    cls.includes("claw") ||
    cls.includes("bow") ||
    cls.includes("crossbow") ||
    cls.includes("staff") ||
    cls.includes("staves") ||
    cls.includes("wand") ||
    cls.includes("sceptre") ||
    cls.includes("spear") ||
    cls.includes("flail") ||
    cls.includes("talisman") ||
    (cls.includes("trap") && !cls.includes("gem")) ||
    cls.includes("waystone") ||
    cls.includes("tablet") ||
    cls.includes("relic")
  ) {
    return true;
  }
  if (item.rarity === "Unique" || item.rarity === "Rare" || item.rarity === "Magic") {
    return true;
  }
  return ["Weapons", "Armour", "Accessories", "Jewels", "Flasks", "Waystones", "Uniques"].includes(
    item.category,
  );
}

export function inferDevExchangeCategory(item: ParsedPoe2Item): string | null {
  if (isEquipmentItemTs(item)) return null;

  const n = item.name.trim().toLowerCase();
  const b = item.baseType.trim().toLowerCase();
  const cls = item.itemClass.trim().toLowerCase();

  if (n.startsWith("uncut ") || b.startsWith("uncut ")) return "uncut-gems";
  // Ordinary Support Gems (Scattered Fragments, Toxic Residue) are NOT on poe.ninja's
  // LineageSupportGems exchange feed; route them cleanly to Trade2!
  if (item.rarity === "Gem" || cls.includes("gem")) {
    if (cls.includes("lineage") || n.includes("lineage")) return "gems";
    return null;
  }
  if (
    n.includes("verisium") ||
    b.includes("verisium") ||
    n.includes("alloy") ||
    b.includes("alloy") ||
    n.includes("starlit ore") ||
    b.includes("starlit ore") ||
    n.includes("crest of the ") ||
    b.includes("crest of the ")
  ) {
    return "verisium";
  }
  if (
    n.includes("bloodvial") ||
    b.includes("bloodvial") ||
    n.includes("bloodstone") ||
    b.includes("bloodstone") ||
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
    return "forgemarks";
  }
  if (n.includes("soul core") || b.includes("soul core")) return "soul-cores";
  if (n.includes("idol") || b.includes("idol") || cls.includes("idol")) return "idols";
  if (
    (n.includes("rune") || b.includes("rune") || cls.includes("socketable") || cls.includes("rune")) &&
    !n.includes("runemastered") &&
    !b.includes("runemastered") &&
    !n.includes("runeforged") &&
    !b.includes("runeforged")
  ) {
    return "runes";
  }
  if (n.includes("essence")) return "essences";
  if (n.includes("distilled ") || n.includes("simulacrum splinter")) return "delirium";
  if (n.includes("catalyst") || n.includes("breach splinter")) return "breach";
  if (n.startsWith("omen ") || n.includes("omen of ") || cls.includes("omen")) return "ritual";
  if (
    n.includes("artifact") ||
    n.includes("exotic coinage") ||
    n.includes("logbook") ||
    n.includes("blazing flux") ||
    n.includes("chilling flux") ||
    n.includes("crackling flux") ||
    n.includes("void flux") ||
    n.includes("perfect flux") ||
    n.includes("thaumaturgic flux")
  ) {
    return "expedition";
  }
  if (n.includes("abyss") || n.includes("preserved ")) return "abyss";
  if (
    n.includes("fragment") ||
    n.includes("reliquary key") ||
    n.includes("breachstone") ||
    n.includes("audience with the king") ||
    n.includes("splinter")
  ) {
    return "fragments";
  }
  if (item.rarity === "Currency" || item.category === "Currency") return "currency";
  return null;
}

async function ensureDevExchangeCategoryLoaded(league: string, cat: string): Promise<void> {
  const econ = useEconomyStore.getState();
  const key = categoryCacheKey(league, cat);
  const snap = econ.categories[key];
  if (!snap || snap.isStale || Date.now() / 1000 - snap.fetchedAt >= 1800) {
    await econ.loadCategory(league, cat, false);
  }
}

async function resolveDevFastValuation(
  league: string,
  item: ParsedPoe2Item,
): Promise<QuickValuation | null> {
  const inferredCat = inferDevExchangeCategory(item);
  if (!inferredCat) return null;

  await ensureDevCurrencyRatesLoaded(league);
  if (inferredCat !== "currency") {
    await ensureDevExchangeCategoryLoaded(league, inferredCat);
  }

  let econ = useEconomyStore.getState();
  const stack = Math.max(1, item.stackSize);
  const nameLow = normalizeUniqueLookupKey(item.name);
  const currency = econ.categories[categoryCacheKey(league, "currency")];
  if (!currency || currency.isStale || Date.now() / 1000 - currency.fetchedAt >= 1800) return null;
  const rates = currency.rates;
  const d2e = rates.divineToExalt;
  if (!d2e || d2e <= 0 || !Number.isFinite(d2e)) return null;
  const d2c = rates?.divineToChaos && rates.divineToChaos > 0 ? rates.divineToChaos : null;
  const d2a = rates?.divineToAnnul && rates.divineToAnnul > 0 ? rates.divineToAnnul : null;

  if (nameLow === "divine orb" && d2e > 0) {
    return {
      source: "poe.ninja",
      unitExalt: d2e,
      unitDivine: 1,
      unitChaos: d2c,
      unitAnnul: d2a,
      exaltPerDivine: d2e,
      stackSize: stack,
      stackExalt: d2e * stack,
      stackDivine: stack,
      category: "Currency",
      iconUrl:
        "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lNb2RWYWx1ZXMiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/2986e220b3/CurrencyModValues.png",
      isExchangeFastPath: true,
    };
  }
  if (nameLow === "exalted orb" && d2e > 0) {
    return {
      source: "poe.ninja",
      unitExalt: 1,
      unitDivine: 1 / d2e,
      unitChaos: d2c ? d2c / d2e : null,
      unitAnnul: d2a ? d2a / d2e : null,
      exaltPerDivine: d2e,
      stackSize: stack,
      stackExalt: stack,
      stackDivine: stack / d2e,
      category: "Currency",
      iconUrl:
        "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvQ3VycmVuY3kvQ3VycmVuY3lBZGRNb2RUb1JhcmUiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/ad7c366789/CurrencyAddModToRare.png",
      isExchangeFastPath: true,
    };
  }

  const findInLoaded = () => {
    for (const snap of Object.values(econ.categories)) {
      if (snap.league !== league || snap.isStale || Date.now() / 1000 - snap.fetchedAt >= 1800) continue;
      const hit = snap.items.find((r) => normalizeUniqueLookupKey(r.name) === nameLow);
      if (hit) {
        const uEx = hit.priceExalt ?? (d2e > 0 ? hit.priceDivine * d2e : 0);
        if (uEx > 0) {
          return {
            source: "poe.ninja",
            unitExalt: uEx,
            unitDivine: hit.priceDivine,
            unitChaos: hit.priceChaos ?? (d2c ? hit.priceDivine * d2c : null),
            unitAnnul: hit.priceAnnul ?? (d2a ? hit.priceDivine * d2a : null),
            exaltPerDivine: d2e > 0 ? d2e : null,
            stackSize: stack,
            stackExalt: uEx * stack,
            stackDivine: hit.priceDivine * stack,
            sparkline7d: hit.sparklinePoints,
            change7dPercent: hit.change7dPercent,
            volume24h: hit.volume24h > 0 ? hit.volume24h : null,
            fetchedAt: snap.fetchedAt,
            category: hit.category,
            iconUrl: hit.iconUrl,
            isExchangeFastPath: true,
          } satisfies QuickValuation;
        }
      }
    }
    return null;
  };

  let hit = findInLoaded();
  if (!hit && inferredCat === "currency") {
    await ensureDevExchangeCategoryLoaded(league, "verisium");
    await ensureDevExchangeCategoryLoaded(league, "forgemarks");
    econ = useEconomyStore.getState();
    hit = findInLoaded();
  }
  return hit;
}

export function buildDevSuggestedFilters(
  item: ParsedPoe2Item,
  relaxPct = 0.1,
): PriceCheckFilterState {
  const isUnique = item.rarity === "Unique";
  const isWaystone = item.tradeCategory === "map.waystone";
  const isGem = item.rarity === "Gem";
  const normalBase = isNormalBase(item);
  const extraSockets = hasExtraAugmentSockets(item);
  const exceptional = ["Normal", "Magic"].includes(item.rarity) && !item.corrupted && !item.twiceCorrupted &&
    (extraSockets || (item.quality ?? 0) > 20 || item.name.toLowerCase().startsWith("exceptional "));

  const mods: PriceCheckModFilter[] = [];
  const twins: PriceCheckModFilter[] = [];
  const ambiguousRows: PriceCheckModFilter[] = [];
  item.mods.forEach((m, modIdx) => {
    if (!m.statId) {
      if (m.ambiguousMatches && m.ambiguousMatches.length > 0) {
        ambiguousRows.push({
          statId: "",
          explicitStatId: null,
          useExplicitStat: false,
          enabled: false,
          min: null,
          max: null,
          option: null,
          valueCapability: "presenceOnly",
          ambiguousMatches: m.ambiguousMatches,
          statOptions: [],
          sourceModIndex: modIdx,
          isFracturedTwin: false,
        });
      }
      return;
    }
    const cap: StatValueCapability =
      m.valueCapability ??
      (m.primaryValue !== null ? "numeric" : "presenceOnly");
    const numericAllowed = cap === "numeric" || cap === "numericAndOption";
    const bounds = numericAllowed
      ? relaxedBoundsForMod(m.primaryValue, Boolean(m.negated), isTabletUsageMod(item, m) || isVaalOverroll(item, m), relaxPct)
      : { min: null, max: null };
    const isVariant =
      m.statId.includes("|") || isHeadhunterStealingEnchantId(m.statId);
    const defaultAnyExplicit =
      Boolean(m.explicitStatId) &&
      (m.group === "crafted" || m.group === "fractured" || m.group === "desecrated");
    mods.push({
      statId: m.statId,
      explicitStatId: m.explicitStatId,
      // Default to inclusive `explicit.stat_*` ("Any") whenever available so pricing
      // matches equivalent rolls regardless of crafted/fractured/desecrated origin;
      // origin-specific filtering is opt-in (or enabled by Crafting Base for fractured bases).
      useExplicitStat: defaultAnyExplicit,
      enabled: isUnique && isVariant,
      min: bounds.min,
      max: bounds.max,
      option: m.matchedOptionId ?? null,
      valueCapability: cap,
      ambiguousMatches: [],
      statOptions: m.statOptions ?? [],
      sourceModIndex: modIdx,
      isFracturedTwin: false,
    });
  });
  void twins;
  mods.push(...ambiguousRows);

  return {
    matchBaseType: exceptional || isValueBearingBaseType(item),
    rarityFilter: priceCheckRarity(item),
    minItemLevel: (normalBase && (item.itemLevel ?? 0) > 0) || (exceptional && (item.itemLevel ?? 0) >= 81)
      ? item.itemLevel : null,
    minQuality: normalBase || (exceptional && (item.quality ?? 0) > 20) || (isGem && (item.quality ?? 0) >= 15)
      ? item.quality : null,
    minDps: null,
    minPdps: null,
    minEdps: null,
    minArmour: null,
    minEvasion: null,
    minEnergyShield: null,
    minRunicWard: null,
    minBlock: null,
    minSpirit: null,
    minSockets: normalBase || (exceptional && extraSockets) ? item.sockets : null,
    minWaystoneTier: isWaystone ? item.waystoneStats?.tier ?? null : null,
    maxWaystoneTier: null,
    minWaystoneRevives: null,
    maxWaystoneRevives: null,
    minWaystoneIir: null,
    maxWaystoneIir: null,
    minWaystonePackSize: null,
    maxWaystonePackSize: null,
    minWaystoneMonsterRarity: null,
    maxWaystoneMonsterRarity: null,
    minWaystoneMonsterEffectiveness: null,
    maxWaystoneMonsterEffectiveness: null,
    minWaystoneDropChance: null,
    maxWaystoneDropChance: null,
    maxGemLevel: null,
    maxGemSockets: null,
    sanctified: "any",
    mirrored: "any",
    minGemLevel: isGem ? item.gemLevel : null,
    minGemSockets: isGem ? item.gemSockets : null,
    corrupted: item.twiceCorrupted ? "yes" : item.corrupted ? "any" : "no",
    twiceCorrupted: item.twiceCorrupted ? "yes" : "any",
    fractured: "any",
    identified: item.unidentified ? "no" : "any",
    minUnidentifiedTier: item.unidentified ? (item.unidentifiedTier ?? null) : null,
    maxUnidentifiedTier: null,
    saleMode: loadSavedSaleMode(),
    mods,
  };
}

let activeDevSearchAbort: AbortController | null = null;
const DEV_SEARCH_TIMEOUT_MS = 12_000;

async function fetchWithTimeout(
  url: string,
  init: RequestInit,
  controller: AbortController,
): Promise<Response> {
  const timer = window.setTimeout(() => controller.abort(), DEV_SEARCH_TIMEOUT_MS);
  try {
    return await fetch(url, { ...init, signal: controller.signal });
  } finally {
    window.clearTimeout(timer);
  }
}

export function validateWaystoneMapFiltersTs(f: PriceCheckFilterState): void {
  const check = (label: string, lo?: number | null, hi?: number | null) => {
    if (lo !== null && lo !== undefined && (!Number.isFinite(lo) || lo < 0)) {
      throw new Error(`Invalid ${label} minimum bound.`);
    }
    if (hi !== null && hi !== undefined && (!Number.isFinite(hi) || hi < 0)) {
      throw new Error(`Invalid ${label} maximum bound.`);
    }
    if (lo !== null && lo !== undefined && hi !== null && hi !== undefined && lo > hi) {
      throw new Error(`Invalid ${label} range: min (${lo}) cannot exceed max (${hi}).`);
    }
  };
  check("Waystone Tier", f.minWaystoneTier, f.maxWaystoneTier);
  check("Waystone Revives", f.minWaystoneRevives, f.maxWaystoneRevives);
  check("Item Rarity", f.minWaystoneIir, f.maxWaystoneIir);
  check("Pack Size", f.minWaystonePackSize, f.maxWaystonePackSize);
  check("Monster Rarity", f.minWaystoneMonsterRarity, f.maxWaystoneMonsterRarity);
  check(
    "Monster Effectiveness",
    f.minWaystoneMonsterEffectiveness,
    f.maxWaystoneMonsterEffectiveness,
  );
  check("Waystone Drop Chance", f.minWaystoneDropChance, f.maxWaystoneDropChance);
}

export function validatePriceCheckFiltersTs(
  f: PriceCheckFilterState,
  supportedMapFilters?: ReadonlySet<string>,
): void {
  validateWaystoneMapFiltersTs(f);
  const signed = [f.minItemLevel, f.maxItemLevel, f.minRequiresLevel, f.maxRequiresLevel, f.minQuality, f.maxQuality];
  const unsigned = [f.minSockets, f.maxSockets, f.minGemLevel, f.maxGemLevel, f.minGemSockets, f.maxGemSockets,
    f.minWaystoneTier, f.maxWaystoneTier, f.minWaystoneRevives, f.maxWaystoneRevives,
    f.minUnidentifiedTier, f.maxUnidentifiedTier];
  if (signed.some(n => n != null && (!Number.isInteger(n) || n > 2147483647)) ||
      unsigned.some(n => n != null && (!Number.isInteger(n) || n > 4294967295))) {
    throw new Error("Use whole numbers within the property range.");
  }
  const ranges: [number | null | undefined, number | null | undefined, number][] = [
    [f.minItemLevel, f.maxItemLevel, 1],
    [f.minRequiresLevel, f.maxRequiresLevel, 1],
    [f.minQuality, f.maxQuality, 0],
    [f.minSockets, f.maxSockets, 0],
    [f.minGemLevel, f.maxGemLevel, 1],
    [f.minGemSockets, f.maxGemSockets, 0],
    [f.minUnidentifiedTier, f.maxUnidentifiedTier, 1],
    [f.minWaystoneTier, f.maxWaystoneTier, 1],
    [f.minArmour, f.maxArmour, 0],
    [f.minEvasion, f.maxEvasion, 0],
    [f.minEnergyShield, f.maxEnergyShield, 0],
    [f.minRunicWard, f.maxRunicWard, 0],
    [f.minSpirit, f.maxSpirit, 0],
    [f.minBlock, f.maxBlock, 0],
    [f.minDps, f.maxDps, 0],
    [f.minPdps, f.maxPdps, 0],
    [f.minEdps, f.maxEdps, 0],
    [f.minAps, f.maxAps, 0],
    [f.minCrit, f.maxCrit, 0],
  ];
  for (const [lo, hi, floor] of ranges) {
    if ([lo, hi].some(v => v != null && (!Number.isFinite(v) || v < floor)) ||
        (lo != null && hi != null && lo > hi)) throw new Error("Invalid property range.");
  }
  for (const c of f.combinedMods ?? []) {
    if (!c.enabled) continue;
    const invalid = c.mode === "count"
      ? c.perStatMin != null && !Number.isFinite(c.perStatMin)
      : [c.min, c.max].some(v => v != null && !Number.isFinite(v)) ||
        (c.min != null && c.max != null && c.min > c.max);
    if (invalid) throw new Error("Invalid combined modifier range.");
  }

  if (supportedMapFilters && supportedMapFilters.size > 0) {
    const mapChecks: [string, string, boolean][] = [
      ["map_tier", "Waystone Tier", f.minWaystoneTier != null || f.maxWaystoneTier != null],
      ["map_revives", "Waystone Revives", f.minWaystoneRevives != null || f.maxWaystoneRevives != null],
      ["map_iir", "Waystone Item Rarity", f.minWaystoneIir != null || f.maxWaystoneIir != null],
      ["map_packsize", "Waystone Pack Size", f.minWaystonePackSize != null || f.maxWaystonePackSize != null],
      [
        "map_rare_monsters",
        "Waystone Monster Rarity",
        f.minWaystoneMonsterRarity != null || f.maxWaystoneMonsterRarity != null,
      ],
      [
        "map_magic_monsters",
        "Waystone Monster Effectiveness",
        f.minWaystoneMonsterEffectiveness != null || f.maxWaystoneMonsterEffectiveness != null,
      ],
      [
        "map_bonus",
        "Waystone Drop Chance",
        f.minWaystoneDropChance != null || f.maxWaystoneDropChance != null,
      ],
    ];
    for (const [key, label, isSet] of mapChecks) {
      if (isSet && !supportedMapFilters.has(key)) {
        throw new Error(`${label} filter is unavailable in the active trade catalog.`);
      }
    }
  }

  const coveredMembers = new Set<number>();
  for (const c of f.combinedMods ?? []) {
    if (c.enabled && (c.statEntries.length > 0 || c.pseudoStatId)) {
      for (const idx of c.memberModIndices) coveredMembers.add(idx);
    }
  }

  for (const m of f.mods) {
    if (!m.enabled) continue;
    if (typeof m.sourceModIndex === "number" && coveredMembers.has(m.sourceModIndex)) continue;
    const chosenId = (m.useExplicitStat && m.explicitStatId ? m.explicitStatId : m.statId).trim();
    if (!chosenId) {
      throw new Error("Resolve or disable ambiguous modifiers before searching.");
    }
    if (m.min !== null && m.min !== undefined && !Number.isFinite(m.min)) {
      throw new Error("Invalid modifier minimum bound.");
    }
    if (m.max !== null && m.max !== undefined && !Number.isFinite(m.max)) {
      throw new Error("Invalid modifier maximum bound.");
    }
    if (m.min !== null && m.min !== undefined && m.max !== null && m.max !== undefined && m.min > m.max) {
      throw new Error(`Invalid modifier range: min (${m.min}) cannot exceed max (${m.max}).`);
    }
    if (m.option !== undefined && m.option !== null) {
      const validType =
        (typeof m.option === "number" && Number.isFinite(m.option)) ||
        (typeof m.option === "string" && m.option.trim().length > 0);
      if (!validType) {
        throw new Error("Select a valid modifier option before searching.");
      }
      if (m.statOptions && m.statOptions.length > 0 && !m.statOptions.some((o) => o.id === m.option)) {
        throw new Error("Selected modifier option is not in the active trade catalog.");
      }
    } else if (m.valueCapability === "optionOnly") {
      throw new Error("Select an option for the enabled modifier before searching.");
    }
  }
}

export function buildPriceCheckStatFilterRowTs(
  m: PriceCheckModFilter,
  effectivelyEnabled: boolean,
  includeDisabled: boolean,
): Record<string, unknown> | null {
  if (!effectivelyEnabled && !includeDisabled) return null;
  const chosenId = (m.useExplicitStat && m.explicitStatId ? m.explicitStatId : m.statId).trim();
  if (!chosenId) return null;

  const cap: StatValueCapability = m.valueCapability ?? "numeric";
  const numericAllowed = cap === "numeric" || cap === "numericAndOption";
  const optionAllowed = cap === "optionOnly" || cap === "numericAndOption";

  const val: Record<string, unknown> = {};
  if (numericAllowed) {
    if (m.min !== null && m.min !== undefined && Number.isFinite(m.min)) val.min = m.min;
    if (m.max !== null && m.max !== undefined && Number.isFinite(m.max)) val.max = m.max;
  }
  if (optionAllowed && m.option !== null && m.option !== undefined) {
    const validScalar =
      (typeof m.option === "number" && Number.isFinite(m.option)) ||
      (typeof m.option === "string" && m.option.trim().length > 0);
    if (validScalar) val.option = m.option;
  }

  return Object.keys(val).length > 0
    ? { id: chosenId, value: val, disabled: !effectivelyEnabled }
    : { id: chosenId, disabled: !effectivelyEnabled };
}

export function buildSafeTradeSiteUrlForLocale(
  league: string,
  matchingPublicUrl: string,
  queryJson?: string | null,
  sourceLocale: ClientLocale = "en",
): string {
  const origin = (globalTrade2SearchOriginForLocale(sourceLocale) ?? "https://www.pathofexile.com").replace(
    /\/+$/,
    "",
  );
  if (queryJson && queryJson.trim().startsWith("{")) {
    const qUrl = `${origin}/trade2/search/poe2/${encodeURIComponent(league)}?q=${encodeURIComponent(
      queryJson.trim(),
    )}`;
    if (qUrl.length <= 1900) return qUrl;
    if (matchingPublicUrl && matchingPublicUrl.trim()) return matchingPublicUrl.trim();
    // Over 1,900 chars without an exact-matching public query ID (e.g. edited query or 429):
    // preserve the full encoded ?q= without truncation or resubmission.
    return qUrl;
  }
  return matchingPublicUrl;
}

async function devExecuteLiveSearch(
  req: PriceCheckSearchRequest,
): Promise<PriceCheckSearchResponse> {
  const sourceLocale = req.sourceLocale ?? "en";
  const origin = globalTrade2SearchOriginForLocale(sourceLocale);
  if (!origin) {
    throw new Error(
      unsupportedSearchMessage(sourceLocale) ??
        "Price Check cannot search this game language on the global league.",
    );
  }
  const cached = await ensureDevStaticCache(sourceLocale).catch(() => null);
  const supportedMaps = cached && cached.mapFilterIds.size > 0 ? cached.mapFilterIds : undefined;
  validatePriceCheckFiltersTs(req.filters, supportedMaps);
  validateMiscCapabilities(req.filters, cached?.miscFilterIds);
  if (activeDevSearchAbort) {
    activeDevSearchAbort.abort();
  }
  const hasActiveWeightCombined = (req.filters.combinedMods ?? []).some((c) => {
    if (!c.enabled || c.mode === "count") return false;
    const usesDirect =
      Boolean(c.pseudoStatId?.trim()) || (Boolean(c.isSameStatMerge) && Boolean(c.singleStatId?.trim()));
    return !usesDirect && c.statEntries.length > 0;
  });

  if (hasActiveWeightCombined) throw new Error("Switch to Count and search again.");
  const controller = new AbortController();
  activeDevSearchAbort = controller;
  const supportedMisc = cached && cached.miscFilterIds.size > 0 ? cached.miscFilterIds : undefined;
  const queryJson = JSON.stringify(
    buildDevSearchPayload(req, false, supportedMaps, false, supportedMisc),
  );
  let warning: string | null = null;
  const encLeague = encodeURIComponent(req.league);
  const cleanOrigin = origin.replace(/\/+$/, "");

  try {
    const localeParam = encodeURIComponent(sourceLocale);
    const searchResp = await fetchWithTimeout(
      `/ev-proxy/poe2-trade/api/trade2/search/poe2/${encLeague}?locale=${localeParam}`,
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json",
          "X-ExileVault-Locale": sourceLocale,
        },
        body: queryJson,
      },
      controller,
    );

    if (searchResp.status === 429) {
      const retryHdr = Number.parseInt(searchResp.headers.get("retry-after") ?? "", 10);
      const retrySecs = Number.isFinite(retryHdr) && retryHdr > 0 ? retryHdr : 15;
      const qUrl = `${cleanOrigin}/trade2/search/poe2/${encLeague}?q=${encodeURIComponent(queryJson)}`;
      return {
        league: req.league,
        queryId: "",
        tradeUrl: qUrl,
        totalMatches: 0,
        fetchedCount: 0,
        stats: computeDevStats([], null),
        listings: [],
        resolvedIconUrl: "",
        queryJson,
        warning: `Trade is busy — ready in ${retrySecs}s`,
        rateLimited: true,
        retryAfterSecs: retrySecs,
      };
    }

    if (!searchResp.ok) {
      const txt = await searchResp.text();
      let msg = `Trade2 search failed (HTTP ${searchResp.status})`;
      try {
        const errJson = JSON.parse(txt) as { error?: { message?: string } };
        if (errJson?.error?.message) msg = errJson.error.message;
      } catch {
        // ignore
      }
      throw new Error(msg);
    }

    const searchData = (await searchResp.json()) as {
      id: string;
      result?: string[];
      total?: number;
    };
    const publicFallback = `${cleanOrigin}/trade2/search/poe2/${encLeague}/${searchData.id}`;
    const tradeUrl = buildSafeTradeSiteUrlForLocale(
      req.league,
      publicFallback,
      queryJson,
      sourceLocale,
    );
    const ids = (searchData.result ?? []).slice(0, 15);
    await ensureDevCurrencyRatesLoaded(req.league);
    const econ = useEconomyStore.getState();
    const currency = econ.categories[categoryCacheKey(req.league, "currency")];
    const rate = currency?.rates.divineToExalt;
    const rates = currency && !currency.isStale && Date.now() / 1000 - currency.fetchedAt < 1800 &&
      rate && rate > 0 && Number.isFinite(rate) ? currency.rates : {
      primary: "divine",
      secondary: "chaos",
      divineToExalt: null,
      divineToChaos: null,
      divineToAnnul: null,
    };
    const extraExaltMap = buildDevCurrencyExaltMap(req.league, rates);

    const listings: TradeListingRow[] = [];
    let resolvedIconUrl = "";
    let fetchRateLimited = false;
    let fetchRetrySecs: number | null = null;

    for (let i = 0; i < ids.length; i += 10) {
      const chunk = ids.slice(i, i + 10).join(",");
      const fetchResp = await fetchWithTimeout(
        `/ev-proxy/poe2-trade/api/trade2/fetch/${chunk}?query=${encodeURIComponent(searchData.id)}&realm=poe2&locale=${localeParam}`,
        { headers: { "X-ExileVault-Locale": sourceLocale } },
        controller,
      );
      if (fetchResp.status === 429) {
        const retryHdr = Number.parseInt(fetchResp.headers.get("retry-after") ?? "", 10);
        const retrySecs = Number.isFinite(retryHdr) && retryHdr > 0 ? retryHdr : 15;
        fetchRetrySecs = retrySecs;
        if (listings.length === 0) {
          fetchRateLimited = true;
          warning = `Trade is busy — ready in ${retrySecs}s`;
        } else {
          warning = `Showing first ${listings.length} listings (Trade is busy — ready in ${retrySecs}s)`;
        }
        break;
      }
      if (!fetchResp.ok) break;
      const fetchJson = (await fetchResp.json()) as { result?: (Record<string, unknown> | null)[] };
      for (const entry of fetchJson.result ?? []) {
        if (!entry) continue;
        const row = parseDevListing(entry, rates, extraExaltMap);
        if (row) {
          if (!resolvedIconUrl && row.iconUrl) resolvedIconUrl = row.iconUrl;
          listings.push(row);
        }
      }
    }

    const exPrices = listings
      .map((l) => l.valueExalt)
      .filter((v): v is number => v !== null && Number.isFinite(v) && v > 0);
    const stats = computeDevStats(exPrices, rates.divineToExalt);

    if (req.saveHistory && !fetchRateLimited) {
      const existing = loadDevHistory();
      const enriched = JSON.stringify({
        ...req.parsedItem.richMeta,
        rawText: req.parsedItem.rawText,
        sourceLocale,
        market: getLocaleProfile(sourceLocale).market,
      });
      const historyName =
        req.parsedItem.name.trim() ||
        (req.parsedItem.unidentified && req.parsedItem.baseType.trim()
          ? `Unidentified ${req.parsedItem.baseType.trim()}`
          : req.parsedItem.baseType);
      const nextRec: PriceCheckHistoryRecord = {
        id: Date.now(),
        league: req.league,
        itemName: historyName,
        baseType: req.parsedItem.baseType,
        rarity: req.parsedItem.rarity,
        iconUrl: resolvedIconUrl,
        itemLevel: req.parsedItem.itemLevel,
        minExalt: stats.minExalt,
        medianExalt: stats.medianExalt,
        meanExalt: stats.meanExalt,
        medianDivine: stats.medianDivine,
        listingCount: searchData.total ?? 0,
        tradeUrl,
        parsedItemJson: enriched,
        queryJson,
        checkedAt: Math.floor(Date.now() / 1000),
      };
      saveDevHistory([nextRec, ...existing].slice(0, 200));
    }

    return {
      league: req.league,
      queryId: searchData.id,
      tradeUrl,
      totalMatches: searchData.total ?? 0,
      fetchedCount: listings.length,
      stats,
      listings,
      resolvedIconUrl,
      queryJson,
      warning,
      rateLimited: fetchRateLimited,
      retryAfterSecs: fetchRetrySecs,
    };
  } finally {
    if (activeDevSearchAbort === controller) {
      activeDevSearchAbort = null;
    }
  }
}

function proportionalMemberCountMin(
  memberRoll: number,
  cfMin: number | null,
  rawTotal: number,
): number | null {
  if (!Number.isFinite(memberRoll) || memberRoll <= 0) return null;
  const ratio =
    cfMin !== null && Number.isFinite(cfMin) && cfMin > 0 && rawTotal > 0
      ? Math.max(0.1, Math.min(1, cfMin / rawTotal))
      : 0.9;
  const scaled = Math.floor(memberRoll * ratio);
  const clamped = Math.min(scaled, Math.floor(memberRoll));
  return clamped >= 1 ? clamped : 1;
}

function buildCombinedTradeGroup(
  cf: NonNullable<PriceCheckFilterState["combinedMods"]>[number],
  disabledOverride?: boolean,
  forceCountMode = false,
): Record<string, unknown> {
  const disabled = disabledOverride ?? !cf.enabled;
  const seen = new Set<string>();
  const uniqueEntries = cf.statEntries.filter((e) => {
    const id = e.id.trim();
    if (!id || seen.has(id)) return false;
    seen.add(id);
    return true;
  });

  if (forceCountMode || cf.mode === "count") {
    const clampedMin = Math.max(1, Math.min(uniqueEntries.length || 1, Math.round(cf.countMin)));
    return {
      type: "count",
      value: { min: clampedMin },
      filters: uniqueEntries.map((entry) => {
        const entryMin =
          cf.mode !== "count" && typeof entry.memberValue === "number" && Number.isFinite(entry.memberValue)
            ? proportionalMemberCountMin(entry.memberValue, cf.min, cf.totalValue)
            : Number.isFinite(cf.perStatMin)
              ? cf.perStatMin
              : null;
        return {
          id: entry.id,
          ...(entryMin !== null ? { value: { min: entryMin } } : {}),
          disabled: false,
        };
      }),
      disabled,
    };
  }
  const val: Record<string, number> = {};
  if (cf.min !== null && Number.isFinite(cf.min)) val.min = cf.min;
  if (cf.max !== null && Number.isFinite(cf.max)) val.max = cf.max;
  return {
    type: "weight",
    ...(Object.keys(val).length > 0 ? { value: val } : {}),
    filters: uniqueEntries.map((entry) => ({
      id: entry.id,
      value: { weight: entry.weight },
      disabled: false,
    })),
    disabled,
  };
}

function validateMiscCapabilities(f: PriceCheckFilterState, ids?: ReadonlySet<string>) {
  for (const key of ["mirrored", "sanctified"] as const) {
    if ((f[key] ?? "any") !== "any" && !ids?.has(key)) throw new Error("This status is unavailable on Trade.");
  }
  if ((f.fractured ?? "any") !== "any" && ids && !ids.has("fractured_item") && !ids.has("fractured")) {
    throw new Error("The fractured filter is unavailable.");
  }
}

export async function exportPriceCheckToComplexQueryJson(
  league: string,
  item: ParsedPoe2Item,
  f: PriceCheckFilterState,
  sourceLocale: ClientLocale = "en",
): Promise<string> {
  if (isTauriRuntime()) {
    return tauriInvoke<string>("price_check_build_complex_query_json", {
      request: { league, parsedItem: item, filters: f, saveHistory: false, sourceLocale },
    });
  }
  return buildPriceCheckTradeJson(item, f, true, sourceLocale);
}

export function buildPriceCheckTradeJson(
  parsedItem: ParsedPoe2Item,
  filters: PriceCheckFilterState,
  includeDisabledMods = false,
  sourceLocale: ClientLocale = "en",
  capabilities?: Pick<QuickPriceCheckResult, "supportedMiscFilters" | "supportedMapFilters">,
): string {
  const cached = lastValidDevStaticCache.get(sourceLocale);
  const supportedMaps = cached && cached.mapFilterIds.size > 0 ? cached.mapFilterIds : undefined;
  const supportedMisc = cached && cached.miscFilterIds.size > 0 ? cached.miscFilterIds : undefined;
  const maps = capabilities?.supportedMapFilters?.length ? new Set(capabilities.supportedMapFilters) : supportedMaps;
  const misc = capabilities?.supportedMiscFilters ? new Set(capabilities.supportedMiscFilters) : supportedMisc;
  validatePriceCheckFiltersTs(filters, maps);
  validateMiscCapabilities(filters, misc);
  const payload = buildDevSearchPayload(
    {
      league: "",
      parsedItem,
      filters,
      saveHistory: false,
      sourceLocale,
    },
    false,
    maps,
    includeDisabledMods,
    misc,
  );
  return JSON.stringify(payload);
}

export function buildDevSearchPayload(
  req: PriceCheckSearchRequest,
  forceCountMode = false,
  supportedMapFilters?: ReadonlySet<string>,
  includeDisabledMods = false,
  supportedMiscFilters?: ReadonlySet<string>,
): Record<string, unknown> {
  const item = req.parsedItem;
  const f = req.filters;
  const query: Record<string, unknown> = {
    status: { option: f.saleMode || "available" },
  };
  const isUnique = item.rarity === "Unique";
  const isCurrOrGem = item.rarity === "Currency" || item.rarity === "Gem";

  if (isUnique) {
    if (item.name.trim()) query.name = item.name.trim();
    if (item.baseType.trim()) {
      const disc = item.disc?.trim();
      query.type = disc
        ? { option: item.baseType.trim(), discriminator: disc }
        : item.baseType.trim();
    }
  } else if (isCurrOrGem) {
    query.type = item.baseType || item.name;
  } else if (f.matchBaseType && item.baseType) {
    query.type = item.baseType;
  }

  const coveredMembers = new Set<number>();
  for (const c of f.combinedMods ?? []) {
    if (c.enabled && (c.statEntries.length > 0 || c.pseudoStatId)) {
      for (const idx of c.memberModIndices) coveredMembers.add(idx);
    }
  }

  // Unified stat-row builder used identically for live POST, ?q= URLs, and editor transfer
  const statFilters: Record<string, unknown>[] = [];
  for (const m of f.mods) {
    const effectivelyEnabled =
      m.enabled && !(typeof m.sourceModIndex === "number" && coveredMembers.has(m.sourceModIndex));
    const row = buildPriceCheckStatFilterRowTs(m, effectivelyEnabled, includeDisabledMods);
    if (row) statFilters.push(row);
  }
  const combinedGroups: Record<string, unknown>[] = [];
  for (const c of f.combinedMods ?? []) {
    if (!includeDisabledMods && !c.enabled) continue;
    if (c.statEntries.length === 0 && !c.pseudoStatId) continue;
    const directId =
      c.pseudoStatId && c.mode !== "count"
        ? c.pseudoStatId
        : c.isSameStatMerge && c.singleStatId
          ? c.singleStatId
          : null;
    if (directId) {
      const val: Record<string, number> = {};
      if (c.min !== null && Number.isFinite(c.min)) val.min = c.min;
      if (c.max !== null && Number.isFinite(c.max)) val.max = c.max;
      statFilters.push(
        Object.keys(val).length > 0
          ? { id: directId, value: val, disabled: !c.enabled }
          : { id: directId, disabled: !c.enabled },
      );
    } else if (c.statEntries.length > 0) {
      combinedGroups.push(buildCombinedTradeGroup(c, !c.enabled, forceCountMode));
    }
  }
  query.stats = [{ type: "and", filters: statFilters }, ...combinedGroups];

  const filters: Record<string, unknown> = {};
  const typeF: Record<string, unknown> = {};
  if (!isUnique && !isCurrOrGem && !f.matchBaseType && item.tradeCategory) {
    typeF.category = { option: item.tradeCategory };
  }
  if (f.rarityFilter) {
    typeF.rarity = { option: f.rarityFilter };
  } else if (isUnique && !item.name.trim()) {
    typeF.rarity = { option: "unique" };
  }
  const range = (lo?: number | null, hi?: number | null) =>
    ({ ...(lo != null ? { min: lo } : {}), ...(hi != null ? { max: hi } : {}) });
  if (f.minItemLevel != null || f.maxItemLevel != null) typeF.ilvl = range(f.minItemLevel, f.maxItemLevel);
  if (f.minQuality != null || f.maxQuality != null) typeF.quality = range(f.minQuality, f.maxQuality);
  if (Object.keys(typeF).length > 0) filters.type_filters = { disabled: false, filters: typeF };
  if (f.minRequiresLevel != null || f.maxRequiresLevel != null) {
    filters.req_filters = { disabled: false, filters: { lvl: range(f.minRequiresLevel, f.maxRequiresLevel) } };
  }
  const eqF: Record<string, unknown> = {};
  const addRange = (k: string, lo?: number | null, hi?: number | null) => {
    if (lo != null || hi != null) eqF[k] = range(lo, hi);
  };
  addRange("dps", f.minDps, f.maxDps);
  addRange("pdps", f.minPdps, f.maxPdps);
  addRange("edps", f.minEdps, f.maxEdps);
  addRange("aps", f.minAps, f.maxAps);
  addRange("crit", f.minCrit, f.maxCrit);
  addRange("ar", f.minArmour, f.maxArmour);
  addRange("ev", f.minEvasion, f.maxEvasion);
  addRange("es", f.minEnergyShield, f.maxEnergyShield);
  addRange("ward", f.minRunicWard, f.maxRunicWard);
  addRange("block", f.minBlock, f.maxBlock);
  addRange("spirit", f.minSpirit, f.maxSpirit);
  if (item.rarity !== "Gem") addRange("rune_sockets", f.minSockets, f.maxSockets);
  if (Object.keys(eqF).length > 0) filters.equipment_filters = { disabled: false, filters: eqF };

  const mapF: Record<string, unknown> = {};
  const mapSupported = (k: string) => !supportedMapFilters || supportedMapFilters.has(k);
  const addMapRange = (
    key: string,
    lo?: number | null,
    hi?: number | null,
    allowZero = true,
  ) => {
    if (!mapSupported(key)) return;
    const hasLo =
      lo !== null && lo !== undefined && Number.isFinite(lo) && (allowZero ? lo >= 0 : lo > 0);
    const hasHi =
      hi !== null && hi !== undefined && Number.isFinite(hi) && (allowZero ? hi >= 0 : hi > 0);
    if (hasLo && hasHi && lo! > hi!) return;
    if (hasLo || hasHi) {
      mapF[key] = {
        ...(hasLo ? { min: lo } : {}),
        ...(hasHi ? { max: hi } : {}),
      };
    }
  };
  addMapRange("map_tier", f.minWaystoneTier, f.maxWaystoneTier, false);
  addMapRange("map_revives", f.minWaystoneRevives, f.maxWaystoneRevives, true);
  addMapRange("map_iir", f.minWaystoneIir, f.maxWaystoneIir, true);
  addMapRange("map_packsize", f.minWaystonePackSize, f.maxWaystonePackSize, true);
  addMapRange(
    "map_rare_monsters",
    f.minWaystoneMonsterRarity,
    f.maxWaystoneMonsterRarity,
    true,
  );
  addMapRange(
    "map_magic_monsters",
    f.minWaystoneMonsterEffectiveness,
    f.maxWaystoneMonsterEffectiveness,
    true,
  );
  addMapRange("map_bonus", f.minWaystoneDropChance, f.maxWaystoneDropChance, true);
  if (Object.keys(mapF).length > 0) filters.map_filters = { disabled: false, filters: mapF };

  const miscF: Record<string, unknown> = {};
  if (f.corrupted === "yes") miscF.corrupted = { option: "true" };
  if (f.corrupted === "no") miscF.corrupted = { option: "false" };
  if (f.twiceCorrupted === "yes") miscF.twice_corrupted = { option: "true" };
  if (f.twiceCorrupted === "no") miscF.twice_corrupted = { option: "false" };
  const fracturedKey =
    !supportedMiscFilters || supportedMiscFilters.has("fractured_item")
      ? "fractured_item"
      : supportedMiscFilters.has("fractured")
        ? "fractured"
        : null;
  if (fracturedKey && f.fractured === "yes") miscF[fracturedKey] = { option: "true" };
  if (fracturedKey && f.fractured === "no") miscF[fracturedKey] = { option: "false" };
  if (f.identified === "yes") miscF.identified = { option: "true" };
  if (f.identified === "no") miscF.identified = { option: "false" };
  if (f.minUnidentifiedTier || f.maxUnidentifiedTier) {
    miscF.unidentified_tier = {
      ...(f.minUnidentifiedTier ? { min: f.minUnidentifiedTier } : {}),
      ...(f.maxUnidentifiedTier ? { max: f.maxUnidentifiedTier } : {}),
    };
  }
  for (const key of ["mirrored", "sanctified"] as const) {
    if (supportedMiscFilters?.has(key) && (f[key] === "yes" || f[key] === "no")) {
      miscF[key] = { option: String(f[key] === "yes") };
    }
  }
  if (item.rarity === "Gem") {
    if (f.minGemLevel != null || f.maxGemLevel != null) miscF.gem_level = range(f.minGemLevel, f.maxGemLevel);
    if (f.minGemSockets != null || f.maxGemSockets != null) miscF.gem_sockets = range(f.minGemSockets, f.maxGemSockets);
  }
  if (Object.keys(miscF).length > 0) filters.misc_filters = { disabled: false, filters: miscF };

  const tradeF: Record<string, unknown> = { price: { min: 0.0001 } };
  if (f.listedAge) tradeF.indexed = { option: f.listedAge };
  filters.trade_filters = { disabled: false, filters: tradeF };
  query.filters = filters;
  return { query, sort: { price: "asc" } };
}

function parseDevListing(
  entry: Record<string, unknown>,
  rates: CurrencyRates,
  extraExaltMap: Map<string, number>,
): TradeListingRow | null {
  const listing = entry.listing as Record<string, unknown> | undefined;
  const item = entry.item as Record<string, unknown> | undefined;
  const price = listing?.price as { amount?: number; currency?: string } | undefined;
  if (!listing || !item || !price?.amount || price.amount <= 0) return null;

  const curr = (price.currency ?? "exalted").toLowerCase();
  const d2e = rates.divineToExalt ?? 0;
  const d2c = rates.divineToChaos ?? 0;
  const d2a = rates.divineToAnnul ?? 0;

  let ex: number | null = null;
  let div: number | null = null;
  if (curr === "exalted" || curr === "exalt") {
    ex = price.amount;
    div = d2e > 0 ? price.amount / d2e : null;
  } else if (curr === "divine") {
    div = price.amount;
    ex = d2e > 0 ? price.amount * d2e : null;
  } else if (curr === "chaos" && d2c > 0) {
    div = price.amount / d2c;
    ex = d2e > 0 ? div * d2e : null;
  } else if (curr === "annul" && d2a > 0) {
    div = price.amount / d2a;
    ex = d2e > 0 ? div * d2e : null;
  } else {
    const unitEx = extraExaltMap.get(curr);
    if (unitEx && unitEx > 0) {
      ex = price.amount * unitEx;
      div = d2e > 0 ? ex / d2e : null;
    }
  }

  const acct = listing.account as { name?: string; online?: { status?: string } | null } | undefined;
  const fee = typeof listing.fee === "number" ? listing.fee : null;
  const whisper = typeof listing.whisper === "string" && listing.whisper.trim() ? listing.whisper : null;

  const itemQuality = extractDevItemQuality(item.properties);
  const richJson = buildDevRichItemJson(item, itemQuality);

  return {
    id: String(entry.id ?? ""),
    priceAmount: price.amount,
    priceCurrency: curr,
    valueExalt: ex,
    valueDivine: div,
    indexedAt: String(listing.indexed ?? ""),
    accountName: acct?.name ?? "Unknown",
    onlineStatus: acct?.online ? (acct.online.status ?? "online") : null,
    isMerchant: fee !== null,
    goldFee: fee,
    whisper,
    itemLevel: typeof item.ilvl === "number" ? item.ilvl : null,
    itemQuality,
    socketCount: Array.isArray(item.sockets) ? item.sockets.length : null,
    corrupted: Boolean(item.corrupted || item.twiceCorrupted),
    twiceCorrupted: Boolean(item.twiceCorrupted),
    iconUrl: typeof item.icon === "string" ? item.icon : "",
    itemJson: richJson,
  };
}

function cleanPoe2Markup(raw: string): string {
  return raw.replace(/\[([^|\]]+)\|([^\]]+)\]/g, "$2").replace(/\[([^\]]+)\]/g, "$1");
}

function extractDevItemQuality(props: unknown): number | null {
  if (!Array.isArray(props)) return null;
  for (const p of props) {
    const rec = p as { name?: string; values?: unknown[][] };
    if (typeof rec?.name === "string") {
      const cleanName = cleanPoe2Markup(rec.name).trim().toLowerCase();
      if (cleanName.startsWith("quality")) {
        const firstVal = rec.values?.[0]?.[0];
        if (typeof firstVal === "string") {
          const m = firstVal.match(/\d+/);
          if (m) return Number.parseInt(m[0], 10);
        }
      }
    }
  }
  return null;
}

function formatDevKvArray(arr: unknown, markAugmented = false): string[] {
  if (!Array.isArray(arr)) return [];
  const out: string[] = [];
  for (const p of arr) {
    const rec = p as { name?: string; values?: [string, number][] };
    if (!rec?.name) continue;
    let anyAugmented = false;
    const vals = (rec.values ?? [])
      .map((pair) => {
        if (Array.isArray(pair)) {
          if (pair[1] === 1) anyAugmented = true;
          return cleanPoe2Markup(String(pair[0] ?? ""));
        }
        return "";
      })
      .filter(Boolean)
      .join(", ");
    const cleanName = cleanPoe2Markup(rec.name);
    if (!vals) {
      out.push(cleanName);
    } else if (markAugmented && anyAugmented && !vals.toLowerCase().includes("(augmented)")) {
      out.push(`${cleanName}: ${vals} (augmented)`);
    } else {
      out.push(`${cleanName}: ${vals}`);
    }
  }
  return out;
}

function extractDevModStrings(val: unknown): string[] {
  if (!Array.isArray(val)) return [];
  const out: string[] = [];
  for (const entry of val) {
    let text = "";
    if (typeof entry === "string") {
      text = entry;
    } else if (entry && typeof entry === "object") {
      const obj = entry as { description?: unknown; text?: unknown };
      if (typeof obj.description === "string") text = obj.description;
      else if (typeof obj.text === "string") text = obj.text;
    }
    const cleaned = cleanPoe2Markup(text).trim();
    if (cleaned) out.push(cleaned);
  }
  return out;
}

function routeDevMods(
  val: unknown,
  defaultBucket: "enchant" | "rune" | "implicit" | "fractured" | "explicit" | "crafted" | "desecrated" | "mutated",
  buckets: Record<"enchant" | "rune" | "implicit" | "fractured" | "explicit" | "crafted" | "desecrated" | "mutated", string[]>,
) {
  if (!Array.isArray(val)) return;
  for (const entry of val) {
    let bucket = defaultBucket;
    let text = "";
    if (typeof entry === "string") {
      text = entry;
    } else if (entry && typeof entry === "object") {
      const obj = entry as {
        description?: unknown;
        text?: unknown;
        line?: unknown;
        domain?: unknown;
        hash?: unknown;
        id?: unknown;
        flags?: Record<string, unknown>;
        fractured?: unknown;
        crafted?: unknown;
        desecrated?: unknown;
        mutated?: unknown;
        cultivated?: unknown;
        rune?: unknown;
        enchant?: unknown;
        implicit?: unknown;
      };
      const rawHash = typeof obj.hash === "string" ? obj.hash : typeof obj.id === "string" ? obj.id : "";
      const hashStripped = rawHash.startsWith("stat.") ? rawHash.slice(5) : rawHash;
      const hashDomain = hashStripped.includes(".") ? hashStripped.split(".")[0].toLowerCase() : "";
      const dom =
        (typeof obj.domain === "string" ? obj.domain.trim().toLowerCase() : "") || hashDomain;
      if (dom === "fractured") bucket = "fractured";
      else if (dom === "mutated" || dom === "cultivated") bucket = "mutated";
      else if (dom === "desecrated") bucket = "desecrated";
      else if (dom === "crafted") bucket = "crafted";
      else if (dom === "rune" || dom === "augment" || dom === "socketed") bucket = "rune";
      else if (dom === "enchant" || dom === "enchantment") bucket = "enchant";
      else if (dom === "implicit") bucket = "implicit";
      else {
        const flags = obj.flags ?? {};
        if (flags.fractured || obj.fractured) bucket = "fractured";
        else if (flags.mutated || obj.mutated || flags.cultivated || obj.cultivated) bucket = "mutated";
        else if (flags.desecrated || obj.desecrated) bucket = "desecrated";
        else if (flags.crafted || obj.crafted) bucket = "crafted";
        else if (flags.rune || obj.rune) bucket = "rune";
        else if (flags.enchant || obj.enchant) bucket = "enchant";
        else if (flags.implicit || obj.implicit) bucket = "implicit";
      }
      if (typeof obj.description === "string") text = obj.description;
      else if (typeof obj.text === "string") text = obj.text;
      else if (typeof obj.line === "string") text = obj.line;
    }
    const cleaned = cleanPoe2Markup(text).trim();
    if (cleaned) buckets[bucket].push(cleaned);
  }
}

function buildDevRichItemJson(item: Record<string, unknown>, itemQuality: number | null): string {
  const frameId = typeof item.frameTypeId === "string" ? item.frameTypeId.toLowerCase() : "";
  const frame = typeof item.frameType === "number" ? item.frameType : 0;
  const rarity =
    frameId === "magic" || frame === 1
      ? "Magic"
      : frameId === "rare" || frame === 2
        ? "Rare"
        : frameId === "unique" || frameId === "foil" || frame === 3 || frame === 9
          ? "Unique"
          : frameId === "gem" || frame === 4
            ? "Gem"
            : frameId === "currency" || frame === 5
              ? "Currency"
              : "Normal";
  const rawName = typeof item.name === "string" ? item.name.trim() : "";
  const typeLine = typeof item.typeLine === "string" ? item.typeLine.trim() : "";
  const baseType = typeof item.baseType === "string" && item.baseType.trim() ? item.baseType.trim() : typeLine;
  const props = formatDevKvArray(item.properties, true);
  for (const sk of formatDevKvArray(item.grantedSkills, false)) {
    const formatted = sk.toLowerCase().startsWith("grants skill:") ? sk : `Grants Skill: ${sk}`;
    if (!props.includes(formatted)) props.push(formatted);
  }
  if (item.twiceCorrupted && !props.some((p) => p.toLowerCase() === "twice corrupted")) {
    props.push("Twice Corrupted");
  }
  if (item.identified === false && !props.some((p) => p.toLowerCase().startsWith("unidentified"))) {
    const tier = typeof item.unidentifiedTier === "number" && item.unidentifiedTier > 0 ? item.unidentifiedTier : null;
    props.push(tier ? `Unidentified (Tier ${tier})` : "Unidentified");
  }
  const buckets = {
    enchant: [] as string[],
    rune: [] as string[],
    implicit: [] as string[],
    fractured: [] as string[],
    explicit: [] as string[],
    crafted: [] as string[],
    desecrated: [] as string[],
    mutated: [] as string[],
  };
  routeDevMods(item.enchantMods, "enchant", buckets);
  routeDevMods(item.runeMods, "rune", buckets);
  routeDevMods(item.implicitMods, "implicit", buckets);
  routeDevMods(item.fracturedMods, "fractured", buckets);
  routeDevMods(item.explicitMods, "explicit", buckets);
  routeDevMods(item.craftedMods, "crafted", buckets);
  routeDevMods(item.desecratedMods, "desecrated", buckets);
  routeDevMods(item.mutatedMods, "mutated", buckets);
  routeDevMods(item.cultivatedMods, "mutated", buckets);

  if (item.mirrored === true) props.push("Mirrored");
  const prefix = /^(runeforged|runemastered) /i.exec(baseType)?.[1].toLowerCase();
  const forgeKind = rarity === "Currency" || rarity === "Gem" ? null : prefix ?? null;
  const displayName = rawName || typeLine || baseType;
  const hasMutated = !!item.mutated || buckets.mutated.length > 0;
  const hasCultivated = !!item.cultivated;
  const displayMods = [
    ...buckets.enchant.map((text) => ({ group: "enchant", text })),
    ...buckets.rune.map((text) => ({ group: "rune", text })),
    ...buckets.implicit.map((text) => ({ group: "implicit", text })),
    ...buckets.fractured.map((text) => ({ group: "fractured", text })),
    ...buckets.explicit.map((text) => ({ group: "explicit", text })),
    ...buckets.desecrated.map((text) => ({ group: "desecrated", text })),
    ...buckets.crafted.map((text) => ({ group: "crafted", text })),
    ...buckets.mutated.map((text) => ({ group: "mutated", text })),
  ];
  return JSON.stringify({
    tooltipState: {
      forgeKind, isVerisium: !!forgeKind, foil: frameId === "foil" || frame === 9,
      fractured: !!item.fractured || buckets.fractured.length > 0,
      crafted: !!item.crafted || buckets.crafted.length > 0,
      desecrated: !!item.desecrated || buckets.desecrated.length > 0,
      sanctified: !!item.sanctified, cultivated: hasCultivated, mutated: hasMutated,
      vaalUnique:
        !!item.vaalUnique ||
        hasCultivated ||
        (rarity === "Unique" && (hasMutated || isVaalUniqueName(displayName))),
      displayMods,
    },
    itemClass: "",
    rarity,
    name: displayName,
    baseType,
    category: rarity === "Unique" ? "Uniques" : "Other",
    stackSize: typeof item.stackSize === "number" ? item.stackSize : 1,
    maxStackSize: typeof item.maxStackSize === "number" ? item.maxStackSize : null,
    itemLevel: typeof item.ilvl === "number" ? item.ilvl : null,
    quality: itemQuality,
    corrupted: Boolean(item.corrupted || item.twiceCorrupted),
    properties: props,
    requirements: formatDevKvArray(item.requirements),
    enchantMods: buckets.enchant,
    runeMods: buckets.rune,
    implicitMods: buckets.implicit,
    fracturedMods: buckets.fractured,
    explicitMods: buckets.explicit,
    craftedMods: buckets.crafted,
    desecratedMods: buckets.desecrated,
    flavourText: extractDevModStrings(item.flavourText),
    note: typeof item.note === "string" ? item.note : null,
  });
}

function computeDevStats(exPrices: number[], d2e: number | null): PriceCheckStats {
  const sorted = [...exPrices].sort((a, b) => a - b);
  const validD2e = d2e && d2e > 0 ? d2e : null;
  if (sorted.length === 0) {
    return {
      minExalt: null,
      p25Exalt: null,
      medianExalt: null,
      p75Exalt: null,
      maxExalt: null,
      meanExalt: null,
      minDivine: null,
      p25Divine: null,
      medianDivine: null,
      p75Divine: null,
      maxDivine: null,
      meanDivine: null,
      divineToExalt: validD2e,
      pricedCount: 0,
      excludedOutlierCount: 0,
    };
  }
  const pct = (p: number) => {
    if (sorted.length === 1) return sorted[0];
    const pos = p * (sorted.length - 1);
    const lo = Math.floor(pos);
    const hi = Math.ceil(pos);
    return lo === hi ? sorted[lo] : sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo);
  };
  const minEx = sorted[0];
  const p25Ex = pct(0.25);
  const medEx = pct(0.5);
  const p75Ex = pct(0.75);
  const maxEx = sorted[sorted.length - 1];
  const meanEx = sorted.reduce((a, b) => a + b, 0) / sorted.length;
  const r2 = (n: number) => Math.round(n * 100) / 100;
  const toDiv = (ex: number) => (validD2e ? Math.round((ex / validD2e) * 1000) / 1000 : null);
  return {
    minExalt: r2(minEx),
    p25Exalt: r2(p25Ex),
    medianExalt: r2(medEx),
    p75Exalt: r2(p75Ex),
    maxExalt: r2(maxEx),
    meanExalt: r2(meanEx),
    minDivine: toDiv(minEx),
    p25Divine: toDiv(p25Ex),
    medianDivine: toDiv(medEx),
    p75Divine: toDiv(p75Ex),
    maxDivine: toDiv(maxEx),
    meanDivine: toDiv(meanEx),
    divineToExalt: validD2e,
    pricedCount: sorted.length,
    excludedOutlierCount: 0,
  };
}

function splitScope(text: string): { clean: string; scope: string } {
  for (const sc of [
    "Local",
    "Global",
    "Jewel",
    "Tablets",
    "Flask",
    "Charm",
    "Weapons",
    "Armour",
    "Jewellery",
    "Gold Piles",
  ]) {
    const sfx = ` (${sc})`;
    if (text.endsWith(sfx)) return { clean: text.slice(0, -sfx.length).trim(), scope: sc };
  }
  return { clean: text, scope: "Default" };
}

function compileDevTemplateSkeleton(t: string): {
  skeleton: string;
  placeholderSlots: boolean[];
  literalNumbers: [number, number][];
  isSingleNumericRange: boolean;
} {
  const norm = t
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .replace(/−/g, "-")
    .split("\n")
    .map((line) => line.trim())
    .join("\n");
  const placeholderSlots: boolean[] = [];
  const literalNumbers: [number, number][] = [];
  const skeleton = norm
    .replace(/([+-]?#)|((?:^|[^A-Za-z0-9])[+-]?\d+(?:\.\d+)?)/g, (full, hashTok, numMatch) => {
      if (hashTok) {
        placeholderSlots.push(true);
        return "#";
      }
      const m = String(numMatch).match(/^([^A-Za-z0-9+-]?)([+-]?\d+(?:\.\d+)?)$/);
      if (m) {
        const prefix = m[1] ?? "";
        const val = Number.parseFloat(m[2]);
        if (Number.isFinite(val)) {
          const idx = placeholderSlots.length;
          placeholderSlots.push(false);
          literalNumbers.push([idx, val]);
          return `${prefix}#`;
        }
      }
      return full;
    })
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trim())
    .join("\n")
    .trim()
    .toLowerCase();

  // Prove whether this template represents a single adjacent numeric range (`# to #`, `#% to #%`,
  // `# - #`, `#% - #%`) — NEVER prose containing "to" between separate placeholders!
  const placeholderCount = placeholderSlots.filter(Boolean).length;
  let isSingleNumericRange = false;
  if (placeholderCount === 2) {
    const cleanHashMatches = [...norm.matchAll(/[+-]?#%?/g)];
    if (
      cleanHashMatches.length === 2 &&
      cleanHashMatches[0].index !== undefined &&
      cleanHashMatches[1].index !== undefined
    ) {
      const between = norm
        .slice(cleanHashMatches[0].index + cleanHashMatches[0][0].length, cleanHashMatches[1].index)
        .trim()
        .toLowerCase();
      isSingleNumericRange = between === "to" || between === "-" || between === "–";
    }
  }
  return { skeleton, placeholderSlots, literalNumbers, isSingleNumericRange };
}

function stripUnscalableText(t: string): string {
  return t
    .replace(/\s*(?:—|–|-)\s*unscalable value\b/gi, "")
    .replace(/\s*\(unscalable value\)/gi, "")
    .trim();
}

function canonicalModSkeleton(t: string, decimalComma = false): string {
  const norm = normalizeNumericToken(stripUnscalableText(t), decimalComma)
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n");
  return norm
    .replace(/(^|[^A-Za-z0-9])[+-]?\d+(?:\.\d+)?/g, "$1#")
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trim())
    .join("\n")
    .trim()
    .toLowerCase();
}

function replaceWordOnceTs(text: string, from: string, to: string): string | null {
  let pos = 0;
  while ((pos = text.indexOf(from, pos)) >= 0) {
    const end = pos + from.length;
    const leftOk = pos === 0 || !isAsciiAlnumCode(text.charCodeAt(pos - 1));
    const rightOk = end === text.length || !isAsciiAlnumCode(text.charCodeAt(end));
    if (leftOk && rightOk) {
      return `${text.slice(0, pos)}${to}${text.slice(end)}`;
    }
    pos += 1;
  }
  return null;
}

function flipPolarity(skel: string): string | null {
  const pairs: [string, string][] = [
    ["reduced", "increased"],
    ["increased", "reduced"],
    ["less", "more"],
    ["more", "less"],
    ["slower", "faster"],
    ["faster", "slower"],
    ["later", "sooner"],
    ["sooner", "later"],
    ["shorter", "longer"],
    ["longer", "shorter"],
  ];
  for (const [from, to] of pairs) {
    const flipped = replaceWordOnceTs(skel, from, to);
    if (flipped !== null) return flipped;
  }
  return null;
}

function buildDevCurrencyExaltMap(league: string, rates: CurrencyRates): Map<string, number> {
  const map = new Map<string, number>();
  const d2e = rates.divineToExalt;
  if (!d2e || !Number.isFinite(d2e) || d2e <= 0) return map;
  const econ = useEconomyStore.getState();

  const aliasNames: Record<string, string[]> = {
    "vaal orb": ["vaal"],
    "regal orb": ["regal"],
    "orb of alchemy": ["alch", "alchemy"],
    "orb of augmentation": ["aug", "augment"],
    "orb of transmutation": ["transmute"],
    "orb of chance": ["chance"],
    "artificer's orb": ["artificer"],
    "gemcutter's prism": ["gcp"],
    "mirror of kalandra": ["mirror"],
    "fracturing orb": ["fracturing"],
    "greater exalted orb": ["greater-exalted-orb"],
    "perfect exalted orb": ["perfect-exalted-orb"],
    "greater chaos orb": ["greater-chaos-orb"],
    "perfect chaos orb": ["perfect-chaos-orb"],
  };

  for (const snap of Object.values(econ.categories)) {
    if (snap.league !== league || snap.isStale || Date.now() / 1000 - snap.fetchedAt >= 1800) continue;
    for (const row of snap.items) {
      const ex = row.priceExalt ?? (d2e > 0 ? row.priceDivine * d2e : 0);
      if (!ex || ex <= 0) continue;
      const nameLow = row.name.toLowerCase();
      map.set(row.id.toLowerCase(), ex);
      map.set(nameLow, ex);
      const aliases = aliasNames[nameLow];
      if (aliases) {
        for (const a of aliases) map.set(a, ex);
      }
    }
  }
  return map;
}

function itemClassFromTradeCat(tc: string): string {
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
    "armour.focus": "Foci",
    "armour.buckler": "Bucklers",
    "armour.quiver": "Quivers",
    "accessory.ring": "Rings",
    "accessory.amulet": "Amulets",
    "accessory.belt": "Belts",
    "flask.charm": "Charms",
    "flask.life": "Life Flasks",
    "flask.mana": "Mana Flasks",
    "map.waystone": "Waystones",
    "map.tablet": "Tablets",
    "gem.supportgem": "Gems",
    "gem.activegem": "Gems",
    "gem.metagem": "Gems",
    "currency.idol": "Stackable Currency",
    "currency.rune": "Stackable Currency",
    "currency.soulcore": "Stackable Currency",
    "currency.omen": "Stackable Currency",
  };
  return map[tc] ?? "";
}

export function refineCategory(gid: string, base: string): string {
  const b = base.toLowerCase();
  if (gid === "weapon") {
    if (b.includes("spear")) return "weapon.spear";
    if (b.includes("sceptre")) return "weapon.sceptre";
    if (b.includes("crossbow")) return "weapon.crossbow";
    if (b.includes("bow")) return "weapon.bow";
    if (b.includes("quarterstaff")) return "weapon.warstaff";
    if (b.includes("staff")) return "weapon.staff";
    if (b.includes("wand")) return "weapon.wand";
    if (
      b.includes("greatsword") ||
      b.includes("claymore") ||
      b.includes("zweihander") ||
      b.includes("two hand sword")
    ) {
      return "weapon.twosword";
    }
    if (
      b.includes("sword") ||
      b.includes("rapier") ||
      b.includes("blade") ||
      b.includes("sabre") ||
      b.includes("falchion") ||
      b.includes("cutlass") ||
      b.includes("foil")
    ) {
      return "weapon.onesword";
    }
    if (b.includes("greataxe") || b.includes("halberd") || b.includes("two hand axe")) {
      return "weapon.twoaxe";
    }
    if (b.includes("axe") || b.includes("hatchet") || b.includes("cleaver")) {
      return "weapon.oneaxe";
    }
    if (
      b.includes("greatmace") ||
      b.includes("maul") ||
      b.includes("greatclub") ||
      b.includes("greathammer") ||
      b.includes("two hand mace")
    ) {
      return "weapon.twomace";
    }
    if (
      b.includes("mace") ||
      b.includes("hammer") ||
      b.includes("club") ||
      b.includes("morningstar")
    ) {
      return "weapon.onemace";
    }
    if (
      b.includes("dagger") ||
      b.includes("knife") ||
      b.includes("shank") ||
      b.includes("kris") ||
      b.includes("dirk") ||
      b.includes("stiletto")
    ) {
      return "weapon.dagger";
    }
    if (b.includes("claw") || b.includes("talons")) return "weapon.claw";
    if (b.includes("flail") || b.includes("censer")) return "weapon.flail";
    if (b.includes("talisman")) return "weapon.talisman";
    if (b.includes("trap")) return "weapon.trap";
  }
  if (gid === "armour") {
    // Match quiver/buckler/shield/focus BEFORE helmet so "Deified Crest Shield" never matches "crest"!
    if (b.includes("quiver")) return "armour.quiver";
    if (b.includes("buckler")) return "armour.buckler";
    if (b.includes("shield") || b.includes("targe") || b.includes("aegis")) return "armour.shield";
    if (b.includes("focus") || b.includes("foci") || b.includes("effigy")) return "armour.focus";
    if (
      b.includes("tiara") ||
      b.includes("helm") ||
      b.includes("hood") ||
      b.includes("crown") ||
      b.includes("mask") ||
      b.includes("circlet") ||
      b.includes("cap") ||
      b.includes("hat") ||
      b.includes("visage") ||
      b.includes("barbute") ||
      b.includes("bascinet") ||
      b.includes("burgonet") ||
      b.includes("sallet") ||
      b.includes("coif") ||
      b.includes("crest")
    ) {
      return "armour.helmet";
    }
    if (
      b.includes("regalia") ||
      b.includes("vest") ||
      b.includes("robe") ||
      b.includes("cuirass") ||
      b.includes("jacket") ||
      b.includes("coat") ||
      b.includes("plate") ||
      b.includes("raiment") ||
      b.includes("mantle") ||
      b.includes("armour") ||
      b.includes("brigandine") ||
      b.includes("mail") ||
      b.includes("garb") ||
      b.includes("tunic") ||
      b.includes("doublet") ||
      b.includes("hauberk") ||
      b.includes("lamellar")
    ) {
      return "armour.chest";
    }
    if (
      b.includes("boots") ||
      b.includes("shoes") ||
      b.includes("greaves") ||
      b.includes("sandals") ||
      b.includes("slippers") ||
      b.includes("leggings") ||
      b.includes("sabatons")
    ) {
      return "armour.boots";
    }
    if (
      b.includes("gloves") ||
      b.includes("gauntlets") ||
      b.includes("mitts") ||
      b.includes("wraps") ||
      b.includes("bracers") ||
      b.includes("cuffs")
    ) {
      return "armour.gloves";
    }
  }
  if (gid === "accessory") {
    if (b.includes("ring")) return "accessory.ring";
    if (b.includes("amulet")) return "accessory.amulet";
    if (b.includes("belt") || b.includes("sash")) return "accessory.belt";
  }
  if (gid === "flask") {
    if (b.includes("charm")) return "flask.charm";
    if (b.includes("life flask")) return "flask.life";
    if (b.includes("mana flask")) return "flask.mana";
  }
  if (gid === "map") {
    if (b.includes("tablet")) return "map.tablet";
    if (b.includes("waystone")) return "map.waystone";
  }
  if (gid === "currency") {
    if (b.includes("soul core")) return "currency.soulcore";
    if (b.includes("omen of") || b.startsWith("omen ")) return "currency.omen";
    if (b.includes("idol")) return "currency.idol";
    if (b.includes("rune") && !b.includes("runemastered") && !b.includes("runeforged")) {
      return "currency.rune";
    }
  }
  return gid;
}

function loadDevHistory(): PriceCheckHistoryRecord[] {
  try {
    const raw = window.localStorage.getItem(DEV_HISTORY_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as PriceCheckHistoryRecord[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveDevHistory(list: PriceCheckHistoryRecord[]): void {
  try {
    window.localStorage.setItem(DEV_HISTORY_KEY, JSON.stringify(list.slice(0, 200)));
  } catch {
    // ignore quota error
  }
}
