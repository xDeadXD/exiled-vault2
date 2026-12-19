import { create } from "zustand";
import { PREFETCH_CORE_ASSET_URLS } from "@/lib/assets";
import { sanitizeUserError } from "@/lib/errors";
import {
  fetchEconomyCategory,
  fetchEconomyLeagues,
  fetchHomeMarketWatch,
  listEconomyFavorites,
  prefetchCoreAssets,
  syncStaticTradeIcons,
  toggleEconomyFavorite,
} from "@/lib/economy";
import type {
  CurrencyRates,
  EconomyCategoryResponse,
  EconomyFavoriteRecord,
  EconomyItemRow,
  HomeMarketWatchResponse,
  LeagueInfo,
} from "@/types/app";

interface EconomyStoreState {
  leagues: LeagueInfo[];
  leaguesLoaded: boolean;
  ratesByLeague: Record<string, CurrencyRates>;
  categories: Record<string, EconomyCategoryResponse>;
  loadingCategories: Record<string, boolean>;
  errorCategories: Record<string, string | null>;
  homeWatchByLeague: Record<string, HomeMarketWatchResponse>;
  loadingHomeWatch: Record<string, boolean>;
  errorHomeWatch: Record<string, string | null>;
  favorites: EconomyFavoriteRecord[];
  selectedCategory: string;
  globalSearchOpen: boolean;
  searchFocusQuery: string;
  searchFocusNonce: number;

  setSelectedCategory: (category: string) => void;
  setGlobalSearchOpen: (open: boolean) => void;
  jumpToItem: (league: string, category: string, itemName: string) => void;
  refreshWarmedLeague: (league: string) => void;
  bootstrap: (activeLeague: string, onDefaultLeagueResolved?: (league: string) => void) => Promise<void>;
  loadCategory: (league: string, category: string, forceRefresh?: boolean) => Promise<void>;
  loadHomeWatch: (league: string, forceRefresh?: boolean) => Promise<void>;
  toggleFavorite: (row: EconomyItemRow, league: string) => Promise<void>;
  isFavorited: (itemId: string, category: string) => boolean;
}

export function categoryCacheKey(league: string, category: string): string {
  return `${league}::${category}`;
}

const pendingCategories = new Map<string, symbol>();

export const useEconomyStore = create<EconomyStoreState>((set, get) => ({
  leagues: [],
  leaguesLoaded: false,
  ratesByLeague: {},
  categories: {},
  loadingCategories: {},
  errorCategories: {},
  homeWatchByLeague: {},
  loadingHomeWatch: {},
  errorHomeWatch: {},
  favorites: [],
  selectedCategory: "currency",
  globalSearchOpen: false,
  searchFocusQuery: "",
  searchFocusNonce: 0,

  setSelectedCategory: (selectedCategory) => set({ selectedCategory }),
  setGlobalSearchOpen: (globalSearchOpen) => set({ globalSearchOpen }),
  jumpToItem: (league, category, itemName) => {
    set((s) => ({
      selectedCategory: category,
      searchFocusQuery: itemName,
      searchFocusNonce: s.searchFocusNonce + 1,
      globalSearchOpen: false,
    }));
    void get().loadCategory(league, category, false);
  },

  refreshWarmedLeague: (league) => {
    const prefix = categoryCacheKey(league, "");
    const { categories, loadingCategories } = get();
    const keys = new Set([...Object.keys(categories), ...Object.keys(loadingCategories)]);
    for (const key of keys) {
      if (key.startsWith(prefix)) void get().loadCategory(league, key.slice(prefix.length), false);
    }
  },

  bootstrap: async (activeLeague, onDefaultLeagueResolved) => {
    const [leagues, favorites] = await Promise.all([
      fetchEconomyLeagues(false).catch(() => []),
      listEconomyFavorites().catch(() => []),
    ]);

    set({
      leagues,
      leaguesLoaded: true,
      favorites,
    });

    // Background prefetch curated PoE 2 artwork & static trade icons (non-blocking)
    void prefetchCoreAssets(PREFETCH_CORE_ASSET_URLS).catch(() => {});
    void syncStaticTradeIcons(false).catch(() => {});

    // Migrate stale Slice 1 default league ("Dawn of the Hunt") to current active challenge league
    let effectiveLeague = activeLeague;
    if (leagues.length > 0) {
      const exists = leagues.some((l) => l.name === activeLeague);
      if (!exists) {
        const defaultLg = leagues.find((l) => l.isDefault)?.name ?? leagues[0].name;
        effectiveLeague = defaultLg;
        onDefaultLeagueResolved?.(defaultLg);
      }
    }

    await get().loadHomeWatch(effectiveLeague, false);
  },

  loadCategory: async (league, category, forceRefresh = false) => {
    const key = categoryCacheKey(league, category);
    const request = Symbol();
    pendingCategories.set(key, request);
    set((s) => ({
      loadingCategories: { ...s.loadingCategories, [key]: true },
      errorCategories: { ...s.errorCategories, [key]: null },
    }));

    try {
      const resp = await fetchEconomyCategory(league, category, forceRefresh);
      if (pendingCategories.get(key) !== request) return;
      set((s) => ({
        categories: { ...s.categories, [key]: resp },
        ratesByLeague:
          resp.rates.divineToExalt || resp.rates.divineToChaos
            ? { ...s.ratesByLeague, [league]: resp.rates }
            : s.ratesByLeague,
        loadingCategories: { ...s.loadingCategories, [key]: false },
        errorCategories: { ...s.errorCategories, [key]: null },
      }));
    } catch (err) {
      if (pendingCategories.get(key) !== request) return;
      const msg = sanitizeUserError(err, "Failed to fetch live economy data.");
      set((s) => ({
        loadingCategories: { ...s.loadingCategories, [key]: false },
        errorCategories: { ...s.errorCategories, [key]: msg },
      }));
    } finally {
      if (pendingCategories.get(key) === request) pendingCategories.delete(key);
    }
  },

  loadHomeWatch: async (league, forceRefresh = false) => {
    set((s) => ({
      loadingHomeWatch: { ...s.loadingHomeWatch, [league]: true },
      errorHomeWatch: { ...s.errorHomeWatch, [league]: null },
    }));

    try {
      const resp = await fetchHomeMarketWatch(league, forceRefresh);
      set((s) => ({
        homeWatchByLeague: { ...s.homeWatchByLeague, [league]: resp },
        ratesByLeague:
          resp.rates.divineToExalt || resp.rates.divineToChaos
            ? { ...s.ratesByLeague, [league]: resp.rates }
            : s.ratesByLeague,
        loadingHomeWatch: { ...s.loadingHomeWatch, [league]: false },
        errorHomeWatch: { ...s.errorHomeWatch, [league]: null },
      }));
    } catch (err) {
      const msg = sanitizeUserError(err, "Failed to sync market watch.");
      set((s) => ({
        loadingHomeWatch: { ...s.loadingHomeWatch, [league]: false },
        errorHomeWatch: { ...s.errorHomeWatch, [league]: msg },
      }));
    }
  },

  toggleFavorite: async (row, league) => {
    try {
      await toggleEconomyFavorite({
        itemId: row.id,
        category: row.category,
        itemName: row.name,
        iconUrl: row.iconUrl,
      });
      const favorites = await listEconomyFavorites();
      set({ favorites });

      // Refresh Favorites category cache and Home Watch cleanly from cached SQLite/memory data
      void get().loadCategory(league, "favorites", false);
      void get().loadHomeWatch(league, false);
    } catch {
      // Avoid unhandled rejection on transient persistence failure
    }
  },

  isFavorited: (itemId, category) => {
    return get().favorites.some(
      (f) => f.itemId === itemId && (f.category === category || category === "favorites"),
    );
  },
}));
