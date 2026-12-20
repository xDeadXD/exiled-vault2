import { SelectField } from "@/components/ui/SelectField";
import { PoeButton, PoePanel, PoePlate, PoeInputWell } from "@/components/poe2";
import { useEffect, useMemo, useRef, useState } from "react";
import * as echarts from "@/lib/charts";
import {
  AlertTriangle,
  BarChart3,
  Check,
  Clock,
  Download,
  Gem,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { PurchaseCaptureModal } from "@/components/merchant/PurchaseCaptureModal";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import { formatCompactNumber, formatSyncTimestamp } from "@/lib/formatPrice";
import { exportMerchantCsv } from "@/lib/merchant";
import { useAppStore } from "@/store/useAppStore";
import { useAuthStore } from "@/store/useAuthStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import { useMerchantStore } from "@/store/useMerchantStore";
import type { CoreCurrencyCode, MerchantTradeRecord } from "@/types/app";

type MerchantSubTab = "all" | "sell" | "buy" | "analytics";

function formatCountdown(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

function asGlyph(curr: string): CoreCurrencyCode {
  if (curr === "divine" || curr === "exalt" || curr === "chaos" || curr === "annul") {
    return curr;
  }
  return "exalt";
}

export function MerchantHistoryPanel() {
  const settings = useAppStore((s) => s.settings);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const authStatus = useAuthStore((s) => s.status);
  const rates = useEconomyStore((s) => s.ratesByLeague[settings.league]);

  const trades = useMerchantStore((s) => s.trades);
  const budget = useMerchantStore((s) => s.budget);
  const analytics = useMerchantStore((s) => s.analytics);
  const syncing = useMerchantStore((s) => s.syncing);
  const autoRefreshEnabled = useMerchantStore((s) => s.autoRefreshEnabled);
  const error = useMerchantStore((s) => s.error);
  const lastSyncResult = useMerchantStore((s) => s.lastSyncResult);

  const loadAll = useMerchantStore((s) => s.loadAll);
  const refreshBudget = useMerchantStore((s) => s.refreshBudget);
  const syncSales = useMerchantStore((s) => s.syncSales);
  const addPurchase = useMerchantStore((s) => s.addPurchase);
  const updateTrade = useMerchantStore((s) => s.updateTrade);
  const deleteTrade = useMerchantStore((s) => s.deleteTrade);
  const toggleReviewed = useMerchantStore((s) => s.toggleReviewed);
  const setAutoRefreshEnabled = useMerchantStore((s) => s.setAutoRefreshEnabled);
  const openPurchaseBar = useMerchantStore((s) => s.openPurchaseBar);
  const clearError = useMerchantStore((s) => s.clearError);

  const [subTab, setSubTab] = useState<MerchantSubTab>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [currencyFilter, setCurrencyFilter] = useState("all");
  const [hideReviewed, setHideReviewed] = useState(false);
  const [editingTrade, setEditingTrade] = useState<MerchantTradeRecord | null>(null);
  const [nowEpoch, setNowEpoch] = useState(() => Math.floor(Date.now() / 1000));
  const [toast, setToast] = useState<string | null>(null);

  const dailyChartRef = useRef<HTMLDivElement>(null);
  const catChartRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void loadAll(settings.league);
  }, [settings.league, loadAll]);

  // 1-second live countdown tick + optional 15-min auto-refresh scheduler
  useEffect(() => {
    const timer = window.setInterval(() => {
      const now = Math.floor(Date.now() / 1000);
      setNowEpoch(now);
      if (
        autoRefreshEnabled &&
        authStatus.connected &&
        !useMerchantStore.getState().syncing &&
        budget.remainingIn3h > 0 &&
        !budget.isLockedOut &&
        now >= budget.nextAutoAllowedAt
      ) {
        void syncSales(settings.league, true);
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, [
    autoRefreshEnabled,
    authStatus.connected,
    budget.remainingIn3h,
    budget.isLockedOut,
    budget.nextAutoAllowedAt,
    settings.league,
    syncSales,
  ]);

  // Periodic budget refresh when cooldown reaches 0
  useEffect(() => {
    const manualRem = Math.max(0, budget.nextManualAllowedAt - nowEpoch);
    if (manualRem === 0 && !budget.canSyncManual && budget.remainingIn3h > 0) {
      void refreshBudget(settings.league);
    }
  }, [budget.canSyncManual, budget.nextManualAllowedAt, budget.remainingIn3h, nowEpoch, refreshBudget, settings.league]);

  const manualRemaining = Math.max(
    0,
    budget.nextManualAllowedAt > 0
      ? budget.nextManualAllowedAt - nowEpoch
      : budget.manualCooldownRemainingSecs,
  );
  const autoRemaining = Math.max(
    0,
    budget.nextAutoAllowedAt > 0
      ? budget.nextAutoAllowedAt - nowEpoch
      : budget.autoCooldownRemainingSecs,
  );
  const lockoutRemaining = budget.isLockedOut
    ? Math.max(0, budget.nextManualAllowedAt - nowEpoch)
    : 0;
  const canManualSyncNow =
    authStatus.connected &&
    !syncing &&
    !budget.isLockedOut &&
    budget.remainingIn3h > 0 &&
    manualRemaining === 0;

  const filteredTrades = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return trades.filter((t) => {
      if (subTab === "sell" && t.direction !== "sell") return false;
      if (subTab === "buy" && t.direction !== "buy") return false;
      if (currencyFilter !== "all" && t.priceCurrency !== currencyFilter) return false;
      if (hideReviewed && t.reviewed) return false;
      if (q) {
        const hay =
          `${t.itemName} ${t.itemBaseType} ${t.itemCategory} ${t.counterparty} ${t.notes} ${t.itemJson}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [trades, subTab, currencyFilter, hideReviewed, searchQuery]);

  // Render Analytics ECharts when Analytics tab is active
  useEffect(() => {
    if (subTab !== "analytics") return;
    const dailyEl = dailyChartRef.current;
    const catEl = catChartRef.current;
    if (!dailyEl || !catEl) return;

    const dailyChart = echarts.init(dailyEl);
    const catChart = echarts.init(catEl);

    const series = analytics?.dailySeries ?? [];
    dailyChart.setOption({
      animation: true,
      backgroundColor: "transparent",
      tooltip: {
        trigger: "axis",
        backgroundColor: "#161412",
        borderColor: "#6E5D42",
        textStyle: { color: "#EDE5D5", fontSize: 12 },
      },
      legend: {
        top: 0,
        right: 8,
        textStyle: { color: "#C5BCB0", fontSize: 11 },
      },
      grid: { top: 34, right: 16, bottom: 28, left: 48 },
      xAxis: {
        type: "category",
        data: series.length > 0 ? series.map((d) => d.day) : ["No Trades Yet"],
        axisLine: { lineStyle: { color: "#2A251F" } },
        axisLabel: { color: "#857C6E", fontSize: 11 },
      },
      yAxis: {
        type: "value",
        axisLine: { show: true, lineStyle: { color: "#2A251F" } },
        splitLine: { lineStyle: { color: "#2A251F", type: "dashed" } },
        axisLabel: { color: "#857C6E", fontSize: 11, formatter: "{value}ex" },
      },
      series: [
        {
          name: "Sales (Ex)",
          type: "bar",
          barMaxWidth: 26,
          itemStyle: { color: "#6CE07E", borderRadius: [2, 2, 0, 0] },
          data: series.length > 0 ? series.map((d) => Number(d.salesExalt.toFixed(1))) : [0],
        },
        {
          name: "Purchases (Ex)",
          type: "bar",
          barMaxWidth: 26,
          itemStyle: { color: "#D99B38", borderRadius: [2, 2, 0, 0] },
          data: series.length > 0 ? series.map((d) => Number(d.spentExalt.toFixed(1))) : [0],
        },
      ],
    });

    const cats = analytics?.categoryBreakdown ?? [];
    const palette = [
      "#C8A86B",
      "#6CE07E",
      "#D99B38",
      "#B56B45",
      "#6FA3D2",
      "#A784C4",
      "#857C6E",
    ];
    if (cats.length === 0) {
      catChart.setOption({
        animation: false,
        backgroundColor: "transparent",
        series: [],
        graphic: [
          {
            type: "group",
            left: "center",
            top: "middle",
            children: [
              {
                type: "circle",
                shape: { cx: 6, cy: 0, r: 5.5 },
                style: { fill: "#9E8D72" },
              },
              {
                type: "text",
                left: 19,
                top: -6,
                style: {
                  text: "No Sales Data",
                  fill: "#EDE5D5",
                  font: "500 12.5px Inter, sans-serif",
                },
              },
            ],
          },
        ],
      });
    } else {
      catChart.setOption({
        animation: true,
        backgroundColor: "transparent",
        tooltip: {
          trigger: "item",
          backgroundColor: "#161412",
          borderColor: "#6E5D42",
          textStyle: { color: "#EDE5D5", fontSize: 12 },
          formatter: "{b}: {c} Ex ({d}%)",
        },
        legend: {
          orient: "vertical",
          right: 8,
          top: "middle",
          icon: "circle",
          itemWidth: 9,
          itemHeight: 9,
          textStyle: { color: "#C5BCB0", fontSize: 11.5 },
        },
        series: [
          {
            type: "pie",
            radius: ["54%", "78%"],
            center: ["36%", "50%"],
            label: { show: false },
            itemStyle: { borderColor: "#161412", borderWidth: 2 },
            data: cats.map((c, idx) => ({
              name: c.category,
              value: Number(c.salesExalt.toFixed(1)),
              itemStyle: { color: palette[idx % palette.length] },
            })),
          },
        ],
      });
    }

    const onResize = () => {
      dailyChart.resize();
      catChart.resize();
    };
    const obs = new ResizeObserver(onResize);
    obs.observe(dailyEl);
    obs.observe(catEl);

    return () => {
      obs.disconnect();
      dailyChart.dispose();
      catChart.dispose();
    };
  }, [subTab, analytics]);

  const handleExportCsv = async () => {
    try {
      const csv = await exportMerchantCsv({
        league: settings.league,
        direction: subTab === "sell" || subTab === "buy" ? subTab : "all",
        currency: currencyFilter,
        search: searchQuery,
        hideReviewed,
      });
      const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `exilevault2-merchant-${settings.league.toLowerCase().replace(/\s+/g, "-")}.csv`;
      a.click();
      URL.revokeObjectURL(url);
      setToast("Exported Merchant History CSV.");
      setTimeout(() => setToast(null), 2600);
    } catch {
      setToast("CSV export failed.");
    }
  };

  const rate = analytics?.divineToExalt ?? rates?.divineToExalt;
  const d2e = rate && rate > 0 && Number.isFinite(rate) ? rate : null;

  return (
    <div className="flex flex-1 flex-col gap-3.5">
      {/* Auth & Rate-Limit Protection Header Bar */}
      <PoePanel variant="recessed" className="poe-card flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2.5">
          <PoeButton
            variant="bronze"
            disabled={!canManualSyncNow}
            onClick={() => void syncSales(settings.league, false)}
            title={
              !authStatus.connected
                ? "Connect your GGG Account in Settings first"
                : budget.blockReason ?? "Sync Merchant Tab sales from pathofexile.com"
            }
            className="h-[32px]"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${syncing ? "animate-spin text-[#DFC38E]" : ""}`} />
            <span>{syncing ? "Syncing..." : "Sync GGG Sales"}</span>
          </PoeButton>

          {/* Rolling 3h Rate Budget & Cooldown Pill */}
          <div className="poe-inset inline-flex items-center gap-2 border border-[#2A251F] bg-[#110F0D] px-2.5 py-1 text-[11.5px] tabular-nums">
            <ShieldCheck className="h-3.5 w-3.5 text-[#74DF84]" />
            <span className="text-[#C5BCB0]">
              Budget:{" "}
              <strong
                className={
                  budget.remainingIn3h <= 2 ? "text-[#D99B38]" : "text-[#EDE5D5]"
                }
              >
                {budget.remainingIn3h}/{budget.maxPer3h}
              </strong>{" "}
              (3h)
            </span>
            <span className="h-3 w-px bg-[#2A251F]" />
            <Clock className="h-3 w-3 text-[#857C6E]" />
            <span className="text-[#857C6E]">
              {budget.isLockedOut
                ? `Lockout ${formatCountdown(lockoutRemaining)}`
                : manualRemaining > 0
                  ? `Manual ${formatCountdown(manualRemaining)}`
                  : autoRefreshEnabled && autoRemaining > 0
                    ? `Auto in ${formatCountdown(autoRemaining)}`
                    : "Ready"}
            </span>
          </div>

          <label className="poe-inset inline-flex cursor-pointer items-center gap-1.5 border border-[#2A251F] bg-[#110F0D] px-2.5 py-1 text-[11.5px] text-[#C5BCB0]">
            <input
              type="checkbox"
              checked={autoRefreshEnabled}
              onChange={(e) => setAutoRefreshEnabled(e.target.checked)}
              className="poe-check shrink-0"
            />
            <span>Auto-Sync (15m)</span>
          </label>
        </div>

        <div className="flex items-center gap-2">
          <PoeButton
            variant="bronze"
            onClick={() => openPurchaseBar(null, null)}
            className="h-[32px]"
          >
            <Plus className="h-3.5 w-3.5 text-[#D99B38]" />
            <span>Log Purchase ({settings.hotkeys.purchaseCapture})</span>
          </PoeButton>

          <PoeButton
            onClick={() => void handleExportCsv()}
            disabled={trades.length === 0}
            className="h-[32px]"
          >
            <Download className="h-3.5 w-3.5" />
            <span>CSV</span>
          </PoeButton>
        </div>
      </PoePanel>

      {/* Unauthenticated or Error Diagnostic Banner */}
      {!authStatus.connected && (
        <div className="poe-inset flex flex-wrap items-center justify-between gap-2 border border-[#593E20] bg-[#241A10] px-4 py-2.5 text-[12px]">
          <div className="flex items-center gap-2 text-[#EDE5D5]">
            <AlertTriangle className="h-4 w-4 shrink-0 text-[#D99B38]" />
            <span>
              Connect your GGG account to auto-sync PoE 2 Merchant Tab sales. Buyer purchases can be
              logged anytime via <code className="text-[#DFC38E]">{settings.hotkeys.purchaseCapture}</code>.
            </span>
          </div>
          <PoeButton
            variant="bronze"
            onClick={() => setActiveRoute("settings")}
          >
            Connect GGG Account
          </PoeButton>
        </div>
      )}

      {error && (
        <div className="poe-inset flex items-center justify-between gap-2 border border-[#5C2B2B] bg-[#281414] px-4 py-2 text-[12px] text-[#F0A4A4]">
          <span>{error}</span>
          <PoeButton
            size="xs"
            variant="ghost"
            onClick={clearError}
          >
            Dismiss
          </PoeButton>
        </div>
      )}

      {toast && (
        <div className="poe-inset flex items-center gap-2 border border-[#294D33] bg-[#1A3020] px-4 py-2 text-[12px] text-[#74DF84]">
          <Check className="h-3.5 w-3.5" />
          <span>{toast}</span>
        </div>
      )}

      {lastSyncResult && (
        <div className="text-[11px] text-[#857C6E] tabular-nums">
          Last GGG sync: {formatSyncTimestamp(lastSyncResult.syncedAt)} · Fetched{" "}
          {lastSyncResult.fetchedCount} sales ({lastSyncResult.newlyArchivedCount} newly archived)
        </div>
      )}

      {/* 5-Card KPI Strip */}
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-5">
        <div className="poe-inset border border-[#2A251F] bg-[#161412] px-3.5 py-3">
          <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
            Total Sales Value
          </div>
          <div className="mt-1 flex items-center gap-1.5 font-display text-[19px] font-semibold text-[#74DF84] tabular-nums">
            <span>{formatCompactNumber(analytics?.totalSalesDivine ?? 0)}</span>
            <CurrencyGlyph kind="divine" size={16} />
          </div>
          <div className="mt-0.5 text-[11px] text-[#857C6E] tabular-nums">
            {formatCompactNumber(analytics?.totalSalesExalt ?? 0)} Ex ·{" "}
            {analytics?.salesCount ?? 0} {(analytics?.salesCount ?? 0) === 1 ? "sale" : "sales"}
          </div>
        </div>

        <div className="poe-inset border border-[#2A251F] bg-[#161412] px-3.5 py-3">
          <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
            Total Spent
          </div>
          <div className="mt-1 flex items-center gap-1.5 font-display text-[19px] font-semibold text-[#D99B38] tabular-nums">
            <span>{formatCompactNumber(analytics?.totalSpentDivine ?? 0)}</span>
            <CurrencyGlyph kind="divine" size={16} />
          </div>
          <div className="mt-0.5 text-[11px] text-[#857C6E] tabular-nums">
            {formatCompactNumber(analytics?.totalSpentExalt ?? 0)} Ex ·{" "}
            {analytics?.purchasesCount ?? 0}{" "}
            {(analytics?.purchasesCount ?? 0) === 1 ? "buy" : "buys"}
          </div>
        </div>

        <div className="poe-inset border border-[#2A251F] bg-[#161412] px-3.5 py-3">
          <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
            Net Profit (Div / Ex)
          </div>
          <div
            className={`mt-1 flex items-center gap-1.5 font-display text-[19px] font-semibold tabular-nums ${
              (analytics?.netProfitExalt ?? 0) >= 0 ? "text-[#74DF84]" : "text-[#E05A5A]"
            }`}
          >
            <span>
              {(analytics?.netProfitDivine ?? 0) >= 0 ? "+" : ""}
              {formatCompactNumber(analytics?.netProfitDivine ?? 0)}
            </span>
            <CurrencyGlyph kind="divine" size={16} />
          </div>
          <div className="mt-0.5 text-[11px] text-[#857C6E] tabular-nums">
            {(analytics?.netProfitExalt ?? 0) >= 0 ? "+" : ""}
            {formatCompactNumber(analytics?.netProfitExalt ?? 0)} Ex
          </div>
        </div>

        <div className="poe-inset border border-[#2A251F] bg-[#161412] px-3.5 py-3">
          <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
            Avg Sale Value
          </div>
          <div className="mt-1 flex items-center gap-1.5 font-display text-[19px] font-semibold text-[#EDE5D5] tabular-nums">
            <span>{formatCompactNumber(analytics?.avgSaleExalt ?? 0)}</span>
            <CurrencyGlyph kind="exalt" size={16} />
          </div>
          <div className="mt-0.5 text-[11px] text-[#857C6E] tabular-nums">
            {formatCompactNumber(analytics?.avgSaleDivine ?? 0)} Div avg
          </div>
        </div>

        <div className="poe-inset border border-[#2A251F] bg-[#161412] px-3.5 py-3 col-span-2 lg:col-span-1">
          <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
            Top Sold Category
          </div>
          <div className="mt-1 truncate font-display text-[18px] font-semibold text-[#DFC38E]">
            {analytics?.topSoldCategory ?? "—"}
          </div>
          <div className="mt-0.5 text-[11px] text-[#857C6E] tabular-nums">
            {analytics?.categoryBreakdown[0]
              ? `${analytics.categoryBreakdown[0].count} items · ${formatCompactNumber(analytics.categoryBreakdown[0].salesExalt)} Ex`
              : "No sales archived"}
          </div>
        </div>
      </div>

      {/* Sub-Tabs & Filter Toolbar */}
      <PoePanel variant="recessed" className="poe-card flex flex-wrap items-center justify-between gap-2.5">
        <div className="poe-inset flex items-center gap-1 border border-[#2A251F] bg-[#110F0D] p-0.5">
          {(
            [
              { id: "all", label: `All Trades (${trades.length})` },
              {
                id: "sell",
                label: `Sales (${trades.filter((t) => t.direction === "sell").length})`,
              },
              {
                id: "buy",
                label: `Purchases (${trades.filter((t) => t.direction === "buy").length})`,
              },
              { id: "analytics", label: "Analytics" },
            ] as const
          ).map((tab) => (
            <PoeButton
              variant={subTab === tab.id ? "gold" : "iron"}
              key={tab.id}
              onClick={() => setSubTab(tab.id)}
            >
              {tab.id === "analytics" && <BarChart3 className="h-3.5 w-3.5 text-[#C2A677]" />}
              <span>{tab.label}</span>
            </PoeButton>
          ))}
        </div>

        {subTab !== "analytics" && (
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-[200px]">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
              <PoeInputWell
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search item, mod, notes..."
                className="poe-field h-[30px] w-full pr-2.5 pl-8"
              />
            </div>

            <SelectField
              compact
              ariaLabel="Filter by currency"
              value={currencyFilter}
              onChange={setCurrencyFilter}
              options={[
                { value: "all", label: "All Currencies" },
                { value: "divine", label: "Divine Orb" },
                { value: "exalt", label: "Exalted Orb" },
                { value: "chaos", label: "Chaos Orb" },
                { value: "annul", label: "Orb of Annulment" },
              ]}
            />

            <label className="poe-inset inline-flex cursor-pointer items-center gap-1.5 border border-[#2A251F] bg-[#110F0D] px-2.5 py-1 text-[11.5px] text-[#C5BCB0]">
              <input
                type="checkbox"
                checked={hideReviewed}
                onChange={(e) => setHideReviewed(e.target.checked)}
                className="poe-check shrink-0"
              />
              <span>Hide Reviewed</span>
            </label>
          </div>
        )}
      </PoePanel>

      {/* Analytics Sub-Tab */}
      {subTab === "analytics" ? (
        <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
          <PoePanel variant="recessed" className="poe-card">
            <h3 className="text-[13.5px] font-semibold text-[#EDE5D5]">
              Daily Sales vs Purchases ({settings.league})
            </h3>
            <p className="mt-0.5 text-[11.5px] text-[#857C6E]">
              {d2e ? `Live exchange rate on poe.ninja (1 Div = ${formatCompactNumber(d2e)} Ex).` : "Exchange prices are unavailable."}
            </p>
            <div ref={dailyChartRef} className="mt-2 h-[240px] w-full" />
          </PoePanel>

          <PoePanel variant="recessed" className="poe-card">
            <h3 className="text-[13.5px] font-semibold text-[#EDE5D5]">
              Sales Revenue by Item Category
            </h3>
            <p className="mt-0.5 text-[11.5px] text-[#857C6E]">
              Breakdown of archived Merchant Tab sales value across categories.
            </p>
            <div ref={catChartRef} className="mt-2 h-[240px] w-full" />
          </PoePanel>
        </div>
      ) : (
        /* Dense PoE Overlay II Trade Table */
        <PoePanel variant="recessed" className="poe-card poe-trade-ledger overflow-x-auto flex flex-1 flex-col">
          <div className="poe-strip grid grid-cols-[36px_64px_1fr_112px_138px_136px_68px] items-center px-3 py-2 text-[11.5px] font-medium text-[#857C6E]">
            <span title="Mark Reviewed">Rev</span>
            <span>Type</span>
            <span>Item (Hover for Mods)</span>
            <span>Category</span>
            <span className="text-right">Price</span>
            <span className="text-right">Time</span>
            <span className="text-right">Actions</span>
          </div>

          {filteredTrades.length === 0 ? (
            <div className="flex min-h-[180px] flex-1 flex-col items-center justify-center p-6 text-center">
              <p className="text-[13px] text-[#C5BCB0]">No merchant trades recorded yet.</p>
              <p className="mt-1 max-w-[460px] text-[12px] text-[#857C6E]">
                Click <strong>Sync GGG Sales</strong> after signing in, or press{" "}
                <code className="text-[#EDE5D5]">{settings.hotkeys.purchaseCapture}</code> after
                copying a bought item in Path of Exile 2 to log your first purchase.
              </p>
            </div>
          ) : (
            <div className="divide-y divide-[#231F1A]">
              {filteredTrades.map((trade) => {
                const exVal =
                  trade.valueExalt ??
                  (trade.priceCurrency === "exalt" ? trade.priceAmount :
                    trade.priceCurrency === "divine" && d2e ? trade.priceAmount * d2e : null);
                return (
                  <div
                    key={trade.id}
                    className={`grid grid-cols-[36px_64px_1fr_112px_138px_136px_68px] items-center px-3 py-2 text-[12.5px] transition-colors hover:bg-[#1F1C18] ${
                      trade.reviewed ? "opacity-45" : ""
                    }`}
                  >
                    <div>
                      <input
                        type="checkbox"
                        aria-label={`Mark ${trade.itemName} reviewed`}
                        checked={trade.reviewed}
                        onChange={(e) => void toggleReviewed(trade.id, e.target.checked)}
                        className="poe-check shrink-0"
                      />
                    </div>

                    <div>
                      <GainBadge variant={trade.direction === "sell" ? "gain" : "warn"}>
                        {trade.direction === "sell" ? "SELL" : "BUY"}
                      </GainBadge>
                    </div>

                    <div className="min-w-0 pr-3">
                      <PoEItemTooltip
                        name={trade.itemName}
                        baseType={trade.itemBaseType}
                        rarity={trade.rarity}
                        itemJson={trade.itemJson}
                      >
                        <div className="flex min-w-0 cursor-default items-center gap-2.5">
                          <div className="poe-inset flex h-[34px] w-[34px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#12100E] shadow-[inset_0_2px_6px_rgba(0,0,0,0.85)]">
                            <AssetImage
                              src={trade.iconUrl}
                              alt={trade.itemName}
                              width={26}
                              height={26}
                              className="h-[26px] w-[26px] object-contain"
                              fallback={<Gem className="h-4 w-4 text-[#6E5D42]" />}
                            />
                          </div>
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5">
                              <span
                                className={`truncate font-medium ${rarityTextClass(trade.rarity)}`}
                              >
                                {trade.itemName}
                              </span>
                              {trade.stackSize > 1 && (
                                <PoePlate className="tabular-nums">
                                  ×{trade.stackSize}
                                </PoePlate>
                              )}
                            </div>
                            <div className="truncate text-[11px] text-[#857C6E]">
                              {trade.itemBaseType && trade.itemBaseType !== trade.itemName
                                ? trade.itemBaseType
                                : trade.notes || trade.counterparty || trade.rarity}
                            </div>
                          </div>
                        </div>
                      </PoEItemTooltip>
                    </div>

                    <div className="truncate text-[11.5px] text-[#A49B8D]">
                      {trade.itemCategory}
                    </div>

                    <div className="text-right tabular-nums">
                      <div className="inline-flex items-center justify-end gap-1 font-semibold text-[#EDE5D5]">
                        <span>{formatCompactNumber(trade.priceAmount)}</span>
                        <CurrencyGlyph kind={asGlyph(trade.priceCurrency)} size={15} />
                      </div>
                      <div className="text-[10.5px] text-[#857C6E]">
                        {exVal === null ? "Unavailable" : `≈ ${formatCompactNumber(exVal)} Ex`}
                      </div>
                    </div>

                    <div className="text-right text-[11.5px] text-[#857C6E] tabular-nums">
                      {formatSyncTimestamp(trade.tradedAt)}
                    </div>

                    <div className="flex items-center justify-end gap-1">
                      <PoeButton
                        size="xs"
                        onClick={() => setEditingTrade(trade)}
                        title="Edit entry"
                        className="poe-icon-action"
                      >
                        <Pencil className="h-3.5 w-3.5" />
                      </PoeButton>
                      <PoeButton
                        size="xs"
                        variant="crimson"
                        onClick={() => void deleteTrade(trade.id, settings.league)}
                        title="Delete entry"
                        className="poe-icon-action"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </PoeButton>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </PoePanel>
      )}

      {editingTrade && (
        <PurchaseCaptureModal
          league={settings.league}
          editingTrade={editingTrade}
          onSavePurchase={async (p) => {
            await addPurchase(p);
          }}
          onUpdateTrade={async (patch) => {
            await updateTrade(patch, settings.league);
          }}
          onClose={() => setEditingTrade(null)}
        />
      )}
    </div>
  );
}
