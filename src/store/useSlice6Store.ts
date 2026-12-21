import { create } from "zustand";
import {
  clearObsPassword,
  compileWaystoneRegex,
  createEmptyWaystoneSelection,
  deleteWaystonePreset,
  fetchCheatSheetsData,
  getObsStatus,
  getWaystoneCatalog,
  listWaystonePresets,
  normalizeWaystoneSelection,
  parseWaystoneBoundInput,
  renameWaystonePreset,
  saveObsPassword,
  saveWaystonePreset,
  selectionToBoundDrafts,
  testObsConnection,
} from "@/lib/slice6";
import type { WaystoneBoundKey } from "@/lib/waystoneRegex";
import type {
  CheatSheetsPayload,
  CompiledWaystoneRegex,
  ObsRuntimeStatus,
  ObsTestResult,
  WaystoneCatalog,
  WaystoneRegexPresetRecord,
  WaystoneRegexSelection,
  WaystoneRegexSelectionInput,
} from "@/types/app";

export interface WaystoneBoundMeta {
  field: string;
  label: string;
  domainMin: number;
  domainMax: number;
}

export const WAYSTONE_BOUND_META: Record<WaystoneBoundKey, WaystoneBoundMeta> = {
  minTier: { field: "tierMin", label: "Waystone Tier Min", domainMin: 1, domainMax: 16 },
  maxTier: { field: "tierMax", label: "Waystone Tier Max", domainMin: 1, domainMax: 16 },
  minRevives: { field: "revivesMin", label: "Revives Available Min", domainMin: 0, domainMax: 6 },
  maxRevives: { field: "revivesMax", label: "Revives Available Max", domainMin: 0, domainMax: 6 },
  minIir: { field: "iirMin", label: "Item Rarity Min", domainMin: 0, domainMax: 999 },
  maxIir: { field: "iirMax", label: "Item Rarity Max", domainMin: 0, domainMax: 999 },
  minPackSize: { field: "packSizeMin", label: "Pack Size Min", domainMin: 0, domainMax: 999 },
  maxPackSize: { field: "packSizeMax", label: "Pack Size Max", domainMin: 0, domainMax: 999 },
  minMonsterRarity: { field: "monsterRarityMin", label: "Monster Rarity Min", domainMin: 0, domainMax: 999 },
  maxMonsterRarity: { field: "monsterRarityMax", label: "Monster Rarity Max", domainMin: 0, domainMax: 999 },
  minMonsterEffectiveness: {
    field: "monsterEffectivenessMin",
    label: "Monster Effectiveness Min",
    domainMin: 0,
    domainMax: 999,
  },
  maxMonsterEffectiveness: {
    field: "monsterEffectivenessMax",
    label: "Monster Effectiveness Max",
    domainMin: 0,
    domainMax: 999,
  },
  minWaystoneChance: { field: "waystoneChanceMin", label: "Waystone Drop Chance Min", domainMin: 0, domainMax: 999 },
  maxWaystoneChance: { field: "waystoneChanceMax", label: "Waystone Drop Chance Max", domainMin: 0, domainMax: 999 },
};

const EMPTY_SELECTION = createEmptyWaystoneSelection();

interface Slice6StoreState {
  // Waystone Regex Builder
  catalog: WaystoneCatalog | null;
  selection: WaystoneRegexSelection;
  boundDrafts: Record<WaystoneBoundKey, string>;
  draftErrors: Record<string, string>;
  compiled: CompiledWaystoneRegex | null;
  compileRevision: number;
  compiling: boolean;
  compileError: string | null;
  gameLanguage: string;
  presets: WaystoneRegexPresetRecord[];
  activePresetId: number | null;
  waystoneLoading: boolean;

  // Cheat Sheets
  cheatSheets: CheatSheetsPayload | null;
  cheatSheetsLoading: boolean;

  // OBS WebSocket v5
  obsStatus: ObsRuntimeStatus | null;
  obsTesting: boolean;
  obsLastTest: ObsTestResult | null;

  // Actions
  hydrateWaystone: (gameLanguage?: string) => Promise<void>;
  recompileForLocale: (gameLanguage: string) => Promise<void>;
  toggleAvoidMod: (modId: string) => Promise<void>;
  toggleWantMod: (modId: string) => Promise<void>;
  batchAvoidMods: (modIds: string[], selectAll: boolean) => Promise<void>;
  setBoundDraft: (key: WaystoneBoundKey, raw: string) => Promise<void>;
  clearPropertyPair: (minKey: WaystoneBoundKey, maxKey: WaystoneBoundKey) => Promise<void>;
  clearAllProperties: () => Promise<void>;
  updateSelection: (patch: WaystoneRegexSelectionInput) => Promise<void>;
  clearSelection: () => Promise<void>;
  applyStarterPreset: (starterId: string) => Promise<void>;
  loadSavedPreset: (preset: WaystoneRegexPresetRecord) => Promise<void>;
  saveCurrentAsPreset: (name: string, overwriteId?: number | null) => Promise<WaystoneRegexPresetRecord>;
  renamePreset: (id: number, newName: string) => Promise<void>;
  removePreset: (id: number) => Promise<void>;

  hydrateCheatSheets: () => Promise<void>;

  hydrateObs: (fallback?: { enabled: boolean; host: string; port: number; cooldownSecs: number }) => Promise<void>;
  setObsStatusDirect: (status: ObsRuntimeStatus) => void;
  saveObsSecret: (password: string) => Promise<void>;
  clearObsSecret: () => Promise<void>;
  runObsTest: (params: { host?: string; port?: number; password?: string }) => Promise<ObsTestResult>;
}

export const useSlice6Store = create<Slice6StoreState>((set, get) => {
  const runCompile = async (
    nextSelection: WaystoneRegexSelection,
    nextDrafts: Record<WaystoneBoundKey, string>,
    nextDraftErrors: Record<string, string>,
    extraState: Partial<Slice6StoreState> = {},
  ) => {
    const rev = get().compileRevision + 1;
    const lang = extraState.gameLanguage ?? get().gameLanguage;
    const hasDraftErrors = Object.keys(nextDraftErrors).length > 0;

    // Immediately invalidate previous compiled output so stale output can NEVER be copied!
    set({
      ...extraState,
      selection: nextSelection,
      boundDrafts: nextDrafts,
      draftErrors: nextDraftErrors,
      compileRevision: rev,
      compiled: null,
      compileError: null,
      compiling: !hasDraftErrors,
    });

    if (hasDraftErrors) {
      return;
    }

    try {
      const compiled = await compileWaystoneRegex(nextSelection, lang);
      if (get().compileRevision !== rev) {
        return; // Discard stale out-of-order compile result
      }
      set({ compiled, compiling: false, compileError: null });
    } catch (err) {
      if (get().compileRevision !== rev) {
        return;
      }
      set({
        compiled: null,
        compiling: false,
        compileError: err instanceof Error ? err.message : String(err),
      });
    }
  };

  return {
    catalog: null,
    selection: { ...EMPTY_SELECTION },
    boundDrafts: selectionToBoundDrafts(EMPTY_SELECTION),
    draftErrors: {},
    compiled: null,
    compileRevision: 0,
    compiling: false,
    compileError: null,
    gameLanguage: "auto",
    presets: [],
    activePresetId: null,
    waystoneLoading: false,

    cheatSheets: null,
    cheatSheetsLoading: false,

    obsStatus: null,
    obsTesting: false,
    obsLastTest: null,

    hydrateWaystone: async (gameLanguage) => {
      const lang = gameLanguage ?? get().gameLanguage;
      const rev = get().compileRevision + 1;
      set({
        waystoneLoading: true,
        gameLanguage: lang,
        compileRevision: rev,
        compiled: null,
        compiling: true,
        compileError: null,
      });
      try {
        const [catalog, presets] = await Promise.all([
          getWaystoneCatalog(),
          listWaystonePresets(lang),
        ]);
        if (get().compileRevision !== rev) {
          set({ catalog, presets, waystoneLoading: false });
          return;
        }
        const hasDraftErrors = Object.keys(get().draftErrors).length > 0;
        if (hasDraftErrors) {
          set({ catalog, presets, waystoneLoading: false, compiling: false, compiled: null });
          return;
        }
        const compiled = await compileWaystoneRegex(get().selection, lang);
        if (get().compileRevision !== rev) {
          set({ catalog, presets, waystoneLoading: false });
          return;
        }
        set({ catalog, presets, compiled, waystoneLoading: false, compiling: false });
      } catch (err) {
        if (get().compileRevision === rev) {
          set({
            waystoneLoading: false,
            compiling: false,
            compileError: err instanceof Error ? err.message : String(err),
          });
        } else {
          set({ waystoneLoading: false });
        }
      }
    },

    recompileForLocale: async (gameLanguage) => {
      const st = get();
      const presets = await listWaystonePresets(gameLanguage).catch(() => st.presets);
      await runCompile(st.selection, st.boundDrafts, st.draftErrors, {
        gameLanguage,
        presets,
      });
    },

    toggleAvoidMod: async (modId) => {
      const st = get();
      const cur = st.selection;
      const exists = cur.avoidModIds.includes(modId);
      const nextSel: WaystoneRegexSelection = {
        ...cur,
        avoidModIds: exists
          ? cur.avoidModIds.filter((id) => id !== modId)
          : [...cur.avoidModIds, modId],
        wantModIds: cur.wantModIds.filter((id) => id !== modId),
      };
      await runCompile(nextSel, st.boundDrafts, st.draftErrors);
    },

    toggleWantMod: async (modId) => {
      const st = get();
      const cur = st.selection;
      const exists = cur.wantModIds.includes(modId);
      const nextSel: WaystoneRegexSelection = {
        ...cur,
        wantModIds: exists
          ? cur.wantModIds.filter((id) => id !== modId)
          : [...cur.wantModIds, modId],
        avoidModIds: cur.avoidModIds.filter((id) => id !== modId),
      };
      await runCompile(nextSel, st.boundDrafts, st.draftErrors);
    },

    batchAvoidMods: async (modIds, selectAll) => {
      if (modIds.length === 0) return;
      const st = get();
      const cur = st.selection;
      const avoidSet = new Set(cur.avoidModIds);
      let nextWant = cur.wantModIds;
      if (selectAll) {
        const added = new Set(modIds);
        for (const id of modIds) avoidSet.add(id);
        nextWant = cur.wantModIds.filter((id) => !added.has(id));
      } else {
        for (const id of modIds) avoidSet.delete(id);
      }
      const nextSel: WaystoneRegexSelection = {
        ...cur,
        avoidModIds: Array.from(avoidSet),
        wantModIds: nextWant,
      };
      await runCompile(nextSel, st.boundDrafts, st.draftErrors);
    },

    setBoundDraft: async (key, raw) => {
      const st = get();
      const meta = WAYSTONE_BOUND_META[key];
      const nextDrafts = { ...st.boundDrafts, [key]: raw };
      const nextDraftErrors = { ...st.draftErrors };
      const parsed = parseWaystoneBoundInput(raw, meta.domainMin, meta.domainMax, meta.label);
      const nextSel: WaystoneRegexSelection = { ...st.selection };

      if (parsed.ok) {
        delete nextDraftErrors[key];
        nextSel[key] = parsed.value;
      } else {
        nextDraftErrors[key] = parsed.error;
      }
      await runCompile(nextSel, nextDrafts, nextDraftErrors);
    },

    clearPropertyPair: async (minKey, maxKey) => {
      const st = get();
      const nextDrafts = { ...st.boundDrafts, [minKey]: "", [maxKey]: "" };
      const nextDraftErrors = { ...st.draftErrors };
      delete nextDraftErrors[minKey];
      delete nextDraftErrors[maxKey];
      const nextSel: WaystoneRegexSelection = {
        ...st.selection,
        [minKey]: null,
        [maxKey]: null,
      };
      await runCompile(nextSel, nextDrafts, nextDraftErrors);
    },

    clearAllProperties: async () => {
      const st = get();
      const empty = createEmptyWaystoneSelection();
      const nextSel: WaystoneRegexSelection = {
        ...st.selection,
        minTier: null,
        maxTier: null,
        minRevives: null,
        maxRevives: null,
        minIir: null,
        maxIir: null,
        minPackSize: null,
        maxPackSize: null,
        minMonsterRarity: null,
        maxMonsterRarity: null,
        minMonsterEffectiveness: null,
        maxMonsterEffectiveness: null,
        minWaystoneChance: null,
        maxWaystoneChance: null,
      };
      await runCompile(nextSel, selectionToBoundDrafts(empty), {});
    },

    updateSelection: async (patch) => {
      const st = get();
      const nextSel = normalizeWaystoneSelection({
        ...st.selection,
        ...patch,
      });
      const nextDrafts = { ...st.boundDrafts };
      const nextDraftErrors = { ...st.draftErrors };
      for (const k of Object.keys(WAYSTONE_BOUND_META) as WaystoneBoundKey[]) {
        if (Object.prototype.hasOwnProperty.call(patch, k)) {
          const val = nextSel[k];
          nextDrafts[k] = val === null ? "" : String(val);
          delete nextDraftErrors[k];
        }
      }
      await runCompile(nextSel, nextDrafts, nextDraftErrors);
    },

    clearSelection: async () => {
      const nextSel = createEmptyWaystoneSelection();
      await runCompile(nextSel, selectionToBoundDrafts(nextSel), {}, { activePresetId: null });
    },

    applyStarterPreset: async (starterId) => {
      const starter = get().catalog?.starterPresets.find((s) => s.id === starterId);
      if (!starter) return;
      const nextSel = normalizeWaystoneSelection({
        ...starter,
        avoidModIds: [...starter.avoidModIds],
        wantModIds: [...starter.wantModIds],
        customInclude: "",
        customExclude: "",
      });
      await runCompile(nextSel, selectionToBoundDrafts(nextSel), {}, { activePresetId: null });
    },

    loadSavedPreset: async (preset) => {
      const nextSel = normalizeWaystoneSelection({
        ...preset,
        avoidModIds: [...preset.avoidModIds],
        wantModIds: [...preset.wantModIds],
      });
      await runCompile(nextSel, selectionToBoundDrafts(nextSel), {}, { activePresetId: preset.id });
    },

    saveCurrentAsPreset: async (name, overwriteId = null) => {
      const st = get();
      if (st.compiling) {
        throw new Error("Wait for the search filter to finish updating before saving.");
      }
      const firstDraftErr = Object.values(st.draftErrors)[0];
      if (firstDraftErr) {
        throw new Error(firstDraftErr);
      }
      if (st.compileError) {
        throw new Error(st.compileError);
      }
      if (!st.compiled) {
        throw new Error("Fix filter errors before saving this preset.");
      }
      if (st.compiled.errors.length > 0) {
        throw new Error(st.compiled.errors[0].message);
      }
      if (st.compiled.exceedsLimit || st.compiled.exceedsUtf16Limit) {
        throw new Error(
          st.compiled.warning ??
            `Search exceeds PoE 2's ${st.compiled.maxChars}-character limit and cannot be saved.`,
        );
      }
      const saved = await saveWaystonePreset(
        {
          id: overwriteId,
          name: name.trim(),
          ...st.selection,
          generatedRegex: "",
          charCount: 0,
        },
        st.gameLanguage,
      );
      const presets = await listWaystonePresets(st.gameLanguage);
      set({ presets, activePresetId: saved.id });
      return saved;
    },

    renamePreset: async (id, newName) => {
      const lang = get().gameLanguage;
      await renameWaystonePreset(id, newName, lang);
      const presets = await listWaystonePresets(lang);
      set({ presets });
    },

    removePreset: async (id) => {
      const lang = get().gameLanguage;
      await deleteWaystonePreset(id);
      const presets = await listWaystonePresets(lang);
      set((s) => ({
        presets,
        activePresetId: s.activePresetId === id ? null : s.activePresetId,
      }));
    },

    hydrateCheatSheets: async () => {
      if (get().cheatSheets) return;
      set({ cheatSheetsLoading: true });
      try {
        const payload = await fetchCheatSheetsData();
        set({ cheatSheets: payload, cheatSheetsLoading: false });
      } catch {
        set({ cheatSheetsLoading: false });
      }
    },

    hydrateObs: async (fallback) => {
      try {
        const status = await getObsStatus(fallback);
        set({ obsStatus: status });
      } catch {
        // ignore
      }
    },

    setObsStatusDirect: (status) => set({ obsStatus: status }),

    saveObsSecret: async (password) => {
      const status = await saveObsPassword(password);
      set({ obsStatus: status });
    },

    clearObsSecret: async () => {
      const status = await clearObsPassword();
      set({ obsStatus: status });
    },

    runObsTest: async (params) => {
      set({ obsTesting: true });
      try {
        const res = await testObsConnection(params);
        const status = await getObsStatus();
        set({
          obsTesting: false,
          obsLastTest: res,
          obsStatus: {
            ...status,
            state: res.state,
            obsVersion: res.obsVersion ?? status.obsVersion,
            replayBufferActive: res.replayBufferActive ?? status.replayBufferActive,
            lastMessage: res.message,
          },
        });
        return res;
      } catch (err) {
        const res: ObsTestResult = {
          ok: false,
          state: "error",
          obsVersion: null,
          replayBufferActive: null,
          replaySaved: false,
          message: err instanceof Error ? err.message : String(err),
        };
        set({ obsTesting: false, obsLastTest: res });
        return res;
      }
    },
  };
});
