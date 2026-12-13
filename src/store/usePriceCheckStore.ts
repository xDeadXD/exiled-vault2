import { create } from "zustand";
import { relaxFilterMax, relaxFilterMin } from "@/lib/clipboardParser";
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

export type PriceCheckPresetId = "exact_match" | "broad_10" | "crafting_base";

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

function formatTauriError(err: unknown): string {
  const clean = (s: string) => s.replace(/^(?:Network|Api|Trade|Auth)\s+error:\s*/i, "").trim();
  if (typeof err === "string") return clean(err);
  if (err instanceof Error) return clean(err.message);
  if (err && typeof err === "object") {
    const rec = err as Record<string, unknown>;
    if (typeof rec.message === "string" && rec.message.trim()) return clean(rec.message);
    if (typeof rec.error === "string" && rec.error.trim()) return clean(rec.error);
    for (const val of Object.values(rec)) {
      if (typeof val === "string" && val.trim()) return clean(val);
      if (val && typeof val === "object") {
        const innerMsg = (val as Record<string, unknown>).message;
        if (typeof innerMsg === "string" && innerMsg.trim()) return clean(innerMsg);
      }
    }
    try {
      return clean(JSON.stringify(err));
    } catch {
      return clean(String(err));
    }
  }
  return clean(String(err));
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

function buildModIndexMaps(
  item: ParsedPoe2Item | null,
  modsList?: PriceCheckModFilter[],
): {
  modIdxToFilterIdx: Map<number, number>;
  modIdxToFracturedTwinIdx: Map<number, number>;
  filterIdxToModIdx: Map<number, number>;
} {
  const modIdxToFilterIdx = new Map<number, number>();
  const modIdxToFracturedTwinIdx = new Map<number, number>();
  const filterIdxToModIdx = new Map<number, number>();
  if (!item) return { modIdxToFilterIdx, modIdxToFracturedTwinIdx, filterIdxToModIdx };

  if (modsList && modsList.some((m) => m.sourceModIndex !== undefined && m.sourceModIndex !== null)) {
    modsList.forEach((mf, fIdx) => {
      if (mf.sourceModIndex === undefined || mf.sourceModIndex === null) return;
      filterIdxToModIdx.set(fIdx, mf.sourceModIndex);
      if (mf.isFracturedTwin) {
        modIdxToFracturedTwinIdx.set(mf.sourceModIndex, fIdx);
      } else {
        modIdxToFilterIdx.set(mf.sourceModIndex, fIdx);
      }
    });
    return { modIdxToFilterIdx, modIdxToFracturedTwinIdx, filterIdxToModIdx };
  }

  let fCursor = 0;
  item.mods.forEach((m, modIdx) => {
    if (m.statId) {
      modIdxToFilterIdx.set(modIdx, fCursor);
      filterIdxToModIdx.set(fCursor, modIdx);
      fCursor += 1;
    }
  });
  return { modIdxToFilterIdx, modIdxToFracturedTwinIdx, filterIdxToModIdx };
}

function hasExtraAugmentSockets(item: ParsedPoe2Item): boolean {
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

function clearNumericProperties(f: PriceCheckFilterState): PriceCheckFilterState {
  return {
    ...f,
    minItemLevel: null,
    maxItemLevel: null,
    minRequiresLevel: null,
    maxRequiresLevel: null,
    minQuality: null,
    maxQuality: null,
    minDps: null,
    maxDps: null,
    minPdps: null,
    maxPdps: null,
    minEdps: null,
    maxEdps: null,
    minAps: null,
    maxAps: null,
    minCrit: null,
    maxCrit: null,
    minArmour: null,
    maxArmour: null,
    minEvasion: null,
    maxEvasion: null,
    minEnergyShield: null,
    maxEnergyShield: null,
    minRunicWard: null,
    maxRunicWard: null,
    minBlock: null,
    maxBlock: null,
    minSpirit: null,
    maxSpirit: null,
    minSockets: null,
    maxSockets: null,
    minWaystoneIir: null,
    maxWaystoneIir: null,
    minWaystonePackSize: null,
    maxWaystonePackSize: null,
    fractured: "any",
    mods: f.mods.map((m) => ({ ...m, enabled: false })),
    combinedMods: cloneCombined(f.combinedMods).map((c) => ({ ...c, enabled: false })),
  };
}

function applyScoredSelections(
  item: ParsedPoe2Item,
  signal: CouldValueSignal,
  base: PriceCheckFilterState,
  relaxPct: number,
  exactSockets: boolean,
): PriceCheckFilterState {
  const next = cloneFilters(base);
  const { modIdxToFilterIdx } = buildModIndexMaps(item, base.mods);

  for (const prop of signal.selectedProperties) {
    const val =
      relaxPct <= 0 || prop.key === "waystone_tier" || prop.key === "sockets"
        ? prop.minValue
        : relaxFilterMin(prop.minValue, relaxPct);
    switch (prop.key) {
      case "pdps":
        next.minPdps = val;
        break;
      case "edps":
        next.minEdps = val;
        break;
      case "dps":
        next.minDps = val;
        break;
      case "aps":
        next.minAps = val;
        break;
      case "crit":
        next.minCrit = val;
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
        next.minSockets = Math.max(1, Math.round(val));
        if (exactSockets) next.maxSockets = Math.max(1, Math.round(val));
        break;
      case "waystone_tier":
        next.minWaystoneTier = Math.max(1, Math.round(val));
        break;
      case "waystone_iir":
        next.minWaystoneIir = val;
        break;
      case "waystone_pack":
        next.minWaystonePackSize = val;
        break;
    }
  }

  const coveredFilterIndices = new Set<number>();
  const combinedSource =
    signal.combinedMods && signal.combinedMods.length > 0
      ? signal.combinedMods
      : (next.combinedMods ?? []);

  next.combinedMods = cloneCombined(combinedSource).map((c) => {
    const minVal = relaxPct <= 0 ? c.totalValue : relaxFilterMin(c.totalValue, relaxPct);
    if (c.enabled) {
      for (const mIdx of c.memberModIndices) {
        const fIdx = modIdxToFilterIdx.get(mIdx);
        if (fIdx !== undefined) coveredFilterIndices.add(fIdx);
      }
    }
    return { ...c, min: minVal, max: null };
  });

  for (const detail of signal.modScores) {
    const fIdx = detail.filterIndex;
    if (fIdx === null || fIdx === undefined || !next.mods[fIdx]) continue;
    if (detail.autoSelected && !coveredFilterIndices.has(fIdx)) {
      const rawVal = item.mods[detail.modIndex]?.primaryValue ?? null;
      next.mods[fIdx] = {
        ...next.mods[fIdx],
        enabled: true,
        min:
          rawVal === null
            ? null
            : relaxPct <= 0 || detail.discreteExactMin
              ? rawVal
              : relaxFilterMin(rawVal, relaxPct),
        max: null,
      };
    } else if (coveredFilterIndices.has(fIdx)) {
      next.mods[fIdx] = { ...next.mods[fIdx], enabled: false };
    }
  }

  return next;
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
  activePreset: "broad_10",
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
      activePreset: "broad_10",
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
      activePreset: "broad_10",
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
        activePreset: quick.autoSelectEnabled ? "broad_10" : null,
        dirtyFilters: false,
        parsing: false,
        error: null,
      });

      if (allowAutoSearch && quick.shouldAutoSearch) {
        await get().runSearch(league);
      }
    } catch (err) {
      set({
        parsing: false,
        searching: false,
        error: formatTauriError(err),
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
        const { filterIdxToModIdx } = buildModIndexMaps(s.parsedItem, s.filters.mods);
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
        const { modIdxToFilterIdx } = buildModIndexMaps(s.parsedItem, s.filters.mods);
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

  relaxAllFilters: (pct = 0.1) =>
    set((s) => {
      if (!s.filters) return s;
      const f = s.filters;
      const relaxOpt = (v?: number | null) =>
        v !== null && v !== undefined ? relaxFilterMin(v, pct) : null;
      return {
        filters: {
          ...f,
          minDps: relaxOpt(f.minDps),
          minPdps: relaxOpt(f.minPdps),
          minEdps: relaxOpt(f.minEdps),
          minAps: relaxOpt(f.minAps),
          minCrit: relaxOpt(f.minCrit),
          minArmour: relaxOpt(f.minArmour),
          minEvasion: relaxOpt(f.minEvasion),
          minEnergyShield: relaxOpt(f.minEnergyShield),
          minRunicWard: relaxOpt(f.minRunicWard),
          minBlock: relaxOpt(f.minBlock),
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

    if (preset === "exact_match") {
      const clean = clearNumericProperties(baseTemplate);
      clean.matchBaseType = parsedItem.tradeCategory !== "map.waystone";
      clean.corrupted = parsedItem.corrupted ? "yes" : "no";
      clean.twiceCorrupted = parsedItem.twiceCorrupted ? "yes" : "any";
      if (parsedItem.itemLevel && parsedItem.rarity !== "Unique") {
        clean.minItemLevel = parsedItem.itemLevel;
      }
      if (parsedItem.sockets && parsedItem.sockets > 0) {
        clean.minSockets = parsedItem.sockets;
        clean.maxSockets = parsedItem.sockets;
      }
      if (parsedItem.rarity === "Unique") {
        // Exact match on Uniques checks variable intrinsic rolls at exact values
        const { modIdxToFilterIdx } = buildModIndexMaps(parsedItem, clean.mods);
        parsedItem.mods.forEach((m, modIdx) => {
          if (m.group === "rune" || m.group === "skill") return;
          const fIdx = modIdxToFilterIdx.get(modIdx);
          if (fIdx === undefined || !clean.mods[fIdx]) return;
          const isVariable =
            m.rollRanges.some((r) => Math.abs(r.max - r.min) > 1e-6) ||
            Boolean(m.statId?.includes("|"));
          if (isVariable) {
            clean.mods[fIdx] = {
              ...clean.mods[fIdx],
              enabled: true,
              min: m.primaryValue,
              max: null,
            };
          }
        });
        set({ activePreset: "exact_match", dirtyFilters: true, filters: clean });
      } else {
        const next = couldValue
          ? applyScoredSelections(parsedItem, couldValue, clean, 0, true)
          : clean;
        set({ activePreset: "exact_match", dirtyFilters: true, filters: next });
      }
      await get().runSearch(league);
      return;
    }

    if (preset === "broad_10") {
      const clean = clearNumericProperties(baseTemplate);
      if (
        parsedItem.rarity !== "Unique" &&
        parsedItem.rarity !== "Currency" &&
        parsedItem.rarity !== "Gem" &&
        parsedItem.tradeCategory
      ) {
        clean.matchBaseType = false;
      }
      clean.corrupted = parsedItem.corrupted ? "any" : "no";
      clean.twiceCorrupted = parsedItem.twiceCorrupted ? "yes" : "any";
      if (parsedItem.tradeCategory === "map.waystone" && parsedItem.waystoneStats?.tier) {
        clean.minWaystoneTier = parsedItem.waystoneStats.tier;
      }
      const next = couldValue
        ? applyScoredSelections(parsedItem, couldValue, clean, 0.1, false)
        : cloneFilters(filters);
      set({ filters: next, activePreset: "broad_10", dirtyFilters: true });
      const hasAnySelected =
        couldValue &&
        (couldValue.selectedModIndices.length > 0 ||
          couldValue.selectedProperties.length > 0 ||
          (couldValue.combinedMods ?? []).some((c) => c.enabled));
      if (!hasAnySelected) {
        get().relaxAllFilters(0.1);
      }
      await get().runSearch(league);
      return;
    }

    if (preset === "crafting_base") {
      const clean = clearNumericProperties(baseTemplate);
      const { modIdxToFilterIdx, modIdxToFracturedTwinIdx } = buildModIndexMaps(
        parsedItem,
        clean.mods,
      );

      // Enable the Fractured filter (`F`, fractured.stat_...) for every fractured mod (even if merged/hidden)
      const fracturedFilterIndices = new Set<number>();
      const beltExtraSlotIndices = new Set<number>();
      parsedItem.mods.forEach((m, modIdx) => {
        if (m.group === "fractured") {
          const twinIdx = modIdxToFracturedTwinIdx.get(modIdx);
          const primaryIdx = modIdxToFilterIdx.get(modIdx);
          const chosen = twinIdx ?? primaryIdx;
          if (chosen !== undefined) fracturedFilterIndices.add(chosen);
        } else if (
          parsedItem.tradeCategory === "accessory.belt" &&
          m.group === "implicit" &&
          m.text.toLowerCase().includes("charm slot") &&
          (m.primaryValue ?? 0) >= 2
        ) {
          const fIdx = modIdxToFilterIdx.get(modIdx);
          if (fIdx !== undefined) beltExtraSlotIndices.add(fIdx);
        }
      });

      const hasFractured =
        fracturedFilterIndices.size > 0 ||
        parsedItem.mods.some((m) => m.group === "fractured");

      const exceptionalQuality =
        parsedItem.quality !== null && parsedItem.quality > 20 ? parsedItem.quality : null;
      const exceptionalSockets = hasExtraAugmentSockets(parsedItem) ? parsedItem.sockets : null;

      const nextMods = clean.mods.map((m, idx) => {
        if (hasFractured && fracturedFilterIndices.has(idx)) {
          return {
            ...m,
            enabled: true,
            useExplicitStat: false,
            max: null,
          };
        }
        if (beltExtraSlotIndices.has(idx)) {
          const modIdx = [...modIdxToFilterIdx.entries()].find(([, f]) => f === idx)?.[0];
          const exactSlots = modIdx !== undefined ? parsedItem.mods[modIdx]?.primaryValue ?? m.min : m.min;
          return {
            ...m,
            enabled: true,
            min: exactSlots,
            max: null,
          };
        }
        return { ...m, enabled: false };
      });

      set({
        activePreset: "crafting_base",
        dirtyFilters: true,
        filters: {
          ...clean,
          matchBaseType: true,
          rarityFilter: "nonunique",
          minItemLevel: parsedItem.itemLevel,
          minQuality: exceptionalQuality,
          maxQuality: null,
          minSockets: exceptionalSockets,
          maxSockets: null,
          corrupted: "no",
          twiceCorrupted: "any",
          fractured: hasFractured ? "yes" : "no",
          mods: nextMods,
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
      set({
        searching: false,
        error: formatTauriError(err),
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
        historyError: formatTauriError(err),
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