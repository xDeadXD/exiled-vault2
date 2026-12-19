import { useEffect, useMemo, useRef, useState } from "react";
import * as echarts from "@/lib/charts";
import {
  Activity,
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Check,
  Crosshair,
  Eye,
  Gem,
  Layers,
  Plus,
  Radar,
  RefreshCw,
  Search,
  Settings2,
  SlidersHorizontal,
} from "lucide-react";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { BannerFiligree } from "@/components/ornaments/BannerFiligree";
import { OrnateFrame } from "@/components/ornaments/OrnateFrame";
import {
  ClipboardScanModal,
  StashHistoryModal,
} from "@/components/stash/StashHistoryModal";
import { StashSetupModal } from "@/components/stash/StashSetupModal";
import { TabDetectorDiagnosticsPanel } from "@/components/stash/TabDetectorDiagnosticsPanel";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import { SelectField } from "@/components/ui/SelectField";
import { POE2_STASH_TAB_ICONS } from "@/lib/assets";
import { formatCompactNumber, formatSyncTimestamp } from "@/lib/formatPrice";
import {
  normalizePresetName,
  STASH_PRESET_OPTIONS,
  STASH_TAB_LAYOUTS,
} from "@/lib/stash";
import { isTauriRuntime } from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { useAuthStore } from "@/store/useAuthStore";
import { useStashStore } from "@/store/useStashStore";
import type { StashOverlayCurrencyMode, StashPresetName } from "@/types/app";

type StashViewMode = "list" | "stashes";
type StashSortCol = "item" | "stash" | "units" | "unitValue" | "totalValue";
type DisplayDenom = "exalt" | "divine";

const DONUT_PALETTE = [
  "#C8A86B",
  "#6CE07E",
  "#D99B38",
  "#B56B45",
  "#6FA3D2",
  "#A784C4",
  "#5CB8B2",
  "#857C6E",
];

const SPECIALTY_OVERLAY_TABS = STASH_TAB_LAYOUTS.filter((t) => t.layoutKind === "specialty");

export function StashTrackerScreen() {
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const settings = useAppStore((s) => s.settings);
  const authStatus = useAuthStore((s) => s.status);
  const openGggLogin = useAuthStore((s) => s.openLogin);

  const setup = useStashStore((s) => s.setup);
  const snapshots = useStashStore((s) => s.snapshots);
  const activeSnapshot = useStashStore((s) => s.activeSnapshot);
  const clipboardItems = useStashStore((s) => s.clipboardItems);
  const overlayPayload = useStashStore((s) => s.overlayPayload);
  const syncProgress = useStashStore((s) => s.syncProgress);
  const syncing = useStashStore((s) => s.syncing);
  const error = useStashStore((s) => s.error);
  const toast = useStashStore((s) => s.toast);
  const inAppOverlayPreview = useStashStore((s) => s.inAppOverlayPreview);

  const loadLeague = useStashStore((s) => s.loadLeague);
  const saveSetup = useStashStore((s) => s.saveSetup);
  const setPreset = useStashStore((s) => s.setPreset);
  const toggleTabExcluded = useStashStore((s) => s.toggleTabExcluded);
  const syncNow = useStashStore((s) => s.syncNow);
  const selectSnapshot = useStashStore((s) => s.selectSnapshot);
  const deleteSnapshot = useStashStore((s) => s.deleteSnapshot);
  const setSessionBaseline = useStashStore((s) => s.setSessionBaseline);
  const scanClipboard = useStashStore((s) => s.scanClipboard);
  const deleteClipboardItem = useStashStore((s) => s.deleteClipboardItem);
  const setOverlayVisible = useStashStore((s) => s.setOverlayVisible);
  const setCalibrationMode = useStashStore((s) => s.setCalibrationMode);
  const setActiveOverlayTab = useStashStore((s) => s.setActiveOverlayTab);
  const setOverlayDisplayOptions = useStashStore((s) => s.setOverlayDisplayOptions);
  const setInAppOverlayPreview = useStashStore((s) => s.setInAppOverlayPreview);
  const refreshOverlayPayload = useStashStore((s) => s.refreshOverlayPayload);
  const setToast = useStashStore((s) => s.setToast);
  const clearError = useStashStore((s) => s.clearError);

  const [viewMode, setViewMode] = useState<StashViewMode>("list");
  const [denom, setDenom] = useState<DisplayDenom>("exalt");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedStashTab, setSelectedStashTab] = useState("all");
  const [showValueFilters, setShowValueFilters] = useState(false);
  const [minUnitValue, setMinUnitValue] = useState("0");
  const [sortCol, setSortCol] = useState<StashSortCol>("totalValue");
  const [sortDir, setSortDir] = useState<"asc" | "desc">("desc");

  const [setupOpen, setSetupOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [clipboardModalOpen, setClipboardModalOpen] = useState(false);
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false);

  const lineChartRef = useRef<HTMLDivElement>(null);
  const donutChartRef = useRef<HTMLDivElement>(null);
  const diagnosticsSectionRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (diagnosticsOpen) {
      diagnosticsSectionRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }, [diagnosticsOpen]);

  useEffect(() => {
    void loadLeague(settings.league);
  }, [settings.league, loadLeague]);

  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), 3200);
    return () => window.clearTimeout(id);
  }, [toast, setToast]);

  // ECharts: Stash Value Over Time + Value Breakdown Donut (honest empty states matching 03_stash_tracker.png)
  useEffect(() => {
    const lineEl = lineChartRef.current;
    const donutEl = donutChartRef.current;
    if (!lineEl || !donutEl) return;

    const lineChart = echarts.init(lineEl);
    const donutChart = echarts.init(donutEl);

    const chronological = [...snapshots].reverse();
    const hasSnapshots = chronological.length > 0;

    if (!hasSnapshots) {
      lineChart.setOption({
        animation: false,
        backgroundColor: "transparent",
        grid: { top: 20, right: 14, bottom: 28, left: 40 },
        xAxis: {
          type: "category",
          boundaryGap: false,
          data: ["Start", "Snapshot 1", "Snapshot 2", "Now"],
          axisLine: { lineStyle: { color: "#2A251F" } },
          axisTick: { show: true, alignWithLabel: true, lineStyle: { color: "#2A251F" } },
          axisLabel: {
            color: "#857C6E",
            fontSize: 11,
            fontFamily: "Inter, sans-serif",
            formatter: (val: string) => (val === "Start" || val === "Now" ? val : ""),
          },
        },
        yAxis: {
          type: "value",
          min: -1,
          max: 1,
          interval: 1,
          axisLine: { show: true, lineStyle: { color: "#2A251F" } },
          splitLine: { show: false },
          axisLabel: {
            color: "#857C6E",
            fontSize: 11,
            fontFamily: "Inter, sans-serif",
            formatter: (val: number) => (val === 0 ? (denom === "divine" ? "0d" : "0ex") : ""),
          },
        },
        series: [
          {
            type: "line",
            data: [0, 0, 0, 0],
            showSymbol: false,
            lineStyle: { color: "#B8A280", width: 1.75 },
          },
        ],
      });
    } else {
      const labels = chronological.map((s) =>
        new Date(s.capturedAt * 1000).toLocaleString("en-US", {
          month: "short",
          day: "numeric",
          hour: "2-digit",
          minute: "2-digit",
        }),
      );
      const values = chronological.map((s) =>
        Number((denom === "divine" ? s.totalValueDivine : s.totalValueExalt).toFixed(2)),
      );
      const suffix = denom === "divine" ? "d" : "ex";

      lineChart.setOption({
        animation: true,
        backgroundColor: "transparent",
        tooltip: {
          trigger: "axis",
          backgroundColor: "#161412",
          borderColor: "#6E5D42",
          textStyle: { color: "#EDE5D5", fontSize: 12 },
          formatter: (params: unknown) => {
            const list = Array.isArray(params) ? params : [params];
            const first = list[0] as { name?: string; value?: number } | undefined;
            if (!first) return "";
            return `<div style="font-size:11px;color:#857C6E">${first.name ?? ""}</div><div style="font-weight:600;margin-top:2px">${formatCompactNumber(Number(first.value ?? 0))}${suffix}</div>`;
          },
        },
        grid: { top: 20, right: 16, bottom: 28, left: 48 },
        xAxis: {
          type: "category",
          boundaryGap: false,
          data: labels,
          axisLine: { lineStyle: { color: "#2A251F" } },
          axisTick: { show: true, lineStyle: { color: "#2A251F" } },
          axisLabel: { color: "#857C6E", fontSize: 10.5 },
        },
        yAxis: {
          type: "value",
          axisLine: { show: true, lineStyle: { color: "#2A251F" } },
          splitLine: { lineStyle: { color: "#25201A", type: "dashed" } },
          axisLabel: {
            color: "#857C6E",
            fontSize: 10.5,
            formatter: (v: number) => `${formatCompactNumber(v)}${suffix}`,
          },
        },
        series: [
          {
            type: "line",
            smooth: 0.25,
            data: values,
            symbol: "circle",
            symbolSize: values.length === 1 ? 8 : 6,
            itemStyle: { color: "#DFC38E", borderColor: "#161412", borderWidth: 1.5 },
            lineStyle: { color: "#C8A86B", width: 2 },
            markLine:
              values.length === 1
                ? {
                    silent: true,
                    symbol: "none",
                    lineStyle: { color: "#B8A280", width: 1.5, type: "solid", opacity: 0.75 },
                    label: { show: false },
                    data: [{ yAxis: values[0] }],
                  }
                : undefined,
            areaStyle: {
              color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [
                { offset: 0, color: "rgba(200, 168, 107, 0.28)" },
                { offset: 1, color: "rgba(200, 168, 107, 0.01)" },
              ]),
            },
          },
        ],
      });
    }

    const breakdown = (activeSnapshot?.categoryBreakdown ?? []).filter(
      (c) => c.totalValueExalt > 0,
    );
    if (breakdown.length === 0) {
      donutChart.setOption({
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
                  text: "No Data",
                  fill: "#EDE5D5",
                  font: "500 12.5px Inter, sans-serif",
                },
              },
            ],
          },
        ],
      });
    } else {
      const suffix = denom === "divine" ? " Div" : " Ex";
      donutChart.setOption({
        animation: true,
        backgroundColor: "transparent",
        tooltip: {
          trigger: "item",
          backgroundColor: "#161412",
          borderColor: "#6E5D42",
          textStyle: { color: "#EDE5D5", fontSize: 12 },
          formatter: (p: unknown) => {
            const item = p as { name?: string; value?: number; percent?: number };
            return `${item.name ?? ""}: <b>${formatCompactNumber(Number(item.value ?? 0))}${suffix}</b> (${item.percent ?? 0}%)`;
          },
        },
        legend: {
          orient: "vertical",
          right: 6,
          top: "middle",
          icon: "circle",
          itemWidth: 9,
          itemHeight: 9,
          textStyle: { color: "#C5BCB0", fontSize: 11.5 },
        },
        series: [
          {
            type: "pie",
            radius: ["56%", "78%"],
            center: ["34%", "50%"],
            label: { show: false },
            itemStyle: { borderColor: "#161412", borderWidth: 2 },
            data: breakdown.map((c, idx) => ({
              name: c.category,
              value: Number(
                (denom === "divine" ? c.totalValueDivine : c.totalValueExalt).toFixed(2),
              ),
              itemStyle: { color: DONUT_PALETTE[idx % DONUT_PALETTE.length] },
            })),
          },
        ],
      });
    }

    const onResize = () => {
      lineChart.resize();
      donutChart.resize();
    };
    const observer = new ResizeObserver(onResize);
    observer.observe(lineEl);
    observer.observe(donutEl);

    return () => {
      observer.disconnect();
      lineChart.dispose();
      donutChart.dispose();
    };
  }, [snapshots, activeSnapshot, denom]);

  const handleSort = (col: StashSortCol) => {
    if (sortCol === col) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortCol(col);
      setSortDir("desc");
    }
  };

  const renderSortIcon = (col: StashSortCol) => {
    if (sortCol !== col) return null;
    return sortDir === "desc" ? (
      <ArrowDown className="ml-1 inline h-3 w-3 text-[#C2A677]" />
    ) : (
      <ArrowUp className="ml-1 inline h-3 w-3 text-[#C2A677]" />
    );
  };

  const minValNum = Math.max(0, Number.parseFloat(minUnitValue) || 0);

  const filteredItems = useMemo(() => {
    const items = activeSnapshot?.items ?? [];
    const q = searchQuery.trim().toLowerCase();
    const list = items.filter((it) => {
      if (selectedStashTab !== "all" && it.tabName !== selectedStashTab) return false;
      if (minValNum > 0 && it.totalValueExalt < minValNum) return false;
      if (q) {
        const hay = `${it.name} ${it.baseType} ${it.tabName} ${it.category}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    const mult = sortDir === "desc" ? -1 : 1;
    return [...list].sort((a, b) => {
      switch (sortCol) {
        case "item":
          return a.name.localeCompare(b.name) * mult;
        case "stash":
          return a.tabName.localeCompare(b.tabName) * mult;
        case "units":
          return (a.stackSize - b.stackSize) * mult;
        case "unitValue":
          return (a.unitValueExalt - b.unitValueExalt) * mult;
        case "totalValue":
        default:
          return (a.totalValueExalt - b.totalValueExalt) * mult;
      }
    });
  }, [activeSnapshot, searchQuery, selectedStashTab, minValNum, sortCol, sortDir]);

  const groupedByStash = useMemo(() => {
    const metaByName = new Map(
      (activeSnapshot?.availableTabs ?? []).map((t) => [t.tabName, t]),
    );
    const map = new Map<
      string,
      {
        tabName: string;
        stashKind: string;
        specialtyTabKey: string;
        included: boolean;
        items: typeof filteredItems;
        totalEx: number;
        totalDiv: number;
      }
    >();

    // Keep unchecked tabs visible in STASHES view so user can re-enable them with 1 click!
    for (const meta of activeSnapshot?.availableTabs ?? []) {
      map.set(meta.tabName, {
        tabName: meta.tabName,
        stashKind: meta.stashKind,
        specialtyTabKey: meta.specialtyTabKey,
        included: meta.included,
        items: [],
        totalEx: meta.totalValueExalt,
        totalDiv: meta.totalValueDivine,
      });
    }

    for (const it of filteredItems) {
      const meta = metaByName.get(it.tabName);
      const existing = map.get(it.tabName) ?? {
        tabName: it.tabName,
        stashKind: it.stashKind || "player",
        specialtyTabKey: it.specialtyTabKey || "",
        included: meta?.included ?? true,
        items: [],
        totalEx: 0,
        totalDiv: 0,
      };
      existing.items.push(it);
      map.set(it.tabName, existing);
    }

    return Array.from(map.values()).sort((a, b) => b.totalEx - a.totalEx);
  }, [activeSnapshot, filteredItems]);

  const availableTabs = activeSnapshot?.tabs ?? [];
  const availableTabMeta = activeSnapshot?.availableTabs ?? [];
  const activePreset = normalizePresetName(setup.presetName);
  const totalDisplayValue = activeSnapshot
    ? denom === "divine"
      ? activeSnapshot.summary.totalValueDivine
      : activeSnapshot.summary.totalValueExalt
    : 0;

  const isOverlayActive = isTauriRuntime()
    ? Boolean(overlayPayload?.visible)
    : inAppOverlayPreview;

  const activeOverlayTabKey = overlayPayload?.activeTab ?? "abyss";

  const handleToggleViewInGame = async () => {
    if (isTauriRuntime()) {
      await setOverlayVisible(!overlayPayload?.visible, settings.league);
    } else {
      setInAppOverlayPreview(!inAppOverlayPreview, false);
    }
  };

  const handleCalibrateOverlay = async () => {
    if (isTauriRuntime()) {
      await setCalibrationMode(true, settings.league);
    } else {
      setInAppOverlayPreview(true, true);
    }
  };

  const handleSelectOverlayTab = async (tabKeyOrName: string, openPreviewIfInBrowser = false) => {
    await setActiveOverlayTab(settings.league, tabKeyOrName);
    if (isTauriRuntime()) {
      if (openPreviewIfInBrowser && !overlayPayload?.visible) {
        await setOverlayVisible(true, settings.league);
      }
    } else if (openPreviewIfInBrowser) {
      setInAppOverlayPreview(true, false);
    }
  };

  const handleToggleTabGrid = async (tabName: string, nextGrid: 12 | 24) => {
    await saveSetup({
      ...setup,
      tabGridTypes: {
        ...setup.tabGridTypes,
        [tabName]: nextGrid,
      },
    });
  };

  const showSetupBanner = !setup.setupCompleted;
  const isUnitPriceOnly = setup.trackingMode === "unit_prices_only";
  const needsMerchantRefresh =
    activePreset !== "Player Stash" &&
    activeSnapshot !== null &&
    !activeSnapshot.hasMerchantItems;

  return (
    <div className="flex h-full flex-col gap-3.5 overflow-y-auto p-5">
      {/* OrnateFrame Header Box matching 03_stash_tracker.png */}
      <OrnateFrame innerClassName="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
        <div>
          <h1 className="font-display text-[25px] font-semibold leading-tight text-[#EDE5D5]">
            Stash Tracker
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[#857C6E]">
            See your full stash value. Complete item breakdown &amp; live specialty slot overlays.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <SelectField
            ariaLabel="Stash profile preset"
            value={activePreset}
            onChange={(val) => void setPreset(settings.league, val as StashPresetName)}
            wrapperClassName="min-w-[228px]"
            options={STASH_PRESET_OPTIONS.map((p) => ({
              value: p,
              label: `Preset: ${p}`,
            }))}
          />

          <button
            type="button"
            onClick={() => setSetupOpen(true)}
            title="Set up 10 Specialty Public Stash Tabs"
            className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
          >
            <Settings2 className="h-4 w-4" />
          </button>

          <button
            type="button"
            onClick={() => setClipboardModalOpen(true)}
            title={`Manual Clipboard Scan (${settings.hotkeys.stashClipboardScan})`}
            className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
          >
            <Plus className="h-4 w-4" />
          </button>

          <button
            type="button"
            disabled={syncing}
            onClick={() => void syncNow(settings.league, false)}
            title="Capture New Stash Snapshot Now"
            className="flex h-[34px] w-[34px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5] disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${syncing ? "animate-spin text-[#DFC38E]" : ""}`} />
          </button>
        </div>
      </OrnateFrame>

      {/* Live Multi-Tab Sync Progress Strip */}
      {syncing && syncProgress && (
        <div className="flex items-center justify-between gap-3 rounded-[4px] border border-[#6E5D42]/80 bg-[#1B1712] px-4 py-2 text-[12px] text-[#EDE5D5]">
          <div className="flex items-center gap-2.5">
            <RefreshCw className="h-3.5 w-3.5 animate-spin text-[#DFC38E]" />
            <span>{syncProgress.message}</span>
          </div>
          {syncProgress.total > 0 && (
            <div className="flex items-center gap-2 tabular-nums">
              <div className="h-1.5 w-28 overflow-hidden rounded-full bg-[#2A251F]">
                <div
                  className="h-full bg-[#C8A86B] transition-all"
                  style={{
                    width: `${Math.min(100, Math.round((syncProgress.current / syncProgress.total) * 100))}%`,
                  }}
                />
              </div>
              <span className="text-[11px] text-[#A48B62]">
                {syncProgress.current}/{syncProgress.total}
              </span>
            </div>
          )}
        </div>
      )}

      {/* Amber Setup Callout Banner with top/bottom filigree matching 03_stash_tracker.png */}
      {showSetupBanner && (
        <div className="relative flex flex-wrap items-center justify-between gap-3 rounded-[4px] border border-[#593E20] bg-[#241A10] px-4 py-3">
          <BannerFiligree edge="top" />
          <BannerFiligree edge="bottom" />
          <div className="flex items-center gap-2.5">
            <AlertTriangle className="h-4 w-4 shrink-0 text-[#D99B38]" />
            <span className="text-[13px] text-[#EDE5D5]">
              Complete stash setup to track actual items and quantities for this profile.
            </span>
          </div>
          <button
            type="button"
            onClick={() => setSetupOpen(true)}
            className="rounded-[3px] border border-[#6E5D42] bg-[#1A140F] px-3.5 py-1.5 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#2A2117]"
          >
            Complete Setup
          </button>
        </div>
      )}

      {/* Honest Unit-Price-Only Mode Banner (Private Stashes — Zero Public Tabs Required) */}
      {setup.setupCompleted && isUnitPriceOnly && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-[4px] border border-[#3B3328] bg-[#191612] px-4 py-2 text-[12px] text-[#C5BCB0]">
          <div className="flex items-center gap-2">
            <Eye className="h-3.5 w-3.5 shrink-0 text-[#C8A86B]" />
            <span>
              <strong className="text-[#EDE5D5]">Unit-Price-Only Mode</strong> active — your tabs
              stay 100% private while specialty slot overlays show live poe.ninja unit prices.
            </span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void handleToggleViewInGame()}
              className="rounded-[3px] border border-[#6E5D42] bg-[#262018] px-2.5 py-1 text-[11px] font-medium text-[#EDE5D5] hover:bg-[#332A1F]"
            >
              {isOverlayActive ? "Hide Slot Overlay" : "Open Slot Overlay"}
            </button>
            <button
              type="button"
              onClick={() => setSetupOpen(true)}
              className="text-[11.5px] text-[#A48B62] underline hover:text-[#EDE5D5]"
            >
              Enable Quantities
            </button>
          </div>
        </div>
      )}

      {/* Merchant Refresh Hint when switching preset to include Merchant tabs */}
      {needsMerchantRefresh && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-[4px] border border-[#4A3B24] bg-[#1D1710] px-4 py-2 text-[12px] text-[#DFC38E]">
          <span>
            This snapshot was captured under <strong>Player Stash</strong>. Click Refresh to include
            async Merchant Tabs (Instant Buyout).
          </span>
          <button
            type="button"
            disabled={syncing}
            onClick={() => void syncNow(settings.league, false)}
            className="rounded-[3px] border border-[#6E5D42] bg-[#2D2418] px-2.5 py-1 text-[11px] font-medium text-[#EDE5D5] hover:bg-[#3B3020] disabled:opacity-50"
          >
            Refresh with Merchant Tabs
          </button>
        </div>
      )}

      {activeSnapshot?.warning && (
        <div className="flex items-center justify-between gap-2 rounded-[4px] border border-[#593E20] bg-[#221910] px-4 py-2 text-[12px] text-[#E6C080]">
          <div className="flex items-center gap-2">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
            <span>{activeSnapshot.warning}</span>
          </div>
          <button
            type="button"
            onClick={() => setSetupOpen(true)}
            className="shrink-0 text-[11.5px] underline hover:text-[#EDE5D5]"
          >
            Configure Tabs
          </button>
        </div>
      )}

      {error && (
        <div className="flex items-center justify-between gap-2 rounded-[4px] border border-[#5C2B2B] bg-[#281414] px-4 py-2 text-[12px] text-[#F0A4A4]">
          <span>{error}</span>
          <button type="button" onClick={clearError} className="text-[11px] underline">
            Dismiss
          </button>
        </div>
      )}

      {toast && (
        <div className="flex items-center gap-2 rounded-[4px] border border-[#294D33] bg-[#1A3020] px-4 py-2 text-[12px] text-[#74DF84]">
          <Check className="h-3.5 w-3.5" />
          <span>{toast}</span>
        </div>
      )}

      {/* 2-Column ECharts Row matching 03_stash_tracker.png */}
      <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
        <section className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
          <div className="flex items-start justify-between gap-2">
            <div>
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Stash Value Over Time</h2>
              <p className="mt-0.5 text-[11.5px] text-[#857C6E]">
                Total stash value across snapshots ({activePreset}).
              </p>
            </div>
            <div className="flex items-center gap-2">
              <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D] text-[10.5px]">
                <button
                  type="button"
                  onClick={() => setDenom("exalt")}
                  className={`px-2 py-0.5 ${
                    denom === "exalt" ? "bg-[#3E362A] text-[#EDE5D5]" : "text-[#857C6E]"
                  }`}
                >
                  Ex
                </button>
                <button
                  type="button"
                  onClick={() => setDenom("divine")}
                  className={`border-l border-[#2A251F] px-2 py-0.5 ${
                    denom === "divine" ? "bg-[#3E362A] text-[#EDE5D5]" : "text-[#857C6E]"
                  }`}
                >
                  Div
                </button>
              </div>
              <div className="flex items-center gap-1.5 text-[15px] font-semibold text-[#EDE5D5] tabular-nums">
                <span>
                  {totalDisplayValue > 0 ? `${formatCompactNumber(totalDisplayValue)}×` : "0×"}
                </span>
                <CurrencyGlyph kind={denom} size={16} />
              </div>
            </div>
          </div>
          <div ref={lineChartRef} className="mt-2 h-[188px] w-full" />
        </section>

        <section className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
          <div className="flex items-start justify-between">
            <div>
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Value Breakdown</h2>
              <p className="mt-0.5 text-[11.5px] text-[#857C6E]">
                Value distribution by item category.
              </p>
            </div>
            {activeSnapshot && (
              <span className="text-[11px] text-[#857C6E] tabular-nums">
                {activeSnapshot.summary.itemCount}{" "}
                {activeSnapshot.summary.itemCount === 1 ? "item" : "items"} ·{" "}
                {activeSnapshot.summary.tabCount}{" "}
                {activeSnapshot.summary.tabCount === 1 ? "tab" : "tabs"}
              </span>
            )}
          </div>
          <div ref={donutChartRef} className="mt-2 h-[188px] w-full" />
        </section>
      </div>

      {/* Specialty Stash Overlay Bar (Works 100% Private via Live poe.ninja + Auto-Sync Toggle) */}
      <section className="rounded-[4px] border border-[#2A251F] bg-[#161412] px-4 py-3">
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div className="flex items-center gap-2">
            <Layers className="h-4 w-4 text-[#C8A86B]" />
            <h2 className="text-[13px] font-semibold text-[#EDE5D5]">
              Specialty Stash Slot Price Overlay
            </h2>
            <span className="hidden text-[11px] text-[#857C6E] md:inline">
              Click any tab to preview or lock in-game ({settings.hotkeys.stashOverlayPrevTab} /{" "}
              {settings.hotkeys.stashOverlayNextTab})
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {/* Auto-detect in Hideout vs Manual Hotkey Only Selector */}
            <div
              role="group"
              aria-label="Stash Overlay Mode"
              className="inline-flex items-center overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D] text-[11px]"
            >
              <button
                type="button"
                onClick={() =>
                  void setOverlayDisplayOptions(settings.league, { autoDetect: true })
                }
                title="Automatically detects your open PoE 2 specialty stash panel in Hideout and hides when closed."
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 transition-colors ${
                  setup.stashAutoDetect
                    ? "bg-[#1A3020] font-medium text-[#74DF84]"
                    : "text-[#857C6E] hover:text-[#EDE5D5]"
                }`}
              >
                <Radar className="h-3.5 w-3.5" />
                <span>Auto-detect in Hideout</span>
              </button>
              <button
                type="button"
                onClick={() =>
                  void setOverlayDisplayOptions(settings.league, { autoDetect: false })
                }
                title={`Manual Hotkey Only (${settings.hotkeys.toggleStashOverlay}) — zero passive screen checks`}
                className={`border-l border-[#2A251F] px-2.5 py-1 transition-colors ${
                  !setup.stashAutoDetect
                    ? "bg-[#3E362A] font-medium text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#EDE5D5]"
                }`}
              >
                Manual Hotkey Only
              </button>
            </div>

            {settings.developerMode && (
              <button
                type="button"
                onClick={() => setDiagnosticsOpen((v) => !v)}
                title="Toggle Live Tab Detector Diagnostics"
                className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  diagnosticsOpen
                    ? "border-[#D99B38] bg-[#241A10] text-[#D99B38]"
                    : "border-[#2A251F] bg-[#110F0D] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                }`}
              >
                <Activity className="h-3.5 w-3.5" />
                <span>Diagnostics</span>
              </button>
            )}

            {/* Currency Mode Toggle (Auto | Div | Ex) */}
            <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D] text-[10.5px]">
              {(["auto", "divine", "exalt"] as StashOverlayCurrencyMode[]).map((mode, idx) => (
                <button
                  key={mode}
                  type="button"
                  onClick={() =>
                    void setOverlayDisplayOptions(settings.league, { currencyMode: mode })
                  }
                  className={`px-2 py-1 capitalize transition-colors ${
                    idx > 0 ? "border-l border-[#2A251F]" : ""
                  } ${
                    setup.overlayCurrencyMode === mode
                      ? "bg-[#3E362A] font-medium text-[#EDE5D5]"
                      : "text-[#857C6E] hover:text-[#C5BCB0]"
                  }`}
                >
                  {mode === "divine" ? "Div" : mode === "exalt" ? "Ex" : "Auto"}
                </button>
              ))}
            </div>
          </div>
        </div>

        {/* Clickable Specialty Tab Chips (immediately selects tab for overlay & preview) */}
        <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
          {SPECIALTY_OVERLAY_TABS.map((tab) => {
            const isSelected = activeOverlayTabKey === tab.tabKey;
            const iconUrl = POE2_STASH_TAB_ICONS[tab.tabKey] ?? tab.iconUrl;
            const shortName =
              tab.tabKey === "socketables" ? "Socketables" : tab.displayName;
            return (
              <button
                key={tab.tabKey}
                type="button"
                onClick={() => void handleSelectOverlayTab(tab.tabKey, false)}
                onDoubleClick={() => void handleSelectOverlayTab(tab.tabKey, true)}
                title={`Select ${tab.displayName} for Stash Slot Overlay (double-click to open preview)`}
                className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2.5 py-1 text-[11.5px] transition-colors ${
                  isSelected
                    ? "border-[#8C7653] bg-[#2D251A] font-medium text-[#EDE5D5]"
                    : "border-[#2A251F] bg-[#110F0D] text-[#B8B0A3] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                }`}
              >
                <AssetImage
                  src={iconUrl}
                  alt={tab.displayName}
                  width={16}
                  height={16}
                  className="h-4 w-4 shrink-0 object-contain"
                  fallback={<Layers className="h-3 w-3 text-[#857C6E]" />}
                />
                <span>{shortName}</span>
                {tab.measuredFromScreenshot && (
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${
                      isSelected ? "bg-[#74DF84]" : "bg-[#6E5D42]/80"
                    }`}
                    title="Supports live in-game price badges & automatic tab detection"
                  />
                )}
              </button>
            );
          })}
        </div>

        {/* Toggleable Inline Live Tab Detector Diagnostics Panel */}
        {settings.developerMode && diagnosticsOpen && (
          <div ref={diagnosticsSectionRef} className="mt-3 border-t border-[#2A251F] pt-3">
            <TabDetectorDiagnosticsPanel
              league={settings.league}
              activeTabKey={activeOverlayTabKey}
              activeTabName={
                SPECIALTY_OVERLAY_TABS.find((t) => t.tabKey === activeOverlayTabKey)?.displayName ??
                activeOverlayTabKey
              }
              activeTabIsSpecialty={SPECIALTY_OVERLAY_TABS.some(
                (t) => t.tabKey === activeOverlayTabKey,
              )}
              onClose={() => setDiagnosticsOpen(false)}
              onFingerprintChanged={(_tabs, msg) => setToast(msg)}
              onCalibrationUpdated={(res) => {
                void refreshOverlayPayload(settings.league);
                setToast(
                  `Auto-Calibrated canonical stash pane on ${res.matchedTabName} (${Math.round(
                    res.similarity * 100,
                  )}%).`,
                );
              }}
            />
          </div>
        )}
      </section>

      {/* Snapshot Details Panel matching 03_stash_tracker.png */}
      <section className="flex flex-1 flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3.5">
            <div>
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Snapshot Details</h2>
              <p className="mt-0.5 text-[11.5px] text-[#857C6E] tabular-nums">
                {activeSnapshot
                  ? `Captured ${formatSyncTimestamp(activeSnapshot.summary.capturedAt)} · ${activeSnapshot.summary.providerSummary}`
                  : `No snapshot captured yet for ${settings.league}.`}
              </p>
            </div>
            <button
              type="button"
              onClick={() => setHistoryOpen(true)}
              className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-1.5 text-[12px] text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5]"
            >
              View History{snapshots.length > 0 ? ` (${snapshots.length})` : ""}
            </button>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {/* LIST | STASHES segmented toggle */}
            <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D]">
              <button
                type="button"
                onClick={() => setViewMode("list")}
                className={`px-3 py-1.5 text-[11px] font-semibold tracking-wider transition-colors ${
                  viewMode === "list"
                    ? "bg-[#3E362A] text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                LIST
              </button>
              <button
                type="button"
                onClick={() => setViewMode("stashes")}
                className={`border-l border-[#2A251F] px-3 py-1.5 text-[11px] font-semibold tracking-wider transition-colors ${
                  viewMode === "stashes"
                    ? "bg-[#3E362A] text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                STASHES
              </button>
            </div>

            <button
              type="button"
              onClick={() => void handleCalibrateOverlay()}
              title="Calibrate In-Game Specialty Stash / 12×12 / 24×24 Alignment"
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1.5 text-[12px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Crosshair className="h-3.5 w-3.5 text-[#D99B38]" />
              <span>Calibrate</span>
            </button>

            <button
              type="button"
              onClick={() => void handleToggleViewInGame()}
              title={`Toggle Click-Through Stash Slot Price Overlay (${settings.hotkeys.toggleStashOverlay})`}
              className={`inline-flex items-center gap-1.5 rounded-[3px] border px-3 py-1.5 text-[12px] transition-colors ${
                isOverlayActive
                  ? "border-[#6E5D42] bg-[#3E362A]/75 text-[#EDE5D5]"
                  : "border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
              }`}
            >
              <Eye className="h-3.5 w-3.5" />
              <span>{isOverlayActive ? "Overlay Active" : "View In-Game"}</span>
            </button>
          </div>
        </div>

        {/* Per-Tab Include/Exclude Checkboxes (Instant Recalculation Without Re-Querying GGG) */}
        {availableTabMeta.length > 0 && (
          <div className="mt-3 flex flex-wrap items-center gap-2 rounded-[3px] border border-[#26221C] bg-[#12100E] px-3 py-2">
            <span className="text-[11px] font-medium tracking-wider text-[#857C6E] uppercase">
              Included Tabs:
            </span>
            {availableTabMeta.map((tab) => (
              <label
                key={tab.tabName}
                className={`inline-flex cursor-pointer items-center gap-1.5 rounded-[3px] border px-2 py-0.5 text-[11.5px] transition-colors ${
                  tab.included
                    ? "border-[#4A4033] bg-[#1F1C18] text-[#EDE5D5]"
                    : "border-[#25211C] bg-[#141210] text-[#7D7568] opacity-70"
                }`}
              >
                <input
                  type="checkbox"
                  checked={tab.included}
                  onChange={() => void toggleTabExcluded(settings.league, tab.tabName)}
                  className="h-3.5 w-3.5 accent-[#8C7653]"
                />
                <span>{tab.tabName}</span>
                {activePreset === "Player + Merchant Stash" && (
                  <span
                    className={`rounded-[2px] px-1 text-[9.5px] uppercase ${
                      tab.stashKind === "merchant"
                        ? "bg-[#2C2014] text-[#DF9F4B]"
                        : "bg-[#1A2920] text-[#74DF84]"
                    }`}
                  >
                    {tab.stashKind === "merchant" ? "M" : "P"}
                  </span>
                )}
                <span className="text-[10.5px] text-[#A48B62] tabular-nums">
                  {formatCompactNumber(
                    denom === "divine" ? tab.totalValueDivine : tab.totalValueExalt,
                  )}
                  {denom === "divine" ? "d" : "ex"}
                </span>
              </label>
            ))}
          </div>
        )}

        {/* Search / Stashes / Value Filters Toolbar */}
        <div className="mt-3 flex flex-wrap items-center gap-2.5">
          <div className="relative flex-1 min-w-[200px]">
            <Search className="pointer-events-none absolute top-1/2 left-3 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search items..."
              className="h-[34px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] pr-3 pl-8 text-[12.5px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
          </div>

          <SelectField
            ariaLabel="Filter by stash tab"
            value={selectedStashTab}
            onChange={(val) => {
              setSelectedStashTab(val);
              if (val !== "all") {
                const matched = availableTabMeta.find((t) => t.tabName === val);
                void handleSelectOverlayTab(matched?.specialtyTabKey || val, false);
              }
            }}
            wrapperClassName="min-w-[208px]"
            buttonClassName="text-[#C5BCB0]"
            options={[
              {
                value: "all",
                label:
                  availableTabs.length > 0
                    ? `All Stashes (${availableTabs.length})`
                    : "Stashes (None synced)",
              },
              ...availableTabs.map((t) => ({ value: t, label: t })),
            ]}
          />

          <button
            type="button"
            onClick={() => setShowValueFilters((v) => !v)}
            className={`inline-flex h-[34px] items-center gap-1.5 rounded-[3px] border px-3 text-[12.5px] transition-colors ${
              showValueFilters || minValNum > 0
                ? "border-[#6E5D42] bg-[#24201A] text-[#EDE5D5]"
                : "border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
            }`}
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
            <span>Value Filters{minValNum > 0 ? ` (≥${minValNum}ex)` : ""}</span>
          </button>
        </div>

        {showValueFilters && (
          <div className="mt-2.5 flex flex-wrap items-center gap-3 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-3 py-2 text-[12px] text-[#C5BCB0]">
            <span>Min Total Value (Exalt):</span>
            <input
              type="number"
              min="0"
              step="1"
              value={minUnitValue}
              onChange={(e) => setMinUnitValue(e.target.value)}
              className="h-[26px] w-20 rounded-[3px] border border-[#2A251F] bg-[#161412] px-2 text-right text-[12px] text-[#EDE5D5] tabular-nums focus:border-[#6E5D42] focus:outline-none"
            />
            {[0, 5, 25, 100].map((preset) => (
              <button
                key={preset}
                type="button"
                onClick={() => setMinUnitValue(String(preset))}
                className="rounded-[2px] border border-[#2A251F] bg-[#1F1C18] px-2 py-0.5 text-[11px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                {preset === 0 ? "All" : `≥${preset}ex`}
              </button>
            ))}
          </div>
        )}

        {/* LIST vs STASHES Body */}
        {viewMode === "list" ? (
          <>
            <div className="mt-4 grid grid-cols-[1fr_148px_90px_118px_126px] items-center border-b border-[#2A251F] px-2 pb-2 text-[12px] font-medium text-[#857C6E]">
              <button
                type="button"
                onClick={() => handleSort("item")}
                className="text-left hover:text-[#EDE5D5]"
              >
                Item{renderSortIcon("item")}
              </button>
              <button
                type="button"
                onClick={() => handleSort("stash")}
                className="text-left hover:text-[#EDE5D5]"
              >
                Stash{renderSortIcon("stash")}
              </button>
              <button
                type="button"
                onClick={() => handleSort("units")}
                className="text-right hover:text-[#EDE5D5]"
              >
                Units{renderSortIcon("units")}
              </button>
              <button
                type="button"
                onClick={() => handleSort("unitValue")}
                className="text-right hover:text-[#EDE5D5]"
              >
                Unit Value{renderSortIcon("unitValue")}
              </button>
              <button
                type="button"
                onClick={() => handleSort("totalValue")}
                className="text-right hover:text-[#EDE5D5]"
              >
                Total Value{renderSortIcon("totalValue")}
              </button>
            </div>

            {filteredItems.length === 0 ? (
              <div className="flex min-h-[116px] flex-1 flex-col items-center justify-center px-4 py-6 text-center">
                <p className="text-[12.5px] text-[#857C6E]">
                  {activeSnapshot
                    ? "No items match your active preset, tab checkboxes, or search filters."
                    : "No snapshot items recorded yet. Complete Setup, scan private items via (+), or click View In-Game for live Unit-Price overlays."}
                </p>
              </div>
            ) : (
              <div className="divide-y divide-[#231F1A]">
                {filteredItems.map((item) => {
                  const unitVal =
                    denom === "divine" ? item.unitValueDivine : item.unitValueExalt;
                  const totalVal =
                    denom === "divine" ? item.totalValueDivine : item.totalValueExalt;
                  return (
                    <div
                      key={`${item.id}-${item.itemFingerprint}`}
                      className="grid grid-cols-[1fr_148px_90px_118px_126px] items-center px-2 py-2 text-[12.5px] transition-colors hover:bg-[#1F1C18]"
                    >
                      <div className="min-w-0 pr-3">
                        <PoEItemTooltip
                          name={item.name}
                          baseType={item.baseType}
                          rarity={item.rarity}
                          itemJson={item.itemJson}
                        >
                          <div className="flex min-w-0 cursor-default items-center gap-2.5">
                            <div className="flex h-[32px] w-[32px] shrink-0 items-center justify-center rounded-[4px] border border-[#2C261F] bg-[#12100E] shadow-[inset_0_2px_6px_rgba(0,0,0,0.85)]">
                              <AssetImage
                                src={item.iconUrl}
                                alt={item.name}
                                width={24}
                                height={24}
                                className="h-[24px] w-[24px] object-contain"
                                fallback={<Gem className="h-3.5 w-3.5 text-[#6E5D42]" />}
                              />
                            </div>
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5">
                                <span
                                  className={`truncate font-medium ${rarityTextClass(item.rarity)}`}
                                >
                                  {item.name}
                                </span>
                                {item.priceSource === "poe2scout" && (
                                  <span
                                    title="Community market estimate"
                                    className="rounded-[2px] border border-[#593B1E] bg-[#261A0E] px-1 text-[9.5px] text-[#DF7F3B]"
                                  >
                                    est.
                                  </span>
                                )}
                              </div>
                              <div className="truncate text-[11px] text-[#857C6E]">
                                {item.category}
                                {item.baseType && item.baseType !== item.name
                                  ? ` · ${item.baseType}`
                                  : ""}
                              </div>
                            </div>
                          </div>
                        </PoEItemTooltip>
                      </div>

                      <div className="truncate text-[12px] text-[#C5BCB0]">
                        <button
                          type="button"
                          onClick={() =>
                            void handleSelectOverlayTab(
                              item.specialtyTabKey || item.tabName,
                              false,
                            )
                          }
                          title="Select this tab in the Stash Slot Overlay"
                          className="truncate text-left hover:text-[#DFC38E] hover:underline"
                        >
                          {item.tabName}
                        </button>
                      </div>

                      <div className="text-right text-[#EDE5D5] tabular-nums">
                        {item.stackSize.toLocaleString("en-US")}
                      </div>

                      <div className="flex items-center justify-end gap-1 text-[#C5BCB0] tabular-nums">
                        <span>{unitVal > 0 ? formatCompactNumber(unitVal) : "—"}</span>
                        {unitVal > 0 && <CurrencyGlyph kind={denom} size={14} />}
                      </div>

                      <div className="flex items-center justify-end gap-1 font-semibold text-[#EDE5D5] tabular-nums">
                        <span>{totalVal > 0 ? formatCompactNumber(totalVal) : "0"}</span>
                        <CurrencyGlyph kind={denom} size={14} />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </>
        ) : /* STASHES grouped view */ groupedByStash.length === 0 ? (
          <div className="flex min-h-[140px] flex-1 flex-col items-center justify-center px-4 py-6 text-center">
            <p className="text-[12.5px] text-[#857C6E]">
              No stash tabs indexed yet. Complete Setup or capture a Clipboard Scan snapshot.
            </p>
          </div>
        ) : (
          <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-2">
            {groupedByStash.map((tab) => {
              const gridSize: 12 | 24 = setup.tabGridTypes[tab.tabName] === 24 ? 24 : 12;
              const targetOverlayKey = tab.specialtyTabKey || tab.tabName;
              const isSelectedOverlay =
                activeOverlayTabKey.toLowerCase() === targetOverlayKey.toLowerCase();
              return (
                <div
                  key={tab.tabName}
                  onClick={() => void handleSelectOverlayTab(targetOverlayKey, false)}
                  className={`flex cursor-pointer flex-col gap-2.5 rounded-[4px] border p-3.5 transition-colors ${
                    !tab.included
                      ? "border-[#25211C] bg-[#141210]/70 opacity-65"
                      : isSelectedOverlay
                        ? "border-[#8C7653] bg-[#211C16]"
                        : "border-[#2A251F] bg-[#1B1814] hover:border-[#4A4033]"
                  }`}
                >
                  <div className="flex items-center justify-between gap-2 border-b border-[#2A251F] pb-2">
                    <div>
                      <div className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          checked={tab.included}
                          onClick={(e) => e.stopPropagation()}
                          onChange={() => void toggleTabExcluded(settings.league, tab.tabName)}
                          aria-label={`Include ${tab.tabName} in total value`}
                          className="h-3.5 w-3.5 accent-[#8C7653]"
                        />
                        <h3 className="font-display text-[15px] font-semibold text-[#EDE5D5]">
                          {tab.tabName}
                        </h3>
                        <GainBadge
                          variant={tab.stashKind === "merchant" ? "warn" : "neutral"}
                        >
                          {tab.stashKind === "merchant" ? "Merchant" : `${tab.items.length} items`}
                        </GainBadge>
                      </div>
                      <div className="mt-0.5 flex items-center gap-2 pl-5 text-[12px] text-[#C5BCB0] tabular-nums">
                        <span className="inline-flex items-center gap-1 font-semibold text-[#EDE5D5]">
                          {formatCompactNumber(tab.totalDiv)}
                          <CurrencyGlyph kind="divine" size={13} />
                        </span>
                        <span className="text-[#857C6E]">·</span>
                        <span className="inline-flex items-center gap-1">
                          {formatCompactNumber(tab.totalEx)}
                          <CurrencyGlyph kind="exalt" size={13} />
                        </span>
                      </div>
                    </div>

                    <div
                      className="flex items-center gap-1.5"
                      onClick={(e) => e.stopPropagation()}
                    >
                      {!tab.specialtyTabKey && (
                        <button
                          type="button"
                          onClick={() =>
                            void handleToggleTabGrid(tab.tabName, gridSize === 12 ? 24 : 12)
                          }
                          className="rounded-[3px] border border-[#2A251F] bg-[#12100E] px-2 py-1 text-[10.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5] tabular-nums"
                        >
                          {gridSize}×{gridSize}
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => void handleSelectOverlayTab(targetOverlayKey, true)}
                        className="inline-flex items-center gap-1 rounded-[3px] border border-[#4A4033] bg-[#242019] px-2 py-1 text-[11px] text-[#EDE5D5] hover:border-[#6E5D42]"
                      >
                        <Eye className="h-3 w-3 text-[#C2A677]" />
                        <span>Overlay</span>
                      </button>
                    </div>
                  </div>

                  <div className="flex flex-col gap-1">
                    {tab.items.slice(0, 4).map((it) => (
                      <div
                        key={it.itemFingerprint}
                        className="flex items-center justify-between text-[12px]"
                      >
                        <span className={`truncate pr-2 ${rarityTextClass(it.rarity)}`}>
                          {it.stackSize > 1 ? `${it.stackSize}× ` : ""}
                          {it.name}
                        </span>
                        <span className="inline-flex shrink-0 items-center gap-1 font-medium text-[#EDE5D5] tabular-nums">
                          {formatCompactNumber(it.totalValueExalt)}
                          <CurrencyGlyph kind="exalt" size={12} />
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Modals */}
      {setupOpen && (
        <StashSetupModal
          setup={setup}
          authStatus={authStatus}
          clientTxtConfigured={settings.clientTxtPath.trim().length > 0}
          clipboardHotkey={settings.hotkeys.stashClipboardScan}
          onConnectGgg={openGggLogin}
          onOpenSettings={() => setActiveRoute("settings")}
          onSave={async (cfg) => {
            await saveSetup(cfg);
            setToast(
              cfg.trackingMode === "unit_prices_only"
                ? "Unit-Price-Only mode enabled — specialty slot overlays ready for private tabs."
                : "10-Stash setup saved.",
            );
          }}
          onClose={() => setSetupOpen(false)}
        />
      )}

      {historyOpen && (
        <StashHistoryModal
          league={settings.league}
          snapshots={snapshots}
          activeSnapshotId={activeSnapshot?.summary.id ?? null}
          onSelectSnapshot={selectSnapshot}
          onSetBaseline={(id) => setSessionBaseline(settings.league, id)}
          onDeleteSnapshot={(id) => deleteSnapshot(settings.league, id)}
          onClose={() => setHistoryOpen(false)}
        />
      )}

      {clipboardModalOpen && (
        <ClipboardScanModal
          league={settings.league}
          hotkey={settings.hotkeys.stashClipboardScan}
          items={clipboardItems}
          onScanText={async (tab, text) => {
            await scanClipboard(settings.league, tab, text);
          }}
          onDeleteItem={(id) => deleteClipboardItem(settings.league, id)}
          onCreateSnapshot={async () => {
            await syncNow(settings.league, false);
          }}
          onClose={() => setClipboardModalOpen(false)}
        />
      )}
    </div>
  );
}
