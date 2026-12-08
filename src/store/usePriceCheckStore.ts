import { create } from "zustand";
import { relaxFilterMax, relaxFilterMin } from "@/lib/clipboardParser";
import { applyCouldValueToFiltersTs } from "@/lib/modScorer";
import {
  clearPriceCheckHistory,
  deletePriceCheckHistoryEntry,
  executePriceCheckSearch,
  listPriceCheckHistory,
  parsePriceCheckItem,
} from "@/lib/priceCheck";
import type {
  CombinedModFilter,
  CouldValueSignal,
  ParsedPoe2Item,
  PriceCheckFilterState,
  PriceCheckHistoryRecord,
  PriceCheckModFilter,
  PriceCheckSearchResponse,
  QuickValuation,
  WaystoneDangerReport,
} from "@/types/app";

export type PriceCheckPresetId =
  | "smart_value"
  | "high_tier_strict"
  | "broad_15"
  | "crafting_base";

interface PriceCheckStoreState {
  rawText: string;
  parsedItem: ParsedPoe2Item | null;
  couldValue: CouldValueSignal | null;
  waystoneDanger: WaystoneDangerReport | null;
  quickValuation: QuickValuation | null;
  iconUrl: string;
  initialSuggestedFilters: PriceCheckFilterState | null;
  filters: PriceCheckFilterState | null;
  activePreset: PriceCheckPresetId | null;
  dirtyFilters: boolean;
  parsing: boolean;
  searching: boolean;
  result: PriceCheckSearchResponse | null;
  error: string | null;

  history: PriceCheckHistoryRecord[];
  historyLoading: boolean;
  historyError: string | null;

  resetSession: () => void;
  parseAndCheck: (
    league: string,
    rawText?: string | null,
    allowAutoSearch?: boolean,
  ) => Promise<void>;
  updateFilters: (patch: Partial<PriceCheckFilterState>) => void;
  updateFiltersAndSearch: (
    league: string,
    patch: Partial<PriceCheckFilterState>,
  ) => Promise<void>;
  updateModFilter: (index: number, patch: Partial<PriceCheckModFilter>) => void;
  toggleCombinedMod: (combinedId: string) => void;
  updateCombinedMod: (combinedId: string, patch: Partial<CombinedModFilter>) => void;
  setAllModsEnabled: (enabled: boolean) => void;
  relaxSingleMod: (index: number, pct?: number) => void;
  relaxAllFilters: (pct?: number) => void;
  applyPreset: (league: string, preset: PriceCheckPresetId) => Promise<void>;
  runSearch: (league: string) => Promise<void>;

  loadHistory: (league?: string, search?: string) => Promise<void>;
  prependHistoryDirect: (record: PriceCheckHistoryRecord) => void;
  deleteHistory: (id: number) => Promise<void>;
  clearHistory: (league?: string) => Promise<void>;
}

function cloneCombined(list?: CombinedModFilter[]): CombinedModFilter[] {
  return (list ?? []).map((c) => ({
    ...c,
    memberModIndices: [...c.memberModIndices],
    statEntries: c.statEntries.map((e) => ({ ...e })),
  }));
}

function cloneFilters(f: PriceCheckFilterState): PriceCheckFilterState {
  return {
    ...f,
    mods: f.mods.map((m) => ({ ...m })),
    combinedMods: cloneCombined(f.combinedMods),
  };
}

function buildModIndexMaps(item: ParsedPoe2Item | null): {
  modIdxToFilterIdx: Map<number, number>;
  filterIdxToModIdx: Map<number, number>;
} {
  const modIdxToFilterIdx = new Map<number, number>();
  const filterIdxToModIdx = new Map<number, number>();
  if (!item) return { modIdxToFilterIdx, filterIdxToModIdx };
  let fCursor = 0;
  item.mods.forEach((m, modIdx) => {
    if (m.statId) {
      modIdxToFilterIdx.set(modIdx, fCursor);
      filterIdxToModIdx.set(fCursor, modIdx);
      fCursor += 1;
    }
  });
  return { modIdxToFilterIdx, filterIdxToModIdx };
}

function clearNumericProperties(f: PriceCheckFilterState): PriceCheckFilterState {
  return {
    ...f,
    minItemLevel: null,
    maxItemLevel: null,
    minDps: null,
    maxDps: null,
    minPdps: null,
    maxPdps: null,
    minEdps: null,
    minArmour: null,
    maxArmour: null,
    minEvasion: null,
    maxEvasion: null,
    minEnergyShield: null,
    maxEnergyShield: null,
    minRunicWard: null,
    maxRunicWard: null,
    minSpirit: null,
    maxSpirit: null,
    minSockets: null,
    maxSockets: null,
    minWaystoneIir: null,
    maxWaystoneIir: null,
    minWaystonePackSize: null,
    maxWaystonePackSize: null,
    mods: f.mods.map((m) => ({ ...m, enabled: false })),
    combinedMods: cloneCombined(f.combinedMods).map((c) => ({ ...c, enabled: false })),
  };
}

function applyCombinedToFilters(
  item: ParsedPoe2Item,
  signal: CouldValueSignal,
  filters: PriceCheckFilterState,
  relaxPct: number,
): PriceCheckFilterState {
  const { modIdxToFilterIdx } = buildModIndexMaps(item);
  const coveredFilterIndices = new Set<number>();
  const combinedMods = cloneCombined(signal.combinedMods ?? filters.combinedMods).map((c) => {
    const nextMin = relaxFilterMin(c.totalValue, relaxPct);
    if (c.enabled) {
      for (const mIdx of c.memberModIndices) {
        const fIdx = modIdxToFilterIdx.get(mIdx);
        if (fIdx !== undefined) coveredFilterIndices.add(fIdx);
      }
    }
    return { ...c, min: nextMin };
  });

  const nextMods = filters.mods.map((m, idx) =>
    coveredFilterIndices.has(idx) ? { ...m, enabled: false } : m,
  );
  return { ...filters, mods: nextMods, combinedMods };
}

export const usePriceCheckStore = create<PriceCheckStoreState>((set, get) => ({
  rawText: "",
  parsedItem: null,
  couldValue: null,
  waystoneDanger: null,
  quickValuation: null,
  iconUrl: "",
  initialSuggestedFilters: null,
  filters: null,
  activePreset: "smart_value",
  dirtyFilters: false,
  parsing: false,
  searching: false,
  result: null,
  error: null,

  history: [],
  historyLoading: false,
  historyError: null,

  resetSession: () =>
    set({
      rawText: "",
      parsedItem: null,
      couldValue: null,
      waystoneDanger: null,
      quickValuation: null,
      iconUrl: "",
      initialSuggestedFilters: null,
      filters: null,
      activePreset: "smart_value",
      dirtyFilters: false,
      parsing: false,
      searching: false,
      result: null,
      error: null,
    }),

  parseAndCheck: async (league, rawText, allowAutoSearch = true) => {
    set({
      parsing: true,
      searching: false,
      error: null,
      result: null,
      dirtyFilters: false,
      activePreset: "smart_value",
    });
    try {
      const quick = await parsePriceCheckItem(league, rawText);
      const suggested = cloneFilters(quick.suggestedFilters);
      if (
        (!suggested.combinedMods || suggested.combinedMods.length === 0) &&
        quick.couldValue.combinedMods?.length
      ) {
        suggested.combinedMods = cloneCombined(quick.couldValue.combinedMods).map((c) => ({
          ...c,
          enabled: quick.autoSelectEnabled ? c.enabled : false,
        }));
      }
      set({
        rawText: quick.parsedItem.rawText,
        parsedItem: quick.parsedItem,
        couldValue: quick.couldValue,
        waystoneDanger: quick.waystoneDanger,
        quickValuation: quick.quickValuation,
        iconUrl: quick.iconUrl,
        initialSuggestedFilters: cloneFilters(suggested),
        filters: suggested,
        activePreset: quick.autoSelectEnabled ? "smart_value" : null,
        dirtyFilters: false,
        parsing: false,
        error: null,
      });

      if (allowAutoSearch && quick.shouldAutoSearch) {
        await get().runSearch(league);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({
        parsing: false,
        searching: false,
        error: msg,
      });
    }
  },

  updateFilters: (patch) =>
    set((s) => {
      if (!s.filters) return s;
      return {
        filters: { ...s.filters, ...patch },
        activePreset: null,
        dirtyFilters: true,
      };
    }),

  updateFiltersAndSearch: async (league, patch) => {
    const cur = get().filters;
    if (!cur) return;
    set({
      filters: { ...cur, ...patch },
      dirtyFilters: true,
    });
    await get().runSearch(league);
  },

  updateModFilter: (index, patch) =>
    set((s) => {
      if (!s.filters) return s;
      const nextMods = s.filters.mods.map((m, idx) =>
        idx === index ? { ...m, ...patch } : m,
      );
      let nextCombined = s.filters.combinedMods;
      if (patch.enabled === true && nextCombined && nextCombined.length > 0) {
        const { filterIdxToModIdx } = buildModIndexMaps(s.parsedItem);
        const modIdx = filterIdxToModIdx.get(index);
        if (modIdx !== undefined) {
          nextCombined = nextCombined.map((c) =>
            c.enabled && c.memberModIndices.includes(modIdx)
              ? { ...c, enabled: false }
              : c,
          );
        }
      }
      return {
        filters: { ...s.filters, mods: nextMods, combinedMods: nextCombined },
        activePreset: null,
        dirtyFilters: true,
      };
    }),

  toggleCombinedMod: (combinedId) => {
    const cur = get().filters?.combinedMods?.find((c) => c.id === combinedId);
    if (!cur) return;
    get().updateCombinedMod(combinedId, { enabled: !cur.enabled });
  },

  updateCombinedMod: (combinedId, patch) =>
    set((s) => {
      if (!s.filters) return s;
      const curList = cloneCombined(s.filters.combinedMods);
      const target = curList.find((c) => c.id === combinedId);
      if (!target) return s;

      const updatedTarget: CombinedModFilter = { ...target, ...patch };
      const turningOn = updatedTarget.enabled;
      const targetMembers = new Set(updatedTarget.memberModIndices);

      const nextCombined = curList.map((c) => {
        if (c.id === combinedId) return updatedTarget;
        if (turningOn && c.enabled && c.memberModIndices.some((m) => targetMembers.has(m))) {
          return { ...c, enabled: false };
        }
        return c;
      });

      let nextMods = s.filters.mods;
      if (turningOn) {
        const { modIdxToFilterIdx } = buildModIndexMaps(s.parsedItem);
        const memberFilterIndices = new Set<number>();
        for (const mIdx of targetMembers) {
          const fIdx = modIdxToFilterIdx.get(mIdx);
          if (fIdx !== undefined) memberFilterIndices.add(fIdx);
        }
        nextMods = s.filters.mods.map((m, idx) =>
          memberFilterIndices.has(idx) ? { ...m, enabled: false } : m,
        );
      }

      return {
        filters: { ...s.filters, mods: nextMods, combinedMods: nextCombined },
        activePreset: null,
        dirtyFilters: true,
      };
    }),

  setAllModsEnabled: (enabled) =>
    set((s) => {
      if (!s.filters) return s;
      return {
        filters: {
          ...s.filters,
          mods: s.filters.mods.map((m) => ({ ...m, enabled })),
          combinedMods: cloneCombined(s.filters.combinedMods).map((c) => ({
            ...c,
            enabled: false,
          })),
        },
        activePreset: null,
        dirtyFilters: true,
      };
    }),

  relaxSingleMod: (index, pct = 0.1) =>
    set((s) => {
      if (!s.filters) return s;
      const nextMods = s.filters.mods.map((m, idx) => {
        if (idx !== index) return m;
        return {
          ...m,
          min: m.min !== null ? relaxFilterMin(m.min, pct) : null,
          max: m.max !== null ? relaxFilterMax(m.max, pct) : null,
        };
      });
      return {
        filters: { ...s.filters, mods: nextMods },
        activePreset: null,
        dirtyFilters: true,
      };
    }),

  relaxAllFilters: (pct = 0.15) =>
    set((s) => {
      if (!s.filters) return s;
      const f = s.filters;
      const relaxOpt = (v: number | null) => (v !== null ? relaxFilterMin(v, pct) : null);
      return {
        filters: {
          ...f,
          minDps: relaxOpt(f.minDps),
          minPdps: relaxOpt(f.minPdps),
          minEdps: relaxOpt(f.minEdps),
          minArmour: relaxOpt(f.minArmour),
          minEvasion: relaxOpt(f.minEvasion),
          minEnergyShield: relaxOpt(f.minEnergyShield),
          minRunicWard: relaxOpt(f.minRunicWard),
          minSpirit: relaxOpt(f.minSpirit),
          minWaystoneIir: relaxOpt(f.minWaystoneIir),
          minWaystonePackSize: relaxOpt(f.minWaystonePackSize),
          mods: f.mods.map((m) =>
            m.enabled
              ? {
                  ...m,
                  min: m.min !== null ? relaxFilterMin(m.min, pct) : null,
                  max: m.max !== null ? relaxFilterMax(m.max, pct) : null,
                }
              : m,
          ),
          combinedMods: cloneCombined(f.combinedMods).map((c) =>
            c.enabled
              ? {
                  ...c,
                  min: c.min !== null ? relaxFilterMin(c.min, pct) : null,
                  max: c.max !== null ? relaxFilterMax(c.max, pct) : null,
                }
              : c,
          ),
        },
        dirtyFilters: true,
      };
    }),

  applyPreset: async (league, preset) => {
    const { parsedItem, filters, initialSuggestedFilters, couldValue } = get();
    if (!parsedItem || !filters) return;

    const baseTemplate = initialSuggestedFilters
      ? cloneFilters(initialSuggestedFilters)
      : cloneFilters(filters);
    baseTemplate.saleMode = filters.saleMode;
    baseTemplate.listedAge = filters.listedAge;

    if (preset === "smart_value") {
      const clean = clearNumericProperties(baseTemplate);
      if (parsedItem.tradeCategory === "map.waystone" && parsedItem.waystoneStats?.tier) {
        clean.minWaystoneTier = parsedItem.waystoneStats.tier;
      }
      const next = couldValue
        ? applyCombinedToFilters(
            parsedItem,
            couldValue,
            applyCouldValueToFiltersTs(parsedItem, couldValue, clean, 0.1),
            0.1,
          )
        : baseTemplate;
      set({
        activePreset: "smart_value",
        dirtyFilters: true,
        filters: next,
      });
      await get().runSearch(league);
      return;
    }

    if (preset === "high_tier_strict") {
      const clean = clearNumericProperties(baseTemplate);
      clean.matchBaseType = parsedItem.tradeCategory !== "map.waystone";
      if (parsedItem.itemLevel && parsedItem.itemLevel >= 80 && parsedItem.rarity !== "Unique") {
        clean.minItemLevel = parsedItem.itemLevel;
      }
      const next = couldValue
        ? applyCombinedToFilters(
            parsedItem,
            couldValue,
            applyCouldValueToFiltersTs(parsedItem, couldValue, clean, 0.03),
            0.03,
          )
        : baseTemplate;
      set({
        activePreset: "high_tier_strict",
        dirtyFilters: true,
        filters: next,
      });
      await get().runSearch(league);
      return;
    }

    if (preset === "broad_15") {
      const clean = clearNumericProperties(baseTemplate);
      if (
        parsedItem.rarity !== "Unique" &&
        parsedItem.rarity !== "Currency" &&
        parsedItem.rarity !== "Gem" &&
        parsedItem.tradeCategory
      ) {
        clean.matchBaseType = false;
      }
      const next = couldValue
        ? applyCombinedToFilters(
            parsedItem,
            couldValue,
            applyCouldValueToFiltersTs(parsedItem, couldValue, clean, 0.15),
            0.15,
          )
        : cloneFilters(filters);
      const hasAnySelected =
        couldValue &&
        (couldValue.selectedModIndices.length > 0 ||
          couldValue.selectedProperties.length > 0 ||
          (couldValue.combinedMods ?? []).some((c) => c.enabled));
      if (!hasAnySelected) {
        set({ filters: next, activePreset: "broad_15", dirtyFilters: true });
        get().relaxAllFilters(0.15);
      } else {
        set({ filters: next, activePreset: "broad_15", dirtyFilters: true });
      }
      await get().runSearch(league);
      return;
    }

    if (preset === "crafting_base") {
      const clean = clearNumericProperties(baseTemplate);
      set({
        activePreset: "crafting_base",
        dirtyFilters: true,
        filters: {
          ...clean,
          matchBaseType: true,
          rarityFilter: "nonunique",
          minItemLevel: parsedItem.itemLevel,
          minSockets: parsedItem.sockets && parsedItem.sockets > 0 ? parsedItem.sockets : null,
          corrupted: "no",
          twiceCorrupted: "any",
        },
      });
      await get().runSearch(league);
    }
  },

  runSearch: async (league) => {
    const { parsedItem, filters } = get();
    if (!parsedItem || !filters) return;
    set({ searching: true, error: null });
    try {
      const resp = await executePriceCheckSearch({
        league,
        parsedItem,
        filters,
        saveHistory: true,
      });
      set((s) => ({
        searching: false,
        result: resp,
        dirtyFilters: false,
        iconUrl: resp.resolvedIconUrl || s.iconUrl,
        error: null,
      }));
      void get().loadHistory(league);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({
        searching: false,
        error: msg,
      });
    }
  },

  loadHistory: async (league, search) => {
    set({ historyLoading: true, historyError: null });
    try {
      const list = await listPriceCheckHistory(league, search, 200);
      set({ history: list, historyLoading: false, historyError: null });
    } catch (err) {
      set({
        historyLoading: false,
        historyError: err instanceof Error ? err.message : String(err),
      });
    }
  },

  prependHistoryDirect: (record) =>
    set((s) => ({
      history: [record, ...s.history.filter((r) => r.id !== record.id)].slice(0, 200),
    })),

  deleteHistory: async (id) => {
    await deletePriceCheckHistoryEntry(id);
    set((s) => ({ history: s.history.filter((r) => r.id !== id) }));
  },

  clearHistory: async (league) => {
    await clearPriceCheckHistory(league);
    set((s) => ({
      history: league ? s.history.filter((r) => r.league !== league) : [],
    }));
  },
}));