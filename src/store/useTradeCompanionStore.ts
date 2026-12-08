import { create } from "zustand";
import { playLiveAlertChime } from "@/lib/audioChime";
import {
  clearTradeWhispers,
  copyTradeWhisperAction,
  listTradeWhispers,
  setTradeWhisperStatus,
} from "@/lib/slice5";
import { extractErrorMessage } from "@/store/useAuthStore";
import type {
  TradeActionCopyResult,
  TradeWhisperAction,
  TradeWhisperRecord,
} from "@/types/app";

interface TradeCompanionStoreState {
  whispers: TradeWhisperRecord[];
  loading: boolean;
  toast: string | null;
  error: string | null;

  hydrate: () => Promise<void>;
  setWhispersDirect: (whispers: TradeWhisperRecord[]) => void;
  onLiveWhisperReceived: (whisper: TradeWhisperRecord, soundEnabled: boolean) => void;
  runSingleAction: (
    whisper: TradeWhisperRecord,
    action: TradeWhisperAction,
  ) => Promise<TradeActionCopyResult | null>;
  setStatus: (id: number, status: "active" | "done" | "dismissed") => Promise<void>;
  clearAll: (status?: "active" | "done" | "dismissed") => Promise<void>;
  showToast: (msg: string) => void;
  clearError: () => void;
}

let toastTimer: ReturnType<typeof setTimeout> | null = null;

export const useTradeCompanionStore = create<TradeCompanionStoreState>((set, get) => ({
  whispers: [],
  loading: false,
  toast: null,
  error: null,

  hydrate: async () => {
    set({ loading: true });
    try {
      const whispers = await listTradeWhispers({ limit: 200 });
      set({ whispers, loading: false, error: null });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to load trade whispers."),
      });
    }
  },

  setWhispersDirect: (whispers) => set({ whispers }),

  onLiveWhisperReceived: (whisper, soundEnabled) => {
    set((s) => {
      const exists = s.whispers.some((w) => w.id === whisper.id);
      return {
        whispers: exists
          ? s.whispers.map((w) => (w.id === whisper.id ? whisper : w))
          : [whisper, ...s.whispers].slice(0, 500),
      };
    });
    if (soundEnabled && whisper.direction === "incoming") {
      playLiveAlertChime(0.11);
    }
  },

  runSingleAction: async (whisper, action) => {
    try {
      const result = await copyTradeWhisperAction(whisper, action);
      get().showToast(`${result.actionLabel}: ${result.copiedText}`);
      return result;
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to copy whisper command.") });
      return null;
    }
  },

  setStatus: async (id, status) => {
    try {
      const whispers = await setTradeWhisperStatus(id, status);
      set({ whispers });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to update whisper status.") });
    }
  },

  clearAll: async (status) => {
    try {
      const whispers = await clearTradeWhispers(status);
      set({ whispers });
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to clear whispers.") });
    }
  },

  showToast: (msg) => {
    set({ toast: msg });
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      set({ toast: null });
    }, 2400);
  },

  clearError: () => set({ error: null }),
}));
