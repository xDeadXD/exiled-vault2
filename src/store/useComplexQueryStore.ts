import { create } from "zustand";
import { sanitizeUserError } from "@/lib/errors";
import { playLiveAlertChime } from "@/lib/audioChime";
import {
  clearLiveAlerts,
  createEmptyComplexQuery,
  createQueryFolder,
  deleteLiveAlert,
  deleteQueryFolder,
  deleteSavedQuery,
  duplicateSavedQuery,
  executeComplexQuery,
  exportRawTradeJson,
  fetchTradeCatalog,
  getLiveSearchStatuses,
  importRawTradeJson,
  listLiveAlerts,
  listQueryFolders,
  listSavedQueries,
  markLiveAlertsSeen,
  previewAutoRelax,
  renameQueryFolder,
  resumeEnabledLiveSearches,
  saveComplexQuery,
  setLivePollFallback,
  startLiveSearch,
  stopAllLiveSearches,
  stopLiveSearch,
  unwrapLocalQueryEnvelope,
  validateComplexQueryDocumentLocal,
  wrapLocalQueryEnvelope,
} from "@/lib/complexQuery";
import { getLocaleProfile, normalizeGameLanguageSetting } from "@/lib/clipboardLocales";
import { getTradeRateLimitWait } from "@/lib/priceCheck";
import { isValidSaleMode, saveSaleMode } from "@/lib/tradePrefs";
import {
  convertOverlappingGroupToFamilyTotal,
  deduplicateWeightedGroupOverlaps,
} from "@/lib/tradeStatFamilies";
import type {
  AutoRelaxResult,
  ClientLocale,
  ComplexFilterValue,
  ComplexQueryDocument,
  ComplexQuerySearchResponse,
  ComplexStatFilterRow,
  ComplexStatGroup,
  LiveSearchAlertRecord,
  LiveSearchSubscriptionState,
  PriceCheckSaleMode,
  SavedQueryFolderRecord,
  SavedQueryRecord,
  StatCombinatorType,
  TradeCatalogPayload,
  TradeCatalogStat,
} from "@/types/app";

interface ComplexQueryStoreState {
  // Live-verified PoE 2 Catalog (`filters`, `stats`, `items`)
  catalog: TradeCatalogPayload | null;
  statById: Record<string, TradeCatalogStat>;
  catalogLocale: ClientLocale;
  catalogGeneration: number;
  catalogLoading: boolean;
  catalogError: string | null;

  // Folders & Saved Queries
  folders: SavedQueryFolderRecord[];
  savedQueries: SavedQueryRecord[];
  sidebarLoading: boolean;

  // Active Composer Document
  activeQueryId: number | null;
  queryName: string;
  folderId: number | null;
  description: string;
  sourceLocale: ClientLocale;
  autoRelaxPct: number;
  soundEnabled: boolean;
  pollFallbackEnabled: boolean;
  doc: ComplexQueryDocument;
  dirty: boolean;
  handoffNotice: string | null;

  // Auto-Relax State & Undo
  lastRelaxResult: AutoRelaxResult | null;
  docBeforeRelax: ComplexQueryDocument | null;

  // Search Results
  searching: boolean;
  searchResult: ComplexQuerySearchResponse | null;
  searchError: string | null;

  // Live Subscriptions & Alerts Feed
  liveStatuses: Record<number, LiveSearchSubscriptionState>;
  alerts: LiveSearchAlertRecord[];
  alertsMuted: boolean;
  liveError: string | null;

  // Actions — Bootstrap & Catalog
  loadCatalog: (force?: boolean, locale?: ClientLocale) => Promise<void>;
  setSourceLocale: (locale: ClientLocale) => void;
  hydrateAll: (league: string) => Promise<void>;

  // Actions — Folders & Saved Queries
  createFolder: (name: string) => Promise<void>;
  renameFolder: (folderId: number, name: string) => Promise<void>;
  deleteFolder: (folderId: number) => Promise<void>;
  selectSavedQuery: (id: number) => Promise<void>;
  startNewDraft: (folderId?: number | null) => void;
  saveActiveQuery: (league: string, saveAsNew?: boolean) => Promise<SavedQueryRecord>;
  duplicateQuery: (id: number) => Promise<void>;
  deleteQuery: (id: number) => Promise<void>;

  // Actions — Composer Mutations
  setMeta: (patch: {
    queryName?: string;
    folderId?: number | null;
    description?: string;
    autoRelaxPct?: number;
    soundEnabled?: boolean;
    pollFallbackEnabled?: boolean;
  }) => void;
  setQueryTopLevel: (patch: {
    status?: string;
    name?: string | null;
    typeName?: string | null;
    typeDiscriminator?: string | null;
    term?: string | null;
    sort?: Record<string, string>;
  }) => void;
  setFilterValue: (groupId: string, fieldId: string, value: ComplexFilterValue | null) => void;
  clearFilterGroup: (groupId: string) => void;
  addStatGroup: (type: StatCombinatorType) => void;
  updateStatGroup: (index: number, patch: Partial<ComplexStatGroup>) => void;
  removeStatGroup: (index: number) => void;
  addStatRow: (groupIndex: number, statId?: string) => void;
  updateStatRow: (
    groupIndex: number,
    rowIndex: number,
    patch: Partial<ComplexStatFilterRow>,
  ) => void;
  removeStatRow: (groupIndex: number, rowIndex: number) => void;
  applyFamilyTotalToGroup: (groupIndex: number, familyId: string, weight?: number) => void;
  deduplicateWeightedOverlap: (groupIndex: number, suffix: string) => void;

  // Actions — Raw JSON & Price Check Handoff
  loadFromTradeJson: (
    rawJson: string,
    meta?: {
      name?: string | null;
      sourceLabel?: string | null;
      sourceLocale?: ClientLocale | null;
    },
  ) => Promise<void>;
  exportActiveJson: () => Promise<string>;
  clearHandoffNotice: () => void;

  // Actions — Search & Auto-Relax
  syncPreferredSaleMode: (mode: PriceCheckSaleMode) => void;
  runSearch: (league: string) => Promise<void>;
  applyAutoRelax: (league: string, autoRun?: boolean) => Promise<AutoRelaxResult>;
  undoAutoRelax: () => void;

  // Actions — Live Search & Alerts
  startLiveForActive: (league: string) => Promise<void>;
  toggleLiveForSaved: (queryId: number) => Promise<void>;
  stopLive: (queryId: number) => Promise<void>;
  stopAllLive: () => Promise<void>;
  togglePollFallback: (queryId: number, enabled: boolean, startNow?: boolean) => Promise<void>;
  resumeEnabledLive: (league: string) => Promise<void>;
  onLiveStatusEvent: (status: LiveSearchSubscriptionState) => void;
  onLiveAlertEvent: (alert: LiveSearchAlertRecord) => void;
  toggleAlertsMuted: () => void;
  markAlertsSeen: (alertId?: number, league?: string) => Promise<void>;
  removeAlert: (alertId: number) => Promise<void>;
  clearAlerts: (league?: string) => Promise<void>;
  clearLiveError: () => void;
}

function buildStatIndex(catalog: TradeCatalogPayload): Record<string, TradeCatalogStat> {
  const idx: Record<string, TradeCatalogStat> = {};
  for (const s of catalog.stats) {
    const existing = idx[s.id];
    if (!existing) {
      idx[s.id] = {
        ...s,
        aliases: [...(s.aliases ?? [])],
        options: s.options ? [...s.options] : [],
      };
    } else {
      const mergedAliases = new Set<string>(existing.aliases ?? []);
      if (s.text && s.text !== existing.text) mergedAliases.add(s.text);
      for (const a of s.aliases ?? []) {
        if (a && a !== existing.text) mergedAliases.add(a);
      }
      existing.aliases = [...mergedAliases];
      if ((!existing.options || existing.options.length === 0) && s.options?.length) {
        existing.options = [...s.options];
      }
    }
  }
  return idx;
}

function isFilterValueEmpty(v: ComplexFilterValue | null | undefined): boolean {
  if (!v) return true;
  const hasMin = v.min !== null && v.min !== undefined && Number.isFinite(v.min);
  const hasMax = v.max !== null && v.max !== undefined && Number.isFinite(v.max);
  const hasOpt = typeof v.option === "string" && v.option.trim().length > 0;
  const hasInp = typeof v.input === "string" && v.input.trim().length > 0;
  return !hasMin && !hasMax && !hasOpt && !hasInp;
}

export const useComplexQueryStore = create<ComplexQueryStoreState>((set, get) => ({
  catalog: null,
  statById: {},
  catalogLocale: "en",
  catalogGeneration: 0,
  catalogLoading: false,
  catalogError: null,

  folders: [],
  savedQueries: [],
  sidebarLoading: false,

  activeQueryId: null,
  queryName: "Untitled Trade Query",
  folderId: null,
  description: "",
  sourceLocale: "en",
  autoRelaxPct: 10,
  soundEnabled: true,
  pollFallbackEnabled: false,
  doc: createEmptyComplexQuery(),
  dirty: false,
  handoffNotice: null,

  lastRelaxResult: null,
  docBeforeRelax: null,

  searching: false,
  searchResult: null,
  searchError: null,

  liveStatuses: {},
  alerts: [],
  alertsMuted: false,
  liveError: null,

  loadCatalog: async (force = false, locale) => {
    const targetLocale = locale ?? get().sourceLocale;
    if (get().catalog && get().catalogLocale === targetLocale && !force) return;
    set({ catalogLoading: true, catalogError: null });
    try {
      const cat = await fetchTradeCatalog(force, targetLocale);
      set((s) => ({
        catalog: cat,
        statById: buildStatIndex(cat),
        catalogLocale: targetLocale,
        catalogGeneration: s.catalogGeneration + 1,
        catalogLoading: false,
        catalogError: null,
      }));
    } catch (err) {
      set({
        catalogLoading: false,
        catalogError: sanitizeUserError(err, "Could not sync PoE 2 trade filters."),
      });
    }
  },

  setSourceLocale: (locale) => {
    const rawLoc = normalizeGameLanguageSetting(locale);
    const clean: ClientLocale = rawLoc === "auto" ? "en" : rawLoc;
    set((s) => ({
      sourceLocale: clean,
      searchResult: s.sourceLocale === clean ? s.searchResult : null,
      searchError: null,
      dirty: s.sourceLocale === clean ? s.dirty : true,
    }));
    void get().loadCatalog(false, clean);
  },

  hydrateAll: async (league) => {
    set({ sidebarLoading: true });
    try {
      const [folders, savedQueries, statuses, alerts] = await Promise.all([
        listQueryFolders(),
        listSavedQueries(league),
        getLiveSearchStatuses(),
        listLiveAlerts(league, 200),
      ]);
      const statusMap: Record<number, LiveSearchSubscriptionState> = {};
      for (const st of statuses) {
        statusMap[st.queryId] = st;
      }
      set({
        folders,
        savedQueries,
        liveStatuses: statusMap,
        alerts,
        sidebarLoading: false,
      });
    } catch {
      set({ sidebarLoading: false });
    }
  },

  createFolder: async (name) => {
    try {
      const created = await createQueryFolder(name);
      set((s) => ({ folders: [...s.folders, created] }));
    } catch (err) {
      set({ searchError: sanitizeUserError(err, "Failed to create folder.") });
    }
  },

  renameFolder: async (folderId, name) => {
    try {
      const updated = await renameQueryFolder(folderId, name);
      set((s) => ({
        folders: s.folders.map((f) => (f.id === folderId ? updated : f)),
      }));
    } catch (err) {
      set({ searchError: sanitizeUserError(err, "Failed to rename folder.") });
    }
  },

  deleteFolder: async (folderId) => {
    try {
      await deleteQueryFolder(folderId);
      set((s) => ({
        folders: s.folders.filter((f) => f.id !== folderId),
        savedQueries: s.savedQueries.map((q) =>
          q.folderId === folderId ? { ...q, folderId: null } : q,
        ),
        folderId: s.folderId === folderId ? null : s.folderId,
      }));
    } catch (err) {
      set({ searchError: sanitizeUserError(err, "Failed to delete folder.") });
    }
  },

  selectSavedQuery: async (id) => {
    const found = get().savedQueries.find((q) => q.id === id);
    if (!found) return;
    try {
      const { doc: parsed, meta } = unwrapLocalQueryEnvelope(found.queryJson);
      const nextLocale = meta.sourceLocale;
      set({
        activeQueryId: found.id,
        queryName: found.name,
        folderId: found.folderId,
        description: found.description,
        sourceLocale: nextLocale,
        autoRelaxPct: found.autoRelaxPct,
        soundEnabled: found.soundEnabled,
        pollFallbackEnabled: found.pollFallbackEnabled,
        doc: parsed,
        dirty: false,
        handoffNotice: null,
        lastRelaxResult: null,
        docBeforeRelax: null,
        searchResult: null,
        searchError: null,
        liveError: null,
      });
      if (get().catalogLocale !== nextLocale) {
        void get().loadCatalog(false, nextLocale);
      }
    } catch (err) {
      set({ searchError: sanitizeUserError(err, "Could not load saved query.") });
    }
  },

  startNewDraft: (folderId = null) =>
    set({
      activeQueryId: null,
      queryName: "Untitled Trade Query",
      folderId,
      description: "",
      sourceLocale: "en",
      autoRelaxPct: 10,
      soundEnabled: true,
      pollFallbackEnabled: false,
      doc: createEmptyComplexQuery(),
      dirty: false,
      handoffNotice: null,
      lastRelaxResult: null,
      docBeforeRelax: null,
      searchResult: null,
      searchError: null,
      liveError: null,
    }),

  saveActiveQuery: async (league, saveAsNew = false) => {
    const st = get();
    const queryJson = wrapLocalQueryEnvelope(st.doc, {
      sourceLocale: st.sourceLocale,
      market: getLocaleProfile(st.sourceLocale).market,
      realm: "poe2",
      league,
      catalogGeneration: st.catalogGeneration,
    });
    const existingRecord =
      !saveAsNew && st.activeQueryId
        ? st.savedQueries.find((q) => q.id === st.activeQueryId)
        : null;
    const saved = await saveComplexQuery({
      id: saveAsNew ? null : st.activeQueryId,
      folderId: st.folderId,
      name: st.queryName.trim() || "Untitled Trade Query",
      league,
      description: st.description,
      queryJson,
      autoRelaxPct: st.autoRelaxPct,
      liveEnabled: existingRecord?.liveEnabled ?? false,
      soundEnabled: st.soundEnabled,
      pollFallbackEnabled: st.pollFallbackEnabled,
    });

    set((s) => ({
      activeQueryId: saved.id,
      queryName: saved.name,
      folderId: saved.folderId,
      dirty: false,
      savedQueries: [saved, ...s.savedQueries.filter((q) => q.id !== saved.id)],
    }));
    return saved;
  },

  duplicateQuery: async (id) => {
    try {
      const copy = await duplicateSavedQuery(id);
      set((s) => ({
        savedQueries: [copy, ...s.savedQueries],
      }));
    } catch (err) {
      set({ searchError: sanitizeUserError(err, "Failed to duplicate query.") });
    }
  },

  deleteQuery: async (id) => {
    try {
      await deleteSavedQuery(id);
      set((s) => {
        const nextStatuses = { ...s.liveStatuses };
        delete nextStatuses[id];
        const resetActive = s.activeQueryId === id;
        return {
          savedQueries: s.savedQueries.filter((q) => q.id !== id),
          liveStatuses: nextStatuses,
          ...(resetActive
            ? {
                activeQueryId: null,
                dirty: true,
              }
            : {}),
        };
      });
    } catch (err) {
      set({ searchError: sanitizeUserError(err, "Failed to delete query.") });
    }
  },

  setMeta: (patch) =>
    set((s) => ({
      queryName: patch.queryName ?? s.queryName,
      folderId: patch.folderId !== undefined ? patch.folderId : s.folderId,
      description: patch.description ?? s.description,
      autoRelaxPct: patch.autoRelaxPct ?? s.autoRelaxPct,
      soundEnabled: patch.soundEnabled ?? s.soundEnabled,
      pollFallbackEnabled: patch.pollFallbackEnabled ?? s.pollFallbackEnabled,
      dirty: true,
    })),

  setQueryTopLevel: (patch) => {
    if (patch.status !== undefined && isValidSaleMode(patch.status)) {
      saveSaleMode(patch.status);
    }
    set((s) => {
      const typeChanged =
        patch.typeName !== undefined && patch.typeName !== s.doc.typeName;
      const nextDisc =
        patch.typeDiscriminator !== undefined
          ? patch.typeDiscriminator
          : typeChanged
            ? null
            : s.doc.typeDiscriminator ?? null;
      return {
        doc: {
          ...s.doc,
          ...(patch.status !== undefined ? { status: patch.status } : {}),
          ...(patch.name !== undefined ? { name: patch.name } : {}),
          ...(patch.typeName !== undefined ? { typeName: patch.typeName } : {}),
          typeDiscriminator: nextDisc,
          ...(patch.term !== undefined ? { term: patch.term } : {}),
          ...(patch.sort !== undefined ? { sort: patch.sort } : {}),
        },
        searchResult: null,
        dirty: true,
      };
    });
  },

  setFilterValue: (groupId, fieldId, value) =>
    set((s) => {
      const nextFilters = { ...s.doc.filters };
      const existingGrp = nextFilters[groupId] ?? { disabled: false, filters: {} };
      const nextFields = { ...existingGrp.filters };
      if (isFilterValueEmpty(value)) {
        delete nextFields[fieldId];
      } else if (value) {
        nextFields[fieldId] = value;
      }
      if (Object.keys(nextFields).length === 0) {
        delete nextFilters[groupId];
      } else {
        nextFilters[groupId] = { ...existingGrp, filters: nextFields };
      }
      return {
        doc: { ...s.doc, filters: nextFilters },
        searchResult: null,
        dirty: true,
      };
    }),

  clearFilterGroup: (groupId) =>
    set((s) => {
      const nextFilters = { ...s.doc.filters };
      delete nextFilters[groupId];
      return {
        doc: { ...s.doc, filters: nextFilters },
        searchResult: null,
        dirty: true,
      };
    }),

  addStatGroup: (type) =>
    set((s) => {
      const isWeight = type === "weight" || type === "weight2";
      const nextGroup: ComplexStatGroup = {
        type,
        min: type === "count" ? 2 : isWeight ? 80 : null,
        max: null,
        disabled: false,
        filters: [
          {
            id: "",
            min: null,
            max: null,
            weight: isWeight ? 1 : null,
            disabled: false,
          },
        ],
      };
      return {
        doc: { ...s.doc, stats: [...s.doc.stats, nextGroup] },
        searchResult: null,
        dirty: true,
      };
    }),

  updateStatGroup: (index, patch) =>
    set((s) => ({
      doc: {
        ...s.doc,
        stats: s.doc.stats.map((g, i) => {
          if (i !== index) return g;
          const next = { ...g, ...patch };
          const switchedToWeight = patch.type === "weight" || patch.type === "weight2";
          if (switchedToWeight && (next.min === null || next.min === undefined)) {
            next.min = 80;
          }
          if (patch.type === "count" && (next.min === null || next.min === undefined)) {
            next.min = 2;
          }
          if (switchedToWeight) {
            next.filters = next.filters.map((r) => ({
              ...r,
              weight: r.weight !== null && r.weight !== undefined ? r.weight : 1,
            }));
          }
          return next;
        }),
      },
      searchResult: null,
      dirty: true,
    })),

  removeStatGroup: (index) =>
    set((s) => {
      const remaining = s.doc.stats.filter((_, i) => i !== index);
      return {
        doc: {
          ...s.doc,
          stats:
            remaining.length > 0
              ? remaining
              : [{ type: "and", min: null, max: null, disabled: false, filters: [] }],
        },
        searchResult: null,
        dirty: true,
      };
    }),

  addStatRow: (groupIndex, statId = "") =>
    set((s) => ({
      doc: {
        ...s.doc,
        stats: s.doc.stats.map((g, i) =>
          i === groupIndex
            ? {
                ...g,
                filters: [
                  ...g.filters,
                  {
                    id: statId,
                    min: null,
                    max: null,
                    weight: g.type === "weight" || g.type === "weight2" ? 1 : null,
                    disabled: false,
                  },
                ],
              }
            : g,
        ),
      },
      searchResult: null,
      dirty: true,
    })),

  updateStatRow: (groupIndex, rowIndex, patch) =>
    set((s) => ({
      doc: {
        ...s.doc,
        stats: s.doc.stats.map((g, i) => {
          if (i !== groupIndex) return g;
          const isWeight = g.type === "weight" || g.type === "weight2";
          const nextFilters = g.filters.map((r, ri) => {
            if (ri !== rowIndex) return r;
            // Atomically reset bounds, option & weight to 1 whenever stat ID changes to an unrelated stat
            if (patch.id !== undefined && patch.id !== r.id) {
              const nextMeta = patch.id ? s.statById[patch.id] : undefined;
              const canWeight =
                isWeight &&
                nextMeta?.valueCapability !== "presenceOnly" &&
                nextMeta?.valueCapability !== "optionOnly";
              return {
                ...r,
                ...patch,
                min: null,
                max: null,
                option: undefined,
                weight: canWeight ? 1 : null,
              };
            }
            return { ...r, ...patch };
          });
          // Atomically resolve active vs disabled conflicts on the exact same ID within a weighted group
          const updatedRow = nextFilters[rowIndex];
          if (isWeight && updatedRow && !updatedRow.disabled && updatedRow.id.trim()) {
            const targetId = updatedRow.id.trim();
            return {
              ...g,
              filters: nextFilters.map((r, ri) =>
                ri !== rowIndex && !r.disabled && r.id.trim() === targetId
                  ? { ...r, disabled: true }
                  : r,
              ),
            };
          }
          return { ...g, filters: nextFilters };
        }),
      },
      searchResult: null,
      dirty: true,
    })),

  applyFamilyTotalToGroup: (groupIndex, familyId, weight = 1) =>
    set((s) => {
      const target = s.doc.stats[groupIndex];
      if (!target) return s;
      try {
        const converted = convertOverlappingGroupToFamilyTotal(target, familyId, weight);
        return {
          doc: {
            ...s.doc,
            stats: s.doc.stats.map((g, i) => (i === groupIndex ? converted : g)),
          },
          searchResult: null,
          searchError: null,
          dirty: true,
        };
      } catch (err) {
        return {
          searchError: err instanceof Error ? err.message : String(err),
        };
      }
    }),

  deduplicateWeightedOverlap: (groupIndex, suffix) =>
    set((s) => ({
      doc: {
        ...s.doc,
        stats: s.doc.stats.map((g, i) =>
          i === groupIndex ? deduplicateWeightedGroupOverlaps(g, suffix) : g,
        ),
      },
      searchResult: null,
      searchError: null,
      dirty: true,
    })),

  removeStatRow: (groupIndex, rowIndex) =>
    set((s) => ({
      doc: {
        ...s.doc,
        stats: s.doc.stats.map((g, i) =>
          i === groupIndex
            ? {
                ...g,
                filters: g.filters.filter((_, ri) => ri !== rowIndex),
              }
            : g,
        ),
      },
      searchResult: null,
      dirty: true,
    })),

  loadFromTradeJson: async (rawJson, meta) => {
    let parsed: ComplexQueryDocument;
    let envLocale: ClientLocale | null = null;
    try {
      const unwrapped = unwrapLocalQueryEnvelope(rawJson);
      parsed = unwrapped.doc;
      if (!unwrapped.meta.legacyUnscoped) envLocale = unwrapped.meta.sourceLocale;
    } catch {
      parsed = await importRawTradeJson(rawJson);
    }
    const nextLocale: ClientLocale = meta?.sourceLocale ?? envLocale ?? "en";
    const derivedName =
      meta?.name?.trim() ||
      (parsed.name && parsed.typeName
        ? `${parsed.name} (${parsed.typeName})`
        : parsed.typeName || parsed.name || "Imported Trade Query");
    set({
      activeQueryId: null,
      queryName: derivedName,
      sourceLocale: nextLocale,
      doc: parsed,
      dirty: true,
      handoffNotice: meta?.sourceLabel
        ? `Loaded from ${meta.sourceLabel} — customize groups, add weights, or save for Live Search.`
        : "Imported raw PoE 2 Trade JSON into builder.",
      lastRelaxResult: null,
      docBeforeRelax: null,
      searchResult: null,
      searchError: null,
    });
    if (get().catalogLocale !== nextLocale) {
      void get().loadCatalog(false, nextLocale);
    }
  },

  exportActiveJson: async () => {
    return exportRawTradeJson(get().doc);
  },

  clearHandoffNotice: () => set({ handoffNotice: null }),

  syncPreferredSaleMode: (mode) =>
    set((s) => {
      if (s.activeQueryId !== null || s.dirty) return s;
      return {
        doc: { ...s.doc, status: mode },
      };
    }),

  runSearch: async (league) => {
    const { doc, activeQueryId, sourceLocale, statById } = get();
    set({ searching: true, searchError: null });
    try {
      validateComplexQueryDocumentLocal(doc, statById);
      const resp = await executeComplexQuery({
        league,
        query: doc,
        savedQueryId: activeQueryId,
        sourceLocale,
      });
      set({
        searchResult: resp,
        searchError: null,
      });
    } catch (err) {
      set({
        searchError: sanitizeUserError(err, "Trade search failed."),
      });
    } finally {
      set({ searching: false });
    }
  },

  applyAutoRelax: async (league, autoRun = true) => {
    const { doc, autoRelaxPct } = get();
    const res = await previewAutoRelax(doc, autoRelaxPct);
    if (res.changes.length > 0) {
      set({
        docBeforeRelax: JSON.parse(JSON.stringify(doc)) as ComplexQueryDocument,
        doc: res.relaxedQuery,
        lastRelaxResult: res,
        dirty: true,
      });
      if (autoRun) {
        // Guard against firing auto-relax bursts into a tight rate-limit window
        const waitSecs = await getTradeRateLimitWait("trade2:search");
        if (waitSecs > 4) {
          set({
            searchError: `Filters relaxed — PoE Trade busy, ready in ${waitSecs}s. Click Search to retry.`,
          });
        } else {
          await get().runSearch(league);
        }
      }
    } else {
      set({ lastRelaxResult: res });
    }
    return res;
  },

  undoAutoRelax: () =>
    set((s) => {
      if (!s.docBeforeRelax) return s;
      return {
        doc: s.docBeforeRelax,
        docBeforeRelax: null,
        lastRelaxResult: null,
        dirty: true,
      };
    }),

  startLiveForActive: async (league) => {
    set({ liveError: null });
    try {
      let queryId = get().activeQueryId;
      // Guardrail #2: auto-save unsaved drafts (or dirty edits) before starting live search
      // so `saved_queries.id` is always non-null and `UNIQUE(query_id, item_id)` deduplicates cleanly.
      if (!queryId || get().dirty) {
        const saved = await get().saveActiveQuery(league, false);
        queryId = saved.id;
      }
      const st = await startLiveSearch(queryId);
      set((s) => ({
        liveStatuses: { ...s.liveStatuses, [st.queryId]: st },
        savedQueries: s.savedQueries.map((q) =>
          q.id === st.queryId ? { ...q, liveEnabled: true } : q,
        ),
      }));
    } catch (err) {
      set({ liveError: sanitizeUserError(err, "Failed to start Live Search.") });
    }
  },

  toggleLiveForSaved: async (queryId) => {
    set({ liveError: null });
    const cur = get().liveStatuses[queryId];
    const isRunning =
      cur &&
      ["connecting", "connected", "reconnecting", "polling", "rate_limited"].includes(cur.status);
    try {
      if (isRunning) {
        await get().stopLive(queryId);
      } else {
        const st = await startLiveSearch(queryId);
        set((s) => ({
          liveStatuses: { ...s.liveStatuses, [st.queryId]: st },
          savedQueries: s.savedQueries.map((q) =>
            q.id === st.queryId ? { ...q, liveEnabled: true } : q,
          ),
        }));
      }
    } catch (err) {
      set({ liveError: sanitizeUserError(err, "Failed to start Live Search.") });
    }
  },

  stopLive: async (queryId) => {
    try {
      const st = await stopLiveSearch(queryId);
      set((s) => ({
        liveStatuses: st
          ? { ...s.liveStatuses, [queryId]: st }
          : s.liveStatuses,
        savedQueries: s.savedQueries.map((q) =>
          q.id === queryId ? { ...q, liveEnabled: false } : q,
        ),
      }));
    } catch (err) {
      set({ liveError: sanitizeUserError(err, "Failed to stop Live Search.") });
    }
  },

  stopAllLive: async () => {
    try {
      await stopAllLiveSearches();
      set((s) => {
        const next: Record<number, LiveSearchSubscriptionState> = {};
        for (const [k, v] of Object.entries(s.liveStatuses)) {
          next[Number(k)] = {
            ...v,
            status: "stopped",
            statusCodeLabel: "STOPPED",
            message: null,
          };
        }
        return { liveStatuses: next };
      });
    } catch (err) {
      set({ liveError: sanitizeUserError(err, "Failed to stop Live Searches.") });
    }
  },

  togglePollFallback: async (queryId, enabled, startNow = false) => {
    set({ liveError: null });
    try {
      const updated = await setLivePollFallback(queryId, enabled, startNow);
      const statuses = await getLiveSearchStatuses();
      const map: Record<number, LiveSearchSubscriptionState> = { ...get().liveStatuses };
      for (const st of statuses) map[st.queryId] = st;
      set((s) => ({
        savedQueries: s.savedQueries.map((q) => (q.id === queryId ? updated : q)),
        pollFallbackEnabled:
          s.activeQueryId === queryId ? updated.pollFallbackEnabled : s.pollFallbackEnabled,
        liveStatuses: map,
      }));
    } catch (err) {
      set({ liveError: sanitizeUserError(err, "Failed to update Auto-Check mode.") });
    }
  },

  resumeEnabledLive: async (league) => {
    set({ liveError: null });
    try {
      const started = await resumeEnabledLiveSearches(league);
      set((s) => {
        const next = { ...s.liveStatuses };
        for (const st of started) next[st.queryId] = st;
        return { liveStatuses: next };
      });
    } catch (err) {
      set({ liveError: sanitizeUserError(err, "Failed to resume Live Searches.") });
    }
  },

  onLiveStatusEvent: (status) =>
    set((s) => ({
      liveStatuses: { ...s.liveStatuses, [status.queryId]: status },
    })),

  onLiveAlertEvent: (alert) => {
    const { alertsMuted, savedQueries } = get();
    const qRec = alert.queryId ? savedQueries.find((q) => q.id === alert.queryId) : null;
    const shouldChime = !alertsMuted && (qRec ? qRec.soundEnabled : true);
    if (shouldChime) {
      playLiveAlertChime();
    }
    set((s) => {
      if (s.alerts.some((a) => a.id === alert.id || (a.queryId === alert.queryId && a.itemId === alert.itemId))) {
        return s;
      }
      return {
        alerts: [alert, ...s.alerts].slice(0, 500),
      };
    });
  },

  toggleAlertsMuted: () => set((s) => ({ alertsMuted: !s.alertsMuted })),

  markAlertsSeen: async (alertId, league) => {
    try {
      await markLiveAlertsSeen(alertId, league);
      set((s) => ({
        alerts: s.alerts.map((a) => {
          if (alertId !== undefined) return a.id === alertId ? { ...a, seen: true } : a;
          if (league) return a.league === league ? { ...a, seen: true } : a;
          return { ...a, seen: true };
        }),
      }));
    } catch {
      // ignore transient alert mark error
    }
  },

  removeAlert: async (alertId) => {
    try {
      await deleteLiveAlert(alertId);
      set((s) => ({
        alerts: s.alerts.filter((a) => a.id !== alertId),
      }));
    } catch {
      // ignore transient alert delete error
    }
  },

  clearAlerts: async (league) => {
    try {
      await clearLiveAlerts(league);
      set((s) => ({
        alerts: league ? s.alerts.filter((a) => a.league !== league) : [],
      }));
    } catch {
      // ignore transient alert clear error
    }
  },

  clearLiveError: () => set({ liveError: null }),
}));
