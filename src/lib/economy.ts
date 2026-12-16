import { isTauriRuntime } from "@/lib/tauri";
import type {
  AssetCacheStats,
  CurrencyRates,
  EconomyCategoryResponse,
  EconomyFavoriteRecord,
  EconomyItemRow,
  GlobalItemSearchResponse,
  GlobalSearchItemMatch,
  HomeMarketWatchResponse,
  LeagueInfo,
  StaticTradeIcon,
} from "@/types/app";

const DEV_FAVORITES_KEY = "exilevault2.economy_favorites.v1";
const DEV_TTL_SECS = 30 * 60;

// In-flight deduplication across React StrictMode / concurrent screen renders
const inFlight = new Map<string, Promise<unknown>>();

function dedupe<T>(key: string, fn: () => Promise<T>): Promise<T> {
  const existing = inFlight.get(key) as Promise<T> | undefined;
  if (existing) return existing;
  const p = fn().finally(() => {
    inFlight.delete(key);
  });
  inFlight.set(key, p);
  return p;
}

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

// ---------------------------------------------------------------------------
// Public API (Rust Tauri commands in desktop; identical live poe.ninja in Vite dev QA)
// ---------------------------------------------------------------------------

export async function fetchEconomyLeagues(forceRefresh = false): Promise<LeagueInfo[]> {
  return dedupe(`leagues:${forceRefresh}`, async () => {
    if (isTauriRuntime()) {
      return tauriInvoke<LeagueInfo[]>("economy_get_leagues", { forceRefresh });
    }
    return devFetchLeagues(forceRefresh);
  });
}

export async function fetchEconomyCategory(
  league: string,
  category: string,
  forceRefresh = false,
): Promise<EconomyCategoryResponse> {
  return dedupe(`cat:${league}:${category}:${forceRefresh}`, async () => {
    if (isTauriRuntime()) {
      return tauriInvoke<EconomyCategoryResponse>("economy_get_category", {
        league,
        category,
        forceRefresh,
      });
    }
    return devFetchCategory(league, category, forceRefresh);
  });
}

export async function fetchHomeMarketWatch(
  league: string,
  forceRefresh = false,
): Promise<HomeMarketWatchResponse> {
  return dedupe(`home:${league}:${forceRefresh}`, async () => {
    if (isTauriRuntime()) {
      return tauriInvoke<HomeMarketWatchResponse>("economy_get_home_watch", {
        league,
        forceRefresh,
      });
    }
    return devFetchHomeWatch(league, forceRefresh);
  });
}

export const ECONOMY_CATEGORY_LABELS: Record<string, string> = {
  currency: "Currency",
  "atziris-temple": "Atziri's Temple",
  essences: "Essences",
  delirium: "Delirium",
  breach: "Breach",
  abyss: "Abyss",
  fragments: "Fragments",
  runes: "Runes",
  ritual: "Ritual",
  "soul-cores": "Soul Cores",
  idols: "Idols",
  "uncut-gems": "Uncut Gems",
  expedition: "Expedition",
  verisium: "Verisium & Alloys",
  forgemarks: "Forgemarks",
  gems: "Lineage Gems",
  unique: "Unique",
};

/**
 * Punctuation & apostrophe-insensitive search normalizer matching Rust `normalize_search_text`:
 * `"Aldur's Legacy"` -> `"aldurs legacy"`, `"Hinekora's Lock"` -> `"hinekoras lock"`.
 */
export function normalizeSearchText(raw: string): string {
  return raw
    .replace(/['’‘`]/g, "")
    .replace(/[^A-Za-z0-9]+/g, " ")
    .trim()
    .toLowerCase();
}

export function scoreSearchMatch(
  name: string,
  secondary: string | null | undefined,
  normQuery: string,
): number {
  if (!normQuery) return 0;
  const normName = normalizeSearchText(name);
  if (normName === normQuery) return 1000;
  if (normName.startsWith(normQuery)) return 800;
  const words = normName.split(" ").filter(Boolean);
  if (words.some((w) => w.startsWith(normQuery))) return 600;
  const qTokens = normQuery.split(" ").filter(Boolean);
  if (qTokens.length > 1 && qTokens.every((qt) => words.some((w) => w.startsWith(qt)))) {
    return 550;
  }
  if (normName.includes(normQuery)) return 400;
  if (qTokens.length > 1 && qTokens.every((qt) => normName.includes(qt))) return 250;
  if (secondary) {
    const normSec = normalizeSearchText(secondary);
    if (normSec) {
      if (normSec === normQuery || normSec.startsWith(normQuery)) return 220;
      if (normSec.includes(normQuery)) return 180;
      if (qTokens.length > 1 && qTokens.every((qt) => normSec.includes(qt))) return 180;
    }
  }
  return 0;
}

export async function searchAllEconomyItems(
  league: string,
  query: string,
  limit = 30,
): Promise<GlobalItemSearchResponse> {
  if (isTauriRuntime()) {
    return tauriInvoke<GlobalItemSearchResponse>("economy_search_all", {
      league,
      query,
      limit,
    });
  }
  return devSearchAllEconomyItems(league, query, limit);
}

export async function listEconomyFavorites(): Promise<EconomyFavoriteRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<EconomyFavoriteRecord[]>("economy_list_favorites");
  }
  return devReadFavorites();
}

export async function toggleEconomyFavorite(input: {
  itemId: string;
  category: string;
  itemName: string;
  iconUrl: string;
}): Promise<boolean> {
  if (isTauriRuntime()) {
    return tauriInvoke<boolean>("economy_toggle_favorite", input);
  }
  const existing = devReadFavorites();
  const idx = existing.findIndex(
    (f) => f.itemId === input.itemId && f.category === input.category,
  );
  if (idx >= 0) {
    existing.splice(idx, 1);
    devWriteFavorites(existing);
    return false;
  }
  existing.unshift({
    itemId: input.itemId,
    category: input.category,
    itemName: input.itemName,
    iconUrl: input.iconUrl,
    createdAt: Math.floor(Date.now() / 1000),
  });
  devWriteFavorites(existing);
  return true;
}

export async function syncStaticTradeIcons(force = false): Promise<StaticTradeIcon[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<StaticTradeIcon[]>("assets_sync_static_icons", { force });
  }
  return [];
}

export async function prefetchCoreAssets(urls: string[]): Promise<void> {
  if (isTauriRuntime() && urls.length > 0) {
    await tauriInvoke("assets_prefetch", { urls });
  }
}

export async function fetchAssetCacheStats(): Promise<AssetCacheStats> {
  if (isTauriRuntime()) {
    return tauriInvoke<AssetCacheStats>("assets_get_cache_stats");
  }
  return {
    fileCount: 0,
    totalBytes: 0,
    cacheDir: "Browser Preview (Rust disk cache active in Tauri desktop app)",
  };
}

export async function clearAssetCache(): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("assets_clear_cache");
  }
}

// ---------------------------------------------------------------------------
// Standalone Vite Dev Preview Fallback (Live poe.ninja via Vite proxy — ZERO mocks)
// ---------------------------------------------------------------------------

interface RawExchangeOverview {
  core?: {
    items?: RawItemMeta[];
    rates?: Record<string, number>;
    primary?: string;
    secondary?: string;
  };
  lines?: RawExchangeLine[];
  items?: RawItemMeta[];
}

interface RawExchangeLine {
  id: string;
  primaryValue?: number;
  volumePrimaryValue?: number;
  maxVolumeCurrency?: string;
  maxVolumeRate?: number;
  sparkline?: {
    totalChange?: number;
    data?: (number | null)[];
  };
}

interface RawItemMeta {
  id: string;
  name: string;
  image?: string;
  category?: string;
  detailsId?: string;
}

const devRawCache = new Map<string, { fetchedAt: number; data: RawExchangeOverview }>();
let devLeaguesCache: { fetchedAt: number; leagues: LeagueInfo[] } | null = null;
const devWarmingSearchLeagues = new Set<string>();

function triggerDevBackgroundWarmAll(league: string): void {
  const key = league.toLowerCase();
  if (devWarmingSearchLeagues.has(key)) return;
  devWarmingSearchLeagues.add(key);
  void (async () => {
    let warmedAny = false;
    try {
      const seenTypes = new Set<string>();
      for (const [slug, meta] of Object.entries(CATEGORY_TO_API)) {
        if (seenTypes.has(meta.apiType)) continue;
        seenTypes.add(meta.apiType);
        const cacheKey = `${league}::${meta.apiType}`;
        const existing = devRawCache.get(cacheKey);
        if (existing && nowSecs() - existing.fetchedAt < DEV_TTL_SECS) continue;
        try {
          await devFetchCategory(league, slug, false);
          warmedAny = true;
          await new Promise((r) => window.setTimeout(r, 90));
        } catch {
          // ignore individual category error in dev preview
        }
      }
    } finally {
      devWarmingSearchLeagues.delete(key);
      if (warmedAny && typeof window !== "undefined") {
        window.dispatchEvent(
          new CustomEvent("ev-dev-economy-search-warmed", { detail: league }),
        );
      }
    }
  })();
}

function devSearchAllEconomyItems(
  league: string,
  query: string,
  limit: number,
): GlobalItemSearchResponse {
  const allCats = Object.keys(CATEGORY_TO_API);
  const totalCategories = allCats.length;
  let cachedCategories = 0;
  let staleOrMissing = false;
  const now = nowSecs();

  for (const slug of allCats) {
    const meta = CATEGORY_TO_API[slug];
    const cached = devRawCache.get(`${league}::${meta.apiType}`);
    if (cached) {
      cachedCategories += 1;
      if (now - cached.fetchedAt >= DEV_TTL_SECS) staleOrMissing = true;
    } else {
      staleOrMissing = true;
    }
  }

  if (staleOrMissing) {
    triggerDevBackgroundWarmAll(league);
  }

  const normQuery = normalizeSearchText(query);
  if (!normQuery) {
    return {
      league,
      query,
      results: [],
      cachedCategories,
      totalCategories,
      warmingInBackground: staleOrMissing,
    };
  }

  const currencyCached = devRawCache.get(`${league}::Currency`);
  const knownRates = currencyCached
    ? devNormalizeOverview(currencyCached.data, "currency", "excludeVaal").rates
    : undefined;

  const matches: GlobalSearchItemMatch[] = [];
  const seen = new Set<string>();

  for (const slug of allCats) {
    const meta = CATEGORY_TO_API[slug];
    const cached = devRawCache.get(`${league}::${meta.apiType}`);
    if (!cached) continue;
    const { items } = devNormalizeOverview(cached.data, slug, meta.filter, knownRates);
    const categoryLabel = ECONOMY_CATEGORY_LABELS[slug] ?? slug;
    for (const row of items) {
      const score = scoreSearchMatch(row.name, row.detailsId, normQuery);
      if (score === 0) continue;
      const dedupeKey = `${row.category}::${row.id}`;
      if (seen.has(dedupeKey)) continue;
      seen.add(dedupeKey);
      matches.push({
        id: row.id,
        detailsId: row.detailsId,
        name: row.name,
        baseType: null,
        category: row.category,
        categoryLabel,
        iconUrl: row.iconUrl,
        priceDivine: row.priceDivine,
        priceExalt: row.priceExalt,
        priceChaos: row.priceChaos,
        priceAnnul: row.priceAnnul,
        defaultDisplayCurrency: row.defaultDisplayCurrency,
        change7dPercent: row.change7dPercent,
        volume24h: row.volume24h,
        isUnique: false,
        tradeUrl: null,
        matchScore: score,
      });
    }
  }

  matches.sort((a, b) => {
    if (b.matchScore !== a.matchScore) return b.matchScore - a.matchScore;
    const aEx = a.priceExalt ?? 0;
    const bEx = b.priceExalt ?? 0;
    if (bEx !== aEx) return bEx - aEx;
    if (a.name.length !== b.name.length) return a.name.length - b.name.length;
    return a.name.localeCompare(b.name);
  });

  return {
    league,
    query,
    results: matches.slice(0, Math.max(1, Math.min(100, limit))),
    cachedCategories,
    totalCategories,
    warmingInBackground: staleOrMissing,
  };
}

const CATEGORY_TO_API: Record<
  string,
  { apiType: string; filter: "all" | "excludeVaal" | "onlyVaal" }
> = {
  currency: { apiType: "Currency", filter: "excludeVaal" },
  "atziris-temple": { apiType: "Currency", filter: "onlyVaal" },
  essences: { apiType: "Essences", filter: "all" },
  delirium: { apiType: "Delirium", filter: "all" },
  breach: { apiType: "Breach", filter: "all" },
  abyss: { apiType: "Abyss", filter: "all" },
  fragments: { apiType: "Fragments", filter: "all" },
  runes: { apiType: "Runes", filter: "all" },
  ritual: { apiType: "Ritual", filter: "all" },
  "soul-cores": { apiType: "SoulCores", filter: "all" },
  idols: { apiType: "Idols", filter: "all" },
  "uncut-gems": { apiType: "UncutGems", filter: "all" },
  expedition: { apiType: "Expedition", filter: "all" },
  verisium: { apiType: "Verisium", filter: "all" },
  forgemarks: { apiType: "Forgemarks", filter: "all" },
  gems: { apiType: "LineageSupportGems", filter: "all" },
};

const HOME_MOVER_CATS = [
  "currency",
  "fragments",
  "essences",
  "breach",
  "ritual",
  "soul-cores",
  "verisium",
  "forgemarks",
];

function nowSecs(): number {
  return Math.floor(Date.now() / 1000);
}

function devReadFavorites(): EconomyFavoriteRecord[] {
  try {
    const raw = window.localStorage.getItem(DEV_FAVORITES_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as EconomyFavoriteRecord[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function devWriteFavorites(list: EconomyFavoriteRecord[]): void {
  try {
    window.localStorage.setItem(DEV_FAVORITES_KEY, JSON.stringify(list));
  } catch {
    // ignore quota errors in browser preview
  }
}

async function devFetchLeagues(forceRefresh: boolean): Promise<LeagueInfo[]> {
  if (
    !forceRefresh &&
    devLeaguesCache &&
    nowSecs() - devLeaguesCache.fetchedAt < 3600 &&
    devLeaguesCache.leagues.length > 0
  ) {
    return devLeaguesCache.leagues;
  }
  try {
    const res = await fetch("/ev-proxy/poe-ninja/poe2/api/data/index-state");
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const json = (await res.json()) as {
      economyLeagues?: {
        name: string;
        url?: string;
        displayName?: string;
        hardcore?: boolean;
        indexed?: boolean;
        isPrivate?: boolean;
      }[];
    };
    let defaultAssigned = false;
    const leagues: LeagueInfo[] = [];
    for (const lg of json.economyLeagues ?? []) {
      if (lg.isPrivate || !lg.name?.trim()) continue;
      const lower = lg.name.toLowerCase();
      const isPerm = lower === "standard" || lower === "hardcore";
      const isDefault = !defaultAssigned && !lg.hardcore && !isPerm;
      if (isDefault) defaultAssigned = true;
      leagues.push({
        name: lg.name,
        displayName: lg.displayName?.trim() || lg.name,
        url: lg.url ?? "",
        hardcore: Boolean(lg.hardcore),
        indexed: Boolean(lg.indexed),
        isDefault,
      });
    }
    if (leagues.length > 0) {
      if (!defaultAssigned) leagues[0].isDefault = true;
      devLeaguesCache = { fetchedAt: nowSecs(), leagues };
      return leagues;
    }
  } catch {
    // fall through
  }
  return [
    {
      name: "Forbidden Rites",
      displayName: "Forbidden Rites",
      url: "forbiddenrites",
      hardcore: false,
      indexed: true,
      isDefault: true,
    },
    {
      name: "Standard",
      displayName: "Standard",
      url: "standard",
      hardcore: false,
      indexed: false,
      isDefault: false,
    },
  ];
}

async function devFetchRawExchange(
  league: string,
  apiType: string,
  forceRefresh: boolean,
): Promise<{ fetchedAt: number; fromCache: boolean; data: RawExchangeOverview }> {
  const key = `${league}::${apiType}`;
  const cached = devRawCache.get(key);
  if (!forceRefresh && cached && nowSecs() - cached.fetchedAt < DEV_TTL_SECS) {
    return { fetchedAt: cached.fetchedAt, fromCache: true, data: cached.data };
  }

  return dedupe(`devraw:${key}:${forceRefresh}`, async () => {
    const existing = devRawCache.get(key);
    if (!forceRefresh && existing && nowSecs() - existing.fetchedAt < DEV_TTL_SECS) {
      return { fetchedAt: existing.fetchedAt, fromCache: true, data: existing.data };
    }
    const url = `/ev-proxy/poe-ninja/poe2/api/economy/exchange/current/overview?league=${encodeURIComponent(league)}&type=${encodeURIComponent(apiType)}`;
    const res = await fetch(url);
    if (res.status === 204 || res.status === 404) {
      const empty: RawExchangeOverview = { lines: [], items: [] };
      const ts = nowSecs();
      devRawCache.set(key, { fetchedAt: ts, data: empty });
      return { fetchedAt: ts, fromCache: false, data: empty };
    }
    if (!res.ok) throw new Error(`poe.ninja HTTP ${res.status}`);
    const data = (await res.json()) as RawExchangeOverview;
    const ts = nowSecs();
    devRawCache.set(key, { fetchedAt: ts, data });
    return { fetchedAt: ts, fromCache: false, data };
  });
}

function devExtractRates(
  raw: RawExchangeOverview,
  fallback?: CurrencyRates,
): CurrencyRates {
  const core = raw.core ?? {};
  const primary = (core.primary || fallback?.primary || "divine").toLowerCase();
  const secondary = (core.secondary || fallback?.secondary || "chaos").toLowerCase();
  let divineToExalt = core.rates?.exalted ?? fallback?.divineToExalt ?? null;
  let divineToChaos = core.rates?.chaos ?? fallback?.divineToChaos ?? null;
  let divineToAnnul = core.rates?.annul ?? fallback?.divineToAnnul ?? null;

  if (primary === "divine") {
    for (const line of raw.lines ?? []) {
      const pv = line.primaryValue ?? 0;
      if (!Number.isFinite(pv) || pv <= 0) continue;
      if (line.id === "exalted" && !divineToExalt) divineToExalt = 1 / pv;
      if (line.id === "chaos" && !divineToChaos) divineToChaos = 1 / pv;
      if (line.id === "annul") divineToAnnul = 1 / pv;
    }
  }

  return { primary, secondary, divineToExalt, divineToChaos, divineToAnnul };
}

function devComputeDelta(price: number, pct: number): number {
  if (!Number.isFinite(price) || !Number.isFinite(pct) || pct === 0) return 0;
  const factor = 1 + pct / 100;
  if (factor <= 0.05) return price * (pct / 100);
  return price - price / factor;
}

function devNormalizeOverview(
  raw: RawExchangeOverview,
  uiCategory: string,
  filter: "all" | "excludeVaal" | "onlyVaal",
  fallbackRates?: CurrencyRates,
): { rates: CurrencyRates; items: EconomyItemRow[] } {
  const rates = devExtractRates(raw, fallbackRates);
  const metaMap = new Map<string, RawItemMeta>();
  for (const it of raw.core?.items ?? []) metaMap.set(it.id, it);
  for (const it of raw.items ?? []) metaMap.set(it.id, it);

  const rows: EconomyItemRow[] = [];
  for (const line of raw.lines ?? []) {
    const pv = line.primaryValue ?? 0;
    if (!Number.isFinite(pv) || pv <= 0) continue;
    const meta = metaMap.get(line.id);
    const subCategory = meta?.category ?? "";
    const isVaal = subCategory.toLowerCase() === "vaal";
    if (filter === "excludeVaal" && isVaal) continue;
    if (filter === "onlyVaal" && !isVaal) continue;

    const priceDivine =
      rates.primary === "divine"
        ? pv
        : rates.primary === "exalted" && rates.divineToExalt
          ? pv / rates.divineToExalt
          : pv;

    const priceExalt = rates.divineToExalt ? priceDivine * rates.divineToExalt : null;
    const priceChaos = rates.divineToChaos ? priceDivine * rates.divineToChaos : null;
    const priceAnnul = rates.divineToAnnul ? priceDivine * rates.divineToAnnul : null;

    const rawImg = meta?.image?.trim() ?? "";
    const iconUrl = rawImg.startsWith("https://")
      ? rawImg
      : rawImg.startsWith("/")
        ? `https://web.poecdn.com${rawImg}`
        : "";

    const rawMaxCurr = (line.maxVolumeCurrency ?? "divine").toLowerCase();
    const maxVolNorm =
      rawMaxCurr === "exalted" || rawMaxCurr === "exalt"
        ? "exalt"
        : rawMaxCurr === "chaos"
          ? "chaos"
          : rawMaxCurr === "annul"
            ? "annul"
            : "divine";

    let defaultDisplayCurrency = "divine";
    if (line.id === "divine") {
      defaultDisplayCurrency =
        rates.secondary === "chaos" && rates.divineToChaos ? "chaos" : "exalt";
    } else if (line.id === "exalted") {
      defaultDisplayCurrency = "divine";
    } else if (priceDivine >= 0.05 || (maxVolNorm === "divine" && priceDivine >= 0.01)) {
      defaultDisplayCurrency = "divine";
    } else if (maxVolNorm === "chaos" && rates.divineToChaos) {
      defaultDisplayCurrency = "chaos";
    } else if (rates.divineToExalt) {
      defaultDisplayCurrency = "exalt";
    }

    const change7dPercent = Number.isFinite(line.sparkline?.totalChange)
      ? (line.sparkline?.totalChange ?? 0)
      : 0;
    const rawData = (line.sparkline?.data ?? []).filter(
      (v): v is number => typeof v === "number" && Number.isFinite(v),
    );
    const sparklinePoints =
      rawData.length > 0 ? [100, ...rawData.map((pct) => Math.max(1, 100 + pct))] : [];

    const volHourly = Math.max(0, line.volumePrimaryValue ?? 0);
    const volume24h = pv > 0 ? (volHourly / pv) * 24 : 0;

    rows.push({
      id: line.id,
      detailsId: meta?.detailsId || line.id,
      name: meta?.name || line.id,
      category: uiCategory,
      subCategory,
      iconUrl,
      priceDivine,
      priceExalt,
      priceChaos,
      priceAnnul,
      defaultDisplayCurrency,
      maxVolumeCurrency: maxVolNorm,
      maxVolumeRate: line.maxVolumeRate ?? 0,
      volume24h,
      volumePrimaryHourly: volHourly,
      change7dPercent,
      deltaDivine7d: devComputeDelta(priceDivine, change7dPercent),
      deltaExalt7d: priceExalt !== null ? devComputeDelta(priceExalt, change7dPercent) : null,
      deltaChaos7d: priceChaos !== null ? devComputeDelta(priceChaos, change7dPercent) : null,
      deltaAnnul7d: priceAnnul !== null ? devComputeDelta(priceAnnul, change7dPercent) : null,
      sparklinePoints,
    });
  }

  rows.sort((a, b) => b.priceDivine - a.priceDivine);
  return { rates, items: rows };
}

async function devFetchCategory(
  league: string,
  category: string,
  forceRefresh: boolean,
): Promise<EconomyCategoryResponse> {
  if (category === "favorites") {
    const favs = devReadFavorites();
    const curr = await devFetchCategory(league, "currency", forceRefresh);
    const rowByKey = new Map<string, EconomyItemRow>();
    const rowById = new Map<string, EconomyItemRow>();
    for (const r of curr.items) {
      rowByKey.set(`${r.id}::${r.category}`, r);
      rowById.set(r.id, r);
    }
    const extraCats = Array.from(
      new Set(favs.map((f) => f.category).filter((c) => c !== "currency")),
    );
    for (const c of extraCats) {
      const resp = await devFetchCategory(league, c, forceRefresh);
      for (const r of resp.items) {
        rowByKey.set(`${r.id}::${r.category}`, r);
        if (!rowById.has(r.id)) rowById.set(r.id, r);
      }
    }
    const items: EconomyItemRow[] = [];
    for (const fav of favs) {
      const hit = rowByKey.get(`${fav.itemId}::${fav.category}`) ?? rowById.get(fav.itemId);
      if (hit) items.push(hit);
    }
    return {
      league,
      category: "favorites",
      fetchedAt: curr.fetchedAt,
      fromCache: curr.fromCache,
      isStale: false,
      rates: curr.rates,
      items,
      warning: null,
    };
  }

  const mapping = CATEGORY_TO_API[category] ?? { apiType: "Currency", filter: "all" };
  let fallbackRates: CurrencyRates | undefined;
  if (mapping.apiType !== "Currency") {
    const currRaw = await devFetchRawExchange(league, "Currency", false);
    fallbackRates = devExtractRates(currRaw.data);
  }
  const fetched = await devFetchRawExchange(league, mapping.apiType, forceRefresh);
  const { rates, items } = devNormalizeOverview(
    fetched.data,
    category,
    mapping.filter,
    fallbackRates,
  );
  return {
    league,
    category,
    fetchedAt: fetched.fetchedAt,
    fromCache: fetched.fromCache,
    isStale: false,
    rates,
    items,
    warning: null,
  };
}

async function devFetchHomeWatch(
  league: string,
  forceRefresh: boolean,
): Promise<HomeMarketWatchResponse> {
  const curr = await devFetchCategory(league, "currency", forceRefresh);
  const allRows: EconomyItemRow[] = [...curr.items];
  const favs = devReadFavorites();

  const extraCats = new Set<string>([
    ...HOME_MOVER_CATS.filter((c) => c !== "currency"),
    "atziris-temple",
    ...favs.map((f) => f.category).filter((c) => c !== "currency"),
  ]);

  const settled = await Promise.allSettled(
    Array.from(extraCats).map((c) => devFetchCategory(league, c, forceRefresh)),
  );
  for (const res of settled) {
    if (res.status === "fulfilled") {
      allRows.push(...res.value.items);
    }
  }

  const byKey = new Map<string, EconomyItemRow>();
  const byId = new Map<string, EconomyItemRow>();
  for (const row of allRows) {
    byKey.set(`${row.id}::${row.category}`, row);
    if (!byId.has(row.id)) byId.set(row.id, row);
  }

  const favorites: EconomyItemRow[] = [];
  for (const fav of favs) {
    const hit = byKey.get(`${fav.itemId}::${fav.category}`) ?? byId.get(fav.itemId);
    if (hit) favorites.push(hit);
  }

  let liquid = allRows.filter(
    (r) =>
      r.priceDivine >= 0.01 &&
      r.volumePrimaryHourly >= 12 &&
      Number.isFinite(r.change7dPercent) &&
      Math.abs(r.change7dPercent) >= 0.5,
  );
  if (liquid.length < 6) {
    liquid = allRows.filter(
      (r) =>
        r.priceDivine > 0 &&
        r.volumePrimaryHourly >= 1 &&
        Number.isFinite(r.change7dPercent) &&
        Math.abs(r.change7dPercent) >= 0.1,
    );
  }

  const uniqueMap = new Map<string, EconomyItemRow>();
  for (const r of liquid) {
    if (!uniqueMap.has(r.id)) uniqueMap.set(r.id, r);
  }
  const unique = Array.from(uniqueMap.values());

  const topMovers = unique
    .filter((r) => r.change7dPercent > 0)
    .sort(
      (a, b) =>
        Math.max(0, b.deltaDivine7d) * 10 +
        b.change7dPercent -
        (Math.max(0, a.deltaDivine7d) * 10 + a.change7dPercent),
    )
    .slice(0, 3);

  const bottomMovers = unique
    .filter((r) => r.change7dPercent < 0)
    .sort(
      (a, b) =>
        Math.min(0, a.deltaDivine7d) * 10 +
        a.change7dPercent -
        (Math.min(0, b.deltaDivine7d) * 10 + b.change7dPercent),
    )
    .slice(0, 3);

  return {
    league,
    fetchedAt: curr.fetchedAt,
    rates: curr.rates,
    favorites,
    topMovers,
    bottomMovers,
    warning: curr.warning,
  };
}
