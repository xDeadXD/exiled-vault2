import { create } from "zustand";
import campaignSeed from "../../data/campaign_poe2.json";
import {
  DEFAULT_HUD_LAYOUTS,
  DEFAULT_SETTINGS,
  fetchOverlayStatus,
  loadHudLayouts,
  loadSettings,
  persistHudLayout,
  persistSettings,
  resetAllHudLayouts,
  setHudEditMode as setNativeHudEditMode,
} from "@/lib/tauri";
import type {
  AppSettings,
  CampaignGuideData,
  HudWidgetLayout,
  OverlayStatus,
  RewardCategory,
  RouteId,
} from "@/types/app";

interface AppStoreState {
  initialized: boolean;
  activeRoute: RouteId;
  rightDockOpen: boolean;
  settings: AppSettings;
  hudLayouts: HudWidgetLayout[];
  overlayStatus: OverlayStatus;
  previewPriceCheckOpen: boolean;
  previewPriceCheckPos: { x: number; y: number };
  previewPriceCheckRawText: string | null;
  previewPriceCheckNonce: number;

  // Campaign Guide state (synced with Act Tracker Mini-HUD)
  campaignData: CampaignGuideData;
  selectedActId: string;
  selectedZoneId: string;
  completedStepIds: Record<string, boolean>;
  showOptionalSteps: boolean;
  rewardFilter: "all" | RewardCategory;

  // Actions
  hydrate: () => Promise<void>;
  setActiveRoute: (route: RouteId) => void;
  toggleRightDock: () => void;
  updateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  setSettingsDirect: (settings: AppSettings) => void;
  updateHudLayout: (layout: HudWidgetLayout) => Promise<void>;
  setHudLayoutsDirect: (layouts: HudWidgetLayout[]) => void;
  resetHudLayouts: () => Promise<void>;
  toggleHudEditMode: (enabled?: boolean) => Promise<void>;
  setOverlayStatus: (status: OverlayStatus) => void;
  openPreviewPriceCheck: (pos?: { x: number; y: number }, rawText?: string | null) => void;
  closePreviewPriceCheck: () => void;

  // Campaign actions
  setSelectedAct: (actId: string) => void;
  setSelectedZone: (zoneId: string) => void;
  toggleStepCompleted: (stepId: string) => void;
  setShowOptionalSteps: (show: boolean) => void;
  setRewardFilter: (filter: "all" | RewardCategory) => void;
  importCampaignJson: (data: CampaignGuideData) => void;
}

const initialCampaign = campaignSeed as CampaignGuideData;
const initialAct = initialCampaign.acts[0];
const defaultZone =
  initialAct?.zones.find((z) => z.id === "the-grelwood")?.id ??
  initialAct?.zones[0]?.id ??
  "";

export const useAppStore = create<AppStoreState>((set, get) => ({
  initialized: false,
  activeRoute: "home",
  rightDockOpen: false,
  settings: DEFAULT_SETTINGS,
  hudLayouts: DEFAULT_HUD_LAYOUTS,
  overlayStatus: {
    hudEditMode: false,
    priceCheckOpen: false,
    stashOverlayVisible: false,
    stashCalibrationMode: false,
    purchaseCaptureOpen: false,
    gameWindow: {
      detected: false,
      focused: false,
      minimized: false,
      bounds: null,
      windowTitle: null,
    },
  },
  previewPriceCheckOpen: false,
  previewPriceCheckPos: { x: 380, y: 16 },
  previewPriceCheckRawText: null,
  previewPriceCheckNonce: 0,

  campaignData: initialCampaign,
  selectedActId: initialAct?.id ?? "act-1",
  selectedZoneId: defaultZone,
  completedStepIds: {},
  showOptionalSteps: true,
  rewardFilter: "all",

  hydrate: async () => {
    const [settings, hudLayouts, overlayStatus] = await Promise.all([
      loadSettings(),
      loadHudLayouts(),
      fetchOverlayStatus(),
    ]);
    set({
      initialized: true,
      settings,
      hudLayouts,
      overlayStatus,
    });
  },

  setActiveRoute: (route) => set({ activeRoute: route }),
  toggleRightDock: () => set((s) => ({ rightDockOpen: !s.rightDockOpen })),

  updateSettings: async (patch) => {
    const merged: AppSettings = {
      ...get().settings,
      ...patch,
      hotkeys: {
        ...get().settings.hotkeys,
        ...(patch.hotkeys ?? {}),
      },
    };
    set({ settings: merged });
    const saved = await persistSettings(merged);
    set({ settings: saved });
  },

  setSettingsDirect: (settings) => set({ settings }),

  updateHudLayout: async (layout) => {
    set((s) => ({
      hudLayouts: s.hudLayouts.some((w) => w.widgetId === layout.widgetId)
        ? s.hudLayouts.map((w) => (w.widgetId === layout.widgetId ? layout : w))
        : [...s.hudLayouts, layout],
    }));
    await persistHudLayout(layout);
  },

  setHudLayoutsDirect: (layouts) => set({ hudLayouts: layouts }),

  resetHudLayouts: async () => {
    const reset = await resetAllHudLayouts();
    set({ hudLayouts: reset });
  },

  toggleHudEditMode: async (enabled) => {
    const next = enabled ?? !get().overlayStatus.hudEditMode;
    const confirmed = await setNativeHudEditMode(next);
    set((s) => ({
      overlayStatus: {
        ...s.overlayStatus,
        hudEditMode: confirmed,
      },
    }));
  },

  setOverlayStatus: (overlayStatus) => set({ overlayStatus }),

  openPreviewPriceCheck: (pos, rawText = null) =>
    set((s) => ({
      previewPriceCheckOpen: true,
      previewPriceCheckPos: pos ?? s.previewPriceCheckPos,
      previewPriceCheckRawText: rawText,
      previewPriceCheckNonce: s.previewPriceCheckNonce + 1,
    })),

  closePreviewPriceCheck: () =>
    set({ previewPriceCheckOpen: false, previewPriceCheckRawText: null }),

  setSelectedAct: (actId) => {
    const act = get().campaignData.acts.find((a) => a.id === actId);
    const firstZone = act?.zones[0]?.id ?? "";
    set({ selectedActId: actId, selectedZoneId: firstZone });
  },

  setSelectedZone: (zoneId) => {
    const acts = get().campaignData.acts;
    for (const act of acts) {
      if (act.zones.some((z) => z.id === zoneId)) {
        set({ selectedActId: act.id, selectedZoneId: zoneId });
        return;
      }
    }
    set({ selectedZoneId: zoneId });
  },

  toggleStepCompleted: (stepId) =>
    set((s) => ({
      completedStepIds: {
        ...s.completedStepIds,
        [stepId]: !s.completedStepIds[stepId],
      },
    })),

  setShowOptionalSteps: (showOptionalSteps) => set({ showOptionalSteps }),
  setRewardFilter: (rewardFilter) => set({ rewardFilter }),

  importCampaignJson: (data) => {
    const firstAct = data.acts[0];
    set({
      campaignData: data,
      selectedActId: firstAct?.id ?? "",
      selectedZoneId: firstAct?.zones[0]?.id ?? "",
    });
  },
}));
