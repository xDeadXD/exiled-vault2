import { create } from "zustand";
import {
  deleteMapRun,
  fetchClientLogStatus,
  fetchMappingDashboard,
  importClientLogTextInBrowser,
  importTodayClientLog,
  resetMappingSession,
  startMappingSession,
} from "@/lib/slice5";
import { extractErrorMessage } from "@/store/useAuthStore";
import type {
  ClientLogStatus,
  ImportTodayResult,
  MappingDashboardPayload,
} from "@/types/app";

interface MappingStoreState {
  dashboard: MappingDashboardPayload | null;
  logStatus: ClientLogStatus | null;
  selectedSessionId: number | null;
  loading: boolean;
  importing: boolean;
  lastImportResult: ImportTodayResult | null;
  error: string | null;

  hydrate: (league: string, sessionId?: number | null) => Promise<void>;
  refreshLogStatus: () => Promise<void>;
  selectSession: (league: string, sessionId: number | null) => Promise<void>;
  startSession: (league: string, notes?: string) => Promise<void>;
  resetSession: (league: string) => Promise<void>;
  removeRun: (league: string, runId: number) => Promise<void>;
  importToday: (league: string) => Promise<ImportTodayResult | null>;
  importLogTextDev: (
    rawText: string,
    league: string,
    customRegexes?: string[],
  ) => Promise<ImportTodayResult>;
  setDashboardDirect: (dash: MappingDashboardPayload) => void;
  clearError: () => void;
}

export const useMappingStore = create<MappingStoreState>((set, get) => ({
  dashboard: null,
  logStatus: null,
  selectedSessionId: null,
  loading: false,
  importing: false,
  lastImportResult: null,
  error: null,

  hydrate: async (league, sessionId) => {
    const targetSession = sessionId !== undefined ? sessionId : get().selectedSessionId;
    set({ loading: true });
    try {
      const [dashboard, logStatus] = await Promise.all([
        fetchMappingDashboard(league, targetSession),
        fetchClientLogStatus(),
      ]);
      set({
        dashboard,
        logStatus,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
        loading: false,
      });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to load mapping analytics."),
      });
    }
  },

  refreshLogStatus: async () => {
    try {
      const logStatus = await fetchClientLogStatus();
      set({ logStatus });
    } catch {
      // ignore transient status poll errors
    }
  },

  selectSession: async (league, sessionId) => {
    set({ selectedSessionId: sessionId });
    await get().hydrate(league, sessionId);
  },

  startSession: async (league, notes) => {
    set({ error: null });
    try {
      const dashboard = await startMappingSession(league, notes);
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to start mapping session.") });
    }
  },

  resetSession: async (league) => {
    set({ error: null });
    try {
      const dashboard = await resetMappingSession(league);
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to reset mapping session.") });
    }
  },

  removeRun: async (league, runId) => {
    try {
      const dashboard = await deleteMapRun(league, runId, get().selectedSessionId);
      set({ dashboard });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to delete map run.") });
    }
  },

  importToday: async (league) => {
    set({ importing: true, error: null });
    try {
      const res = await importTodayClientLog(league);
      const [dashboard, logStatus] = await Promise.all([
        fetchMappingDashboard(league, null),
        fetchClientLogStatus(),
      ]);
      set({
        importing: false,
        lastImportResult: res,
        dashboard,
        logStatus,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
      });
      return res;
    } catch (err) {
      set({
        importing: false,
        error: extractErrorMessage(err, "Could not import today's Client.txt log."),
      });
      return null;
    }
  },

  importLogTextDev: async (rawText, league, customRegexes = []) => {
    const res = importClientLogTextInBrowser(rawText, league, customRegexes);
    const [dashboard, logStatus] = await Promise.all([
      fetchMappingDashboard(league, null),
      fetchClientLogStatus(),
    ]);
    set({
      lastImportResult: res,
      dashboard,
      logStatus,
      selectedSessionId: dashboard.selectedSession?.id ?? null,
      error: null,
    });
    return res;
  },

  setDashboardDirect: (dashboard) => {
    const curSel = get().selectedSessionId;
    // Update live state always; replace runs table if viewing active/default session
    if (curSel === null || curSel === dashboard.selectedSession?.id) {
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
      });
    } else {
      const prev = get().dashboard;
      if (prev) {
        set({
          dashboard: {
            ...prev,
            liveState: dashboard.liveState,
            characterProfile: dashboard.characterProfile,
            sessions: dashboard.sessions,
          },
        });
      }
    }
  },

  clearError: () => set({ error: null }),
}));
