import { create } from "zustand";
import {
  allowCharacterDetection,
  deleteMapRun,
  fetchClientLogStatus,
  fetchMappingDashboard,
  importClientLogTextInBrowser,
  importTodayClientLog,
  removeCharacterHistory,
  resetMappingSession,
  setPinnedCharacter,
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
  activeLeague: string | null;
  selectedSessionId: number | null;
  loading: boolean;
  importing: boolean;
  identityBusy: boolean;
  lastImportResult: ImportTodayResult | null;
  error: string | null;

  hydrate: (league: string, sessionId?: number | null) => Promise<void>;
  refreshLogStatus: () => Promise<void>;
  selectSession: (league: string, sessionId: number | null) => Promise<void>;
  startSession: (league: string, notes?: string) => Promise<void>;
  resetSession: (league: string) => Promise<void>;
  removeRun: (league: string, runId: number) => Promise<void>;
  setPinnedCharacter: (league: string, characterName: string | null) => Promise<boolean>;
  removeCharacterHistory: (
    league: string,
    characterName: string,
    expectedRowCount: number,
  ) => Promise<boolean>;
  allowCharacterDetection: (league: string, characterName: string) => Promise<boolean>;
  importToday: (league: string) => Promise<ImportTodayResult | null>;
  importLogTextDev: (
    rawText: string,
    league: string,
    customRegexes?: string[],
  ) => Promise<ImportTodayResult>;
  setDashboardDirect: (dash: MappingDashboardPayload, expectedLeague?: string) => void;
  clearError: () => void;
}

let hydrateSequence = 0;

function mergeDashboardPreservingHistoricalSession(
  prev: MappingDashboardPayload | null,
  curSel: number | null,
  incoming: MappingDashboardPayload,
): { dashboard: MappingDashboardPayload; selectedSessionId: number | null } {
  if (
    !prev ||
    prev.league !== incoming.league ||
    curSel === null ||
    curSel === incoming.selectedSession?.id
  ) {
    return {
      dashboard: incoming,
      selectedSessionId: incoming.selectedSession?.id ?? null,
    };
  }
  const refreshedSelected =
    incoming.sessions.find((s) => s.id === curSel) ?? prev.selectedSession;
  return {
    dashboard: {
      ...prev,
      liveState: incoming.liveState,
      characterProfile: incoming.characterProfile,
      pinnedCharacterName: incoming.pinnedCharacterName,
      characterChoices: incoming.characterChoices,
      removedCharacterNames: incoming.removedCharacterNames,
      pinConflict: incoming.pinConflict,
      identityRevision: incoming.identityRevision,
      sessions: incoming.sessions,
      selectedSession: refreshedSelected,
      levelingSummary: incoming.levelingSummary,
      levelingSplits: incoming.levelingSplits,
    },
    selectedSessionId: curSel,
  };
}

export const useMappingStore = create<MappingStoreState>((set, get) => ({
  dashboard: null,
  logStatus: null,
  activeLeague: null,
  selectedSessionId: null,
  loading: false,
  importing: false,
  identityBusy: false,
  lastImportResult: null,
  error: null,

  hydrate: async (league, sessionId) => {
    const seq = ++hydrateSequence;
    const prevLeague = get().activeLeague;
    const targetSession =
      sessionId !== undefined
        ? sessionId
        : prevLeague === league
          ? get().selectedSessionId
          : null;
    set({
      loading: true,
      activeLeague: league,
      ...(prevLeague !== league ? { selectedSessionId: null } : {}),
    });
    try {
      const [dashboard, logStatus] = await Promise.all([
        fetchMappingDashboard(league, targetSession),
        fetchClientLogStatus(),
      ]);
      if (seq !== hydrateSequence || get().activeLeague !== league) return;
      set({
        dashboard,
        logStatus,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
        loading: false,
      });
    } catch (err) {
      if (seq !== hydrateSequence) return;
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
    set({ activeLeague: league, selectedSessionId: sessionId });
    await get().hydrate(league, sessionId);
  },

  startSession: async (league, notes) => {
    set({ error: null, activeLeague: league });
    try {
      const dashboard = await startMappingSession(league, notes);
      if (get().activeLeague !== league) return;
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
      });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to start mapping session.") });
    }
  },

  resetSession: async (league) => {
    set({ error: null, activeLeague: league });
    try {
      const dashboard = await resetMappingSession(league);
      if (get().activeLeague !== league) return;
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
      if (get().activeLeague && get().activeLeague !== league) return;
      set({ dashboard });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to delete map run.") });
    }
  },

  setPinnedCharacter: async (league, characterName) => {
    const seq = ++hydrateSequence;
    const rev = get().dashboard?.league === league ? (get().dashboard?.identityRevision ?? 0) : 0;
    const selId = get().dashboard?.league === league ? get().selectedSessionId : null;
    set({ identityBusy: true, error: null, activeLeague: league });
    try {
      const dashboard = await setPinnedCharacter(league, characterName, selId, rev);
      if (seq !== hydrateSequence || get().activeLeague !== league) {
        set({ identityBusy: false });
        return false;
      }
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? selId,
        identityBusy: false,
      });
      return true;
    } catch (err) {
      set({
        identityBusy: false,
        error: extractErrorMessage(err, "Could not update pinned character."),
      });
      return false;
    }
  },

  removeCharacterHistory: async (league, characterName, expectedRowCount) => {
    const seq = ++hydrateSequence;
    const rev = get().dashboard?.league === league ? (get().dashboard?.identityRevision ?? 0) : 0;
    const selId = get().dashboard?.league === league ? get().selectedSessionId : null;
    set({ identityBusy: true, error: null, activeLeague: league });
    try {
      const dashboard = await removeCharacterHistory(
        league,
        characterName,
        expectedRowCount,
        selId,
        rev,
      );
      if (seq !== hydrateSequence || get().activeLeague !== league) {
        set({ identityBusy: false });
        return false;
      }
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? selId,
        identityBusy: false,
      });
      return true;
    } catch (err) {
      set({
        identityBusy: false,
        error: extractErrorMessage(err, "Could not remove character history."),
      });
      return false;
    }
  },

  allowCharacterDetection: async (league, characterName) => {
    const seq = ++hydrateSequence;
    const rev = get().dashboard?.league === league ? (get().dashboard?.identityRevision ?? 0) : 0;
    const selId = get().dashboard?.league === league ? get().selectedSessionId : null;
    set({ identityBusy: true, error: null, activeLeague: league });
    try {
      const dashboard = await allowCharacterDetection(league, characterName, selId, rev);
      if (seq !== hydrateSequence || get().activeLeague !== league) {
        set({ identityBusy: false });
        return false;
      }
      set({
        dashboard,
        selectedSessionId: dashboard.selectedSession?.id ?? selId,
        identityBusy: false,
      });
      return true;
    } catch (err) {
      set({
        identityBusy: false,
        error: extractErrorMessage(err, "Could not restore character detection."),
      });
      return false;
    }
  },

  importToday: async (league) => {
    const seq = ++hydrateSequence;
    set({ importing: true, error: null, activeLeague: league });
    try {
      const res = await importTodayClientLog(league);
      const [dashboard, logStatus] = await Promise.all([
        fetchMappingDashboard(league, null),
        fetchClientLogStatus(),
      ]);
      if (seq !== hydrateSequence || get().activeLeague !== league) {
        set({ importing: false });
        return res;
      }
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
    const seq = ++hydrateSequence;
    set({ activeLeague: league, error: null });
    const res = importClientLogTextInBrowser(rawText, league, customRegexes);
    const [dashboard, logStatus] = await Promise.all([
      fetchMappingDashboard(league, null),
      fetchClientLogStatus(),
    ]);
    if (seq === hydrateSequence && get().activeLeague === league) {
      set({
        lastImportResult: res,
        dashboard,
        logStatus,
        selectedSessionId: dashboard.selectedSession?.id ?? null,
        error: null,
      });
    }
    return res;
  },

  setDashboardDirect: (dashboard, expectedLeague) => {
    const targetLeague = expectedLeague ?? get().activeLeague;
    if (targetLeague && dashboard.league !== targetLeague) {
      return;
    }
    const prev = get().dashboard;
    if (
      prev &&
      prev.league === dashboard.league &&
      typeof dashboard.identityRevision === "number" &&
      typeof prev.identityRevision === "number" &&
      dashboard.identityRevision < prev.identityRevision
    ) {
      return;
    }
    const merged = mergeDashboardPreservingHistoricalSession(
      prev,
      get().selectedSessionId,
      dashboard,
    );
    set({
      activeLeague: dashboard.league,
      dashboard: merged.dashboard,
      selectedSessionId: merged.selectedSessionId,
    });
  },

  clearError: () => set({ error: null }),
}));
