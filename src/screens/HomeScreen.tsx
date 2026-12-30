import { useEffect, useState } from "react";
import { Bookmark, Eye, EyeOff, Gem, RefreshCw, Shield, Store } from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { PoeButton, PoeCloseButton, PoeDivider, PoePanel, PoePlate } from "@/components/poe2";
import { MyCharacterPicker } from "@/components/mapping/MyCharacterPicker";
import "@/components/poe2/home.css";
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
import {
  formatCompactNumber,
  formatHomeAmount,
  formatPercentDelta,
  formatSyncTimestamp,
  resolveHomeCardDisplay,
} from "@/lib/formatPrice";
import { useAppStore } from "@/store/useAppStore";
import { useAuthStore } from "@/store/useAuthStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import { useMappingStore } from "@/store/useMappingStore";
import { useMerchantStore } from "@/store/useMerchantStore";
import { useStashStore } from "@/store/useStashStore";
import type { EconomyItemRow } from "@/types/app";

function MarketWatchRow({
  row,
  onClick,
}: {
  row: EconomyItemRow;
  onClick: () => void;
}) {
  const display = resolveHomeCardDisplay(row);
  const isNeutral = Math.abs(display.deltaValue) < 0.005;
  const isPositive = display.deltaValue >= 0;
  return (
    <button
      type="button"
      onClick={onClick}
      title={`${row.name} · 7d change: ${formatPercentDelta(row.change7dPercent)} · Click to inspect in Economy`}
      className="poe-watch-row group"
    >
      <div className="poe-watch-icon">
        <AssetImage
          src={row.iconUrl}
          alt={row.name}
          width={30}
          height={30}
          className="h-[30px] w-[30px] object-contain drop-shadow-[0_1px_3px_rgba(0,0,0,0.9)] transition-transform group-hover:scale-105"
          fallback={<Gem className="h-4 w-4 text-[#6E5D42]" />}
        />
      </div>

      <div className="min-w-0 flex-1">
        <div className="truncate text-[13px] font-medium text-[#EDE5D5]">
          {row.name}
        </div>
        <div className="mt-0.5 flex items-center gap-2.5 text-[12px] tabular-nums">
          <span className="inline-flex items-center gap-1 font-semibold text-[#EDE5D5]">
            <span>{display.priceText}</span>
            <CurrencyGlyph kind={display.currency} size={14} />
          </span>
          <span
            className={`inline-flex items-center gap-1 font-medium ${
              isNeutral
                ? "text-[#ada18e]"
                : isPositive
                  ? "text-[#9dc99d]"
                  : "text-[#ea9388]"
            }`}
          >
            <span>{display.deltaText}</span>
            <CurrencyGlyph kind={display.currency} size={13} />
          </span>
        </div>
      </div>
    </button>
  );
}

export function HomeScreen() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const gameWindow = useAppStore((s) => s.overlayStatus.gameWindow);

  const homeWatch = useEconomyStore((s) => s.homeWatchByLeague[settings.league]);
  const loadingHome = useEconomyStore((s) => Boolean(s.loadingHomeWatch[settings.league]));
  const loadHomeWatch = useEconomyStore((s) => s.loadHomeWatch);
  const setSelectedCategory = useEconomyStore((s) => s.setSelectedCategory);

  const authStatus = useAuthStore((s) => s.status);
  const stashSetup = useStashStore((s) => s.setup);
  const stashSessionDelta = useStashStore((s) => s.sessionDelta);
  const stashSyncing = useStashStore((s) => s.syncing);
  const loadStashLeague = useStashStore((s) => s.loadLeague);
  const syncStashNow = useStashStore((s) => s.syncNow);
  const merchantTrades = useMerchantStore((s) => s.trades);
  const merchantAnalytics = useMerchantStore((s) => s.analytics);
  const loadMerchantAll = useMerchantStore((s) => s.loadAll);

  const mappingDash = useMappingStore((s) => s.dashboard);
  const logStatus = useMappingStore((s) => s.logStatus);
  const hydrateMapping = useMappingStore((s) => s.hydrate);

  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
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

  useEffect(() => {
    void loadStashLeague(settings.league);
    void loadMerchantAll(settings.league);
    void hydrateMapping(settings.league);
  }, [settings.league, loadStashLeague, loadMerchantAll, hydrateMapping]);

  const isSessionPaused = Boolean(mappingDash?.liveState.sessionPaused ?? true);
  const pauseLabel =
    mappingDash?.liveState.sessionPauseReason === "idle" ? "Paused · Idle" : "Paused · Offline";
  const isSessionTicking = Boolean(mappingDash?.selectedSession?.active && !isSessionPaused);

  useEffect(() => {
    if (!isSessionTicking) return;
    setNowSec(Math.floor(Date.now() / 1000));
    const id = setInterval(() => setNowSec(Math.floor(Date.now() / 1000)), 1000);
    return () => clearInterval(id);
  }, [isSessionTicking]);

  const hasClientLog = settings.clientTxtPath.trim().length > 0;
  const charProfile = mappingDash?.characterProfile ?? null;
  const liveState = mappingDash?.liveState ?? null;
  const mappingSummary = mappingDash?.mappingSummary ?? null;
  const recentMaps = mappingDash?.mapRuns.slice(0, 5) ?? [];

  const hasSessionActivity = Boolean(
    (mappingSummary &&
      (mappingSummary.mapsCompleted > 0 || mappingSummary.activeMapCount > 0)) ||
      (liveState && liveState.locationKind !== "idle") ||
      stashSessionDelta?.latestSnapshotId,
  );

  const sessionElapsed = (() => {
    const sess = mappingDash?.selectedSession;
    if (!sess) return stashSessionDelta?.elapsedSecs ?? 0;
    if (!sess.active) return mappingSummary?.sessionElapsedSecs ?? sess.activeElapsedSecs ?? 0;
    const base =
      liveState?.activeSessionElapsedSecs ??
      sess.activeElapsedSecs ??
      mappingSummary?.sessionElapsedSecs ??
      0;
    if (isSessionPaused || !liveState?.snapshotGeneratedAt) return base;
    return base + Math.max(0, nowSec - liveState.snapshotGeneratedAt);
  })();

  const effectiveCurrencyHr =
    mappingSummary?.currencyExaltPerHour ??
    (stashSessionDelta && stashSessionDelta.elapsedSecs >= 60
      ? stashSessionDelta.exaltPerHour
      : null);

  const heroName =
    charProfile?.characterName ||
    (authStatus.connected && authStatus.accountName ? authStatus.accountName : "Exile");
  const portraitCtx = {
    league: settings.league,
    characterName: charProfile?.characterName ?? null,
    observedClassName: charProfile?.className ?? null,
    pinConflict: Boolean(mappingDash?.pinConflict),
  };
  const heroArt = resolveCharacterPortrait(portraitCtx, classOverrideRec);

  const openItemInEconomy = (row: EconomyItemRow) => {
    setSelectedCategory(row.category || "currency");
    setActiveRoute("economy");
  };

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
  };

  const favorites = homeWatch?.favorites ?? [];
  const topMovers = homeWatch?.topMovers ?? [];
  const bottomMovers = homeWatch?.bottomMovers ?? [];

  return (
    <div className="poe-home poe-scroll">
      <section className="poe-hero">
        <div
          aria-hidden="true"
          className="poe-hero-art pointer-events-none"
          style={{
            maskImage:
              "linear-gradient(90deg, transparent 0%, rgba(0,0,0,0.88) 24%, rgba(0,0,0,0.88) 76%, transparent 100%)",
            WebkitMaskImage:
              "linear-gradient(90deg, transparent 0%, rgba(0,0,0,0.88) 24%, rgba(0,0,0,0.88) 76%, transparent 100%)",
          }}
        >
          <AssetImage
            src={heroArt.splashUrl}
            fallbackUrls={heroArt.parentSplashUrl ? [heroArt.parentSplashUrl] : undefined}
            alt=""
            loading="eager"
            className="h-full w-full object-cover object-[50%_22%] opacity-90"
          />
          <div
            className="absolute inset-0"
            style={{
              background:
                "linear-gradient(180deg, rgba(22,20,18,0.18) 0%, rgba(22,20,18,0.19) 65%, rgba(22,20,18,0.92) 100%)",
            }}
          />
        </div>

        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              "radial-gradient(ellipse 46% 120% at 72% 45%, rgba(110,93,66,0.14) 0%, transparent 72%)",
          }}
        />

        <div className="poe-hero-content">
          <div className="flex min-w-0 items-center gap-4">
            <div className="relative flex shrink-0 flex-col items-center">
              <button
                type="button"
                onClick={() => setClassPickerOpen((v) => !v)}
                title={`Class / Ascendancy: ${heroArt.displayLabel} (click to switch splash art)`}
                aria-expanded={classPickerOpen}
                className="poe-medallion"
              >
                <div>
                  <AssetImage
                    src={heroArt.crestUrl}
                    alt={`${heroArt.displayLabel} medallion`}
                    width={40}
                    height={40}
                    loading="eager"
                    className="h-[40px] w-[40px] object-cover object-top scale-105 brightness-110 contrast-105"
                    fallback={<Shield className="h-5 w-5 text-[#A48B62]" />}
                  />
                </div>
              </button>
              <PoePlate tone="currency" className="poe-level">
                {charProfile?.level ? `Lv. ${charProfile.level}` : "Lv. —"}
              </PoePlate>
              {charProfile && (
                <div className="mt-0.5 flex items-center gap-1 text-[9.5px] text-[#9E9382]">
                  <span>{heroArt.mode === "manual" ? "Art: Manual" : "Art: Auto"}</span>
                  {heroArt.mode === "manual" && (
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
                <PoePanel variant="recessed" className="poe-class-picker">
                  <div className="poe-section-strip font-poe">
                    <span>Class / Ascendancy Art ({heroArt.mode === "manual" ? "Manual" : "Auto"})</span>
                    <PoeCloseButton aria-label="Close class selection" onClick={() => setClassPickerOpen(false)} />
                  </div>
                  <div className="flex max-h-[260px] flex-col gap-0.5 overflow-y-auto text-[11.5px]">
                    <button
                      type="button"
                      onClick={() => {
                        setScopedClassOverride(null, portraitCtx);
                        setClassPickerOpen(false);
                      }}
                      className={`px-2 py-1 text-left transition-colors ${
                        heroArt.mode === "auto"
                          ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                          : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                      }`}
                    >
                      Auto (from Client.txt{charProfile?.className ? `: ${charProfile.className}` : ""})
                    </button>
                    {!charProfile && (
                      <div className="px-2 py-1 text-[10px] text-[#857C6E]">
                        Confirm a character first to save a per-character manual portrait choice.
                      </div>
                    )}
                    <div className="mt-1 px-2 text-[9.5px] font-semibold tracking-wider text-[#ada18e] uppercase">
                      Base Classes (Unascended)
                    </div>
                    {POE2_BASE_CLASSES.map((c) => (
                      <button
                        key={c.id}
                        type="button"
                        disabled={!charProfile}
                        onClick={() => {
                          setScopedClassOverride(c.name, portraitCtx);
                          setClassPickerOpen(false);
                        }}
                        className={`px-2 py-1 text-left transition-colors disabled:opacity-45 ${
                          heroArt.mode === "manual" && heroArt.manualClassName === c.name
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
                        disabled={!charProfile}
                        onClick={() => {
                          setScopedClassOverride(a.name, portraitCtx);
                          setClassPickerOpen(false);
                        }}
                        className={`px-2 py-1 text-left transition-colors disabled:opacity-45 ${
                          heroArt.mode === "manual" && heroArt.manualClassName === a.name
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
              <h1 className="truncate">
                Welcome back, {heroName}!
              </h1>
              <p>
                {liveState?.currentZoneName
                  ? `Currently in ${liveState.currentZoneName}${liveState.currentAreaLevel ? ` (Area Lv. ${liveState.currentAreaLevel})` : ""} · ${settings.league}`
                  : hasClientLog
                    ? `Ready for your next adventure in ${settings.league}?`
                    : "Ready for your next adventure? Configure Client.txt in Settings to start tracking."}
              </p>
              <div className="mt-2">
                <MyCharacterPicker league={settings.league} compact />
              </div>
            </div>
          </div>

          <div className="poe-hero-actions">
            <PoeButton
              size="sm"
              variant={wealthHudOpen ? "iron" : "bronze"}
              aria-pressed={wealthHudOpen}
              onClick={() => void handleToggleWealthHud()}
              title={
                wealthHudOpen
                  ? "Hide Currency/h HUD card (tracking stays active)"
                  : "Reopen Currency/h HUD card"
              }
            >
              {wealthHudOpen ? (
                <Eye className="h-3 w-3 text-[#9dc99d]" />
              ) : (
                <EyeOff className="h-3 w-3" />
              )}
              <span>{wealthHudOpen ? "Currency/h HUD" : "Reopen Currency/h HUD"}</span>
            </PoeButton>
            <PoePlate tone={gameWindow.detected || logStatus?.watching ? "gem" : "iron"}>
              {gameWindow.detected
                ? "Path of Exile 2 Active"
                : logStatus?.watching
                  ? "Client.txt Live"
                  : "Waiting for PoE 2"}
            </PoePlate>
          </div>
        </div>
      </section>

      {/* Main Content Stack */}
      <div className="poe-dashboard">
        <PoePanel variant="obsidian" className="poe-home-panel">
          <div className="poe-section-strip">
            <div className="flex items-center gap-2">
              <h2 className="font-poe">Session Summary</h2>
              {mappingDash?.selectedSession?.active && isSessionPaused && (
                <PoePlate tone="unique">{pauseLabel}</PoePlate>
              )}
              {liveState && liveState.locationKind !== "idle" && liveState.currentZoneName && (
                <PoePlate tone={liveState.locationKind === "hideout" ? "gold" : liveState.locationKind === "town" ? "iron" : "gem"}>
                  {liveState.locationKind === "hideout"
                    ? "In Hideout"
                    : liveState.currentZoneName}
                </PoePlate>
              )}
            </div>
            <PoeButton
              size="xs"
              onClick={() => setActiveRoute("character")}
            >
              {hasSessionActivity ? "Open Mapping Analytics" : hasClientLog ? "Client.txt Linked" : "Configure Client.txt"}
            </PoeButton>
          </div>

          {hasSessionActivity ? (
            <div className="poe-session-grid">
              <div className="poe-stat">
                <div className="text-[10px] font-medium tracking-wider text-[#ada18e] uppercase">
                  Session Duration
                </div>
                <div className="mt-0.5 text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                  {formatDurationHHMMSS(sessionElapsed)}
                </div>
              </div>

              <div className="poe-stat">
                <div className="text-[10px] font-medium tracking-wider text-[#ada18e] uppercase">
                  Maps · Pace
                </div>
                <div className="mt-0.5 flex items-baseline gap-1.5 text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                  <span>{mappingSummary?.mapsCompleted ?? 0}</span>
                  <span className="text-[11.5px] font-normal text-[#A48B62]">
                    ({(mappingSummary?.mapsPerHour ?? 0).toFixed(1)}/h)
                  </span>
                </div>
              </div>

              <div className="poe-stat">
                <div className="text-[10px] font-medium tracking-wider text-[#ada18e] uppercase">
                  Hideout %
                </div>
                <div className="mt-0.5 text-[16px] font-semibold text-[#C5BCB0] tabular-nums">
                  {(mappingSummary?.hideoutPct ?? 0).toFixed(1)}%
                </div>
              </div>

              <div className="poe-stat">
                <div className="text-[10px] font-medium tracking-wider text-[#ada18e] uppercase">
                  Currency / Hr
                </div>
                <div
                  className={`mt-0.5 flex items-center gap-1 text-[16px] font-semibold tabular-nums ${
                    effectiveCurrencyHr === null
                      ? "text-[#ada18e]"
                      : effectiveCurrencyHr >= 0
                        ? "text-[#9dc99d]"
                        : "text-[#E05A5A]"
                  }`}
                >
                  {effectiveCurrencyHr !== null ? (
                    <>
                      <span>
                        {effectiveCurrencyHr >= 0 ? "+" : ""}
                        {formatCompactNumber(effectiveCurrencyHr)}
                      </span>
                      <CurrencyGlyph kind="exalt" size={14} />
                      <span className="text-[11px] font-normal text-[#ada18e]">/h</span>
                    </>
                  ) : (
                    <span>—</span>
                  )}
                </div>
              </div>
            </div>
          ) : (
            <p className="poe-home-empty">
              Start playing to see where you spend your time.
            </p>
          )}
        </PoePanel>

        <PoePanel variant="obsidian" className="poe-home-panel">
          <div className="poe-section-strip">
            <h2 className="font-poe">Map History</h2>
            <PoeButton
              size="xs"
              onClick={() => setActiveRoute("character")}
            >
              View Mapping Summary
            </PoeButton>
          </div>

          {recentMaps.length > 0 ? (
            <div className="poe-map-log">
              {recentMaps.map((run) => (
                <div
                  key={run.id}
                  className="poe-map-row"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="truncate font-medium text-[#EDE5D5]">{run.mapName}</span>
                    {run.endedAt === null && (
                      <PoePlate tone="gem">
                        LIVE
                      </PoePlate>
                    )}
                  </div>
                  <span className="text-center text-[#ada18e] tabular-nums">
                    {run.areaLevel > 0 ? `Lv.${run.areaLevel}` : "—"}
                  </span>
                  <span className="text-center font-medium text-[#C5BCB0] tabular-nums">
                    {formatDurationMMSS(run.durationSecs)}
                  </span>
                  <span
                    className={`text-center tabular-nums ${
                      run.deaths > 0 ? "text-[#E05A5A]" : "text-[#ada18e]"
                    }`}
                  >
                    {run.deaths} {run.deaths === 1 ? "death" : "deaths"}
                  </span>
                  <div className="flex justify-end tabular-nums">
                    {run.netCurrencyExalt !== null ? (
                      <span
                        className={`inline-flex items-center gap-1 font-medium ${
                          run.netCurrencyExalt >= 0 ? "text-[#9dc99d]" : "text-[#E05A5A]"
                        }`}
                      >
                        {run.netCurrencyExalt >= 0 ? "+" : ""}
                        {formatCompactNumber(run.netCurrencyExalt)}
                        <CurrencyGlyph kind="exalt" size={12} />
                      </span>
                    ) : (
                      <span className="text-[#ada18e]">—</span>
                    )}
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <p className="poe-home-empty">
              Complete a map to see it here.
            </p>
          )}
        </PoePanel>

        <div className="poe-ledgers">
          {/* Stash Summary Card */}
          <PoePanel variant="recessed" className="poe-home-panel">
            <div className="poe-section-strip">
              <div className="flex items-center gap-2">
                <h2 className="font-poe">Stash</h2>
                <PoePlate tone="currency">{stashSetup.presetName}</PoePlate>
              </div>
              <div className="flex items-center gap-2.5">
                <span className="text-[11.5px] text-[#ada18e] tabular-nums">
                  {stashSessionDelta?.latestCapturedAt
                    ? formatSyncTimestamp(stashSessionDelta.latestCapturedAt)
                    : "Not synced"}
                </span>
                <PoeButton
                  size="xs"
                  disabled={stashSyncing}
                  onClick={() => {
                    if (authStatus.connected || stashSessionDelta?.latestSnapshotId) {
                      void syncStashNow(settings.league, false);
                    } else {
                      setActiveRoute("stash");
                    }
                  }}
                  title="Refresh Stash Snapshot"
                  className="poe-refresh"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${stashSyncing ? "animate-spin text-[#DFC38E]" : ""}`} />
                </PoeButton>
              </div>
            </div>

            <div className="poe-stash-value">
              <div className="flex items-center gap-2 poe-number text-[22px] font-semibold text-[#EDE5D5] tabular-nums">
                <span>
                  {stashSessionDelta?.latestSnapshotId
                    ? formatHomeAmount(stashSessionDelta.latestValueExalt)
                    : "0"}
                </span>
                <CurrencyGlyph kind="exalt" size={20} />
                {stashSessionDelta && stashSessionDelta.latestValueDivine >= 0.1 && (
                  <span className="ml-1 inline-flex items-center gap-1 text-[14px] font-normal text-[#C5BCB0]">
                    ({formatCompactNumber(stashSessionDelta.latestValueDivine)}
                    <CurrencyGlyph kind="divine" size={14} />)
                  </span>
                )}
              </div>
              <span className="mt-0.5 text-[10px] font-medium tracking-[0.12em] text-[#ada18e] uppercase">
                Current Value
              </span>
            </div>

            <PoeDivider />
            <div className="flex justify-center">
              <PoeButton
                variant="bronze"
                size="xs"
                onClick={() => setActiveRoute("stash")}
              >
                See all stash items
              </PoeButton>
            </div>
          </PoePanel>

          {/* Merchant Ledger Summary Snippet */}
          <PoePanel variant="recessed" className="poe-home-panel">
            <div className="poe-section-strip">
              <div className="flex items-center gap-2">
                <Store className="h-4 w-4 text-[#A48B62]" />
                <h2 className="font-poe">Merchant Ledger</h2>
              </div>
              <PoeButton
                size="xs"
                onClick={() => setActiveRoute("trade")}
              >
                Open Merchant History
              </PoeButton>
            </div>

            {merchantTrades.length > 0 && merchantAnalytics ? (
              <div className="mt-3 flex flex-1 flex-col justify-between gap-2.5">
                <div className="grid grid-cols-3 gap-2 text-center tabular-nums">
                  <div className="poe-stat">
                    <div className="text-[10px] tracking-wider text-[#ada18e] uppercase">Sales</div>
                    <div className="mt-0.5 text-[14px] font-semibold text-[#9dc99d]">
                      {formatCompactNumber(merchantAnalytics.totalSalesExalt)} Ex
                    </div>
                  </div>
                  <div className="poe-stat">
                    <div className="text-[10px] tracking-wider text-[#ada18e] uppercase">Spent</div>
                    <div className="mt-0.5 text-[14px] font-semibold text-[#D99B38]">
                      {formatCompactNumber(merchantAnalytics.totalSpentExalt)} Ex
                    </div>
                  </div>
                  <div className="poe-stat">
                    <div className="text-[10px] tracking-wider text-[#ada18e] uppercase">Net</div>
                    <div
                      className={`mt-0.5 text-[14px] font-semibold ${
                        merchantAnalytics.netProfitExalt >= 0
                          ? "text-[#9dc99d]"
                          : "text-[#E05A5A]"
                      }`}
                    >
                      {merchantAnalytics.netProfitExalt >= 0 ? "+" : ""}
                      {formatCompactNumber(merchantAnalytics.netProfitExalt)} Ex
                    </div>
                  </div>
                </div>

                <div className="flex flex-col gap-1">
                  {merchantTrades.slice(0, 2).map((t) => (
                    <div
                      key={t.id}
                      className="flex items-center justify-between text-[11.5px] text-[#C5BCB0]"
                    >
                      <div className="flex min-w-0 items-center gap-1.5">
                        <PoePlate tone={t.direction === "sell" ? "gem" : "gold"}>
                          {t.direction === "sell" ? "SELL" : "BUY"}
                        </PoePlate>
                        <span className="truncate">{t.itemName}</span>
                      </div>
                      <span className="shrink-0 font-medium text-[#EDE5D5] tabular-nums">
                        {formatCompactNumber(t.priceAmount)} {t.priceCurrency}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            ) : (
              <div className="poe-home-empty">
                <p className="text-[12.5px] text-[#ada18e]">
                  Sync GGG Merchant sales or log purchases ({settings.hotkeys.purchaseCapture}) to
                  track net trade profit.
                </p>
              </div>
            )}
          </PoePanel>
        </div>

        <section className="poe-watch">
          {/* Favorites */}
          <PoePanel variant="recessed" className="poe-home-panel">
            <div className="poe-section-strip">
              <h2 className="font-poe">Favorites</h2>
              {homeWatch?.fetchedAt && (
                <span className="text-[10.5px] text-[#ada18e] tabular-nums">
                  {formatSyncTimestamp(homeWatch.fetchedAt)}
                </span>
              )}
            </div>

            <div className="poe-watch-body">
              {favorites.length > 0 ? (
                favorites.slice(0, 3).map((row) => (
                  <MarketWatchRow
                    key={`${row.category}::${row.id}`}
                    row={row}
                    onClick={() => openItemInEconomy(row)}
                  />
                ))
              ) : (
                <div className="poe-home-empty">
                  <p className="text-[12.5px] text-[#ada18e]">
                    Bookmark items in Economy to pin live prices here.
                  </p>
                </div>
              )}

              <div className="flex justify-center pt-1.5">
                <PoeButton
                  variant="bronze"
                  onClick={() => {
                    setSelectedCategory("currency");
                    setActiveRoute("economy");
                  }}
                >
                  <Bookmark className="h-3.5 w-3.5 text-[#A48B62]" />
                  <span>Add more favorites</span>
                </PoeButton>
              </div>
            </div>
          </PoePanel>

          {/* Top Movers */}
          <PoePanel variant="recessed" className="poe-home-panel">
            <div className="poe-section-strip">
              <h2 className="font-poe">Top movers</h2>
              <div className="flex items-center gap-2">
                <span className="text-[10.5px] text-[#9dc99d]/85">7d ▲</span>
                <PoeButton
                  size="xs"
                  disabled={loadingHome}
                  onClick={() => void loadHomeWatch(settings.league, true)}
                  title="Refresh live poe.ninja market watch"
                  className="poe-refresh"
                >
                  <RefreshCw className={`h-3 w-3 ${loadingHome ? "animate-spin text-[#C2A677]" : ""}`} />
                </PoeButton>
              </div>
            </div>

            <div className="poe-watch-body">
              {loadingHome && topMovers.length === 0 ? (
                Array.from({ length: 3 }).map((_, idx) => (
                  <div
                    key={idx}
                    className="poe-watch-placeholder animate-pulse"
                  />
                ))
              ) : topMovers.length > 0 ? (
                topMovers.map((row) => (
                  <MarketWatchRow
                    key={`top::${row.category}::${row.id}`}
                    row={row}
                    onClick={() => openItemInEconomy(row)}
                  />
                ))
              ) : (
                <div className="poe-home-empty">
                  <p className="text-[12.5px] text-[#ada18e]">
                    {homeWatch?.warning ?? `No 7-day gainers found for ${settings.league}.`}
                  </p>
                </div>
              )}
            </div>
          </PoePanel>

          {/* Bottom Movers */}
          <PoePanel variant="recessed" className="poe-home-panel">
            <div className="poe-section-strip">
              <h2 className="font-poe">Bottom movers</h2>
              <span className="text-[10.5px] text-[#E05A5A]/85">7d ▼</span>
            </div>

            <div className="poe-watch-body">
              {loadingHome && bottomMovers.length === 0 ? (
                Array.from({ length: 3 }).map((_, idx) => (
                  <div
                    key={idx}
                    className="poe-watch-placeholder animate-pulse"
                  />
                ))
              ) : bottomMovers.length > 0 ? (
                bottomMovers.map((row) => (
                  <MarketWatchRow
                    key={`bot::${row.category}::${row.id}`}
                    row={row}
                    onClick={() => openItemInEconomy(row)}
                  />
                ))
              ) : (
                <div className="poe-home-empty">
                  <p className="text-[12.5px] text-[#ada18e]">
                    {homeWatch?.warning ?? `No 7-day decliners found for ${settings.league}.`}
                  </p>
                </div>
              )}
            </div>
          </PoePanel>
        </section>
      </div>
    </div>
  );
}
