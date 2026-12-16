import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  Download,
  Minus,
  PanelRight,
  Search,
  Square,
  UserCircle2,
  X,
} from "lucide-react";
import { AppEmblem } from "@/components/ornaments/AppEmblem";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { formatSyncTimestamp } from "@/lib/formatPrice";
import {
  windowClose,
  windowMinimize,
  windowToggleMaximize,
} from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { useAuthStore } from "@/store/useAuthStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";
import { useUpdaterStore } from "@/store/useUpdaterStore";

const FALLBACK_LEAGUES = [
  { name: "Conquerors of Wraeclast", displayName: "Conquerors of Wraeclast", hardcore: false },
  { name: "HC Conquerors of Wraeclast", displayName: "HC Conquerors of Wraeclast", hardcore: true },
  { name: "Standard", displayName: "Standard", hardcore: false },
  { name: "Hardcore", displayName: "Hardcore", hardcore: true },
];

export function TopBar() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const rightDockOpen = useAppStore((s) => s.rightDockOpen);
  const toggleRightDock = useAppStore((s) => s.toggleRightDock);
  const gameWindow = useAppStore((s) => s.overlayStatus.gameWindow);
  const authStatus = useAuthStore((s) => s.status);
  const liveAlerts = useComplexQueryStore((s) => s.alerts);
  const liveStatuses = useComplexQueryStore((s) => s.liveStatuses);
  const tradeWhispers = useTradeCompanionStore((s) => s.whispers);
  const updateInfo = useUpdaterStore((s) => s.info);
  const openUpdateModal = useUpdaterStore((s) => s.openModal);
  const unseenLiveAlerts = liveAlerts.filter((a) => !a.seen).length;
  const activeIncomingWhispers = tradeWhispers.filter(
    (w) => w.status === "active" && w.direction === "incoming",
  ).length;
  const dockBadgeCount = unseenLiveAlerts + activeIncomingWhispers;
  const activeLiveSubs = Object.values(liveStatuses).filter((st) =>
    ["connecting", "connected", "reconnecting", "polling"].includes(st.status),
  ).length;

  const discoveredLeagues = useEconomyStore((s) => s.leagues);
  const rates = useEconomyStore((s) => s.ratesByLeague[settings.league]);
  const homeWatch = useEconomyStore((s) => s.homeWatchByLeague[settings.league]);
  const loadHomeWatch = useEconomyStore((s) => s.loadHomeWatch);
  const setGlobalSearchOpen = useEconomyStore((s) => s.setGlobalSearchOpen);

  const [leagueMenuOpen, setLeagueMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onOutsideClick = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setLeagueMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onOutsideClick);
    return () => window.removeEventListener("mousedown", onOutsideClick);
  }, []);

  const leagueList =
    discoveredLeagues.length > 0 ? discoveredLeagues : FALLBACK_LEAGUES;

  const divToExalt = rates?.divineToExalt ?? null;
  const divToChaos = rates?.divineToChaos ?? null;
  const divToAnnul = rates?.divineToAnnul ?? null;

  const tickerExaltText =
    divToExalt && divToExalt > 0
      ? `${Math.round(divToExalt).toLocaleString("en-US")}×`
      : "—×";

  const tickerTooltip =
    divToExalt && divToExalt > 0
      ? [
          `1 Divine = ${divToExalt.toFixed(1)} Exalted`,
          divToChaos ? `${divToChaos.toFixed(2)} Chaos` : null,
          divToAnnul ? `${divToAnnul.toFixed(2)} Annul` : null,
          homeWatch?.fetchedAt
            ? `Updated ${formatSyncTimestamp(homeWatch.fetchedAt)}`
            : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : `Syncing live ${settings.league} rates from poe.ninja...`;

  const handleSelectLeague = (leagueName: string) => {
    setLeagueMenuOpen(false);
    if (leagueName === settings.league) return;
    void updateSettings({ league: leagueName });
    void loadHomeWatch(leagueName, false);
  };

  return (
    <header
      data-tauri-drag-region
      className="flex h-[36px] w-full shrink-0 items-center justify-between border-b border-[#2A251F] bg-[#12100E] px-2.5 select-none"
    >
      {/* Left: Emblem + Display Title */}
      <div data-tauri-drag-region className="flex items-center gap-2">
        <AppEmblem size={18} />
        <span
          data-tauri-drag-region
          className="font-display text-[15.5px] font-semibold tracking-wide text-[#EDE5D5]"
        >
          ExileVault II
        </span>
        {gameWindow.detected && (
          <span className="ml-1 inline-flex items-center gap-1 rounded-[3px] border border-[#294D33] bg-[#1A3020] px-1.5 py-0.5 text-[10px] font-medium text-[#74DF84]">
            <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84]" />
            PoE 2 Linked
          </span>
        )}
      </div>

      {/* Right: Global Search + Live Ratio Ticker + League Selector + Account + Dock Toggle + Window Controls */}
      <div className="flex items-center gap-2.5">
        {/* Global Cross-Category Item Search Button (`Ctrl+K` inside focused app) */}
        <button
          type="button"
          onClick={() => setGlobalSearchOpen(true)}
          title="Search all Economy categories & Uniques (Ctrl+K)"
          className="flex items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#161412] px-2 py-0.5 text-[11.5px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
        >
          <Search className="h-3 w-3 text-[#C2A677]" />
          <span>Search</span>
          <kbd className="hidden rounded-[2px] border border-[#2A251F] bg-[#110F0D] px-1 py-0.2 text-[9.5px] font-medium text-[#857C6E] md:inline">
            Ctrl+K
          </kbd>
        </button>

        {/* Live 1x Divine <-> Nx Exalt ticker from poe.ninja */}
        <button
          type="button"
          onClick={() => setActiveRoute("economy")}
          title={tickerTooltip}
          className="flex items-center gap-1.5 rounded-[3px] px-2 py-0.5 text-[12px] text-[#C5BCB0] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5] tabular-nums"
        >
          <span className="font-medium text-[#EDE5D5]">1×</span>
          <CurrencyGlyph kind="divine" size={16} />
          <span className="text-[#857C6E]">↔</span>
          <span className={divToExalt ? "font-medium text-[#EDE5D5]" : "text-[#857C6E]"}>
            {tickerExaltText}
          </span>
          <CurrencyGlyph kind="exalt" size={16} />
        </button>

        <span className="h-3.5 w-px bg-[#2A251F]" aria-hidden="true" />

        {/* Dynamic Active League Selector */}
        <div className="relative" ref={menuRef}>
          <button
            type="button"
            onClick={() => setLeagueMenuOpen((v) => !v)}
            className="flex items-center gap-1 rounded-[3px] px-2 py-1 text-[12px] text-[#C5BCB0] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <span>{settings.league}</span>
            <ChevronDown className="h-3.5 w-3.5 text-[#857C6E]" />
          </button>

          {leagueMenuOpen && (
            <div className="absolute top-[30px] right-0 z-50 min-w-[214px] rounded-[4px] border border-[#4A4033] bg-[#161412] py-1 shadow-[0_12px_28px_rgba(0,0,0,0.75)]">
              <div className="px-2.5 py-1 text-[10px] font-semibold tracking-wider text-[#857C6E] uppercase">
                PoE 2 Leagues
              </div>
              {leagueList.map((lg) => {
                const active = settings.league === lg.name;
                return (
                  <button
                    key={lg.name}
                    type="button"
                    onClick={() => handleSelectLeague(lg.name)}
                    className={`flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-[12px] transition-colors ${
                      active
                        ? "bg-[#3E362A]/60 text-[#EDE5D5]"
                        : "text-[#C5BCB0] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                    }`}
                  >
                    <span className="truncate">{lg.displayName}</span>
                    <div className="flex items-center gap-1.5">
                      {lg.hardcore && (
                        <span className="rounded-[2px] border border-[#592626] bg-[#2B1414] px-1 py-0.2 text-[9px] font-semibold text-[#E05A5A]">
                          HC
                        </span>
                      )}
                      {active && <span className="h-1.5 w-1.5 rounded-full bg-[#C2A677]" />}
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        {updateInfo?.updateAvailable && (
          <button
            type="button"
            onClick={openUpdateModal}
            title={`ExileVault II v${updateInfo.latestVersion} is ready to download`}
            className="inline-flex items-center gap-1 rounded-[3px] border border-[#8C7653] bg-[#2D2416] px-2 py-0.5 text-[11px] font-semibold text-[#F3D999] transition-colors hover:bg-[#3E3220] tabular-nums"
          >
            <Download className="h-3 w-3" />
            <span>Update v{updateInfo.latestVersion}</span>
          </button>
        )}

        {/* Account Login Status Indicator (DPAPI GGG Session) */}
        <button
          type="button"
          onClick={() => setActiveRoute("settings")}
          title={
            authStatus.connected
              ? `Signed in as ${authStatus.accountName}`
              : "Connect your GGG Account in Settings for Merchant History & Stash Sync"
          }
          className={`flex items-center gap-1.5 rounded-[3px] border px-2 py-0.5 text-[11.5px] transition-colors ${
            authStatus.connected
              ? "border-[#294D33] bg-[#1A3020]/75 text-[#EDE5D5] hover:border-[#3D724B]"
              : "border-transparent text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          }`}
        >
          {authStatus.connected ? (
            <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84]" />
          ) : (
            <UserCircle2 className="h-3.5 w-3.5" />
          )}
          <span className="hidden max-w-[130px] truncate sm:inline">
            {authStatus.connected ? authStatus.accountName ?? "Connected" : "Sign In"}
          </span>
        </button>

        {/* Optional Collapsible Right Dock Toggle (with Live Alerts Unread Badge) */}
        <button
          type="button"
          onClick={toggleRightDock}
          title={
            rightDockOpen
              ? "Close Live Alerts & Whispers Dock"
              : dockBadgeCount > 0
                ? `Open Live Companion Dock (${unseenLiveAlerts} alerts, ${activeIncomingWhispers} whispers)`
                : "Open Live Alerts & Whispers Dock"
          }
          className={`relative flex h-6 items-center justify-center gap-1 rounded-[3px] px-1.5 transition-colors ${
            rightDockOpen
              ? "bg-[#3E362A] text-[#EDE5D5]"
              : "text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          }`}
        >
          <PanelRight className="h-3.5 w-3.5" />
          {activeLiveSubs > 0 && (
            <span className="h-1.5 w-1.5 rounded-full bg-[#74DF84]" />
          )}
          {dockBadgeCount > 0 && (
            <span className="rounded-[2px] bg-[#D99B38] px-1 text-[9.5px] font-bold leading-tight text-[#0D0C0A] tabular-nums">
              {dockBadgeCount > 99 ? "99+" : dockBadgeCount}
            </span>
          )}
        </button>

        <span className="h-3.5 w-px bg-[#2A251F]" aria-hidden="true" />

        {/* Native Window Controls */}
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            aria-label="Minimize window"
            onClick={() => void windowMinimize()}
            className="flex h-6 w-7 items-center justify-center rounded-[2px] text-[#857C6E] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            aria-label="Maximize or restore window"
            onClick={() => void windowToggleMaximize()}
            className="flex h-6 w-7 items-center justify-center rounded-[2px] text-[#857C6E] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <Square className="h-3 w-3" />
          </button>
          <button
            type="button"
            aria-label="Close application"
            title={settings.minimizeToTrayOnClose ? "Minimize to System Tray" : "Close ExileVault II"}
            onClick={() => void windowClose()}
            className="flex h-6 w-7 items-center justify-center rounded-[2px] text-[#857C6E] transition-colors hover:bg-[#3A1B1B] hover:text-[#E05A5A]"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </header>
  );
}
