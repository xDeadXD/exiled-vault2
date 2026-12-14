import { create } from "zustand";
import {
  addMerchantPurchase,
  DEFAULT_MERCHANT_BUDGET,
  deleteMerchantTrade,
  fetchMerchantAnalytics,
  fetchMerchantBudget,
  listMerchantTrades,
  syncMerchantSales,
  toggleMerchantTradeReviewed,
  updateMerchantTrade,
  type AddPurchasePayload,
  type UpdateTradePayload,
} from "@/lib/merchant";
import { extractErrorMessage } from "@/store/useAuthStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import type {
  MerchantAnalytics,
  MerchantBudgetStatus,
  MerchantSyncResult,
  MerchantTradeRecord,
  PurchasePrefillDraft,
  RichItemMetadata,
} from "@/types/app";

interface MerchantStoreState {
  trades: MerchantTradeRecord[];
  budget: MerchantBudgetStatus;
  analytics: MerchantAnalytics | null;
  loading: boolean;
  syncing: boolean;
  autoRefreshEnabled: boolean;
  lastSyncResult: MerchantSyncResult | null;
  error: string | null;

  // Compact Purchase Capture Bar state (`Ctrl+Shift+B` or 1-click from Outgoing Whisper)
  purchaseBarOpen: boolean;
  purchaseBarPrefill: RichItemMetadata | null;
  purchaseBarDraft: PurchasePrefillDraft | null;
  purchaseBarError: string | null;

  loadAll: (league: string) => Promise<void>;
  refreshBudget: (league: string) => Promise<void>;
  syncSales: (league: string, isAuto?: boolean) => Promise<MerchantSyncResult | null>;
  addPurchase: (input: AddPurchasePayload) => Promise<MerchantTradeRecord>;
  updateTrade: (input: UpdateTradePayload, league: string) => Promise<void>;
  deleteTrade: (id: number, league: string) => Promise<void>;
  toggleReviewed: (id: number, reviewed: boolean) => Promise<void>;
  setAutoRefreshEnabled: (enabled: boolean) => void;
  openPurchaseBar: (
    prefill?: RichItemMetadata | null,
    error?: string | null,
    draft?: PurchasePrefillDraft | null,
  ) => void;
  closePurchaseBar: () => void;
  clearError: () => void;
}

function isFatalMerchantAutoSyncError(err: unknown, message: string): boolean {
  if (typeof err === "object" && err !== null && "code" in err) {
    const code = String((err as { code?: unknown }).code ?? "").toUpperCase();
    if (
      code === "UNAUTHORIZED" ||
      code === "CLOUDFLARE_BLOCKED" ||
      code === "CRYPTO_ERROR" ||
      code === "AUTH_REQUIRED"
    ) {
      return true;
    }
  }
  const low = message.toLowerCase();
  return (
    low.includes("401") ||
    low.includes("403") ||
    low.includes("unauthorized") ||
    low.includes("cloudflare") ||
    low.includes("session expired") ||
    low.includes("not signed in") ||
    low.includes("dpapi") ||
    low.includes("decrypt")
  );
}

export const useMerchantStore = create<MerchantStoreState>((set, get) => ({
  trades: [],
  budget: DEFAULT_MERCHANT_BUDGET,
  analytics: null,
  loading: false,
  syncing: false,
  autoRefreshEnabled: false,
  lastSyncResult: null,
  error: null,

  purchaseBarOpen: false,
  purchaseBarPrefill: null,
  purchaseBarDraft: null,
  purchaseBarError: null,

  loadAll: async (league) => {
    set({ loading: true });
    const rates = useEconomyStore.getState().ratesByLeague[league];
    try {
      const [trades, budget, analytics] = await Promise.all([
        listMerchantTrades({ league, limit: 1500 }),
        fetchMerchantBudget(league),
        fetchMerchantAnalytics(league, rates),
      ]);
      set({ trades, budget, analytics, loading: false });
    } catch (err) {
      set({
        loading: false,
        error: extractErrorMessage(err, "Failed to load Merchant History."),
      });
    }
  },

  refreshBudget: async (league) => {
    try {
      const budget = await fetchMerchantBudget(league);
      set({ budget });
    } catch {
      // ignore transient poll error
    }
  },

  syncSales: async (league, isAuto = false) => {
    set({ syncing: true, error: null });
    try {
      const res = await syncMerchantSales(league, isAuto);
      set({ lastSyncResult: res, budget: res.budget, syncing: false });
      await get().loadAll(league);
      return res;
    } catch (err) {
      const msg = extractErrorMessage(err, "Failed to sync Merchant sales.");
      const haltAuto = isFatalMerchantAutoSyncError(err, msg);
      set((s) => ({
        syncing: false,
        error: msg,
        autoRefreshEnabled: haltAuto ? false : s.autoRefreshEnabled,
      }));
      await get().refreshBudget(league);
      return null;
    }
  },

  addPurchase: async (input) => {
    const rates = useEconomyStore.getState().ratesByLeague[input.league];
    const created = await addMerchantPurchase(input, rates);
    await get().loadAll(input.league);
    return created;
  },

  updateTrade: async (input, league) => {
    const rates = useEconomyStore.getState().ratesByLeague[league];
    await updateMerchantTrade(input, rates);
    await get().loadAll(league);
  },

  deleteTrade: async (id, league) => {
    try {
      await deleteMerchantTrade(id);
      await get().loadAll(league);
    } catch (err) {
      set({ error: extractErrorMessage(err, "Failed to delete trade entry.") });
    }
  },

  toggleReviewed: async (id, reviewed) => {
    set((s) => ({
      trades: s.trades.map((t) => (t.id === id ? { ...t, reviewed } : t)),
    }));
    try {
      await toggleMerchantTradeReviewed(id, reviewed);
    } catch (err) {
      set((s) => ({
        trades: s.trades.map((t) => (t.id === id ? { ...t, reviewed: !reviewed } : t)),
        error: extractErrorMessage(err, "Failed to update trade status."),
      }));
    }
  },

  setAutoRefreshEnabled: (autoRefreshEnabled) => set({ autoRefreshEnabled }),

  openPurchaseBar: (prefill = null, error = null, draft = null) =>
    set({
      purchaseBarOpen: true,
      purchaseBarPrefill: prefill,
      purchaseBarDraft: draft,
      purchaseBarError: error,
    }),

  closePurchaseBar: () =>
    set({
      purchaseBarOpen: false,
      purchaseBarPrefill: null,
      purchaseBarDraft: null,
      purchaseBarError: null,
    }),

  clearError: () => set({ error: null }),
}));
