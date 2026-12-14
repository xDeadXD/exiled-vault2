import { create } from "zustand";
import {
  defaultStashSetup,
  deleteStashClipboardItem,
  deleteStashSnapshot,
  fetchStashOverlayPayload,
  fetchStashSessionDelta,
  fetchStashSetup,
  fetchStashSnapshotDetail,
  listStashClipboardItems,
  listStashSnapshots,
  resetStashLayoutOverrides,
  resetStashTabMicroOffset,
  saveStashLayoutOverride,
  saveStashOverlayCalibration,
  saveStashSetup,
  saveStashTabMicroOffset,
  scanStashClipboardItem,
  setActiveStashOverlayTab,
  setStashCalibrationMode,
  setStashOverlayDisplayOptions,
  setStashOverlayVisible,
  setStashSessionBaseline,
  syncStashNow,
} from "@/lib/stash";
import { extractErrorMessage } from "@/store/useAuthStore";
import type {
  StashClipboardItemRecord,
  StashLayoutOverride,
  StashOverlayCalibration,
  StashOverlayCurrencyMode,
  StashOverlayPayload,
  StashOverlayPriceBasis,
  StashPresetName,
  StashSessionDelta,
  StashSetupConfig,
  StashSnapshotDetail,
  StashSnapshotSummary,
  StashSyncProgress,
  StashTabMicroOffset,
} from "@/types/app";

interface StashStoreState {
  setup: StashSetupConfig;
  snapshots: StashSnapshotSummary[];
  activeSnapshot: StashSnapshotDetail | null;
  sessionDelta: StashSessionDelta | null;
  clipboardItems: StashClipboardItemRecord[];
  overlayPayload: StashOverlayPayload | null;
  syncProgress: StashSyncProgress | null;
  loading: boolean;
  syncing: boolean;
  error: string | null;
  toast: string | null;

  // In-app overlay/calibration preview toggle (for Vite browser QA & desktop non-game preview)
  inAppOverlayPreview: boolean;
  inAppCalibrationMode: boolean;

  loadLeague: (league: string) => Promise<void>;
  saveSetup: (config: StashSetupConfig) => Promise<StashSetupConfig>;
  setPreset: (league: string, presetName: StashPresetName) => Promise<void>;
  toggleTabExcluded: (league: string, tabName: string) => Promise<void>;
  syncNow: (league: string, markAsBaseline?: boolean) => Promise<StashSnapshotDetail | null>;
  selectSnapshot: (snapshotId: number) => Promise<void>;
  deleteSnapshot: (league: string, snapshotId: number) => Promise<void>;
  setSessionBaseline: (league: string, snapshotId: number) => Promise<void>;
  scanClipboard: (
    league: string,
    tabName?: string,
    rawText?: string,
  ) => Promise<StashClipboardItemRecord>;
  deleteClipboardItem: (league: string, id: number) => Promise<void>;
  setOverlayVisible: (visible: boolean, league: string) => Promise<void>;
  setCalibrationMode: (enabled: boolean, league: string) => Promise<void>;
  saveCalibration: (league: string, cal: StashOverlayCalibration) => Promise<void>;
  setActiveOverlayTab: (league: string, tabName: string, subTab?: string | null) => Promise<void>;
  cycleOverlayTabLocal: (league: string, delta: number) => Promise<void>;
  cycleOverlaySubTabLocal: (league: string) => Promise<void>;
  setOverlayDisplayOptions: (
    league: string,
    opts: {
      currencyMode?: StashOverlayCurrencyMode;
      priceBasis?: StashOverlayPriceBasis;
      autoDetect?: boolean;
    },
  ) => Promise<void>;
  saveLayoutOverride: (league: string, rec: StashLayoutOverride) => Promise<void>;
  resetLayoutOverrides: (league: string, tabKey: string) => Promise<void>;
  saveTabMicroOffset: (league: string, offset: StashTabMicroOffset) => Promise<void>;
  resetTabMicroOffset: (league: string, resolutionKey: string, tabKey: string) => Promise<void>;
  refreshOverlayPayload: (league: string) => Promise<void>;
  setActiveSnapshotDirect: (detail: StashSnapshotDetail) => void;
  setOverlayPayloadDirect: (payload: StashOverlayPayload) => void;
  setSyncProgressDirect: (prog: StashSyncProgress | null) => void;
  setInAppOverlayPreview: (visible: boolean, calibrationMode?: boolean) => void;
  setToast: (msg: string | null) => void;
  clearError: () => void;
}

export const useStashStore = create<StashStoreState>((set, get) => ({
  setup: defaultStashSetup("Forbidden Rites"),
  snapshots: [],
  activeSnapshot: null,
  sessionDelta: null,
  clipboardItems: [],
  overlayPayload: null,
  syncProgress: null,
  loading: false,
  syncing: false,
  error: null,
  toast: null,

  inAppOverlayPreview: false,
  inAppCalibrationMode: false,

  loadLeague: async (league) => {
    set({ loading: true, error: null });
    try {
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const [setup, snapshots, sessionDelta, clipboardItems, overlayPayload] = await Promise.all([
        fetchStashSetup(league),
        listStashSnapshots(league, 60),
        fetchStashSessionDelta(league),
        listStashClipboardItems(league),
        fetchStashOverlayPayload(league, curTab, curSub),
      ]);

      let activeSnapshot: StashSnapshotDetail | null = null;
      if (snapshots[0]) {
        activeSnapshot = await fetchStashSnapshotDetail(snapshots[0].id).catch(() => null);
      }

      set({
        setup,
        snapshots,
        activeSnapshot,
        sessionDelta,
        clipboardItems,
        overlayPayload,
        loading: false,
      });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to load Stash Tracker data."),
      });
    }
  },

  saveSetup: async (config) => {
    try {
      const saved = await saveStashSetup(config);
      set({ setup: saved });
      // Instant SQLite recalculation across snapshots, active snapshot, Home Stash card & Overlay (0 GGG calls!)
      const activeId = get().activeSnapshot?.summary.id;
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const [snapshots, sessionDelta, overlayPayload, activeSnapshot] = await Promise.all([
        listStashSnapshots(saved.league, 60).catch(() => get().snapshots),
        fetchStashSessionDelta(saved.league).catch(() => get().sessionDelta),
        fetchStashOverlayPayload(saved.league, curTab, curSub).catch(() => get().overlayPayload),
        activeId
          ? fetchStashSnapshotDetail(activeId).catch(() => get().activeSnapshot)
          : Promise.resolve(get().activeSnapshot),
      ]);
      set({
        snapshots,
        sessionDelta,
        overlayPayload,
        activeSnapshot,
      });
      return saved;
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to save Stash Tracker setup.") });
      return get().setup;
    }
  },

  setPreset: async (league, presetName) => {
    const cur = get().setup;
    await get().saveSetup({ ...cur, league, presetName });
  },

  toggleTabExcluded: async (league, tabName) => {
    const cur = get().setup;
    const lower = tabName.trim().toLowerCase();
    const isExcluded = cur.excludedTabs.some((t) => t.trim().toLowerCase() === lower);
    const nextExcluded = isExcluded
      ? cur.excludedTabs.filter((t) => t.trim().toLowerCase() !== lower)
      : [...cur.excludedTabs, tabName];
    await get().saveSetup({ ...cur, league, excludedTabs: nextExcluded });
  },

  syncNow: async (league, markAsBaseline = false) => {
    set({ syncing: true, error: null, syncProgress: null });
    try {
      const detail = await syncStashNow(league, markAsBaseline);
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const [snapshots, sessionDelta, overlayPayload] = await Promise.all([
        listStashSnapshots(league, 60),
        fetchStashSessionDelta(league),
        fetchStashOverlayPayload(league, curTab, curSub),
      ]);
      set({
        activeSnapshot: detail,
        snapshots,
        sessionDelta,
        overlayPayload,
        syncing: false,
        syncProgress: null,
        toast: `Snapshot captured: ${Math.round(detail.summary.totalValueExalt).toLocaleString("en-US")} Ex (${detail.summary.itemCount} items)`,
      });
      return detail;
    } catch (err) {
      set({
        syncing: false,
        syncProgress: null,
        error: extractErrorMessage(err, "Stash snapshot sync failed."),
      });
      return null;
    }
  },

  selectSnapshot: async (snapshotId) => {
    try {
      const detail = await fetchStashSnapshotDetail(snapshotId);
      set({ activeSnapshot: detail });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not load snapshot.") });
    }
  },

  deleteSnapshot: async (league, snapshotId) => {
    try {
      await deleteStashSnapshot(league, snapshotId);
      await get().loadLeague(league);
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not delete stash snapshot.") });
    }
  },

  setSessionBaseline: async (league, snapshotId) => {
    try {
      const delta = await setStashSessionBaseline(league, snapshotId);
      const snapshots = await listStashSnapshots(league, 60);
      set({ sessionDelta: delta, snapshots });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not update session baseline.") });
    }
  },

  scanClipboard: async (league, tabName, rawText) => {
    const rec = await scanStashClipboardItem(league, tabName, rawText);
    const clipboardItems = await listStashClipboardItems(league);
    set({
      clipboardItems,
      toast: `Added ${rec.stackSize}× ${rec.name} to '${rec.tabName}'.`,
    });
    return rec;
  },

  deleteClipboardItem: async (league, id) => {
    try {
      await deleteStashClipboardItem(id);
      const clipboardItems = await listStashClipboardItems(league);
      set({ clipboardItems });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not remove scanned item.") });
    }
  },

  setOverlayVisible: async (visible, league) => {
    try {
      await setStashOverlayVisible(visible);
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const payload = await fetchStashOverlayPayload(league, curTab, curSub);
      set({ overlayPayload: { ...payload, visible } });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not update stash overlay visibility.") });
    }
  },

  setCalibrationMode: async (enabled, league) => {
    try {
      await setStashCalibrationMode(enabled);
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const payload = await fetchStashOverlayPayload(league, curTab, curSub);
      set({
        overlayPayload: {
          ...payload,
          calibrationMode: enabled,
          visible: enabled || payload.visible,
        },
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not toggle calibration mode.") });
    }
  },

  saveCalibration: async (league, cal) => {
    try {
      const saved = await saveStashOverlayCalibration(league, cal);
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const payload = await fetchStashOverlayPayload(league, curTab, curSub);
      set({
        overlayPayload: {
          ...payload,
          calibration: saved,
          calibrationMode: false,
        },
        inAppCalibrationMode: false,
        toast: `Saved stash pane calibration for ${saved.resolutionKey}.`,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not save stash calibration.") });
    }
  },

  setActiveOverlayTab: async (league, tabName, subTab) => {
    try {
      const payload = await setActiveStashOverlayTab(league, tabName, subTab);
      set({ overlayPayload: payload });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not switch stash overlay tab.") });
    }
  },

  cycleOverlayTabLocal: async (league, delta) => {
    const payload = get().overlayPayload;
    if (!payload || payload.tabs.length === 0) return;
    const curIdx = Math.max(
      0,
      payload.tabs.findIndex(
        (t) => t.tabKey === payload.activeTab || t.tabName === payload.activeTab,
      ),
    );
    const nextIdx = (curIdx + delta + payload.tabs.length) % payload.tabs.length;
    const nextTab = payload.tabs[nextIdx];
    await get().setActiveOverlayTab(
      league,
      nextTab.tabKey,
      nextTab.subTabs[0]?.subTabKey ?? null,
    );
  },

  cycleOverlaySubTabLocal: async (league) => {
    const payload = get().overlayPayload;
    if (!payload) return;
    const tab = payload.tabs.find((t) => t.tabKey === payload.activeTab);
    if (!tab || tab.subTabs.length <= 1) return;
    const curIdx = Math.max(
      0,
      tab.subTabs.findIndex((s) => s.subTabKey === tab.activeSubTab),
    );
    const nextSub = tab.subTabs[(curIdx + 1) % tab.subTabs.length];
    await get().setActiveOverlayTab(league, tab.tabKey, nextSub.subTabKey);
  },

  setOverlayDisplayOptions: async (league, opts) => {
    try {
      const payload = await setStashOverlayDisplayOptions(league, opts);
      const setup = await fetchStashSetup(league);
      const curTab = get().overlayPayload?.activeTab ?? payload.activeTab;
      const curSub = get().overlayPayload?.activeSubTab ?? payload.activeSubTab;
      const refreshed =
        curTab && curTab !== payload.activeTab
          ? await fetchStashOverlayPayload(league, curTab, curSub)
          : payload;
      set({ setup, overlayPayload: refreshed });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not update stash overlay options.") });
    }
  },

  saveLayoutOverride: async (league, rec) => {
    try {
      const payload = await saveStashLayoutOverride(league, rec);
      set({
        overlayPayload: payload,
        toast: rec.hidden
          ? `Hidden slot ${rec.itemName} from overlay.`
          : `Saved slot position for ${rec.itemName}.`,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not save slot position.") });
    }
  },

  resetLayoutOverrides: async (league, tabKey) => {
    try {
      const payload = await resetStashLayoutOverrides(league, tabKey);
      set({
        overlayPayload: payload,
        toast: `Reset custom slot layout for ${tabKey}.`,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not reset slot layout.") });
    }
  },

  saveTabMicroOffset: async (league, offset) => {
    try {
      const payload = await saveStashTabMicroOffset(league, offset);
      set({
        overlayPayload: payload,
        toast: `Saved fine alignment for ${offset.tabKey}.`,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not save tab alignment.") });
    }
  },

  resetTabMicroOffset: async (league, resolutionKey, tabKey) => {
    try {
      const payload = await resetStashTabMicroOffset(league, resolutionKey, tabKey);
      set({
        overlayPayload: payload,
        toast: `Reset alignment for ${tabKey}.`,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Could not reset tab alignment.") });
    }
  },

  refreshOverlayPayload: async (league) => {
    try {
      const curTab = get().overlayPayload?.activeTab ?? null;
      const curSub = get().overlayPayload?.activeSubTab ?? null;
      const payload = await fetchStashOverlayPayload(league, curTab, curSub);
      set({ overlayPayload: payload });
    } catch {
      // Avoid unhandled rejection on background refresh
    }
  },

  setActiveSnapshotDirect: (detail) => {
    set({ activeSnapshot: detail });
    void get().loadLeague(detail.summary.league);
  },

  setOverlayPayloadDirect: (overlayPayload) => set({ overlayPayload }),
  setSyncProgressDirect: (syncProgress) => set({ syncProgress }),

  setInAppOverlayPreview: (visible, calibrationMode) =>
    set((s) => ({
      inAppOverlayPreview: visible,
      inAppCalibrationMode:
        calibrationMode !== undefined ? calibrationMode : visible ? s.inAppCalibrationMode : false,
    })),

  setToast: (toast) => set({ toast }),
  clearError: () => set({ error: null }),
}));
