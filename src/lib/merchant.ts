import { parsePoe2ClipboardText } from "@/lib/clipboardParser";
import { isTauriRuntime } from "@/lib/tauri";
import type {
  CurrencyRates,
  MerchantAnalytics,
  MerchantBudgetStatus,
  MerchantSyncResult,
  MerchantTradeFilter,
  MerchantTradeRecord,
  RichItemMetadata,
} from "@/types/app";

const DEV_TRADES_KEY = "exilevault2.merchant_trades.v1";

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export const DEFAULT_MERCHANT_BUDGET: MerchantBudgetStatus = {
  usedIn3h: 0,
  remainingIn3h: 12,
  maxPer3h: 12,
  autoCooldownRemainingSecs: 0,
  manualCooldownRemainingSecs: 0,
  nextAutoAllowedAt: 0,
  nextManualAllowedAt: 0,
  windowResetAt: null,
  lastSyncedAt: null,
  isLockedOut: false,
  lockoutRemainingSecs: 0,
  canSyncManual: true,
  canSyncAuto: true,
  blockReason: null,
};

export interface AddPurchasePayload {
  league: string;
  itemName: string;
  itemBaseType: string;
  itemCategory?: string;
  rarity: string;
  iconUrl?: string;
  stackSize?: number;
  priceAmount: number;
  priceCurrency: string;
  counterparty?: string;
  itemJson?: string;
  source?: string;
  notes?: string;
  tradedAt?: number;
}

export interface UpdateTradePayload {
  id: number;
  itemName: string;
  itemBaseType: string;
  itemCategory: string;
  rarity: string;
  stackSize: number;
  priceAmount: number;
  priceCurrency: string;
  notes: string;
}

export async function fetchMerchantBudget(league: string): Promise<MerchantBudgetStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<MerchantBudgetStatus>("merchant_get_budget", { league });
  }
  return DEFAULT_MERCHANT_BUDGET;
}

export async function syncMerchantSales(
  league: string,
  isAuto = false,
): Promise<MerchantSyncResult> {
  if (!isTauriRuntime()) {
    throw new Error(
      "GGG Merchant Tab auto-sync requires an authenticated desktop session (`npm run tauri dev` -> Settings -> Connect GGG Account).",
    );
  }
  return tauriInvoke<MerchantSyncResult>("merchant_sync_sales", { league, isAuto });
}

export async function listMerchantTrades(
  filter: MerchantTradeFilter = {},
): Promise<MerchantTradeRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<MerchantTradeRecord[]>("merchant_list_trades", { filter });
  }
  return devFilterTrades(devReadTrades(), filter);
}

export async function addMerchantPurchase(
  input: AddPurchasePayload,
  rates?: CurrencyRates,
): Promise<MerchantTradeRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<MerchantTradeRecord>("merchant_add_purchase", { input });
  }
  const now = Math.floor(Date.now() / 1000);
  const all = devReadTrades();
  const nextId = all.reduce((m, r) => Math.max(m, r.id), 0) + 1;
  const { ex, div } = convertCurrency(input.priceAmount, input.priceCurrency, rates);
  const rec: MerchantTradeRecord = {
    id: nextId,
    accountName: "local",
    league: input.league,
    tradeId: `buy-${now}-${nextId}`,
    direction: "buy",
    tradedAt: input.tradedAt ?? now,
    itemName: input.itemName.trim(),
    itemBaseType: input.itemBaseType.trim(),
    itemCategory: input.itemCategory?.trim() || "Other",
    rarity: input.rarity || "Rare",
    iconUrl: input.iconUrl ?? "",
    stackSize: Math.max(1, input.stackSize ?? 1),
    priceAmount: input.priceAmount,
    priceCurrency: normalizeCurrency(input.priceCurrency),
    valueExalt: ex,
    valueDivine: div,
    counterparty: input.counterparty ?? "",
    itemJson: input.itemJson ?? "{}",
    reviewed: false,
    source: input.source ?? "manual",
    notes: input.notes ?? "",
    createdAt: now,
  };
  all.unshift(rec);
  devWriteTrades(all);
  return rec;
}

export async function updateMerchantTrade(
  input: UpdateTradePayload,
  rates?: CurrencyRates,
): Promise<MerchantTradeRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<MerchantTradeRecord>("merchant_update_trade", { input });
  }
  const all = devReadTrades();
  const idx = all.findIndex((t) => t.id === input.id);
  if (idx < 0) throw new Error(`Trade #${input.id} not found`);
  const { ex, div } = convertCurrency(input.priceAmount, input.priceCurrency, rates);
  const updated: MerchantTradeRecord = {
    ...all[idx],
    itemName: input.itemName.trim(),
    itemBaseType: input.itemBaseType.trim(),
    itemCategory: input.itemCategory.trim(),
    rarity: input.rarity,
    stackSize: Math.max(1, input.stackSize),
    priceAmount: input.priceAmount,
    priceCurrency: normalizeCurrency(input.priceCurrency),
    valueExalt: ex,
    valueDivine: div,
    notes: input.notes,
  };
  all[idx] = updated;
  devWriteTrades(all);
  return updated;
}

export async function deleteMerchantTrade(id: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("merchant_delete_trade", { id });
    return;
  }
  const next = devReadTrades().filter((t) => t.id !== id);
  devWriteTrades(next);
}

export async function toggleMerchantTradeReviewed(id: number, reviewed: boolean): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("merchant_toggle_reviewed", { id, reviewed });
    return;
  }
  const all = devReadTrades().map((t) => (t.id === id ? { ...t, reviewed } : t));
  devWriteTrades(all);
}

export async function fetchMerchantAnalytics(
  league: string,
  rates?: CurrencyRates,
): Promise<MerchantAnalytics> {
  if (isTauriRuntime()) {
    return tauriInvoke<MerchantAnalytics>("merchant_get_analytics", { league });
  }
  const trades = devFilterTrades(devReadTrades(), { league });
  return devComputeAnalytics(league, trades, rates);
}

export async function exportMerchantCsv(filter: MerchantTradeFilter = {}): Promise<string> {
  if (isTauriRuntime()) {
    return tauriInvoke<string>("merchant_export_csv", { filter });
  }
  const trades = devFilterTrades(devReadTrades(), filter);
  const header =
    "Date (UTC),Direction,League,Item Name,Base Type,Category,Rarity,Stack Size,Price Amount,Currency,Value (Exalt),Value (Divine),Counterparty,Reviewed,Source,Notes\n";
  const rows = trades.map((t) =>
    [
      new Date(t.tradedAt * 1000).toISOString(),
      t.direction,
      t.league,
      t.itemName,
      t.itemBaseType,
      t.itemCategory,
      t.rarity,
      String(t.stackSize),
      t.priceAmount.toFixed(2),
      t.priceCurrency,
      t.valueExalt !== null ? t.valueExalt.toFixed(2) : "",
      t.valueDivine !== null ? t.valueDivine.toFixed(3) : "",
      t.counterparty,
      t.reviewed ? "true" : "false",
      t.source,
      t.notes,
    ]
      .map((cell) =>
        /[,"\n\r]/.test(cell) ? `"${cell.replace(/"/g, '""')}"` : cell,
      )
      .join(","),
  );
  return header + rows.join("\n");
}

export async function parseClipboardItemText(rawText?: string): Promise<RichItemMetadata> {
  if (isTauriRuntime()) {
    return tauriInvoke<RichItemMetadata>("clipboard_parse_current_item", {
      rawText: rawText ?? null,
    });
  }
  let source = rawText?.trim() ?? "";
  if (!source && typeof navigator !== "undefined" && navigator.clipboard?.readText) {
    source = (await navigator.clipboard.readText()).trim();
  }
  const parsed = parsePoe2ClipboardText(source);
  if (!parsed) {
    throw new Error("Could not parse a PoE 2 item from text. Paste a Ctrl+C item block.");
  }
  return parsed;
}

export async function closePurchaseCaptureOverlay(refocusGame = true): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("close_purchase_capture", { refocusGame });
  }
}

// ---------------------------------------------------------------------------
// Dev Browser Preview Helpers (Zero fake rows; persists real user entries)
// ---------------------------------------------------------------------------

function normalizeCurrency(raw: string): string {
  const s = raw.trim().toLowerCase();
  if (s === "div" || s === "divine" || s === "divines") return "divine";
  if (s === "ex" || s === "exa" || s === "exalt" || s === "exalted") return "exalt";
  if (s === "c" || s === "ch" || s === "chaos") return "chaos";
  if (s === "an" || s === "annul" || s === "annulment") return "annul";
  return s || "exalt";
}

function convertCurrency(
  amount: number,
  currency: string,
  rates?: CurrencyRates,
): { ex: number | null; div: number | null } {
  const rate = rates?.divineToExalt;
  const d2e = rate && rate > 0 && Number.isFinite(rate) ? rate : null;
  const d2c = rates?.divineToChaos ?? null;
  const d2a = rates?.divineToAnnul ?? null;
  switch (normalizeCurrency(currency)) {
    case "divine":
      return { ex: d2e ? amount * d2e : null, div: amount };
    case "exalt":
      return { ex: amount, div: d2e ? amount / d2e : null };
    case "chaos": {
      const div = d2c ? amount / d2c : null;
      return { ex: div && d2e ? div * d2e : null, div };
    }
    case "annul": {
      const div = d2a ? amount / d2a : null;
      return { ex: div && d2e ? div * d2e : null, div };
    }
    default:
      return { ex: null, div: null };
  }
}

function devReadTrades(): MerchantTradeRecord[] {
  try {
    const raw = window.localStorage.getItem(DEV_TRADES_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as MerchantTradeRecord[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function devWriteTrades(list: MerchantTradeRecord[]): void {
  try {
    window.localStorage.setItem(DEV_TRADES_KEY, JSON.stringify(list));
  } catch {
    // ignore
  }
}

function devFilterTrades(
  trades: MerchantTradeRecord[],
  filter: MerchantTradeFilter,
): MerchantTradeRecord[] {
  return trades
    .filter((t) => {
      if (filter.league && filter.league !== "all" && t.league !== filter.league) return false;
      if (filter.direction && filter.direction !== "all" && t.direction !== filter.direction) {
        return false;
      }
      if (filter.currency && filter.currency !== "all" && t.priceCurrency !== filter.currency) {
        return false;
      }
      if (filter.hideReviewed && t.reviewed) return false;
      if (filter.search?.trim()) {
        const q = filter.search.trim().toLowerCase();
        const hay =
          `${t.itemName} ${t.itemBaseType} ${t.itemCategory} ${t.notes} ${t.itemJson}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    })
    .sort((a, b) => b.tradedAt - a.tradedAt || b.id - a.id);
}

function devComputeAnalytics(
  league: string,
  trades: MerchantTradeRecord[],
  rates?: CurrencyRates,
): MerchantAnalytics {
  const rate = rates?.divineToExalt;
  const d2e = rate && rate > 0 && Number.isFinite(rate) ? rate : 0;
  let totalSalesExalt = 0;
  let totalSalesDivine = 0;
  let totalSpentExalt = 0;
  let totalSpentDivine = 0;
  let salesCount = 0;
  let purchasesCount = 0;

  const daily = new Map<
    string,
    {
      day: string;
      salesExalt: number;
      spentExalt: number;
      netExalt: number;
      salesCount: number;
      buyCount: number;
    }
  >();
  const cats = new Map<
    string,
    { category: string; salesExalt: number; salesDivine: number; count: number }
  >();

  for (const t of trades) {
    const conv = convertCurrency(t.priceAmount, t.priceCurrency, rates);
    const ex = conv.ex ?? t.valueExalt ?? 0;
    const div = conv.div ?? t.valueDivine ?? (d2e > 0 ? ex / d2e : 0);
    const day = new Date(t.tradedAt * 1000).toISOString().slice(0, 10);
    const dEntry = daily.get(day) ?? {
      day,
      salesExalt: 0,
      spentExalt: 0,
      netExalt: 0,
      salesCount: 0,
      buyCount: 0,
    };

    if (t.direction === "sell") {
      salesCount += 1;
      totalSalesExalt += ex;
      totalSalesDivine += div;
      dEntry.salesExalt += ex;
      dEntry.salesCount += 1;
      const cKey = t.itemCategory || "Other";
      const cEntry = cats.get(cKey) ?? {
        category: cKey,
        salesExalt: 0,
        salesDivine: 0,
        count: 0,
      };
      cEntry.salesExalt += ex;
      cEntry.salesDivine += div;
      cEntry.count += 1;
      cats.set(cKey, cEntry);
    } else {
      purchasesCount += 1;
      totalSpentExalt += ex;
      totalSpentDivine += div;
      dEntry.spentExalt += ex;
      dEntry.buyCount += 1;
    }
    dEntry.netExalt = dEntry.salesExalt - dEntry.spentExalt;
    daily.set(day, dEntry);
  }

  const categoryBreakdown = Array.from(cats.values()).sort(
    (a, b) => b.salesExalt - a.salesExalt,
  );
  const dailySeries = Array.from(daily.values()).sort((a, b) => a.day.localeCompare(b.day));

  return {
    league,
    divineToExalt: d2e,
    totalSalesExalt,
    totalSalesDivine,
    totalSpentExalt,
    totalSpentDivine,
    netProfitExalt: totalSalesExalt - totalSpentExalt,
    netProfitDivine: totalSalesDivine - totalSpentDivine,
    avgSaleExalt: salesCount > 0 ? totalSalesExalt / salesCount : 0,
    avgSaleDivine: salesCount > 0 ? totalSalesDivine / salesCount : 0,
    salesCount,
    purchasesCount,
    topSoldCategory: categoryBreakdown[0]?.category ?? null,
    dailySeries,
    categoryBreakdown,
  };
}
