import { normalizeGameLanguageSetting } from "@/lib/clipboardLocales";
import type {
  AppSettings,
  HudWidgetLayout,
  OverlayStatus,
  PathValidationResult,
  PriceCheckAnchorPayload,
} from "@/types/app";

const SETTINGS_STORAGE_KEY = "exilevault2.settings.v1";
const LAYOUTS_STORAGE_KEY = "exilevault2.hud_layouts.v1";

export const DEFAULT_SETTINGS: AppSettings = {
  clientTxtPath: "",
  league: "Forbidden Rites",
  hotkeys: {
    toggleMain: "Shift+Space",
    toggleHudEdit: "F8",
    priceCheck: "Ctrl+D",
    purchaseCapture: "Ctrl+Shift+B",
    stashClipboardScan: "Ctrl+Shift+C",
    toggleStashOverlay: "Ctrl+Shift+V",
    stashOverlayNextTab: "Alt+Right",
    stashOverlayPrevTab: "Alt+Left",
    stashOverlayCycleCurrency: "Alt+Up",
    stashOverlayNextSubTab: "Alt+Down",
    quickHideout: "F5",
    quickDnd: "F6",
  },
  hudOpacity: 92,
  hudEnabled: true,
  hudDevPreview: false,
  autoCopyOnPriceCheck: true,
  priceCheckAutoSelect: true,
  priceCheckBroadPercent: 5,
  whisperSoundEnabled: false,
  customWhisperRegexes: [],
  activeCampaignRouteId: "builtin:recommended",
  campaignAutoAdvance: true,
  obsEnabled: false,
  obsHost: "127.0.0.1",
  obsPort: 4455,
  obsCooldownSecs: 20,
  actTrackerHudMode: "auto",
  wealthHudMode: "auto",
  tradeWhispersHudMode: "auto",
  stashAutoDetectInTowns: false,
  chatMacrosEnabled: true,
  dndMessage: "",
  minimizeToTrayOnClose: true,
  gameLanguage: "auto",
  developerMode: false,
};

export const DEFAULT_HUD_LAYOUTS: HudWidgetLayout[] = [
  {
    widgetId: "session_profit",
    x: 68,
    y: 56,
    width: 296,
    height: null,
    visible: true,
    collapsed: false,
  },
  {
    widgetId: "act_tracker",
    x: 68,
    y: 196,
    width: 304,
    height: null,
    visible: true,
    collapsed: false,
  },
  {
    widgetId: "trade_whispers",
    x: 928,
    y: 56,
    width: 320,
    height: null,
    visible: true,
    collapsed: false,
  },
];

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export async function listenTauriEvent<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const { listen } = await import("@tauri-apps/api/event");
  const unlisten = await listen<T>(eventName, (event) => handler(event.payload));
  return unlisten;
}

export async function windowMinimize(): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke("window_minimize");
}

export async function windowToggleMaximize(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return tauriInvoke<boolean>("window_toggle_maximize");
}

export async function windowClose(): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke("window_close");
}

export async function loadSettings(): Promise<AppSettings> {
  if (isTauriRuntime()) {
    const raw = await tauriInvoke<AppSettings>("get_settings");
    return {
      ...DEFAULT_SETTINGS,
      ...raw,
      priceCheckBroadPercent: Math.min(
        50,
        Math.max(1, Math.round(raw?.priceCheckBroadPercent ?? DEFAULT_SETTINGS.priceCheckBroadPercent)),
      ),
      gameLanguage: normalizeGameLanguageSetting(raw?.gameLanguage),
      hotkeys: {
        ...DEFAULT_SETTINGS.hotkeys,
        ...(raw?.hotkeys ?? {}),
      },
    };
  }
  try {
    const raw = window.localStorage.getItem(SETTINGS_STORAGE_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    const parsed = JSON.parse(raw) as Partial<AppSettings>;
    return {
      ...DEFAULT_SETTINGS,
      ...parsed,
      priceCheckBroadPercent: Math.min(
        50,
        Math.max(1, Math.round(parsed.priceCheckBroadPercent ?? DEFAULT_SETTINGS.priceCheckBroadPercent)),
      ),
      gameLanguage: normalizeGameLanguageSetting(parsed.gameLanguage),
      hotkeys: {
        ...DEFAULT_SETTINGS.hotkeys,
        ...(parsed.hotkeys ?? {}),
      },
    };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

export async function persistSettings(settings: AppSettings): Promise<AppSettings> {
  const normalized: AppSettings = {
    ...settings,
    gameLanguage: normalizeGameLanguageSetting(settings.gameLanguage),
    hudOpacity: Math.min(100, Math.max(30, Math.round(settings.hudOpacity))),
    priceCheckBroadPercent: Math.min(
      50,
      Math.max(1, Math.round(settings.priceCheckBroadPercent ?? DEFAULT_SETTINGS.priceCheckBroadPercent)),
    ),
  };
  if (isTauriRuntime()) {
    return tauriInvoke<AppSettings>("save_settings", { settings: normalized });
  }
  window.localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(normalized));
  return normalized;
}

export async function loadHudLayouts(): Promise<HudWidgetLayout[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<HudWidgetLayout[]>("get_hud_layouts");
  }
  try {
    const raw = window.localStorage.getItem(LAYOUTS_STORAGE_KEY);
    if (!raw) return DEFAULT_HUD_LAYOUTS;
    const parsed = JSON.parse(raw) as HudWidgetLayout[];
    return Array.isArray(parsed) && parsed.length > 0 ? parsed : DEFAULT_HUD_LAYOUTS;
  } catch {
    return DEFAULT_HUD_LAYOUTS;
  }
}

export async function persistHudLayout(layout: HudWidgetLayout): Promise<HudWidgetLayout> {
  if (isTauriRuntime()) {
    return tauriInvoke<HudWidgetLayout>("save_hud_layout", { layout });
  }
  const current = await loadHudLayouts();
  const next = current.some((w) => w.widgetId === layout.widgetId)
    ? current.map((w) => (w.widgetId === layout.widgetId ? layout : w))
    : [...current, layout];
  window.localStorage.setItem(LAYOUTS_STORAGE_KEY, JSON.stringify(next));
  return layout;
}

export async function resetAllHudLayouts(): Promise<HudWidgetLayout[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<HudWidgetLayout[]>("reset_hud_layouts");
  }
  window.localStorage.setItem(LAYOUTS_STORAGE_KEY, JSON.stringify(DEFAULT_HUD_LAYOUTS));
  return DEFAULT_HUD_LAYOUTS;
}

export interface HudInteractiveRect {
  widgetId: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export async function setHudEditMode(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return enabled;
  return tauriInvoke<boolean>("set_hud_edit_mode", { enabled });
}

export async function setHudInteractiveRects(rects: HudInteractiveRect[]): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await tauriInvoke("hud_set_interactive_rects", { rects });
  } catch {
    // Non-fatal if HUD window is closing
  }
}

export async function setHudPointerDragging(dragging: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await tauriInvoke("hud_set_pointer_dragging", { dragging });
  } catch {
    // ignore
  }
}

export async function refocusGameWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await tauriInvoke("hud_refocus_game");
  } catch {
    // ignore
  }
}

export async function openPriceCheckDrawer(): Promise<PriceCheckAnchorPayload | null> {
  if (!isTauriRuntime()) return null;
  return tauriInvoke<PriceCheckAnchorPayload>("open_price_check_drawer");
}

export async function closePriceCheckDrawer(refocusGame = true): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke("close_price_check_drawer", { refocusGame });
}

export async function dismissOverlayToGame(sourceWindow: "main" | "hud"): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke("dismiss_overlay_to_game", { sourceWindow });
}

export async function fetchOverlayStatus(): Promise<OverlayStatus> {
  if (!isTauriRuntime()) {
    return {
      hudEditMode: false,
      priceCheckOpen: false,
      stashOverlayVisible: false,
      stashCalibrationMode: false,
      purchaseCaptureOpen: false,
      gameWindow: {
        detected: false,
        focused: false,
        minimized: false,
        bounds: null,
        windowTitle: null,
      },
    };
  }
  return tauriInvoke<OverlayStatus>("get_overlay_status");
}

export async function validateClientTxtPath(path: string): Promise<PathValidationResult> {
  const trimmed = path.trim();
  if (isTauriRuntime()) {
    return tauriInvoke<PathValidationResult>("validate_file_path", { path: trimmed });
  }
  const looksLikeClientTxt =
    trimmed.length > 0 && trimmed.toLowerCase().endsWith("client.txt");
  return {
    path: trimmed,
    exists: looksLikeClientTxt,
    isFile: looksLikeClientTxt,
  };
}

export async function autoDetectClientTxtPath(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return tauriInvoke<string | null>("detect_client_txt_path");
}

export async function pickClientTxtDialog(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const selected = await open({
    title: "Select Path of Exile 2 Client.txt",
    multiple: false,
    directory: false,
    filters: [{ name: "PoE 2 Log File", extensions: ["txt"] }],
  });
  return typeof selected === "string" ? selected : null;
}
