import {
  extractNumbers,
  hasExtraAugmentSockets,
  isValueBearingBaseType,
  parseFullPoe2ClipboardText,
  relaxedBoundsForMod,
  type TsBaseInfo,
  type TsItemBaseResolver,
} from "@/lib/clipboardParser";
import { applyCouldValueToFiltersTs, scoreItemDev } from "@/lib/modScorer";
import { detectDangerousWaystoneModsLocal } from "@/lib/slice6";
import { isTauriRuntime } from "@/lib/tauri";
import { loadSavedSaleMode } from "@/lib/tradePrefs";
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

export async function getTradeStaticStatus(): Promise<TradeStaticStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeStaticStatus>("trade_get_static_status");
  }
  const cache = await ensureDevStaticCache();
  return cache.status;
}

export async function syncTradeStaticData(force = false): Promise<TradeStaticStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeStaticStatus>("trade_sync_static_data", { force });
  }
  if (force) {
    devStaticPromise = null;
  }
  const cache = await ensureDevStaticCache();
  return cache.status;
}

export async function parsePriceCheckItem(
  league: string,
  rawText?: string | null,
): Promise<QuickPriceCheckResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<QuickPriceCheckResult>("price_check_parse_item", {
      league,
      rawText: rawText ?? null,
    });
  }
  return devQuickParseAndValue(league, rawText ?? "");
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

export async function openTradeUrlExternal(url: string): Promise<void> {
  if (!url.startsWith("https://www.pathofexile.com/trade2/")) {
    throw new Error("Only official https://www.pathofexile.com/trade2/ URLs can be opened.");
  }
  if (isTauriRuntime()) {
    await tauriInvoke("trade_open_url", { url });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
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

interface DevCompiledStat {
  id: string;
  text: string;
  scope: string;
  placeholderSlots: boolean[];
  literalNumbers: [number, number][];
}

interface DevStaticCache {
  status: TradeStaticStatus;
  statsByGroupSkel: Map<string, DevCompiledStat[]>;
  resolver: TsItemBaseResolver;
  uniquesByKey: Map<string, { name: string; baseType: string; tradeCategory: string }>;
  uniquesByBase: Map<string, { name: string; baseType: string; tradeCategory: string }[]>;
}

let devStaticPromise: Promise<DevStaticCache> | null = null;

function ensureDevStaticCache(): Promise<DevStaticCache> {
  if (devStaticPromise) return devStaticPromise;
  devStaticPromise = (async () => {
    const statsByGroupSkel = new Map<string, DevCompiledStat[]>();
    const baseByLower = new Map<string, TsBaseInfo>();
    const uniquesByKey = new Map<
      string,
      { name: string; baseType: string; tradeCategory: string }
    >();
    const uniquesByBase = new Map<
      string,
      { name: string; baseType: string; tradeCategory: string }[]
    >();
    const seenUniquePairs = new Set<string>();
    let statCount = 0;

    try {
      const [statsResp, itemsResp] = await Promise.all([
        fetch("/ev-dev-trade-static/stats"),
        fetch("/ev-dev-trade-static/items"),
      ]);
      if (statsResp.ok) {
        const statsJson = (await statsResp.json()) as {
          result?: { id: string; entries: { id: string; text: string }[] }[];
        };
        for (const grp of statsJson.result ?? []) {
          const gId = grp.id === "augment" ? "rune" : grp.id.toLowerCase();
          for (const e of grp.entries ?? []) {
            const { clean, scope } = splitScope(stripUnscalableText(e.text.replace(/\r\n/g, "\n").trim()));
            const compiled = compileDevTemplateSkeleton(clean);
            if (!compiled.skeleton) continue;
            const key = `${gId}::${compiled.skeleton}`;
            const arr = statsByGroupSkel.get(key) ?? [];
            arr.push({
              id: e.id,
              text: e.text.trim(),
              scope,
              placeholderSlots: compiled.placeholderSlots,
              literalNumbers: compiled.literalNumbers,
            });
            statsByGroupSkel.set(key, arr);
            statCount += 1;
          }
        }
      }
      if (itemsResp.ok) {
        const itemsJson = (await itemsResp.json()) as {
          result?: {
            id: string;
            label: string;
            entries: { type: string; name?: string; flags?: { unique?: boolean } }[];
          }[];
        };
        for (const grp of itemsJson.result ?? []) {
          const gid = grp.id.toLowerCase();
          for (const e of grp.entries ?? []) {
            const base = (e.type ?? "").trim();
            if (!base) continue;
            const low = base.toLowerCase();
            const tc = refineCategory(gid, base);
            if (e.flags?.unique && e.name) {
              const pairKey = `${e.name.toLowerCase()}::${low}`;
              const info = {
                name: e.name,
                baseType: base,
                tradeCategory: tc,
              };
              uniquesByKey.set(pairKey, info);
              uniquesByKey.set(e.name.toLowerCase(), info);
              if (!seenUniquePairs.has(pairKey)) {
                seenUniquePairs.add(pairKey);
                const arr = uniquesByBase.get(low) ?? [];
                arr.push(info);
                uniquesByBase.set(low, arr);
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
      }
    } catch {
      // Fall back gracefully if offline
    }

    for (const list of uniquesByBase.values()) {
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
          if (k.length < 3) continue;
          const idx = low.indexOf(k);
          if (idx >= 0) {
            const leftOk = idx === 0 || !/[a-z0-9]/i.test(low[idx - 1]);
            const end = idx + k.length;
            const rightOk = end === low.length || !/[a-z0-9]/i.test(low[end]);
            if (leftOk && rightOk) return info;
          }
        }
        return null;
      },
    };

    const nowSec = Math.floor(Date.now() / 1000);
    return {
      status: {
        statsLoaded: statCount > 0,
        itemsLoaded: baseByLower.size > 0,
        statCount,
        baseTypeCount: baseByLower.size,
        uniqueCount: uniquesByKey.size,
        statsFetchedAt: statCount > 0 ? nowSec : null,
        itemsFetchedAt: baseByLower.size > 0 ? nowSec : null,
      },
      statsByGroupSkel,
      resolver,
      uniquesByKey,
      uniquesByBase,
    };
  })();
  return devStaticPromise;
}

const DEV_POE2DB_UNIQUE_ICON_FALLBACKS: Record<string, string> = {
  "controlled metamorphosis": "https://cdn.poe2db.tw/image/Art/2DItems/Jewels/BreachJewel.webp",
  "pale sovereign's demand": "https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/ConquerorsDemand.webp",
  "hinekora's will": "https://cdn.poe2db.tw/image/Art/2DItems/Amulets/Uniques/HinekorasFarsight.webp",
};

interface DevScoutUniqueRow {
  name: string;
  baseType: string;
  iconUrl: string;
  priceExalt: number;
}

const devScoutCategoryCache = new Map<string, { fetchedAt: number; items: DevScoutUniqueRow[] }>();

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
  if (tc.startsWith("weapon") || cls.includes("bow") || cls.includes("spear") || cls.includes("wand") || cls.includes("staff") || cls.includes("sceptre")) {
    return "weapon";
  }
  if (tc.startsWith("flask") || cls.includes("flask") || cls.includes("charm")) return "flask";
  if (tc.startsWith("map") || cls.includes("waystone") || cls.includes("tablet")) return "map";
  if (tc.startsWith("sanctum") || cls.includes("relic")) return "sanctum";
  return null;
}

async function fetchDevScoutCategoryFast(
  league: string,
  category: string | null,
): Promise<DevScoutUniqueRow[]> {
  if (!category) return [];
  const cacheKey = `${league.toLowerCase()}::${category}`;
  const hit = devScoutCategoryCache.get(cacheKey);
  if (hit && Date.now() - hit.fetchedAt < 60 * 60 * 1000) {
    return hit.items;
  }
  const ctrl = new AbortController();
  const timer = window.setTimeout(() => ctrl.abort(), 2000);
  try {
    const encLeague = encodeURIComponent(league);
    const resp = await fetch(
      `/ev-proxy/poe2scout/poe2/Leagues/${encLeague}/Uniques/ByCategory?category=${encodeURIComponent(category)}&page=1&perPage=100&referenceCurrency=exalted`,
      { signal: ctrl.signal },
    );
    if (!resp.ok) return [];
    const data = (await resp.json()) as {
      Items?: {
        Name?: string;
        Type?: string;
        IconUrl?: string;
        CurrentPrice?: number | null;
      }[];
      items?: {
        name?: string;
        type?: string;
        iconUrl?: string;
        currentPrice?: number | null;
      }[];
    };
    const rawList = data.Items ?? data.items ?? [];
    const items: DevScoutUniqueRow[] = [];
    for (const raw of rawList) {
      const rec = raw as Record<string, unknown>;
      const name = String(rec.Name ?? rec.name ?? "").trim();
      if (!name) continue;
      const rawType = String(rec.Type ?? rec.type ?? "").trim();
      const rawIcon = String(rec.IconUrl ?? rec.iconUrl ?? "").trim();
      const rawPrice = rec.CurrentPrice ?? rec.currentPrice;
      items.push({
        name,
        baseType: rawType,
        iconUrl: rawIcon.replace("web.poecdn.com//gen/image/", "web.poecdn.com/gen/image/"),
        priceExalt:
          typeof rawPrice === "number" && Number.isFinite(rawPrice) && rawPrice > 0 ? rawPrice : 0,
      });
    }
    devScoutCategoryCache.set(cacheKey, { fetchedAt: Date.now(), items });
    return items;
  } catch {
    return [];
  } finally {
    window.clearTimeout(timer);
  }
}

function normalizeLookupName(raw: string): string {
  return raw.trim().replace(/[’‘`]/g, "'").toLowerCase();
}

async function hydrateDevUnidentifiedCandidates(
  league: string,
  parsed: ParsedPoe2Item,
  rawCandidates: { name: string; baseType: string; tradeCategory: string }[],
): Promise<UnidentifiedUniqueCandidate[]> {
  if (rawCandidates.length === 0) return [];
  const cat = inferDevScoutCategory(
    parsed.tradeCategory || rawCandidates[0]?.tradeCategory,
    parsed.itemClass,
  );
  const scoutRows = await fetchDevScoutCategoryFast(league, cat);
  const econ = useEconomyStore.getState();
  const d2e = econ.ratesByLeague[league]?.divineToExalt ?? null;
  const validD2e = d2e && d2e > 0 ? d2e : null;

  const byPair = new Map<string, DevScoutUniqueRow>();
  const byName = new Map<string, DevScoutUniqueRow>();
  for (const row of scoutRows) {
    const nk = normalizeLookupName(row.name);
    const bk = normalizeLookupName(row.baseType);
    if (bk) byPair.set(`${nk}::${bk}`, row);
    if (!byName.has(nk)) byName.set(nk, row);
  }

  const history = loadDevHistory();
  const historyIconByName = new Map<string, string>();
  for (const h of history) {
    if (h.rarity === "Unique" && h.iconUrl) {
      const hk = normalizeLookupName(h.itemName);
      if (!historyIconByName.has(hk)) historyIconByName.set(hk, h.iconUrl);
    }
  }

  return rawCandidates.map((c) => {
    const nk = normalizeLookupName(c.name);
    const bk = normalizeLookupName(c.baseType);
    const scoutHit = byPair.get(`${nk}::${bk}`) ?? byName.get(nk);
    const iconUrl =
      scoutHit?.iconUrl ||
      historyIconByName.get(nk) ||
      DEV_POE2DB_UNIQUE_ICON_FALLBACKS[nk] ||
      "";
    const priceExalt = scoutHit && scoutHit.priceExalt > 0 ? scoutHit.priceExalt : null;
    const priceDivine = priceExalt !== null && validD2e ? priceExalt / validD2e : null;
    return {
      name: c.name,
      baseType: c.baseType,
      tradeCategory: c.tradeCategory,
      iconUrl,
      priceExalt,
      priceDivine,
    };
  });
}

async function devQuickParseAndValue(
  league: string,
  rawText: string,
): Promise<QuickPriceCheckResult> {
  const cache = await ensureDevStaticCache();
  const parsed = parseFullPoe2ClipboardText(rawText, cache.resolver);
  if (!parsed) {
    throw new Error("Could not detect a Path of Exile 2 item in clipboard text.");
  }

  let unidentifiedUniqueCandidates: UnidentifiedUniqueCandidate[] = [];
  if (parsed.rarity === "Unique") {
    if (parsed.unidentified && !parsed.name.trim()) {
      const rawCandidates = cache.uniquesByBase.get(parsed.baseType.trim().toLowerCase()) ?? [];
      unidentifiedUniqueCandidates = await hydrateDevUnidentifiedCandidates(
        league,
        parsed,
        rawCandidates,
      );
      if (unidentifiedUniqueCandidates.length === 1) {
        const only = unidentifiedUniqueCandidates[0];
        parsed.name = only.name;
        if (!parsed.tradeCategory && only.tradeCategory) {
          parsed.tradeCategory = only.tradeCategory;
        }
        parsed.richMeta.name = only.name;
      }
    } else {
      const hit =
        cache.uniquesByKey.get(`${parsed.name.toLowerCase()}::${parsed.baseType.toLowerCase()}`) ??
        cache.uniquesByKey.get(parsed.name.toLowerCase());
      if (hit) {
        parsed.name = hit.name;
        parsed.baseType = hit.baseType;
        parsed.tradeCategory = hit.tradeCategory;
      }
    }
  } else if (parsed.rarity === "Normal") {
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

  annotateDevMods(parsed, cache.statsByGroupSkel);

  const quickValuation = await resolveDevFastValuation(league, parsed);
  const autoSelectEnabled = useAppStore.getState().settings.priceCheckAutoSelect;
  const baseFilters = buildDevSuggestedFilters(parsed);
  const couldValue = scoreItemDev(parsed, quickValuation);
  const suggestedFilters = autoSelectEnabled
    ? applyCouldValueToFiltersTs(parsed, couldValue, baseFilters, 0.1)
    : baseFilters;
  const waystoneDanger = detectDangerousWaystoneModsLocal(parsed);
  const awaitingUniqueDisambiguation =
    parsed.rarity === "Unique" &&
    parsed.unidentified &&
    !parsed.name.trim() &&
    unidentifiedUniqueCandidates.length > 1;
  const exchangeUnavailable = !quickValuation && inferDevExchangeCategory(parsed) !== null;
  const shouldAutoSearch =
    !exchangeUnavailable && !awaitingUniqueDisambiguation && !(quickValuation?.isExchangeFastPath ?? false);

  return {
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
    staticDataReady: cache.status.statsLoaded,
    iconUrl:
      quickValuation?.iconUrl ||
      (unidentifiedUniqueCandidates.length === 1 ? unidentifiedUniqueCandidates[0].iconUrl : ""),
    unidentifiedUniqueCandidates,
  };
}

function annotateDevMods(
  item: ParsedPoe2Item,
  byGroupSkel: Map<string, DevCompiledStat[]>,
) {
  const tc = item.tradeCategory ?? "";
  const merged = [];
  let i = 0;
  while (i < item.mods.length) {
    let matchedSpan = 0;
    for (const span of [4, 3, 2]) {
      if (i + span <= item.mods.length) {
        const grp = item.mods[i].group;
        let sameGroup = true;
        for (let k = 1; k < span; k++) {
          if (item.mods[i + k].group !== grp) {
            sameGroup = false;
            break;
          }
        }
        if (sameGroup) {
          const comb = item.mods
            .slice(i, i + span)
            .map((x) => x.text)
            .join("\n");
          const hit = matchDevStat(byGroupSkel, comb, grp, tc);
          if (hit) {
            const m = {
              ...item.mods[i],
              text: comb,
              rawText: item.mods
                .slice(i, i + span)
                .map((x) => x.rawText)
                .join("\n"),
            };
            m.statId = hit.statId;
            m.explicitStatId = hit.explicitStatId;
            m.statText = hit.statText;
            m.negated = hit.negated;
            m.values = hit.values;
            m.primaryValue = hit.primaryValue;
            merged.push(m);
            matchedSpan = span;
            break;
          }
        }
      }
    }
    if (matchedSpan > 0) {
      i += matchedSpan;
      continue;
    }
    const m = { ...item.mods[i], text: stripUnscalableText(item.mods[i].text) };
    const hit = matchDevStat(byGroupSkel, m.text, m.group, tc);
    if (hit) {
      m.statId = hit.statId;
      m.explicitStatId = hit.explicitStatId;
      m.statText = hit.statText;
      m.negated = hit.negated;
      m.values = hit.values;
      m.primaryValue = hit.primaryValue;
    }
    merged.push(m);
    i += 1;
  }
  item.mods = merged.map((m, idx) => ({ ...m, key: `m${idx}` }));
}

function matchDevStat(
  byGroupSkel: Map<string, DevCompiledStat[]>,
  modText: string,
  modGroup: string,
  tc: string,
) {
  const g = modGroup === "augment" ? "rune" : modGroup.toLowerCase();
  const cleanMod = stripUnscalableText(modText).replace(/−/g, "-");
  const skel = canonicalModSkeleton(cleanMod);
  if (!skel) return null;
  const groups =
    g === "explicit"
      ? tc.startsWith("sanctum")
        ? ["sanctum", "explicit", "implicit", "desecrated"]
        : ["explicit", "implicit", "desecrated", "enchant", "crafted", "sanctum"]
      : [g, "explicit"];
  const rawVals = extractNumbers(cleanMod);

  for (const grp of groups) {
    let picked = lookupDevCandidate(byGroupSkel, grp, skel, rawVals, tc);
    let negated = false;

    if (!picked) {
      const flipped = flipPolarity(skel);
      if (flipped) {
        picked = lookupDevCandidate(byGroupSkel, grp, flipped, rawVals, tc);
        if (picked) negated = true;
      }
    }
    if (!picked && grp === "rune" && skel.startsWith("bonded: ")) {
      picked = lookupDevCandidate(byGroupSkel, grp, skel.slice("bonded: ".length), rawVals, tc);
    }

    if (picked) {
      const placeholderVals: number[] = [];
      picked.placeholderSlots.forEach((isPlaceholder, idx) => {
        if (isPlaceholder && idx < rawVals.length) {
          placeholderVals.push(rawVals[idx]);
        }
      });
      const vals = negated ? placeholderVals.map((v) => -v) : placeholderVals;
      const primaryValue =
        vals.length >= 2 && cleanMod.toLowerCase().includes(" to ")
          ? Math.round(((vals[0] + vals[1]) / 2) * 100) / 100
          : (vals[0] ?? null);
      const explicitStatId =
        grp !== "explicit" && ["fractured", "desecrated", "crafted", "implicit", "enchant"].includes(g)
          ? lookupDevCandidate(byGroupSkel, "explicit", skel, rawVals, tc)?.id ?? null
          : null;
      return {
        statId: picked.id,
        explicitStatId,
        statText: picked.text,
        negated,
        values: vals,
        primaryValue,
      };
    }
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

function lookupDevCandidate(
  map: Map<string, DevCompiledStat[]>,
  group: string,
  skel: string,
  modNumbers: number[],
  tc: string,
): DevCompiledStat | null {
  const list = map.get(`${group}::${skel}`);
  if (!list || list.length === 0) return null;
  const valid = list.filter((s) => {
    if (s.literalNumbers.length === 0) return true;
    if (modNumbers.length !== s.placeholderSlots.length) return false;
    return s.literalNumbers.every(
      ([slotIdx, expected]) =>
        slotIdx < modNumbers.length && Math.abs(modNumbers[slotIdx] - expected) <= 1e-6,
    );
  });
  if (valid.length === 0) return null;
  if (valid.length === 1) return valid[0];
  const maxLit = Math.max(...valid.map((s) => s.literalNumbers.length));
  const top = valid.filter((s) => s.literalNumbers.length === maxLit);
  if (top.length === 1) return top[0];
  const order = preferredScopesForStat(skel, tc);
  for (const sc of order) {
    const hit = top.find((s) => s.scope === sc);
    if (hit) return hit;
  }
  return top[0];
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

function inferDevExchangeCategory(item: ParsedPoe2Item): string | null {
  const n = item.name.trim().toLowerCase();
  const b = item.baseType.trim().toLowerCase();
  const cls = item.itemClass.trim().toLowerCase();

  if (n.startsWith("uncut ") || b.startsWith("uncut ")) return "uncut-gems";
  if (item.rarity === "Gem" && cls.includes("support")) return "gems";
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
  if (n.includes("idol") || cls.includes("idol")) return "idols";
  if (n.includes("rune") || cls.includes("socketable") || cls.includes("rune")) return "runes";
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
  const nameLow = normalizeLookupName(item.name);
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
      const hit = snap.items.find((r) => normalizeLookupName(r.name) === nameLow);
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

function buildDevSuggestedFilters(item: ParsedPoe2Item): PriceCheckFilterState {
  const isUnique = item.rarity === "Unique";
  const isWaystone = item.tradeCategory === "map.waystone";
  const isGem = item.rarity === "Gem";
  const extraSockets = hasExtraAugmentSockets(item);
  const exceptional = ["Normal", "Magic"].includes(item.rarity) && !item.corrupted && !item.twiceCorrupted &&
    (extraSockets || (item.quality ?? 0) > 20 || item.name.toLowerCase().startsWith("exceptional "));

  const mods: PriceCheckModFilter[] = [];
  const twins: PriceCheckModFilter[] = [];
  item.mods.forEach((m, modIdx) => {
    if (!m.statId) return;
    const hasExplicitEq = Boolean(m.explicitStatId);
    const bounds = relaxedBoundsForMod(m.primaryValue, Boolean(m.negated), false, 0.1);
    mods.push({
      statId: m.statId,
      explicitStatId: m.explicitStatId,
      useExplicitStat:
        hasExplicitEq && ["fractured", "desecrated", "crafted"].includes(m.group),
      enabled: isUnique && m.statId.includes("|"),
      min: bounds.min,
      max: bounds.max,
      sourceModIndex: modIdx,
      isFracturedTwin: false,
    });
    if (m.group === "fractured" && hasExplicitEq) {
      twins.push({
        statId: m.statId,
        explicitStatId: null,
        useExplicitStat: false,
        enabled: false,
        min: bounds.min,
        max: bounds.max,
        sourceModIndex: modIdx,
        isFracturedTwin: true,
      });
    }
  });
  mods.push(...twins);

  return {
    matchBaseType: exceptional || isValueBearingBaseType(item),
    rarityFilter: exceptional ? "nonunique" :
      isUnique && item.unidentified && !item.name.trim()
        ? "unique"
        : item.rarity === "Rare" && !isWaystone
          ? "rare"
          : item.rarity === "Magic" && item.unidentified && !isWaystone
            ? "magic"
            : null,
    minItemLevel: exceptional && (item.itemLevel ?? 0) >= 81 ? item.itemLevel : null,
    minQuality: (exceptional && (item.quality ?? 0) > 20) || (isGem && (item.quality ?? 0) >= 15)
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
    minSockets: exceptional && extraSockets ? item.sockets : null,
    minWaystoneTier: isWaystone ? item.waystoneStats?.tier ?? null : null,
    minWaystoneRevives: null,
    minWaystoneIir: null,
    minWaystonePackSize: null,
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

async function devExecuteLiveSearch(
  req: PriceCheckSearchRequest,
): Promise<PriceCheckSearchResponse> {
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
  const queryJson = JSON.stringify(buildDevSearchPayload(req));
  let warning: string | null = null;
  const encLeague = encodeURIComponent(req.league);

  try {
    const searchResp = await fetchWithTimeout(
      `/ev-proxy/poe2-trade/api/trade2/search/poe2/${encLeague}`,
      {
        method: "POST",
        headers: { "Content-Type": "application/json", Accept: "application/json" },
        body: queryJson,
      },
      controller,
    );

    if (searchResp.status === 429) {
      const retryHdr = Number.parseInt(searchResp.headers.get("retry-after") ?? "", 10);
      const retrySecs = Number.isFinite(retryHdr) && retryHdr > 0 ? retryHdr : 15;
      const qUrl = `https://www.pathofexile.com/trade2/search/poe2/${encLeague}?q=${encodeURIComponent(queryJson)}`;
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
        warning: `Trade API busy — ready in ${retrySecs}s`,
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
    const qUrl = `https://www.pathofexile.com/trade2/search/poe2/${encLeague}?q=${encodeURIComponent(queryJson)}`;
    const tradeUrl =
      qUrl.length <= 1900
        ? qUrl
        : `https://www.pathofexile.com/trade2/search/poe2/${encLeague}/${searchData.id}`;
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
        `/ev-proxy/poe2-trade/api/trade2/fetch/${chunk}?query=${encodeURIComponent(searchData.id)}&realm=poe2`,
        {},
        controller,
      );
      if (fetchResp.status === 429) {
        const retryHdr = Number.parseInt(fetchResp.headers.get("retry-after") ?? "", 10);
        const retrySecs = Number.isFinite(retryHdr) && retryHdr > 0 ? retryHdr : 15;
        fetchRetrySecs = retrySecs;
        if (listings.length === 0) {
          fetchRateLimited = true;
          warning = `Trade API busy — ready in ${retrySecs}s`;
        } else {
          warning = `Showing first ${listings.length} listings (Trade API busy — ready in ${retrySecs}s)`;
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
      const enriched = JSON.stringify({ ...req.parsedItem.richMeta, rawText: req.parsedItem.rawText });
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
    return {
      type: "count",
      value: { min: Math.max(1, cf.countMin) },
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

export function buildPriceCheckTradeJson(
  parsedItem: ParsedPoe2Item,
  filters: PriceCheckFilterState,
  includeDisabledMods = false,
): string {
  const payload = buildDevSearchPayload({
    league: "",
    parsedItem,
    filters,
    saveHistory: false,
  });
  if (includeDisabledMods) {
    const query = payload.query as Record<string, unknown>;
    const coveredMembers = new Set<number>();
    for (const c of filters.combinedMods ?? []) {
      if (c.enabled && (c.statEntries.length > 0 || c.pseudoStatId)) {
        for (const idx of c.memberModIndices) coveredMembers.add(idx);
      }
    }
    const allStatFilters: Record<string, unknown>[] = filters.mods.map((m) => {
      const id = m.useExplicitStat && m.explicitStatId ? m.explicitStatId : m.statId;
      const val: Record<string, number> = {};
      if (m.min !== null && Number.isFinite(m.min)) val.min = m.min;
      if (m.max !== null && Number.isFinite(m.max)) val.max = m.max;
      const effectivelyEnabled =
        m.enabled && !(typeof m.sourceModIndex === "number" && coveredMembers.has(m.sourceModIndex));
      return Object.keys(val).length > 0
        ? { id, value: val, disabled: !effectivelyEnabled }
        : { id, disabled: !effectivelyEnabled };
    });
    const combinedGroups: Record<string, unknown>[] = [];
    for (const c of filters.combinedMods ?? []) {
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
        allStatFilters.push(
          Object.keys(val).length > 0
            ? { id: directId, value: val, disabled: !c.enabled }
            : { id: directId, disabled: !c.enabled },
        );
      } else if (c.statEntries.length > 0) {
        combinedGroups.push(buildCombinedTradeGroup(c, !c.enabled));
      }
    }
    query.stats = [{ type: "and", filters: allStatFilters }, ...combinedGroups];
  }
  return JSON.stringify(payload);
}

function buildDevSearchPayload(
  req: PriceCheckSearchRequest,
  forceCountMode = false,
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
    if (item.baseType.trim()) query.type = item.baseType.trim();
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

  const statFilters: Record<string, unknown>[] = f.mods
    .filter(
      (m) =>
        m.enabled && !(typeof m.sourceModIndex === "number" && coveredMembers.has(m.sourceModIndex)),
    )
    .map((m) => {
      const id = m.useExplicitStat && m.explicitStatId ? m.explicitStatId : m.statId;
      const val: Record<string, number> = {};
      if (m.min !== null && Number.isFinite(m.min)) val.min = m.min;
      if (m.max !== null && Number.isFinite(m.max)) val.max = m.max;
      return Object.keys(val).length > 0 ? { id, value: val, disabled: false } : { id, disabled: false };
    });
  const combinedGroups: Record<string, unknown>[] = [];
  for (const c of f.combinedMods ?? []) {
    if (!c.enabled || (c.statEntries.length === 0 && !c.pseudoStatId)) continue;
    const directId =
      c.pseudoStatId && !forceCountMode && c.mode !== "count"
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
          ? { id: directId, value: val, disabled: false }
          : { id: directId, disabled: false },
      );
    } else if (c.statEntries.length > 0) {
      combinedGroups.push(buildCombinedTradeGroup(c, false, forceCountMode));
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
  if (f.minItemLevel || f.maxItemLevel) {
    typeF.ilvl = {
      ...(f.minItemLevel ? { min: f.minItemLevel } : {}),
      ...(f.maxItemLevel ? { max: f.maxItemLevel } : {}),
    };
  }
  if (f.minQuality || f.maxQuality) {
    typeF.quality = {
      ...(f.minQuality ? { min: f.minQuality } : {}),
      ...(f.maxQuality ? { max: f.maxQuality } : {}),
    };
  }
  if (Object.keys(typeF).length > 0) filters.type_filters = { disabled: false, filters: typeF };

  if (f.minRequiresLevel || f.maxRequiresLevel) {
    filters.req_filters = {
      disabled: false,
      filters: {
        lvl: {
          ...(f.minRequiresLevel ? { min: f.minRequiresLevel } : {}),
          ...(f.maxRequiresLevel ? { max: f.maxRequiresLevel } : {}),
        },
      },
    };
  }

  const eqF: Record<string, unknown> = {};
  const addRange = (k: string, lo?: number | null, hi?: number | null) => {
    if (lo || hi) {
      eqF[k] = { ...(lo ? { min: lo } : {}), ...(hi ? { max: hi } : {}) };
    }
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
  if (f.minWaystoneTier || f.maxWaystoneTier) {
    mapF.map_tier = {
      ...(f.minWaystoneTier ? { min: f.minWaystoneTier } : {}),
      ...(f.maxWaystoneTier ? { max: f.maxWaystoneTier } : {}),
    };
  }
  if (f.minWaystoneRevives !== null) mapF.map_revives = { min: f.minWaystoneRevives };
  if (f.minWaystoneIir || f.maxWaystoneIir) {
    mapF.map_iir = {
      ...(f.minWaystoneIir ? { min: f.minWaystoneIir } : {}),
      ...(f.maxWaystoneIir ? { max: f.maxWaystoneIir } : {}),
    };
  }
  if (f.minWaystonePackSize || f.maxWaystonePackSize) {
    mapF.map_packsize = {
      ...(f.minWaystonePackSize ? { min: f.minWaystonePackSize } : {}),
      ...(f.maxWaystonePackSize ? { max: f.maxWaystonePackSize } : {}),
    };
  }
  if (Object.keys(mapF).length > 0) filters.map_filters = { disabled: false, filters: mapF };

  const miscF: Record<string, unknown> = {};
  if (f.corrupted === "yes") miscF.corrupted = { option: "true" };
  if (f.corrupted === "no") miscF.corrupted = { option: "false" };
  if (f.twiceCorrupted === "yes") miscF.twice_corrupted = { option: "true" };
  if (f.twiceCorrupted === "no") miscF.twice_corrupted = { option: "false" };
  if (f.identified === "yes") miscF.identified = { option: "true" };
  if (f.identified === "no") miscF.identified = { option: "false" };
  if (f.minUnidentifiedTier || f.maxUnidentifiedTier) {
    miscF.unidentified_tier = {
      ...(f.minUnidentifiedTier ? { min: f.minUnidentifiedTier } : {}),
      ...(f.maxUnidentifiedTier ? { max: f.maxUnidentifiedTier } : {}),
    };
  }
  if (f.minGemLevel) miscF.gem_level = { min: f.minGemLevel };
  if (item.rarity === "Gem" && f.minGemSockets) miscF.gem_sockets = { min: f.minGemSockets };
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
  defaultBucket: "enchant" | "rune" | "implicit" | "fractured" | "explicit" | "crafted" | "desecrated",
  buckets: Record<"enchant" | "rune" | "implicit" | "fractured" | "explicit" | "crafted" | "desecrated", string[]>,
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
        flags?: Record<string, unknown>;
        fractured?: unknown;
        crafted?: unknown;
        desecrated?: unknown;
        rune?: unknown;
        enchant?: unknown;
      };
      const flags = obj.flags ?? {};
      if (flags.fractured || obj.fractured) bucket = "fractured";
      else if (flags.desecrated || obj.desecrated) bucket = "desecrated";
      else if (flags.crafted || obj.crafted) bucket = "crafted";
      else if (flags.rune || obj.rune) bucket = "rune";
      else if (flags.enchant || obj.enchant) bucket = "enchant";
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
  };
  routeDevMods(item.enchantMods, "enchant", buckets);
  routeDevMods(item.runeMods, "rune", buckets);
  routeDevMods(item.implicitMods, "implicit", buckets);
  routeDevMods(item.fracturedMods, "fractured", buckets);
  routeDevMods(item.explicitMods, "explicit", buckets);
  routeDevMods(item.craftedMods, "crafted", buckets);
  routeDevMods(item.desecratedMods, "desecrated", buckets);

  return JSON.stringify({
    itemClass: "",
    rarity,
    name: rawName || typeLine || baseType,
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
} {
  const norm = t.replace(/−/g, "-");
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
    .replace(/[ \t]+/g, " ")
    .trim()
    .toLowerCase();
  return { skeleton, placeholderSlots, literalNumbers };
}

function stripUnscalableText(t: string): string {
  return t
    .replace(/\s*(?:—|–|-)\s*unscalable value\b/gi, "")
    .replace(/\s*\(unscalable value\)/gi, "")
    .trim();
}

function canonicalModSkeleton(t: string): string {
  return stripUnscalableText(t)
    .replace(/(^|[^A-Za-z0-9])[+-]?\d+(?:\.\d+)?/g, "$1#")
    .replace(/[ \t]+/g, " ")
    .trim()
    .toLowerCase();
}

function flipPolarity(skel: string): string | null {
  if (skel.includes(" reduced ")) return skel.replace(" reduced ", " increased ");
  if (skel.includes(" increased ")) return skel.replace(" increased ", " reduced ");
  if (skel.includes(" less ")) return skel.replace(" less ", " more ");
  if (skel.includes(" more ")) return skel.replace(" more ", " less ");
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
    "weapon.dagger": "Daggers",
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
  };
  return map[tc] ?? "";
}

function refineCategory(gid: string, base: string): string {
  const b = base.toLowerCase();
  if (gid === "weapon") {
    if (b.includes("spear")) return "weapon.spear";
    if (b.includes("sceptre")) return "weapon.sceptre";
    if (b.includes("crossbow")) return "weapon.crossbow";
    if (b.includes("bow")) return "weapon.bow";
    if (b.includes("quarterstaff")) return "weapon.warstaff";
    if (b.includes("staff")) return "weapon.staff";
    if (b.includes("wand")) return "weapon.wand";
    if (b.includes("greatsword") || b.includes("claymore") || b.includes("two hand sword")) return "weapon.twosword";
    if (b.includes("sword") || b.includes("rapier") || b.includes("blade") || b.includes("sabre")) return "weapon.onesword";
    if (b.includes("dagger") || b.includes("kris") || b.includes("dirk") || b.includes("stiletto")) return "weapon.dagger";
    if (b.includes("talisman")) return "weapon.talisman";
    if (b.includes("trap")) return "weapon.trap";
  }
  if (gid === "armour") {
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
    if (b.includes("quiver")) return "armour.quiver";
    if (b.includes("buckler")) return "armour.buckler";
    if (b.includes("focus") || b.includes("foci") || b.includes("effigy") || b.includes("talisman")) {
      return "armour.focus";
    }
    if (b.includes("shield") || b.includes("targe") || b.includes("aegis")) return "armour.shield";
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
