import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Home,
  RotateCcw,
  X,
} from "lucide-react";
import {
  PoeButton,
  PoeDivider,
  PoeHudShell,
  PoePlate,
  type PoePlateTone,
} from "@/components/poe2";
import "@/components/poe2/hud.css";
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

const REWARD_TONES: Record<RewardCategory, PoePlateTone> = {
  passive: "gold",
  spirit: "magic",
  life: "crimson",
  resistance: "magic",
  bench: "unique",
  rune: "currency",
  ascendancy: "rare",
  charm: "gem",
  stat: "gem",
  gem: "gem",
  quest: "currency",
};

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
  const showInTown = Boolean(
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
          <div className="poe-wealth">
            {((live && live.locationKind !== "idle" && live.currentZoneName) ||
              (sess?.active && isSessionPaused)) && (
              <>
                <div className="poe-hud-row">
                  {sess?.active && isSessionPaused ? (
                    <PoePlate tone="unique">{pauseLabel}</PoePlate>
                  ) : (
                    <span className="truncate font-poe">
                      {live?.locationKind === "hideout"
                        ? "In Hideout"
                        : `${live?.currentZoneName ?? ""}${live?.currentAreaLevel ? ` (Lv.${live.currentAreaLevel})` : ""}`}
                    </span>
                  )}
                  <span className="poe-hud-caption">
                    Hideout <span className="poe-number">{(summary?.hideoutPct ?? 0).toFixed(0)}%</span>
                  </span>
                </div>
                <PoeDivider />
              </>
            )}
            <dl className="poe-metrics">
              <div>
                <dt className="font-poe">Session</dt>
                <dd className="poe-number">{formatDurationHHMMSS(elapsedSecs)}</dd>
              </div>
              <div>
                <dt className="font-poe">Maps</dt>
                <dd className="poe-number">
                  {summary?.mapsCompleted ?? 0}
                  {summary && summary.mapsPerHour > 0 && (
                    <small>({summary.mapsPerHour.toFixed(1)}/h)</small>
                  )}
                </dd>
              </div>
              <div
                title={
                  valEx !== null && valDiv !== null
                    ? `${formatCompactNumber(valDiv)} Div (${formatCompactNumber(valEx)} Ex)`
                    : undefined
                }
              >
                <dt className="font-poe">{isHourly ? (useDivine ? "Div/Hr" : "Ex/Hr") : "Delta"}</dt>
                <dd
                  className="poe-number"
                  data-trend={displayVal === null ? undefined : displayVal >= 0 ? "gain" : "loss"}
                >
                  {displayVal !== null ? (
                    <>
                      <span>
                        {displayVal > 0 ? "+" : ""}{formatCompactNumber(displayVal)}
                      </span>
                      <CurrencyGlyph kind={displayKind} size={16} />
                    </>
                  ) : (
                    <span>—</span>
                  )}
                </dd>
              </div>
            </dl>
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
          <div className="poe-route">
            {(showInTown || isManualBrowsing) && (
              <div className="poe-hud-row">
                {showInTown ? (
                  <PoeButton
                    size="xs"
                    onClick={() => {
                      if (inTownZoneId) void onSelectCampaignZone?.(inTownZoneId);
                      onRefocusGame?.();
                    }}
                    title="Jump to Town turn-in checklist"
                    className="min-w-0"
                  >
                    <Home size={12} className="shrink-0" />
                    <span className="truncate">In Town: {inTownZoneName}</span>
                  </PoeButton>
                ) : (
                  <span className="poe-hud-caption">Browsing route</span>
                )}

                {isManualBrowsing && anchorLiveZoneId && (
                  <PoeButton
                    size="xs"
                    onClick={() => {
                      void onSelectCampaignZone?.(anchorLiveZoneId);
                      onRefocusGame?.();
                    }}
                    title="Snap back to your live zone"
                    className="shrink-0"
                  >
                    <RotateCcw size={12} />
                    Manual · Sync
                  </PoeButton>
                )}
              </div>
            )}

            <div className="poe-route-steps">
              {filteredSteps.length === 0 ? (
                <p className="poe-empty">
                  {actFilter === "upgrades"
                    ? "No permanent upgrades or bench unlocks in this zone."
                    : "No checklist steps for this zone."}
                </p>
              ) : (
                filteredSteps.map((step) => {
                  const done = Boolean(completedStepIds[step.id]);
                  const reward = compactRewardLabel(step);
                  return (
                    <button
                      key={step.id}
                      type="button"
                      aria-pressed={done}
                      onClick={() => {
                        void onToggleCampaignStep?.(step.id);
                        onRefocusGame?.();
                      }}
                      className="poe-route-step"
                    >
                      <span className="poe-route-check" aria-hidden="true" />
                      <span className="poe-route-objective">
                        <span
                          className={
                            done
                              ? "poe-route-done"
                              : step.optional && !isPermanentOrUnlockStep(step)
                                ? "poe-route-optional"
                                : undefined
                          }
                        >
                          {step.text}
                        </span>
                        {reward && (
                          <PoePlate
                            tone={done || !step.rewardCategory ? "iron" : REWARD_TONES[step.rewardCategory]}
                          >
                            <AssetImage
                              src={resolveCampaignStepIconUrl(step, activeActObj?.id)}
                              alt=""
                              width={16}
                              height={16}
                              loading="eager"
                              className="poe-quest-item"
                            />
                            <span>{reward}</span>
                          </PoePlate>
                        )}
                      </span>
                    </button>
                  );
                })
              )}
            </div>

            {(nextTransitionZone || adjacentDetours.length > 0) && (
              <div className="poe-route-links">
                <PoeDivider />
                {nextTransitionZone && (
                  <PoeButton
                    size="xs"
                    variant="ghost"
                    onClick={() => {
                      void onSelectCampaignZone?.(nextTransitionZone.id);
                      onRefocusGame?.();
                    }}
                  >
                    <ArrowRight size={14} className="shrink-0" />
                    <span className="min-w-0 flex-1 truncate">
                      Next: <span className="poe-route-target">{nextTransitionZone.name}</span>
                    </span>
                    <span className="poe-hud-caption">
                      Lv. <span className="poe-number">{nextTransitionZone.areaLevel}</span>
                    </span>
                  </PoeButton>
                )}

                {adjacentDetours.map((detour) => (
                  <PoeButton
                    key={detour.zone.id}
                    size="xs"
                    onClick={() => {
                      void onSelectCampaignZone?.(detour.zone.id);
                      onRefocusGame?.();
                    }}
                  >
                    <AssetImage
                      src={detour.iconUrl}
                      alt=""
                      width={16}
                      height={16}
                      loading="eager"
                      className="poe-quest-item"
                    />
                    <span className="min-w-0 flex-1 truncate">Detour: {detour.zone.name}</span>
                    <span className="poe-detour-reward">{detour.reward}</span>
                  </PoeButton>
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
            <p className="poe-empty">
              {tradeWhispersHudMode === "always"
                ? "No active trade whispers. Incoming and outgoing whispers will appear here."
                : "Trade Whispers appears automatically when a trade whisper arrives."}
            </p>
          );
        }
        return (
          <div className="poe-trades">
            {visibleWhispers.map((w, index) => (
              <div key={w.id}>
                {index > 0 && <PoeDivider />}
                <div className="poe-whisper" data-direction={w.direction}>
                  <WhisperCard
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
                </div>
              </div>
            ))}
            {activeWhispers.length > 3 && (
              <PoePlate tone="currency">
                +{activeWhispers.length - 3} more active in Right Dock
              </PoePlate>
            )}
          </div>
        );
      }

      default:
        return null;
    }
  };

  return (
    <div className={`pointer-events-none fixed inset-0 z-40 ${editMode ? "poe-hud-edit" : ""}`}>
      {(editMode || isPreview) && (
        <div className="poe-hud-banner poe-basalt">
          <PoePlate tone="gold">{editMode ? "HUD Edit Mode" : "HUD Layout Preview"}</PoePlate>
          <span>
            Drag a header to move it. Double-click to reset.
            {editMode && ` Press ${hotkeyEditLabel} or Esc to lock.`}
          </span>
          <PoeButton size="xs" variant="bronze" onClick={onExitEditMode}>
            <X size={12} />
            {editMode ? "Lock HUD" : "Close Preview"}
          </PoeButton>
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

        const isTrade = widget.widgetId === "trade_whispers";
        const widgetName = isActTracker
          ? "Act Tracker"
          : isTrade
            ? "Trade Whispers"
            : widget.widgetId === "session_profit"
              ? "Currency / h"
              : "Overlay";
        const live = isLiveZone || (!isManualBrowsing && Boolean(anchorLiveZoneId));

        return (
          <PoeHudShell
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
            }}
            surfaceOpacity={bgAlpha}
            dragging={isDragging}
            editing={editMode}
            headerProps={{
              className: isActTracker ? "poe-route-header" : undefined,
              onPointerDown: (e) => handlePointerDown(e, widget),
              onPointerMove: handlePointerMove,
              onPointerUp: () => finishDrag(true),
              onPointerCancel: () => finishDrag(false),
              onLostPointerCapture: () => finishDrag(false),
              onDoubleClick: () => handleResetWidgetPos(widget),
              title: "Drag to move · Double-click to reset position",
            }}
            heading={
              isActTracker ? (
                <>
                  <span className="poe-zone-stud" data-live={live} aria-hidden="true" />
                  <span className="poe-zone-title" title={actShortTitle}>
                    {actShortTitle}
                    {activeZone && <span className="poe-number">&nbsp;({activeZone.areaLevel})</span>}
                  </span>
                </>
              ) : (
                <>
                  <span className="truncate">{widgetName}</span>
                  {isTrade && activeWhispers.length > 0 && (
                    <span className="poe-number">({activeWhispers.length})</span>
                  )}
                </>
              )
            }
            actions={
              <>
                {phaseBadge && !isActTracker && <PoePlate tone="currency">{phaseBadge}</PoePlate>}
                {isActTracker && (
                  <>
                    <PoeButton
                      size="xs"
                      variant="ghost"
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
                      className="poe-hud-icon"
                    >
                      <ChevronLeft size={15} />
                    </PoeButton>
                    <PoeButton
                      size="xs"
                      variant="ghost"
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
                      className="poe-hud-icon"
                    >
                      <ChevronRight size={15} />
                    </PoeButton>
                    <PoeButton
                      size="xs"
                      variant={actFilter === "upgrades" ? "gold" : "iron"}
                      onClick={toggleActFilter}
                      title="Toggle between All steps and Upgrades & Unlocks only"
                      aria-pressed={actFilter === "upgrades"}
                    >
                      {actFilter === "upgrades" ? "Upgrades" : "All"}
                    </PoeButton>
                  </>
                )}
                <PoeButton
                  size="xs"
                  variant="ghost"
                  onClick={() => {
                    onSaveLayout({ ...widget, collapsed: !widget.collapsed });
                    onRefocusGame?.();
                  }}
                  title={widget.collapsed ? "Expand overlay card" : "Collapse overlay card"}
                  aria-label={widget.collapsed ? "Expand widget" : "Collapse widget"}
                  aria-expanded={!widget.collapsed}
                  className="poe-hud-icon"
                >
                  {widget.collapsed ? <ChevronDown size={15} /> : <ChevronUp size={15} />}
                </PoeButton>
              </>
            }
            onClose={() => handleCloseWidgetTabOnly(widget)}
            closeLabel={`Close ${widgetName} overlay`}
            closeTitle={
              isTrade
                ? "Close Trade Whispers overlay only (whispers still log to Trade Hub & Dock)"
                : "Close this overlay card only (tracking stays active; reopen from app or tray)"
            }
          >
            {!widget.collapsed && (
              <>
                {phaseBadge && isActTracker && (
                  <div className="poe-hud-row font-poe">
                    <span>Act Tracker Visibility</span>
                    <PoePlate tone="currency">{phaseBadge}</PoePlate>
                  </div>
                )}
                {renderWidgetBody(widget.widgetId)}
              </>
            )}
          </PoeHudShell>
        );
      })}
    </div>
  );
}
