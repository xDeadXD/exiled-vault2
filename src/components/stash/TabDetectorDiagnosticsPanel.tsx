import { useCallback, useEffect, useRef, useState } from "react";
import {
  Activity,
  AlertTriangle,
  Ban,
  Camera,
  CheckCircle2,
  Radar,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Wand2,
  X,
} from "lucide-react";
import {
  autoCalibrateStashPane,
  captureLiveTabFingerprint,
  captureNegativeStashFingerprint,
  clearNegativeStashFingerprints,
  deleteLiveTabFingerprint,
  fetchTabDetectorDiagnostics,
} from "@/lib/stash";
import { isTauriRuntime } from "@/lib/tauri";
import type {
  AutoCalibrationResult,
  StashOverlayCalibration,
  TabDetectorDiagnostics,
} from "@/types/app";

interface TabDetectorDiagnosticsPanelProps {
  league: string;
  activeTabKey?: string | null;
  activeTabName?: string | null;
  activeTabIsSpecialty?: boolean;
  /** Optional live unsaved calibration box while dragging in Calibration Mode */
  calibrationOverride?: StashOverlayCalibration | null;
  /** Compact layout for floating Calibration Mode dock vs wider inline card */
  compact?: boolean;
  onClose?: () => void;
  onFingerprintChanged?: (customTabs: string[], message: string) => void;
  onCalibrationUpdated?: (result: AutoCalibrationResult) => void;
}

/**
 * Compact 2Hz Live Tab Detector Diagnostics panel (toggleable in Calibration Mode,
 * Stash Tracker, and Settings). Shows live classification pill (Specialty / Regular-Empty /
 * Non-Stash), Regular/Empty Score vs Top 3 Specialty Candidates, live cropped thumbnail,
 * 1-click & automatic-on-open Auto-Calibrate, 1-click Regular/Empty suppression, and
 * 1-click Live Tab Fingerprint capture.
 */
export function TabDetectorDiagnosticsPanel({
  league,
  activeTabKey,
  activeTabName,
  activeTabIsSpecialty = false,
  calibrationOverride = null,
  compact = false,
  onClose,
  onFingerprintChanged,
  onCalibrationUpdated,
}: TabDetectorDiagnosticsPanelProps) {
  const [diag, setDiag] = useState<TabDetectorDiagnostics | null>(null);
  const [capturing, setCapturing] = useState(false);
  const [autoCalRunning, setAutoCalRunning] = useState(false);
  const [suppressing, setSuppressing] = useState(false);
  const [actionMsg, setActionMsg] = useState<{ kind: "ok" | "err" | "info"; text: string } | null>(
    null,
  );

  // Keep latest calibration override in ref so dragging never resets the 2Hz poll timer
  const calRef = useRef<StashOverlayCalibration | null>(calibrationOverride);
  calRef.current = calibrationOverride;

  // One-shot guard for "Auto-Calibrate on Diagnostics Open" so it NEVER loops on failure
  const autoCalOnOpenAttemptedRef = useRef(false);

  const runAutoCalibrate = useCallback(
    async (triggeredAutomatically: boolean) => {
      setAutoCalRunning(true);
      setActionMsg(
        triggeredAutomatically
          ? { kind: "info", text: "Auto-calibrating canonical stash pane from live PoE 2 window…" }
          : null,
      );
      try {
        const res = await autoCalibrateStashPane(league);
        const fmtDelta = (v: number) => (v >= 0 ? `+${v}` : `${v}`);
        const msg = `Auto-Calibrated on ${res.matchedTabName}${
          res.matchedSubTabKey ? ` (${res.matchedSubTabKey})` : ""
        } · ${Math.round(res.similarity * 100)}% · Δ(${fmtDelta(res.pixelDeltaX)}, ${fmtDelta(
          res.pixelDeltaY,
        )}, ${fmtDelta(res.pixelDeltaW)}, ${fmtDelta(res.pixelDeltaH)}px) in ${res.elapsedMs}ms.`;
        setActionMsg({ kind: "ok", text: msg });
        onCalibrationUpdated?.(res);
        const refreshed = await fetchTabDetectorDiagnostics(null).catch(() => null);
        if (refreshed) setDiag(refreshed);
      } catch (err) {
        const text = err instanceof Error ? err.message : String(err);
        setActionMsg({
          kind: triggeredAutomatically ? "info" : "err",
          text: triggeredAutomatically
            ? `Auto-Calibrate skipped: ${text}`
            : text,
        });
      } finally {
        setAutoCalRunning(false);
      }
    },
    [league, onCalibrationUpdated],
  );

  useEffect(() => {
    let alive = true;
    let inFlight = false;

    const poll = async () => {
      if (inFlight) return;
      inFlight = true;
      try {
        const res = await fetchTabDetectorDiagnostics(calRef.current);
        if (alive) setDiag(res);
      } catch {
        // ignore transient poll errors
      } finally {
        inFlight = false;
      }
    };

    void poll();
    const id = window.setInterval(() => {
      void poll();
    }, 500);

    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  // One-shot "Auto-Calibrate on Diagnostics Open" when PoE 2 is live, HUD is excluded from capture,
  // frame is not black/regular-empty, and calibration is missing or low-confidence (< 65%).
  useEffect(() => {
    if (!isTauriRuntime() || !diag || autoCalOnOpenAttemptedRef.current || autoCalRunning) {
      return;
    }
    if (!diag.poeDetected || !diag.hudExcludedFromCapture || diag.isBlackFrame) {
      return;
    }
    if (diag.frameClassification === "regular_empty") {
      // Never auto-calibrate on an empty/regular/dynamic tab
      autoCalOnOpenAttemptedRef.current = true;
      return;
    }
    const topSim = diag.topCandidates[0]?.similarity ?? 0;
    const alreadyGood = Boolean(diag.isCalibrated && topSim >= 0.65);
    if (alreadyGood) {
      autoCalOnOpenAttemptedRef.current = true;
      return;
    }
    if (!diag.isCalibrated || (topSim > 0.25 && topSim < 0.65)) {
      autoCalOnOpenAttemptedRef.current = true;
      void runAutoCalibrate(true);
    }
  }, [diag, autoCalRunning, runAutoCalibrate]);

  useEffect(() => {
    if (!actionMsg || actionMsg.kind === "info") return;
    const t = window.setTimeout(() => setActionMsg(null), 5500);
    return () => window.clearTimeout(t);
  }, [actionMsg]);

  const thresholdPct = Math.round((diag?.activeThreshold ?? 0.58) * 100);
  const hasCustomForActive = Boolean(
    activeTabKey &&
      diag?.customFingerprintTabs.some((k) => k.toLowerCase() === activeTabKey.toLowerCase()),
  );

  const classification = diag?.frameClassification ?? "non_stash";
  const regularEmptyPct = Math.round((diag?.regularEmptyScore ?? 0) * 100);
  const regularGridPct = Math.round((diag?.regularGridScore ?? 0) * 100);
  const negativeFpPct = Math.round((diag?.negativeFpScore ?? 0) * 100);
  const negativeSampleCount = diag?.negativeSampleCount ?? 0;

  const matchedLabel = (() => {
    if (!diag?.matchedTabKey) return null;
    const found = diag.topCandidates.find((c) => c.tabKey === diag.matchedTabKey);
    const base = found?.tabName ?? diag.matchedTabKey;
    return diag.matchedSubTabKey ? `${base} / ${diag.matchedSubTabKey}` : base;
  })();

  const handleCaptureLive = async () => {
    if (!activeTabKey) return;
    setCapturing(true);
    setActionMsg(null);
    try {
      const res = await captureLiveTabFingerprint(league, activeTabKey, calRef.current);
      const msg = `Captured live fingerprint for ${activeTabName || res.tabKey} (${res.patchCount} patches, luma ${res.meanLuma.toFixed(1)}).`;
      setActionMsg({ kind: "ok", text: msg });
      onFingerprintChanged?.(res.customFingerprintTabs, msg);
      const refreshed = await fetchTabDetectorDiagnostics(calRef.current).catch(() => null);
      if (refreshed) setDiag(refreshed);
    } catch (err) {
      const text = err instanceof Error ? err.message : String(err);
      setActionMsg({ kind: "err", text });
    } finally {
      setCapturing(false);
    }
  };

  const handleDeleteCustom = async () => {
    if (!activeTabKey) return;
    setCapturing(true);
    setActionMsg(null);
    try {
      const remaining = await deleteLiveTabFingerprint(
        league,
        activeTabKey,
        diag?.resolutionKey ?? null,
      );
      const msg = `Reset custom live fingerprint for ${activeTabName || activeTabKey}.`;
      setActionMsg({ kind: "ok", text: msg });
      onFingerprintChanged?.(remaining, msg);
      const refreshed = await fetchTabDetectorDiagnostics(calRef.current).catch(() => null);
      if (refreshed) setDiag(refreshed);
    } catch (err) {
      const text = err instanceof Error ? err.message : String(err);
      setActionMsg({ kind: "err", text });
    } finally {
      setCapturing(false);
    }
  };

  const handleMarkRegularEmpty = async () => {
    setSuppressing(true);
    setActionMsg(null);
    try {
      const res = await captureNegativeStashFingerprint(league, null, calRef.current);
      setActionMsg({
        kind: "ok",
        text: `Marked current tab as Regular / Empty (${res.patchCount} patches saved · ${res.negativeSampleCount} suppressed sample${res.negativeSampleCount === 1 ? "" : "s"}). Overlay hidden.`,
      });
      const refreshed = await fetchTabDetectorDiagnostics(calRef.current).catch(() => null);
      if (refreshed) setDiag(refreshed);
    } catch (err) {
      const text = err instanceof Error ? err.message : String(err);
      setActionMsg({ kind: "err", text });
    } finally {
      setSuppressing(false);
    }
  };

  const handleClearSuppressed = async () => {
    setSuppressing(true);
    setActionMsg(null);
    try {
      const removed = await clearNegativeStashFingerprints(league, diag?.resolutionKey ?? null);
      setActionMsg({
        kind: "ok",
        text: `Cleared ${removed} user-marked suppressed sample${removed === 1 ? "" : "s"} for ${diag?.resolutionKey ?? "this resolution"}.`,
      });
      const refreshed = await fetchTabDetectorDiagnostics(calRef.current).catch(() => null);
      if (refreshed) setDiag(refreshed);
    } catch (err) {
      const text = err instanceof Error ? err.message : String(err);
      setActionMsg({ kind: "err", text });
    } finally {
      setSuppressing(false);
    }
  };

  const rectText = diag?.capturedRect
    ? `(${diag.capturedRect.x}, ${diag.capturedRect.y}) · ${diag.capturedRect.width}×${diag.capturedRect.height}`
    : "—";

  const showWdaWarn = Boolean(isTauriRuntime() && diag?.captureExclusionWarning);
  const busy = capturing || autoCalRunning || suppressing;

  return (
    <div
      className={`flex flex-col gap-2.5 rounded-[4px] border border-[#6E5D42] bg-[#141210]/97 p-3 text-[11px] text-[#C5BCB0] shadow-[0_14px_36px_rgba(0,0,0,0.88)] ${
        compact ? "w-[364px]" : "w-full"
      }`}
    >
      {/* Header */}
      <div className="flex items-center justify-between gap-2 border-b border-[#2A251F] pb-2">
        <div className="flex min-w-0 items-center gap-1.5">
          <Activity className="h-3.5 w-3.5 shrink-0 text-[#DFC38E]" />
          <span className="truncate text-[12px] font-semibold text-[#EDE5D5]">
            Live Tab Detector Diagnostics
          </span>
          <span className="inline-flex shrink-0 items-center gap-1 rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1.5 py-0.5 text-[9.5px] font-medium text-[#A48B62] tabular-nums">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                diag?.autoDetectRunning ? "bg-[#74DF84]" : "bg-[#857C6E]"
              }`}
            />
            <span>2 Hz</span>
          </span>
        </div>

        {onClose && (
          <button
            type="button"
            onClick={onClose}
            aria-label="Close live tab detector diagnostics"
            className="rounded p-0.5 text-[#857C6E] hover:bg-[#2A251F] hover:text-[#EDE5D5]"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        )}
      </div>

      {/* Live Classification Pill + Auto-Calibrate CTA Row */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 py-1.5">
        <div className="flex min-w-0 flex-col gap-0.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-[9.5px] font-medium tracking-wide text-[#857C6E] uppercase">
              Classification
            </span>
            {classification === "specialty" && matchedLabel ? (
              <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#294D33] bg-[#1A3020] px-1.5 py-0.5 text-[10px] font-semibold text-[#74DF84]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84]" />
                <span>Specialty ({matchedLabel})</span>
              </span>
            ) : classification === "regular_empty" ? (
              <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#593E20] bg-[#241A10] px-1.5 py-0.5 text-[10px] font-semibold text-[#D99B38]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#D99B38]" />
                <span>Regular / Empty Stash (Suppressed)</span>
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#2A251F] bg-[#1F1C18] px-1.5 py-0.5 text-[10px] font-semibold text-[#857C6E]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#857C6E]" />
                <span>Non-Stash / Closed</span>
              </span>
            )}
            {diag?.chromePass !== undefined && (
              <span
                title={
                  diag.chromePass
                    ? "Outer stash panel chrome verified"
                    : `Outer stash panel chrome check failed (${diag.chromeReason || "bezel"})`
                }
                className={`inline-flex items-center gap-1 rounded-[2px] border px-1.5 py-0.5 text-[9.5px] font-semibold ${
                  diag.chromePass
                    ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                    : "border-[#593E20] bg-[#241A10] text-[#D99B38]"
                }`}
              >
                <span>
                  Chrome:{" "}
                  {diag.chromePass
                    ? "Pass"
                    : `Fail (${diag.chromeReason || "bezel"})`}
                </span>
              </span>
            )}
          </div>
          {diag?.suppressionReason && (
            <span className="truncate text-[10px] text-[#E6C080]" title={diag.suppressionReason}>
              {diag.suppressionReason}
            </span>
          )}
        </div>

        <button
          type="button"
          disabled={busy}
          onClick={() => void runAutoCalibrate(false)}
          title="Automatically locate & lock onto PoE 2's canonical stash pane on any resolution (rejects empty/regular tabs)"
          className="inline-flex shrink-0 items-center gap-1.5 rounded-[3px] border border-[#8C7653] bg-[#3E362A] px-2.5 py-1 text-[11px] font-semibold text-[#EDE5D5] transition-colors hover:bg-[#4E4232] disabled:opacity-50"
        >
          <Wand2 className={`h-3.5 w-3.5 text-[#DFC38E] ${autoCalRunning ? "animate-pulse" : ""}`} />
          <span>{autoCalRunning ? "Auto-Calibrating…" : "Auto-Calibrate"}</span>
        </button>
      </div>

      {/* Critical Warnings: Black Frame or Missing WDA Exclusion */}
      {diag?.isBlackFrame && (
        <div className="flex items-start gap-2 rounded-[3px] border border-[#6B2D2D] bg-[#291313] px-2.5 py-2 text-[11px] leading-snug text-[#F3B0B0]">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
          <span>
            <strong className="text-[#FFD6D6]">Black frame</strong> — switch PoE 2 to{" "}
            <strong className="text-[#FFD6D6]">Windowed Fullscreen</strong> (Mean Luma{" "}
            <span className="tabular-nums">{diag.meanLuma.toFixed(1)}</span> &lt; 2.0).
          </span>
        </div>
      )}

      {!diag?.isBlackFrame && diag?.frameWarning && (
        <div className="flex items-start gap-2 rounded-[3px] border border-[#593E20] bg-[#241A10] px-2.5 py-1.5 text-[10.5px] leading-snug text-[#E6C080]">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
          <span>{diag.frameWarning}</span>
        </div>
      )}

      {showWdaWarn && diag?.captureExclusionWarning && (
        <div className="flex items-start gap-2 rounded-[3px] border border-[#6B4A1E] bg-[#251A0E] px-2.5 py-1.5 text-[10.5px] leading-snug text-[#E8C27A]">
          <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
          <span>{diag.captureExclusionWarning}</span>
        </div>
      )}

      {/* 2x2 Telemetry Grid */}
      <div className="grid grid-cols-2 gap-1.5 tabular-nums">
        <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 py-1.5">
          <span className="whitespace-nowrap text-[10.5px] text-[#857C6E]">PoE Foreground</span>
          <span
            className={`shrink-0 whitespace-nowrap rounded-[2px] px-1.5 py-0.5 text-[10px] font-semibold ${
              diag?.poeForeground
                ? "bg-[#1A3020] text-[#74DF84]"
                : diag?.poeDetected
                  ? "bg-[#241A10] text-[#D99B38]"
                  : "bg-[#1F1C18] text-[#857C6E]"
            }`}
          >
            {diag?.poeForeground ? "Yes" : diag?.poeDetected ? "Background" : "No"}
          </span>
        </div>

        <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 py-1.5">
          <span className="whitespace-nowrap text-[10.5px] text-[#857C6E]">Calibration</span>
          <span
            title={
              diag?.isCalibrated
                ? "Custom locked calibration saved in SQLite"
                : "Canonical height-proportional default (click Auto-Calibrate to lock)"
            }
            className={`shrink-0 whitespace-nowrap rounded-[2px] px-1.5 py-0.5 text-[10px] font-semibold ${
              diag?.isCalibrated
                ? "bg-[#1A3020] text-[#74DF84]"
                : "bg-[#241A10] text-[#D99B38]"
            }`}
          >
            {diag?.isCalibrated ? "Locked" : compact ? "Default" : "Canonical Default"}
          </span>
        </div>

        <div className="flex flex-col gap-0.5 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 py-1.5">
          <span className="whitespace-nowrap text-[9.5px] tracking-wide text-[#857C6E] uppercase">
            Capture Rect (px)
          </span>
          <span className="truncate font-mono text-[10.5px] text-[#EDE5D5]" title={rectText}>
            {rectText}
          </span>
        </div>

        <div className="flex flex-col gap-0.5 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 py-1.5">
          <div className="flex items-center justify-between">
            <span className="text-[9.5px] tracking-wide text-[#857C6E] uppercase">Mean Luma</span>
            {isTauriRuntime() && diag?.hudExcludedFromCapture && (
              <span
                title="HUD window excluded from BitBlt capture via WDA_EXCLUDEFROMCAPTURE"
                className="inline-flex items-center gap-0.5 text-[9px] text-[#74DF84]"
              >
                <ShieldCheck className="h-2.5 w-2.5" />
                <span>WDA</span>
              </span>
            )}
          </div>
          <span
            className={`font-mono text-[10.5px] font-semibold ${
              diag?.isBlackFrame ? "text-[#E05A5A]" : "text-[#EDE5D5]"
            }`}
          >
            {diag ? `${diag.meanLuma.toFixed(1)}` : "—"}
            {diag && !diag.isBlackFrame && diag.capturedRect ? (
              <span className="ml-1 font-normal text-[#857C6E]">
                (std {diag.lumaStd.toFixed(1)})
              </span>
            ) : null}
          </span>
        </div>
      </div>

      {/* Live Miniature Crop Thumbnail + Regular/Empty Score + Top 3 Candidate Scores */}
      <div className="flex items-stretch gap-2.5">
        {/* Miniature Captured Crop */}
        <div className="flex shrink-0 flex-col items-center gap-1">
          <div className="relative flex h-[96px] w-[96px] items-center justify-center overflow-hidden rounded-[3px] border border-[#4A4033] bg-[#0B0A08]">
            {diag?.thumbnailDataUrl ? (
              <>
                <img
                  src={diag.thumbnailDataUrl}
                  alt="Live cropped stash pane thumbnail"
                  draggable={false}
                  className="h-full w-full object-fill select-none"
                />
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute top-1 left-1 h-2 w-2 border-t border-l border-[#D99B38]/75"
                />
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute top-1 right-1 h-2 w-2 border-t border-r border-[#D99B38]/75"
                />
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute bottom-1 left-1 h-2 w-2 border-b border-l border-[#D99B38]/75"
                />
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute right-1 bottom-1 h-2 w-2 border-r border-b border-[#D99B38]/75"
                />
              </>
            ) : (
              <div className="flex flex-col items-center gap-1 px-2 text-center text-[9.5px] text-[#857C6E]">
                <Radar className="h-4 w-4 text-[#6E5D42]" />
                <span>No live crop</span>
              </div>
            )}
          </div>
          <span className="text-[9.5px] text-[#857C6E] tabular-nums">
            {diag?.resolutionKey ?? "default"}
          </span>
        </div>

        {/* Regular / Empty Rejection Score + Top 3 Specialty Candidates */}
        <div className="flex min-w-0 flex-1 flex-col justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#110F0D] p-2">
          {/* Regular / Empty Score Row */}
          <div className="flex flex-col gap-0.5 border-b border-[#24201A] pb-1.5 tabular-nums">
            <div className="flex items-center justify-between gap-1 text-[10px]">
              <span className="font-semibold tracking-wide text-[#D99B38] uppercase">
                Regular / Empty Score
              </span>
              <span
                className={`font-mono font-semibold ${
                  regularEmptyPct >= 52 ? "text-[#D99B38]" : "text-[#857C6E]"
                }`}
              >
                {regularEmptyPct}%
              </span>
            </div>
            <div className="relative h-1.5 w-full overflow-hidden rounded-full bg-[#24201A]">
              <div
                className={`h-full transition-all ${
                  regularEmptyPct >= 52 ? "bg-[#D99B38]" : "bg-[#6E5D42]/60"
                }`}
                style={{ width: `${Math.min(100, Math.max(regularEmptyPct > 0 ? 2 : 0, regularEmptyPct))}%` }}
              />
              <span
                aria-hidden="true"
                title="Regular/Empty suppression threshold (52%)"
                style={{ left: "52%" }}
                className="absolute inset-y-0 w-[1.5px] bg-[#D99B38]/85"
              />
            </div>
            <div className="flex items-center justify-between text-[9px] text-[#857C6E]">
              <span>Grid {regularGridPct}% · Neg FP {negativeFpPct}%</span>
              <span>{negativeSampleCount} user sample{negativeSampleCount === 1 ? "" : "s"}</span>
            </div>
          </div>

          <div className="flex items-center justify-between gap-1.5 whitespace-nowrap text-[10px]">
            <span className="font-semibold tracking-wide text-[#A48B62] uppercase">
              Top 3 Specialty
            </span>
            <span className="text-[#857C6E] tabular-nums">
              {compact ? `Min: ${thresholdPct}%` : `Threshold: ${thresholdPct}%`}
            </span>
          </div>

          {diag && diag.topCandidates.length > 0 ? (
            <div className="flex flex-col gap-1.5">
              {diag.topCandidates.slice(0, 3).map((cand, idx) => {
                const pct = Math.round(cand.similarity * 100);
                const passes = cand.similarity >= diag.activeThreshold;
                const isMatched = diag.matchedTabKey === cand.tabKey;
                return (
                  <div key={cand.tabKey} className="flex flex-col gap-0.5">
                    <div className="flex items-center justify-between gap-1 text-[10.5px]">
                      <div className="flex min-w-0 items-center gap-1">
                        <span className="text-[9.5px] text-[#857C6E] tabular-nums">
                          #{idx + 1}
                        </span>
                        <span
                          className={`truncate font-medium ${
                            isMatched ? "text-[#74DF84]" : "text-[#EDE5D5]"
                          }`}
                        >
                          {cand.tabName}
                        </span>
                        {cand.usedCustomFingerprint && (
                          <span className="shrink-0 rounded-[2px] border border-[#6E5D42] bg-[#2D2418] px-1 text-[8.5px] font-semibold text-[#DFC38E]">
                            LIVE
                          </span>
                        )}
                      </div>
                      <span
                        className={`shrink-0 font-mono text-[10.5px] font-semibold tabular-nums ${
                          isMatched
                            ? "text-[#74DF84]"
                            : passes
                              ? "text-[#DFC38E]"
                              : "text-[#C5BCB0]"
                        }`}
                      >
                        {pct}%
                      </span>
                    </div>

                    <div className="relative h-1.5 w-full overflow-hidden rounded-full bg-[#24201A]">
                      <div
                        className={`h-full transition-all ${
                          isMatched
                            ? "bg-[#74DF84]"
                            : passes
                              ? "bg-[#C8A86B]"
                              : "bg-[#6E5D42]/80"
                        }`}
                        style={{ width: `${Math.min(100, Math.max(2, pct))}%` }}
                      />
                      <span
                        aria-hidden="true"
                        title={`Match threshold (${thresholdPct}%)`}
                        style={{ left: `${thresholdPct}%` }}
                        className="absolute inset-y-0 w-[1.5px] bg-[#EDE5D5]/85"
                      />
                    </div>

                    <div className="flex items-center justify-between text-[9px] text-[#857C6E] tabular-nums">
                      <span>
                        err {cand.trimmedError.toFixed(1)} · corr {cand.correlation.toFixed(2)}
                      </span>
                      {(cand.offsetDxPx !== 0 || cand.offsetDyPx !== 0) && (
                        <span>
                          Δ({cand.offsetDxPx >= 0 ? `+${cand.offsetDxPx}` : cand.offsetDxPx},{" "}
                          {cand.offsetDyPx >= 0 ? `+${cand.offsetDyPx}` : cand.offsetDyPx}px)
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div className="flex flex-1 items-center justify-center py-2 text-center text-[10.5px] text-[#857C6E]">
              {diag?.isBlackFrame
                ? "Black frame — no candidates scored."
                : "Open a PoE 2 stash tab to inspect live candidate scores."}
            </div>
          )}
        </div>
      </div>

      {/* Hysteresis State Footer */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 py-1.5 text-[10.5px]">
        <div className="flex min-w-0 items-center gap-1.5">
          <span className="text-[#857C6E]">Hysteresis:</span>
          <span
            className={`truncate font-medium tabular-nums ${
              classification === "regular_empty" || (diag?.manualOverrideRemainingSecs ?? 0) > 0
                ? "text-[#D99B38]"
                : diag?.matchedTabKey
                  ? "text-[#74DF84]"
                  : "text-[#EDE5D5]"
            }`}
          >
            {diag?.hysteresisState ?? "Initializing…"}
          </span>
        </div>
        {(diag?.customFingerprintTabs.length ?? 0) > 0 && (
          <span className="shrink-0 text-[9.5px] text-[#A48B62] tabular-nums">
            {diag?.customFingerprintTabs.length} custom{" "}
            {diag?.customFingerprintTabs.length === 1 ? "tab" : "tabs"}
          </span>
        )}
      </div>

      {/* Action Controls: Suppression + Live Fingerprint Capture (side-by-side in wide inline view so full panel stays above fold) */}
      <div className="flex flex-col gap-1.5 border-t border-[#2A251F] pt-2">
        <div
          className={
            !compact && activeTabKey && activeTabIsSpecialty
              ? "grid grid-cols-1 gap-1.5 sm:grid-cols-2"
              : "flex flex-col gap-1.5"
          }
        >
          {/* 1-Click Mark Regular / Empty (No Overlay) + Clear Suppressed Samples */}
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleMarkRegularEmpty()}
              title="Capture the currently open PoE 2 tab as a Regular / Empty / Mixed tab so no specialty overlay ever appears on it"
              className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-[3px] border border-[#593E20] bg-[#241A10] px-2.5 py-1.5 text-[10.5px] font-semibold text-[#E8C27A] transition-colors hover:border-[#8C6432] hover:bg-[#312314] disabled:opacity-50"
            >
              <Ban className="h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
              <span className="truncate">
                {suppressing ? "Saving…" : "Mark Current Tab as Regular / Empty (No Overlay)"}
              </span>
            </button>

            {negativeSampleCount > 0 && (
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleClearSuppressed()}
                title={`Clear ${negativeSampleCount} user-captured suppressed sample(s) for this resolution`}
                className="inline-flex shrink-0 items-center gap-1 rounded-[3px] border border-[#4A2B2B] bg-[#241515] px-2 py-1.5 text-[10.5px] font-medium text-[#E08A8A] hover:border-[#7A3A3A] hover:text-[#F5B0B0] disabled:opacity-50"
              >
                <RotateCcw className="h-3 w-3" />
                <span>Clear ({negativeSampleCount})</span>
              </button>
            )}
          </div>

          {/* 1-Click Capture Live Tab Fingerprint for Active Specialty Tab */}
          {activeTabKey && activeTabIsSpecialty && (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleCaptureLive()}
                title="Sample the exact live PoE 2 background behind the calibrated box (handles custom gamma, HDR, or ultrawide)"
                className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2.5 py-1.5 text-[10.5px] font-medium text-[#EDE5D5] transition-colors hover:border-[#6E5D42] hover:bg-[#2A241C] disabled:opacity-50"
              >
                <Camera className="h-3.5 w-3.5 shrink-0 text-[#DFC38E]" />
                <span className="truncate">
                  {capturing
                    ? "Capturing…"
                    : `Capture Live Fingerprint (${activeTabName || activeTabKey})`}
                </span>
              </button>

              {hasCustomForActive && (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleDeleteCustom()}
                  title={`Reset custom live fingerprint for ${activeTabName || activeTabKey}`}
                  aria-label={`Reset custom fingerprint for ${activeTabName || activeTabKey}`}
                  className="flex h-[30px] w-[30px] shrink-0 items-center justify-center rounded-[3px] border border-[#4A2B2B] bg-[#241515] text-[#E08A8A] hover:border-[#7A3A3A] hover:text-[#F5B0B0] disabled:opacity-50"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
          )}
        </div>

        {actionMsg && (
          <div
            className={`flex items-start gap-1.5 rounded-[3px] border px-2 py-1.5 text-[10.5px] leading-snug ${
              actionMsg.kind === "ok"
                ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                : actionMsg.kind === "info"
                  ? "border-[#593E20] bg-[#241A10] text-[#E6C080]"
                  : "border-[#5C2B2B] bg-[#281414] text-[#F0A4A4]"
            }`}
          >
            {actionMsg.kind === "ok" ? (
              <CheckCircle2 className="mt-0.5 h-3 w-3 shrink-0" />
            ) : (
              <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
            )}
            <span>{actionMsg.text}</span>
          </div>
        )}
      </div>
    </div>
  );
}
