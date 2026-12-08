import { create } from "zustand";
import {
  clearObsPassword,
  compileWaystoneRegex,
  deleteWaystonePreset,
  fetchCheatSheetsData,
  getObsStatus,
  getWaystoneCatalog,
  listWaystonePresets,
  renameWaystonePreset,
  saveObsPassword,
  saveWaystonePreset,
  testObsConnection,
} from "@/lib/slice6";
import type {
  CheatSheetsPayload,
  CompiledWaystoneRegex,
  ObsRuntimeStatus,
  ObsTestResult,
  WaystoneCatalog,
  WaystoneRegexPresetRecord,
  WaystoneRegexSelection,
} from "@/types/app";

const EMPTY_SELECTION: WaystoneRegexSelection = {
  avoidModIds: [],
  wantModIds: [],
  customInclude: "",
  customExclude: "",
  minIir: null,
  minPackSize: null,
  minWaystoneChance: null,
};

interface Slice6StoreState {
  // Waystone Regex Builder
  catalog: WaystoneCatalog | null;
  selection: WaystoneRegexSelection;
  compiled: CompiledWaystoneRegex | null;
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
  hydrateWaystone: () => Promise<void>;
  toggleAvoidMod: (modId: string) => Promise<void>;
  toggleWantMod: (modId: string) => Promise<void>;
  updateSelection: (patch: Partial<WaystoneRegexSelection>) => Promise<void>;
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

export const useSlice6Store = create<Slice6StoreState>((set, get) => ({
  catalog: null,
  selection: { ...EMPTY_SELECTION },
  compiled: null,
  presets: [],
  activePresetId: null,
  waystoneLoading: false,

  cheatSheets: null,
  cheatSheetsLoading: false,

  obsStatus: null,
  obsTesting: false,
  obsLastTest: null,

  hydrateWaystone: async () => {
    set({ waystoneLoading: true });
    try {
      const [catalog, presets] = await Promise.all([
        getWaystoneCatalog(),
        listWaystonePresets(),
      ]);
      const compiled = await compileWaystoneRegex(get().selection);
      set({ catalog, presets, compiled, waystoneLoading: false });
    } catch {
      set({ waystoneLoading: false });
    }
  },

  toggleAvoidMod: async (modId) => {
    const cur = get().selection;
    const exists = cur.avoidModIds.includes(modId);
    const nextSel: WaystoneRegexSelection = {
      ...cur,
      avoidModIds: exists
        ? cur.avoidModIds.filter((id) => id !== modId)
        : [...cur.avoidModIds, modId],
      wantModIds: cur.wantModIds.filter((id) => id !== modId),
    };
    set({ selection: nextSel });
    const compiled = await compileWaystoneRegex(nextSel);
    set({ compiled });
  },

  toggleWantMod: async (modId) => {
    const cur = get().selection;
    const exists = cur.wantModIds.includes(modId);
    const nextSel: WaystoneRegexSelection = {
      ...cur,
      wantModIds: exists
        ? cur.wantModIds.filter((id) => id !== modId)
        : [...cur.wantModIds, modId],
      avoidModIds: cur.avoidModIds.filter((id) => id !== modId),
    };
    set({ selection: nextSel });
    const compiled = await compileWaystoneRegex(nextSel);
    set({ compiled });
  },

  updateSelection: async (patch) => {
    const nextSel: WaystoneRegexSelection = {
      ...get().selection,
      ...patch,
    };
    set({ selection: nextSel });
    const compiled = await compileWaystoneRegex(nextSel);
    set({ compiled });
  },

  clearSelection: async () => {
    const nextSel = { ...EMPTY_SELECTION };
    set({ selection: nextSel, activePresetId: null });
    const compiled = await compileWaystoneRegex(nextSel);
    set({ compiled });
  },

  applyStarterPreset: async (starterId) => {
    const starter = get().catalog?.starterPresets.find((s) => s.id === starterId);
    if (!starter) return;
    const nextSel: WaystoneRegexSelection = {
      avoidModIds: [...starter.avoidModIds],
      wantModIds: [...starter.wantModIds],
      customInclude: "",
      customExclude: "",
      minIir: starter.minIir,
      minPackSize: starter.minPackSize,
      minWaystoneChance: starter.minWaystoneChance,
    };
    set({ selection: nextSel, activePresetId: null });
    const compiled = await compileWaystoneRegex(nextSel);
    set({ compiled });
  },

  loadSavedPreset: async (preset) => {
    const nextSel: WaystoneRegexSelection = {
      avoidModIds: [...preset.avoidModIds],
      wantModIds: [...preset.wantModIds],
      customInclude: preset.customInclude,
      customExclude: preset.customExclude,
      minIir: preset.minIir,
      minPackSize: preset.minPackSize,
      minWaystoneChance: preset.minWaystoneChance,
    };
    set({ selection: nextSel, activePresetId: preset.id });
    const compiled = await compileWaystoneRegex(nextSel);
    set({ compiled });
  },

  saveCurrentAsPreset: async (name, overwriteId = null) => {
    const { selection, compiled } = get();
    const saved = await saveWaystonePreset({
      id: overwriteId,
      name: name.trim(),
      avoidModIds: selection.avoidModIds,
      wantModIds: selection.wantModIds,
      customInclude: selection.customInclude,
      customExclude: selection.customExclude,
      minIir: selection.minIir,
      minPackSize: selection.minPackSize,
      minWaystoneChance: selection.minWaystoneChance,
      generatedRegex: compiled?.regex ?? "",
      charCount: compiled?.charCount ?? 0,
    });
    const presets = await listWaystonePresets();
    set({ presets, activePresetId: saved.id });
    return saved;
  },

  renamePreset: async (id, newName) => {
    await renameWaystonePreset(id, newName);
    const presets = await listWaystonePresets();
    set({ presets });
  },

  removePreset: async (id) => {
    await deleteWaystonePreset(id);
    const presets = await listWaystonePresets();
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
}));
