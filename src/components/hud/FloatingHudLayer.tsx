import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronUp,
  Clock,
  GripHorizontal,
  MapPin,
  MessageSquare,
  Radio,
  X,
} from "lucide-react";
import { WhisperCard } from "@/components/trade/WhisperCard";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import { formatDurationHHMMSS } from "@/lib/formatDuration";
import { formatCompactNumber } from "@/lib/formatPrice";
import type {
  CampaignZone,
  GamePhase,
  HudVisibilityMode,
  HudWidgetLayout,
  MappingDashboardPayload,
  StashSessionDelta,
  TradeWhisperAction,
  TradeWhisperRecord,
} from "@/types/app";

interface FloatingHudLayerProps {
  layouts: HudWidgetLayout[];
  opacity: number;
  editMode: boolean;
  isPreview?: boolean;
  hotkeyEditLabel: string;
  actTrackerHudMode?: HudVisibilityMode;
  wealthHudMode?: HudVisibilityMode;
  activeActName: string;
  activeZone: CampaignZone | undefined;
  isLiveZone?: boolean;
  completedStepIds: Record<string, boolean>;
  sessionDelta?: StashSessionDelta | null;
  mappingDashboard?: MappingDashboardPayload | null;
  activeWhispers?: TradeWhisperRecord[];
  onWhisperAction?: (whisper: TradeWhisperRecord, action: TradeWhisperAction) => Promise<void> | void;
  onWhisperStatus?: (id: number, status: "active" | "done" | "dismissed") => Promise<void> | void;
  onWhisperLogPurchase?: (whisper: TradeWhisperRecord) => void;
  onSaveLayout: (layout: HudWidgetLayout) => void;
  onExitEditMode: () => void;
}

export function FloatingHudLayer({
  layouts,
  opacity,
  editMode,
  isPreview = false,
  hotkeyEditLabel,
  actTrackerHudMode = "auto",
  wealthHudMode = "auto",
  activeActName,
  activeZone,
  isLiveZone = false,
  completedStepIds,
  sessionDelta,
  mappingDashboard,
  activeWhispers = [],
  onWhisperAction,
  onWhisperStatus,
  onWhisperLogPurchase,
  onSaveLayout,
  onExitEditMode,
}: FloatingHudLayerProps) {
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [dragPos, setDragPos] = useState<{ x: number; y: number } | null>(null);
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  const dragOriginRef = useRef<{
    widget: HudWidgetLayout;
    startClientX: number;
    startClientY: number;
  } | null>(null);

  useEffect(() => {
    const isTicking = Boolean(
      mappingDashboard?.selectedSession?.active || mappingDashboard?.liveState.activeRunId,
    );
    if (!isTicking) return;
    const id = setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000);
    return () => clearInterval(id);
  }, [mappingDashboard?.selectedSession?.active, mappingDashboard?.liveState.activeRunId]);

  const bgAlpha = Math.min(1, Math.max(0.3, opacity / 100));
  const surfaceBg = `rgba(20, 18, 16, ${bgAlpha.toFixed(2)})`;
  const headerBg = `rgba(28, 24, 20, ${Math.min(1, bgAlpha + 0.04).toFixed(2)})`;

  const canDrag = editMode || isPreview;

  const handlePointerDown = (
    e: React.PointerEvent<HTMLDivElement>,
    widget: HudWidgetLayout,
  ) => {
    if (!canDrag) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDraggingId(widget.widgetId);
    setDragPos({ x: widget.x, y: widget.y });
    dragOriginRef.current = {
      widget,
      startClientX: e.clientX,
      startClientY: e.clientY,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const origin = dragOriginRef.current;
    if (!origin) return;
    const dx = e.clientX - origin.startClientX;
    const dy = e.clientY - origin.startClientY;
    const maxW = typeof window !== "undefined" ? window.innerWidth - 180 : 1100;
    const maxH = typeof window !== "undefined" ? window.innerHeight - 64 : 660;
    const nextX = Math.max(8, Math.min(maxW, origin.widget.x + dx));
    const nextY = Math.max(8, Math.min(maxH, origin.widget.y + dy));
    setDragPos({ x: nextX, y: nextY });
  };

  const handlePointerUp = () => {
    const origin = dragOriginRef.current;
    if (!origin) return;
    const finalPos = dragPos ?? { x: origin.widget.x, y: origin.widget.y };
    dragOriginRef.current = null;
    setDraggingId(null);
    setDragPos(null);
    onSaveLayout({
      ...origin.widget,
      x: Math.round(finalPos.x),
      y: Math.round(finalPos.y),
    });
  };

  const renderWidgetBody = (widgetId: string) => {
    switch (widgetId) {
      case "session_profit": {
        const live = mappingDashboard?.liveState;
        const summary = mappingDashboard?.mappingSummary;
        const sess = mappingDashboard?.selectedSession;
        const elapsedSecs = sess
          ? sess.active
            ? Math.max(0, nowSec - sess.startedAt)
            : summary?.sessionElapsedSecs ?? 0
          : sessionDelta?.elapsedSecs ?? 0;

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
            {live && live.locationKind !== "idle" && live.currentZoneName && (
              <div className="flex items-center justify-between text-[10.5px]">
                <span className="truncate font-medium text-[#DFC38E]">
                  {live.locationKind === "hideout"
                    ? "In Hideout"
                    : `${live.currentZoneName}${live.currentAreaLevel ? ` (Lv.${live.currentAreaLevel})` : ""}`}
                </span>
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
        const remainingSteps = allSteps.filter((st) => !completedStepIds[st.id]);
        const doneCount = allSteps.length - remainingSteps.length;
        return (
          <div className="flex flex-col gap-1.5 px-3 py-2.5">
            <div className="flex items-center justify-between gap-2 text-[11px]">
              <span className="flex min-w-0 items-center gap-1.5 font-medium text-[#DFC38E]">
                {isLiveZone && (
                  <Radio className="h-3 w-3 shrink-0 text-[#74DF84]" />
                )}
                <span className="truncate">
                  {activeActName} · {activeZone?.name ?? "Select Zone"}
                </span>
              </span>
              {activeZone && (
                <span className="shrink-0 text-[#857C6E] tabular-nums">
                  Lv.{activeZone.areaLevel} · {doneCount}/{allSteps.length}
                </span>
              )}
            </div>
            {remainingSteps.length === 0 ? (
              <p className="text-[11px] text-[#74DF84]">All steps completed for this zone.</p>
            ) : (
              <ul className="flex flex-col gap-1">
                {remainingSteps.slice(0, 3).map((step) => (
                  <li
                    key={step.id}
                    className="flex items-center justify-between gap-2 text-[11.5px] text-[#C5BCB0]"
                  >
                    <span className="truncate">• {step.text}</span>
                    {step.rewardLabel && (
                      <GainBadge variant="gain" className="shrink-0 text-[9.5px]">
                        {step.rewardLabel}
                      </GainBadge>
                    )}
                  </li>
                ))}
              </ul>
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
                Trade Whisper panel — hidden automatically until an active trade whisper arrives.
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
                }}
                onSetStatus={async (id, st) => {
                  await onWhisperStatus?.(id, st);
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

  const widgetHeaderMeta: Record<string, { title: string; icon: React.ReactNode }> = {
    session_profit: {
      title: "Session Profit",
      icon: <Clock className="h-3.5 w-3.5 text-[#A48B62]" />,
    },
    act_tracker: {
      title: "Act Tracker",
      icon: <MapPin className="h-3.5 w-3.5 text-[#3B9FE8]" />,
    },
    trade_whispers: {
      title:
        activeWhispers.length > 0
          ? `Trade Whispers (${activeWhispers.length})`
          : "Trade Whispers",
      icon: <MessageSquare className="h-3.5 w-3.5 text-[#D99B38]" />,
    },
  };

  const gamePhase: GamePhase = mappingDashboard?.liveState.gamePhase ?? "unknown";

  const shouldRenderWidget = (widget: HudWidgetLayout): boolean => {
    if (!widget.visible) return false;
    // In HUD Edit Mode (F8) or preview positioning, show all enabled widgets so user can place them
    if (editMode || isPreview) return true;

    switch (widget.widgetId) {
      case "trade_whispers":
        // Hide completely during live gameplay when no trade whisper is active
        return activeWhispers.length > 0;
      case "act_tracker":
        if (actTrackerHudMode === "hidden") return false;
        if (actTrackerHudMode === "always") return true;
        // Auto mode: hide Act Tracker automatically once in Endgame
        return gamePhase !== "endgame";
      case "session_profit":
        if (wealthHudMode === "hidden") return false;
        if (wealthHudMode === "always") return true;
        // Auto mode: show Session Wealth (curr/h) HUD only in Endgame
        return gamePhase === "endgame";
      default:
        return true;
    }
  };

  const editModeBadgeForWidget = (widgetId: string): string | null => {
    if (!editMode && !isPreview) return null;
    if (widgetId === "trade_whispers") return "Auto · On Trade";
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
              ? `HUD Edit Mode — Drag widgets to save positions · Press ${hotkeyEditLabel} or Esc to lock`
              : "HUD Layout Preview — Drag widgets to adjust and save positions"}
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

      {/* Draggable Floating Widgets */}
      {layouts
        .filter(shouldRenderWidget)
        .map((widget) => {
          const isDragging = draggingId === widget.widgetId;
          const posX = isDragging && dragPos ? dragPos.x : widget.x;
          const posY = isDragging && dragPos ? dragPos.y : widget.y;
          const meta = widgetHeaderMeta[widget.widgetId] ?? {
            title: widget.widgetId,
            icon: null,
          };
          const phaseBadge = editModeBadgeForWidget(widget.widgetId);

          return (
            <div
              key={widget.widgetId}
              style={{
                left: `${posX}px`,
                top: `${posY}px`,
                width: `${widget.width ?? 280}px`,
                backgroundColor: surfaceBg,
              }}
              className={`absolute rounded-[4px] border shadow-[0_10px_28px_rgba(0,0,0,0.72)] backdrop-blur-[4px] transition-shadow ${
                canDrag ? "pointer-events-auto" : "pointer-events-none"
              } ${
                isDragging
                  ? "z-50 border-[#D99B38] shadow-[0_0_18px_rgba(217,155,56,0.35)]"
                  : editMode
                    ? "border-[#6E5D42]"
                    : "border-[#4A4033]/85"
              }`}
            >
              <div
                aria-hidden="true"
                className="h-px w-full bg-gradient-to-r from-transparent via-[#8C7653]/80 to-transparent"
              />

              <div
                onPointerDown={(e) => handlePointerDown(e, widget)}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                style={{ backgroundColor: headerBg }}
                className={`flex items-center justify-between border-b border-[#2A251F]/90 px-2.5 py-1.5 ${
                  canDrag ? "cursor-grab active:cursor-grabbing" : ""
                }`}
              >
                <div className="flex items-center gap-1.5">
                  {canDrag && (
                    <GripHorizontal className="h-3.5 w-3.5 text-[#857C6E]" />
                  )}
                  {meta.icon}
                  <span className="font-display text-[11.5px] font-semibold tracking-wide text-[#EDE5D5]">
                    {meta.title}
                  </span>
                </div>

                <div className="flex items-center gap-1.5">
                  {phaseBadge && (
                    <span className="rounded-[2px] border border-[#4A4033] bg-[#161412] px-1.5 py-0.5 text-[9px] font-medium text-[#A48B62]">
                      {phaseBadge}
                    </span>
                  )}
                  {canDrag && (
                    <button
                      type="button"
                      onPointerDown={(e) => e.stopPropagation()}
                      onClick={() =>
                        onSaveLayout({ ...widget, collapsed: !widget.collapsed })
                      }
                      aria-label={widget.collapsed ? "Expand widget" : "Collapse widget"}
                      className="rounded p-0.5 text-[#857C6E] hover:bg-[#2A251F] hover:text-[#EDE5D5]"
                    >
                      {widget.collapsed ? (
                        <ChevronDown className="h-3.5 w-3.5" />
                      ) : (
                        <ChevronUp className="h-3.5 w-3.5" />
                      )}
                    </button>
                  )}
                </div>
              </div>

              {!widget.collapsed && renderWidgetBody(widget.widgetId)}
            </div>
          );
        })}
    </div>
  );
}
