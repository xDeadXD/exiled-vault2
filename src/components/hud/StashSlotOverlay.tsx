import { sanitizeUserError } from "@/lib/errors";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  Ban,
  Camera,
  Check,
  ChevronLeft,
  ChevronRight,
  Crosshair,
  Eye,
  EyeOff,
  Grid2x2,
  Grid3x3,
  Image as ImageIcon,
  Move,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  Wand2,
  X,
} from "lucide-react";
import { TabDetectorDiagnosticsPanel } from "@/components/stash/TabDetectorDiagnosticsPanel";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import { useAppStore } from "@/store/useAppStore";
import {
  autoCalibrateStashPane,
  captureLiveTabFingerprint,
  setStashCalibrationDraft,
} from "@/lib/stash";
import type {
  AutoCalibrationResult,
  StashLayoutOverride,
  StashOverlayCalibration,
  StashOverlayCurrencyMode,
  StashOverlayPayload,
  StashOverlayPriceBasis,
  StashOverlaySlotBadge,
  StashOverlayTabSummary,
  StashTabMicroOffset,
} from "@/types/app";

interface StashSlotOverlayProps {
  payload: StashOverlayPayload;
  league?: string;
  /** When rendered inside the main app (Browser QA / non-game preview), allow clicking tab switcher & calibration tools */
  isInAppPreview?: boolean;
  onSaveCalibration: (cal: StashOverlayCalibration) => void;
  onCancelCalibration: () => void;
  onSelectTab?: (tabKeyOrName: string, subTab?: string | null) => void;
  onChangeCurrencyMode?: (mode: StashOverlayCurrencyMode) => void;
  onChangePriceBasis?: (basis: StashOverlayPriceBasis) => void;
  onToggleAutoDetect?: (enabled: boolean) => void;
  onSaveLayoutOverride?: (rec: StashLayoutOverride) => void;
  onResetLayoutOverrides?: (tabKey: string) => void;
  onSaveTabMicroOffset?: (offset: StashTabMicroOffset) => void;
  onResetTabMicroOffset?: (resolutionKey: string, tabKey: string) => void;
  onAutoCalibrated?: (result: AutoCalibrationResult) => void;
  onClosePreview?: () => void;
}

/**
 * Transparent click-through In-Game Specialty & Grid Stash Slot Price Overlay.
 *
 * Visual Craft (Matched to PoE 2 Specialty Stash Reference):
 * - 100% click-through during gameplay (`pointer-events-none` + Win32 `set_ignore_cursor_events(true)`).
 * - Bottom-right anchored crisp `#F3EEE4` tabular-nums price + 13–14px currency orb icon over a
 *   subtle lower gradient scrim — never obscures top-left PoE 2 stack counts or item artwork.
 * - Amber warning triangle (`▲`) at bottom-right for unpriced slots.
 * - Subtle antique-gold inner frame glow on slots valued >= 1.0 Divine.
 * - Supports passive visual Auto-Sync status & confidence readout, sub-tab switching (Socketables),
 *   Vite dev real-screenshot backdrop QA, and Calibration Mode with per-slot nudge overrides.
 */
export function StashSlotOverlay({
  payload,
  league = "Forbidden Rites",
  isInAppPreview = false,
  onSaveCalibration,
  onCancelCalibration,
  onSelectTab,
  onChangeCurrencyMode,
  onChangePriceBasis,
  onToggleAutoDetect,
  onSaveLayoutOverride,
  onResetLayoutOverrides,
  onSaveTabMicroOffset,
  onResetTabMicroOffset,
  onAutoCalibrated,
  onClosePreview,
}: StashSlotOverlayProps) {
  const developerMode = useAppStore((s) => s.settings.developerMode);
  const [viewport, setViewport] = useState(() => ({
    w: typeof window !== "undefined" ? window.innerWidth : 1280,
    h: typeof window !== "undefined" ? window.innerHeight : 800,
  }));

  const activeTabObj: StashOverlayTabSummary | null = useMemo(() => {
    if (payload.tabs.length === 0) return null;
    return (
      payload.tabs.find(
        (t) => t.tabKey === payload.activeTab || t.tabName === payload.activeTab,
      ) ?? payload.tabs[0]
    );
  }, [payload.tabs, payload.activeTab]);

  const activeTabIndex = useMemo(() => {
    if (!activeTabObj) return 0;
    const idx = payload.tabs.findIndex((t) => t.tabKey === activeTabObj.tabKey);
    return idx >= 0 ? idx : 0;
  }, [payload.tabs, activeTabObj]);

  const targetAspect = activeTabObj?.aspectRatio && activeTabObj.aspectRatio > 0.4
    ? activeTabObj.aspectRatio
    : 1.0;

  const [draft, setDraft] = useState<StashOverlayCalibration>(() =>
    computeInitialCalibration(payload.calibration, isInAppPreview, targetAspect),
  );
  const [lockAspect, setLockAspect] = useState(true);
  const [gridOverride, setGridOverride] = useState<12 | 24 | null>(null);
  const [showDevBackdrop, setShowDevBackdrop] = useState(true);
  const [activeToolPanel, setActiveToolPanel] = useState<"none" | "nudge" | "diagnostics">("none");
  const nudgePanelOpen = activeToolPanel === "nudge";
  const diagnosticsOpen = activeToolPanel === "diagnostics";
  const [capturingFingerprint, setCapturingFingerprint] = useState(false);
  const [autoCalibrating, setAutoCalibrating] = useState(false);
  const [fingerprintFeedback, setFingerprintFeedback] = useState<{
    kind: "ok" | "err";
    text: string;
  } | null>(null);
  const [selectedSlotId, setSelectedSlotId] = useState<string | null>(null);
  const [slotDraft, setSlotDraft] = useState<{
    nx: number;
    ny: number;
    nw: number;
    nh: number;
    itemName: string;
  } | null>(null);
  const [microDraft, setMicroDraft] = useState<{
    dx: number;
    dy: number;
    dw: number;
    dh: number;
  }>({ dx: 0, dy: 0, dw: 0, dh: 0 });

  const dragRef = useRef<{
    mode: "move" | "resize-se" | "resize-e" | "resize-s";
    startX: number;
    startY: number;
    origin: StashOverlayCalibration;
  } | null>(null);

  // Sync draft ONLY when saved calibration version/resolution changes — NEVER snap back on 1s detector ticks!
  const calSyncKey = `${payload.calibration.resolutionKey}|${payload.calibration.updatedAt}|${
    isInAppPreview ? "preview" : "hud"
  }`;
  const lastCalSyncKeyRef = useRef<string>(calSyncKey);

  useEffect(() => {
    if (calSyncKey !== lastCalSyncKeyRef.current && dragRef.current === null) {
      lastCalSyncKeyRef.current = calSyncKey;
      setDraft(computeInitialCalibration(payload.calibration, isInAppPreview, targetAspect));
    }
  }, [calSyncKey, payload.calibration, isInAppPreview, targetAspect]);

  // Keep viewport synced on resize AND whenever resolutionKey updates after HUD alignment
  useEffect(() => {
    const syncViewport = () =>
      setViewport({ w: window.innerWidth, h: window.innerHeight });
    syncViewport();
    window.addEventListener("resize", syncViewport);
    return () => window.removeEventListener("resize", syncViewport);
  }, [payload.resolutionKey]);

  // Stream live unsaved draft box to Rust during Calibration Mode so Diagnostics & Capture use exact box
  useEffect(() => {
    if (!payload.calibrationMode || isInAppPreview) {
      void setStashCalibrationDraft(null);
      return;
    }
    const timer = window.setTimeout(() => {
      void setStashCalibrationDraft({
        ...draft,
        resolutionKey: payload.resolutionKey,
      });
    }, 120);
    return () => window.clearTimeout(timer);
  }, [draft, payload.calibrationMode, payload.resolutionKey, isInAppPreview]);

  useEffect(() => {
    return () => {
      void setStashCalibrationDraft(null);
    };
  }, []);

  useEffect(() => {
    if (!fingerprintFeedback) return;
    const t = window.setTimeout(() => setFingerprintFeedback(null), 4200);
    return () => window.clearTimeout(t);
  }, [fingerprintFeedback]);

  // Reset selected nudge slot & sync active tab's saved micro-offset when tab/subtab changes
  const savedMicroForActive = activeTabObj
    ? payload.tabMicroOffsets?.[activeTabObj.tabKey] ?? null
    : null;
  const savedMicroKey = savedMicroForActive
    ? `${savedMicroForActive.tabKey}|${savedMicroForActive.dx}|${savedMicroForActive.dy}|${savedMicroForActive.dw}|${savedMicroForActive.dh}`
    : `${activeTabObj?.tabKey ?? ""}|0|0|0|0`;

  useEffect(() => {
    setSelectedSlotId(null);
    setSlotDraft(null);
  }, [activeTabObj?.tabKey, activeTabObj?.activeSubTab]);

  useEffect(() => {
    setMicroDraft({
      dx: savedMicroForActive?.dx ?? 0,
      dy: savedMicroForActive?.dy ?? 0,
      dw: savedMicroForActive?.dw ?? 0,
      dh: savedMicroForActive?.dh ?? 0,
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [savedMicroKey]);

  if (!payload.visible && !payload.calibrationMode && !isInAppPreview) {
    return null;
  }

  const interactive = payload.calibrationMode || isInAppPreview;
  const isSuppressedSubTab = Boolean(activeTabObj?.suppressOverlay);
  // Never show any overlay or badges in live gameplay on dynamic suppressed sub-tabs (Tablets/Trials/Wombgifts)
  if (!interactive && isSuppressedSubTab) {
    return null;
  }

  const baseCal = payload.calibrationMode
    ? draft
    : computeInitialCalibration(payload.calibration, isInAppPreview, targetAspect);

  const activeMicro =
    payload.calibrationMode && nudgePanelOpen
      ? microDraft
      : {
          dx: savedMicroForActive?.dx ?? 0,
          dy: savedMicroForActive?.dy ?? 0,
          dw: savedMicroForActive?.dw ?? 0,
          dh: savedMicroForActive?.dh ?? 0,
        };

  const cal: StashOverlayCalibration = {
    ...baseCal,
    normX: clamp(baseCal.normX + activeMicro.dx, 0, 0.94),
    normY: clamp(baseCal.normY + activeMicro.dy, 0, 0.94),
    normWidth: clamp(baseCal.normWidth + activeMicro.dw, 0.1, 0.98),
    normHeight: clamp(baseCal.normHeight + activeMicro.dh, 0.1, 0.98),
  };

  const isSpecialtyLayout = activeTabObj?.layoutKind === "specialty";
  const gridSize: 12 | 24 =
    gridOverride ??
    (payload.calibrationMode
      ? draft.defaultGridSize
      : activeTabObj?.gridSize ?? cal.defaultGridSize);

  const paneLeft = Math.round(cal.normX * viewport.w);
  const paneTop = Math.round(cal.normY * viewport.h);
  const paneWidth = Math.round(cal.normWidth * viewport.w);
  const paneHeight = Math.round(cal.normHeight * viewport.h);

  const cellW = paneWidth / gridSize;
  const cellH = paneHeight / gridSize;

  const startDrag = (
    e: React.PointerEvent<HTMLElement>,
    mode: "move" | "resize-se" | "resize-e" | "resize-s",
  ) => {
    if (!payload.calibrationMode || nudgePanelOpen) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = {
      mode,
      startX: e.clientX,
      startY: e.clientY,
      origin: draft,
    };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLElement>) => {
    const d = dragRef.current;
    if (!d) return;
    const dxNorm = (e.clientX - d.startX) / Math.max(1, viewport.w);
    const dyNorm = (e.clientY - d.startY) / Math.max(1, viewport.h);

    if (d.mode === "move") {
      setDraft({
        ...d.origin,
        normX: clamp(d.origin.normX + dxNorm, 0, Math.max(0, 1 - d.origin.normWidth)),
        normY: clamp(d.origin.normY + dyNorm, 0, Math.max(0, 1 - d.origin.normHeight)),
      });
    } else if (d.mode === "resize-se") {
      if (lockAspect) {
        const originW = d.origin.normWidth * viewport.w;
        const deltaPx = (e.clientX - d.startX + (e.clientY - d.startY)) * 0.5;
        const maxW = Math.min(
          (1 - d.origin.normX) * viewport.w,
          (1 - d.origin.normY) * viewport.h * targetAspect,
        );
        const nextW = clamp(originW + deltaPx, 200, Math.max(200, maxW));
        const nextH = nextW / targetAspect;
        setDraft({
          ...d.origin,
          normWidth: nextW / viewport.w,
          normHeight: nextH / viewport.h,
        });
      } else {
        setDraft({
          ...d.origin,
          normWidth: clamp(d.origin.normWidth + dxNorm, 0.14, 1 - d.origin.normX),
          normHeight: clamp(d.origin.normHeight + dyNorm, 0.16, 1 - d.origin.normY),
        });
      }
    } else if (d.mode === "resize-e") {
      setDraft({
        ...d.origin,
        normWidth: clamp(d.origin.normWidth + dxNorm, 0.14, 1 - d.origin.normX),
      });
    } else if (d.mode === "resize-s") {
      setDraft({
        ...d.origin,
        normHeight: clamp(d.origin.normHeight + dyNorm, 0.16, 1 - d.origin.normY),
      });
    }
  };

  const handlePointerUp = () => {
    dragRef.current = null;
  };

  const cycleTab = (delta: number) => {
    if (!onSelectTab || payload.tabs.length <= 1) return;
    const nextIdx = (activeTabIndex + delta + payload.tabs.length) % payload.tabs.length;
    const next = payload.tabs[nextIdx];
    setGridOverride(null);
    onSelectTab(next.tabKey, next.subTabs[0]?.subTabKey ?? null);
  };

  const selectSlotForNudge = (slot: StashOverlaySlotBadge) => {
    setSelectedSlotId(slot.slotId);
    setSlotDraft({
      nx: slot.nx,
      ny: slot.ny,
      nw: slot.nw,
      nh: slot.nh,
      itemName: slot.name,
    });
  };

  const adjustSlotDraft = (field: "nx" | "ny" | "nw" | "nh", delta: number) => {
    setSlotDraft((prev) => {
      if (!prev) return prev;
      const min = field === "nw" || field === "nh" ? 0.02 : 0.0;
      const max = field === "nw" || field === "nh" ? 0.45 : 0.98;
      return {
        ...prev,
        [field]: Number(clamp(prev[field] + delta, min, max).toFixed(4)),
      };
    });
  };

  const hasSubTabs = (activeTabObj?.subTabs.length ?? 0) > 1;
  const pillWidth = Math.max(paneWidth, 490);
  const pillLeft = clamp(paneLeft, 54, Math.max(54, viewport.w - pillWidth - 12));
  const pillBottom = Math.max(4, viewport.h - paneTop + 6);
  const currencyMode = (payload.currencyMode || "auto") as StashOverlayCurrencyMode;
  const priceBasis = (payload.priceBasis || "unit") as StashOverlayPriceBasis;
  const canShowBackdrop =
    developerMode &&
    isInAppPreview &&
    Boolean(activeTabObj?.measuredFromScreenshot) &&
    Boolean(activeTabObj?.tabKey);

  const devBackdropUrl = activeTabObj
    ? `/ev-dev-stash-ref/${encodeURIComponent(activeTabObj.tabKey)}${
        activeTabObj.activeSubTab ? `?sub=${encodeURIComponent(activeTabObj.activeSubTab)}` : ""
      }`
    : "";

  const slotsToRender = isSuppressedSubTab ? [] : activeTabObj?.slots ?? [];
  const hiddenSlots = activeTabObj?.hiddenSlots ?? [];
  const hasMicroOffset =
    Math.abs(microDraft.dx) > 1e-6 ||
    Math.abs(microDraft.dy) > 1e-6 ||
    Math.abs(microDraft.dw) > 1e-6 ||
    Math.abs(microDraft.dh) > 1e-6;
  const autoDetect = payload.autoDetect;
  const manualPauseSecs = autoDetect.manualOverrideRemainingSecs ?? 0;
  const hasCustomFingerprintForActive = Boolean(
    activeTabObj &&
      (autoDetect.customFingerprintTabs ?? []).some(
        (k) => k.toLowerCase() === activeTabObj.tabKey.toLowerCase(),
      ),
  );

  const applyAutoCalResult = (res: AutoCalibrationResult) => {
    setDraft(res.afterRect);
    const fmtD = (v: number) => (v >= 0 ? `+${v}` : `${v}`);
    const pct = Math.round(res.similarity * 100);
    setFingerprintFeedback({
      kind: "ok",
      text: developerMode
        ? `Auto-Calibrated on ${res.matchedTabName}${
            res.matchedSubTabKey ? ` (${res.matchedSubTabKey})` : ""
          } · ${pct}% · Δ(${fmtD(res.pixelDeltaX)}, ${fmtD(res.pixelDeltaY)}, ${fmtD(
            res.pixelDeltaW,
          )}, ${fmtD(res.pixelDeltaH)}px) in ${res.elapsedMs}ms.`
        : `Auto-aligned to ${res.matchedTabName} (${pct}% match).`,
    });
    onAutoCalibrated?.(res);
  };

  const handleAutoCalibrate = async () => {
    setAutoCalibrating(true);
    setFingerprintFeedback(null);
    try {
      const res = await autoCalibrateStashPane(league);
      applyAutoCalResult(res);
    } catch (err) {
      setFingerprintFeedback({
        kind: "err",
        text: sanitizeUserError(err, "Auto-alignment could not detect an open specialty stash tab."),
      });
    } finally {
      setAutoCalibrating(false);
    }
  };

  const adjustMicroDraft = (field: "dx" | "dy" | "dw" | "dh", delta: number) => {
    setMicroDraft((prev) => ({
      ...prev,
      [field]: Number(clamp(prev[field] + delta, -0.05, 0.05).toFixed(4)),
    }));
  };

  const handleCaptureLiveFingerprint = async () => {
    if (!activeTabObj || !isSpecialtyLayout) return;
    setCapturingFingerprint(true);
    setFingerprintFeedback(null);
    try {
      await captureLiveTabFingerprint(league, activeTabObj.tabKey, {
        ...draft,
        resolutionKey: payload.resolutionKey,
        defaultGridSize: gridSize,
      });
      setFingerprintFeedback({
        kind: "ok",
        text: `Saved visual calibration sample for ${activeTabObj.tabName}.`,
      });
    } catch (err) {
      setFingerprintFeedback({
        kind: "err",
        text: sanitizeUserError(err, "Could not save visual calibration sample."),
      });
    } finally {
      setCapturingFingerprint(false);
    }
  };

  return (
    <div
      className={`fixed inset-0 z-50 ${
        isInAppPreview
          ? "bg-[#0D0C0A]/62 backdrop-blur-[1px]"
          : payload.calibrationMode
            ? "bg-transparent"
            : "pointer-events-none bg-transparent"
      }`}
    >
      {/* Floating Compact Top Pill anchored strictly 6px ABOVE the Calibrated Stash Pane */}
      <div
        style={{
          left: `${pillLeft}px`,
          bottom: `${pillBottom}px`,
          width: `${pillWidth}px`,
        }}
        className={`absolute z-20 flex flex-col gap-1.5 rounded-[4px] border border-[#6E5D42] bg-[#141210]/96 px-2.5 py-1.5 text-[11px] shadow-[0_10px_28px_rgba(0,0,0,0.9)] backdrop-blur-[4px] ${
          interactive ? "pointer-events-auto" : "pointer-events-none"
        }`}
      >
        <div className="flex flex-nowrap items-center justify-between gap-1.5">
          {/* Left: Tab Icon + Selector + Prev/Next */}
          <div className="flex min-w-0 items-center gap-1">
            {interactive && payload.tabs.length > 1 && onSelectTab && (
              <button
                type="button"
                onClick={() => cycleTab(-1)}
                title="Previous tab (Alt+Left)"
                aria-label="Previous overlay tab"
                className="flex h-6 w-5 shrink-0 items-center justify-center rounded-[2px] border border-[#3B3328] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                <ChevronLeft className="h-3.5 w-3.5" />
              </button>
            )}

            {activeTabObj?.iconUrl && (
              <AssetImage
                src={activeTabObj.iconUrl}
                alt={activeTabObj.tabName}
                width={16}
                height={16}
                className="h-[16px] w-[16px] shrink-0 object-contain"
              />
            )}

            {interactive && payload.tabs.length > 1 && onSelectTab ? (
              <select
                aria-label="Active overlay stash tab"
                value={activeTabObj?.tabKey ?? ""}
                onChange={(e) => {
                  const chosen = payload.tabs.find((t) => t.tabKey === e.target.value);
                  setGridOverride(null);
                  onSelectTab(
                    e.target.value,
                    chosen?.subTabs[0]?.subTabKey ?? null,
                  );
                }}
                className="h-6 max-w-[205px] truncate rounded-[2px] border border-[#4A4033] bg-[#1F1C18] px-1.5 text-[11px] font-semibold text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              >
                {payload.tabs.map((t, idx) => (
                  <option key={t.tabKey} value={t.tabKey}>
                    {idx + 1}/{payload.tabs.length} ·{" "}
                    {t.tabKey === "socketables" ? "Socketables" : t.tabName}
                    {t.layoutKind === "grid" ? ` (${t.gridSize}×${t.gridSize})` : ""}
                  </option>
                ))}
              </select>
            ) : (
              <span className="truncate font-display text-[13px] font-semibold text-[#EDE5D5]">
                {activeTabObj?.tabName ?? "Stash Overlay"}
              </span>
            )}

            {interactive && payload.tabs.length > 1 && onSelectTab && (
              <button
                type="button"
                onClick={() => cycleTab(1)}
                title="Next tab (Alt+Right)"
                aria-label="Next overlay tab"
                className="flex h-6 w-5 shrink-0 items-center justify-center rounded-[2px] border border-[#3B3328] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              >
                <ChevronRight className="h-3.5 w-3.5" />
              </button>
            )}

            {!interactive && payload.tabs.length > 1 && (
              <span className="shrink-0 rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 text-[10px] text-[#A48B62] tabular-nums">
                {activeTabIndex + 1}/{payload.tabs.length} · Alt+←/→
              </span>
            )}

            {!isSpecialtyLayout && (
              <span className="shrink-0 rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 text-[10px] text-[#A48B62] tabular-nums">
                {gridSize}×{gridSize}
              </span>
            )}
          </div>

          {/* Right: Currency Mode, Basis Toggle, Auto-Sync Badge, Value & Close */}
          <div className="flex shrink-0 items-center gap-1 tabular-nums">
            {/* Auto | Div | Ex Segmented Pill */}
            {interactive && onChangeCurrencyMode ? (
              <div
                className="flex overflow-hidden rounded-[2px] border border-[#3B3328] bg-[#110F0D]"
                title="Cycle currency display (Alt+Up)"
              >
                {(
                  [
                    { key: "auto", label: "Auto" },
                    { key: "divine", label: "Div" },
                    { key: "exalt", label: "Ex" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.key}
                    type="button"
                    onClick={() => onChangeCurrencyMode(opt.key)}
                    className={`px-1.5 py-0.5 text-[10px] font-semibold ${
                      currencyMode === opt.key
                        ? "bg-[#4A3E2D] text-[#FFF6E0]"
                        : "text-[#857C6E] hover:text-[#C5BCB0]"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            ) : (
              <span className="rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 text-[10px] font-medium text-[#C5BCB0] uppercase">
                {currencyMode} · Alt+↑
              </span>
            )}

            {/* Unit | Stack toggle when synced quantities exist */}
            {activeTabObj?.hasSyncedQuantities &&
              (interactive && onChangePriceBasis ? (
                <div className="flex overflow-hidden rounded-[2px] border border-[#3B3328] bg-[#110F0D]">
                  {(
                    [
                      { key: "unit", label: "Unit" },
                      { key: "stack", label: "Stack" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.key}
                      type="button"
                      onClick={() => onChangePriceBasis(opt.key)}
                      className={`px-1.5 py-0.5 text-[10px] font-semibold ${
                        priceBasis === opt.key
                          ? "bg-[#3A3022] text-[#DFC38E]"
                          : "text-[#857C6E] hover:text-[#C5BCB0]"
                      }`}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              ) : (
                <span className="rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 text-[10px] text-[#DFC38E]">
                  {priceBasis === "stack" ? "Stack" : "Unit"}
                </span>
              ))}

            {/* Passive Visual Auto-Sync Badge */}
            {interactive && onToggleAutoDetect ? (
              <button
                type="button"
                onClick={() => onToggleAutoDetect(!autoDetect.enabled)}
                title="Switch between Auto-detect in Hideout and Manual Hotkey Only"
                className={`inline-flex items-center gap-1 rounded-[2px] border px-1.5 py-0.5 text-[10px] font-medium ${
                  autoDetect.enabled
                    ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                    : "border-[#2A251F] bg-[#110F0D] text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                <Eye className="h-3 w-3" />
                <span>{autoDetect.enabled ? "Auto-detect" : "Manual Hotkey"}</span>
              </button>
            ) : (
              autoDetect.enabled &&
              (manualPauseSecs > 0 ? (
                <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#593E20] bg-[#241A10]/92 px-1.5 py-0.5 text-[10px] font-medium text-[#D99B38] tabular-nums">
                  <span className="h-1.5 w-1.5 rounded-full bg-[#D99B38]" />
                  <span>Manual · {manualPauseSecs}s</span>
                </span>
              ) : autoDetect.isBlackFrame ? (
                <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#6B2D2D] bg-[#291313]/92 px-1.5 py-0.5 text-[10px] font-medium text-[#F0A4A4]">
                  <span className="h-1.5 w-1.5 rounded-full bg-[#E05A5A]" />
                  <span>Capture Blocked</span>
                </span>
              ) : (
                <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#294D33] bg-[#1A3020]/90 px-1.5 py-0.5 text-[10px] font-medium text-[#74DF84] tabular-nums">
                  <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84]" />
                  <span>
                    {autoDetect.detectedTabKey
                      ? `Auto · ${Math.round(autoDetect.confidence * 100)}%`
                      : "Auto"}
                  </span>
                </span>
              ))
            )}

            {/* Real Screenshot Backdrop toggle in Vite Dev Preview */}
            {canShowBackdrop && (
              <button
                type="button"
                onClick={() => setShowDevBackdrop((v) => !v)}
                title="Toggle real PoE 2 stash screenshot behind overlay badges for pixel alignment QA"
                className={`inline-flex items-center gap-1 rounded-[2px] border px-1.5 py-0.5 text-[10px] font-medium ${
                  showDevBackdrop
                    ? "border-[#6E5D42] bg-[#3E362A]/85 text-[#EDE5D5]"
                    : "border-[#2A251F] bg-[#110F0D] text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                <ImageIcon className="h-3 w-3" />
                <span>Ref</span>
              </button>
            )}

            {/* Tab Total (when quantities exist) or Priced Slot Count */}
            {activeTabObj?.hasSyncedQuantities ? (
              <div className="inline-flex items-center gap-1 text-[10.5px] font-semibold text-[#EDE5D5]">
                <span>{formatCompactNumber(activeTabObj.totalValueDivine)}</span>
                <CurrencyGlyph kind="divine" size={12} />
                <span className="text-[#857C6E]">/</span>
                <span>{formatCompactNumber(activeTabObj.totalValueExalt)}</span>
                <CurrencyGlyph kind="exalt" size={12} />
              </div>
            ) : (
              <span
                title={`${slotsToRender.filter((s) => s.hasPrice).length} of ${slotsToRender.length} slots priced`}
                className="text-[10px] text-[#857C6E]"
              >
                {slotsToRender.filter((s) => s.hasPrice).length}/{slotsToRender.length}
              </span>
            )}

            {isInAppPreview && !payload.calibrationMode && onClosePreview && (
              <button
                type="button"
                onClick={onClosePreview}
                aria-label="Close overlay preview"
                className="rounded p-0.5 text-[#857C6E] hover:bg-[#2A251F] hover:text-[#EDE5D5]"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        </div>

        {/* Sub-Tab Selector Row (Socketables: RUNES / KALGUURAN RUNES / SOUL CORES / IDOLS / ANCIENT AUGMENTS) */}
        {hasSubTabs && activeTabObj && (
          <div className="flex items-center justify-between gap-1 border-t border-[#2A251F]/90 pt-1">
            <div className="flex flex-wrap items-center gap-1">
              {activeTabObj.subTabs.map((st) => {
                const isActive = st.subTabKey === activeTabObj.activeSubTab;
                return (
                  <button
                    key={st.subTabKey}
                    type="button"
                    disabled={!interactive || !onSelectTab}
                    onClick={() => onSelectTab?.(activeTabObj.tabKey, st.subTabKey)}
                    className={`rounded-[2px] border px-1.5 py-0.5 text-[9.5px] font-semibold tracking-wide uppercase transition-colors ${
                      isActive
                        ? "border-[#8C7653] bg-[#3E362A] text-[#EDE5D5]"
                        : "border-[#2A251F] bg-[#110F0D] text-[#857C6E] hover:border-[#4A4033] hover:text-[#C5BCB0]"
                    }`}
                  >
                    {st.label}
                  </button>
                );
              })}
            </div>
            <span
              title="Press Alt+Down to cycle sub-tabs in-game"
              className="shrink-0 rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 font-mono text-[9.5px] text-[#857C6E]"
            >
              Alt+↓
            </span>
          </div>
        )}
      </div>

      {/* Calibrated Stash Pane Bounding Box */}
      <div
        style={{
          left: `${paneLeft}px`,
          top: `${paneTop}px`,
          width: `${paneWidth}px`,
          height: `${paneHeight}px`,
        }}
        className={`absolute overflow-hidden ${
          payload.calibrationMode
            ? isInAppPreview
              ? "pointer-events-auto border-2 border-[#D99B38] bg-[#12100E]/42 shadow-[0_0_28px_rgba(217,155,56,0.3)]"
              : "pointer-events-auto border-2 border-[#D99B38] bg-[#12100E]/14 shadow-[0_0_24px_rgba(217,155,56,0.28)]"
            : isInAppPreview
              ? "pointer-events-none border border-[#6E5D42]/85 bg-[#110F0D]/95 shadow-[0_18px_48px_rgba(0,0,0,0.88)]"
              : "pointer-events-none bg-transparent"
        }`}
      >
        {/* True PoE 2 Canonical 4K Stash Inner Pane Screenshot Backdrop (Vite Dev QA Mode) */}
        {canShowBackdrop && showDevBackdrop && activeTabObj && (
          <svg
            viewBox="35 254 1260 1260"
            preserveAspectRatio="none"
            aria-label={`${activeTabObj.tabName} canonical reference stash backdrop`}
            className="pointer-events-none absolute inset-0 h-full w-full select-none"
          >
            <image
              href={devBackdropUrl}
              x="0"
              y="0"
              width="3840"
              height="2160"
              preserveAspectRatio="none"
            />
          </svg>
        )}

        {/* Dynamic Suppressed Sub-Tab Notice (Tablets / Trials / Wombgifts — Zero Overlay In-Game) */}
        {isSuppressedSubTab && interactive && (
          <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center p-4">
            <div className="flex max-w-[360px] flex-col items-center gap-1.5 rounded-[4px] border border-[#6E5D42] bg-[#141210]/94 px-4 py-3 text-center shadow-[0_12px_32px_rgba(0,0,0,0.92)]">
              <div className="flex items-center gap-1.5 text-[12px] font-semibold text-[#D99B38]">
                <Ban className="h-3.5 w-3.5" />
                <span>Dynamic Grid Sub-Tab — Overlay Suppressed In-Game</span>
              </div>
              <p className="text-[11px] leading-snug text-[#C5BCB0]">
                {activeTabObj?.tabName} / {activeTabObj?.activeSubTab.toUpperCase()} uses a
                variable item grid with no fixed specialty slots. ExileVault II automatically hides
                all slot badges here.
              </p>
            </div>
          </div>
        )}

        {/* Fallback Dark Specialty Frame when Backdrop is Off or Unmeasured Template */}
        {isInAppPreview && (!canShowBackdrop || !showDevBackdrop) && (
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0"
            style={{
              background:
                "radial-gradient(ellipse at 50% 45%, #1E1A15 0%, #100E0C 78%, #0B0A08 100%)",
            }}
          />
        )}

        {/* Grid Cell Lines (for Grid tabs in Calibration / Preview) */}
        {!isSpecialtyLayout && (payload.calibrationMode || isInAppPreview) && (
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0"
            style={{
              backgroundImage: `linear-gradient(to right, rgba(180,152,102,${
                payload.calibrationMode ? "0.34" : "0.15"
              }) 1px, transparent 1px), linear-gradient(to bottom, rgba(180,152,102,${
                payload.calibrationMode ? "0.34" : "0.15"
              }) 1px, transparent 1px)`,
              backgroundSize: `${cellW}px ${cellH}px`,
            }}
          />
        )}

        {/* Specialty / Grid Per-Slot Bottom-Right Price Badges */}
        {slotsToRender.map((slot) => {
          const isBeingNudged =
            payload.calibrationMode && nudgePanelOpen && selectedSlotId === slot.slotId && slotDraft;
          const effSlot: StashOverlaySlotBadge = isBeingNudged
            ? {
                ...slot,
                nx: slotDraft.nx,
                ny: slotDraft.ny,
                nw: slotDraft.nw,
                nh: slotDraft.nh,
              }
            : slot;

          return (
            <SlotPriceBadge
              key={slot.itemFingerprint || slot.slotId}
              slot={effSlot}
              isSpecialty={isSpecialtyLayout}
              gridSize={gridSize}
              paneWidth={paneWidth}
              paneHeight={paneHeight}
              cellW={cellW}
              cellH={cellH}
              priceBasis={priceBasis}
              showOutline={
                payload.calibrationMode || (isInAppPreview && (!canShowBackdrop || !showDevBackdrop))
              }
              selectable={payload.calibrationMode && nudgePanelOpen}
              selected={selectedSlotId === slot.slotId}
              developerMode={developerMode}
              onSelect={() => selectSlotForNudge(slot)}
            />
          );
        })}

        {/* Drag & Resize Controls (Calibration Mode Only — 100% unobstructed interior, status strip sits above bottom bar) */}
        {payload.calibrationMode && !nudgePanelOpen && (
          <>
            <div
              onPointerDown={(e) => startDrag(e, "move")}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerCancel={handlePointerUp}
              title="Drag anywhere inside the stash pane to align over PoE 2"
              className="absolute inset-0 cursor-move"
            />

            {/* Right edge resize handle */}
            <div
              onPointerDown={(e) => startDrag(e, "resize-e")}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerCancel={handlePointerUp}
              title="Resize width"
              className="absolute top-1/2 -right-1.5 h-10 w-3 -translate-y-1/2 cursor-ew-resize rounded-[2px] border border-[#EDE5D5] bg-[#D99B38]"
            />

            {/* Bottom edge resize handle */}
            <div
              onPointerDown={(e) => startDrag(e, "resize-s")}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerCancel={handlePointerUp}
              title="Resize height"
              className="absolute -bottom-1.5 left-1/2 h-3 w-10 -translate-x-1/2 cursor-ns-resize rounded-[2px] border border-[#EDE5D5] bg-[#D99B38]"
            />

            {/* Bottom-right corner resize handle */}
            <div
              onPointerDown={(e) => startDrag(e, "resize-se")}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerCancel={handlePointerUp}
              title="Resize stash pane box"
              className="absolute -right-2 -bottom-2 h-4 w-4 cursor-nwse-resize rounded-[2px] border-2 border-[#EDE5D5] bg-[#D99B38] shadow"
            />
          </>
        )}
      </div>

      {/* Floating Slot Nudge, Hide/Restore & Per-Tab Micro-Offset Editor Panel */}
      {payload.calibrationMode && nudgePanelOpen && activeTabObj && isSpecialtyLayout && (
        <div
          style={{
            left: `${Math.min(paneLeft + paneWidth + 14, Math.max(16, viewport.w - 336))}px`,
            top: `${Math.max(40, Math.min(paneTop, viewport.h - 520))}px`,
          }}
          className="pointer-events-auto absolute z-30 flex max-h-[calc(100vh-112px)] w-[324px] flex-col gap-2.5 overflow-y-auto rounded-[4px] border border-[#6E5D42] bg-[#161412]/97 p-3 shadow-[0_18px_48px_rgba(0,0,0,0.92)]"
        >
          <div className="flex items-center justify-between border-b border-[#2A251F] pb-2">
            <div className="flex items-center gap-1.5 text-[12px] font-semibold text-[#EDE5D5]">
              <SlidersHorizontal className="h-3.5 w-3.5 text-[#D99B38]" />
              <span>Slot Nudge &amp; Micro-Offset</span>
            </div>
            <button
              type="button"
              onClick={() => setActiveToolPanel("none")}
              className="rounded p-0.5 text-[#857C6E] hover:text-[#EDE5D5]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <p className="text-[11px] leading-snug text-[#857C6E]">
            Click any slot on <strong className="text-[#EDE5D5]">{activeTabObj.tabName}</strong> to
            nudge its bounds or hide a slot if PoE 2 updates a layout.
          </p>

          <select
            aria-label="Choose slot to nudge"
            value={selectedSlotId ?? ""}
            onChange={(e) => {
              const found = slotsToRender.find((s) => s.slotId === e.target.value);
              if (found) selectSlotForNudge(found);
            }}
            className="h-[30px] rounded-[3px] border border-[#3B3328] bg-[#110F0D] px-2 text-[11.5px] text-[#EDE5D5] focus:border-[#6E5D42] focus:outline-none"
          >
            <option value="">Select slot…</option>
            {slotsToRender.map((s) => (
              <option key={s.slotId} value={s.slotId}>
                {developerMode ? `${s.name} (${s.slotId})` : s.name}
              </option>
            ))}
          </select>

          {slotDraft && selectedSlotId && (
            <div className="flex flex-col gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#110F0D] p-2 text-[11px] tabular-nums">
              {(
                [
                  { key: "nx", label: "X" },
                  { key: "ny", label: "Y" },
                  { key: "nw", label: "W" },
                  { key: "nh", label: "H" },
                ] as const
              ).map(({ key, label }) => (
                <div key={key} className="flex items-center justify-between gap-2">
                  <span className="w-5 font-semibold text-[#A48B62]">{label}</span>
                  <span className="text-[#EDE5D5]">
                    {developerMode
                      ? slotDraft[key].toFixed(4)
                      : `${(slotDraft[key] * 100).toFixed(1)}%`}
                  </span>
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => adjustSlotDraft(key, -0.004)}
                      className="rounded border border-[#3B3328] bg-[#1F1C18] px-1.5 py-0.5 text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                    >
                      −
                    </button>
                    <button
                      type="button"
                      onClick={() => adjustSlotDraft(key, 0.004)}
                      className="rounded border border-[#3B3328] bg-[#1F1C18] px-1.5 py-0.5 text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                    >
                      +
                    </button>
                  </div>
                </div>
              ))}

              <div className="mt-1 flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => {
                    onSaveLayoutOverride?.({
                      tabKey: activeTabObj.tabKey,
                      subTab: activeTabObj.activeSubTab || "default",
                      slotId: selectedSlotId,
                      nx: slotDraft.nx,
                      ny: slotDraft.ny,
                      nw: slotDraft.nw,
                      nh: slotDraft.nh,
                      itemName: slotDraft.itemName,
                      hidden: false,
                      updatedAt: Math.floor(Date.now() / 1000),
                    });
                  }}
                  className="inline-flex flex-1 items-center justify-center gap-1 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-2 py-1 text-[11px] font-semibold text-[#EDE5D5] hover:bg-[#4D4232]"
                >
                  <Check className="h-3 w-3 text-[#74DF84]" />
                  <span>Save Slot</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    onSaveLayoutOverride?.({
                      tabKey: activeTabObj.tabKey,
                      subTab: activeTabObj.activeSubTab || "default",
                      slotId: selectedSlotId,
                      nx: slotDraft.nx,
                      ny: slotDraft.ny,
                      nw: slotDraft.nw,
                      nh: slotDraft.nh,
                      itemName: slotDraft.itemName,
                      hidden: true,
                      updatedAt: Math.floor(Date.now() / 1000),
                    });
                    setSelectedSlotId(null);
                    setSlotDraft(null);
                  }}
                  title="Hide this slot from the overlay (restore anytime below)"
                  className="inline-flex items-center justify-center gap-1 rounded-[3px] border border-[#593E20] bg-[#241A10] px-2 py-1 text-[11px] font-medium text-[#E8C27A] hover:border-[#8C6432] hover:text-[#FFF1D4]"
                >
                  <EyeOff className="h-3 w-3 text-[#D99B38]" />
                  <span>Hide Slot</span>
                </button>
              </div>
            </div>
          )}

          {/* Hidden Slots Restore Drawer */}
          {hiddenSlots.length > 0 && (
            <div className="flex flex-col gap-1.5 rounded-[3px] border border-[#3B3328] bg-[#12100E] p-2">
              <div className="flex items-center justify-between text-[10.5px]">
                <span className="font-semibold text-[#D99B38]">
                  Hidden Slots ({hiddenSlots.length})
                </span>
                <span className="text-[9.5px] text-[#857C6E]">Excluded from overlay</span>
              </div>
              <div className="flex max-h-[112px] flex-col gap-1 overflow-y-auto">
                {hiddenSlots.map((hs) => (
                  <div
                    key={hs.slotId}
                    className="flex items-center justify-between gap-2 rounded-[2px] border border-[#2A251F] bg-[#1A1714] px-2 py-1 text-[10.5px]"
                  >
                    <span className="truncate text-[#C5BCB0]" title={`${hs.name} (${hs.slotId})`}>
                      {hs.name}
                    </span>
                    <button
                      type="button"
                      onClick={() =>
                        onSaveLayoutOverride?.({
                          tabKey: activeTabObj.tabKey,
                          subTab: activeTabObj.activeSubTab || "default",
                          slotId: hs.slotId,
                          nx: hs.nx,
                          ny: hs.ny,
                          nw: hs.nw,
                          nh: hs.nh,
                          itemName: hs.name,
                          hidden: false,
                          updatedAt: Math.floor(Date.now() / 1000),
                        })
                      }
                      className="shrink-0 rounded-[2px] border border-[#4A4033] bg-[#262018] px-1.5 py-0.5 text-[10px] font-medium text-[#74DF84] hover:border-[#6E5D42]"
                    >
                      Restore
                    </button>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Optional Per-Tab Micro-Offset Safety Net (Never shifts other tabs) */}
          {onSaveTabMicroOffset && (
            <div className="flex flex-col gap-1.5 border-t border-[#2A251F] pt-2 text-[11px] tabular-nums">
              <div className="flex items-center justify-between">
                <span className="font-semibold text-[#EDE5D5]">
                  Tab Micro-Offset ({activeTabObj.tabName})
                </span>
                {hasMicroOffset && (
                  <span className="text-[9.5px] text-[#DFC38E]">Active</span>
                )}
              </div>
              <p className="text-[10px] leading-snug text-[#857C6E]">
                Optional per-tab safety net (default 0). Fine-tuning here never shifts other tabs.
              </p>
              <div className="grid grid-cols-2 gap-2 rounded-[3px] border border-[#2A251F] bg-[#110F0D] p-2">
                {(
                  [
                    { key: "dx", label: "ΔX" },
                    { key: "dy", label: "ΔY" },
                    { key: "dw", label: "ΔW" },
                    { key: "dh", label: "ΔH" },
                  ] as const
                ).map(({ key, label }) => (
                  <div key={key} className="flex items-center justify-between gap-1.5 text-[10.5px]">
                    <span className="w-5 shrink-0 font-semibold text-[#A48B62]">{label}</span>
                    <span className="font-mono text-[10px] text-[#EDE5D5]">
                      {microDraft[key] >= 0
                        ? `+${(microDraft[key] * 100).toFixed(2)}%`
                        : `${(microDraft[key] * 100).toFixed(2)}%`}
                    </span>
                    <div className="flex shrink-0 items-center gap-0.5">
                      <button
                        type="button"
                        onClick={() => adjustMicroDraft(key, -0.001)}
                        className="flex h-5 w-5 items-center justify-center rounded border border-[#3B3328] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                      >
                        −
                      </button>
                      <button
                        type="button"
                        onClick={() => adjustMicroDraft(key, 0.001)}
                        className="flex h-5 w-5 items-center justify-center rounded border border-[#3B3328] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                      >
                        +
                      </button>
                    </div>
                  </div>
                ))}
              </div>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() =>
                    onSaveTabMicroOffset({
                      resolutionKey: payload.resolutionKey,
                      tabKey: activeTabObj.tabKey,
                      dx: microDraft.dx,
                      dy: microDraft.dy,
                      dw: microDraft.dw,
                      dh: microDraft.dh,
                      updatedAt: Math.floor(Date.now() / 1000),
                    })
                  }
                  className="inline-flex flex-1 items-center justify-center gap-1 rounded-[3px] border border-[#4A4033] bg-[#262018] px-2 py-1 text-[10.5px] font-medium text-[#EDE5D5] hover:border-[#6E5D42]"
                >
                  <Check className="h-3 w-3 text-[#74DF84]" />
                  <span>Save Micro-Offset</span>
                </button>
                {onResetTabMicroOffset && (
                  <button
                    type="button"
                    onClick={() => {
                      setMicroDraft({ dx: 0, dy: 0, dw: 0, dh: 0 });
                      onResetTabMicroOffset(payload.resolutionKey, activeTabObj.tabKey);
                    }}
                    className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2 py-1 text-[10.5px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                  >
                    Reset
                  </button>
                )}
              </div>
            </div>
          )}

          {onResetLayoutOverrides && (
            <button
              type="button"
              onClick={() => {
                onResetLayoutOverrides(activeTabObj.tabKey);
                setSelectedSlotId(null);
                setSlotDraft(null);
              }}
              className="inline-flex items-center justify-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[11px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
            >
              <RotateCcw className="h-3 w-3" />
              <span>Reset {activeTabObj.tabName} Layout</span>
            </button>
          )}
        </div>
      )}

      {/* Floating Live Tab Detector Diagnostics Panel (Calibration Mode + Diagnostics toggled) */}
      {developerMode && payload.calibrationMode && diagnosticsOpen && (
        <div
          style={{
            left: `${Math.min(paneLeft + paneWidth + 14, Math.max(16, viewport.w - 376))}px`,
            top: `${Math.max(40, Math.min(paneTop, viewport.h - 520))}px`,
          }}
          className="pointer-events-auto absolute z-30"
        >
          <TabDetectorDiagnosticsPanel
            league={league}
            compact
            activeTabKey={activeTabObj?.tabKey ?? null}
            activeTabName={activeTabObj?.tabName ?? null}
            activeTabIsSpecialty={isSpecialtyLayout}
            calibrationOverride={{
              ...draft,
              resolutionKey: payload.resolutionKey,
              defaultGridSize: gridSize,
            }}
            onCalibrationUpdated={applyAutoCalResult}
            onClose={() => setActiveToolPanel("none")}
          />
        </div>
      )}

      {/* Compact Non-Occluding Drag Alignment Status Strip right above Calibration Action Bar */}
      {payload.calibrationMode && !nudgePanelOpen && !fingerprintFeedback && (
        <div className="pointer-events-none fixed bottom-[54px] left-1/2 z-30 flex -translate-x-1/2 items-center gap-2 rounded-[3px] border border-[#4A4033] bg-[#141210]/94 px-3 py-1 text-[10.5px] whitespace-nowrap text-[#C5BCB0] shadow-[0_8px_22px_rgba(0,0,0,0.88)] tabular-nums">
          <Move className="h-3 w-3 shrink-0 text-[#D99B38]" />
          <span className="font-medium text-[#EDE5D5]">Drag Pane to Align</span>
          <span className="text-[#6E5D42]">·</span>
          <span>
            {paneWidth}×{paneHeight}px at ({paneLeft}, {paneTop})
          </span>
          <span className="text-[#6E5D42]">·</span>
          <span className="inline-flex items-center gap-1">
            <Sparkles
              className={`h-2.5 w-2.5 ${
                autoDetect.isBlackFrame ? "text-[#E05A5A]" : "text-[#74DF84]"
              }`}
            />
            <span>
              {autoDetect.isBlackFrame
                ? "Capture blocked — use Windowed Fullscreen"
                : autoDetect.enabled
                  ? autoDetect.detectedTabKey
                    ? (() => {
                        const matchedTab = payload.tabs.find(
                          (t) => t.tabKey === autoDetect.detectedTabKey,
                        );
                        const tabLabel = developerMode
                          ? `${autoDetect.detectedTabKey}${
                              autoDetect.detectedSubTab ? ` / ${autoDetect.detectedSubTab}` : ""
                            }`
                          : matchedTab?.tabName ?? autoDetect.detectedTabKey;
                        return `Matched ${tabLabel} (${Math.round(autoDetect.confidence * 100)}%)`;
                      })()
                    : developerMode
                      ? `${payload.resolutionKey} · Armed`
                      : "Auto-Detect Ready"
                  : "Manual Hotkeys"}
            </span>
          </span>
        </div>
      )}

      {/* Feedback Banner above Calibration Bar when Live Fingerprint / Auto-Calibrate Fires */}
      {payload.calibrationMode && fingerprintFeedback && (
        <div
          className={`pointer-events-auto fixed bottom-[54px] left-1/2 z-30 flex max-w-[92vw] -translate-x-1/2 items-center gap-2.5 rounded-[4px] border px-3.5 py-1.5 text-[11.5px] whitespace-nowrap shadow-[0_10px_28px_rgba(0,0,0,0.9)] ${
            fingerprintFeedback.kind === "ok"
              ? "border-[#294D33] bg-[#1A3020]/96 text-[#74DF84]"
              : "border-[#6B2D2D] bg-[#291313]/96 text-[#F0A4A4]"
          }`}
        >
          <span>{fingerprintFeedback.text}</span>
          <button
            type="button"
            onClick={() => setFingerprintFeedback(null)}
            className="shrink-0 text-[10.5px] underline opacity-80 hover:opacity-100"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Floating Calibration Action Bar */}
      {payload.calibrationMode && (
        <div className="pointer-events-auto fixed bottom-3 left-1/2 z-30 flex max-w-[96vw] -translate-x-1/2 items-center justify-center gap-1.5 rounded-[4px] border border-[#6E5D42] bg-[#161412]/97 px-2.5 py-1.5 whitespace-nowrap shadow-[0_14px_40px_rgba(0,0,0,0.92)]">
          {!isSpecialtyLayout && (
            <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D]">
              <button
                type="button"
                onClick={() => {
                  setGridOverride(12);
                  setDraft((d) => ({ ...d, defaultGridSize: 12 }));
                }}
                className={`inline-flex items-center gap-1 px-2 py-1 text-[11px] font-medium ${
                  gridSize === 12
                    ? "bg-[#3E362A] text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                <Grid2x2 className="h-3 w-3" />
                <span>12×12</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setGridOverride(24);
                  setDraft((d) => ({ ...d, defaultGridSize: 24 }));
                }}
                className={`inline-flex items-center gap-1 border-l border-[#2A251F] px-2 py-1 text-[11px] font-medium ${
                  gridSize === 24
                    ? "bg-[#3E362A] text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#C5BCB0]"
                }`}
              >
                <Grid3x3 className="h-3 w-3" />
                <span>24×24</span>
              </button>
            </div>
          )}

          <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 py-1 text-[11px] text-[#C5BCB0]">
            <input
              type="checkbox"
              checked={lockAspect}
              onChange={(e) => setLockAspect(e.target.checked)}
              className="h-3.5 w-3.5 accent-[#8C7653]"
            />
            <span>Lock Aspect</span>
          </label>

          <button
            type="button"
            disabled={autoCalibrating}
            onClick={() => void handleAutoCalibrate()}
            title="Automatically locate & lock onto PoE 2's canonical stash pane on any resolution (rejects empty/regular tabs)"
            className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#8C7653] bg-[#362E22] px-2.5 py-1 text-[11px] font-semibold text-[#EDE5D5] transition-colors hover:bg-[#493D2D] disabled:opacity-50"
          >
            <Wand2 className={`h-3.5 w-3.5 text-[#DFC38E] ${autoCalibrating ? "animate-pulse" : ""}`} />
            <span>{autoCalibrating ? "Auto-Calibrating…" : "Auto-Calibrate"}</span>
          </button>

          {isSpecialtyLayout && onSaveLayoutOverride && (
            <button
              type="button"
              onClick={() => setActiveToolPanel((cur) => (cur === "nudge" ? "none" : "nudge"))}
              className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px] font-medium transition-colors ${
                nudgePanelOpen
                  ? "border-[#D99B38] bg-[#241A10] text-[#D99B38]"
                  : "border-[#3B3328] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              }`}
            >
              <Crosshair className="h-3.5 w-3.5" />
              <span>{nudgePanelOpen ? "Done Nudging" : "Nudge Slots"}</span>
              {hiddenSlots.length > 0 && (
                <span className="rounded-[2px] bg-[#241A10] px-1 text-[9.5px] text-[#D99B38] tabular-nums">
                  {hiddenSlots.length}
                </span>
              )}
            </button>
          )}

          {isSpecialtyLayout && activeTabObj && (
            <button
              type="button"
              disabled={capturingFingerprint}
              onClick={() => void handleCaptureLiveFingerprint()}
              title={`Learn live appearance of '${activeTabObj.tabName}' for your monitor & gamma`}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2 py-1 text-[11px] font-medium text-[#EDE5D5] transition-colors hover:border-[#6E5D42] hover:bg-[#2A241C] disabled:opacity-50"
            >
              <Camera className="h-3.5 w-3.5 text-[#DFC38E]" />
              <span>{capturingFingerprint ? "Learning…" : "Learn Tab"}</span>
              {hasCustomFingerprintForActive && (
                <span
                  title="Custom visual sample saved for this tab"
                  className="h-1.5 w-1.5 rounded-full bg-[#74DF84]"
                />
              )}
            </button>
          )}

          {developerMode && (
            <button
              type="button"
              onClick={() =>
                setActiveToolPanel((cur) => (cur === "diagnostics" ? "none" : "diagnostics"))
              }
              title="Toggle Live Tab Detector Diagnostics"
              className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2 py-1 text-[11px] font-medium transition-colors ${
                diagnosticsOpen
                  ? "border-[#D99B38] bg-[#241A10] text-[#D99B38]"
                  : "border-[#3B3328] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
              }`}
            >
              <Activity className="h-3.5 w-3.5" />
              <span>Diagnostics</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => {
              void setStashCalibrationDraft(null);
              onSaveCalibration({
                ...draft,
                resolutionKey: payload.resolutionKey,
                defaultGridSize: gridSize,
              });
            }}
            className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-2.5 py-1 text-[11.5px] font-semibold text-[#EDE5D5] hover:bg-[#4E4232]"
          >
            <Check className="h-3.5 w-3.5 text-[#74DF84]" />
            <span>Save &amp; Lock</span>
          </button>

          <button
            type="button"
            onClick={() => {
              void setStashCalibrationDraft(null);
              onCancelCalibration();
            }}
            className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2 py-1 text-[11px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
          >
            Cancel (Esc)
          </button>
        </div>
      )}
    </div>
  );
}

function SlotPriceBadge({
  slot,
  isSpecialty,
  gridSize,
  paneWidth,
  paneHeight,
  cellW,
  cellH,
  priceBasis,
  showOutline,
  selectable,
  selected,
  developerMode,
  onSelect,
}: {
  slot: StashOverlaySlotBadge;
  isSpecialty: boolean;
  gridSize: 12 | 24;
  paneWidth: number;
  paneHeight: number;
  cellW: number;
  cellH: number;
  priceBasis: StashOverlayPriceBasis;
  showOutline: boolean;
  selectable: boolean;
  selected: boolean;
  developerMode: boolean;
  onSelect: () => void;
}) {
  let left: number;
  let top: number;
  let width: number;
  let height: number;

  if (isSpecialty) {
    left = slot.nx * paneWidth;
    top = slot.ny * paneHeight;
    width = slot.nw * paneWidth;
    height = slot.nh * paneHeight;
  } else {
    const clampedX = Math.max(0, Math.min(gridSize - 1, slot.x));
    const clampedY = Math.max(0, Math.min(gridSize - 1, slot.y));
    const clampedW = Math.max(1, Math.min(gridSize - clampedX, slot.w));
    const clampedH = Math.max(1, Math.min(gridSize - clampedY, slot.h));
    left = clampedX * cellW;
    top = clampedY * cellH;
    width = clampedW * cellW;
    height = clampedH * cellH;
  }

  const badgeLen = slot.badgeText?.length ?? 0;
  const veryCompactSlot = width < 36 || (width < 48 && badgeLen >= 5);
  const compactSlot = !veryCompactSlot && (width < 46 || (width < 58 && badgeLen >= 5));
  const fontSizeClass = veryCompactSlot
    ? "text-[8.5px] leading-none"
    : compactSlot
      ? "text-[10px] leading-none"
      : "text-[11.5px] leading-none";
  const glyphSize = veryCompactSlot ? 10 : compactSlot ? 11 : 13;

  const frameClass = selected
    ? "border-2 border-[#74DF84] bg-[#74DF84]/12 shadow-[inset_0_0_12px_rgba(116,223,132,0.35)]"
    : slot.highValueGlow
      ? "border border-[#D8B467]/85 shadow-[inset_0_0_9px_rgba(216,180,103,0.34)]"
      : showOutline
        ? "border border-[#A48B62]/45 bg-[#161412]/25"
        : "border border-transparent";

  const showOwnedTopRight =
    priceBasis === "stack" && slot.ownedQuantity !== null && slot.ownedQuantity > 0;

  return (
    <div
      style={{
        left: `${left}px`,
        top: `${top}px`,
        width: `${width}px`,
        height: `${height}px`,
      }}
      onClick={selectable ? onSelect : undefined}
      title={selectable ? (developerMode ? `${slot.name} (${slot.slotId})` : slot.name) : undefined}
      className={`absolute overflow-hidden rounded-[2px] ${
        selectable ? "pointer-events-auto cursor-pointer hover:border-[#D99B38]" : "pointer-events-none"
      } ${frameClass}`}
    >
      {/* Subtle lower gradient scrim matching abyss_overlay_ref — leaves top artwork & top-left stack clear */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 bottom-0 h-[44%]"
        style={{
          background:
            "linear-gradient(180deg, rgba(8,7,5,0) 0%, rgba(8,7,5,0.74) 48%, rgba(8,7,5,0.96) 100%)",
        }}
      />

      {/* Optional top-right owned quantity tag in Stack mode (NEVER top-left where PoE 2 draws its stack number) */}
      {showOwnedTopRight && (
        <span
          className="pointer-events-none absolute top-[2px] right-[3px] rounded-[2px] bg-[#0D0C0A]/82 px-1 text-[9px] font-semibold text-[#DFC38E] tabular-nums"
          style={{ textShadow: "0 1px 2px rgba(0,0,0,0.95)" }}
        >
          ×{slot.ownedQuantity}
        </span>
      )}

      {/* Bottom-Right Price + Currency Orb Icon OR Amber Warning Triangle (▲) */}
      <div className="pointer-events-none absolute right-[3px] bottom-[2px] flex items-center gap-[2px]">
        {slot.hasPrice && slot.badgeText ? (
          <>
            <span
              className={`font-bold tracking-tight whitespace-nowrap text-[#F3EEE4] tabular-nums ${fontSizeClass}`}
              style={{
                textShadow:
                  "0 1px 2px rgba(0,0,0,1), 0 0 4px rgba(0,0,0,0.96), 1px 0 1px rgba(0,0,0,0.95), -1px 0 1px rgba(0,0,0,0.95)",
              }}
            >
              {slot.badgeText}
            </span>
            {slot.displayCurrency === "divine" ? (
              <CurrencyGlyph kind="divine" size={glyphSize} />
            ) : slot.displayCurrency === "exalt" ? (
              <CurrencyGlyph kind="exalt" size={glyphSize} />
            ) : null}
          </>
        ) : (
          <AmberWarningTriangle size={veryCompactSlot ? 11 : 14} />
        )}
      </div>
    </div>
  );
}

/** Crisp amber warning triangle (`▲`) matching the unpriced bottom spine slot in `abyss_overlay_ref`. */
function AmberWarningTriangle({ size = 14 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      aria-label="No reliable market price"
      className="drop-shadow-[0_1px_2px_rgba(0,0,0,0.95)]"
    >
      <path
        d="M7.22 2.18a.9.9 0 0 1 1.56 0l5.9 10.35A.9.9 0 0 1 13.9 13.9H2.1a.9.9 0 0 1-.78-1.37L7.22 2.18Z"
        fill="#E5861D"
        stroke="#2B1504"
        strokeWidth="1.1"
      />
      <rect x="7.25" y="5.6" width="1.5" height="4.1" rx="0.6" fill="#17100A" />
      <circle cx="8" cy="11.35" r="0.9" fill="#17100A" />
    </svg>
  );
}

/**
 * Computes a well-framed default stash pane rect when no resolution calibration is saved yet.
 * Preserves the active tab's measured aspect ratio and stays cleanly clear of the 48px navigation rail
 * and the top/bottom preview controls.
 */
function computeInitialCalibration(
  cal: StashOverlayCalibration,
  isInAppPreview: boolean,
  aspectRatio: number,
): StashOverlayCalibration {
  if (cal.updatedAt > 0 || typeof window === "undefined") {
    return cal;
  }
  const vw = Math.max(320, window.innerWidth);
  const vh = Math.max(320, window.innerHeight);
  const aspect = clamp(aspectRatio || 1.0, 0.7, 1.35);

  if (!isInAppPreview) {
    // Match Rust `StashOverlayCalibration::default_for_key` 1:1 so live HUD & BitBlt crop match before first save!
    return cal;
  }

  const maxH = Math.min(vh - 220, 520);
  const maxW = Math.min(vw - 140, 560);
  const paneH = Math.max(280, Math.min(maxH, maxW / aspect));
  const paneW = paneH * aspect;
  const leftPx = Math.max(68, Math.round((vw - paneW) / 2));
  const topPx = Math.max(122, Math.round((vh - paneH) / 2) + 4);
  return {
    ...cal,
    normX: clamp(leftPx / vw, 0.04, 0.6),
    normY: clamp(topPx / vh, 0.08, 0.45),
    normWidth: clamp(paneW / vw, 0.2, 0.78),
    normHeight: clamp(paneH / vh, 0.24, 0.8),
  };
}

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}
