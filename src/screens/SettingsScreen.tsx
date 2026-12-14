import { useEffect, useState } from "react";
import {
  Activity,
  CheckCircle2,
  Database as DatabaseIcon,
  Download,
  ExternalLink,
  Eye,
  FolderSearch,
  KeyRound,
  Keyboard,
  LayoutTemplate,
  Loader2,
  Lock,
  Move,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldCheck,
  Sparkles,
  Trash2,
  Video,
  Wand2,
  AlertCircle,
} from "lucide-react";
import { OrnateFrame } from "@/components/ornaments/OrnateFrame";
import { TabDetectorDiagnosticsPanel } from "@/components/stash/TabDetectorDiagnosticsPanel";
import { GainBadge } from "@/components/ui/GainBadge";
import { SelectField } from "@/components/ui/SelectField";
import { sanitizeUserError } from "@/lib/errors";
import { clearAssetCache, fetchAssetCacheStats } from "@/lib/economy";
import { getTradeStaticStatus, syncTradeStaticData } from "@/lib/priceCheck";
import { testCustomWhisperRegex } from "@/lib/slice5";
import {
  autoDetectClientTxtPath,
  isTauriRuntime,
  pickClientTxtDialog,
  validateClientTxtPath,
} from "@/lib/tauri";
import { formatSyncTimestamp } from "@/lib/formatPrice";
import { useAppStore } from "@/store/useAppStore";
import { useAuthStore } from "@/store/useAuthStore";
import { useCampaignStore } from "@/store/useCampaignStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import { useMappingStore } from "@/store/useMappingStore";
import { useSlice6Store } from "@/store/useSlice6Store";
import { useStashStore } from "@/store/useStashStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";
import { useUpdaterStore } from "@/store/useUpdaterStore";
import { getOverlayScreenshotMode, setOverlayScreenshotMode } from "@/lib/updater";
import type {
  AssetCacheStats,
  HudVisibilityMode,
  PathValidationResult,
  RegexTestResult,
  TradeStaticStatus,
} from "@/types/app";

const FALLBACK_LEAGUE_OPTIONS = [
  "Forbidden Rites",
  "HC Forbidden Rites",
  "Standard",
  "Hardcore",
];

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 KB";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

const WIDGET_META: Record<string, { label: string; desc: string }> = {
  session_profit: {
    label: "Session Profit Mini-HUD",
    desc: "Compact timer, maps completed, and ex/hr readout",
  },
  act_tracker: {
    label: "Act Tracker Mini-HUD",
    desc: "Mirrors current zone steps from the Campaign Guide",
  },
  trade_whispers: {
    label: "Trade Whispers Overlay",
    desc: "Draggable & closeable floating trade chat whisper stack",
  },
};

export function SettingsScreen() {
  const settings = useAppStore((s) => s.settings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const overlayStatus = useAppStore((s) => s.overlayStatus);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const resetHudLayouts = useAppStore((s) => s.resetHudLayouts);
  const toggleHudEditMode = useAppStore((s) => s.toggleHudEditMode);
  const discoveredLeagues = useEconomyStore((s) => s.leagues);
  const loadHomeWatch = useEconomyStore((s) => s.loadHomeWatch);
  const stashSetup = useStashStore((s) => s.setup);
  const loadStashLeague = useStashStore((s) => s.loadLeague);
  const setOverlayDisplayOptions = useStashStore((s) => s.setOverlayDisplayOptions);

  const authStatus = useAuthStore((s) => s.status);
  const authLoading = useAuthStore((s) => s.loading);
  const authError = useAuthStore((s) => s.error);
  const openGggLogin = useAuthStore((s) => s.openLogin);
  const openGggInBrowser = useAuthStore((s) => s.openInDefaultBrowser);
  const connectManualSession = useAuthStore((s) => s.connectManualSession);
  const captureGggNow = useAuthStore((s) => s.captureNow);
  const verifyGgg = useAuthStore((s) => s.verify);
  const setAccountOverride = useAuthStore((s) => s.setAccountNameOverride);
  const disconnectGgg = useAuthStore((s) => s.disconnect);
  const clearAuthError = useAuthStore((s) => s.clearError);

  const [pathDraft, setPathDraft] = useState(settings.clientTxtPath);
  const [pathValidation, setPathValidation] = useState<PathValidationResult | null>(null);
  const [hotkeyDraft, setHotkeyDraft] = useState(settings.hotkeys);
  const [accountOverrideDraft, setAccountOverrideDraft] = useState(authStatus.accountNameOverride);
  const [showBrowserImport, setShowBrowserImport] = useState(false);
  const [manualAccountName, setManualAccountName] = useState("");
  const [manualPoesessid, setManualPoesessid] = useState("");
  const [manualCfClearance, setManualCfClearance] = useState("");
  const [cacheStats, setCacheStats] = useState<AssetCacheStats | null>(null);
  const [tradeStaticStatus, setTradeStaticStatus] = useState<TradeStaticStatus | null>(null);
  const [refreshingTradeData, setRefreshingTradeData] = useState(false);
  const [saveMessage, setSaveMessage] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [regexDraft, setRegexDraft] = useState("");
  const [regexSample, setRegexSample] = useState("");
  const [regexTestRes, setRegexTestRes] = useState<RegexTestResult | null>(null);
  const [detectorDiagnosticsOpen, setDetectorDiagnosticsOpen] = useState(false);
  const [dndDraft, setDndDraft] = useState(settings.dndMessage);
  const [screenshotMode, setScreenshotModeState] = useState(false);
  const updateInfo = useUpdaterStore((s) => s.info);
  const updateChecking = useUpdaterStore((s) => s.checking);
  const updateError = useUpdaterStore((s) => s.error);
  const checkForUpdates = useUpdaterStore((s) => s.checkForUpdates);
  const openUpdateModal = useUpdaterStore((s) => s.openModal);

  const obsStatus = useSlice6Store((s) => s.obsStatus);
  const obsTesting = useSlice6Store((s) => s.obsTesting);
  const obsLastTest = useSlice6Store((s) => s.obsLastTest);
  const hydrateObs = useSlice6Store((s) => s.hydrateObs);
  const saveObsSecret = useSlice6Store((s) => s.saveObsSecret);
  const clearObsSecret = useSlice6Store((s) => s.clearObsSecret);
  const runObsTest = useSlice6Store((s) => s.runObsTest);

  const [obsHostDraft, setObsHostDraft] = useState(settings.obsHost);
  const [obsPortDraft, setObsPortDraft] = useState(String(settings.obsPort));
  const [obsPasswordDraft, setObsPasswordDraft] = useState("");
  const [obsBusy, setObsBusy] = useState(false);

  const clientLogStatus = useMappingStore((s) => s.logStatus);
  const importingToday = useMappingStore((s) => s.importing);
  const refreshLogStatus = useMappingStore((s) => s.refreshLogStatus);
  const importTodayLog = useMappingStore((s) => s.importToday);

  const refreshCacheStats = () => {
    void fetchAssetCacheStats()
      .then((stats) => setCacheStats(stats))
      .catch(() => {});
  };

  useEffect(() => {
    void getOverlayScreenshotMode().then(setScreenshotModeState).catch(() => {});
    refreshCacheStats();
    void getTradeStaticStatus()
      .then((st) => setTradeStaticStatus(st))
      .catch(() => {});
    void refreshLogStatus();
    void hydrateObs({
      enabled: settings.obsEnabled,
      host: settings.obsHost,
      port: settings.obsPort,
      cooldownSecs: settings.obsCooldownSecs,
    });
  }, [refreshLogStatus, hydrateObs, settings.obsEnabled, settings.obsHost, settings.obsPort, settings.obsCooldownSecs]);

  useEffect(() => {
    setObsHostDraft(settings.obsHost);
  }, [settings.obsHost]);

  useEffect(() => {
    setObsPortDraft(String(settings.obsPort));
  }, [settings.obsPort]);

  const leagueOptions =
    discoveredLeagues.length > 0
      ? discoveredLeagues.map((l) => ({ value: l.name, label: l.displayName }))
      : FALLBACK_LEAGUE_OPTIONS.map((lg) => ({ value: lg, label: lg }));

  useEffect(() => {
    setPathDraft(settings.clientTxtPath);
  }, [settings.clientTxtPath]);

  useEffect(() => {
    setHotkeyDraft(settings.hotkeys);
  }, [settings.hotkeys]);

  useEffect(() => {
    setDndDraft(settings.dndMessage);
  }, [settings.dndMessage]);

  useEffect(() => {
    setAccountOverrideDraft(authStatus.accountNameOverride);
  }, [authStatus.accountNameOverride]);

  useEffect(() => {
    let active = true;
    void validateClientTxtPath(pathDraft).then((res) => {
      if (active) setPathValidation(res);
    });
    return () => {
      active = false;
    };
  }, [pathDraft]);

  const showToast = (msg: string) => {
    setSaveError(null);
    setSaveMessage(msg);
    setTimeout(() => setSaveMessage(null), 2400);
  };

  const handleBrowseClientTxt = async () => {
    const picked = await pickClientTxtDialog();
    if (picked) {
      setPathDraft(picked);
      await updateSettings({ clientTxtPath: picked });
      showToast("Client.txt path saved.");
    }
  };

  const handleAutoDetect = async () => {
    const found = await autoDetectClientTxtPath();
    if (found) {
      setPathDraft(found);
      await updateSettings({ clientTxtPath: found });
      showToast(`Detected Client.txt at ${found}`);
    } else {
      setSaveError("No default Steam/GGG Path of Exile 2 Client.txt found. Browse manually.");
    }
  };

  const handleSavePath = async () => {
    await updateSettings({ clientTxtPath: pathDraft.trim() });
    showToast("Client.txt path persisted.");
  };

  const handleSaveHotkeys = async () => {
    try {
      setSaveError(null);
      await updateSettings({ hotkeys: hotkeyDraft });
      showToast("Global hotkeys saved and re-registered.");
    } catch (err) {
      setSaveError(sanitizeUserError(err, "Failed to register hotkeys."));
    }
  };

  return (
    <div className="flex h-full flex-col gap-4 overflow-y-auto p-5">
      <OrnateFrame innerClassName="flex flex-wrap items-center justify-between gap-3 px-5 py-4">
        <div>
          <h1 className="font-display text-[25px] font-semibold leading-tight text-[#EDE5D5]">
            Settings
          </h1>
          <p className="mt-0.5 text-[12.5px] text-[#857C6E]">
            Configure Path of Exile 2 integration, overlay automation, hotkeys, and account access.
          </p>
        </div>

        <div className="flex items-center gap-2">
          {saveMessage && (
            <GainBadge variant="gain" className="gap-1.5 px-2.5 py-1">
              <CheckCircle2 className="h-3.5 w-3.5" />
              <span>{saveMessage}</span>
            </GainBadge>
          )}
          {saveError && (
            <GainBadge variant="loss" className="gap-1.5 px-2.5 py-1">
              <AlertCircle className="h-3.5 w-3.5" />
              <span>{saveError}</span>
            </GainBadge>
          )}
          {settings.developerMode && (
            <GainBadge variant="neutral" className="px-2.5 py-1">
              Developer Mode Active
            </GainBadge>
          )}
        </div>
      </OrnateFrame>

      <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-2">
        {/* Left Column: Game Log & League + Floating In-Game HUD */}
        <div className="flex flex-col gap-4">
        {/* 1. Path of Exile 2 Client.txt & League */}
        <section className="flex flex-col gap-4 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
          <div className="flex items-center justify-between border-b border-[#2A251F] pb-2.5">
            <div className="flex items-center gap-2">
              <FolderSearch className="h-4 w-4 text-[#A48B62]" />
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                Game Log &amp; League
              </h2>
            </div>
            {clientLogStatus?.watching ? (
              <GainBadge variant="gain">Watching Live</GainBadge>
            ) : pathValidation?.path ? (
              pathValidation.isFile ? (
                <GainBadge variant="gain">Verified File</GainBadge>
              ) : (
                <GainBadge variant="warn">Path Not Found</GainBadge>
              )
            ) : (
              <GainBadge variant="neutral">Not Configured</GainBadge>
            )}
          </div>

          <div className="flex flex-col gap-1.5">
            <label htmlFor="client-txt-input" className="text-[12px] font-medium text-[#C5BCB0]">
              Path of Exile 2 <code className="text-[#EDE5D5]">Client.txt</code> Location
            </label>
            <div className="flex gap-2">
              <input
                id="client-txt-input"
                type="text"
                value={pathDraft}
                onChange={(e) => setPathDraft(e.target.value)}
                placeholder="C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\logs\Client.txt"
                className="h-[36px] flex-1 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-3 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
              />
              <button
                type="button"
                onClick={() => void handleSavePath()}
                className="inline-flex h-[36px] items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/75 px-3 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4D4232]"
              >
                <Save className="h-3.5 w-3.5" />
                <span>Save</span>
              </button>
            </div>
            <div className="mt-1 flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => void handleBrowseClientTxt()}
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-1.5 text-[11.5px] text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5]"
              >
                <FolderSearch className="h-3.5 w-3.5 text-[#A48B62]" />
                <span>Browse File...</span>
              </button>
              <button
                type="button"
                onClick={() => void handleAutoDetect()}
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-1.5 text-[11.5px] text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5]"
              >
                <Wand2 className="h-3.5 w-3.5 text-[#A48B62]" />
                <span>Auto-Detect PoE 2</span>
              </button>
              <button
                type="button"
                disabled={importingToday || !isTauriRuntime()}
                onClick={() =>
                  void importTodayLog(settings.league).then((res) => {
                    if (res) {
                      void useCampaignStore.getState().hydrate(settings.campaignAutoAdvance);
                      void useTradeCompanionStore.getState().hydrate();
                      showToast(
                        `Imported ${res.todayDate}: ${res.mapRunsImported} maps, ${res.whispersImported} whispers.`,
                      );
                    }
                  })
                }
                title="Bounded reverse scan of today's Client.txt entries (silent replay)"
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#362F26] bg-[#1F1C18] px-3 py-1.5 text-[11.5px] text-[#EDE5D5] transition-colors hover:border-[#6E5D42] disabled:opacity-45"
              >
                <Download className="h-3.5 w-3.5 text-[#DFC38E]" />
                <span>{importingToday ? "Importing..." : "Import Today's Log"}</span>
              </button>
            </div>
          </div>

          {/* Client.txt Live Automation Toggles & Custom Trade Whisper Regexes */}
          <div className="flex flex-col gap-2.5 border-t border-[#2A251F] pt-3.5">
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <label className="flex cursor-pointer items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div>
                  <div className="text-[12px] font-medium text-[#EDE5D5]">
                    Campaign Auto-Advance
                  </div>
                  <div className="text-[10.5px] text-[#857C6E]">
                    Advance Act Guide &amp; HUD on zone entry
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={settings.campaignAutoAdvance}
                  onChange={(e) =>
                    void updateSettings({ campaignAutoAdvance: e.target.checked }).then(() =>
                      showToast(
                        e.target.checked
                          ? "Campaign auto-advance enabled."
                          : "Campaign auto-advance paused.",
                      ),
                    )
                  }
                  className="h-4 w-4 shrink-0 accent-[#8C7653]"
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div>
                  <div className="text-[12px] font-medium text-[#EDE5D5]">
                    Whisper Audio Chime
                  </div>
                  <div className="text-[10.5px] text-[#857C6E]">
                    Muted by default · subtle chime on @From
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={settings.whisperSoundEnabled}
                  onChange={(e) =>
                    void updateSettings({ whisperSoundEnabled: e.target.checked }).then(() =>
                      showToast(
                        e.target.checked
                          ? "Incoming trade whisper chime enabled."
                          : "Trade whisper chime muted.",
                      ),
                    )
                  }
                  className="h-4 w-4 shrink-0 accent-[#8C7653]"
                />
              </label>
            </div>

            {settings.developerMode && (
            <div className="rounded-[3px] border border-[#2A251F] bg-[#12100E] p-3">
              <div className="flex items-center justify-between">
                <span className="text-[12px] font-medium text-[#EDE5D5]">
                  Custom Trade Whisper Regexes (Optional)
                </span>
                <span className="text-[10.5px] text-[#857C6E] tabular-nums">
                  {settings.customWhisperRegexes.length} active
                </span>
              </div>
              <p className="mt-0.5 text-[10.5px] text-[#857C6E]">
                Built-in English PoE 2 trade &amp; bulk templates are active automatically. Add
                custom regex patterns (named groups:{" "}
                <code className="text-[#C5BCB0]">item</code>,{" "}
                <code className="text-[#C5BCB0]">price</code>,{" "}
                <code className="text-[#C5BCB0]">currency</code>) for localized clients.
              </p>

              <div className="mt-2 flex flex-wrap gap-1.5">
                <input
                  type="text"
                  value={regexDraft}
                  onChange={(e) => {
                    setRegexDraft(e.target.value);
                    setRegexTestRes(null);
                  }}
                  placeholder={String.raw`e.g. (?i)WTB (?P<item>.+) for (?P<price>\d+) (?P<currency>\w+)`}
                  className="h-[30px] flex-1 min-w-[200px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                />
                <button
                  type="button"
                  onClick={() =>
                    void testCustomWhisperRegex(regexDraft, regexSample).then(setRegexTestRes)
                  }
                  className="h-[30px] rounded-[3px] border border-[#362F26] bg-[#1F1C18] px-2.5 text-[11px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                >
                  Test
                </button>
                <button
                  type="button"
                  disabled={!regexDraft.trim()}
                  onClick={async () => {
                    const check = await testCustomWhisperRegex(regexDraft);
                    setRegexTestRes(check);
                    if (!check.valid) return;
                    const next = Array.from(
                      new Set([...settings.customWhisperRegexes, regexDraft.trim()]),
                    );
                    await updateSettings({ customWhisperRegexes: next });
                    setRegexDraft("");
                    setRegexSample("");
                    setRegexTestRes(null);
                    showToast("Added custom trade whisper regex.");
                  }}
                  className="inline-flex h-[30px] items-center gap-1 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/80 px-2.5 text-[11px] font-medium text-[#EDE5D5] hover:bg-[#4D4232] disabled:opacity-45"
                >
                  <Plus className="h-3 w-3" />
                  <span>Add</span>
                </button>
              </div>

              {regexDraft.trim() && (
                <input
                  type="text"
                  value={regexSample}
                  onChange={(e) => setRegexSample(e.target.value)}
                  placeholder="Optional sample whisper body to test against..."
                  className="mt-1.5 h-[28px] w-full rounded-[3px] border border-[#2A251F] bg-[#0D0C0A] px-2.5 text-[11px] text-[#C5BCB0] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                />
              )}

              {regexTestRes && (
                <div
                  className={`mt-1.5 text-[11px] ${
                    !regexTestRes.valid
                      ? "text-[#E05A5A]"
                      : regexSample.trim()
                        ? regexTestRes.matched
                          ? "text-[#74DF84]"
                          : "text-[#D99B38]"
                        : "text-[#74DF84]"
                  }`}
                >
                  {!regexTestRes.valid
                    ? regexTestRes.error
                    : regexSample.trim()
                      ? regexTestRes.matched
                        ? "Valid regex — matched sample message!"
                        : "Valid regex — did not match sample message."
                      : "Valid regex syntax."}
                </div>
              )}

              {settings.customWhisperRegexes.length > 0 && (
                <div className="mt-2 flex flex-col gap-1">
                  {settings.customWhisperRegexes.map((pat) => (
                    <div
                      key={pat}
                      className="flex items-center justify-between gap-2 rounded-[2px] border border-[#24201B] bg-[#181512] px-2 py-1"
                    >
                      <code className="truncate font-mono text-[10.5px] text-[#C5BCB0]">
                        {pat}
                      </code>
                      <button
                        type="button"
                        aria-label="Remove custom regex"
                        onClick={() =>
                          void updateSettings({
                            customWhisperRegexes: settings.customWhisperRegexes.filter(
                              (p) => p !== pat,
                            ),
                          })
                        }
                        className="rounded p-0.5 text-[#857C6E] hover:text-[#E05A5A]"
                      >
                        <Trash2 className="h-3 w-3" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
            )}
          </div>

          <div className="flex flex-col gap-1.5 border-t border-[#2A251F] pt-3.5">
            <label htmlFor="league-select" className="text-[12px] font-medium text-[#C5BCB0]">
              Active League
            </label>
            <SelectField
              id="league-select"
              ariaLabel="Active League"
              value={settings.league}
              onChange={(val) => {
                void updateSettings({ league: val }).then(() => {
                  void loadHomeWatch(val, false);
                  void loadStashLeague(val);
                  showToast(`Switched league to ${val}.`);
                });
              }}
              wrapperClassName="w-full"
              buttonClassName="h-[36px]"
              options={leagueOptions}
            />
            <p className="text-[11.5px] text-[#857C6E]">
              Synchronizes immediately with the Top Bar, Economy, Stash Tracker, and Query Builder.
            </p>
          </div>
        </section>

        {/* 3. Floating HUD Overlay & Widget Layouts */}
        <section className="flex flex-col gap-4 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
          <div className="flex items-center justify-between border-b border-[#2A251F] pb-2.5">
            <div className="flex items-center gap-2">
              <LayoutTemplate className="h-4 w-4 text-[#A48B62]" />
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                Floating In-Game HUD
              </h2>
            </div>

            <button
              type="button"
              onClick={() =>
                void resetHudLayouts().then(() =>
                  showToast("HUD widget positions reset to defaults."),
                )
              }
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[11.5px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
            >
              <RotateCcw className="h-3 w-3" />
              <span>Reset Positions</span>
            </button>
          </div>

          {/* Master HUD Toggle + Minimize to Tray */}
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <label className="flex cursor-pointer items-center justify-between rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2.5">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">Enable HUD Overlay</div>
                <div className="text-[11px] text-[#857C6E]">Click-through overlay pinned to PoE 2</div>
              </div>
              <input
                type="checkbox"
                checked={settings.hudEnabled}
                onChange={(e) => void updateSettings({ hudEnabled: e.target.checked })}
                className="h-4 w-4 accent-[#8C7653]"
              />
            </label>

            <label className="flex cursor-pointer items-center justify-between rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2.5">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">Minimize to System Tray</div>
                <div className="text-[11px] text-[#857C6E]">
                  Clicking X keeps overlays running in tray
                </div>
              </div>
              <input
                type="checkbox"
                checked={settings.minimizeToTrayOnClose}
                onChange={(e) =>
                  void updateSettings({ minimizeToTrayOnClose: e.target.checked }).then(() =>
                    showToast(
                      e.target.checked
                        ? "Closing the window will minimize to the system tray."
                        : "Closing the window will exit ExileVault II.",
                    ),
                  )
                }
                className="h-4 w-4 accent-[#8C7653]"
              />
            </label>
          </div>

          {/* Smart Campaign, Endgame & Trade HUD Visibility */}
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
            <div className="flex flex-col gap-1 rounded-[3px] border border-[#2A251F] bg-[#12100E] px-3 py-2">
              <span className="text-[11.5px] font-medium text-[#C5BCB0]">Act Tracker HUD</span>
              <SelectField
                ariaLabel="Act Tracker HUD visibility mode"
                value={settings.actTrackerHudMode}
                onChange={(val) =>
                  void updateSettings({ actTrackerHudMode: val as HudVisibilityMode })
                }
                wrapperClassName="w-full"
                buttonClassName="h-[30px]"
                options={[
                  { value: "auto", label: "Auto (Hide in Endgame)" },
                  { value: "always", label: "Always Show" },
                  { value: "hidden", label: "Hidden" },
                ]}
              />
            </div>

            <div className="flex flex-col gap-1 rounded-[3px] border border-[#2A251F] bg-[#12100E] px-3 py-2">
              <span className="text-[11.5px] font-medium text-[#C5BCB0]">
                Wealth Tracker (curr/h) HUD
              </span>
              <SelectField
                ariaLabel="Wealth Tracker HUD visibility mode"
                value={settings.wealthHudMode}
                onChange={(val) =>
                  void updateSettings({ wealthHudMode: val as HudVisibilityMode })
                }
                wrapperClassName="w-full"
                buttonClassName="h-[30px]"
                options={[
                  { value: "auto", label: "Auto (Endgame Only)" },
                  { value: "always", label: "Always Show" },
                  { value: "hidden", label: "Hidden" },
                ]}
              />
            </div>

            <div className="flex flex-col gap-1 rounded-[3px] border border-[#2A251F] bg-[#12100E] px-3 py-2">
              <span className="text-[11.5px] font-medium text-[#C5BCB0]">Trade Whispers HUD</span>
              <SelectField
                ariaLabel="Trade Whispers HUD visibility mode"
                value={settings.tradeWhispersHudMode}
                onChange={(val) =>
                  void updateSettings({ tradeWhispersHudMode: val as HudVisibilityMode })
                }
                wrapperClassName="w-full"
                buttonClassName="h-[30px]"
                options={[
                  { value: "auto", label: "Auto (On Trade Whisper)" },
                  { value: "always", label: "Always Show" },
                  { value: "hidden", label: "Hidden" },
                ]}
              />
            </div>
          </div>

          <div className="flex flex-col gap-2 rounded-[3px] border border-[#3B3328] bg-[#1A1714] px-3 py-2.5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-1.5 text-[12.5px] font-medium text-[#EDE5D5]">
                  <Wand2 className="h-3.5 w-3.5 text-[#DFC38E]" />
                  <span>Stash Value Overlay Mode</span>
                  <GainBadge variant={stashSetup.stashAutoDetect ? "gain" : "neutral"}>
                    {stashSetup.stashAutoDetect ? "Auto-detect in Hideout" : "Manual Hotkey Only"}
                  </GainBadge>
                </div>
                <div className="mt-0.5 text-[11px] text-[#857C6E]">
                  {stashSetup.stashAutoDetect
                    ? "Automatically opens only when a static PoE 2 specialty stash panel is detected in Hideout, and hides when closed or while mapping."
                    : `Zero passive screen checks — toggle manually with ${settings.hotkeys.toggleStashOverlay} and cycle tabs with ${settings.hotkeys.stashOverlayPrevTab} / ${settings.hotkeys.stashOverlayNextTab}.`}
                </div>
              </div>
              <SelectField
                ariaLabel="Stash Value Overlay Mode"
                value={stashSetup.stashAutoDetect ? "auto" : "manual"}
                onChange={(val) => {
                  const auto = val === "auto";
                  void setOverlayDisplayOptions(settings.league, {
                    autoDetect: auto,
                  }).then(() =>
                    showToast(
                      auto
                        ? "Stash overlay set to Auto-detect in Hideout."
                        : `Stash overlay set to Manual Hotkey Only (${settings.hotkeys.toggleStashOverlay}).`,
                    ),
                  );
                }}
                wrapperClassName="w-[196px] shrink-0"
                options={[
                  { value: "auto", label: "Auto-detect in Hideout" },
                  { value: "manual", label: "Manual Hotkey Only" },
                ]}
              />
            </div>

            <label className="flex cursor-pointer items-center justify-between gap-2 border-t border-[#2A251F]/80 pt-2 text-[11.5px] text-[#C5BCB0]">
              <div>
                <div>Allow Screenshots of Stash Overlay</div>
                <div className="text-[10.5px] text-[#857C6E]">
                  Price Check &amp; other HUDs are always capturable; enable this to screenshot the Stash Slot Overlay in Hideout
                </div>
              </div>
              <input
                type="checkbox"
                checked={screenshotMode}
                onChange={(e) => {
                  const next = e.target.checked;
                  void setOverlayScreenshotMode(next).then((applied) => {
                    setScreenshotModeState(applied);
                    showToast(
                      applied
                        ? "Overlay Screenshot Mode ON — Win+Shift+S / OBS can capture Stash Overlay."
                        : "Overlay Screenshot Mode OFF — Stash Auto-Sync protection restored.",
                    );
                  });
                }}
                className="h-3.5 w-3.5 shrink-0 accent-[#8C7653]"
              />
            </label>

            <label className="flex cursor-pointer items-center justify-between gap-2 border-t border-[#2A251F]/80 pt-2 text-[11.5px] text-[#C5BCB0]">
              <span>Also allow Stash Auto-Sync in Towns (Hideout only by default)</span>
              <input
                type="checkbox"
                checked={settings.stashAutoDetectInTowns}
                onChange={(e) =>
                  void updateSettings({ stashAutoDetectInTowns: e.target.checked }).then(() =>
                    showToast(
                      e.target.checked
                        ? "Stash Auto-Sync enabled in Hideout & Towns."
                        : "Stash Auto-Sync restricted to Hideout only.",
                    ),
                  )
                }
                className="h-3.5 w-3.5 shrink-0 accent-[#8C7653]"
              />
            </label>

            {settings.developerMode && (
              <div className="flex items-center justify-between border-t border-[#2A251F]/80 pt-2">
                <span className="text-[10.5px] text-[#857C6E]">
                  Developer live tab detector diagnostics
                </span>
                <button
                  type="button"
                  onClick={() => setDetectorDiagnosticsOpen((v) => !v)}
                  className={`inline-flex shrink-0 items-center gap-1.5 rounded-[3px] border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                    detectorDiagnosticsOpen
                      ? "border-[#D99B38] bg-[#241A10] text-[#D99B38]"
                      : "border-[#3B3328] bg-[#110F0D] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                  }`}
                >
                  <Activity className="h-3 w-3" />
                  <span>{detectorDiagnosticsOpen ? "Hide Diagnostics" : "Live Diagnostics"}</span>
                </button>
              </div>
            )}

            {settings.developerMode && detectorDiagnosticsOpen && (
              <div className="pt-1">
                <TabDetectorDiagnosticsPanel
                  league={settings.league}
                  onClose={() => setDetectorDiagnosticsOpen(false)}
                  onFingerprintChanged={(_tabs, msg) => showToast(msg)}
                  onCalibrationUpdated={(res) =>
                    showToast(
                      `Auto-Calibrated canonical stash pane on ${res.matchedTabName} (${Math.round(
                        res.similarity * 100,
                      )}%).`,
                    )
                  }
                />
              </div>
            )}
          </div>

          {/* Opacity Slider */}
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between text-[12px]">
              <span className="font-medium text-[#C5BCB0]">HUD Background Opacity</span>
              <span className="font-semibold text-[#EDE5D5] tabular-nums">
                {settings.hudOpacity}%
              </span>
            </div>
            <input
              type="range"
              min={30}
              max={100}
              value={settings.hudOpacity}
              onChange={(e) =>
                void updateSettings({ hudOpacity: Number(e.target.value) })
              }
              className="ev-slider w-full"
            />
          </div>

          {/* Individual Widget Toggles & Saved Coords */}
          <div className="flex flex-col gap-2">
            {hudLayouts.map((widget) => {
              const meta = WIDGET_META[widget.widgetId] ?? {
                label: widget.widgetId,
                desc: "Floating HUD widget",
              };
              return (
                <div
                  key={widget.widgetId}
                  className="flex items-center justify-between rounded-[3px] border border-[#2A251F] bg-[#12100E] px-3 py-2"
                >
                  <div>
                    <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                      {meta.label}
                    </div>
                    <div className="text-[11px] text-[#857C6E]">
                      {meta.desc} ·{" "}
                      <span className="tabular-nums text-[#A48B62]">
                        ({Math.round(widget.x)}, {Math.round(widget.y)})
                      </span>
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    checked={widget.visible}
                    onChange={(e) =>
                      void updateHudLayout({ ...widget, visible: e.target.checked })
                    }
                    className="h-4 w-4 accent-[#8C7653]"
                  />
                </div>
              );
            })}
          </div>

          <button
            type="button"
            onClick={() => void toggleHudEditMode()}
            className={`inline-flex items-center justify-center gap-2 rounded-[3px] border px-3.5 py-2 text-[12.5px] font-medium transition-colors ${
              overlayStatus.hudEditMode
                ? "border-[#D99B38] bg-[#241A10] text-[#D99B38]"
                : "border-[#6E5D42] bg-[#3E362A]/65 text-[#EDE5D5] hover:bg-[#4B4030]"
            }`}
          >
            <Move className="h-3.5 w-3.5" />
            <span>
              {overlayStatus.hudEditMode
                ? `Exit HUD Edit Mode (${settings.hotkeys.toggleHudEdit} / Esc)`
                : `Enter HUD Edit / Drag Mode (${settings.hotkeys.toggleHudEdit})`}
            </span>
          </button>
        </section>
        </div>

        {/* Right Column: Global Overlay Hotkeys + Account & Integrations */}
        <div className="flex flex-col gap-4">
        {/* 2. Global Hotkeys */}
        <section className="flex flex-col gap-3.5 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
          <div className="flex items-center justify-between border-b border-[#2A251F] pb-2.5">
            <div className="flex items-center gap-2">
              <Keyboard className="h-4 w-4 text-[#A48B62]" />
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                Global Overlay Hotkeys
              </h2>
            </div>
            <button
              type="button"
              onClick={() => void handleSaveHotkeys()}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/75 px-3 py-1 text-[11.5px] font-medium text-[#EDE5D5] hover:bg-[#4D4232]"
            >
              <Save className="h-3.5 w-3.5" />
              <span>Apply Hotkeys</span>
            </button>
          </div>

          <div className="flex flex-col gap-2.5">
            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                  Toggle Main Window Overlay
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Show or hide ExileVault II over Path of Exile 2
                </div>
              </div>
              <input
                aria-label="Toggle Main Window hotkey"
                type="text"
                value={hotkeyDraft.toggleMain}
                onChange={(e) =>
                  setHotkeyDraft((h) => ({ ...h, toggleMain: e.target.value }))
                }
                className="h-[30px] w-[128px] rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2.5 text-center font-mono text-[12px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              />
            </div>

            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                  Toggle HUD Edit / Drag Mode
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Unlocks click-through so floating HUD widgets can be repositioned
                </div>
              </div>
              <input
                aria-label="Toggle HUD Edit Mode hotkey"
                type="text"
                value={hotkeyDraft.toggleHudEdit}
                onChange={(e) =>
                  setHotkeyDraft((h) => ({ ...h, toggleHudEdit: e.target.value }))
                }
                className="h-[30px] w-[128px] rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2.5 text-center font-mono text-[12px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              />
            </div>

            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                  Open Price Check Drawer (Cursor-Anchored HUD)
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Opens directly inside the transparent HUD near your cursor
                </div>
              </div>
              <input
                aria-label="Price Check Drawer hotkey"
                type="text"
                value={hotkeyDraft.priceCheck}
                onChange={(e) =>
                  setHotkeyDraft((h) => ({ ...h, priceCheck: e.target.value }))
                }
                className="h-[30px] w-[128px] rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2.5 text-center font-mono text-[12px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              />
            </div>

            <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[3px] border border-[#3B3328] bg-[#1A1714] px-3 py-2">
              <div>
                <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#EDE5D5]">
                  <span>Auto-copy hovered item on Ctrl+D</span>
                  <GainBadge variant={settings.autoCopyOnPriceCheck ? "gain" : "neutral"}>
                    {settings.autoCopyOnPriceCheck ? "Enabled" : "Manual Copy"}
                  </GainBadge>
                </div>
                <div className="mt-0.5 text-[10.5px] text-[#857C6E]">
                  Sends a single client-side Ctrl+Alt+C copy when PoE 2 is focused (0 server actions);
                  disable to read your existing clipboard only
                </div>
              </div>
              <input
                aria-label="Auto-copy hovered item on Ctrl+D"
                type="checkbox"
                checked={settings.autoCopyOnPriceCheck}
                onChange={(e) =>
                  void updateSettings({ autoCopyOnPriceCheck: e.target.checked }).then(() =>
                    showToast(
                      e.target.checked
                        ? "Auto-copy on Ctrl+D enabled."
                        : "Auto-copy disabled (press Ctrl+C / Ctrl+Alt+C before Ctrl+D).",
                    ),
                  )
                }
                className="h-4 w-4 shrink-0 accent-[#8C7653]"
              />
            </label>

            <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[3px] border border-[#3B3328] bg-[#1A1714] px-3 py-2">
              <div>
                <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#EDE5D5]">
                  <Sparkles className="h-3.5 w-3.5 text-[#DFC38E]" />
                  <span>Smart Value auto-select modifiers on Ctrl+D</span>
                  <GainBadge variant={settings.priceCheckAutoSelect ? "gain" : "neutral"}>
                    {settings.priceCheckAutoSelect ? "Smart Value" : "Manual"}
                  </GainBadge>
                </div>
                <div className="mt-0.5 text-[10.5px] text-[#857C6E]">
                  Automatically scores &amp; checks the top 2–4 slot-aware PoE 2 value modifiers
                  with −10% relaxed floors so first-look trade queries return real comps
                </div>
              </div>
              <input
                aria-label="Smart Value auto-select modifiers on Ctrl+D"
                type="checkbox"
                checked={settings.priceCheckAutoSelect}
                onChange={(e) =>
                  void updateSettings({ priceCheckAutoSelect: e.target.checked }).then(() =>
                    showToast(
                      e.target.checked
                        ? "Smart Value modifier auto-selection enabled."
                        : "Smart Value auto-selection disabled (manual modifier selection).",
                    ),
                  )
                }
                className="h-4 w-4 shrink-0 accent-[#8C7653]"
              />
            </label>

            {/* PoE 2 Live Trade Data Cache Refresh */}
            <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-[3px] border border-[#3B3328] bg-[#1A1714] px-3 py-2">
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#EDE5D5]">
                  <span>Path of Exile 2 Trade Data</span>
                  <GainBadge
                    variant={tradeStaticStatus?.statsLoaded ? "gain" : "warn"}
                  >
                    {tradeStaticStatus?.statsLoaded
                      ? `${tradeStaticStatus.statCount.toLocaleString()} Modifiers`
                      : "Not Synced"}
                  </GainBadge>
                </div>
                <div className="mt-0.5 text-[10.5px] text-[#857C6E]">
                  {tradeStaticStatus?.statsFetchedAt
                    ? `${tradeStaticStatus.baseTypeCount.toLocaleString()} item bases · Updated ${formatSyncTimestamp(tradeStaticStatus.statsFetchedAt)}`
                    : "Pulls official PoE 2 modifier and item definitions for Price Check"}
                </div>
              </div>
              <button
                type="button"
                disabled={refreshingTradeData}
                onClick={() => {
                  setRefreshingTradeData(true);
                  void syncTradeStaticData(true)
                    .then((st) => {
                      setTradeStaticStatus(st);
                      showToast(
                        `Refreshed Trade Data (${st.statCount.toLocaleString()} modifiers, ${st.baseTypeCount.toLocaleString()} bases).`,
                      );
                    })
                    .catch((err) => {
                      setSaveError(
                        sanitizeUserError(err, "Could not refresh Trade Data right now."),
                      );
                    })
                    .finally(() => setRefreshingTradeData(false));
                }}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/75 px-2.5 py-1 text-[11px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4D4232] disabled:opacity-50"
              >
                <RefreshCw
                  className={`h-3 w-3 text-[#DFC38E] ${refreshingTradeData ? "animate-spin" : ""}`}
                />
                <span>{refreshingTradeData ? "Refreshing..." : "Refresh Trade Data"}</span>
              </button>
            </div>

            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                  Quick Purchase Capture (Merchant Ledger)
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Copy a bought item (Ctrl+C), press hotkey to confirm price paid in 1 second
                </div>
              </div>
              <input
                aria-label="Quick Purchase Capture hotkey"
                type="text"
                value={hotkeyDraft.purchaseCapture}
                onChange={(e) =>
                  setHotkeyDraft((h) => ({ ...h, purchaseCapture: e.target.value }))
                }
                className="h-[30px] w-[128px] rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2.5 text-center font-mono text-[12px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              />
            </div>

            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                  Clipboard Stash Scan (Private Tabs)
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Catalogs the copied PoE 2 item into your local Stash Tracker snapshot
                </div>
              </div>
              <input
                aria-label="Clipboard Stash Scan hotkey"
                type="text"
                value={hotkeyDraft.stashClipboardScan}
                onChange={(e) =>
                  setHotkeyDraft((h) => ({ ...h, stashClipboardScan: e.target.value }))
                }
                className="h-[30px] w-[128px] rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2.5 text-center font-mono text-[12px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              />
            </div>

            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#EDE5D5]">
                  Toggle In-Game Stash Value Overlay
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Shows click-through per-slot value badges over your PoE 2 stash pane
                </div>
              </div>
              <input
                aria-label="Toggle Stash Value Overlay hotkey"
                type="text"
                value={hotkeyDraft.toggleStashOverlay}
                onChange={(e) =>
                  setHotkeyDraft((h) => ({ ...h, toggleStashOverlay: e.target.value }))
                }
                className="h-[30px] w-[128px] rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2.5 text-center font-mono text-[12px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="min-w-0">
                  <div className="truncate text-[12px] font-medium text-[#EDE5D5]">
                    Next Overlay Tab
                  </div>
                  <div className="truncate text-[10.5px] text-[#857C6E]">
                    Manual cycle forward
                  </div>
                </div>
                <input
                  aria-label="Next Overlay Tab hotkey"
                  type="text"
                  value={hotkeyDraft.stashOverlayNextTab}
                  onChange={(e) =>
                    setHotkeyDraft((h) => ({ ...h, stashOverlayNextTab: e.target.value }))
                  }
                  className="h-[28px] w-[96px] shrink-0 rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2 text-center font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
                />
              </div>

              <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="min-w-0">
                  <div className="truncate text-[12px] font-medium text-[#EDE5D5]">
                    Previous Overlay Tab
                  </div>
                  <div className="truncate text-[10.5px] text-[#857C6E]">
                    Manual cycle back
                  </div>
                </div>
                <input
                  aria-label="Previous Overlay Tab hotkey"
                  type="text"
                  value={hotkeyDraft.stashOverlayPrevTab}
                  onChange={(e) =>
                    setHotkeyDraft((h) => ({ ...h, stashOverlayPrevTab: e.target.value }))
                  }
                  className="h-[28px] w-[96px] shrink-0 rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2 text-center font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
                />
              </div>

              <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="min-w-0">
                  <div className="truncate text-[12px] font-medium text-[#EDE5D5]">
                    Cycle Currency Mode
                  </div>
                  <div className="truncate text-[10.5px] text-[#857C6E]">
                    Auto / Divine / Exalt
                  </div>
                </div>
                <input
                  aria-label="Cycle Overlay Currency hotkey"
                  type="text"
                  value={hotkeyDraft.stashOverlayCycleCurrency}
                  onChange={(e) =>
                    setHotkeyDraft((h) => ({
                      ...h,
                      stashOverlayCycleCurrency: e.target.value,
                    }))
                  }
                  className="h-[28px] w-[96px] shrink-0 rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2 text-center font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
                />
              </div>

              <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="min-w-0">
                  <div className="truncate text-[12px] font-medium text-[#EDE5D5]">
                    Cycle Sub-Tab
                  </div>
                  <div className="truncate text-[10.5px] text-[#857C6E]">
                    Socketables Runes / Cores
                  </div>
                </div>
                <input
                  aria-label="Cycle Overlay Sub-Tab hotkey"
                  type="text"
                  value={hotkeyDraft.stashOverlayNextSubTab}
                  onChange={(e) =>
                    setHotkeyDraft((h) => ({
                      ...h,
                      stashOverlayNextSubTab: e.target.value,
                    }))
                  }
                  className="h-[28px] w-[96px] shrink-0 rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2 text-center font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
                />
              </div>
            </div>

            {/* In-Game Quick Chat Shortcuts (F5 /hideout & F6 /dnd — Active ONLY when PoE 2 is focused) */}
            <div className="flex flex-col gap-2 rounded-[3px] border border-[#3B3328] bg-[#1A1714] p-3">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <div className="text-[12px] font-semibold text-[#EDE5D5]">
                    In-Game Quick Shortcuts (PoE 2 Focused Only)
                  </div>
                  <div className="text-[10.5px] text-[#857C6E]">
                    Automatically disabled outside PoE 2 so F5 never blocks browser refresh
                  </div>
                </div>
                <input
                  aria-label="Enable F5 Hideout and F6 DND shortcuts"
                  type="checkbox"
                  checked={settings.chatMacrosEnabled}
                  onChange={(e) =>
                    void updateSettings({ chatMacrosEnabled: e.target.checked }).then(() =>
                      showToast(
                        e.target.checked
                          ? "F5 Hideout & F6 DND shortcuts enabled."
                          : "In-game chat shortcuts disabled.",
                      ),
                    )
                  }
                  className="h-4 w-4 shrink-0 accent-[#8C7653]"
                />
              </div>

              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#12100E] px-2.5 py-1.5">
                  <div className="min-w-0">
                    <div className="truncate text-[11.5px] font-medium text-[#EDE5D5]">
                      Return to Hideout
                    </div>
                    <div className="truncate text-[10px] text-[#857C6E]">Sends /hideout</div>
                  </div>
                  <input
                    aria-label="Return to Hideout hotkey"
                    type="text"
                    value={hotkeyDraft.quickHideout}
                    onChange={(e) =>
                      setHotkeyDraft((h) => ({ ...h, quickHideout: e.target.value }))
                    }
                    className="h-[26px] w-[76px] shrink-0 rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2 text-center font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
                  />
                </div>

                <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2A251F] bg-[#12100E] px-2.5 py-1.5">
                  <div className="min-w-0">
                    <div className="truncate text-[11.5px] font-medium text-[#EDE5D5]">
                      Do Not Disturb
                    </div>
                    <div className="truncate text-[10px] text-[#857C6E]">Toggles /dnd</div>
                  </div>
                  <input
                    aria-label="Toggle Do Not Disturb hotkey"
                    type="text"
                    value={hotkeyDraft.quickDnd}
                    onChange={(e) =>
                      setHotkeyDraft((h) => ({ ...h, quickDnd: e.target.value }))
                    }
                    className="h-[26px] w-[76px] shrink-0 rounded-[3px] border border-[#4A4033] bg-[#110F0D] px-2 text-center font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#8C7653] focus:outline-none"
                  />
                </div>
              </div>

              <div className="flex items-center gap-2">
                <input
                  aria-label="Custom DND message"
                  type="text"
                  value={dndDraft}
                  onChange={(e) => setDndDraft(e.target.value)}
                  onBlur={() => {
                    if (dndDraft.trim() !== settings.dndMessage) {
                      void updateSettings({ dndMessage: dndDraft.trim() }).then(() =>
                        showToast("Saved DND message."),
                      );
                    }
                  }}
                  placeholder="Optional custom /dnd message (leave blank for plain /dnd)"
                  className="h-[28px] flex-1 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[11px] text-[#EDE5D5] placeholder-[#6E665A] focus:border-[#6E5D42] focus:outline-none"
                />
              </div>
            </div>

            <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#2A251F]/80 bg-[#12100E] px-3 py-2">
              <div>
                <div className="text-[12.5px] font-medium text-[#C5BCB0]">
                  Dismiss Overlay &amp; Restore Click-Through
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Closes interactive overlays and returns focus to PoE 2
                </div>
              </div>
              <span className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-1 font-mono text-[11.5px] text-[#A48B62]">
                Esc (Safe)
              </span>
            </div>
          </div>
        </section>

        {/* 4. GGG Account & Integrations (Honest Preview Slots) */}
        <section className="flex flex-col gap-3.5 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
          <div className="flex items-center gap-2 border-b border-[#2A251F] pb-2.5">
            <ShieldCheck className="h-4 w-4 text-[#A48B62]" />
            <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
              Account &amp; Integrations
            </h2>
          </div>

          <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] p-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-[13px] font-medium text-[#EDE5D5]">
                <KeyRound className="h-4 w-4 text-[#A48B62]" />
                <span>Grinding Gear Games Account</span>
              </div>
              {authStatus.connected ? (
                <GainBadge variant="gain">Connected</GainBadge>
              ) : authStatus.loginWindowOpen ? (
                <GainBadge variant="warn">Login Window Open</GainBadge>
              ) : (
                <GainBadge variant="neutral">Disconnected</GainBadge>
              )}
            </div>

            <p className="mt-1.5 text-[12px] leading-relaxed text-[#857C6E]">
              Sign in via the built-in login window or your default browser on{" "}
              <code className="text-[#C5BCB0]">pathofexile.com/login</code>. Session cookies
              (<code className="text-[#C5BCB0]">POESESSID</code>) are stored encrypted on this device
              and never written in plaintext.
            </p>

            {authStatus.connected && (
              <div className="mt-3 flex flex-col gap-2.5 rounded-[3px] border border-[#2A251F] bg-[#141210] p-3">
                <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                  <div>
                    <span className="text-[#857C6E]">Active Account: </span>
                    <strong className="text-[#EDE5D5]">{authStatus.accountName}</strong>
                  </div>
                  <div className="flex items-center gap-2 text-[11px] text-[#857C6E] tabular-nums">
                    <span>
                      CF Cookie: {authStatus.hasCfClearance ? "Captured" : "Not needed"}
                    </span>
                    {authStatus.lastVerifiedAt && (
                      <span>· Verified {formatSyncTimestamp(authStatus.lastVerifiedAt)}</span>
                    )}
                  </div>
                </div>

                {/* Optional Account#Discriminator override for Trade API exact matching */}
                <div className="flex flex-wrap items-center gap-2">
                  <input
                    type="text"
                    value={accountOverrideDraft}
                    onChange={(e) => setAccountOverrideDraft(e.target.value)}
                    placeholder={`Override accountName#1234 (detected: ${authStatus.detectedAccountName ?? "auto"})`}
                    className="h-[30px] flex-1 min-w-[200px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                  />
                  <button
                    type="button"
                    disabled={authLoading}
                    onClick={() =>
                      void setAccountOverride(accountOverrideDraft).then((ok) => {
                        if (ok) showToast("Updated GGG account handle override.");
                      })
                    }
                    className="h-[30px] rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2.5 text-[11.5px] text-[#EDE5D5] hover:border-[#6E5D42]"
                  >
                    Save Handle
                  </button>
                </div>
              </div>
            )}

            {authError && (
              <div className="mt-2.5 flex items-center justify-between gap-2 rounded-[3px] border border-[#5C2B2B] bg-[#281414] px-3 py-2 text-[11.5px] text-[#F0A4A4]">
                <span>{authError}</span>
                <button
                  type="button"
                  onClick={clearAuthError}
                  className="text-[11px] underline hover:text-white"
                >
                  Dismiss
                </button>
              </div>
            )}

            <div className="mt-3 flex flex-wrap items-center gap-2">
              {!authStatus.connected ? (
                <>
                  <button
                    type="button"
                    disabled={authLoading}
                    onClick={() => void openGggLogin()}
                    className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3.5 py-1.5 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4D4232] disabled:opacity-50"
                  >
                    <KeyRound className="h-3.5 w-3.5 text-[#DFC38E]" />
                    <span>Connect GGG Account</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => {
                      void openGggInBrowser();
                      setShowBrowserImport(true);
                    }}
                    className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A4033] bg-[#161412] px-3 py-1.5 text-[12px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                  >
                    <ExternalLink className="h-3.5 w-3.5 text-[#A48B62]" />
                    <span>Sign In via Default Browser</span>
                  </button>

                  {authStatus.loginWindowOpen && (
                    <button
                      type="button"
                      disabled={authLoading}
                      onClick={() =>
                        void captureGggNow().then((ok) => {
                          if (ok) showToast("Signed in to Path of Exile.");
                        })
                      }
                      className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#294D33] bg-[#1A3020] px-3 py-1.5 text-[12px] font-medium text-[#74DF84] hover:bg-[#223E29]"
                    >
                      <CheckCircle2 className="h-3.5 w-3.5" />
                      <span>I&apos;m Signed In — Capture Session</span>
                    </button>
                  )}
                </>
              ) : (
                <>
                  <button
                    type="button"
                    disabled={authLoading}
                    onClick={() =>
                      void verifyGgg().then((ok) => {
                        if (ok) showToast("GGG session verified.");
                      })
                    }
                    className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A4033] bg-[#161412] px-3 py-1.5 text-[12px] text-[#EDE5D5] hover:border-[#6E5D42]"
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${authLoading ? "animate-spin" : ""}`} />
                    <span>Verify Session</span>
                  </button>

                  <button
                    type="button"
                    disabled={authLoading}
                    onClick={() => void openGggLogin()}
                    className="rounded-[3px] border border-[#2A251F] bg-[#161412] px-3 py-1.5 text-[12px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                  >
                    Re-Authenticate
                  </button>

                  <button
                    type="button"
                    disabled={authLoading}
                    onClick={() =>
                      void disconnectGgg().then((ok) => {
                        if (ok) showToast("Signed out and cleared saved session.");
                      })
                    }
                    className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A2B2B] bg-[#241515] px-3 py-1.5 text-[12px] text-[#E08A8A] hover:border-[#7A3A3A] hover:text-[#F5B0B0]"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    <span>Disconnect &amp; Clear Session</span>
                  </button>
                </>
              )}
            </div>

            {!authStatus.connected && showBrowserImport && (
              <div className="mt-3 flex flex-col gap-2.5 rounded-[3px] border border-[#4A4033] bg-[#141210] p-3">
                <div className="flex items-center justify-between">
                  <span className="text-[12px] font-medium text-[#EDE5D5]">
                    Import Session from Default Browser
                  </span>
                  <button
                    type="button"
                    onClick={() => setShowBrowserImport(false)}
                    className="text-[11px] text-[#857C6E] hover:text-[#EDE5D5]"
                  >
                    Hide
                  </button>
                </div>
                <p className="text-[11px] leading-relaxed text-[#857C6E]">
                  After signing in on <code className="text-[#C5BCB0]">pathofexile.com</code> in
                  your browser, press <strong className="text-[#C5BCB0]">F12</strong> →{" "}
                  <strong className="text-[#C5BCB0]">Application</strong> (or Storage) →{" "}
                  <strong className="text-[#C5BCB0]">Cookies</strong> → copy{" "}
                  <code className="text-[#C5BCB0]">POESESSID</code>. ExileVault II never reads
                  other browsers&apos; private cookie stores automatically.
                </p>
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  <input
                    type="text"
                    value={manualAccountName}
                    onChange={(e) => setManualAccountName(e.target.value)}
                    placeholder="Account Name#1234 (optional)"
                    className="h-[32px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                  />
                  <input
                    type="password"
                    value={manualPoesessid}
                    onChange={(e) => setManualPoesessid(e.target.value)}
                    placeholder="POESESSID cookie value"
                    className="h-[32px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                  />
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <input
                    type="password"
                    value={manualCfClearance}
                    onChange={(e) => setManualCfClearance(e.target.value)}
                    placeholder="Optional cf_clearance cookie"
                    className="h-[30px] flex-1 min-w-[200px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
                  />
                  <button
                    type="button"
                    disabled={authLoading || !manualPoesessid.trim()}
                    onClick={() =>
                      void connectManualSession({
                        accountName: manualAccountName,
                        poesessid: manualPoesessid,
                        cfClearance: manualCfClearance,
                      }).then((ok) => {
                        if (ok) {
                          setManualPoesessid("");
                          setManualCfClearance("");
                          setShowBrowserImport(false);
                          showToast("Connected Path of Exile account securely.");
                        }
                      })
                    }
                    className="h-[30px] rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3 text-[11.5px] font-medium text-[#EDE5D5] hover:bg-[#4D4232] disabled:opacity-45"
                  >
                    Encrypt &amp; Connect
                  </button>
                </div>
              </div>
            )}
          </div>

          {/* OBS WebSocket v5 Death Replay Card */}
          {(() => {
            const state = obsStatus?.state ?? (settings.obsEnabled ? "ready" : "disabled");
            const badgeProps: { label: string; variant: "gain" | "loss" | "warn" | "neutral" } =
              state === "saved"
                ? { label: "Saved Clip", variant: "gain" }
                : state === "ready"
                  ? { label: "Ready", variant: "gain" }
                  : state === "auth_failed"
                    ? { label: "Auth Failed", variant: "loss" }
                    : state === "buffer_inactive"
                      ? { label: "Buffer Inactive", variant: "warn" }
                      : state === "offline"
                        ? { label: "Offline", variant: "warn" }
                        : state === "error"
                          ? { label: "Error", variant: "loss" }
                          : { label: "Disabled", variant: "neutral" };

            const parsedPort = Number.parseInt(obsPortDraft, 10);
            const effectivePort =
              Number.isFinite(parsedPort) && parsedPort >= 1 && parsedPort <= 65535
                ? parsedPort
                : settings.obsPort;

            const saveObsEndpoint = async () => {
              const host = obsHostDraft.trim() || "127.0.0.1";
              setObsHostDraft(host);
              setObsPortDraft(String(effectivePort));
              await updateSettings({ obsHost: host, obsPort: effectivePort });
              showToast(`Saved OBS WebSocket endpoint (${host}:${effectivePort}).`);
            };

            return (
              <div className="flex flex-col gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] p-3.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-[13px] font-medium text-[#EDE5D5]">
                    <Video className="h-4 w-4 text-[#A48B62]" />
                    <span>OBS WebSocket v5 Death Replay</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <GainBadge variant={badgeProps.variant}>{badgeProps.label}</GainBadge>
                    <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11.5px] text-[#C5BCB0]">
                      <input
                        aria-label="Enable OBS WebSocket Death Replay"
                        type="checkbox"
                        checked={settings.obsEnabled}
                        onChange={(e) => {
                          const enabled = e.target.checked;
                          void updateSettings({ obsEnabled: enabled }).then(() => {
                            showToast(
                              enabled
                                ? "OBS Death Replay auto-save enabled."
                                : "OBS Death Replay disabled.",
                            );
                          });
                        }}
                        className="h-4 w-4 accent-[#8C7653]"
                      />
                      <span>Enable</span>
                    </label>
                  </div>
                </div>

                <p className="text-[11.5px] leading-relaxed text-[#857C6E]">
                  Connects directly to OBS Studio&apos;s built-in WebSocket v5 server (
                  <strong className="text-[#C5BCB0]">Tools → WebSocket Server Settings</strong>) and
                  triggers <code className="text-[#C5BCB0]">SaveReplayBuffer</code> whenever a
                  character death is parsed from <code className="text-[#C5BCB0]">Client.txt</code>.
                </p>

                {/* Host & Port */}
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-[minmax(0,1fr)_104px_auto]">
                  <div>
                    <label className="mb-1 block text-[10.5px] font-medium text-[#857C6E] uppercase">
                      OBS Host
                    </label>
                    <input
                      aria-label="OBS WebSocket host"
                      type="text"
                      value={obsHostDraft}
                      onChange={(e) => setObsHostDraft(e.target.value)}
                      onBlur={() => {
                        if (obsHostDraft.trim() && obsHostDraft.trim() !== settings.obsHost) {
                          void saveObsEndpoint();
                        }
                      }}
                      placeholder="127.0.0.1"
                      className="h-[30px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11.5px] text-[#EDE5D5] focus:border-[#6E5D42] focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[10.5px] font-medium text-[#857C6E] uppercase">
                      Port
                    </label>
                    <input
                      aria-label="OBS WebSocket port"
                      type="number"
                      min={1}
                      max={65535}
                      value={obsPortDraft}
                      onChange={(e) => setObsPortDraft(e.target.value)}
                      onBlur={() => {
                        if (effectivePort !== settings.obsPort) {
                          void saveObsEndpoint();
                        }
                      }}
                      className="h-[30px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11.5px] text-[#EDE5D5] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                    />
                  </div>
                  <div className="flex items-end">
                    <button
                      type="button"
                      onClick={() => void saveObsEndpoint()}
                      className="h-[30px] w-full rounded-[3px] border border-[#4A4033] bg-[#161412] px-2.5 text-[11.5px] text-[#EDE5D5] hover:border-[#6E5D42] sm:w-auto"
                    >
                      Save Host
                    </button>
                  </div>
                </div>

                {/* Encrypted DPAPI Password */}
                <div className="flex flex-col gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#141210] p-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1.5 text-[11px] font-medium text-[#C5BCB0]">
                      <Lock className="h-3 w-3 text-[#A48B62]" />
                      <span>WebSocket Password (Optional)</span>
                    </span>
                    {obsStatus?.hasPassword ? (
                      <GainBadge variant="gain">Saved Securely</GainBadge>
                    ) : (
                      <span className="text-[10.5px] text-[#857C6E]">No password stored</span>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    <input
                      aria-label="OBS WebSocket password"
                      type="password"
                      value={obsPasswordDraft}
                      onChange={(e) => setObsPasswordDraft(e.target.value)}
                      placeholder={
                        obsStatus?.hasPassword
                          ? "Enter new password to replace saved password..."
                          : "Leave blank if OBS authentication is disabled"
                      }
                      className="h-[30px] min-w-[180px] flex-1 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 font-mono text-[11.5px] text-[#EDE5D5] placeholder-[#6B6256] focus:border-[#6E5D42] focus:outline-none"
                    />
                    <button
                      type="button"
                      disabled={obsBusy || !obsPasswordDraft.trim()}
                      onClick={async () => {
                        setObsBusy(true);
                        try {
                          await saveObsSecret(obsPasswordDraft);
                          setObsPasswordDraft("");
                          showToast("OBS password saved securely.");
                        } finally {
                          setObsBusy(false);
                        }
                      }}
                      className="h-[30px] rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/80 px-2.5 text-[11.5px] font-medium text-[#EDE5D5] hover:bg-[#4D4232] disabled:opacity-40"
                    >
                      Save Secret
                    </button>
                    {obsStatus?.hasPassword && (
                      <button
                        type="button"
                        disabled={obsBusy}
                        onClick={async () => {
                          setObsBusy(true);
                          try {
                            await clearObsSecret();
                            showToast("Cleared saved OBS password.");
                          } finally {
                            setObsBusy(false);
                          }
                        }}
                        className="h-[30px] rounded-[3px] border border-[#4A2B2B] bg-[#241515] px-2.5 text-[11.5px] text-[#E08A8A] hover:border-[#7A3A3A]"
                      >
                        Clear
                      </button>
                    )}
                  </div>
                </div>

                {/* Cooldown Slider */}
                <div className="flex flex-col gap-1">
                  <div className="flex items-center justify-between text-[11.5px]">
                    <span className="text-[#C5BCB0]">Death Replay Cooldown Debounce</span>
                    <span className="font-semibold text-[#EDE5D5] tabular-nums">
                      {settings.obsCooldownSecs}s
                    </span>
                  </div>
                  <input
                    aria-label="OBS death replay cooldown seconds"
                    type="range"
                    min={5}
                    max={120}
                    step={5}
                    value={settings.obsCooldownSecs}
                    onChange={(e) =>
                      void updateSettings({ obsCooldownSecs: Number(e.target.value) })
                    }
                    className="ev-slider w-full"
                  />
                </div>

                {/* Test Connection & Save Replay */}
                <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
                  <button
                    type="button"
                    disabled={obsTesting}
                    onClick={() =>
                      void runObsTest({
                        host: obsHostDraft.trim() || settings.obsHost,
                        port: effectivePort,
                        password: obsPasswordDraft.trim() || undefined,
                      })
                    }
                    className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A] px-3 py-1.5 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4D4232] disabled:opacity-50"
                  >
                    {obsTesting ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin text-[#DFC38E]" />
                    ) : (
                      <Video className="h-3.5 w-3.5 text-[#DFC38E]" />
                    )}
                    <span>
                      {obsTesting ? "Testing OBS v5..." : "Test Connection & Save Replay"}
                    </span>
                  </button>

                  {obsStatus?.obsVersion && (
                    <span className="text-[11px] text-[#857C6E] tabular-nums">
                      OBS {obsStatus.obsVersion}
                      {obsStatus.lastTriggerAt
                        ? ` · Last clip ${formatSyncTimestamp(obsStatus.lastTriggerAt)}`
                        : ""}
                    </span>
                  )}
                </div>

                {(obsLastTest?.message || obsStatus?.lastMessage) && (
                  <div
                    className={`rounded-[3px] border px-2.5 py-2 text-[11.5px] leading-relaxed ${
                      obsLastTest?.ok || state === "saved"
                        ? "border-[#294D33] bg-[#16291D] text-[#8CEB9B]"
                        : state === "auth_failed" || state === "error"
                          ? "border-[#5C2B2B] bg-[#281414] text-[#F0A4A4]"
                          : "border-[#593E20] bg-[#241A10] text-[#E6B862]"
                    }`}
                  >
                    {obsLastTest?.message ?? obsStatus?.lastMessage}
                  </div>
                )}
              </div>
            );
          })()}

          <div className="mt-auto rounded-[3px] border border-[#2A251F]/80 bg-[#12100E] px-3.5 py-2.5 text-[11.5px] text-[#857C6E]">
            <strong className="text-[#C5BCB0]">Strict GGG ToS Compliance:</strong> ExileVault II never
            reads game memory, injects DLLs, or sends more than one game action per manual click.
          </div>
        </section>
        </div>

        {/* 5. Local Asset Cache & Attribution (CC BY-NC-SA 3.0) */}
        <section className="flex flex-col gap-3.5 rounded-[4px] border border-[#2A251F] bg-[#161412] p-4 lg:col-span-2">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#2A251F] pb-2.5">
            <div className="flex items-center gap-2">
              <DatabaseIcon className="h-4 w-4 text-[#A48B62]" />
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                Local Asset Cache &amp; Attribution
              </h2>
            </div>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={refreshCacheStats}
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[11.5px] text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5]"
              >
                <RefreshCw className="h-3 w-3" />
                <span>Refresh</span>
              </button>
              <button
                type="button"
                onClick={() =>
                  void clearAssetCache().then(() => {
                    refreshCacheStats();
                    showToast("Cleared local PoE 2 icon cache.");
                  })
                }
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A2B2B] bg-[#241515] px-2.5 py-1 text-[11.5px] text-[#E08A8A] transition-colors hover:border-[#7A3A3A] hover:text-[#F5B0B0]"
              >
                <Trash2 className="h-3 w-3" />
                <span>Clear Cached Assets</span>
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3.5 py-2.5">
              <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
                Cached PoE 2 Icons &amp; Art
              </div>
              <div className="mt-1 text-[15px] font-semibold text-[#EDE5D5] tabular-nums">
                {cacheStats ? `${cacheStats.fileCount} files` : "—"}
              </div>
            </div>
            <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3.5 py-2.5">
              <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
                Disk Footprint
              </div>
              <div className="mt-1 text-[15px] font-semibold text-[#EDE5D5] tabular-nums">
                {cacheStats ? formatBytes(cacheStats.totalBytes) : "—"}
              </div>
            </div>
            {settings.developerMode && (
              <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3.5 py-2.5 sm:col-span-2">
                <div className="text-[10.5px] font-medium tracking-wider text-[#857C6E] uppercase">
                  Cache Location
                </div>
                <div className="mt-1 break-all font-mono text-[11.5px] text-[#C5BCB0]">
                  {cacheStats?.cacheDir ?? "app_data_dir/assets_cache"}
                </div>
              </div>
            )}
          </div>

          <div className="rounded-[3px] border border-[#2A251F]/80 bg-[#12100E] px-3.5 py-3 text-[12px] leading-relaxed text-[#857C6E]">
            <p>
              <strong className="text-[#C5BCB0]">Community Asset Attribution:</strong> Path of
              Exile 2 UI markers, world-map icons, and class illustrations cached via{" "}
              <span className="text-[#EDE5D5]">poe2db.tw</span> are used under{" "}
              <span className="font-medium text-[#D9C7A3]">
                Creative Commons Attribution-NonCommercial-ShareAlike 3.0 (CC BY-NC-SA 3.0)
              </span>
              .
            </p>
            <p className="mt-1">
              Official currency and item artwork is ©{" "}
              <span className="text-[#C5BCB0]">Grinding Gear Games</span> (served via{" "}
              <code className="text-[#C5BCB0]">web.poecdn.com</code>). Live Path of Exile 2 market
              exchange data and 7-day trends are powered by{" "}
              <span className="text-[#C5BCB0]">poe.ninja</span>, with optional Unique item fallback
              valuations from community market indexes. ExileVault II
              is an independent community tool and is not affiliated with Grinding Gear Games.
            </p>
          </div>

          {/* Built-In GitHub Releases Auto-Updater */}
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3.5 py-3">
            <div>
              <div className="flex items-center gap-2 text-[12.5px] font-semibold text-[#EDE5D5]">
                <span>ExileVault II Updates</span>
                {updateInfo?.updateAvailable ? (
                  <GainBadge variant="warn">v{updateInfo.latestVersion} Available</GainBadge>
                ) : updateInfo ? (
                  <GainBadge variant="gain">Up to Date (v{updateInfo.currentVersion})</GainBadge>
                ) : (
                  <GainBadge variant="neutral">v1.1.2</GainBadge>
                )}
              </div>
              <div className="mt-0.5 text-[11px] text-[#857C6E]">
                Checks GitHub Releases automatically on launch (github.com/xDeadXD/exiled-vault2)
              </div>
              {updateError && (
                <div className="mt-1 text-[11px] text-[#F0A4A4]">{updateError}</div>
              )}
            </div>

            <div className="flex items-center gap-2">
              {updateInfo?.updateAvailable && (
                <button
                  type="button"
                  onClick={openUpdateModal}
                  className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#8C7653] bg-[#3E362A] px-3 py-1.5 text-[11.5px] font-semibold text-[#EDE5D5] hover:bg-[#4F4332]"
                >
                  <Download className="h-3.5 w-3.5 text-[#DFC38E]" />
                  <span>Install v{updateInfo.latestVersion}</span>
                </button>
              )}
              <button
                type="button"
                disabled={updateChecking}
                onClick={() =>
                  void checkForUpdates(false).then((res) => {
                    if (res?.updateAvailable) {
                      openUpdateModal();
                    } else if (res) {
                      showToast(`You are on the latest version (v${res.currentVersion}).`);
                    }
                  })
                }
                className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#3B3328] bg-[#161412] px-3 py-1.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5] disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${updateChecking ? "animate-spin" : ""}`} />
                <span>{updateChecking ? "Checking..." : "Check for Updates"}</span>
              </button>
            </div>
          </div>

          {/* Discreet Opt-In Developer & Diagnostics Mode (Off by default for clean player UI) */}
          <div className="flex flex-col gap-2.5 border-t border-[#2A251F] pt-3">
            <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[3px] border border-[#2A251F] bg-[#12100E] px-3.5 py-2.5">
              <div>
                <div className="text-[12px] font-medium text-[#C5BCB0]">
                  Advanced / Developer Tools
                </div>
                <div className="text-[11px] text-[#857C6E]">
                  Reveals Tab Detector Diagnostics, Custom Whisper Regexes, HUD Preview, and cache
                  paths
                </div>
              </div>
              <input
                aria-label="Enable Advanced Developer Tools"
                type="checkbox"
                checked={settings.developerMode}
                onChange={(e) =>
                  void updateSettings({
                    developerMode: e.target.checked,
                    ...(e.target.checked ? {} : { hudDevPreview: false }),
                  }).then(() =>
                    showToast(
                      e.target.checked
                        ? "Advanced Developer Tools enabled."
                        : "Advanced Developer Tools hidden.",
                    ),
                  )
                }
                className="h-4 w-4 shrink-0 accent-[#8C7653]"
              />
            </label>

            {settings.developerMode && (
              <label className="flex cursor-pointer items-center justify-between rounded-[3px] border border-[#4A3B24] bg-[#1A1510] px-3.5 py-2.5">
                <div>
                  <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#EDE5D5]">
                    <Eye className="h-3.5 w-3.5 text-[#D99B38]" />
                    <span>Preview HUD Widgets Without Game Running</span>
                  </div>
                  <div className="text-[11px] text-[#857C6E]">
                    Renders floating HUD widgets inside the desktop window for layout testing
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={settings.hudDevPreview}
                  onChange={(e) => void updateSettings({ hudDevPreview: e.target.checked })}
                  className="h-4 w-4 accent-[#8C7653]"
                />
              </label>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
