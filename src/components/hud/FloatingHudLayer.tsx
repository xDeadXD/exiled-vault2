import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Clock,
  GripHorizontal,
  Home,
  MapPin,
  MessageSquare,
  RotateCcw,
  X,
} from "lucide-react";
import { WhisperCard } from "@/components/trade/WhisperCard";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { resolveCampaignStepIconUrl } from "@/lib/campaignIcons";
import { formatDurationHHMMSS } from "@/lib/formatDuration";
import { formatCompactNumber } from "@/lib/formatPrice";
import { DEFAULT_HUD_LAYOUTS, type HudInteractiveRect } from "@/lib/tauri";
import type {
  CampaignAct,
  CampaignGuideData,
  CampaignStep,
  CampaignZone,
  GamePhase,
  HudVisibilityMode,
  HudWidgetLayout,
  MappingDashboardPayload,
  RewardCategory,
  StashSessionDelta,
  TradeWhisperAction,
  TradeWhisperRecord,
} from "@/types/app";

const ACT_HUD_FILTER_KEY = "exilevault2.act_hud.filter.v2";

const PERMANENT_UPGRADE_CATS = new Set<string>([
  "passive",
  "spirit",
  "life",
  "resistance",
  "bench",
  "charm",
  "ascendancy",
  "stat",
]);

function isPermanentOrUnlockStep(step: CampaignStep): boolean {
  if (step.permanent) return true;
  return Boolean(step.rewardCategory && PERMANENT_UPGRADE_CATS.has(step.rewardCategory));
}

function rewardChipClasses(cat?: RewardCategory): string {
  switch (cat) {
    case "passive":
      return "border-[#7A633C] bg-[#2D2414] text-[#F4D99E]";
    case "spirit":
      return "border-[#5E4878] bg-[#23192E] text-[#D1ADFF]";
    case "life":
      return "border-[#733838] bg-[#2B1515] text-[#F5A0A0]";
    case "resistance":
      return "border-[#385770] bg-[#142330] text-[#8CCDF5]";
    case "bench":
      return "border-[#825F30] bg-[#2D2112] text-[#EBC074]";
    case "rune":
      return "border-[#6E5228] bg-[#261D0F] text-[#E5C178]";
    case "ascendancy":
      return "border-[#8A7038] bg-[#2E2613] text-[#F7DF97]";
    case "charm":
    case "stat":
      return "border-[#2B5437] bg-[#182E1F] text-[#7CE68C]";
    case "gem":
      return "border-[#395559] bg-[#142426] text-[#8BDCE3]";
    default:
      return "border-[#3E352B] bg-[#1F1B17] text-[#C5BCB0]";
  }
}

function compactRewardLabel(step: CampaignStep): string | null {
  if (!step.rewardLabel) return null;
  const raw = step.rewardLabel.trim();
  if (!raw) return null;
  if (raw.includes("Weapon Set Passives")) return "+2 Passives";
  if (raw.includes("Passive Points")) return "+2 Passives";
  if (raw === "+40 Maximum Spirit") return "+40 Spirit";
  if (raw === "+5% Maximum Life") return "+5% Life";
  if (raw === "+20 Maximum Life") return "+20 Life";
  if (raw.includes("Cold Resistance")) return "+10% Cold Res";
  if (raw.includes("Lightning Resistance")) return "+10% Light Res";
  if (raw.includes("Fire Resistance")) return "+10% Fire Res";
  if (raw.includes("Verisium Anvil")) return "Verisium Rune";
  if (raw.includes("Mystic Refuge")) return "Mystic Refuge";
  return raw;
}

function resolveWidgetWidth(widget: HudWidgetLayout): number {
  if (widget.widgetId === "act_tracker") {
    return Math.max(336, widget.width ?? 336);
  }
  if (widget.widgetId === "trade_whispers") {
    return Math.max(320, widget.width ?? 320);
  }
  return widget.width ?? 296;
}

function clampWidgetPosition(x: number, y: number, width: number): { x: number; y: number } {
  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 720;
  const maxX = Math.max(8, vw - Math.min(width, Math.max(180, vw - 16)));
  const maxY = Math.max(8, vh - 56);
  return {
    x: Math.round(Math.max(8, Math.min(maxX, x))),
    y: Math.round(Math.max(8, Math.min(maxY, y))),
  };
}

interface FlattenedRouteEntry {
  act: CampaignAct;
  zone: CampaignZone;
}

interface FloatingHudLayerProps {
  layouts: HudWidgetLayout[];
  opacity: number;
  editMode: boolean;
  isPreview?: boolean;
  hotkeyEditLabel: string;
  actTrackerHudMode?: HudVisibilityMode;
  wealthHudMode?: HudVisibilityMode;
  tradeWhispersHudMode?: HudVisibilityMode;
  campaignData?: CampaignGuideData;
  activeActName: string;
  activeZone: CampaignZone | undefined;
  isLiveZone?: boolean;
  liveZoneId?: string | null;
  stickyZoneId?: string | null;
  inTownZoneId?: string | null;
  inTownZoneName?: string | null;
  completedStepIds: Record<string, boolean>;
  sessionDelta?: StashSessionDelta | null;
  mappingDashboard?: MappingDashboardPayload | null;
  activeWhispers?: TradeWhisperRecord[];
  onSelectCampaignZone?: (zoneId: string) => Promise<void> | void;
  onToggleCampaignStep?: (stepId: string) => Promise<void> | void;
  onWhisperAction?: (whisper: TradeWhisperRecord, action: TradeWhisperAction) => Promise<void> | void;
  onWhisperStatus?: (id: number, status: "active" | "done" | "dismissed") => Promise<void> | void;
  onWhisperLogPurchase?: (whisper: TradeWhisperRecord) => void;
  onSaveLayout: (layout: HudWidgetLayout) => void;
  onExitEditMode: () => void;
  dpiScalePct?: number;
  onInteractiveRectsChange?: (rects: HudInteractiveRect[]) => void;
  onPointerDraggingChange?: (dragging: boolean) => void;
  onRefocusGame?: () => void;
}

export function FloatingHudLayer({
  layouts,
  opacity,
  editMode,
  isPreview = false,
  hotkeyEditLabel,
  actTrackerHudMode = "auto",
  wealthHudMode = "auto",
  tradeWhispersHudMode = "auto",
  campaignData,
  activeActName,
  activeZone,
  isLiveZone = false,
  liveZoneId = null,
  stickyZoneId = null,
  inTownZoneId = null,
  inTownZoneName = null,
  completedStepIds,
  sessionDelta,
  mappingDashboard,
  activeWhispers = [],
  onSelectCampaignZone,
  onToggleCampaignStep,
  onWhisperAction,
  onWhisperStatus,
  onWhisperLogPurchase,
  onSaveLayout,
  onExitEditMode,
  dpiScalePct = 100,
  onInteractiveRectsChange,
  onPointerDraggingChange,
  onRefocusGame,
}: FloatingHudLayerProps) {
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [dragPos, setDragPos] = useState<{ x: number; y: number } | null>(null);
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  const [viewportTick, setViewportTick] = useState(0);
  const [actFilter, setActFilter] = useState<"all" | "upgrades">(() => {
    try {
      const saved = window.localStorage.getItem(ACT_HUD_FILTER_KEY);
      return saved === "all" ? "all" : "upgrades";
    } catch {
      return "upgrades";
    }
  });

  const dragOriginRef = useRef<{
    widget: HudWidgetLayout;
    startClientX: number;
    startClientY: number;
    currentX: number;
    currentY: number;
  } | null>(null);

  const widgetNodeMapRef = useRef<Map<string, HTMLDivElement>>(new Map());
  const lastRectsSigRef = useRef<string>("");

  const toggleActFilter = () => {
    setActFilter((prev) => {
      const next = prev === "all" ? "upgrades" : "all";
      try {
        window.localStorage.setItem(ACT_HUD_FILTER_KEY, next);
      } catch {
        // ignore
      }
      return next;
    });
    onRefocusGame?.();
  };

  const isSessionPaused = Boolean(mappingDashboard?.liveState.sessionPaused ?? true);
  const pauseLabel =
    mappingDashboard?.liveState.sessionPauseReason === "idle"
      ? "Paused · Idle"
      : "Paused · Offline";
  const isTimerTicking = Boolean(
    !isSessionPaused &&
      (mappingDashboard?.selectedSession?.active || mappingDashboard?.liveState.activeRunId),
  );

  useEffect(() => {
    if (!isTimerTicking) return;
    setNowSec(Math.floor(Date.now() / 1000));
    const id = setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000);
    return () => clearInterval(id);
  }, [isTimerTicking]);

  const onPointerDraggingChangeRef = useRef(onPointerDraggingChange);
  onPointerDraggingChangeRef.current = onPointerDraggingChange;

  // Clamp widget rendering on resize and guard against stuck pointer-drag state on window blur
  useEffect(() => {
    const onResize = () => setViewportTick((t) => t + 1);
    const onBlur = () => {
      if (dragOriginRef.current) {
        dragOriginRef.current = null;
        setDraggingId(null);
        setDragPos(null);
        onPointerDraggingChangeRef.current?.(false);
      }
    };
    window.addEventListener("resize", onResize);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("resize", onResize);
      window.removeEventListener("blur", onBlur);
      onPointerDraggingChangeRef.current?.(false);
    };
  }, []);

  // Flatten Acts 1-6 zones in route order for `<` and `>` navigation
  const flatRoute = useMemo<FlattenedRouteEntry[]>(() => {
    if (!campaignData?.acts) return [];
    const list: FlattenedRouteEntry[] = [];
    for (const act of campaignData.acts) {
      for (const zone of act.zones) {
        list.push({ act, zone });
      }
    }
    return list;
  }, [campaignData]);

  const activeRouteIndex = useMemo(() => {
    if (!activeZone) return -1;
    return flatRoute.findIndex((e) => e.zone.id === activeZone.id);
  }, [flatRoute, activeZone]);

  const activeActObj = activeRouteIndex >= 0 ? flatRoute[activeRouteIndex].act : undefined;
  const prevRouteEntry = activeRouteIndex > 0 ? flatRoute[activeRouteIndex - 1] : null;
  const nextRouteEntry =
    activeRouteIndex >= 0 && activeRouteIndex + 1 < flatRoute.length
      ? flatRoute[activeRouteIndex + 1]
      : null;

  const anchorLiveZoneId = stickyZoneId ?? liveZoneId;
  const isManualBrowsing = Boolean(
    anchorLiveZoneId && activeZone && activeZone.id !== anchorLiveZoneId,
  );
  const showInTownPill = Boolean(
    inTownZoneId &&
      inTownZoneName &&
      activeZone &&
      activeZone.id !== inTownZoneId,
  );

  // Determine next progression target + adjacent unclaimed side-area detours
  const actZoneMap = useMemo(() => {
    const map = new Map<string, CampaignZone>();
    for (const z of activeActObj?.zones ?? []) {
      map.set(z.id, z);
    }
    return map;
  }, [activeActObj]);

  const nextTransitionZone = useMemo<CampaignZone | null>(() => {
    if (!activeZone) return null;
    // Prefer an unchecked main-route targetZoneId from current zone's steps
    const stepTarget = activeZone.steps.find((st) => {
      if (!st.targetZoneId || completedStepIds[st.id]) return false;
      const target = actZoneMap.get(st.targetZoneId);
      return Boolean(target && !target.isSideArea && !target.isTown);
    });
    if (stepTarget?.targetZoneId) {
      const z = actZoneMap.get(stepTarget.targetZoneId);
      if (z) return z;
    }
    // Fallback to next non-side zone in route order
    if (activeRouteIndex >= 0) {
      for (let i = activeRouteIndex + 1; i < flatRoute.length; i++) {
        const cand = flatRoute[i].zone;
        if (!cand.isSideArea) return cand;
      }
    }
    return nextRouteEntry?.zone ?? null;
  }, [activeZone, actZoneMap, completedStepIds, activeRouteIndex, flatRoute, nextRouteEntry]);

  const adjacentDetours = useMemo<
    { zone: CampaignZone; reward: string; iconUrl: string }[]
  >(() => {
    if (!activeZone) return [];
    const results: { zone: CampaignZone; reward: string; iconUrl: string }[] = [];
    for (const connId of activeZone.connectedTo) {
      const target = actZoneMap.get(connId);
      if (!target || !target.isSideArea) continue;
      const unclaimedUpgrade = target.steps.find(
        (st) => isPermanentOrUnlockStep(st) && !completedStepIds[st.id],
      );
      if (unclaimedUpgrade) {
        results.push({
          zone: target,
          reward: compactRewardLabel(unclaimedUpgrade) ?? unclaimedUpgrade.rewardLabel ?? "Upgrade",
          iconUrl: resolveCampaignStepIconUrl(unclaimedUpgrade, activeActObj?.id),
        });
      }
    }
    return results;
  }, [activeZone, actZoneMap, completedStepIds, activeActObj?.id]);

  const bgAlpha = Math.min(1, Math.max(0.3, opacity / 100));
  const surfaceBg = `rgba(18, 16, 14, ${bgAlpha.toFixed(2)})`;
  const headerBg = `rgba(26, 22, 18, ${Math.min(1, bgAlpha + 0.04).toFixed(2)})`;

  const rawGamePhase: GamePhase = mappingDashboard?.liveState.gamePhase ?? "unknown";
  const detectedCharLevel = mappingDashboard?.characterProfile?.level ?? null;
  const gamePhase: GamePhase =
    rawGamePhase === "unknown" && detectedCharLevel !== null && detectedCharLevel >= 65
      ? "endgame"
      : rawGamePhase;

  const shouldRenderWidget = useCallback(
    (widget: HudWidgetLayout): boolean => {
      if (!widget.visible) return false;
      if (editMode || isPreview) return true;

      switch (widget.widgetId) {
        case "trade_whispers":
          if (tradeWhispersHudMode === "hidden") return false;
          if (tradeWhispersHudMode === "always") return true;
          return activeWhispers.length > 0;
        case "act_tracker":
          if (actTrackerHudMode === "hidden") return false;
          if (actTrackerHudMode === "always") return true;
          return gamePhase !== "endgame";
        case "session_profit":
          if (wealthHudMode === "hidden") return false;
          if (wealthHudMode === "always") return true;
          return gamePhase === "endgame";
        default:
          return true;
      }
    },
    [
      editMode,
      isPreview,
      activeWhispers.length,
      tradeWhispersHudMode,
      actTrackerHudMode,
      wealthHudMode,
      gamePhase,
    ],
  );

  const visibleWidgets = useMemo(
    () => layouts.filter(shouldRenderWidget),
    [layouts, shouldRenderWidget],
  );

  // Measure live widget DOM rects in PHYSICAL pixels (CSS rect * devicePixelRatio) for DPI-safe Win32 hit-testing
  const publishInteractiveRects = useCallback(() => {
    if (!onInteractiveRectsChange) return;
    const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
    const rects: HudInteractiveRect[] = [];
    for (const widget of visibleWidgets) {
      const node = widgetNodeMapRef.current.get(widget.widgetId);
      if (!node) continue;
      const r = node.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) continue;
      rects.push({
        widgetId: widget.widgetId,
        x: Math.round(r.left * dpr),
        y: Math.round(r.top * dpr),
        width: Math.round(r.width * dpr),
        height: Math.round(r.height * dpr),
      });
    }
    const sig = rects.map((r) => `${r.widgetId}:${r.x},${r.y},${r.width},${r.height}`).join("|");
    if (sig !== lastRectsSigRef.current) {
      lastRectsSigRef.current = sig;
      onInteractiveRectsChange(rects);
    }
  }, [onInteractiveRectsChange, visibleWidgets]);

  useEffect(() => {
    publishInteractiveRects();
    const rafId =
      typeof window !== "undefined"
        ? window.requestAnimationFrame(() => publishInteractiveRects())
        : 0;
    if (!onInteractiveRectsChange || typeof ResizeObserver === "undefined") {
      return () => {
        if (rafId && typeof window !== "undefined") window.cancelAnimationFrame(rafId);
      };
    }
    const ro = new ResizeObserver(() => publishInteractiveRects());
    for (const widget of visibleWidgets) {
      const node = widgetNodeMapRef.current.get(widget.widgetId);
      if (node) ro.observe(node);
    }
    return () => {
      if (rafId && typeof window !== "undefined") window.cancelAnimationFrame(rafId);
      ro.disconnect();
    };
  }, [
    publishInteractiveRects,
    onInteractiveRectsChange,
    layouts,
    visibleWidgets,
    activeWhispers.length,
    dragPos,
    viewportTick,
    dpiScalePct,
    actFilter,
    activeZone?.id,
    completedStepIds,
  ]);

  // Safety guard: if the currently dragged widget unmounts mid-drag (e.g. last whisper dismissed
  // or zone transition hides Act Tracker) OR window receives pointerup outside capture, release drag.
  useEffect(() => {
    if (!draggingId) return;
    if (!visibleWidgets.some((w) => w.widgetId === draggingId)) {
      dragOriginRef.current = null;
      setDraggingId(null);
      setDragPos(null);
      onPointerDraggingChangeRef.current?.(false);
      return;
    }
    const onWindowPointerUp = () => {
      if (dragOriginRef.current) {
        dragOriginRef.current = null;
        setDraggingId(null);
        setDragPos(null);
        onPointerDraggingChangeRef.current?.(false);
      }
    };
    window.addEventListener("pointerup", onWindowPointerUp);
    window.addEventListener("pointercancel", onWindowPointerUp);
    return () => {
      window.removeEventListener("pointerup", onWindowPointerUp);
      window.removeEventListener("pointercancel", onWindowPointerUp);
    };
  }, [draggingId, visibleWidgets]);

  const handlePointerDown = (
    e: React.PointerEvent<HTMLDivElement>,
    widget: HudWidgetLayout,
  ) => {
    if (e.button !== 0) return;
    const wWidth = resolveWidgetWidth(widget);
    const clamped = clampWidgetPosition(widget.x, widget.y, wWidth);
    e.currentTarget.setPointerCapture(e.pointerId);
    setDraggingId(widget.widgetId);
    setDragPos(clamped);
    dragOriginRef.current = {
      widget: { ...widget, x: clamped.x, y: clamped.y },
      startClientX: e.clientX,
      startClientY: e.clientY,
      currentX: clamped.x,
      currentY: clamped.y,
    };
    onPointerDraggingChange?.(true);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const origin = dragOriginRef.current;
    if (!origin) return;
    const dx = e.clientX - origin.startClientX;
    const dy = e.clientY - origin.startClientY;
    const wWidth = resolveWidgetWidth(origin.widget);
    const next = clampWidgetPosition(origin.widget.x + dx, origin.widget.y + dy, wWidth);
    origin.currentX = next.x;
    origin.currentY = next.y;
    setDragPos(next);
  };

  const finishDrag = (commit: boolean) => {
    const origin = dragOriginRef.current;
    if (!origin) return;
    const finalX = origin.currentX;
    const finalY = origin.currentY;
    const moved = finalX !== origin.widget.x || finalY !== origin.widget.y;
    dragOriginRef.current = null;
    setDraggingId(null);
    setDragPos(null);
    onPointerDraggingChange?.(false);
    if (commit && moved) {
      onSaveLayout({
        ...origin.widget,
        x: Math.round(finalX),
        y: Math.round(finalY),
      });
    }
    onRefocusGame?.();
  };

  const handleResetWidgetPos = (widget: HudWidgetLayout) => {
    const def = DEFAULT_HUD_LAYOUTS.find((d) => d.widgetId === widget.widgetId);
    if (!def) return;
    const clamped = clampWidgetPosition(def.x, def.y, resolveWidgetWidth(widget));
    onSaveLayout({ ...widget, x: clamped.x, y: clamped.y });
    onRefocusGame?.();
  };

  const handleCloseWidgetTabOnly = (widget: HudWidgetLayout) => {
    onSaveLayout({ ...widget, visible: false });
    onRefocusGame?.();
  };

  const editModeBadgeForWidget = (widgetId: string): string | null => {
    if (!editMode && !isPreview) return null;
    if (widgetId === "trade_whispers") {
      return tradeWhispersHudMode === "auto"
        ? "Auto · On Trade"
        : tradeWhispersHudMode === "hidden"
          ? "Hidden"
          : "Always";
    }
    if (widgetId === "act_tracker") {
      return actTrackerHudMode === "auto"
        ? "Auto · Campaign"
        : actTrackerHudMode === "hidden"
          ? "Hidden"
          : "Always";
    }
    if (widgetId === "session_profit") {
      return wealthHudMode === "auto"
        ? "Auto · Endgame"
        : wealthHudMode === "hidden"
          ? "Hidden"
          : "Always";
    }
    return null;
  };

  const renderWidgetBody = (widgetId: string) => {
    switch (widgetId) {
      case "session_profit": {
        const live = mappingDashboard?.liveState;
        const summary = mappingDashboard?.mappingSummary;
        const sess = mappingDashboard?.selectedSession;
        const elapsedSecs = (() => {
          if (!sess) return sessionDelta?.elapsedSecs ?? 0;
          if (!sess.active) return summary?.sessionElapsedSecs ?? sess.activeElapsedSecs ?? 0;
          const base =
            live?.activeSessionElapsedSecs ??
            sess.activeElapsedSecs ??
            summary?.sessionElapsedSecs ??
            0;
          if (isSessionPaused || !live?.snapshotGeneratedAt) return base;
          return base + Math.max(0, nowSec - live.snapshotGeneratedAt);
        })();

        const hasSummaryHourly =
          summary?.currencyExaltPerHour !== null &&
          summary?.currencyExaltPerHour !== undefined;
        const hasDeltaHourly = Boolean(
          !hasSummaryHourly && sessionDelta && sessionDelta.elapsedSecs >= 60,
        );
        const isHourly = hasSummaryHourly || hasDeltaHourly;

        const valEx = hasSummaryHourly
          ? summary!.currencyExaltPerHour
          : hasDeltaHourly
            ? sessionDelta!.exaltPerHour
            : sessionDelta?.latestSnapshotId
              ? sessionDelta.deltaExalt
              : null;

        const valDiv = hasSummaryHourly
          ? summary!.currencyDivinePerHour
          : hasDeltaHourly
            ? sessionDelta!.divinePerHour
            : sessionDelta?.latestSnapshotId
              ? sessionDelta.deltaDivine
              : null;

        const useDivine =
          valDiv !== null && Number.isFinite(valDiv) && Math.abs(valDiv) >= 1;
        const displayVal = useDivine ? valDiv : valEx;
        const displayKind: "divine" | "exalt" = useDivine ? "divine" : "exalt";

        return (
          <div className="flex flex-col gap-1.5 px-3 py-2.5">
            {((live && live.locationKind !== "idle" && live.currentZoneName) ||
              (sess?.active && isSessionPaused)) && (
              <div className="flex items-center justify-between gap-2 text-[10.5px]">
                {sess?.active && isSessionPaused ? (
                  <span className="inline-flex items-center rounded-[2px] border border-[#593E20] bg-[#241A10] px-1.5 py-[1px] text-[9.5px] font-medium text-[#D99B38]">
                    {pauseLabel}
                  </span>
                ) : (
                  <span className="truncate font-medium text-[#DFC38E]">
                    {live?.locationKind === "hideout"
                      ? "In Hideout"
                      : `${live?.currentZoneName ?? ""}${live?.currentAreaLevel ? ` (Lv.${live.currentAreaLevel})` : ""}`}
                  </span>
                )}
                <span className="shrink-0 text-[#857C6E] tabular-nums">
                  HO {(summary?.hideoutPct ?? 0).toFixed(0)}%
                </span>
              </div>
            )}
            <div className="grid grid-cols-3 gap-1.5 text-center">
              <div className="rounded-[3px] border border-[#2A251F]/80 bg-[#12100E]/75 px-1.5 py-1.5">
                <div className="text-[12px] font-semibold text-[#EDE5D5] tabular-nums">
                  {formatDurationHHMMSS(elapsedSecs)}
                </div>
                <div className="text-[9px] tracking-wider text-[#857C6E] uppercase">
                  Session
                </div>
              </div>
              <div className="rounded-[3px] border border-[#2A251F]/80 bg-[#12100E]/75 px-1.5 py-1.5">
                <div className="text-[12px] font-semibold text-[#EDE5D5] tabular-nums">
                  {summary?.mapsCompleted ?? 0}
                  {summary && summary.mapsPerHour > 0 && (
                    <span className="ml-0.5 text-[9.5px] font-normal text-[#A48B62]">
                      ({summary.mapsPerHour.toFixed(1)}/h)
                    </span>
                  )}
                </div>
                <div className="text-[9px] tracking-wider text-[#857C6E] uppercase">
                  Maps
                </div>
              </div>
              <div
                title={
                  valEx !== null && valDiv !== null
                    ? `${formatCompactNumber(valDiv)} Div (${formatCompactNumber(valEx)} Ex)`
                    : undefined
                }
                className="rounded-[3px] border border-[#2A251F]/80 bg-[#12100E]/75 px-1.5 py-1.5"
              >
                <div
                  className={`flex items-center justify-center gap-0.5 text-[12px] font-semibold tabular-nums ${
                    displayVal === null
                      ? "text-[#857C6E]"
                      : displayVal >= 0
                        ? "text-[#74DF84]"
                        : "text-[#E05A5A]"
                  }`}
                >
                  {displayVal !== null ? (
                    <>
                      <span>
                        {displayVal > 0
                          ? `+${formatCompactNumber(displayVal)}`
                          : formatCompactNumber(displayVal)}
                      </span>
                      <CurrencyGlyph kind={displayKind} size={12} />
                    </>
                  ) : (
                    <span>—</span>
                  )}
                </div>
                <div className="text-[9px] tracking-wider text-[#857C6E] uppercase">
                  {isHourly ? (useDivine ? "Div/Hr" : "Ex/Hr") : "Delta"}
                </div>
              </div>
            </div>
          </div>
        );
      }

      case "act_tracker": {
        const allSteps = activeZone?.steps ?? [];
        const filteredSteps =
          actFilter === "upgrades"
            ? allSteps.filter((st) => isPermanentOrUnlockStep(st))
            : allSteps.filter(
                (st) => !(st.optional && st.rewardCategory === "rune" && !st.permanent),
              );

        return (
          <div className="flex flex-col">
            {/* Compact Status Bar: In Town pill OR Manual · Sync snap-back */}
            {(showInTownPill || isManualBrowsing) && (
              <div className="flex items-center justify-between gap-1.5 border-b border-[#25201A]/90 bg-[#15120F]/90 px-2.5 py-1 text-[10px]">
                {showInTownPill ? (
                  <button
                    type="button"
                    onClick={() => {
                      if (inTownZoneId) void onSelectCampaignZone?.(inTownZoneId);
                      onRefocusGame?.();
                    }}
                    title="Jump to Town turn-in checklist"
                    className="inline-flex items-center gap-1 rounded-[2px] border border-[#3B5240] bg-[#18291C] px-1.5 py-0.5 font-medium text-[#8CE69B] transition-colors hover:border-[#5D8766] hover:bg-[#1E3624]"
                  >
                    <Home className="h-2.5 w-2.5" />
                    <span className="truncate max-w-[155px]">In Town: {inTownZoneName}</span>
                  </button>
                ) : (
                  <span className="text-[#857C6E]">Browsing route</span>
                )}

                {isManualBrowsing && anchorLiveZoneId && (
                  <button
                    type="button"
                    onClick={() => {
                      void onSelectCampaignZone?.(anchorLiveZoneId);
                      onRefocusGame?.();
                    }}
                    title="Snap back to your live zone"
                    className="inline-flex shrink-0 items-center gap-1 rounded-[2px] border border-[#6E5329] bg-[#281E10] px-1.5 py-0.5 font-medium text-[#E5BC73] transition-colors hover:border-[#9E7940] hover:text-[#F5DC9B]"
                  >
                    <RotateCcw className="h-2.5 w-2.5" />
                    <span>Manual · Sync</span>
                  </button>
                )}
              </div>
            )}

            {/* Clickable Step Checklist */}
            <div className="flex max-h-[232px] flex-col gap-0.5 overflow-y-auto px-2 py-1.5">
              {filteredSteps.length === 0 ? (
                <p className="px-1 py-2 text-[11px] text-[#857C6E]">
                  {actFilter === "upgrades"
                    ? "No permanent upgrades or bench unlocks in this zone."
                    : "No checklist steps for this zone."}
                </p>
              ) : (
                filteredSteps.map((step) => {
                  const done = Boolean(completedStepIds[step.id]);
                  const chip = compactRewardLabel(step);
                  return (
                    <button
                      key={step.id}
                      type="button"
                      onClick={() => {
                        void onToggleCampaignStep?.(step.id);
                        onRefocusGame?.();
                      }}
                      className="group flex w-full items-start gap-2 rounded-[3px] px-1.5 py-1 text-left transition-colors hover:bg-[#231F1A]/85"
                    >
                      <span
                        className={`mt-[2px] flex h-[13px] w-[13px] shrink-0 items-center justify-center rounded-[2px] border transition-colors ${
                          done
                            ? "border-[#2D5E3A] bg-[#1A3321] text-[#74DF84]"
                            : "border-[#544839] bg-[#100E0C] text-transparent group-hover:border-[#8C7653]"
                        }`}
                      >
                        <Check className="h-2.5 w-2.5" />
                      </span>
                      <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11.5px] leading-[1.35]">
                        <span
                          className={
                            done
                              ? "text-[#7A7164] line-through"
                              : step.optional && !isPermanentOrUnlockStep(step)
                                ? "text-[#A89F92]"
                                : "text-[#E6DEC9]"
                          }
                        >
                          {step.text}
                        </span>
                        {chip && (
                          <span
                            className={`inline-flex items-center gap-1 rounded-[2px] border px-1.5 py-[1px] text-[9.5px] font-medium leading-tight ${
                              done
                                ? "border-[#2A251F] bg-[#161412] text-[#6E665B]"
                                : rewardChipClasses(step.rewardCategory)
                            }`}
                          >
                            <AssetImage
                              src={resolveCampaignStepIconUrl(step, activeActObj?.id)}
                              alt=""
                              width={14}
                              height={14}
                              loading="eager"
                              className={`h-[14px] w-[14px] shrink-0 object-contain drop-shadow-[0_1px_2px_rgba(0,0,0,0.9)] ${
                                done ? "opacity-45 grayscale" : ""
                              }`}
                            />
                            <span>{chip}</span>
                          </span>
                        )}
                      </span>
                    </button>
                  );
                })
              )}
            </div>

            {/* Footer: Next Route Transition + Adjacent Unclaimed Side Detours */}
            {(nextTransitionZone || adjacentDetours.length > 0) && (
              <div className="flex flex-col gap-1 border-t border-[#26211B]/95 bg-[#12100E]/90 px-2.5 py-1.5 text-[10.5px]">
                {nextTransitionZone && (
                  <button
                    type="button"
                    onClick={() => {
                      void onSelectCampaignZone?.(nextTransitionZone.id);
                      onRefocusGame?.();
                    }}
                    className="flex items-center justify-between gap-2 text-left text-[#B8AEA0] transition-colors hover:text-[#F0E5CF]"
                  >
                    <span className="flex min-w-0 items-center gap-1">
                      <ArrowRight className="h-3 w-3 shrink-0 text-[#8C7653]" />
                      <span className="truncate">
                        Next: <span className="font-medium text-[#EDE5D5]">{nextTransitionZone.name}</span>
                      </span>
                    </span>
                    <span className="shrink-0 text-[9.5px] text-[#857C6E] tabular-nums">
                      Lv.{nextTransitionZone.areaLevel}
                    </span>
                  </button>
                )}

                {adjacentDetours.map((detour) => (
                  <button
                    key={detour.zone.id}
                    type="button"
                    onClick={() => {
                      void onSelectCampaignZone?.(detour.zone.id);
                      onRefocusGame?.();
                    }}
                    className="flex items-center justify-between gap-1.5 rounded-[2px] border border-[#594626]/70 bg-[#211A0E]/85 px-1.5 py-0.5 text-left text-[10px] text-[#E8C57B] transition-colors hover:border-[#8C7040] hover:bg-[#2B2212]"
                  >
                    <span className="flex min-w-0 items-center gap-1.5">
                      <AssetImage
                        src={detour.iconUrl}
                        alt=""
                        width={16}
                        height={16}
                        loading="eager"
                        className="h-[16px] w-[16px] shrink-0 object-contain drop-shadow-[0_1px_2px_rgba(0,0,0,0.95)]"
                      />
                      <span className="truncate">Detour: {detour.zone.name}</span>
                    </span>
                    <span className="shrink-0 text-[9.5px] font-semibold text-[#F4DA9B]">
                      {detour.reward}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        );
      }

      case "trade_whispers": {
        const visibleWhispers = activeWhispers.slice(0, 3);
        if (visibleWhispers.length === 0) {
          return (
            <div className="px-3 py-2.5">
              <p className="text-[11.5px] leading-relaxed text-[#857C6E]">
                {tradeWhispersHudMode === "always"
                  ? "No active trade whispers. Incoming & outgoing PoE 2 trade whispers will appear here."
                  : "Trade Whispers overlay — appears automatically when an active trade whisper arrives."}
              </p>
            </div>
          );
        }
        return (
          <div className="flex flex-col gap-1.5 p-2">
            {visibleWhispers.map((w) => (
              <WhisperCard
                key={w.id}
                whisper={w}
                variant="hud"
                onAction={async (wh, act) => {
                  await onWhisperAction?.(wh, act);
                  onRefocusGame?.();
                }}
                onSetStatus={async (id, st) => {
                  await onWhisperStatus?.(id, st);
                  onRefocusGame?.();
                }}
                onLogPurchase={onWhisperLogPurchase}
              />
            ))}
            {activeWhispers.length > 3 && (
              <div className="text-center text-[10px] text-[#857C6E] tabular-nums">
                +{activeWhispers.length - 3} more active in Right Dock
              </div>
            )}
          </div>
        );
      }

      default:
        return null;
    }
  };

  return (
    <div
      className={`pointer-events-none fixed inset-0 z-40 ${
        editMode
          ? "border-2 border-dashed border-[#D99B38]/60 bg-[#0D0C0A]/20"
          : ""
      }`}
    >
      {/* Top Floating Edit / Preview Status Pill */}
      {(editMode || isPreview) && (
        <div className="pointer-events-auto absolute top-[44px] left-1/2 flex -translate-x-1/2 items-center gap-3 rounded-[4px] border border-[#6E5D42] bg-[#161412]/96 px-4 py-1.5 text-[12px] text-[#EDE5D5] shadow-[0_8px_24px_rgba(0,0,0,0.8)]">
          <span className="h-2 w-2 rounded-full bg-[#D99B38]" />
          <span>
            {editMode
              ? `HUD Edit Mode — Drag any card header (double-click to reset) · Press ${hotkeyEditLabel} or Esc to lock`
              : "HUD Layout Preview — Drag card headers to position (double-click header to reset)"}
          </span>
          <button
            type="button"
            onClick={onExitEditMode}
            className="inline-flex items-center gap-1 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2 py-0.5 text-[11px] text-[#C5BCB0] hover:text-[#EDE5D5]"
          >
            <X className="h-3 w-3" />
            <span>{editMode ? "Lock HUD" : "Close Preview"}</span>
          </button>
        </div>
      )}

      {/* Draggable & Closeable Floating Widgets */}
      {visibleWidgets.map((widget) => {
        const isActTracker = widget.widgetId === "act_tracker";
        const isDragging = draggingId === widget.widgetId;
        const wWidth = resolveWidgetWidth(widget);
        const clampedStored = clampWidgetPosition(widget.x, widget.y, wWidth);
        const posX = isDragging && dragPos ? dragPos.x : clampedStored.x;
        const posY = isDragging && dragPos ? dragPos.y : clampedStored.y;
        const phaseBadge = editModeBadgeForWidget(widget.widgetId);

        const actShortTitle = activeZone
          ? `A${activeActObj?.actNumber ?? activeActName.replace(/[^0-9]/g, "")} · ${activeZone.name}`
          : activeActName;

        return (
          <div
            key={widget.widgetId}
            ref={(el) => {
              if (el) {
                widgetNodeMapRef.current.set(widget.widgetId, el);
              } else {
                widgetNodeMapRef.current.delete(widget.widgetId);
              }
            }}
            style={{
              left: `${posX}px`,
              top: `${posY}px`,
              width: `${wWidth}px`,
              backgroundColor: surfaceBg,
            }}
            className={`pointer-events-auto absolute overflow-hidden rounded-[4px] border shadow-[0_10px_28px_rgba(0,0,0,0.78)] backdrop-blur-[4px] transition-shadow select-none ${
              isDragging
                ? "z-50 border-[#D99B38] shadow-[0_0_18px_rgba(217,155,56,0.35)]"
                : editMode
                  ? "border-[#6E5D42]"
                  : "border-[#4A4033]/90"
            }`}
          >
            <div
              aria-hidden="true"
              className="h-px w-full bg-gradient-to-r from-transparent via-[#8C7653]/85 to-transparent"
            />

            {/* Draggable Header Bar (Double-click resets default position) */}
            <div
              onPointerDown={(e) => handlePointerDown(e, widget)}
              onPointerMove={handlePointerMove}
              onPointerUp={() => finishDrag(true)}
              onPointerCancel={() => finishDrag(false)}
              onLostPointerCapture={() => finishDrag(false)}
              onDoubleClick={() => handleResetWidgetPos(widget)}
              title="Drag to move · Double-click to reset position"
              style={{ backgroundColor: headerBg }}
              className="flex cursor-grab items-center justify-between gap-1.5 border-b border-[#2A251F]/90 px-2 py-1.5 active:cursor-grabbing"
            >
              <div className="flex min-w-0 items-center gap-1.5">
                <GripHorizontal className="h-3 w-3 shrink-0 text-[#6E655A]" />
                {isActTracker ? (
                  <>
                    <span
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                        isLiveZone || (!isManualBrowsing && Boolean(anchorLiveZoneId))
                          ? "bg-[#74DF84] shadow-[0_0_6px_rgba(116,223,132,0.7)]"
                          : "bg-[#8C7653]"
                      }`}
                    />
                    <span className="truncate font-display text-[11.5px] font-semibold tracking-wide text-[#EDE5D5]">
                      {actShortTitle}
                    </span>
                    {activeZone && (
                      <span className="shrink-0 text-[10px] font-medium text-[#9A8F80] tabular-nums">
                        ({activeZone.areaLevel})
                      </span>
                    )}
                  </>
                ) : widget.widgetId === "session_profit" ? (
                  <>
                    <Clock className="h-3.5 w-3.5 shrink-0 text-[#A48B62]" />
                    <span className="truncate font-display text-[11.5px] font-semibold tracking-wide text-[#EDE5D5]">
                      Currency / h
                    </span>
                  </>
                ) : widget.widgetId === "trade_whispers" ? (
                  <>
                    <MessageSquare className="h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
                    <span className="truncate font-display text-[11.5px] font-semibold tracking-wide text-[#EDE5D5]">
                      {activeWhispers.length > 0
                        ? `Trade Whispers (${activeWhispers.length})`
                        : "Trade Whispers"}
                    </span>
                  </>
                ) : (
                  <>
                    <MapPin className="h-3.5 w-3.5 shrink-0 text-[#A48B62]" />
                    <span className="truncate font-display text-[11.5px] font-semibold tracking-wide text-[#EDE5D5]">
                      {widget.widgetId}
                    </span>
                  </>
                )}
              </div>

              {/* Header Interactive Controls */}
              <div
                className="flex shrink-0 items-center gap-0.5"
                onPointerDown={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
              >
                {phaseBadge && !isActTracker && (
                  <span className="mr-1 rounded-[2px] border border-[#4A4033] bg-[#161412] px-1.5 py-0.5 text-[9px] font-medium text-[#A48B62]">
                    {phaseBadge}
                  </span>
                )}

                {isActTracker && (
                  <>
                    <button
                      type="button"
                      disabled={!prevRouteEntry}
                      onClick={() => {
                        if (prevRouteEntry) {
                          void onSelectCampaignZone?.(prevRouteEntry.zone.id);
                          onRefocusGame?.();
                        }
                      }}
                      title={
                        prevRouteEntry
                          ? `Previous zone: ${prevRouteEntry.zone.name}`
                          : "Start of campaign route"
                      }
                      aria-label="Previous campaign zone"
                      className="rounded p-0.5 text-[#A89E90] transition-colors hover:bg-[#2A251F] hover:text-[#EDE5D5] disabled:opacity-30"
                    >
                      <ChevronLeft className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      disabled={!nextRouteEntry}
                      onClick={() => {
                        if (nextRouteEntry) {
                          void onSelectCampaignZone?.(nextRouteEntry.zone.id);
                          onRefocusGame?.();
                        }
                      }}
                      title={
                        nextRouteEntry
                          ? `Next zone: ${nextRouteEntry.zone.name}`
                          : "End of campaign route"
                      }
                      aria-label="Next campaign zone"
                      className="rounded p-0.5 text-[#A89E90] transition-colors hover:bg-[#2A251F] hover:text-[#EDE5D5] disabled:opacity-30"
                    >
                      <ChevronRight className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={toggleActFilter}
                      title="Toggle between All steps and Upgrades & Unlocks only"
                      className={`mx-0.5 rounded-[2px] border px-1.5 py-[1px] text-[9.5px] font-semibold tracking-wide transition-colors ${
                        actFilter === "upgrades"
                          ? "border-[#7A633C] bg-[#2D2414] text-[#F2D59B]"
                          : "border-[#383129] bg-[#161412] text-[#9E9486] hover:border-[#5C4E3C] hover:text-[#EDE5D5]"
                      }`}
                    >
                      {actFilter === "upgrades" ? "Upgrades" : "All"}
                    </button>
                  </>
                )}

                <button
                  type="button"
                  onClick={() => {
                    onSaveLayout({ ...widget, collapsed: !widget.collapsed });
                    onRefocusGame?.();
                  }}
                  title={widget.collapsed ? "Expand overlay card" : "Collapse overlay card"}
                  aria-label={widget.collapsed ? "Expand widget" : "Collapse widget"}
                  className="rounded p-0.5 text-[#857C6E] transition-colors hover:bg-[#2A251F] hover:text-[#EDE5D5]"
                >
                  {widget.collapsed ? (
                    <ChevronDown className="h-3.5 w-3.5" />
                  ) : (
                    <ChevronUp className="h-3.5 w-3.5" />
                  )}
                </button>

                <button
                  type="button"
                  onClick={() => handleCloseWidgetTabOnly(widget)}
                  title={
                    widget.widgetId === "trade_whispers"
                      ? "Close Trade Whispers overlay only (whispers still log to Trade Hub & Dock)"
                      : "Close this overlay card only (tracking stays active; reopen from app or tray)"
                  }
                  aria-label={`Close ${widget.widgetId} overlay`}
                  className="rounded p-0.5 text-[#857C6E] transition-colors hover:bg-[#3A2020] hover:text-[#F09A9A]"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>

            {!widget.collapsed && (
              <>
                {phaseBadge && isActTracker && (
                  <div className="flex items-center justify-between border-b border-[#25201A]/90 bg-[#15120F]/90 px-2.5 py-0.5 text-[9.5px] text-[#A48B62]">
                    <span>Act Tracker Visibility</span>
                    <span className="rounded-[2px] border border-[#4A4033] bg-[#161412] px-1.5 py-[1px] font-medium">
                      {phaseBadge}
                    </span>
                  </div>
                )}
                {renderWidgetBody(widget.widgetId)}
              </>
            )}
          </div>
        );
      })}
    </div>
  );
}
