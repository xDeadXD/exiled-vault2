import { create } from "zustand";
import {
  hasExtraAugmentSockets,
  isNormalBase,
  isTabletUsageMod,
  isVaalOverroll,
  priceCheckRarity,
  rebuildRichMeta,
  isValueBearingBaseType,
  relaxFilterMax,
  relaxFilterMin,
  relaxedBoundsForMod,
} from "@/lib/clipboardParser";
import { unsupportedSearchMessage } from "@/lib/clipboardLocales";
import { sanitizeUserError } from "@/lib/errors";
import type { PricedSearch } from "@/lib/priceEstimate";
import {
  cancelPriceCheckSearch,
  clearPriceCheckHistory,
  deletePriceCheckHistoryEntry,
  executePriceCheckSearch,
  listPriceCheckHistory,
  parsePriceCheckItem,
} from "@/lib/priceCheck";
import {
  loadSavedBroadPercent,
  loadSavedSaleMode,
  normalizeBroadPercent,
  normalizeSaleMode,
  saveBroadPercent,
  saveSaleMode,
} from "@/lib/tradePrefs";
import type {
  AppraisalSale,
  ClientLocale,
  CombinedModFilter,
  CouldValueSignal,
  ParsedPoe2Item,
  PriceCheckCandidatesUpdatedPayload,
  PriceCheckFilterState,
  PriceCheckHistoryRecord,
  PriceCheckModFilter,
  PriceCheckSaleMode,
  QuickValuation,
  StatAlternativeMatch,
  UnidentifiedUniqueCandidate,
  WaystoneDangerReport,
} from "@/types/app";

export type PriceCheckPresetId = "exact_match" | "broad_10" | "crafting_base";

let activeParseSeq = 0;
let activeSearchSeq = 0;
let debouncedSearchTimer: ReturnType<typeof setTimeout> | null = null;

function clearDebouncedSearchTimer(): void {
  if (debouncedSearchTimer !== null) {
    clearTimeout(debouncedSearchTimer);
    debouncedSearchTimer = null;
  }
}

export const TOGGLE_AUTO_SEARCH_DEBOUNCE_MS = 550;
export const RANGE_AUTO_SEARCH_DEBOUNCE_MS = 750;

interface PriceCheckStoreState {
  capabilities: { supportedMiscFilters?: string[]; supportedMapFilters?: string[] };
  draftEpoch: number;
  pendingDrafts: ReadonlySet<string>;
  setDraftPending: (id: string, pending: boolean, epoch: number) => void;
  activeLeague: string;
  requestId: string | null;
  candidatesRevision: number;
  rawText: string;
  sourceLocale: ClientLocale;
  market: string;
  localeWarning: string | null;
  parsedItem: ParsedPoe2Item | null;
  couldValue: CouldValueSignal | null;
  waystoneDanger: WaystoneDangerReport | null;
  quickValuation: QuickValuation | null;
  appraisal: { league: string; sales: AppraisalSale[]; rate: number | null; atMs: number } | null;
  exchangeUnavailable: boolean;
  canUseWeightedSum: boolean;
  iconUrl: string;
  unidentifiedCandidates: UnidentifiedUniqueCandidate[];
  selectedUnidentifiedUnique: string | null;
  unidentifiedSearchAny: boolean;
  initialSuggestedFilters: PriceCheckFilterState | null;
  filters: PriceCheckFilterState | null;
  preferredSaleMode: PriceCheckSaleMode;
  broadPercent: number;
  activePreset: PriceCheckPresetId | null;
  dirtyFilters: boolean;
  parsing: boolean;
  searching: boolean;
  searchStartedAtMs: number | null;
  rateLimitUntilMs: number | null;
  result: PricedSearch | null;
  resultLocale: ClientLocale | null;
  lastAttemptedQueryJson: string | null;
  lastAttemptedTradeUrl: string | null;
  lastAttemptedLeague: string | null;
  lastAttemptedLocale: ClientLocale | null;
  error: string | null;

  history: PriceCheckHistoryRecord[];
  historyLoading: boolean;
  historyError: string | null;

  resetSession: () => void;
  onGameLanguageChanged: (league: string) => void;
  cancelSearch: () => void;
  clearRateLimit: () => void;
  syncPreferredSaleMode: (mode: PriceCheckSaleMode) => void;
  syncBroadPercent: (percent: number) => void;
  setBroadPercent: (league: string, percent: number) => Promise<void>;
  parseAndCheck: (
    league: string,
    rawText: string,
    allowAutoSearch?: boolean,
  ) => Promise<void>;
  updateFilters: (
    patch: Partial<PriceCheckFilterState>,
    autoSearchDelayMs?: number | null,
  ) => void;
  updateFiltersAndSearch: (
    league: string,
    patch: Partial<PriceCheckFilterState>,
  ) => Promise<void>;
  updateModFilter: (
    index: number,
    patch: Partial<PriceCheckModFilter>,
    autoSearchDelayMs?: number | null,
  ) => void;
  toggleCombinedMod: (combinedId: string) => void;
  toggleAmbiguousMatchEither: (
    modIndex: number,
    alternatives: StatAlternativeMatch[],
  ) => void;
  updateCombinedMod: (
    combinedId: string,
    patch: Partial<CombinedModFilter>,
    autoSearchDelayMs?: number | null,
  ) => void;
  setAllModsEnabled: (enabled: boolean) => void;
  relaxSingleMod: (index: number, pct?: number) => void;
  relaxAllFilters: (pct?: number, autoSearchDelayMs?: number | null) => void;
  scheduleDebouncedSearch: (league?: string, delayMs?: number) => void;
  applyPreset: (league: string, preset: PriceCheckPresetId, source?: "tab" | "tolerance") => Promise<void>;
  selectUnidentifiedUnique: (
    league: string,
    candidate: UnidentifiedUniqueCandidate,
  ) => Promise<void>;
  searchAnyUnidentifiedUnique: (league: string) => Promise<void>;
  reopenUnidentifiedPicker: () => void;
  applyCandidatesUpdate: (payload: PriceCheckCandidatesUpdatedPayload) => void;
  runSearch: (league: string) => Promise<void>;

  loadHistory: (league?: string, search?: string) => Promise<void>;
  prependHistoryDirect: (record: PriceCheckHistoryRecord) => void;
  deleteHistory: (id: number) => Promise<void>;
  clearHistory: (league?: string) => Promise<void>;
}

function isCancelledError(err: unknown): boolean {
  if (!err) return false;
  if (err instanceof DOMException && err.name === "AbortError") return true;
  if (err instanceof Error && err.name === "AbortError") return true;
  if (typeof err === "object") {
    const rec = err as Record<string, unknown>;
    if (rec.code === "CANCELLED") return true;
    if (typeof rec.message === "string" && rec.message.toLowerCase().includes("search cancelled")) {
      return true;
    }
  }
  if (typeof err === "string" && err.toLowerCase().includes("search cancelled")) return true;
  return false;
}

function extractRateLimitRetrySecs(err: unknown): number | null {
  if (!err || typeof err !== "object") return null;
  const rec = err as Record<string, unknown>;
  if (typeof rec.retryAfterSecs === "number" && Number.isFinite(rec.retryAfterSecs) && rec.retryAfterSecs > 0) {
    return Math.ceil(rec.retryAfterSecs);
  }
  if (rec.code === "RATE_LIMITED") {
    const msg = typeof rec.message === "string" ? rec.message : "";
    const m = msg.match(/(\d+)\s*s/i);
    return m ? Math.max(1, Number.parseInt(m[1], 10)) : 12;
  }
  return null;
}

function formatTauriError(err: unknown): string {
  return sanitizeUserError(err, "Price check request failed.");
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

function effectiveCombined(row: CombinedModFilter): CombinedModFilter {
  const available = Math.max(
    1,
    new Set(row.statEntries.map((entry) => entry.id.trim()).filter(Boolean)).size,
  );
  if (row.pseudoStatId?.trim() || (row.isSameStatMerge && row.singleStatId?.trim())) {
    return {
      ...row,
      mode: "weight",
      countMin: Math.max(1, Math.min(available, Math.round(row.countMin || 1))),
    };
  }
  // Keep authored intent (mode, min, max) independent of sign-in state; only clamp countMin
  // to distinct active disjoint predicates.
  return {
    ...row,
    mode: row.mode === "count" ? "count" : "weight",
    countMin: Math.max(1, Math.min(available, Math.round(row.countMin || 1))),
  };
}

function requiresSignedInWeight(row: CombinedModFilter): boolean {
  if (row.mode === "count") return false;
  if (row.pseudoStatId?.trim()) return false;
  if (row.isSameStatMerge && row.singleStatId?.trim()) return false;
  return row.statEntries.length > 0;
}

function clearNumericProperties(f: PriceCheckFilterState): PriceCheckFilterState {
  return {
    ...f,
    minGemLevel: null,
    maxGemLevel: null,
    minGemSockets: null,
    maxGemSockets: null,
    sanctified: "any",
    mirrored: "any",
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
    minWaystoneTier: null,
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
    minUnidentifiedTier: null,
    maxUnidentifiedTier: null,
    fractured: "any",
    mods: f.mods.map((m) => ({ ...m, enabled: false })),
    combinedMods: cloneCombined(f.combinedMods).map((c) => ({ ...c, enabled: false })),
  };
}

function craftingBaseFilters(
  item: ParsedPoe2Item,
  template: PriceCheckFilterState,
  supportedMisc?: string[],
): PriceCheckFilterState {
  const next = clearNumericProperties(template);
  next.matchBaseType = true;
  next.rarityFilter = priceCheckRarity(item);
  next.minItemLevel = item.itemLevel != null && item.itemLevel > 0 ? item.itemLevel : null;
  next.minQuality = item.quality;
  next.minSockets = item.rarity === "Gem" ? null : item.sockets;
  // Trade represents Modifiable as four exclusions, even for a corrupted source item.
  next.corrupted = "no";
  next.twiceCorrupted = "no";
  if (supportedMisc?.includes("mirrored")) next.mirrored = "no";
  if (supportedMisc?.includes("sanctified")) next.sanctified = "no";
  next.identified = item.unidentified ? "no" : "any";

  const hasFracture = item.fractured || item.mods.some(m => m.group === "fractured");
  if (hasFracture && (!supportedMisc || supportedMisc.includes("fractured_item") || supportedMisc.includes("fractured"))) {
    next.fractured = "yes";
  }

  // Keep the original fractured stat and roll, independent of Broad tolerance or merged totals.
  const { modIdxToFilterIdx } = buildModIndexMaps(item, next.mods);
  item.mods.forEach((mod, index) => {
    if (mod.group !== "fractured") return;
    const rowIndex = modIdxToFilterIdx.get(index);
    if (rowIndex == null) return;
    const row = next.mods[rowIndex];
    if (!row?.statId.startsWith("fractured.")) return;
    const capability = row.valueCapability ?? mod.valueCapability;
    const value = capability === "presenceOnly" || capability === "optionOnly" ? null : mod.primaryValue;
    next.mods[rowIndex] = {
      ...row,
      enabled: true,
      useExplicitStat: false,
      ...relaxedBoundsForMod(value, mod.negated, true, 0),
    };
  });
  return next;
}

function applyScoredSelections(
  item: ParsedPoe2Item,
  signal: CouldValueSignal,
  base: PriceCheckFilterState,
  relaxPct: number,
): PriceCheckFilterState {
  const next = cloneFilters(base);
  const { modIdxToFilterIdx, modIdxToFracturedTwinIdx } = buildModIndexMaps(item, base.mods);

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
        if (item.rarity === "Gem") break;
        next.minSockets = Math.max(1, Math.round(val));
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
        const twinIdx = modIdxToFracturedTwinIdx.get(mIdx);
        if (twinIdx !== undefined) coveredFilterIndices.add(twinIdx);
      }
    }
    const perStatMin =
      c.perStatMin !== null && relaxPct > 0
        ? relaxFilterMin(c.perStatMin, relaxPct)
        : c.perStatMin;
    // Preserve Sum bounds (`min`/`max`) even when currently viewing Count mode so toggling
    // back to Sum never loses the original bounds.
    return { ...c, perStatMin, min: minVal, max: null };
  });

  for (const detail of signal.modScores) {
    const fIdx = detail.filterIndex;
    if (fIdx === null || fIdx === undefined || !next.mods[fIdx]) continue;
    if (detail.autoSelected && !coveredFilterIndices.has(fIdx)) {
      const mod = item.mods[detail.modIndex];
      // Broad has already seeded every bound from the original item, including
      // protected Vaal rolls. Only Exact and discrete stats need an override.
      const cap = mod?.valueCapability ?? next.mods[fIdx].valueCapability;
      const exact = relaxPct === 0 || (detail.discreteExactMin && !isVaalOverroll(item, mod));
      const bounds = exact && cap !== "presenceOnly" && cap !== "optionOnly"
        ? relaxedBoundsForMod(mod?.primaryValue, !!mod?.negated, true, 0)
        : {};
      next.mods[fIdx] = {
        ...next.mods[fIdx],
        enabled: true,
        ...bounds,
      };
    } else if (coveredFilterIndices.has(fIdx)) {
      next.mods[fIdx] = { ...next.mods[fIdx], enabled: false };
    }
  }

  return next;
}

export const usePriceCheckStore = create<PriceCheckStoreState>((set, get) => ({
  activeLeague: "",
  requestId: null,
  candidatesRevision: 0,
  rawText: "",
  sourceLocale: "en",
  market: "global",
  localeWarning: null,
  parsedItem: null,
  couldValue: null,
  waystoneDanger: null,
  quickValuation: null,
  appraisal: null,
  exchangeUnavailable: false,
  canUseWeightedSum: false,
  iconUrl: "",
  unidentifiedCandidates: [],
  selectedUnidentifiedUnique: null,
  unidentifiedSearchAny: false,
  initialSuggestedFilters: null,
  capabilities: {},
  draftEpoch: 0,
  pendingDrafts: new Set(),
  setDraftPending: (id, pending, epoch) => {
    const s = get();
    if (epoch !== s.draftEpoch || s.pendingDrafts.has(id) === pending) return;
    const next = new Set(s.pendingDrafts);
    if (pending) {
      next.add(id);
      clearDebouncedSearchTimer();
      if (s.searching) s.cancelSearch();
    } else {
      next.delete(id);
    }
    set({ pendingDrafts: next });
    if (!next.size && get().dirtyFilters) get().scheduleDebouncedSearch();
  },
  filters: null,
  preferredSaleMode: loadSavedSaleMode(),
  broadPercent: loadSavedBroadPercent(),
  activePreset: "broad_10",
  dirtyFilters: false,
  parsing: false,
  searching: false,
  searchStartedAtMs: null,
  rateLimitUntilMs: null,
  result: null,
  resultLocale: null,
  lastAttemptedQueryJson: null,
  lastAttemptedTradeUrl: null,
  lastAttemptedLeague: null,
  lastAttemptedLocale: null,
  error: null,

  history: [],
  historyLoading: false,
  historyError: null,

  resetSession: () => {
    clearDebouncedSearchTimer();
    activeParseSeq += 1;
    activeSearchSeq += 1;
    void cancelPriceCheckSearch();
    set({
      requestId: null,
      candidatesRevision: 0,
      rawText: "",
      sourceLocale: "en",
      market: "global",
      localeWarning: null,
      parsedItem: null,
      couldValue: null,
      waystoneDanger: null,
      quickValuation: null,
      appraisal: null,
      exchangeUnavailable: false,
      canUseWeightedSum: false,
      iconUrl: "",
      unidentifiedCandidates: [],
      selectedUnidentifiedUnique: null,
      unidentifiedSearchAny: false,
      initialSuggestedFilters: null,
      filters: null,
      capabilities: {},
      draftEpoch: get().draftEpoch + 1,
      pendingDrafts: new Set(),
      activePreset: "broad_10",
      dirtyFilters: false,
      parsing: false,
      searching: false,
      searchStartedAtMs: null,
      rateLimitUntilMs: null,
      result: null,
      resultLocale: null,
      lastAttemptedQueryJson: null,
      lastAttemptedTradeUrl: null,
      lastAttemptedLeague: null,
      lastAttemptedLocale: null,
      error: null,
    });
  },

  onGameLanguageChanged: (league) => {
    const existingRaw = get().rawText.trim();
    const targetLeague = league || get().activeLeague;
    get().resetSession();
    // Reparse ONLY already-supplied item text (never triggers a background game copy).
    if (existingRaw && targetLeague) {
      void get().parseAndCheck(targetLeague, existingRaw, false);
    }
  },

  cancelSearch: () => {
    clearDebouncedSearchTimer();
    activeSearchSeq += 1;
    void cancelPriceCheckSearch();
    set({
      searching: false,
      searchStartedAtMs: null,
    });
  },

  scheduleDebouncedSearch: (league, delayMs = TOGGLE_AUTO_SEARCH_DEBOUNCE_MS) => {
    clearDebouncedSearchTimer();
    const st = get();
    const targetLeague = league || st.activeLeague;
    if (!targetLeague || !st.parsedItem || !st.filters || st.pendingDrafts.size) return;
    // Do not auto-search while Unidentified Unique artwork picker is awaiting user choice
    if (
      st.parsedItem.rarity === "Unique" &&
      st.parsedItem.unidentified &&
      st.unidentifiedCandidates.length > 1 &&
      !st.selectedUnidentifiedUnique &&
      !st.unidentifiedSearchAny
    ) {
      return;
    }
    // Skip auto-fire while rate-limited (preserve dirty state & manual Search button)
    if (st.rateLimitUntilMs !== null && st.rateLimitUntilMs > Date.now()) {
      return;
    }
    // Cancel any in-flight search so stale responses never overwrite new filter edits
    if (st.searching) {
      activeSearchSeq += 1;
      void cancelPriceCheckSearch();
      set({ searching: false, searchStartedAtMs: null });
    }
    const scheduledParseSeq = activeParseSeq;
    debouncedSearchTimer = setTimeout(() => {
      debouncedSearchTimer = null;
      if (scheduledParseSeq !== activeParseSeq) return;
      const cur = get();
      if (!cur.parsedItem || !cur.filters || cur.pendingDrafts.size) return;
      if (cur.rateLimitUntilMs !== null && cur.rateLimitUntilMs > Date.now()) return;
      void cur.runSearch(targetLeague);
    }, Math.max(50, delayMs));
  },

  clearRateLimit: () => set({ rateLimitUntilMs: null }),

  syncPreferredSaleMode: (mode) => {
    const clean = normalizeSaleMode(mode);
    set((s) => ({
      preferredSaleMode: clean,
      filters: s.filters ? { ...s.filters, saleMode: clean } : s.filters,
      initialSuggestedFilters: s.initialSuggestedFilters
        ? { ...s.initialSuggestedFilters, saleMode: clean }
        : s.initialSuggestedFilters,
    }));
  },

  syncBroadPercent: (percent) => {
    const clean = normalizeBroadPercent(percent);
    saveBroadPercent(clean);
    set({ broadPercent: clean });
  },

  setBroadPercent: async (league, percent) => {
    const clean = normalizeBroadPercent(percent);
    saveBroadPercent(clean);
    set({ broadPercent: clean });
    if (get().parsedItem && get().filters) {
      await get().applyPreset(league || get().activeLeague, "broad_10", "tolerance");
    }
  },

  parseAndCheck: async (league, rawText, allowAutoSearch = true) => {
    const trimmed = rawText?.trim() ?? "";
    get().resetSession();
    if (!trimmed) {
      set({
        activeLeague: league,
        parsing: false,
        error: null,
      });
      return;
    }
    const parseSeq = activeParseSeq;
    set({ activeLeague: league, rawText: trimmed, parsing: true });
    try {
      const quick = await parsePriceCheckItem(league, trimmed);
      if (parseSeq !== activeParseSeq) return;
      const savedMode = get().preferredSaleMode;
      const suggested = cloneFilters(quick.suggestedFilters);
      suggested.saleMode = savedMode;
      const normalBase = isNormalBase(quick.parsedItem);
      if (
        (!suggested.combinedMods || suggested.combinedMods.length === 0) &&
        quick.couldValue.combinedMods?.length
      ) {
        suggested.combinedMods = cloneCombined(quick.couldValue.combinedMods).map((c) => ({
          ...c,
          enabled: quick.autoSelectEnabled ? c.enabled : false,
        }));
      }
      const normalize = (row: CombinedModFilter) => {
        const norm = effectiveCombined(row);
        // Never coerce unsigned authored mode/bounds; simply avoid auto-enabling an
        // unauthenticated weighted group on initial open so auto-search stays clean.
        if (!quick.canUseWeightedSum && norm.enabled && requiresSignedInWeight(norm)) {
          return { ...norm, enabled: false };
        }
        return norm;
      };
      suggested.combinedMods = (suggested.combinedMods ?? []).map(normalize);
      if (quick.parsedItem.rarity === "Gem") {
        suggested.minSockets = suggested.maxSockets = null;
      } else {
        suggested.minGemSockets = suggested.maxGemSockets = null;
        suggested.minGemLevel = suggested.maxGemLevel = null;
      }
      const candidates = quick.unidentifiedUniqueCandidates ?? [];
      const resolvedLocale: ClientLocale = quick.sourceLocale ?? "en";
      const resolvedMarket = quick.market ?? "global";
      const resolvedLocaleWarning = quick.localeWarning ?? unsupportedSearchMessage(resolvedLocale);
      set({
        capabilities: {
          supportedMiscFilters: quick.supportedMiscFilters,
          supportedMapFilters: quick.supportedMapFilters,
        },
        requestId: quick.requestId ?? null,
        candidatesRevision: 0,
        rawText: quick.parsedItem.rawText,
        sourceLocale: resolvedLocale,
        market: resolvedMarket,
        localeWarning: resolvedLocaleWarning,
        parsedItem: quick.parsedItem,
        couldValue: { ...quick.couldValue, combinedMods: quick.couldValue.combinedMods?.map(normalize) },
        canUseWeightedSum: quick.canUseWeightedSum,
        exchangeUnavailable: quick.exchangeUnavailable,
        waystoneDanger: quick.waystoneDanger,
        quickValuation: quick.quickValuation,
        appraisal: {
          league: quick.league, sales: quick.appraisalSales ?? [],
          rate: quick.appraisalExaltPerDivine ?? quick.quickValuation?.exaltPerDivine ?? null, atMs: Date.now(),
        },
        iconUrl: quick.iconUrl,
        unidentifiedCandidates: candidates,
        selectedUnidentifiedUnique: null,
        unidentifiedSearchAny: false,
        initialSuggestedFilters: cloneFilters(suggested),
        filters: normalBase ? craftingBaseFilters(quick.parsedItem, suggested, quick.supportedMiscFilters) : suggested,
        activePreset: normalBase ? "crafting_base" : quick.autoSelectEnabled ? "broad_10" : null,
        dirtyFilters: false,
        parsing: false,
        error: resolvedLocaleWarning,
      });

      if (
        allowAutoSearch &&
        quick.shouldAutoSearch &&
        !resolvedLocaleWarning &&
        parseSeq === activeParseSeq
      ) {
        await get().runSearch(league);
      }
    } catch (err) {
      if (parseSeq !== activeParseSeq) return;
      set({
        parsing: false,
        searching: false,
        searchStartedAtMs: null,
        error: formatTauriError(err),
      });
    }
  },

  updateFilters: (patch, autoSearchDelayMs = TOGGLE_AUTO_SEARCH_DEBOUNCE_MS) => {
    if (patch.saleMode) {
      const clean = normalizeSaleMode(patch.saleMode);
      saveSaleMode(clean);
      patch = { ...patch, saleMode: clean };
    }
    set((s) => {
      if (!s.filters) {
        return patch.saleMode ? { preferredSaleMode: patch.saleMode } : s;
      }
      return {
        ...(patch.saleMode ? { preferredSaleMode: patch.saleMode } : {}),
        filters: { ...s.filters, ...patch },
        activePreset: null,
        dirtyFilters: true,
      };
    });
    if (autoSearchDelayMs !== null && get().filters) {
      get().scheduleDebouncedSearch(undefined, autoSearchDelayMs);
    }
  },

  updateFiltersAndSearch: async (league, patch) => {
    clearDebouncedSearchTimer();
    if (patch.saleMode) {
      const clean = normalizeSaleMode(patch.saleMode);
      saveSaleMode(clean);
      patch = { ...patch, saleMode: clean };
    }
    const cur = get().filters;
    if (!cur) return;
    set({
      activeLeague: league,
      ...(patch.saleMode ? { preferredSaleMode: patch.saleMode } : {}),
      filters: { ...cur, ...patch },
      ...(patch.matchBaseType === false ? { activePreset: null } : {}),
      dirtyFilters: true,
    });
    await get().runSearch(league);
  },

  updateModFilter: (index, patch, autoSearchDelayMs = TOGGLE_AUTO_SEARCH_DEBOUNCE_MS) => {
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
    });
    if (autoSearchDelayMs !== null && get().filters) {
      get().scheduleDebouncedSearch(undefined, autoSearchDelayMs);
    }
  },

  toggleCombinedMod: (combinedId) => {
    const cur = get().filters?.combinedMods?.find((c) => c.id === combinedId);
    if (!cur) return;
    get().updateCombinedMod(combinedId, { enabled: !cur.enabled }, TOGGLE_AUTO_SEARCH_DEBOUNCE_MS);
  },

  toggleAmbiguousMatchEither: (modIndex, alternatives) => {
    set((s) => {
      if (!s.filters || !s.parsedItem) return s;
      const mod = s.parsedItem.mods[modIndex];
      if (!mod || alternatives.length < 2) return s;
      const id = `ambiguous_either_${modIndex}`;
      const curList = cloneCombined(s.filters.combinedMods);
      const existing = curList.find((c) => c.id === id);
      if (existing) {
        const nextCombined = curList.map((c) =>
          c.id === id ? { ...c, mode: "count" as const, countMin: 1, enabled: !c.enabled } : c,
        );
        return {
          filters: { ...s.filters, combinedMods: nextCombined },
          activePreset: null,
          dirtyFilters: true,
        };
      }
      // Only apply numeric bounds when every indistinguishable alternative supports numeric values
      const allNumeric =
        mod.primaryValue !== null &&
        Number.isFinite(mod.primaryValue) &&
        alternatives.every((a) => {
          const cap = a.valueCapability ?? (a.options && a.options.length > 0 ? "optionOnly" : "numeric");
          return cap === "numeric" || cap === "numericAndOption";
        });
      const broadPct = normalizeBroadPercent(s.broadPercent) / 100;
      const perStatMin = allNumeric
        ? isTabletUsageMod(s.parsedItem, mod)
          ? mod.primaryValue!
          : relaxFilterMin(mod.primaryValue!, broadPct)
        : null;
      const entry: CombinedModFilter = {
        id,
        family: "ambiguous_either",
        label: mod.text,
        summaryText: `Match either: ${mod.text}`,
        memberModIndices: [modIndex],
        mode: "count",
        countMin: 1,
        totalValue: mod.primaryValue ?? 0,
        min: null,
        max: null,
        perStatMin,
        statEntries: alternatives.map((alt) => ({
          id: alt.statId,
          weight: 1,
          label: alt.statText,
          memberValue: allNumeric ? mod.primaryValue : null,
        })),
        enabled: true,
        weightScore: 0,
        valueReason: `Opt-in match either (${alternatives.length} indistinguishable Trade2 stats, count ≥ 1)`,
        isSameStatMerge: false,
        mergedTierLabel: null,
        mergedScoreBreakdown: null,
        score5: 0,
        mergedDisplayText: `Match either: ${mod.text}`,
        singleStatId: null,
        pseudoStatId: null,
      };
      return {
        filters: { ...s.filters, combinedMods: [...curList, entry] },
        activePreset: null,
        dirtyFilters: true,
      };
    });
    if (get().filters) {
      get().scheduleDebouncedSearch(undefined, TOGGLE_AUTO_SEARCH_DEBOUNCE_MS);
    }
  },

  updateCombinedMod: (combinedId, patch, autoSearchDelayMs = TOGGLE_AUTO_SEARCH_DEBOUNCE_MS) => {
    set((s) => {
      if (!s.filters) return s;
      const curList = cloneCombined(s.filters.combinedMods);
      const target = curList.find((c) => c.id === combinedId);
      if (!target) return s;

      // Indistinguishable "Match either" rows MUST stay locked to `count` (never added to a weighted sum!)
      const safePatch =
        target.family === "ambiguous_either"
          ? { ...patch, mode: "count" as const, countMin: Math.max(1, patch.countMin ?? target.countMin) }
          : patch;
      const updatedTarget = effectiveCombined({ ...target, ...safePatch });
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
        const { modIdxToFilterIdx, modIdxToFracturedTwinIdx } = buildModIndexMaps(
          s.parsedItem,
          s.filters.mods,
        );
        const memberFilterIndices = new Set<number>();
        for (const mIdx of targetMembers) {
          const fIdx = modIdxToFilterIdx.get(mIdx);
          if (fIdx !== undefined) memberFilterIndices.add(fIdx);
          const twinIdx = modIdxToFracturedTwinIdx.get(mIdx);
          if (twinIdx !== undefined) memberFilterIndices.add(twinIdx);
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
    });
    if (autoSearchDelayMs !== null && get().filters) {
      get().scheduleDebouncedSearch(undefined, autoSearchDelayMs);
    }
  },

  setAllModsEnabled: (enabled) => {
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
    });
    if (get().filters) {
      get().scheduleDebouncedSearch(undefined, TOGGLE_AUTO_SEARCH_DEBOUNCE_MS);
    }
  },

  relaxSingleMod: (index, pct = 0.1) => {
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
    });
    if (get().filters) {
      get().scheduleDebouncedSearch(undefined, TOGGLE_AUTO_SEARCH_DEBOUNCE_MS);
    }
  },

  relaxAllFilters: (pct, autoSearchDelayMs = TOGGLE_AUTO_SEARCH_DEBOUNCE_MS) => {
    set((s) => {
      if (!s.filters) return s;
      const effectivePct = pct ?? normalizeBroadPercent(s.broadPercent) / 100;
      const f = s.filters;
      const { filterIdxToModIdx } = buildModIndexMaps(s.parsedItem, f.mods);
      const relaxOpt = (v?: number | null) =>
        v !== null && v !== undefined ? (v === 0 ? 0 : relaxFilterMin(v, effectivePct)) : null;
      const relaxInt = (v?: number | null) =>
        v !== null && v !== undefined ? (v === 0 ? 0 : Math.floor(relaxFilterMin(v, effectivePct))) : null;
      return {
        filters: {
          ...f,
          maxGemLevel: f.maxGemLevel == null ? null : Math.ceil(relaxFilterMax(f.maxGemLevel, effectivePct)),
          maxGemSockets: f.maxGemSockets == null ? null : Math.ceil(relaxFilterMax(f.maxGemSockets, effectivePct)),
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
          minWaystoneIir: relaxInt(f.minWaystoneIir),
          minWaystonePackSize: relaxInt(f.minWaystonePackSize),
          minWaystoneMonsterRarity: relaxInt(f.minWaystoneMonsterRarity),
          minWaystoneMonsterEffectiveness: relaxInt(f.minWaystoneMonsterEffectiveness),
          minWaystoneDropChance: relaxInt(f.minWaystoneDropChance),
          mods: f.mods.map((m, idx) => {
            if (!m.enabled) return m;
            const modIdx = filterIdxToModIdx.get(idx);
            const srcMod = modIdx !== undefined ? s.parsedItem?.mods[modIdx] : undefined;
            if (srcMod && s.parsedItem && isTabletUsageMod(s.parsedItem, srcMod)) {
              return m;
            }
            return {
              ...m,
              min: m.min !== null ? relaxFilterMin(m.min, effectivePct) : null,
              max: m.max !== null ? relaxFilterMax(m.max, effectivePct) : null,
            };
          }),
          combinedMods: cloneCombined(f.combinedMods).map((c) =>
            c.enabled
              ? {
                  ...c,
                  perStatMin: c.mode === "count" ? relaxOpt(c.perStatMin) : c.perStatMin,
                  min: c.min !== null ? relaxFilterMin(c.min, effectivePct) : null,
                  max: c.max !== null ? relaxFilterMax(c.max, effectivePct) : null,
                }
              : c,
          ),
        },
        activePreset: null,
        dirtyFilters: true,
      };
    });
    if (autoSearchDelayMs !== null && get().filters) {
      get().scheduleDebouncedSearch(undefined, autoSearchDelayMs);
    }
  },

  applyPreset: async (league, preset, source = "tab") => {
    set({ draftEpoch: get().draftEpoch + 1, pendingDrafts: new Set() });
    clearDebouncedSearchTimer();
    const { parsedItem, filters, initialSuggestedFilters, couldValue, preferredSaleMode } = get();
    if (!parsedItem || !filters) return;
    set({ activeLeague: league });

    const baseTemplate = initialSuggestedFilters
      ? cloneFilters(initialSuggestedFilters)
      : cloneFilters(filters);
    baseTemplate.saleMode = preferredSaleMode;
    baseTemplate.listedAge = filters.listedAge;

    const preserveBaseBounds = (next: PriceCheckFilterState) => {
      if (parsedItem.rarity === "Gem") {
        next.minSockets = next.maxSockets = null;
      } else if (
        ["Normal", "Magic"].includes(parsedItem.rarity) &&
        !parsedItem.corrupted && !parsedItem.twiceCorrupted &&
        (baseTemplate.minQuality != null || baseTemplate.minItemLevel != null ||
          baseTemplate.minSockets != null)
      ) {
        next.matchBaseType = true;
        next.minQuality = baseTemplate.minQuality;
        next.minItemLevel = baseTemplate.minItemLevel;
        next.minSockets = baseTemplate.minSockets;
        next.maxSockets = baseTemplate.maxSockets;
      }
    };

    if (preset === "exact_match") {
      const clean = clearNumericProperties(baseTemplate);
      clean.matchBaseType = parsedItem.tradeCategory !== "map.waystone";
      clean.corrupted = parsedItem.corrupted ? "yes" : "no";
      clean.twiceCorrupted = parsedItem.twiceCorrupted ? "yes" : "any";
      clean.identified = parsedItem.unidentified ? "no" : "any";
      clean.minUnidentifiedTier = parsedItem.unidentified
        ? (parsedItem.unidentifiedTier ?? null)
        : null;
      // Only lock sockets when sockets are genuinely extra/high-value (never over-lock regular 0-2S rares)
      if (hasExtraAugmentSockets(parsedItem) && parsedItem.sockets) {
        clean.minSockets = parsedItem.sockets;
      }
      if (parsedItem.rarity === "Gem") {
        clean.minGemLevel = parsedItem.gemLevel ?? null;
        clean.minGemSockets = parsedItem.gemSockets ?? null;
        clean.minQuality =
          parsedItem.quality !== null && parsedItem.quality >= 15 ? parsedItem.quality : null;
      }
      if (parsedItem.rarity === "Unique") {
        // Exact match on Uniques checks variable intrinsic rolls at exact polarity-correct values
        const { modIdxToFilterIdx } = buildModIndexMaps(parsedItem, clean.mods);
        parsedItem.mods.forEach((m, modIdx) => {
          if (m.group === "rune" || m.group === "skill") return;
          const fIdx = modIdxToFilterIdx.get(modIdx);
          if (fIdx === undefined || !clean.mods[fIdx]) return;
          const isVariable =
            m.rollRanges.some((r) => Math.abs(r.max - r.min) > 1e-6) ||
            Boolean(m.statId?.includes("|"));
          if (isVariable) {
            const cap = m.valueCapability ?? clean.mods[fIdx].valueCapability;
            const numericAllowed = cap !== "presenceOnly" && cap !== "optionOnly";
            const bounds = numericAllowed
              ? relaxedBoundsForMod(m.primaryValue, Boolean(m.negated), true, 0)
              : { min: null, max: null };
            clean.mods[fIdx] = {
              ...clean.mods[fIdx],
              enabled: true,
              min: bounds.min,
              max: bounds.max,
            };
          }
        });
        set({ activePreset: "exact_match", dirtyFilters: true, filters: clean });
      } else {
        const next = couldValue
          ? applyScoredSelections(parsedItem, couldValue, clean, 0)
          : clean;
        // Exact Match on Waystones sets BOTH min & max on every currently enabled Waystone field
        // (preserving explicit 0 such as Revives Available: 0!).
        if (parsedItem.tradeCategory === "map.waystone" && parsedItem.waystoneStats) {
          const w = parsedItem.waystoneStats;
          if (w.tier !== null) {
            next.minWaystoneTier = w.tier;
            next.maxWaystoneTier = w.tier;
          }
          const copyExactIfEnabled = (
            minKey: keyof PriceCheckFilterState,
            maxKey: keyof PriceCheckFilterState,
            observed?: number | null,
          ) => {
            const wasEnabled =
              filters[minKey] !== null &&
              filters[minKey] !== undefined ||
              (filters[maxKey] !== null && filters[maxKey] !== undefined) ||
              (next[minKey] !== null && next[minKey] !== undefined);
            if (wasEnabled && observed !== null && observed !== undefined) {
              (next as unknown as Record<string, unknown>)[minKey] = observed;
              (next as unknown as Record<string, unknown>)[maxKey] = observed;
            }
          };
          copyExactIfEnabled("minWaystoneRevives", "maxWaystoneRevives", w.revives);
          copyExactIfEnabled("minWaystoneIir", "maxWaystoneIir", w.itemRarity);
          copyExactIfEnabled("minWaystonePackSize", "maxWaystonePackSize", w.packSize);
          copyExactIfEnabled(
            "minWaystoneMonsterRarity",
            "maxWaystoneMonsterRarity",
            w.monsterRarity,
          );
          copyExactIfEnabled(
            "minWaystoneMonsterEffectiveness",
            "maxWaystoneMonsterEffectiveness",
            w.monsterEffectiveness,
          );
          copyExactIfEnabled(
            "minWaystoneDropChance",
            "maxWaystoneDropChance",
            w.waystoneDropChance,
          );
        }
        preserveBaseBounds(next);
        set({ activePreset: "exact_match", dirtyFilters: true, filters: next });
      }
      await get().runSearch(league);
      return;
    }

    if (preset === "broad_10") {
      const broadPct = normalizeBroadPercent(get().broadPercent) / 100;
      // Opening an item in Broad counts as the first selection. Only an explicit
      // repeat press can release Vaal bounds. A tolerance change starts fresh.
      const repeatBroad = source === "tab" && get().activePreset === "broad_10";
      const { filterIdxToModIdx: prevFilterToMod } = buildModIndexMaps(parsedItem, filters.mods);
      const activeTabletUsageModIndices = new Set<number>();
      filters.mods.forEach((mf, idx) => {
        if (!mf.enabled) return;
        const modIdx = prevFilterToMod.get(idx);
        const srcMod = modIdx !== undefined ? parsedItem.mods[modIdx] : undefined;
        if (srcMod && isTabletUsageMod(parsedItem, srcMod)) {
          activeTabletUsageModIndices.add(modIdx!);
        }
      });

      const clean = clearNumericProperties(baseTemplate);
      clean.matchBaseType = isValueBearingBaseType(parsedItem);
      clean.corrupted = parsedItem.corrupted ? "any" : "no";
      clean.twiceCorrupted = parsedItem.twiceCorrupted ? "yes" : "any";
      clean.identified = parsedItem.unidentified ? "no" : "any";
      clean.minUnidentifiedTier = parsedItem.unidentified
        ? (parsedItem.unidentifiedTier ?? null)
        : null;
      if (parsedItem.tradeCategory === "map.waystone" && parsedItem.waystoneStats?.tier) {
        clean.minWaystoneTier = parsedItem.waystoneStats.tier;
      }
      if (parsedItem.rarity === "Gem") {
        clean.minGemLevel = parsedItem.gemLevel ?? null;
        clean.minGemSockets = parsedItem.gemSockets ?? null;
        clean.minQuality =
          parsedItem.quality !== null && parsedItem.quality >= 15 ? parsedItem.quality : null;
      }
      const { filterIdxToModIdx } = buildModIndexMaps(parsedItem, clean.mods);
      clean.mods = clean.mods.map((mf, idx) => {
        const modIdx = filterIdxToModIdx.get(idx);
        const srcMod = modIdx !== undefined ? parsedItem.mods[modIdx] : undefined;
        if (!srcMod) return mf;
        const cap = srcMod.valueCapability ?? mf.valueCapability;
        if (cap === "presenceOnly" || cap === "optionOnly") return mf;
        const isTabletUsage = isTabletUsageMod(parsedItem, srcMod);
        const bounds = relaxedBoundsForMod(
          srcMod.primaryValue,
          Boolean(srcMod.negated),
          isTabletUsage || (!repeatBroad && isVaalOverroll(parsedItem, srcMod)),
          broadPct,
        );
        return {
          ...mf,
          enabled: isTabletUsage && activeTabletUsageModIndices.has(modIdx!) ? true : mf.enabled,
          min: bounds.min,
          max: bounds.max,
        };
      });
      const next = couldValue
        ? applyScoredSelections(parsedItem, couldValue, clean, broadPct)
        : clean;
      preserveBaseBounds(next);
      set({ filters: next, activePreset: "broad_10", dirtyFilters: true });
      await get().runSearch(league);
      return;
    }

    if (preset === "crafting_base") {
      set({
        activePreset: "crafting_base",
        dirtyFilters: true,
        filters: craftingBaseFilters(parsedItem, baseTemplate, get().capabilities.supportedMiscFilters),
      });
      await get().runSearch(league);
    }
  },

  selectUnidentifiedUnique: async (league, candidate) => {
    clearDebouncedSearchTimer();
    const { parsedItem, filters, preferredSaleMode, iconUrl } = get();
    if (!parsedItem || !filters) return;
    set({ activeLeague: league });

    const nextItem: ParsedPoe2Item = {
      ...parsedItem,
      name: candidate.name,
      baseType: candidate.baseType || parsedItem.baseType,
      disc: candidate.disc ?? null,
      tradeCategory: candidate.tradeCategory || parsedItem.tradeCategory,
      richMeta: {
        ...parsedItem.richMeta,
        name: candidate.name,
      },
    };
    rebuildRichMeta(nextItem);
    const nextFilters: PriceCheckFilterState = {
      ...cloneFilters(filters),
      matchBaseType: true,
      rarityFilter: "unique",
      minItemLevel: null,
      maxItemLevel: null,
      identified: "no",
      saleMode: preferredSaleMode,
    };
    const nextQuickVal: QuickValuation | null =
      candidate.priceExalt && candidate.priceExalt > 0
        ? {
            source: "market",
            unitExalt: candidate.priceExalt,
            unitDivine: candidate.priceDivine ?? 0,
            stackSize: 1,
            stackExalt: candidate.priceExalt,
            stackDivine: candidate.priceDivine ?? 0,
            iconUrl: candidate.iconUrl,
            category: "Uniques",
            isExchangeFastPath: false,
          }
        : null;

    set({
      parsedItem: nextItem,
      iconUrl: candidate.iconUrl || iconUrl,
      quickValuation: nextQuickVal,
      appraisal: null,
      filters: nextFilters,
      initialSuggestedFilters: cloneFilters(nextFilters),
      selectedUnidentifiedUnique: `${candidate.name.trim().toLowerCase()}::${candidate.baseType.trim().toLowerCase()}::${(candidate.disc ?? "").trim().toLowerCase()}`,
      unidentifiedSearchAny: false,
      activePreset: null,
      dirtyFilters: false,
      result: null,
      error: null,
    });
    await get().runSearch(league);
  },

  searchAnyUnidentifiedUnique: async (league) => {
    clearDebouncedSearchTimer();
    const { parsedItem, filters, preferredSaleMode } = get();
    if (!parsedItem || !filters) return;
    set({ activeLeague: league });

    const nextItem: ParsedPoe2Item = {
      ...parsedItem,
      name: "",
      disc: null,
      richMeta: {
        ...parsedItem.richMeta,
        name: "",
      },
    };
    const nextFilters: PriceCheckFilterState = {
      ...cloneFilters(filters),
      matchBaseType: true,
      rarityFilter: "unique",
      minItemLevel: null,
      maxItemLevel: null,
      identified: "no",
      saleMode: preferredSaleMode,
    };

    set({
      parsedItem: nextItem,
      quickValuation: null,
      appraisal: null,
      filters: nextFilters,
      initialSuggestedFilters: cloneFilters(nextFilters),
      selectedUnidentifiedUnique: null,
      unidentifiedSearchAny: true,
      activePreset: null,
      dirtyFilters: false,
      result: null,
      error: null,
    });
    await get().runSearch(league);
  },

  reopenUnidentifiedPicker: () => {
    set({ draftEpoch: get().draftEpoch + 1, pendingDrafts: new Set() });
    clearDebouncedSearchTimer();
    activeSearchSeq += 1;
    void cancelPriceCheckSearch();
    set((s) => {
      if (!s.parsedItem) return s;
      return {
        parsedItem: {
          ...s.parsedItem,
          name: "",
          disc: null,
          richMeta: {
            ...s.parsedItem.richMeta,
            name: "",
          },
        },
        quickValuation: null,
        appraisal: null,
        selectedUnidentifiedUnique: null,
        unidentifiedSearchAny: false,
        searching: false,
        searchStartedAtMs: null,
        result: null,
        error: null,
        dirtyFilters: false,
      };
    });
  },

  applyCandidatesUpdate: (payload) => {
    set((s) => {
      if (!payload || !payload.requestId || !s.requestId || payload.requestId !== s.requestId) {
        return s;
      }
      if (!s.parsedItem || s.unidentifiedCandidates.length === 0) return s;
      if (payload.league !== s.activeLeague || payload.sourceLocale !== s.sourceLocale) {
        return s;
      }
      if (payload.revision <= s.candidatesRevision) return s;

      const byKey = new Map<string, UnidentifiedUniqueCandidate>();
      for (const upd of payload.candidates ?? []) {
        const key = `${upd.name.trim().toLowerCase()}::${upd.baseType.trim().toLowerCase()}::${(upd.disc ?? "").trim().toLowerCase()}`;
        byKey.set(key, upd);
      }

      let changed = false;
      // Preserve row order & selection strictly; only merge updated art URLs & missing prices
      const merged = s.unidentifiedCandidates.map((existing) => {
        const key = `${existing.name.trim().toLowerCase()}::${existing.baseType.trim().toLowerCase()}::${(existing.disc ?? "").trim().toLowerCase()}`;
        const upd = byKey.get(key);
        if (!upd) return existing;

        const nextUrls =
          upd.iconUrls && upd.iconUrls.length > 0 ? upd.iconUrls : existing.iconUrls;
        const nextIconUrl = upd.iconUrl || existing.iconUrl;
        const nextPriceExalt =
          upd.priceExalt !== undefined && upd.priceExalt !== null
            ? upd.priceExalt
            : existing.priceExalt;
        const nextPriceDivine =
          upd.priceDivine !== undefined && upd.priceDivine !== null
            ? upd.priceDivine
            : existing.priceDivine;

        if (
          nextIconUrl !== existing.iconUrl ||
          nextPriceExalt !== existing.priceExalt ||
          nextPriceDivine !== existing.priceDivine ||
          (nextUrls?.join("|") ?? "") !== (existing.iconUrls?.join("|") ?? "")
        ) {
          changed = true;
          return {
            ...existing,
            iconUrl: nextIconUrl,
            iconUrls: nextUrls,
            priceExalt: nextPriceExalt,
            priceDivine: nextPriceDivine,
          };
        }
        return existing;
      });

      if (!changed) {
        return { candidatesRevision: payload.revision };
      }
      return {
        candidatesRevision: payload.revision,
        unidentifiedCandidates: merged,
      };
    });
  },

  runSearch: async (league) => {
    clearDebouncedSearchTimer();
    const current = get();
    if (current.pendingDrafts.size || (current.rateLimitUntilMs ?? 0) > Date.now()) return;
    if (current.parsedItem?.rarity === "Unique" && current.parsedItem.unidentified &&
        current.unidentifiedCandidates.length > 1 && !current.selectedUnidentifiedUnique &&
        !current.unidentifiedSearchAny) return;
    const { parsedItem, filters, sourceLocale, localeWarning } = get();
    if (!parsedItem || !filters) return;
    const blockedMsg = localeWarning ?? unsupportedSearchMessage(sourceLocale);
    if (blockedMsg) {
      set({
        searching: false,
        searchStartedAtMs: null,
        error: blockedMsg,
      });
      return;
    }
    const seq = ++activeSearchSeq;
    set({
      activeLeague: league,
      searching: true,
      searchStartedAtMs: Date.now(),
      error: null,
    });
    try {
      const resp = await executePriceCheckSearch({
        league,
        parsedItem,
        filters,
        saveHistory: true,
        sourceLocale,
      });
      if (seq !== activeSearchSeq) return;

      // Keep the estimate tied to the search that produced these rows while
      // another preset is pending or the last page survives a rate limit.
      const result = {
        ...resp,
        filtersUsed: filters,
        craftingBase: current.activePreset === "crafting_base",
        receivedAtMs: Date.now(),
      };
      if (resp.rateLimited) {
        const retrySecs = Math.max(1, Math.ceil(resp.retryAfterSecs ?? 10));
        set((s) => ({
          rateLimitUntilMs: Date.now() + retrySecs * 1000,
          result: resp.listings.length > 0 ? result : s.result,
          resultLocale: resp.listings.length > 0 ? sourceLocale : s.resultLocale,
          lastAttemptedQueryJson: resp.queryJson || s.lastAttemptedQueryJson,
          lastAttemptedTradeUrl: resp.tradeUrl || s.lastAttemptedTradeUrl,
          lastAttemptedLeague: league,
          lastAttemptedLocale: sourceLocale,
          dirtyFilters: true,
          error: null,
        }));
        return;
      }

      set((s) => ({
        result,
        resultLocale: sourceLocale,
        lastAttemptedQueryJson: resp.queryJson,
        lastAttemptedTradeUrl: resp.tradeUrl,
        lastAttemptedLeague: league,
        lastAttemptedLocale: sourceLocale,
        rateLimitUntilMs: null,
        dirtyFilters: false,
        iconUrl: resp.resolvedIconUrl || s.iconUrl,
        error: null,
      }));
      void get().loadHistory(league);
    } catch (err) {
      if (seq !== activeSearchSeq || isCancelledError(err)) return;
      const retrySecs = extractRateLimitRetrySecs(err);
      if (retrySecs !== null) {
        set({
          rateLimitUntilMs: Date.now() + retrySecs * 1000,
          dirtyFilters: true,
          error: null,
        });
      } else {
        set({
          error: formatTauriError(err),
        });
      }
    } finally {
      if (seq === activeSearchSeq) {
        set({
          searching: false,
          searchStartedAtMs: null,
        });
      }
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
