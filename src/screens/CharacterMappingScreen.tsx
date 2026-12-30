import { PoeButton, PoePanel, PoePlate, PoeTabBar } from "@/components/poe2";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Compass,
  Download,
  Eye,
  EyeOff,
  Map as MapIcon,
  Play,
  RotateCcw,
  Shield,
  Skull,
  Sparkles,
  Trash2,
} from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { MyCharacterPicker } from "@/components/mapping/MyCharacterPicker";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import { SelectField } from "@/components/ui/SelectField";
import {
  CLASS_OVERRIDE_EVENT,
  CLASS_OVERRIDE_STORAGE_KEY,
  POE2_ASCENDANCIES,
  POE2_BASE_CLASSES,
  getScopedClassOverride,
  resolveCharacterPortrait,
  setScopedClassOverride,
  type ScopedClassOverrideRecord,
} from "@/lib/classArt";
import {
  formatDurationHHMMSS,
  formatDurationMMSS,
} from "@/lib/formatDuration";
import { formatCompactNumber, formatSyncTimestamp } from "@/lib/formatPrice";
import { isTauriRuntime } from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { useCampaignStore } from "@/store/useCampaignStore";
import { useMappingStore } from "@/store/useMappingStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";

type CharacterTab = "campaign" | "leveling" | "mapping";
type MapSortKey = "startedAt" | "mapName" | "areaLevel" | "durationSecs" | "hideoutSecs" | "deaths" | "netCurrencyExalt";

export function CharacterMappingScreen() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);

  const dashboard = useMappingStore((s) => s.dashboard);
  const logStatus = useMappingStore((s) => s.logStatus);
  const importing = useMappingStore((s) => s.importing);
  const lastImportResult = useMappingStore((s) => s.lastImportResult);
  const error = useMappingStore((s) => s.error);
  const hydrate = useMappingStore((s) => s.hydrate);
  const selectSession = useMappingStore((s) => s.selectSession);
  const startSession = useMappingStore((s) => s.startSession);
  const resetSession = useMappingStore((s) => s.resetSession);
  const removeRun = useMappingStore((s) => s.removeRun);
  const importToday = useMappingStore((s) => s.importToday);
  const importLogTextDev = useMappingStore((s) => s.importLogTextDev);
  const clearError = useMappingStore((s) => s.clearError);

  const [activeTab, setActiveTab] = useState<CharacterTab>("mapping");
  const [sortKey, setSortKey] = useState<MapSortKey>("startedAt");
  const [sortAsc, setSortAsc] = useState(false);
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  const [toast, setToast] = useState<string | null>(null);
  const [classOverrideRec, setClassOverrideRec] = useState<ScopedClassOverrideRecord | null>(() =>
    getScopedClassOverride(),
  );
  const [classPickerOpen, setClassPickerOpen] = useState(false);

  useEffect(() => {
    const onSync = () => setClassOverrideRec(getScopedClassOverride());
    const onStorage = (e: StorageEvent) => {
      if (e.key === null || e.key === CLASS_OVERRIDE_STORAGE_KEY) onSync();
    };
    window.addEventListener(CLASS_OVERRIDE_EVENT, onSync);
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener(CLASS_OVERRIDE_EVENT, onSync);
      window.removeEventListener("storage", onStorage);
    };
  }, []);
  const logFileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    void hydrate(settings.league);
  }, [settings.league, hydrate]);

  const isSessionPaused = Boolean(dashboard?.liveState.sessionPaused ?? true);
  const pauseLabel =
    dashboard?.liveState.sessionPauseReason === "idle" ? "Paused · Idle" : "Paused · Offline";
  const isActivelyTicking = Boolean(
    !isSessionPaused && (dashboard?.selectedSession?.active || dashboard?.liveState.activeRunId),
  );

  // Smooth 1s timer tick ONLY while PoE 2 is running & active (frozen cleanly when paused/offline)
  useEffect(() => {
    if (!isActivelyTicking) return;
    setNowSec(Math.floor(Date.now() / 1000));
    const id = setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000);
    return () => clearInterval(id);
  }, [isActivelyTicking]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 3200);
  };

  const handleImportToday = async () => {
    if (!isTauriRuntime()) {
      logFileInputRef.current?.click();
      return;
    }
    const res = await importToday(settings.league);
    if (res) {
      void useCampaignStore.getState().hydrate(settings.campaignAutoAdvance);
      void useTradeCompanionStore.getState().hydrate();
      showToast(
        `Imported ${res.todayDate}: ${res.mapRunsImported} maps, ${res.levelingEventsImported} levels, ${res.whispersImported} whispers`,
      );
    }
  };

  const handleBrowserLogFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      const res = await importLogTextDev(
        text,
        settings.league,
        settings.customWhisperRegexes,
      );
      void useCampaignStore.getState().hydrate(settings.campaignAutoAdvance);
      void useTradeCompanionStore.getState().hydrate();
      showToast(
        `Parsed ${res.linesScanned} lines: ${res.mapRunsImported} maps, ${res.campaignSplitsImported} campaign splits, ${res.levelingEventsImported} levels, ${res.whispersImported} whispers`,
      );
    } finally {
      e.target.value = "";
    }
  };

  const hasClientLog = settings.clientTxtPath.trim().length > 0;
  const profile = dashboard?.characterProfile ?? null;
  const portraitCtx = {
    league: settings.league,
    characterName: profile?.characterName ?? null,
    observedClassName: profile?.className ?? null,
    pinConflict: Boolean(dashboard?.pinConflict),
  };
  const charArt = resolveCharacterPortrait(portraitCtx, classOverrideRec);
  const live = dashboard?.liveState;
  const summary = dashboard?.mappingSummary;
  const sessions = dashboard?.sessions ?? [];
  const selectedSession = dashboard?.selectedSession ?? null;

  const sortedMapRuns = useMemo(() => {
    const list = [...(dashboard?.mapRuns ?? [])];
    list.sort((a, b) => {
      let cmp = 0;
      switch (sortKey) {
        case "mapName":
          cmp = a.mapName.localeCompare(b.mapName);
          break;
        case "areaLevel":
          cmp = a.areaLevel - b.areaLevel;
          break;
        case "durationSecs":
          cmp = a.durationSecs - b.durationSecs;
          break;
        case "hideoutSecs":
          cmp = a.hideoutSecs - b.hideoutSecs;
          break;
        case "deaths":
          cmp = a.deaths - b.deaths;
          break;
        case "netCurrencyExalt":
          cmp = (a.netCurrencyExalt ?? -1e12) - (b.netCurrencyExalt ?? -1e12);
          break;
        default:
          cmp = a.startedAt - b.startedAt || a.id - b.id;
      }
      return sortAsc ? cmp : -cmp;
    });
    return list;
  }, [dashboard?.mapRuns, sortKey, sortAsc]);

  const toggleSort = (key: MapSortKey) => {
    if (sortKey === key) setSortAsc((v) => !v);
    else {
      setSortKey(key);
      setSortAsc(false);
    }
  };

  const SortIcon = ({ col }: { col: MapSortKey }) => {
    if (sortKey !== col) return null;
    return sortAsc ? (
      <ArrowUp className="inline h-3 w-3 text-[#DFC38E]" />
    ) : (
      <ArrowDown className="inline h-3 w-3 text-[#DFC38E]" />
    );
  };

  const liveZoneElapsed =
    live?.zoneEnteredAt && !isSessionPaused ? Math.max(0, nowSec - live.zoneEnteredAt) : 0;

  const displayedSessionElapsedSecs = (() => {
    if (!selectedSession) return summary?.sessionElapsedSecs ?? 0;
    if (!selectedSession.active) {
      return summary?.sessionElapsedSecs ?? selectedSession.activeElapsedSecs ?? 0;
    }
    const base =
      live?.activeSessionElapsedSecs ??
      selectedSession.activeElapsedSecs ??
      summary?.sessionElapsedSecs ??
      0;
    if (isSessionPaused || !live?.snapshotGeneratedAt) return base;
    return base + Math.max(0, nowSec - live.snapshotGeneratedAt);
  })();

  const liveLocationBadge = (() => {
    if (!live || live.locationKind === "idle" || !live.currentZoneName) return null;
    switch (live.locationKind) {
      case "map":
      case "pinnacle":
        return {
          label: `In ${live.locationKind === "pinnacle" ? "Pinnacle" : "Map"}: ${live.currentZoneName}${live.currentAreaLevel ? ` (Lv.${live.currentAreaLevel})` : ""} · ${formatDurationMMSS(liveZoneElapsed)}`,
          variant: "gain" as const,
        };
      case "hideout":
        return {
          label: `In Hideout · ${formatDurationMMSS(liveZoneElapsed)}`,
          variant: "warn" as const,
        };
      case "town":
        return {
          label: `In Town: ${live.currentZoneName}`,
          variant: "neutral" as const,
        };
      case "campaign":
        return {
          label: `Campaign: ${live.currentZoneName}${live.currentAreaLevel ? ` (Lv.${live.currentAreaLevel})` : ""} · ${formatDurationMMSS(liveZoneElapsed)}`,
          variant: "gain" as const,
        };
      default:
        return null;
    }
  })();

  const currencyHrDisplay =
    summary && summary.currencyExaltPerHour !== null
      ? `${summary.currencyExaltPerHour >= 0 ? "+" : ""}${formatCompactNumber(summary.currencyExaltPerHour)}`
      : null;

  const wealthHudLayout = hudLayouts.find((w) => w.widgetId === "session_profit");
  const wealthHudOpen =
    (wealthHudLayout?.visible ?? true) && settings.wealthHudMode !== "hidden";

  const handleToggleWealthHud = async () => {
    const nextVisible = !wealthHudOpen;
    if (nextVisible && settings.wealthHudMode === "hidden") {
      await updateSettings({ wealthHudMode: "auto" });
    }
    await updateHudLayout(
      wealthHudLayout
        ? { ...wealthHudLayout, visible: nextVisible }
        : {
            widgetId: "session_profit",
            x: 68,
            y: 56,
            width: 296,
            height: null,
            visible: nextVisible,
            collapsed: false,
          },
    );
    showToast(nextVisible ? "Currency/h HUD reopened." : "Currency/h HUD hidden.");
  };

  const sessionOptions = sessions.map((s) => {
    const dt = new Date(s.startedAt * 1000).toLocaleTimeString("en-US", {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
    const day = new Date(s.startedAt * 1000).toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
    });
    const statusPrefix = !s.active
      ? "Past"
      : isSessionPaused
        ? pauseLabel
        : "● Live";
    return {
      value: String(s.id),
      label: `${statusPrefix} · ${day} ${dt}${s.characterName ? ` (${s.characterName})` : ""}`,
    };
  });

  return (
    <div className="poe-workspace poe-scroll flex h-full flex-col overflow-y-auto">
      <input
        ref={logFileInputRef}
        type="file"
        accept=".txt,text/plain"
        className="hidden"
        onChange={(e) => void handleBrowserLogFile(e)}
      />

      {/* Character Header Banner matching 04_character_mapping.png */}
      <section className="relative shrink-0 overflow-hidden border-b border-[#2A251F] bg-[#161412]">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-y-0 right-[8%] w-[440px] max-w-[50%] overflow-hidden"
          style={{
            maskImage:
              "linear-gradient(90deg, transparent 0%, rgba(0,0,0,0.86) 24%, rgba(0,0,0,0.86) 76%, transparent 100%)",
            WebkitMaskImage:
              "linear-gradient(90deg, transparent 0%, rgba(0,0,0,0.86) 24%, rgba(0,0,0,0.86) 76%, transparent 100%)",
          }}
        >
          <AssetImage
            src={charArt.splashUrl}
            fallbackUrls={charArt.parentSplashUrl ? [charArt.parentSplashUrl] : undefined}
            alt=""
            className="h-full w-full object-cover object-[50%_20%] opacity-48 saturate-[0.82]"
          />
          <div
            className="absolute inset-0"
            style={{
              background:
                "linear-gradient(180deg, rgba(22,20,18,0.18) 0%, rgba(22,20,18,0.5) 68%, rgba(22,20,18,0.95) 100%)",
            }}
          />
        </div>

        <div className="relative z-10 flex flex-wrap items-center justify-between gap-4 px-6 pt-5 pb-4">
          <div className="flex items-center gap-5">
            {/* Portrait Medallion */}
            <div className="relative flex flex-col items-center">
              <button
                type="button"
                onClick={() => setClassPickerOpen((v) => !v)}
                aria-expanded={classPickerOpen}
                title={`Class / Ascendancy Art: ${charArt.displayLabel} (${charArt.mode === "manual" ? "Manual" : "Auto"}) — click to choose portrait art`}
                className="flex h-[64px] w-[64px] items-center justify-center rounded-[50%] border-2 border-[#7E6A4A] bg-gradient-to-b from-[#29221A] to-[#120F0C] shadow-[0_0_16px_rgba(110,93,66,0.25)] transition-colors hover:border-[#B59A6B]"
              >
                <div className="flex h-[54px] w-[54px] items-center justify-center overflow-hidden rounded-[50%] border border-[#4A4033] bg-[#181411]">
                  <AssetImage
                    src={charArt.crestUrl}
                    alt={`${charArt.displayLabel} crest`}
                    width={52}
                    height={52}
                    className="h-[52px] w-[52px] object-cover object-top scale-110 brightness-110 contrast-105"
                    fallback={<Shield className="h-6 w-6 text-[#A48B62]" />}
                  />
                </div>
              </button>
              <PoePlate className="tabular-nums">
                {profile?.level ? `Lv. ${profile.level}` : "Lv. —"}
              </PoePlate>
              {profile && (
                <div className="mt-0.5 flex items-center gap-1 text-[9.5px] text-[#9E9382]">
                  <span>{charArt.mode === "manual" ? "Art: Manual" : "Art: Auto"}</span>
                  {charArt.mode === "manual" && (
                    <button
                      type="button"
                      onClick={() => setScopedClassOverride(null, portraitCtx)}
                      aria-label="Reset portrait art to Auto"
                      className="underline decoration-[#6E5D42] hover:text-[#EDE5D5]"
                    >
                      Reset
                    </button>
                  )}
                </div>
              )}

              {classPickerOpen && (
                <PoePanel
                  variant="recessed"
                  className="absolute top-[calc(100%+6px)] left-0 z-50 w-[230px] border border-[#6E5D42] bg-[#14110E] p-2 shadow-[0_12px_30px_rgba(0,0,0,0.9)]"
                >
                  <div className="mb-1 flex items-center justify-between border-b border-[#2A251F] pb-1 text-[11px] font-semibold text-[#EDE5D5]">
                    <span>Portrait Art ({charArt.mode === "manual" ? "Manual" : "Auto"})</span>
                    <button
                      type="button"
                      aria-label="Close portrait art menu"
                      onClick={() => setClassPickerOpen(false)}
                      className="px-1 text-[#A48B62] hover:text-[#EDE5D5]"
                    >
                      ×
                    </button>
                  </div>
                  <div className="flex max-h-[240px] flex-col gap-0.5 overflow-y-auto text-[11.5px]">
                    <button
                      type="button"
                      onClick={() => {
                        setScopedClassOverride(null, portraitCtx);
                        setClassPickerOpen(false);
                      }}
                      className={`px-2 py-1 text-left transition-colors ${
                        charArt.mode === "auto"
                          ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                          : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                      }`}
                    >
                      Auto (from Client.txt{profile?.className ? `: ${profile.className}` : ""})
                    </button>
                    <div className="mt-1 px-2 text-[9.5px] font-semibold tracking-wider text-[#ada18e] uppercase">
                      Base Classes
                    </div>
                    {POE2_BASE_CLASSES.map((c) => (
                      <button
                        key={c.id}
                        type="button"
                        disabled={!profile}
                        onClick={() => {
                          setScopedClassOverride(c.name, portraitCtx);
                          setClassPickerOpen(false);
                        }}
                        className={`px-2 py-1 text-left transition-colors disabled:opacity-45 ${
                          charArt.mode === "manual" && charArt.manualClassName === c.name
                            ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                            : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                        }`}
                      >
                        {c.name}
                      </button>
                    ))}
                    <div className="mt-1.5 px-2 text-[9.5px] font-semibold tracking-wider text-[#ada18e] uppercase">
                      Ascendancies
                    </div>
                    {POE2_ASCENDANCIES.map((a) => (
                      <button
                        key={a.id}
                        type="button"
                        disabled={!profile}
                        onClick={() => {
                          setScopedClassOverride(a.name, portraitCtx);
                          setClassPickerOpen(false);
                        }}
                        className={`px-2 py-1 text-left transition-colors disabled:opacity-45 ${
                          charArt.mode === "manual" && charArt.manualClassName === a.name
                            ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                            : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                        }`}
                      >
                        {a.name}
                      </button>
                    ))}
                  </div>
                </PoePanel>
              )}
            </div>

            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2.5">
                <h1 className="font-display text-[24px] font-semibold leading-tight text-[#EDE5D5]">
                  {profile?.characterName || "No Character Detected"}
                </h1>
                <PoePlate>
                  {settings.league}
                </PoePlate>
                {profile?.className && (
                  <>
                    <span className="text-[#4A4033]">|</span>
                    <span className="text-[13.5px] text-[#C5BCB0]">
                      {profile.className}
                    </span>
                  </>
                )}
              </div>

              <div className="mt-1.5 flex flex-wrap items-center gap-2 text-[12px] text-[#857C6E] tabular-nums">
                {liveLocationBadge ? (
                  <GainBadge variant={liveLocationBadge.variant}>
                    {liveLocationBadge.label}
                  </GainBadge>
                ) : (
                  <span
                    className={`inline-flex items-center gap-1.5 ${
                      logStatus?.watching ? "text-[#74DF84]" : "text-[#857C6E]"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 ${
                        logStatus?.watching ? "bg-[#74DF84]" : "bg-[#6E5D42]"
                      }`}
                    />
                    {logStatus?.watching
                      ? "Client.txt Watching Live"
                      : hasClientLog
                        ? "Client.txt path set"
                        : "Configure Client.txt in Settings to auto-log map runs"}
                  </span>
                )}
              </div>

              <div className="mt-2.5">
                <MyCharacterPicker league={settings.league} />
              </div>
            </div>
          </div>

          {/* Right: Session Controls */}
          <div className="flex flex-wrap items-center gap-2">
            {sessions.length > 0 && (
              <SelectField
                ariaLabel="Select mapping session"
                value={selectedSession ? String(selectedSession.id) : ""}
                onChange={(val) => {
                  const id = Number.parseInt(val, 10);
                  if (Number.isFinite(id)) void selectSession(settings.league, id);
                }}
                wrapperClassName="min-w-[196px]"
                buttonClassName="h-[32px] text-[11.5px]"
                options={sessionOptions}
              />
            )}

            <PoeButton
              variant={wealthHudOpen ? "gold" : "iron"}
              onClick={() => void handleToggleWealthHud()}
              title={
                wealthHudOpen
                  ? "Hide Currency/h overlay card (session tracking stays active)"
                  : "Reopen Currency/h overlay card"
              }
              className="h-[32px]"
            >
              {wealthHudOpen ? (
                <Eye className="h-3.5 w-3.5 text-[#74DF84]" />
              ) : (
                <EyeOff className="h-3.5 w-3.5" />
              )}
              <span>{wealthHudOpen ? "Currency/h HUD" : "Reopen Currency/h HUD"}</span>
            </PoeButton>

            <PoeButton
              variant="bronze"
              onClick={() =>
                void startSession(settings.league).then(() =>
                  showToast("Started a fresh mapping session."),
                )
              }
              title="Start a new mapping session (closes any active map cleanly)"
              className="h-[32px]"
            >
              <Play className="h-3 w-3 text-[#DFC38E]" />
              <span>New Session</span>
            </PoeButton>

            <PoeButton
              onClick={() =>
                void resetSession(settings.league).then(() =>
                  showToast("Cleared active session and started fresh."),
                )
              }
              title="Reset current session runs"
              className="h-[32px]"
            >
              <RotateCcw className="h-3 w-3" />
              <span>Reset</span>
            </PoeButton>

            <PoeButton
              disabled={importing}
              onClick={() => void handleImportToday()}
              title="Bounded reverse tail import of today's Client.txt events (silent, zero spam)"
              className="h-[32px]"
            >
              <Download className="h-3 w-3 text-[#A48B62]" />
              <span>
                {importing
                  ? "Importing..."
                  : isTauriRuntime()
                    ? "Import Today's Log"
                    : "Import Log File"}
              </span>
            </PoeButton>
          </div>
        </div>


        <div className="relative z-10 flex items-center justify-between px-8 pt-1 pb-2.5">
          <PoeTabBar
            aria-label="Character history"
            value={activeTab}
            onValueChange={setActiveTab}
            tabs={[
              { value: "campaign", label: "Campaign", count: dashboard?.campaignRuns.length ?? 0 },
              { value: "leveling", label: "Leveling", count: dashboard?.levelingSplits.length ?? 0 },
              { value: "mapping", label: "Mapping", count: dashboard?.mapRuns.length ?? 0 },
            ].map(({ value, label, count }) => ({
              value: value as typeof activeTab,
              label: <>{label}{count > 0 && <PoePlate>{count}</PoePlate>}</>,
            }))}
          />

          <div className="flex items-center gap-2">
            {toast && <GainBadge variant="gain">{toast}</GainBadge>}
            {error && (
              <div className="poe-inset flex items-center gap-2 border border-[#5C2B2B] bg-[#281414] px-2.5 py-1 text-[11px] text-[#F0A4A4]">
                <span>{error}</span>
                <PoeButton size="xs" variant="ghost" onClick={clearError} >
                  Dismiss
                </PoeButton>
              </div>
            )}
          </div>
        </div>
      </section>

      {/* Active Sub-Tab Workspace */}
      <div className="flex flex-1 flex-col gap-3.5 p-5">
        {activeTab === "mapping" && (
          <>
            {/* Mapping Summary 6-KPI Grid matching 04_character_mapping.png */}
            <PoePanel variant="recessed" className="poe-card">
              <div className="poe-strip flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                  Mapping Summary
                </h2>
                <div className="flex items-center gap-2 text-[11px] text-[#857C6E] tabular-nums">
                  {selectedSession && selectedSession.active && isSessionPaused && (
                    <PoePlate tone="gold">
                      {pauseLabel}
                    </PoePlate>
                  )}
                  <span>
                    {selectedSession
                      ? `${
                          !selectedSession.active
                            ? "Session Ended"
                            : isSessionPaused
                              ? "Active Play"
                              : "Session Active"
                        } · ${formatDurationHHMMSS(displayedSessionElapsedSecs)}`
                      : "Live metrics from Client.txt & Stash Tracker snapshots"}
                    {lastImportResult?.truncatedByCap ? " · Tail capped at 16 MB" : ""}
                  </span>
                </div>
              </div>

              <div className="mt-3.5 grid grid-cols-2 gap-2.5 md:grid-cols-3 xl:grid-cols-6">
                <div className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3.5 text-center">
                  <span className="text-[17px] font-semibold text-[#EDE5D5] tabular-nums">
                    {summary?.mapsCompleted ?? 0}
                  </span>
                  <span className="mt-1 text-[10px] font-medium tracking-[0.08em] text-[#857C6E] uppercase">
                    MAPS COMPLETED
                  </span>
                </div>

                <div className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3.5 text-center">
                  <span className="text-[17px] font-semibold text-[#EDE5D5] tabular-nums">
                    {(summary?.mapsPerHour ?? 0).toFixed(1)}/H
                  </span>
                  <span className="mt-1 text-[10px] font-medium tracking-[0.08em] text-[#857C6E] uppercase">
                    MAPS PER HOUR
                  </span>
                </div>

                <div className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3.5 text-center">
                  <span className="text-[17px] font-semibold text-[#EDE5D5] tabular-nums">
                    {formatDurationMMSS(summary?.avgMapSecs ?? 0)}
                  </span>
                  <span className="mt-1 text-[10px] font-medium tracking-[0.08em] text-[#857C6E] uppercase">
                    AVERAGE MAP TIME
                  </span>
                </div>

                <div
                  title={
                    currencyHrDisplay
                      ? `Computed from Stash Tracker snapshots taken during this session (${formatCompactNumber(summary?.currencyDivinePerHour ?? 0)} Div/hr)`
                      : "Capture 2 Stash Tracker snapshots during this session to measure real Ex/hr"
                  }
                  className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3.5 text-center"
                >
                  <span
                    className={`inline-flex items-center gap-1 text-[17px] font-semibold tabular-nums ${
                      currencyHrDisplay === null
                        ? "text-[#857C6E]"
                        : (summary?.currencyExaltPerHour ?? 0) >= 0
                          ? "text-[#74DF84]"
                          : "text-[#E05A5A]"
                    }`}
                  >
                    {currencyHrDisplay !== null ? (
                      <>
                        <span>{currencyHrDisplay}</span>
                        <CurrencyGlyph kind="exalt" size={15} />
                        <span className="text-[11px] font-normal text-[#857C6E]">/h</span>
                      </>
                    ) : (
                      "—"
                    )}
                  </span>
                  <span className="mt-1 text-[10px] font-medium tracking-[0.08em] text-[#857C6E] uppercase">
                    CURRENCY / HR
                  </span>
                </div>

                <div className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3.5 text-center">
                  <span
                    className={`text-[17px] font-semibold tabular-nums ${
                      (summary?.totalDeaths ?? 0) > 0 ? "text-[#E05A5A]" : "text-[#EDE5D5]"
                    }`}
                  >
                    {summary?.totalDeaths ?? 0}
                  </span>
                  <span className="mt-1 text-[10px] font-medium tracking-[0.08em] text-[#857C6E] uppercase">
                    TOTAL DEATHS
                  </span>
                </div>

                <div
                  title={`Total Hideout time: ${formatDurationMMSS(summary?.totalHideoutSecs ?? 0)} · Total Map time: ${formatDurationMMSS(summary?.totalMapSecs ?? 0)}`}
                  className="poe-inset flex flex-col items-center justify-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3.5 text-center"
                >
                  <span className="text-[17px] font-semibold text-[#EDE5D5] tabular-nums">
                    {(summary?.hideoutPct ?? 0).toFixed(1)}%
                  </span>
                  <span className="mt-1 text-[10px] font-medium tracking-[0.08em] text-[#857C6E] uppercase">
                    HIDEOUT %
                  </span>
                </div>
              </div>
            </PoePanel>

            {/* Map History Table matching 04_character_mapping.png */}
            <PoePanel variant="recessed" className="poe-card flex flex-1 flex-col">
              <div className="poe-strip flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Map History</h2>
                  {sortedMapRuns.length > 0 && (
                    <span className="text-[11px] text-[#857C6E] tabular-nums">
                      {sortedMapRuns.length} {sortedMapRuns.length === 1 ? "run" : "runs"}
                    </span>
                  )}
                </div>
                <PoeButton
                  variant="bronze"
                  onClick={() => setActiveRoute("settings")}
                >
                  Configure Client.txt
                </PoeButton>
              </div>

              <div className="mt-3.5 grid grid-cols-[1.6fr_84px_96px_88px_72px_124px_32px] items-center border-b border-[#2A251F] px-3 pb-2.5 text-[12px] font-medium text-[#857C6E]">
                <button
                  type="button"
                  onClick={() => toggleSort("mapName")}
                  className="poe-row-action flex items-center gap-1 text-left hover:text-[#EDE5D5]"
                >
                  <span>Map name</span>
                  <SortIcon col="mapName" />
                </button>
                <button
                  type="button"
                  onClick={() => toggleSort("areaLevel")}
                  className="poe-row-action flex items-center justify-center gap-1 hover:text-[#EDE5D5]"
                >
                  <span>Area level</span>
                  <SortIcon col="areaLevel" />
                </button>
                <button
                  type="button"
                  onClick={() => toggleSort("durationSecs")}
                  className="poe-row-action flex items-center justify-center gap-1 hover:text-[#EDE5D5]"
                >
                  <span>Time spent</span>
                  <SortIcon col="durationSecs" />
                </button>
                <button
                  type="button"
                  onClick={() => toggleSort("hideoutSecs")}
                  className="poe-row-action flex items-center justify-center gap-1 hover:text-[#EDE5D5]"
                >
                  <span>Hideout</span>
                  <SortIcon col="hideoutSecs" />
                </button>
                <button
                  type="button"
                  onClick={() => toggleSort("deaths")}
                  className="poe-row-action flex items-center justify-center gap-1 hover:text-[#EDE5D5]"
                >
                  <span>Deaths</span>
                  <SortIcon col="deaths" />
                </button>
                <button
                  type="button"
                  onClick={() => toggleSort("netCurrencyExalt")}
                  className="poe-row-action flex items-center justify-end gap-1 hover:text-[#EDE5D5]"
                >
                  <span>Net Currency</span>
                  <SortIcon col="netCurrencyExalt" />
                </button>
                <span />
              </div>

              {sortedMapRuns.length === 0 ? (
                <div className="flex min-h-[220px] flex-1 flex-col items-center justify-center px-6 py-8 text-center">
                  <MapIcon className="mb-2.5 h-7 w-7 text-[#4A4033]" />
                  <p className="text-[13px] font-medium text-[#C5BCB0]">
                    No completed maps logged in this session yet
                  </p>
                  <p className="mt-1 max-w-[480px] text-[12px] leading-relaxed text-[#857C6E]">
                    Enter any PoE 2 Endgame Map or Pinnacle boss to auto-track area level, map
                    duration, hideout splits, and deaths from{" "}
                    <code className="text-[#C5BCB0]">Client.txt</code>, or click{" "}
                    <strong className="text-[#C5BCB0]">
                      {isTauriRuntime() ? "Import Today's Log" : "Import Log File"}
                    </strong>{" "}
                    above.
                  </p>
                </div>
              ) : (
                <div className="mt-1.5 flex max-h-[380px] flex-col gap-1 overflow-y-auto pr-1">
                  {sortedMapRuns.map((run) => {
                    const isActive = run.endedAt === null;
                    const displayDur =
                      isActive && live?.activeRunId === run.id
                        ? live.activeRunInHideout || isSessionPaused
                          ? live.activeRunElapsedSecs
                          : live.activeRunElapsedSecs +
                            (live.snapshotGeneratedAt
                              ? Math.max(0, nowSec - live.snapshotGeneratedAt)
                              : 0)
                        : run.durationSecs;

                    return (
                      <div
                        key={run.id}
                        className="poe-ledger-row group grid grid-cols-[1.6fr_84px_96px_88px_72px_124px_32px] items-center border border-[#24201B] bg-[#1F1C18] px-3 py-2.5 text-[12.5px] transition-colors hover:border-[#4A4033] hover:bg-[#25211C]"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <span className="truncate font-semibold text-[#EDE5D5]">
                            {run.mapName}
                          </span>
                          {run.zoneKind === "pinnacle" && (
                            <GainBadge variant="warn" className="text-[9.5px] uppercase">
                              Pinnacle
                            </GainBadge>
                          )}
                          {isActive && (
                            <GainBadge variant="gain" className="text-[9.5px] uppercase">
                              Active
                            </GainBadge>
                          )}
                        </div>

                        <span className="text-center text-[#C5BCB0] tabular-nums">
                          {run.areaLevel > 0 ? run.areaLevel : "—"}
                        </span>

                        <span className="text-center font-medium text-[#EDE5D5] tabular-nums">
                          {formatDurationMMSS(displayDur)}
                        </span>

                        <span className="text-center text-[#857C6E] tabular-nums">
                          {run.hideoutSecs > 0 ? formatDurationMMSS(run.hideoutSecs) : "00:00"}
                        </span>

                        <span
                          className={`text-center font-medium tabular-nums ${
                            run.deaths > 0 ? "text-[#E05A5A]" : "text-[#C5BCB0]"
                          }`}
                        >
                          {run.deaths}
                        </span>

                        <div className="flex justify-end tabular-nums">
                          {run.netCurrencyExalt !== null ? (
                            <GainBadge
                              variant={run.netCurrencyExalt >= 0 ? "gain" : "loss"}
                              className="inline-flex items-center gap-1 px-2 py-0.5 text-[11.5px]"
                            >
                              <span>
                                {run.netCurrencyExalt >= 0 ? "+" : ""}
                                {formatCompactNumber(run.netCurrencyExalt)}
                              </span>
                              <CurrencyGlyph kind="exalt" size={12} />
                            </GainBadge>
                          ) : (
                            <span
                              title="No stash snapshot delta recorded for this map"
                              className="text-[12px] text-[#857C6E]"
                            >
                              —
                            </span>
                          )}
                        </div>

                        <div className="flex justify-end">
                          <PoeButton
                            size="xs"
                            variant="crimson"
                            title="Delete map run"
                            onClick={() => void removeRun(settings.league, run.id)}
                            className="poe-icon-action opacity-0 group-hover:opacity-100"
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
          </>
        )}

        {activeTab === "campaign" && (
          <>
            {/* Campaign Splits KPI Strip */}
            <PoePanel variant="recessed" className="poe-card">
              <div className="poe-strip flex items-center justify-between">
                <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                  Campaign Zone Splits
                </h2>
                <PoeButton
                  variant="bronze"
                  onClick={() => setActiveRoute("campaign")}
                >
                  <Compass className="h-3.5 w-3.5 text-[#DFC38E]" />
                  <span>Open Campaign Guide</span>
                </PoeButton>
              </div>

              <div className="mt-3 grid grid-cols-2 gap-2.5 sm:grid-cols-4">
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                    {dashboard?.campaignSummary.zonesVisited ?? 0}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    ZONES VISITED
                  </span>
                </div>
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                    {formatDurationHHMMSS(dashboard?.campaignSummary.totalCampaignSecs ?? 0)}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    CAMPAIGN TIME
                  </span>
                </div>
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                    {formatDurationMMSS(dashboard?.campaignSummary.avgZoneSecs ?? 0)}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    AVG ZONE SPLIT
                  </span>
                </div>
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span
                    className={`text-[16px] font-semibold tabular-nums ${
                      (dashboard?.campaignSummary.totalDeaths ?? 0) > 0
                        ? "text-[#E05A5A]"
                        : "text-[#EDE5D5]"
                    }`}
                  >
                    {dashboard?.campaignSummary.totalDeaths ?? 0}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    CAMPAIGN DEATHS
                  </span>
                </div>
              </div>
            </PoePanel>

            {/* Campaign Splits Table */}
            <PoePanel variant="recessed" className="poe-card flex flex-1 flex-col">
              <div className="grid grid-cols-[1.6fr_92px_104px_80px_130px] items-center border-b border-[#2A251F] px-3 pb-2 text-[12px] font-medium text-[#857C6E]">
                <span>Campaign Zone</span>
                <span className="text-center">Area level</span>
                <span className="text-center">Time spent</span>
                <span className="text-center">Deaths</span>
                <span className="text-right">Entered</span>
              </div>

              {(dashboard?.campaignRuns.length ?? 0) === 0 ? (
                <div className="flex min-h-[200px] flex-1 flex-col items-center justify-center p-6 text-center">
                  <Compass className="mb-2.5 h-7 w-7 text-[#6E5D42]" />
                  <p className="text-[13px] font-medium text-[#C5BCB0]">
                    No campaign zone splits recorded yet
                  </p>
                  <p className="mt-1 max-w-[440px] text-[12px] text-[#857C6E]">
                    Walk through Acts 1–6 with{" "}
                    <code className="text-[#C5BCB0]">Client.txt</code> configured to log exact
                    per-zone timings and auto-advance the Campaign Guide.
                  </p>
                </div>
              ) : (
                <div className="mt-1.5 flex max-h-[380px] flex-col gap-1 overflow-y-auto pr-1">
                  {dashboard!.campaignRuns.map((run) => (
                    <div
                      key={run.id}
                      className="poe-ledger-row grid grid-cols-[1.6fr_92px_104px_80px_130px] items-center border border-[#24201B] bg-[#1F1C18] px-3 py-2 text-[12.5px]"
                    >
                      <div className="flex items-center gap-2">
                        <span className="font-semibold text-[#EDE5D5]">{run.mapName}</span>
                        {run.endedAt === null && (
                          <GainBadge variant="gain" className="text-[9.5px]">
                            LIVE
                          </GainBadge>
                        )}
                      </div>
                      <span className="text-center text-[#C5BCB0] tabular-nums">
                        {run.areaLevel > 0 ? run.areaLevel : "—"}
                      </span>
                      <span className="text-center font-medium text-[#EDE5D5] tabular-nums">
                        {formatDurationMMSS(run.durationSecs)}
                      </span>
                      <span
                        className={`text-center tabular-nums ${
                          run.deaths > 0 ? "text-[#E05A5A]" : "text-[#C5BCB0]"
                        }`}
                      >
                        {run.deaths > 0 ? (
                          <span className="inline-flex items-center gap-1">
                            <Skull className="h-3 w-3" />
                            {run.deaths}
                          </span>
                        ) : (
                          0
                        )}
                      </span>
                      <span className="text-right text-[11.5px] text-[#857C6E] tabular-nums">
                        {formatSyncTimestamp(run.startedAt)}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </PoePanel>
          </>
        )}

        {activeTab === "leveling" && (
          <>
            {/* Leveling KPI Strip */}
            <PoePanel variant="recessed" className="poe-card">
              <div className="poe-strip flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-[14px] font-semibold text-[#EDE5D5]">
                  Leveling Milestones &amp; Splits
                </h2>
                <span className="text-[11px] text-[#857C6E]">
                  Parsed from Client.txt level-ups · Exact XP bar/Gold not in Client.txt
                </span>
              </div>

              <div className="mt-3 grid grid-cols-2 gap-2.5 sm:grid-cols-4">
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                    {dashboard?.levelingSummary.highestLevel ?? "—"}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    HIGHEST LEVEL
                  </span>
                </div>
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                    {dashboard?.levelingSummary.levelsLogged ?? 0}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    LEVEL-UPS LOGGED
                  </span>
                </div>
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                    {dashboard?.levelingSummary.avgSecsPerLevel !== null &&
                    dashboard?.levelingSummary.avgSecsPerLevel !== undefined
                      ? formatDurationMMSS(dashboard.levelingSummary.avgSecsPerLevel)
                      : "—"}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    AVG TIME / LEVEL
                  </span>
                </div>
                <div className="poe-inset flex flex-col items-center border border-[#2A251F] bg-[#1F1C18] px-3 py-3 text-center">
                  <span className="text-[16px] font-semibold text-[#74DF84] tabular-nums">
                    {dashboard?.levelingSummary.fastestSplitSecs !== null &&
                    dashboard?.levelingSummary.fastestSplitSecs !== undefined
                      ? formatDurationMMSS(dashboard.levelingSummary.fastestSplitSecs)
                      : "—"}
                  </span>
                  <span className="mt-0.5 text-[10px] tracking-[0.08em] text-[#857C6E] uppercase">
                    FASTEST SPLIT
                  </span>
                </div>
              </div>
            </PoePanel>

            {/* Leveling Splits Table */}
            <PoePanel variant="recessed" className="poe-card flex flex-1 flex-col">
              <div className="grid grid-cols-[76px_1.2fr_1.1fr_1.3fr_96px_104px_124px] items-center border-b border-[#2A251F] px-3 pb-2 text-[12px] font-medium text-[#857C6E]">
                <span>Level</span>
                <span>Character</span>
                <span>Class</span>
                <span>Zone</span>
                <span className="text-center">Split</span>
                <span className="text-center">Elapsed</span>
                <span className="text-right">Recorded</span>
              </div>

              {(dashboard?.levelingSplits.length ?? 0) === 0 ? (
                <div className="flex min-h-[200px] flex-1 flex-col items-center justify-center p-6 text-center">
                  <Sparkles className="mb-2.5 h-7 w-7 text-[#6E5D42]" />
                  <p className="text-[13px] font-medium text-[#C5BCB0]">
                    No level-up events recorded yet
                  </p>
                  <p className="mt-1 max-w-[440px] text-[12px] text-[#857C6E]">
                    Each time PoE 2 writes{" "}
                    <code className="text-[#C5BCB0]">Character (Class) is now level N</code> to{" "}
                    <code className="text-[#C5BCB0]">Client.txt</code>, ExileVault II records your
                    exact split time and zone automatically.
                  </p>
                </div>
              ) : (
                <div className="mt-1.5 flex max-h-[380px] flex-col gap-1 overflow-y-auto pr-1">
                  {dashboard!.levelingSplits.map((row) => (
                    <div
                      key={row.id}
                      className="poe-ledger-row grid grid-cols-[76px_1.2fr_1.1fr_1.3fr_96px_104px_124px] items-center border border-[#24201B] bg-[#1F1C18] px-3 py-2 text-[12.5px]"
                    >
                      <span className="font-display font-semibold text-[#DFC38E] tabular-nums">
                        Lv. {row.level}
                      </span>
                      <span className="truncate font-medium text-[#EDE5D5]">
                        {row.characterName}
                      </span>
                      <span className="truncate text-[#C5BCB0]">
                        {row.className || "—"}
                      </span>
                      <span className="truncate text-[#C5BCB0]">
                        {row.zoneName || "—"}
                      </span>
                      <span className="text-center tabular-nums">
                        {row.splitSecs !== null ? (
                          <GainBadge variant="gain">
                            +{formatDurationMMSS(row.splitSecs)}
                          </GainBadge>
                        ) : (
                          <span className="text-[#857C6E]">—</span>
                        )}
                      </span>
                      <span className="text-center text-[#C5BCB0] tabular-nums">
                        {formatDurationHHMMSS(row.elapsedSecs)}
                      </span>
                      <span className="text-right text-[11.5px] text-[#857C6E] tabular-nums">
                        {formatSyncTimestamp(row.recordedAt)}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </PoePanel>
          </>
        )}
      </div>
    </div>
  );
}
