import { useEffect, useState } from "react";
import { Bookmark, Eye, EyeOff, Gem, RefreshCw, Shield, Store } from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import {
  CLASS_OVERRIDE_EVENT,
  POE2_ASCENDANCIES,
  POE2_BASE_CLASSES,
  getStoredClassOverride,
  resolveCharacterArt,
  setStoredClassOverride,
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
  const cardTintStyle = isNeutral
    ? { background: "#1B1815" }
    : isPositive
      ? {
          background:
            "linear-gradient(90deg, rgba(46, 108, 56, 0.20) 0%, rgba(24, 52, 30, 0.12) 60%, rgba(18, 24, 19, 0.08) 100%), #161412",
        }
      : {
          background:
            "linear-gradient(90deg, rgba(124, 42, 42, 0.20) 0%, rgba(64, 24, 24, 0.12) 60%, rgba(28, 17, 17, 0.08) 100%), #161412",
        };
  const cardBorderCls = isNeutral
    ? "border-[#2A251F]/90 hover:border-[#4A4033]"
    : isPositive
      ? "border-[#253B29] hover:border-[#3D6344]"
      : "border-[#3B2424] hover:border-[#643838]";
  const iconBgCls = isNeutral
    ? "bg-[#23201C]"
    : isPositive
      ? "bg-[#242E24]/90"
      : "bg-[#2D2020]/90";

  return (
    <button
      type="button"
      onClick={onClick}
      style={cardTintStyle}
      title={`${row.name} · 7d change: ${formatPercentDelta(row.change7dPercent)} · Click to inspect in Economy`}
      className={`group flex h-[54px] w-full items-center gap-3 overflow-hidden rounded-[4px] border pr-3 pl-0 text-left transition-colors ${cardBorderCls}`}
    >
      <div className={`flex h-full w-[48px] shrink-0 items-center justify-center ${iconBgCls}`}>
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
              Math.abs(display.deltaValue) < 0.005
                ? "text-[#857C6E]"
                : isPositive
                  ? "text-[#4EE878]"
                  : "text-[#F25F5F]"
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
  const [classOverride, setClassOverride] = useState<string | null>(() => getStoredClassOverride());
  const [classPickerOpen, setClassPickerOpen] = useState(false);

  useEffect(() => {
    const onSync = () => setClassOverride(getStoredClassOverride());
    window.addEventListener(CLASS_OVERRIDE_EVENT, onSync);
    return () => window.removeEventListener(CLASS_OVERRIDE_EVENT, onSync);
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
  const effectiveClassName = classOverride || charProfile?.className || null;
  const heroArt = resolveCharacterArt(effectiveClassName);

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
    <div className="flex h-full flex-col overflow-y-auto">
      {/* Hero Banner matching 01_home.png */}
      <section className="relative shrink-0 overflow-hidden border-b border-[#2A251F] bg-[#161412] px-6 py-5">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-y-0 right-[8%] w-[460px] max-w-[55%] overflow-hidden"
          style={{
            maskImage:
              "linear-gradient(90deg, transparent 0%, rgba(0,0,0,0.88) 24%, rgba(0,0,0,0.88) 76%, transparent 100%)",
            WebkitMaskImage:
              "linear-gradient(90deg, transparent 0%, rgba(0,0,0,0.88) 24%, rgba(0,0,0,0.88) 76%, transparent 100%)",
          }}
        >
          <AssetImage
            src={heroArt.splashUrl}
            alt=""
            loading="eager"
            className="h-full w-full object-cover object-[50%_20%] opacity-50 saturate-[0.82] contrast-[1.06]"
          />
          <div
            className="absolute inset-0"
            style={{
              background:
                "linear-gradient(180deg, rgba(22,20,18,0.18) 0%, rgba(22,20,18,0.45) 65%, rgba(22,20,18,0.92) 100%)",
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

        <div className="relative z-10 flex items-center justify-between gap-4">
          <div className="flex items-center gap-3.5">
            <div className="relative flex flex-col items-center">
              <button
                type="button"
                onClick={() => setClassPickerOpen((v) => !v)}
                title={`Class / Ascendancy: ${heroArt.displayLabel} (click to switch splash art)`}
                className="relative flex h-[50px] w-[50px] cursor-pointer items-center justify-center rounded-full border-2 border-[#7E6A4A] bg-gradient-to-b from-[#2C241B] to-[#120F0C] shadow-[0_0_16px_rgba(110,93,66,0.26)] transition-colors hover:border-[#C2A46D]"
              >
                <div className="flex h-[42px] w-[42px] items-center justify-center overflow-hidden rounded-full border border-[#4A4033] bg-[#16120F]">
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
              <span className="-mt-1.5 rounded-[3px] border border-[#4A4033] bg-[#141210] px-1.5 py-[1px] font-display text-[10px] font-semibold text-[#EDE5D5] tabular-nums">
                {charProfile?.level ? `Lv. ${charProfile.level}` : "Lv. —"}
              </span>

              {classPickerOpen && (
                <div className="absolute top-[58px] left-0 z-50 w-[236px] rounded-[4px] border border-[#5C4E38] bg-[#141210] p-2 text-left shadow-[0_14px_34px_rgba(0,0,0,0.92)]">
                  <div className="mb-1.5 flex items-center justify-between border-b border-[#2A251F] pb-1 text-[10.5px] font-semibold tracking-wider text-[#A48B62] uppercase">
                    <span>Class / Ascendancy Art</span>
                    <button
                      type="button"
                      onClick={() => setClassPickerOpen(false)}
                      className="text-[#857C6E] hover:text-[#EDE5D5]"
                    >
                      ✕
                    </button>
                  </div>
                  <div className="flex max-h-[260px] flex-col gap-0.5 overflow-y-auto text-[11.5px]">
                    <button
                      type="button"
                      onClick={() => {
                        setStoredClassOverride(null);
                        setClassPickerOpen(false);
                      }}
                      className={`rounded-[2px] px-2 py-1 text-left transition-colors ${
                        !classOverride
                          ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                          : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                      }`}
                    >
                      Auto (from Client.txt{charProfile?.className ? `: ${charProfile.className}` : ""})
                    </button>
                    <div className="mt-1 px-2 text-[9.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                      Base Classes (Unascended)
                    </div>
                    {POE2_BASE_CLASSES.map((c) => (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() => {
                          setStoredClassOverride(c.name);
                          setClassPickerOpen(false);
                        }}
                        className={`rounded-[2px] px-2 py-1 text-left transition-colors ${
                          classOverride === c.name
                            ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                            : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                        }`}
                      >
                        {c.name}
                      </button>
                    ))}
                    <div className="mt-1.5 px-2 text-[9.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                      Ascendancies
                    </div>
                    {POE2_ASCENDANCIES.map((a) => (
                      <button
                        key={a.id}
                        type="button"
                        onClick={() => {
                          setStoredClassOverride(a.name);
                          setClassPickerOpen(false);
                        }}
                        className={`rounded-[2px] px-2 py-1 text-left transition-colors ${
                          classOverride === a.name
                            ? "bg-[#3E362A] font-semibold text-[#EDE5D5]"
                            : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                        }`}
                      >
                        {a.name}
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>

            <div>
              <h1 className="font-display text-[27px] font-semibold leading-tight tracking-wide text-[#EDE5D5] drop-shadow-[0_2px_8px_rgba(0,0,0,0.85)]">
                Welcome back, {heroName}!
              </h1>
              <p className="mt-0.5 text-[13px] text-[#9E9485]">
                {liveState?.currentZoneName
                  ? `Currently in ${liveState.currentZoneName}${liveState.currentAreaLevel ? ` (Area Lv. ${liveState.currentAreaLevel})` : ""} · ${settings.league}`
                  : hasClientLog
                    ? `Ready for your next adventure in ${settings.league}?`
                    : "Ready for your next adventure? Configure Client.txt in Settings to start tracking."}
              </p>
            </div>
          </div>

          <div className="hidden items-center gap-2 md:flex">
            <button
              type="button"
              onClick={() => void handleToggleWealthHud()}
              title={
                wealthHudOpen
                  ? "Hide Currency/h HUD card (tracking stays active)"
                  : "Reopen Currency/h HUD card"
              }
              className={`inline-flex items-center gap-1.5 rounded-[3px] border px-2.5 py-1 text-[11.5px] backdrop-blur-[2px] transition-colors ${
                wealthHudOpen
                  ? "border-[#362F26] bg-[#110F0D]/90 text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                  : "border-[#593E20] bg-[#241A10]/90 text-[#D99B38] hover:border-[#8C7653]"
              }`}
            >
              {wealthHudOpen ? (
                <Eye className="h-3 w-3 text-[#74DF84]" />
              ) : (
                <EyeOff className="h-3 w-3" />
              )}
              <span>{wealthHudOpen ? "Currency/h HUD" : "Reopen Currency/h HUD"}</span>
            </button>
            <span className="rounded-[3px] border border-[#362F26] bg-[#110F0D]/90 px-2.5 py-1 text-[11.5px] text-[#C5BCB0] backdrop-blur-[2px]">
              {settings.league}
            </span>
            <span
              className={`rounded-[3px] border px-2.5 py-1 text-[11.5px] backdrop-blur-[2px] ${
                gameWindow.detected || logStatus?.watching
                  ? "border-[#294D33] bg-[#1A3020]/90 text-[#74DF84]"
                  : "border-[#2A251F] bg-[#110F0D]/90 text-[#857C6E]"
              }`}
            >
              {gameWindow.detected
                ? "Path of Exile 2 Active"
                : logStatus?.watching
                  ? "Client.txt Live"
                  : "Waiting for PoE 2"}
            </span>
          </div>
        </div>
      </section>

      {/* Main Content Stack */}
      <div className="flex flex-1 flex-col gap-3.5 p-5">
        {/* Session Summary Card matching 01_home.png */}
        <section className="rounded-[4px] border border-[#2A251F] bg-[#161412] px-4 py-3.5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Session Summary</h2>
              {mappingDash?.selectedSession?.active && isSessionPaused && (
                <GainBadge variant="warn">{pauseLabel}</GainBadge>
              )}
              {liveState && liveState.locationKind !== "idle" && liveState.currentZoneName && (
                <GainBadge
                  variant={
                    liveState.locationKind === "hideout"
                      ? "warn"
                      : liveState.locationKind === "town"
                        ? "neutral"
                        : "gain"
                  }
                >
                  {liveState.locationKind === "hideout"
                    ? "In Hideout"
                    : liveState.currentZoneName}
                </GainBadge>
              )}
            </div>
            <button
              type="button"
              onClick={() => setActiveRoute("character")}
              className="text-[11.5px] text-[#857C6E] underline decoration-[#4A4033] underline-offset-4 transition-colors hover:text-[#EDE5D5]"
            >
              {hasSessionActivity ? "Open Mapping Analytics" : hasClientLog ? "Client.txt Linked" : "Configure Client.txt"}
            </button>
          </div>

          {hasSessionActivity ? (
            <div className="mt-2.5 grid grid-cols-2 gap-2.5 sm:grid-cols-4">
              <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="text-[10px] font-medium tracking-wider text-[#857C6E] uppercase">
                  Session Duration
                </div>
                <div className="mt-0.5 text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                  {formatDurationHHMMSS(sessionElapsed)}
                </div>
              </div>

              <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="text-[10px] font-medium tracking-wider text-[#857C6E] uppercase">
                  Maps · Pace
                </div>
                <div className="mt-0.5 flex items-baseline gap-1.5 text-[16px] font-semibold text-[#EDE5D5] tabular-nums">
                  <span>{mappingSummary?.mapsCompleted ?? 0}</span>
                  <span className="text-[11.5px] font-normal text-[#A48B62]">
                    ({(mappingSummary?.mapsPerHour ?? 0).toFixed(1)}/h)
                  </span>
                </div>
              </div>

              <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="text-[10px] font-medium tracking-wider text-[#857C6E] uppercase">
                  Hideout %
                </div>
                <div className="mt-0.5 text-[16px] font-semibold text-[#C5BCB0] tabular-nums">
                  {(mappingSummary?.hideoutPct ?? 0).toFixed(1)}%
                </div>
              </div>

              <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-3 py-2">
                <div className="text-[10px] font-medium tracking-wider text-[#857C6E] uppercase">
                  Currency / Hr
                </div>
                <div
                  className={`mt-0.5 flex items-center gap-1 text-[16px] font-semibold tabular-nums ${
                    effectiveCurrencyHr === null
                      ? "text-[#857C6E]"
                      : effectiveCurrencyHr >= 0
                        ? "text-[#74DF84]"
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
                      <span className="text-[11px] font-normal text-[#857C6E]">/h</span>
                    </>
                  ) : (
                    <span>—</span>
                  )}
                </div>
              </div>
            </div>
          ) : (
            <p className="mt-2.5 text-[13px] text-[#857C6E]">
              Start playing to see where you spend your time.
            </p>
          )}
        </section>

        {/* Map History Card matching 01_home.png */}
        <section className="rounded-[4px] border border-[#2A251F] bg-[#161412] px-4 py-3.5">
          <div className="flex items-center justify-between">
            <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Map History</h2>
            <button
              type="button"
              onClick={() => setActiveRoute("character")}
              className="text-[11.5px] text-[#857C6E] underline decoration-[#4A4033] underline-offset-4 transition-colors hover:text-[#EDE5D5]"
            >
              View Mapping Summary
            </button>
          </div>

          {recentMaps.length > 0 ? (
            <div className="mt-2.5 flex flex-col gap-1">
              {recentMaps.map((run) => (
                <div
                  key={run.id}
                  className="grid grid-cols-[1.5fr_64px_76px_64px_100px] items-center rounded-[3px] border border-[#24201B] bg-[#1F1C18] px-3 py-1.5 text-[12px]"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="truncate font-medium text-[#EDE5D5]">{run.mapName}</span>
                    {run.endedAt === null && (
                      <GainBadge variant="gain" className="text-[9px]">
                        LIVE
                      </GainBadge>
                    )}
                  </div>
                  <span className="text-center text-[#857C6E] tabular-nums">
                    {run.areaLevel > 0 ? `Lv.${run.areaLevel}` : "—"}
                  </span>
                  <span className="text-center font-medium text-[#C5BCB0] tabular-nums">
                    {formatDurationMMSS(run.durationSecs)}
                  </span>
                  <span
                    className={`text-center tabular-nums ${
                      run.deaths > 0 ? "text-[#E05A5A]" : "text-[#857C6E]"
                    }`}
                  >
                    {run.deaths} {run.deaths === 1 ? "death" : "deaths"}
                  </span>
                  <div className="flex justify-end tabular-nums">
                    {run.netCurrencyExalt !== null ? (
                      <span
                        className={`inline-flex items-center gap-1 font-medium ${
                          run.netCurrencyExalt >= 0 ? "text-[#74DF84]" : "text-[#E05A5A]"
                        }`}
                      >
                        {run.netCurrencyExalt >= 0 ? "+" : ""}
                        {formatCompactNumber(run.netCurrencyExalt)}
                        <CurrencyGlyph kind="exalt" size={12} />
                      </span>
                    ) : (
                      <span className="text-[#857C6E]">—</span>
                    )}
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <p className="mt-2.5 text-[13px] text-[#857C6E]">
              Complete a map to see it here.
            </p>
          )}
        </section>

        {/* Stash & Merchant Ledger Row matching 01_home.png */}
        <div className="grid grid-cols-1 gap-3.5 lg:grid-cols-2">
          {/* Stash Summary Card */}
          <section className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] px-4 py-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Stash</h2>
                <span className="rounded-[2px] border border-[#362F26] bg-[#1F1C18] px-1.5 py-0.5 text-[10px] font-medium text-[#A48B62]">
                  {stashSetup.presetName}
                </span>
              </div>
              <div className="flex items-center gap-2.5">
                <span className="text-[11.5px] text-[#857C6E] tabular-nums">
                  {stashSessionDelta?.latestCapturedAt
                    ? formatSyncTimestamp(stashSessionDelta.latestCapturedAt)
                    : "Not synced"}
                </span>
                <button
                  type="button"
                  disabled={stashSyncing}
                  onClick={() => {
                    if (authStatus.connected || stashSessionDelta?.latestSnapshotId) {
                      void syncStashNow(settings.league, false);
                    } else {
                      setActiveRoute("stash");
                    }
                  }}
                  title="Refresh Stash Snapshot"
                  className="flex h-7 w-7 items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${stashSyncing ? "animate-spin text-[#DFC38E]" : ""}`} />
                </button>
              </div>
            </div>

            <div className="mt-3 flex flex-col items-center justify-center rounded-[3px] border border-[#2A251F]/80 bg-[#27231E]/85 py-3.5">
              <div className="flex items-center gap-2 font-display text-[22px] font-semibold text-[#EDE5D5] tabular-nums">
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
              <span className="mt-0.5 text-[10px] font-medium tracking-[0.12em] text-[#857C6E] uppercase">
                Current Value
              </span>
            </div>

            <div className="mt-2.5 flex justify-center">
              <button
                type="button"
                onClick={() => setActiveRoute("stash")}
                className="text-[12px] text-[#C5BCB0] underline decoration-[#6E5D42] underline-offset-4 transition-colors hover:text-[#EDE5D5]"
              >
                See all stash items
              </button>
            </div>
          </section>

          {/* Merchant Ledger Summary Snippet */}
          <section className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] px-4 py-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Store className="h-4 w-4 text-[#A48B62]" />
                <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Merchant Ledger</h2>
              </div>
              <button
                type="button"
                onClick={() => setActiveRoute("trade")}
                className="text-[11.5px] text-[#857C6E] underline decoration-[#4A4033] underline-offset-4 transition-colors hover:text-[#EDE5D5]"
              >
                Open Merchant History
              </button>
            </div>

            {merchantTrades.length > 0 && merchantAnalytics ? (
              <div className="mt-3 flex flex-1 flex-col justify-between gap-2.5">
                <div className="grid grid-cols-3 gap-2 text-center tabular-nums">
                  <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2 py-2">
                    <div className="text-[10px] tracking-wider text-[#857C6E] uppercase">Sales</div>
                    <div className="mt-0.5 text-[14px] font-semibold text-[#74DF84]">
                      {formatCompactNumber(merchantAnalytics.totalSalesExalt)} Ex
                    </div>
                  </div>
                  <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2 py-2">
                    <div className="text-[10px] tracking-wider text-[#857C6E] uppercase">Spent</div>
                    <div className="mt-0.5 text-[14px] font-semibold text-[#D99B38]">
                      {formatCompactNumber(merchantAnalytics.totalSpentExalt)} Ex
                    </div>
                  </div>
                  <div className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2 py-2">
                    <div className="text-[10px] tracking-wider text-[#857C6E] uppercase">Net</div>
                    <div
                      className={`mt-0.5 text-[14px] font-semibold ${
                        merchantAnalytics.netProfitExalt >= 0
                          ? "text-[#74DF84]"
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
                        <GainBadge variant={t.direction === "sell" ? "gain" : "warn"}>
                          {t.direction === "sell" ? "SELL" : "BUY"}
                        </GainBadge>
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
              <div className="mt-3 flex flex-1 flex-col items-center justify-center rounded-[3px] border border-dashed border-[#2A251F] bg-[#12100E]/60 px-4 py-4 text-center">
                <p className="text-[12.5px] text-[#857C6E]">
                  Sync GGG Merchant sales or log purchases ({settings.hotkeys.purchaseCapture}) to
                  track net trade profit.
                </p>
              </div>
            )}
          </section>
        </div>

        {/* 3-Column Live Market Watch Grid matching 01_home.png */}
        <section className="grid grid-cols-1 items-stretch gap-3.5 lg:grid-cols-3">
          {/* Favorites */}
          <div className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
            <div className="flex items-center justify-between">
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Favorites</h2>
              {homeWatch?.fetchedAt && (
                <span className="text-[10.5px] text-[#857C6E] tabular-nums">
                  {formatSyncTimestamp(homeWatch.fetchedAt)}
                </span>
              )}
            </div>

            <div className="mt-3 flex flex-col gap-2">
              {favorites.length > 0 ? (
                favorites.slice(0, 3).map((row) => (
                  <MarketWatchRow
                    key={`${row.category}::${row.id}`}
                    row={row}
                    onClick={() => openItemInEconomy(row)}
                  />
                ))
              ) : (
                <div className="flex flex-col items-center justify-center rounded-[3px] border border-dashed border-[#2A251F] bg-[#12100E]/60 px-4 py-6 text-center">
                  <p className="text-[12.5px] text-[#857C6E]">
                    Bookmark items in Economy to pin live prices here.
                  </p>
                </div>
              )}

              <div className="flex justify-center pt-1.5">
                <button
                  type="button"
                  onClick={() => {
                    setSelectedCategory("currency");
                    setActiveRoute("economy");
                  }}
                  className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#3A332A] bg-[#1F1C18] px-3.5 py-1.5 text-[12px] text-[#EDE5D5] transition-colors hover:border-[#6E5D42] hover:bg-[#2A251F]"
                >
                  <Bookmark className="h-3.5 w-3.5 text-[#A48B62]" />
                  <span>Add more favorites</span>
                </button>
              </div>
            </div>
          </div>

          {/* Top Movers */}
          <div className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
            <div className="flex items-center justify-between">
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Top movers</h2>
              <div className="flex items-center gap-2">
                <span className="text-[10.5px] text-[#6CE07E]/85">7d ▲</span>
                <button
                  type="button"
                  disabled={loadingHome}
                  onClick={() => void loadHomeWatch(settings.league, true)}
                  title="Refresh live poe.ninja market watch"
                  className="rounded p-0.5 text-[#857C6E] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5] disabled:opacity-50"
                >
                  <RefreshCw className={`h-3 w-3 ${loadingHome ? "animate-spin text-[#C2A677]" : ""}`} />
                </button>
              </div>
            </div>

            <div className="mt-3 flex flex-1 flex-col gap-2">
              {loadingHome && topMovers.length === 0 ? (
                Array.from({ length: 3 }).map((_, idx) => (
                  <div
                    key={idx}
                    className="h-[56px] rounded-[4px] border border-[#2A251F]/60 bg-[#1F1C18]/70 animate-pulse"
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
                <div className="flex flex-1 flex-col items-center justify-center rounded-[3px] border border-dashed border-[#2A251F] bg-[#12100E]/60 px-4 py-6 text-center">
                  <p className="text-[12.5px] text-[#857C6E]">
                    {homeWatch?.warning ?? `No 7-day gainers found for ${settings.league}.`}
                  </p>
                </div>
              )}
            </div>
          </div>

          {/* Bottom Movers */}
          <div className="flex flex-col rounded-[4px] border border-[#2A251F] bg-[#161412] p-4">
            <div className="flex items-center justify-between">
              <h2 className="text-[14px] font-semibold text-[#EDE5D5]">Bottom movers</h2>
              <span className="text-[10.5px] text-[#E05A5A]/85">7d ▼</span>
            </div>

            <div className="mt-3 flex flex-1 flex-col gap-2">
              {loadingHome && bottomMovers.length === 0 ? (
                Array.from({ length: 3 }).map((_, idx) => (
                  <div
                    key={idx}
                    className="h-[56px] rounded-[4px] border border-[#2A251F]/60 bg-[#1F1C18]/70 animate-pulse"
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
                <div className="flex flex-1 flex-col items-center justify-center rounded-[3px] border border-dashed border-[#2A251F] bg-[#12100E]/60 px-4 py-6 text-center">
                  <p className="text-[12.5px] text-[#857C6E]">
                    {homeWatch?.warning ?? `No 7-day decliners found for ${settings.league}.`}
                  </p>
                </div>
              )}
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
