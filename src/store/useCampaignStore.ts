import { create } from "zustand";
import campaignSeed from "../../data/campaign_poe2.json";
import {
  deleteCustomCampaignRoute,
  fetchCampaignState,
  importCampaignRouteJson,
  resetCampaignProgress,
  selectCampaignRoute,
  selectCampaignZone,
  toggleCampaignStep,
} from "@/lib/slice5";
import { extractErrorMessage } from "@/store/useAuthStore";
import type { CampaignGuideData, CampaignStatePayload, RewardCategory } from "@/types/app";

const INITIAL_DATA = campaignSeed as CampaignGuideData;
const INITIAL_ACT = INITIAL_DATA.acts[0];
const INITIAL_ZONE =
  INITIAL_ACT?.zones.find((z) => z.id === "the-grelwood") ?? INITIAL_ACT?.zones[0];

const DEFAULT_CAMPAIGN_STATE: CampaignStatePayload = {
  routeId: "builtin:recommended",
  routes: [
    {
      id: "builtin:recommended",
      name: "Recommended",
      isBuiltin: true,
      actCount: INITIAL_DATA.acts.length,
      zoneCount: INITIAL_DATA.acts.reduce((acc, a) => acc + a.zones.length, 0),
    },
  ],
  data: INITIAL_DATA,
  selectedActId: INITIAL_ACT?.id ?? "act-1",
  selectedZoneId: INITIAL_ZONE?.id ?? "the-grelwood",
  liveZoneId: null,
  stickyActId: null,
  stickyZoneId: null,
  inTownZoneId: null,
  inTownZoneName: null,
  lastAutoAdvancedZone: null,
  lastAutoAdvancedAt: null,
  visitedZoneIds: [],
  completedStepIds: {},
  autoAdvanceEnabled: true,
};

interface CampaignStoreState {
  state: CampaignStatePayload;
  loading: boolean;
  error: string | null;

  // Preferences filter bar state matching 05_campaign_guide.png
  campaignOnly: boolean;
  permanentUpgradesOnly: boolean;
  hideOptional: boolean;
  rewardFilter: "all" | RewardCategory;

  hydrate: (autoAdvanceEnabled?: boolean) => Promise<void>;
  setStateDirect: (payload: CampaignStatePayload) => void;
  selectRoute: (routeId: string) => Promise<void>;
  selectAct: (actId: string) => Promise<void>;
  selectZone: (zoneId: string) => Promise<void>;
  toggleStep: (stepId: string) => Promise<void>;
  resetProgress: () => Promise<void>;
  importRoute: (rawJson: string, routeName?: string) => Promise<boolean>;
  deleteRoute: (routeId: string) => Promise<void>;

  setCampaignOnly: (v: boolean) => void;
  setPermanentUpgradesOnly: (v: boolean) => void;
  setHideOptional: (v: boolean) => void;
  setRewardFilter: (filter: "all" | RewardCategory) => void;
  clearError: () => void;
}

const PERMANENT_ONLY_STORAGE_KEY = "exilevault2.campaign.permanent_only.v2";

function loadDefaultPermanentOnly(): boolean {
  try {
    const saved = window.localStorage.getItem(PERMANENT_ONLY_STORAGE_KEY);
    return saved === "false" ? false : true;
  } catch {
    return true;
  }
}

export const useCampaignStore = create<CampaignStoreState>((set, get) => ({
  state: DEFAULT_CAMPAIGN_STATE,
  loading: false,
  error: null,

  campaignOnly: true,
  permanentUpgradesOnly: loadDefaultPermanentOnly(),
  hideOptional: false,
  rewardFilter: "all",

  hydrate: async (autoAdvanceEnabled = true) => {
    set({ loading: true });
    try {
      const state = await fetchCampaignState(autoAdvanceEnabled);
      set({ state, loading: false, error: null });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to load campaign guide."),
      });
    }
  },

  setStateDirect: (state) => set({ state }),

  selectRoute: async (routeId) => {
    try {
      const state = await selectCampaignRoute(routeId);
      set({ state, error: null });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to switch campaign route.") });
    }
  },

  selectAct: async (actId) => {
    try {
      const state = await selectCampaignZone(actId, null);
      set({ state, error: null });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to select act.") });
    }
  },

  selectZone: async (zoneId) => {
    try {
      const state = await selectCampaignZone(null, zoneId);
      set({ state, error: null });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to select zone.") });
    }
  },

  toggleStep: async (stepId) => {
    const current = Boolean(get().state.completedStepIds[stepId]);
    const nextCompleted = !current;
    // Optimistic update for snappy checkbox feel
    set((s) => ({
      state: {
        ...s.state,
        completedStepIds: {
          ...s.state.completedStepIds,
          [stepId]: nextCompleted,
        },
      },
    }));
    try {
      const state = await toggleCampaignStep(stepId, nextCompleted);
      set({ state });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to persist campaign progress.") });
    }
  },

  resetProgress: async () => {
    try {
      const state = await resetCampaignProgress();
      set({ state, error: null });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to reset campaign progress.") });
    }
  },

  importRoute: async (rawJson, routeName) => {
    try {
      const state = await importCampaignRouteJson(rawJson, routeName);
      set({ state, error: null });
      return true;
    } catch (err) {
      set({ error: extractErrorMessage(err, "Invalid campaign route JSON.") });
      return false;
    }
  },

  deleteRoute: async (routeId) => {
    try {
      const state = await deleteCustomCampaignRoute(routeId);
      set({ state, error: null });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to delete custom route.") });
    }
  },

  setCampaignOnly: (campaignOnly) => set({ campaignOnly }),
  setPermanentUpgradesOnly: (permanentUpgradesOnly) => {
    try {
      window.localStorage.setItem(
        PERMANENT_ONLY_STORAGE_KEY,
        permanentUpgradesOnly ? "true" : "false",
      );
    } catch {
      // ignore
    }
    set({ permanentUpgradesOnly });
  },
  setHideOptional: (hideOptional) => set({ hideOptional }),
  setRewardFilter: (rewardFilter) => set({ rewardFilter }),
  clearError: () => set({ error: null }),
}));
