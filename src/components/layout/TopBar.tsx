import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  Download,
  Minus,
  PanelRight,
  Search,
  Square,
  UserCircle2,
} from "lucide-react";
import { AppEmblem } from "@/components/ornaments/AppEmblem";
import { PoeButton, PoeCloseButton, PoePanel, PoePlate } from "@/components/poe2";
import "@/components/poe2/navigation.css";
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
      className="poe-topbar"
    >
      {/* Left: Emblem + Display Title */}
      <div data-tauri-drag-region className="flex items-center gap-2">
        <AppEmblem size={18} />
        <span
          data-tauri-drag-region
          className="poe-brand"
        >
          ExileVault II
        </span>
        {gameWindow.detected && (
          <PoePlate tone="gem" className="poe-linked">PoE 2 Linked</PoePlate>
        )}
      </div>

      {/* Right: Global Search + Live Ratio Ticker + League Selector + Account + Dock Toggle + Window Controls */}
      <div className="poe-tools">
        {/* Global Cross-Category Item Search Button (`Ctrl+K` inside focused app) */}
        <PoeButton
          variant="bronze"
          onClick={() => setGlobalSearchOpen(true)}
          title="Search all Economy categories & Uniques (Ctrl+K)"
          className="poe-general-search"
        >
          <Search className="h-3 w-3 text-[#C2A677]" />
          <span>Search</span>
          <kbd>Ctrl+K</kbd>
        </PoeButton>

        {/* Live 1x Divine <-> Nx Exalt ticker from poe.ninja */}
        <PoeButton
          variant="ghost"
          onClick={() => setActiveRoute("economy")}
          title={tickerTooltip}
          className="poe-ticker poe-number"
        >
          <span className="font-medium text-[#EDE5D5]">1×</span>
          <CurrencyGlyph kind="divine" size={16} />
          <span className="text-[#857C6E]">↔</span>
          <span className={divToExalt ? "font-medium text-[#EDE5D5]" : "text-[#857C6E]"}>
            {tickerExaltText}
          </span>
          <CurrencyGlyph kind="exalt" size={16} />
        </PoeButton>

        <span className="h-3.5 w-px bg-[#2A251F]" aria-hidden="true" />

        {/* Dynamic Active League Selector */}
        <div className="relative" ref={menuRef}>
          <PoeButton
            variant="iron"
            onClick={() => setLeagueMenuOpen((v) => !v)}
            className="poe-league"
          >
            <span className="truncate">{settings.league}</span>
            <ChevronDown className="h-3.5 w-3.5 text-[#857C6E]" />
          </PoeButton>

          {leagueMenuOpen && (
            <PoePanel variant="recessed" className="poe-league-menu">
              <div className="poe-section-strip font-poe">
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
                        <PoePlate tone="crimson">HC</PoePlate>
                      )}
                      {active && <span className="poe-stud" aria-hidden="true" />}
                    </div>
                  </button>
                );
              })}
            </PoePanel>
          )}
        </div>

        {updateInfo?.updateAvailable && (
          <PoeButton
            variant="gold"
            size="xs"
            onClick={openUpdateModal}
            title={`ExileVault II v${updateInfo.latestVersion} is ready to download`}
            className="poe-update"
          >
            <Download className="h-3 w-3" />
            <span>Update v{updateInfo.latestVersion}</span>
          </PoeButton>
        )}

        {/* Account Login Status Indicator (DPAPI GGG Session) */}
        <PoeButton
          variant="ghost"
          onClick={() => setActiveRoute("settings")}
          title={
            authStatus.connected
              ? `Signed in as ${authStatus.accountName}`
              : "Connect your GGG Account in Settings for Merchant History & Stash Sync"
          }
          className="poe-account"
        >
          {authStatus.connected ? (
            <span className="poe-stud" aria-hidden="true" />
          ) : (
            <UserCircle2 className="h-3.5 w-3.5" />
          )}
          <span className="truncate">
            {authStatus.connected ? authStatus.accountName ?? "Connected" : "Sign In"}
          </span>
        </PoeButton>

        {/* Optional Collapsible Right Dock Toggle (with Live Alerts Unread Badge) */}
        <PoeButton
          variant={rightDockOpen ? "gold" : "ghost"}
          aria-pressed={rightDockOpen}
          onClick={toggleRightDock}
          title={
            rightDockOpen
              ? "Close Live Alerts & Whispers Dock"
              : dockBadgeCount > 0
                ? `Open Live Companion Dock (${unseenLiveAlerts} alerts, ${activeIncomingWhispers} whispers)`
                : "Open Live Alerts & Whispers Dock"
          }
          className="poe-dock-toggle"
        >
          <PanelRight className="h-3.5 w-3.5" />
          {activeLiveSubs > 0 && (
            <span className="poe-stud" aria-hidden="true" />
          )}
          {dockBadgeCount > 0 && (
            <PoePlate tone="gold" className="poe-number">
              {dockBadgeCount > 99 ? "99+" : dockBadgeCount}
            </PoePlate>
          )}
        </PoeButton>

        <span className="h-3.5 w-px bg-[#2A251F]" aria-hidden="true" />

        {/* Native Window Controls */}
        <div className="poe-window-controls">
          <PoeButton
            variant="ghost"
            aria-label="Minimize window"
            onClick={() => void windowMinimize()}
          >
            <Minus className="h-3.5 w-3.5" />
          </PoeButton>
          <PoeButton
            variant="ghost"
            aria-label="Maximize or restore window"
            onClick={() => void windowToggleMaximize()}
          >
            <Square className="h-3 w-3" />
          </PoeButton>
          <PoeCloseButton
            aria-label="Close application"
            title={settings.minimizeToTrayOnClose ? "Minimize to System Tray" : "Close ExileVault II"}
            onClick={() => void windowClose()}
            />
        </div>
      </div>
    </header>
  );
}
