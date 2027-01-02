import rawStashLayouts from "../../data/stash_tab_layouts.json";
import { parsePoe2ClipboardText } from "@/lib/clipboardParser";
import { fetchEconomyCategory } from "@/lib/economy";
import { isTauriRuntime } from "@/lib/tauri";
import type {
  AutoCalibrationResult,
  CapturedFingerprintResult,
  CapturedNegativeFingerprintResult,
  StashAvailableTabMeta,
  StashCategoryBreakdown,
  StashClipboardItemRecord,
  StashHoverMask,
  StashLayoutOverride,
  StashOverlayCalibration,
  StashOverlayCurrencyMode,
  StashOverlayPayload,
  StashOverlayPriceBasis,
  StashOverlaySlotBadge,
  StashOverlayTabSummary,
  StashPresetName,
  StashSessionDelta,
  StashSetupConfig,
  StashSnapshotDetail,
  StashSnapshotItemRecord,
  StashSnapshotSummary,
  StashTabConfig,
  StashTabMicroOffset,
  TabDetectorDiagnostics,
} from "@/types/app";

const DEV_SETUP_KEY = "exilevault2.stash_setup.v2";
const DEV_SNAPSHOTS_KEY = "exilevault2.stash_snapshots.v2";
const DEV_CLIPBOARD_KEY = "exilevault2.stash_clipboard.v1";
const DEV_CALIBRATION_KEY = "exilevault2.stash_calibration.v2";
const DEV_OVERRIDES_KEY = "exilevault2.stash_layout_overrides.v1";
const DEV_MICRO_OFFSETS_KEY = "exilevault2.stash_micro_offsets.v1";
const DEV_NEGATIVES_KEY = "exilevault2.stash_negatives.v1";

/** Exact canonical PoE 2 Stash Inner Pane ratios relative to window height H (35,254,1260,1260 @ 3840x2160). */
export const CANONICAL_NORM_X_BY_H = 35 / 2160;
export const CANONICAL_NORM_Y_BY_H = 254 / 2160;
export const CANONICAL_NORM_W_BY_H = 1260 / 2160;
export const CANONICAL_NORM_H_BY_H = 1260 / 2160;

/** Ignore a late hover event from a different tab, including a sibling sub-tab. */
export function activeStashHover(
  tab: StashOverlayTabSummary | null,
  hover: StashHoverMask | null,
  interactive: boolean,
): StashHoverMask | null {
  return !interactive && tab && hover &&
    tab.tabKey === hover.tabKey && tab.activeSubTab === hover.subTabKey
    ? hover
    : null;
}

export function stashBadgeObscured(slot: StashOverlaySlotBadge, hover: StashHoverMask): boolean {
  if (slot.slotId === hover.slotId) return true;
  const d = hover.description;
  return slot.nx < d.left + d.width && slot.nx + slot.nw > d.left &&
    slot.ny < d.top + d.height && slot.ny + slot.nh > d.top;
}

interface RawLayoutSlot {
  slotId: string;
  itemName: string;
  aliases?: string[];
  nx: number;
  ny: number;
  nw: number;
  nh: number;
}

interface RawLayoutSubTab {
  subTabKey: string;
  label: string;
  devRefFile?: string;
  suppressOverlay?: boolean;
  slots: RawLayoutSlot[];
}

export interface RawSpecialtyTabDef {
  tabKey: string;
  displayName: string;
  defaultSentinelTag: string;
  iconUrl: string;
  layoutKind: "specialty" | "grid" | string;
  aspectRatio: number;
  measuredFromScreenshot: boolean;
  devRefFile: string;
  subTabs: RawLayoutSubTab[];
}

interface RawLayoutRegistry {
  version: string;
  tabs: RawSpecialtyTabDef[];
}

export const STASH_TAB_LAYOUTS: RawSpecialtyTabDef[] = (
  rawStashLayouts as RawLayoutRegistry
).tabs;

export const STASH_PRESET_OPTIONS: StashPresetName[] = [
  "Player Stash",
  "Player + Merchant Stash",
  "Merchant Stash Only",
];

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export function defaultSpecialtyTabConfigs(league: string): StashTabConfig[] {
  return STASH_TAB_LAYOUTS.map((tab, idx) => ({
    league,
    tabKey: tab.tabKey,
    displayName: tab.displayName,
    enabled: true,
    skipped: false,
    sentinelTag: tab.defaultSentinelTag,
    trackingMode: "quantities",
    sortOrder: idx,
    updatedAt: 0,
  }));
}

export function normalizePresetName(raw: string): StashPresetName {
  if (raw === "Player + Merchant Stash") return "Player + Merchant Stash";
  if (raw === "Merchant Stash Only") return "Merchant Stash Only";
  return "Player Stash";
}

export function presetAllowsKind(presetName: string, stashKind: string): boolean {
  const isMerchant = stashKind.toLowerCase() === "merchant";
  const norm = normalizePresetName(presetName);
  if (norm === "Merchant Stash Only") return isMerchant;
  if (norm === "Player + Merchant Stash") return true;
  return !isMerchant;
}

export function defaultStashSetup(league: string): StashSetupConfig {
  return {
    league,
    presetName: "Player Stash",
    trackingMode: "quantities",
    sentinelFilterMode: "per_tab_sentinel",
    sentinelNotePattern: "~price 99 waystone-1",
    includedTabs: [],
    excludedTabs: [],
    tabGridTypes: {},
    tabConfigs: defaultSpecialtyTabConfigs(league),
    overlayCurrencyMode: "auto",
    overlayPriceBasis: "unit",
    stashAutoDetect: false,
    autoRefreshOnZone: true,
    usePoe2scoutUniques: true,
    useListedPriceFallback: false,
    setupCompleted: false,
    updatedAt: 0,
  };
}

function parseResolutionDims(resolutionKey: string): [number, number] {
  const m = resolutionKey.trim().match(/^(\d+)[xX](\d+)/);
  if (m) {
    const w = Number(m[1]);
    const h = Number(m[2]);
    if (w >= 640 && h >= 480) return [w, h];
  }
  if (typeof window !== "undefined" && window.screen?.width >= 640 && window.screen?.height >= 480) {
    return [window.screen.width, window.screen.height];
  }
  return [1920, 1080];
}

export function defaultStashCalibration(resolutionKey = "default"): StashOverlayCalibration {
  const [w, h] = parseResolutionDims(resolutionKey);
  const hOverW = h / w;
  return {
    resolutionKey,
    normX: Math.min(0.9, Math.max(0, CANONICAL_NORM_X_BY_H * hOverW)),
    normY: CANONICAL_NORM_Y_BY_H,
    normWidth: Math.min(0.96, Math.max(0.08, CANONICAL_NORM_W_BY_H * hOverW)),
    normHeight: CANONICAL_NORM_H_BY_H,
    defaultGridSize: 12,
    updatedAt: 0,
  };
}

export async function fetchStashSetup(league: string): Promise<StashSetupConfig> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashSetupConfig>("stash_get_setup", { league });
  }
  const map = devReadJson<Record<string, Partial<StashSetupConfig>>>(DEV_SETUP_KEY, {});
  const stored = map[league];
  const def = defaultStashSetup(league);
  if (!stored) return def;
  const storedTabs = new Map((stored.tabConfigs ?? []).map((t) => [t.tabKey, t]));
  return {
    ...def,
    ...stored,
    presetName: normalizePresetName(stored.presetName ?? def.presetName),
    tabConfigs: def.tabConfigs.map((d) => storedTabs.get(d.tabKey) ?? d),
  };
}

export async function saveStashSetup(config: StashSetupConfig): Promise<StashSetupConfig> {
  const normalized: StashSetupConfig = {
    ...config,
    presetName: normalizePresetName(config.presetName),
    tabConfigs:
      config.tabConfigs.length > 0
        ? config.tabConfigs
        : defaultSpecialtyTabConfigs(config.league),
  };
  if (isTauriRuntime()) {
    return tauriInvoke<StashSetupConfig>("stash_save_setup", { config: normalized });
  }
  const saved: StashSetupConfig = { ...normalized, updatedAt: Math.floor(Date.now() / 1000) };
  const map = devReadJson<Record<string, StashSetupConfig>>(DEV_SETUP_KEY, {});
  map[config.league] = saved;
  devWriteJson(DEV_SETUP_KEY, map);
  return saved;
}

export async function syncStashNow(
  league: string,
  markAsBaseline = false,
): Promise<StashSnapshotDetail> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashSnapshotDetail>("stash_sync_now", {
      league,
      markAsBaseline,
    });
  }
  return devSyncFromClipboardAndLiveMarket(league, markAsBaseline);
}

export async function listStashSnapshots(
  league: string,
  limit = 50,
): Promise<StashSnapshotSummary[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashSnapshotSummary[]>("stash_list_snapshots", { league, limit });
  }
  const setup = await fetchStashSetup(league);
  const all = devReadJson<StashSnapshotDetail[]>(DEV_SNAPSHOTS_KEY, []);
  return all
    .filter((s) => s.summary.league === league)
    .sort((a, b) => b.summary.capturedAt - a.summary.capturedAt || b.summary.id - a.summary.id)
    .slice(0, limit)
    .map((s) => filterSnapshotDetailClient(s, setup).summary);
}

export async function fetchStashSnapshotDetail(snapshotId: number): Promise<StashSnapshotDetail> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashSnapshotDetail>("stash_get_snapshot_detail", { snapshotId });
  }
  const all = devReadJson<StashSnapshotDetail[]>(DEV_SNAPSHOTS_KEY, []);
  const found = all.find((s) => s.summary.id === snapshotId);
  if (!found) throw new Error(`Snapshot #${snapshotId} not found`);
  const setup = await fetchStashSetup(found.summary.league);
  return filterSnapshotDetailClient(found, setup);
}

export async function deleteStashSnapshot(league: string, snapshotId: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("stash_delete_snapshot", { league, snapshotId });
    return;
  }
  const next = devReadJson<StashSnapshotDetail[]>(DEV_SNAPSHOTS_KEY, []).filter(
    (s) => s.summary.id !== snapshotId,
  );
  devWriteJson(DEV_SNAPSHOTS_KEY, next);
}

export async function setStashSessionBaseline(
  league: string,
  snapshotId: number,
): Promise<StashSessionDelta> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashSessionDelta>("stash_set_session_baseline", { league, snapshotId });
  }
  const all = devReadJson<StashSnapshotDetail[]>(DEV_SNAPSHOTS_KEY, []).map((s) =>
    s.summary.league === league
      ? {
          ...s,
          summary: {
            ...s.summary,
            isSessionBaseline: s.summary.id === snapshotId,
          },
        }
      : s,
  );
  devWriteJson(DEV_SNAPSHOTS_KEY, all);
  return fetchStashSessionDelta(league);
}

export async function fetchStashSessionDelta(league: string): Promise<StashSessionDelta> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashSessionDelta>("stash_get_session_delta", { league });
  }
  const snaps = await listStashSnapshots(league, 100);
  const latest = snaps[0];
  if (!latest) {
    return {
      league,
      baselineSnapshotId: null,
      baselineCapturedAt: null,
      baselineValueExalt: 0,
      latestSnapshotId: null,
      latestCapturedAt: null,
      latestValueExalt: 0,
      latestValueDivine: 0,
      deltaExalt: 0,
      deltaDivine: 0,
      elapsedSecs: 0,
      exaltPerHour: 0,
      divinePerHour: 0,
    };
  }
  const base = snaps.find((s) => s.isSessionBaseline) ?? snaps[snaps.length - 1] ?? latest;
  const deltaExalt = latest.totalValueExalt - base.totalValueExalt;
  const d2e = latest.divineToExalt;
  if (!Number.isFinite(d2e) || d2e <= 0) throw new Error("Exchange prices are unavailable.");
  const deltaDivine = deltaExalt / d2e;
  const elapsedSecs = Math.max(0, latest.capturedAt - base.capturedAt);
  const hours = elapsedSecs >= 60 ? elapsedSecs / 3600 : 0;
  return {
    league,
    baselineSnapshotId: base.id,
    baselineCapturedAt: base.capturedAt,
    baselineValueExalt: base.totalValueExalt,
    latestSnapshotId: latest.id,
    latestCapturedAt: latest.capturedAt,
    latestValueExalt: latest.totalValueExalt,
    latestValueDivine: latest.totalValueDivine,
    deltaExalt,
    deltaDivine,
    elapsedSecs,
    exaltPerHour: hours > 0 ? deltaExalt / hours : 0,
    divinePerHour: hours > 0 ? deltaDivine / hours : 0,
  };
}

export async function scanStashClipboardItem(
  league: string,
  tabName?: string,
  rawText?: string,
): Promise<StashClipboardItemRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashClipboardItemRecord>("stash_scan_clipboard_item", {
      league,
      tabName: tabName ?? null,
      rawText: rawText ?? null,
    });
  }
  const parsed = parsePoe2ClipboardText(rawText ?? "");
  if (!parsed) {
    throw new Error("Paste a valid PoE 2 Ctrl+C item text block to scan into your stash.");
  }
  const all = devReadJson<StashClipboardItemRecord[]>(DEV_CLIPBOARD_KEY, []);
  const nextId = all.reduce((m, r) => Math.max(m, r.id), 0) + 1;
  const rec: StashClipboardItemRecord = {
    id: nextId,
    league,
    tabName: tabName?.trim() || "Clipboard Scan",
    name: parsed.name,
    baseType: parsed.baseType,
    rarity: parsed.rarity,
    category: parsed.category,
    stackSize: parsed.stackSize,
    iconUrl: "",
    itemJson: JSON.stringify(parsed),
    capturedAt: Math.floor(Date.now() / 1000),
  };
  all.unshift(rec);
  devWriteJson(DEV_CLIPBOARD_KEY, all);
  return rec;
}

export async function listStashClipboardItems(
  league: string,
): Promise<StashClipboardItemRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashClipboardItemRecord[]>("stash_list_clipboard_items", { league });
  }
  return devReadJson<StashClipboardItemRecord[]>(DEV_CLIPBOARD_KEY, []).filter(
    (c) => c.league === league,
  );
}

export async function deleteStashClipboardItem(id: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("stash_delete_clipboard_item", { id });
    return;
  }
  const next = devReadJson<StashClipboardItemRecord[]>(DEV_CLIPBOARD_KEY, []).filter(
    (c) => c.id !== id,
  );
  devWriteJson(DEV_CLIPBOARD_KEY, next);
}

export async function fetchStashOverlayPayload(
  league: string,
  activeTabOverride?: string | null,
  activeSubTabOverride?: string | null,
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_get_overlay_payload", { league });
  }
  return devBuildOverlayPayload(league, activeTabOverride, activeSubTabOverride);
}

export async function setStashOverlayVisible(visible: boolean): Promise<boolean> {
  if (isTauriRuntime()) {
    return tauriInvoke<boolean>("stash_set_overlay_visible", { visible });
  }
  return visible;
}

export async function setStashCalibrationMode(enabled: boolean): Promise<boolean> {
  if (isTauriRuntime()) {
    return tauriInvoke<boolean>("stash_set_calibration_mode", { enabled });
  }
  return enabled;
}

export async function saveStashOverlayCalibration(
  league: string,
  calibration: StashOverlayCalibration,
): Promise<StashOverlayCalibration> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayCalibration>("stash_save_calibration", {
      league,
      calibration,
    });
  }
  const saved: StashOverlayCalibration = {
    ...calibration,
    updatedAt: Math.floor(Date.now() / 1000),
  };
  const map = devReadJson<Record<string, StashOverlayCalibration>>(DEV_CALIBRATION_KEY, {});
  map[saved.resolutionKey] = saved;
  devWriteJson(DEV_CALIBRATION_KEY, map);
  return saved;
}

export async function setActiveStashOverlayTab(
  league: string,
  tabName: string,
  subTab?: string | null,
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_set_active_overlay_tab", {
      league,
      tabName,
      subTab: subTab ?? null,
    });
  }
  return devBuildOverlayPayload(league, tabName, subTab);
}

export async function setStashOverlayDisplayOptions(
  league: string,
  opts: {
    currencyMode?: StashOverlayCurrencyMode;
    priceBasis?: StashOverlayPriceBasis;
    autoDetect?: boolean;
  },
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_set_overlay_display_options", {
      league,
      currencyMode: opts.currencyMode ?? null,
      priceBasis: opts.priceBasis ?? null,
      autoDetect: opts.autoDetect ?? null,
    });
  }
  const cur = await fetchStashSetup(league);
  await saveStashSetup({
    ...cur,
    overlayCurrencyMode: opts.currencyMode ?? cur.overlayCurrencyMode,
    overlayPriceBasis: opts.priceBasis ?? cur.overlayPriceBasis,
    stashAutoDetect: opts.autoDetect ?? cur.stashAutoDetect,
  });
  return devBuildOverlayPayload(league);
}

export async function saveStashLayoutOverride(
  league: string,
  overrideRecord: StashLayoutOverride,
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_save_layout_override", {
      league,
      overrideRecord,
    });
  }
  const all = devReadJson<StashLayoutOverride[]>(DEV_OVERRIDES_KEY, []);
  const filtered = all.filter(
    (o) =>
      !(
        o.tabKey === overrideRecord.tabKey &&
        o.subTab === overrideRecord.subTab &&
        o.slotId === overrideRecord.slotId
      ),
  );
  filtered.push({ ...overrideRecord, updatedAt: Math.floor(Date.now() / 1000) });
  devWriteJson(DEV_OVERRIDES_KEY, filtered);
  return devBuildOverlayPayload(league, overrideRecord.tabKey, overrideRecord.subTab);
}

export async function resetStashLayoutOverrides(
  league: string,
  tabKey: string,
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_reset_layout_overrides", { league, tabKey });
  }
  const next = devReadJson<StashLayoutOverride[]>(DEV_OVERRIDES_KEY, []).filter(
    (o) => o.tabKey !== tabKey,
  );
  devWriteJson(DEV_OVERRIDES_KEY, next);
  return devBuildOverlayPayload(league, tabKey);
}

export async function fetchTabDetectorDiagnostics(
  calibrationOverride?: StashOverlayCalibration | null,
): Promise<TabDetectorDiagnostics> {
  if (isTauriRuntime()) {
    return tauriInvoke<TabDetectorDiagnostics>("stash_get_detector_diagnostics", {
      calibrationOverride: calibrationOverride ?? null,
    });
  }
  const resKey = `${window.screen.width}x${window.screen.height}@${Math.round(
    (window.devicePixelRatio || 1) * 100,
  )}`;
  const calMap = devReadJson<Record<string, StashOverlayCalibration>>(DEV_CALIBRATION_KEY, {});
  const isCalibrated = Boolean(calMap[calibrationOverride?.resolutionKey || resKey]?.updatedAt);
  const negList = devReadJson<Array<{ id: number; label: string; resolutionKey: string }>>(
    DEV_NEGATIVES_KEY,
    [],
  );
  return {
    poeDetected: false,
    poeForeground: false,
    poeWindowTitle: null,
    autoDetectEnabled: true,
    autoDetectRunning: false,
    hudExcludedFromCapture: false,
    captureExclusionWarning: null,
    resolutionKey: calibrationOverride?.resolutionKey || resKey,
    isCalibrated,
    capturedRect: null,
    meanLuma: 0,
    lumaStd: 0,
    isBlackFrame: false,
    frameWarning:
      "Desktop app required for live Path of Exile 2 stash detection.",
    thumbnailDataUrl: null,
    activeThreshold: 0.70,
    frameClassification: "non_stash",
    regularEmptyScore: 0,
    regularGridScore: 0,
    negativeFpScore: 0,
    suppressionReason: null,
    negativeSampleCount: negList.length,
    topCandidates: [],
    matchedTabKey: null,
    matchedSubTabKey: null,
    hysteresisState: "Desktop app required",
    manualOverrideRemainingSecs: 0,
    customFingerprintTabs: [],
    updatedAt: Math.floor(Date.now() / 1000),
  };
}

export async function captureLiveTabFingerprint(
  league: string,
  tabKey: string,
  calibrationOverride?: StashOverlayCalibration | null,
): Promise<CapturedFingerprintResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<CapturedFingerprintResult>("stash_capture_live_fingerprint", {
      league,
      tabKey,
      calibrationOverride: calibrationOverride ?? null,
    });
  }
  throw new Error(
    "Live Win32 capture requires the ExileVault II desktop app with Path of Exile 2 running.",
  );
}

export async function deleteLiveTabFingerprint(
  league: string,
  tabKey: string,
  resolutionKey?: string | null,
): Promise<string[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<string[]>("stash_delete_live_fingerprint", {
      league,
      resolutionKey: resolutionKey ?? null,
      tabKey,
    });
  }
  return [];
}

export async function setStashCalibrationDraft(
  calibration: StashOverlayCalibration | null,
): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("stash_set_calibration_draft", { calibration });
  }
}

export async function autoCalibrateStashPane(league: string): Promise<AutoCalibrationResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<AutoCalibrationResult>("stash_auto_calibrate", { league });
  }
  throw new Error(
    "Live Auto-Calibrate requires the ExileVault II desktop app with Path of Exile 2 open to any specialty stash tab.",
  );
}

export async function captureNegativeStashFingerprint(
  league: string,
  label?: string | null,
  calibrationOverride?: StashOverlayCalibration | null,
): Promise<CapturedNegativeFingerprintResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<CapturedNegativeFingerprintResult>(
      "stash_capture_negative_fingerprint",
      {
        league,
        label: label ?? null,
        calibrationOverride: calibrationOverride ?? null,
      },
    );
  }
  throw new Error(
    "Capturing a Regular / Empty stash suppression sample requires the ExileVault II desktop app with Path of Exile 2 open.",
  );
}

export async function clearNegativeStashFingerprints(
  league: string,
  resolutionKey?: string | null,
): Promise<number> {
  if (isTauriRuntime()) {
    return tauriInvoke<number>("stash_clear_negative_fingerprints", {
      league,
      resolutionKey: resolutionKey ?? null,
    });
  }
  devWriteJson(DEV_NEGATIVES_KEY, []);
  return 0;
}

export async function saveStashTabMicroOffset(
  league: string,
  offset: StashTabMicroOffset,
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_save_tab_micro_offset", {
      league,
      offset,
    });
  }
  const map = devReadJson<Record<string, StashTabMicroOffset>>(DEV_MICRO_OFFSETS_KEY, {});
  const key = `${offset.resolutionKey}::${offset.tabKey}`;
  map[key] = { ...offset, updatedAt: Math.floor(Date.now() / 1000) };
  devWriteJson(DEV_MICRO_OFFSETS_KEY, map);
  return devBuildOverlayPayload(league, offset.tabKey);
}

export async function resetStashTabMicroOffset(
  league: string,
  resolutionKey: string,
  tabKey: string,
): Promise<StashOverlayPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<StashOverlayPayload>("stash_reset_tab_micro_offset", {
      league,
      resolutionKey,
      tabKey,
    });
  }
  const map = devReadJson<Record<string, StashTabMicroOffset>>(DEV_MICRO_OFFSETS_KEY, {});
  delete map[`${resolutionKey}::${tabKey}`];
  devWriteJson(DEV_MICRO_OFFSETS_KEY, map);
  return devBuildOverlayPayload(league, tabKey);
}

// ---------------------------------------------------------------------------
// Exact Bottom-Right Slot Price Formatter (Matches abyss_overlay_ref.jpg 1:1)
// ---------------------------------------------------------------------------

function trimTrailing(s: string): string {
  if (!s.includes(".")) return s;
  const t = s.replace(/0+$/, "").replace(/\.$/, "");
  return t === "" || t === "-" ? "0" : t;
}

function formatDivVal(val: number): string {
  if (!Number.isFinite(val) || val <= 0) return "0";
  if (val >= 1000) return Math.round(val).toLocaleString("en-US");
  if (val >= 100) return String(Math.round(val));
  if (val >= 10) return trimTrailing(val.toFixed(1));
  if (val >= 0.01) return trimTrailing(val.toFixed(2));
  const fixed3 = val.toFixed(3);
  return fixed3 === "0.000" ? "0.001" : trimTrailing(fixed3);
}

function formatExVal(val: number): string {
  if (!Number.isFinite(val) || val < 0) return "0";
  if (val >= 1000) return Math.round(val).toLocaleString("en-US");
  return String(Math.round(val));
}

export function formatOverlaySlotPrice(
  valExalt: number,
  valDivine: number,
  hasPrice: boolean,
  isDivineOrb: boolean,
  currencyMode: string,
): {
  text: string;
  displayCurrency: "divine" | "exalt" | "none";
  tier: "unpriced" | "standard" | "high" | "divine";
  highValueGlow: boolean;
} {
  if (!hasPrice || !Number.isFinite(valExalt) || !Number.isFinite(valDivine) || valExalt <= 0) {
    return { text: "", displayCurrency: "none", tier: "unpriced", highValueGlow: false };
  }

  const highValueGlow = valDivine >= 1.0 && !isDivineOrb;
  const mode = currencyMode.toLowerCase();

  if (mode === "divine") {
    return {
      text: formatDivVal(valDivine),
      displayCurrency: "divine",
      tier: valDivine >= 1 ? "divine" : valExalt >= 15 ? "high" : "standard",
      highValueGlow: valDivine >= 1.0,
    };
  }
  if (mode === "exalt") {
    return {
      text: formatExVal(valExalt),
      displayCurrency: "exalt",
      tier: valDivine >= 1 ? "divine" : valExalt >= 15 ? "high" : "standard",
      highValueGlow,
    };
  }

  // Auto mode matching abyss_overlay_ref.jpg & currency_ref
  if (!isDivineOrb && valDivine >= 1.0) {
    return {
      text: formatDivVal(valDivine),
      displayCurrency: "divine",
      tier: "divine",
      highValueGlow: true,
    };
  }
  return {
    text: formatExVal(valExalt),
    displayCurrency: "exalt",
    tier: valExalt >= 20 ? "high" : "standard",
    highValueGlow: false,
  };
}

export function formatSlotBadge(
  valueExalt: number,
  valueDivine: number,
): { text: string; tier: "muted" | "standard" | "high" | "divine" } {
  if (!Number.isFinite(valueExalt) || valueExalt < 0.05) {
    return { text: "", tier: "muted" };
  }
  if (valueDivine >= 0.95) {
    return { text: `${formatDivVal(valueDivine)}d`, tier: "divine" };
  }
  const text =
    valueExalt >= 1000
      ? `${(valueExalt / 1000).toFixed(1)}k`
      : valueExalt >= 10
        ? `${Math.round(valueExalt)}ex`
        : `${trimTrailing(valueExalt.toFixed(1))}ex`;
  return { text, tier: valueExalt >= 10 ? "high" : "standard" };
}

// ---------------------------------------------------------------------------
// Dev Browser Preview Helpers (Live poe.ninja Only — Zero Mock Prices)
// ---------------------------------------------------------------------------

function normalizeLookup(raw: string): string {
  return raw.trim().replace(/[’‘`]/g, "'").toLowerCase();
}

function inferSpecialtyKeyFromTabName(tabName: string): string {
  const lower = tabName.trim().toLowerCase();
  if (lower.includes("abyss")) return "abyss";
  if (lower.includes("currency")) return "currency";
  if (lower.includes("socket") || lower.includes("augment") || lower.includes("rune"))
    return "socketables";
  if (lower.includes("essence")) return "essence";
  if (lower.includes("breach")) return "breach";
  if (lower.includes("delirium")) return "delirium";
  if (lower.includes("ritual")) return "ritual";
  if (lower.includes("fragment")) return "fragments";
  if (lower.includes("expedition")) return "expedition";
  return "";
}

function filterSnapshotDetailClient(
  detail: StashSnapshotDetail,
  setup: StashSetupConfig,
): StashSnapshotDetail {
  const excluded = new Set(setup.excludedTabs.map((t) => t.trim().toLowerCase()));
  const hasMerchantItems = detail.items.some((i) => i.stashKind === "merchant");
  const hasPlayerItems = detail.items.some((i) => i.stashKind !== "merchant");

  const metaMap = new Map<string, StashAvailableTabMeta>();
  const filtered: StashSnapshotItemRecord[] = [];
  for (const it of detail.items) {
    const kind = it.stashKind || "player";
    if (!presetAllowsKind(setup.presetName, kind)) continue;
    const isExcluded = excluded.has(it.tabName.trim().toLowerCase());
    const meta = metaMap.get(it.tabName) ?? {
      tabName: it.tabName,
      stashKind: kind,
      specialtyTabKey: it.specialtyTabKey || "",
      included: !isExcluded,
      itemCount: 0,
      totalValueExalt: 0,
      totalValueDivine: 0,
    };
    meta.itemCount += 1;
    meta.totalValueExalt += it.totalValueExalt;
    meta.totalValueDivine += it.totalValueDivine;
    metaMap.set(it.tabName, meta);
    if (!isExcluded) filtered.push(it);
  }

  const totalEx = filtered.reduce((s, i) => s + i.totalValueExalt, 0);
  const totalDiv = filtered.reduce((s, i) => s + i.totalValueDivine, 0);
  const tabs = Array.from(new Set(filtered.map((i) => i.tabName)));
  const catMap = new Map<string, StashCategoryBreakdown>();
  for (const it of filtered) {
    const c = catMap.get(it.category) ?? {
      category: it.category,
      totalValueExalt: 0,
      totalValueDivine: 0,
      itemCount: 0,
    };
    c.totalValueExalt += it.totalValueExalt;
    c.totalValueDivine += it.totalValueDivine;
    c.itemCount += 1;
    catMap.set(it.category, c);
  }

  return {
    ...detail,
    summary: {
      ...detail.summary,
      totalValueExalt: totalEx,
      totalValueDivine: totalDiv,
      itemCount: filtered.length,
      tabCount: tabs.length,
    },
    items: filtered,
    categoryBreakdown: Array.from(catMap.values()).sort(
      (a, b) => b.totalValueExalt - a.totalValueExalt,
    ),
    tabs,
    availableTabs: Array.from(metaMap.values()).sort(
      (a, b) => b.totalValueExalt - a.totalValueExalt,
    ),
    hasMerchantItems,
    hasPlayerItems,
  };
}

interface DevPriceCacheEntry {
  fetchedAt: number;
  d2e: number;
  prices: Map<string, { unitEx: number; unitDiv: number; category: string; iconUrl: string }>;
}

const devEconomyCache = new Map<string, DevPriceCacheEntry>();

async function loadDevLivePriceMap(league: string): Promise<DevPriceCacheEntry> {
  const existing = devEconomyCache.get(league);
  if (existing && existing.d2e > 0 && Date.now() / 1000 - existing.fetchedAt < 600) {
    return existing;
  }

  const cats = [
    "currency",
    "atziris-temple",
    "abyss",
    "essences",
    "breach",
    "delirium",
    "ritual",
    "fragments",
    "expedition",
    "verisium",
    "forgemarks",
    "runes",
    "soul-cores",
    "idols",
    "uncut-gems",
    "gems",
  ];
  const prices = new Map<
    string,
    { unitEx: number; unitDiv: number; category: string; iconUrl: string }
  >();
  let d2e = 0;
  let fetchedAt = Math.floor(Date.now() / 1000);

  const settled = await Promise.allSettled(
    cats.map((c) => fetchEconomyCategory(league, c, false)),
  );
  const currency = settled[0];
  if (currency.status === "fulfilled" && !currency.value.isStale) {
    const rate = currency.value.rates.divineToExalt;
    if (rate && Number.isFinite(rate) && rate > 0) {
      d2e = rate;
      fetchedAt = currency.value.fetchedAt;
    }
  }
  for (const res of settled) {
    if (res.status !== "fulfilled" || res.value.isStale || !d2e) continue;
    const resp = res.value;
    for (const row of resp.items) {
      const unitDiv = row.priceDivine;
      const unitEx = unitDiv * d2e;
      if (!Number.isFinite(unitEx) || unitEx <= 0) continue;
      const k = normalizeLookup(row.name);
      if (!prices.has(k)) {
        prices.set(k, {
          unitEx,
          unitDiv,
          category: row.category,
          iconUrl: row.iconUrl,
        });
      }
    }
  }

  if (d2e > 0) {
    prices.set("exalted orb", {
      unitEx: 1,
      unitDiv: 1 / d2e,
      category: "Currency",
      iconUrl: prices.get("exalted orb")?.iconUrl ?? "",
    });
    prices.set("divine orb", {
      unitEx: d2e,
      unitDiv: 1,
      category: "Currency",
      iconUrl: prices.get("divine orb")?.iconUrl ?? "",
    });
  }

  const entry: DevPriceCacheEntry = { fetchedAt, d2e, prices };
  devEconomyCache.set(league, entry);
  return entry;
}

function devReadJson<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function devWriteJson(key: string, val: unknown): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(val));
  } catch {
    // ignore
  }
}

async function devSyncFromClipboardAndLiveMarket(
  league: string,
  markAsBaseline: boolean,
): Promise<StashSnapshotDetail> {
  const clipItems = await listStashClipboardItems(league);
  if (clipItems.length === 0) {
    throw new Error(
      "No clipboard-scanned items yet. Paste a PoE 2 Ctrl+C item via (+) Scan Clipboard or run the desktop app with a connected GGG account.",
    );
  }
  const setup = await fetchStashSetup(league);
  const market = await loadDevLivePriceMap(league);
  const d2e = market.d2e;
  if (!Number.isFinite(d2e) || d2e <= 0) throw new Error("Exchange prices are unavailable.");

  const allSnaps = devReadJson<StashSnapshotDetail[]>(DEV_SNAPSHOTS_KEY, []);
  const nextId = allSnaps.reduce((m, s) => Math.max(m, s.summary.id), 0) + 1;
  const now = Math.floor(Date.now() / 1000);

  const items: StashSnapshotItemRecord[] = clipItems.map((clip, idx) => {
    const hit = market.prices.get(normalizeLookup(clip.name));
    const unitEx = hit?.unitEx ?? 0;
    const unitDiv = hit?.unitDiv ?? 0;
    return {
      id: idx + 1,
      snapshotId: nextId,
      itemFingerprint: `clip-${clip.id}`,
      tabName: clip.tabName,
      stashKind: "player",
      specialtyTabKey: inferSpecialtyKeyFromTabName(clip.tabName),
      x: idx % 12,
      y: Math.floor(idx / 12) % 12,
      w: clip.rarity === "Unique" ? 2 : 1,
      h: clip.rarity === "Unique" ? 2 : 1,
      name: clip.name,
      baseType: clip.baseType,
      rarity: clip.rarity,
      category: hit?.category ?? clip.category,
      iconUrl: clip.iconUrl || hit?.iconUrl || "",
      stackSize: clip.stackSize,
      unitValueExalt: unitEx,
      unitValueDivine: unitDiv,
      totalValueExalt: unitEx * clip.stackSize,
      totalValueDivine: unitDiv * clip.stackSize,
      priceSource: hit ? "poe.ninja" : "unpriced",
      listedPriceText: "",
      itemJson: clip.itemJson,
    };
  });

  const hasBaseline = allSnaps.some(
    (s) => s.summary.league === league && s.summary.isSessionBaseline,
  );
  const isBaseline = markAsBaseline || !hasBaseline;
  const cleanedSnaps = isBaseline
    ? allSnaps.map((s) =>
        s.summary.league === league
          ? { ...s, summary: { ...s.summary, isSessionBaseline: false } }
          : s,
      )
    : allSnaps;

  const rawDetail: StashSnapshotDetail = {
    summary: {
      id: nextId,
      accountName: "local",
      league,
      presetName: setup.presetName,
      capturedAt: now,
      totalValueExalt: items.reduce((s, i) => s + i.totalValueExalt, 0),
      totalValueDivine: items.reduce((s, i) => s + i.totalValueDivine, 0),
      divineToExalt: d2e,
      itemCount: items.length,
      tabCount: new Set(items.map((i) => i.tabName)).size,
      fetchedCount: items.length,
      totalMatches: items.length,
      providerSummary: "Clipboard Hover Scanner",
      isSessionBaseline: isBaseline,
    },
    items: items.sort((a, b) => b.totalValueExalt - a.totalValueExalt),
    categoryBreakdown: [],
    tabs: [],
    availableTabs: [],
    hasMerchantItems: false,
    hasPlayerItems: true,
    warning: null,
  };

  const filtered = filterSnapshotDetailClient(rawDetail, setup);
  cleanedSnaps.unshift(rawDetail);
  devWriteJson(DEV_SNAPSHOTS_KEY, cleanedSnaps);
  return filtered;
}

async function devBuildOverlayPayload(
  league: string,
  activeTabOverride?: string | null,
  activeSubTabOverride?: string | null,
): Promise<StashOverlayPayload> {
  const resKey = `${window.screen.width}x${window.screen.height}@${Math.round(
    (window.devicePixelRatio || 1) * 100,
  )}`;
  const calMap = devReadJson<Record<string, StashOverlayCalibration>>(DEV_CALIBRATION_KEY, {});
  const savedCal = calMap[resKey] ?? calMap.default ?? null;
  const calibration = savedCal ?? defaultStashCalibration(resKey);
  const isCalibrated = Boolean(savedCal && savedCal.updatedAt > 0);
  const rawMicro = devReadJson<Record<string, StashTabMicroOffset>>(DEV_MICRO_OFFSETS_KEY, {});
  const tabMicroOffsets: Record<string, StashTabMicroOffset> = {};
  for (const offset of Object.values(rawMicro)) {
    if (offset.resolutionKey === resKey || offset.resolutionKey === "default") {
      tabMicroOffsets[offset.tabKey] = offset;
    }
  }
  const setup = await fetchStashSetup(league);
  const overrides = devReadJson<StashLayoutOverride[]>(DEV_OVERRIDES_KEY, []);
  const market = await loadDevLivePriceMap(league);

  const snaps = await listStashSnapshots(league, 1);
  let snapshotItems: StashSnapshotItemRecord[] = [];
  let capturedAt: number | null = null;
  if (snaps[0]) {
    capturedAt = snaps[0].capturedAt;
    const detail = await fetchStashSnapshotDetail(snaps[0].id);
    snapshotItems = detail.items;
  }

  const qtyByTabItem = new Map<string, { qty: number; ex: number; div: number }>();
  const totalsBySpec = new Map<string, { count: number; ex: number; div: number }>();
  for (const it of snapshotItems) {
    if (!it.specialtyTabKey) continue;
    const k = `${it.specialtyTabKey}::${normalizeLookup(it.name)}`;
    const prev = qtyByTabItem.get(k) ?? { qty: 0, ex: 0, div: 0 };
    prev.qty += it.stackSize;
    prev.ex += it.totalValueExalt;
    prev.div += it.totalValueDivine;
    qtyByTabItem.set(k, prev);

    const t = totalsBySpec.get(it.specialtyTabKey) ?? { count: 0, ex: 0, div: 0 };
    t.count += 1;
    t.ex += it.totalValueExalt;
    t.div += it.totalValueDivine;
    totalsBySpec.set(it.specialtyTabKey, t);
  }

  const tabs: StashOverlayTabSummary[] = [];

  for (const def of STASH_TAB_LAYOUTS) {
    if (def.layoutKind !== "specialty") continue;
    const sub =
      (activeSubTabOverride
        ? def.subTabs.find((s) => s.subTabKey === activeSubTabOverride)
        : undefined) ?? def.subTabs[0];
    if (!sub) continue;

    const ovMap = new Map(
      overrides
        .filter((o) => o.tabKey === def.tabKey && o.subTab === sub.subTabKey)
        .map((o) => [o.slotId, o]),
    );
    const tabTot = totalsBySpec.get(def.tabKey);
    const hasSynced = Boolean(tabTot && tabTot.count > 0);

    let topName: string | null = null;
    let topVal = 0;
    let topBadge: string | null = null;

    const visibleSlots: StashOverlaySlotBadge[] = [];
    const hiddenSlots: StashOverlaySlotBadge[] = [];

    for (const s of sub.slots) {
      const ov = ovMap.get(s.slotId);
      const itemName = ov?.itemName || s.itemName;
      const nx = ov?.nx ?? s.nx;
      const ny = ov?.ny ?? s.ny;
      const nw = ov?.nw ?? s.nw;
      const nh = ov?.nh ?? s.nh;
      const isHidden = Boolean(ov?.hidden);

      let hit = market.prices.get(normalizeLookup(itemName));
      if (!hit && s.aliases) {
        for (const al of s.aliases) {
          hit = market.prices.get(normalizeLookup(al));
          if (hit) break;
        }
      }
      const hasPrice = Boolean(hit && hit.unitEx > 0);
      const owned = qtyByTabItem.get(`${def.tabKey}::${normalizeLookup(itemName)}`);
      const ownedQty = owned?.qty ?? null;

      let dispEx = hit?.unitEx ?? 0;
      let dispDiv = hit?.unitDiv ?? 0;
      let forceMuted = false;

      if (setup.overlayPriceBasis === "stack" && hasSynced) {
        if (ownedQty && ownedQty > 0) {
          dispEx = owned?.ex || dispEx * ownedQty;
          dispDiv = owned?.div || dispDiv * ownedQty;
        } else {
          forceMuted = true;
        }
      }

      const isDivOrb = itemName.toLowerCase() === "divine orb";
      const fmt = formatOverlaySlotPrice(
        dispEx,
        dispDiv,
        hasPrice,
        isDivOrb,
        setup.overlayCurrencyMode,
      );

      if (!isHidden && !forceMuted && dispEx > topVal) {
        topVal = dispEx;
        topName = itemName;
        topBadge = formatSlotBadge(dispEx, dispDiv).text || null;
      }

      const badge: StashOverlaySlotBadge = {
        slotId: s.slotId,
        itemFingerprint: `spec:${def.tabKey}:${s.slotId}`,
        name: itemName,
        x: 0,
        y: 0,
        w: 1,
        h: 1,
        nx,
        ny,
        nw,
        nh,
        stackSize: ownedQty ?? 0,
        unitValueExalt: hit?.unitEx ?? null,
        unitValueDivine: hit?.unitDiv ?? null,
        ownedQuantity: ownedQty,
        totalValueExalt: hasSynced ? (owned?.ex ?? 0) : (hit?.unitEx ?? 0),
        totalValueDivine: hasSynced ? (owned?.div ?? 0) : (hit?.unitDiv ?? 0),
        hasPrice,
        badgeText: fmt.text,
        displayCurrency: fmt.displayCurrency,
        highValueGlow: forceMuted ? false : fmt.highValueGlow,
        tier: forceMuted && fmt.tier !== "unpriced" ? "muted" : fmt.tier,
        rarity: "Currency",
        hidden: isHidden,
        gridRect: { left: nx, top: ny, width: nw, height: nh },
      };

      if (isHidden) {
        hiddenSlots.push(badge);
      } else {
        visibleSlots.push(badge);
      }
    }

    tabs.push({
      tabKey: def.tabKey,
      tabName: def.displayName,
      layoutKind: "specialty",
      stashKind: "player",
      iconUrl: def.iconUrl,
      gridSize: 12,
      aspectRatio: def.aspectRatio,
      measuredFromScreenshot: def.measuredFromScreenshot,
      devRefFile: sub.devRefFile || def.devRefFile,
      subTabs: def.subTabs.map((st) => ({
        subTabKey: st.subTabKey,
        label: st.label,
        suppressOverlay: Boolean(st.suppressOverlay),
      })),
      activeSubTab: sub.subTabKey,
      suppressOverlay: Boolean(sub.suppressOverlay),
      hasSyncedQuantities: hasSynced,
      itemCount: tabTot?.count ?? 0,
      totalValueExalt: tabTot?.ex ?? 0,
      totalValueDivine: tabTot?.div ?? 0,
      topItemName: topName,
      topItemBadge: topBadge,
      slots: visibleSlots,
      hiddenSlots,
    });
  }

  const chosen =
    (activeTabOverride
      ? tabs.find(
          (t) =>
            t.tabKey.toLowerCase() === activeTabOverride.toLowerCase() ||
            t.tabName.toLowerCase() === activeTabOverride.toLowerCase(),
        )
      : undefined) ?? tabs[0];

  return {
    visible: false,
    calibrationMode: false,
    resolutionKey: resKey,
    calibration,
    isCalibrated,
    tabMicroOffsets,
    activeTab: chosen?.tabKey ?? null,
    activeSubTab: chosen?.activeSubTab ?? null,
    currencyMode: setup.overlayCurrencyMode,
    priceBasis: setup.overlayPriceBasis,
    divineToExalt: market.d2e,
    economyUpdatedAt: market.fetchedAt,
    autoDetect: {
      enabled: setup.stashAutoDetect,
      detectedTabKey: null,
      detectedSubTab: null,
      confidence: 0,
      stashVisibleOnScreen: false,
      frameClassification: "non_stash",
      regularEmptyScore: 0,
      regularGridScore: 0,
      negativeFpScore: 0,
      suppressionReason: null,
      negativeSampleCount: 0,
      isCalibrated,
      isBlackFrame: false,
      meanLuma: 0,
      manualOverrideRemainingSecs: 0,
      frameWarning: null,
      hysteresisState: "Desktop app required",
      customFingerprintTabs: [],
      updatedAt: Math.floor(Date.now() / 1000),
    },
    tabs,
    snapshotCapturedAt: capturedAt,
  };
}
