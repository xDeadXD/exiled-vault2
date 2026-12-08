import { create } from "zustand";
import {
  captureGggLoginNow,
  connectManualGggSession,
  disconnectGggAccount,
  fetchGggAuthStatus,
  OFFLINE_AUTH_STATUS,
  openGggLoginInDefaultBrowser,
  openGggLoginWindow,
  updateGggAccountNameOverride,
  verifyGggSession,
} from "@/lib/auth";
import type { GggAuthStatus } from "@/types/app";

interface AuthStoreState {
  status: GggAuthStatus;
  loading: boolean;
  error: string | null;

  hydrate: () => Promise<void>;
  setStatusDirect: (status: GggAuthStatus) => void;
  openLogin: () => Promise<void>;
  openInDefaultBrowser: () => Promise<void>;
  connectManualSession: (input: {
    accountName: string;
    poesessid: string;
    cfClearance?: string;
  }) => Promise<boolean>;
  captureNow: () => Promise<void>;
  verify: () => Promise<void>;
  setAccountNameOverride: (name: string) => Promise<void>;
  disconnect: () => Promise<void>;
  clearError: () => void;
}

export const useAuthStore = create<AuthStoreState>((set) => ({
  status: OFFLINE_AUTH_STATUS,
  loading: false,
  error: null,

  hydrate: async () => {
    try {
      const status = await fetchGggAuthStatus();
      set({ status, error: status.lastError });
    } catch {
      set({ status: OFFLINE_AUTH_STATUS });
    }
  },

  setStatusDirect: (status) => set({ status, error: status.lastError }),

  openLogin: async () => {
    set({ loading: true, error: null });
    try {
      const status = await openGggLoginWindow();
      set({ status, loading: false, error: status.lastError });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to open GGG login window."),
      });
    }
  },

  openInDefaultBrowser: async () => {
    set({ error: null });
    try {
      await openGggLoginInDefaultBrowser();
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to open default browser.") });
    }
  },

  connectManualSession: async (input) => {
    set({ loading: true, error: null });
    try {
      const status = await connectManualGggSession(input);
      set({ status, loading: false, error: status.lastError });
      return true;
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to save GGG session."),
      });
      return false;
    }
  },

  captureNow: async () => {
    set({ loading: true, error: null });
    try {
      const status = await captureGggLoginNow();
      set({ status, loading: false, error: status.lastError });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Could not capture session yet."),
      });
    }
  },

  verify: async () => {
    set({ loading: true, error: null });
    try {
      const status = await verifyGggSession();
      set({ status, loading: false, error: status.lastError });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Session verification failed."),
      });
    }
  },

  setAccountNameOverride: async (name) => {
    set({ loading: true, error: null });
    try {
      const status = await updateGggAccountNameOverride(name);
      set({ status, loading: false });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to save account name override."),
      });
    }
  },

  disconnect: async () => {
    set({ loading: true, error: null });
    try {
      const status = await disconnectGggAccount();
      set({ status, loading: false, error: null });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to clear GGG session."),
      });
    }
  },

  clearError: () => set({ error: null }),
}));

export function extractErrorMessage(err: unknown, fallback: string): string {
  if (typeof err === "string") return err;
  if (err instanceof Error && err.message) return err.message;
  if (err && typeof err === "object" && "message" in err) {
    const m = (err as { message?: unknown }).message;
    if (typeof m === "string" && m.trim()) return m;
  }
  return fallback;
}
