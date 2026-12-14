import { useMemo, useState } from "react";
import {
  Bell,
  Check,
  CheckCheck,
  Coins,
  Eye,
  EyeOff,
  Gem,
  MessageSquare,
  Radio,
  Scale,
  Settings,
  Square,
  Trash2,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { WhisperCard } from "@/components/trade/WhisperCard";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { GainBadge } from "@/components/ui/GainBadge";
import { formatCompactNumber } from "@/lib/formatPrice";
import { copyTextToClipboard } from "@/lib/priceCheck";
import { buildPurchaseDraftFromWhisper } from "@/lib/slice5";
import { useAppStore } from "@/store/useAppStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { useMerchantStore } from "@/store/useMerchantStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";
import type {
  LiveSearchAlertRecord,
  LiveSearchStatusCode,
  TradeWhisperRecord,
} from "@/types/app";

type DockTab = "alerts" | "whispers";

function slugToKind(slug: string): CurrencyKind | null {
  const s = slug.trim().toLowerCase();
  if (s === "divine") return "divine";
  if (s === "exalt" || s === "exalted") return "exalt";
  if (s === "chaos") return "chaos";
  if (s === "annul") return "annul";
  if (s === "mirror") return "mirror";
  return null;
}

function formatRelSecs(tsSec: number): string {
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - tsSec);
  if (diff < 60) return `${diff}s ago`;
  const m = Math.floor(diff / 60);
  if (m < 60) return `${m}m ago`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h ago`;
  return `${Math.floor(h / 24)}d ago`;
}

function isRunning(status: LiveSearchStatusCode): boolean {
  return ["connecting", "connected", "reconnecting", "polling", "rate_limited"].includes(status);
}

function pillColor(status: LiveSearchStatusCode): string {
  switch (status) {
    case "connected":
      return "border-[#294D33] bg-[#1A3020] text-[#74DF84]";
    case "polling":
      return "border-[#594722] bg-[#261E10] text-[#DFC38E]";
    case "connecting":
    case "reconnecting":
      return "border-[#593E20] bg-[#241A10] text-[#D99B38]";
    default:
      return "border-[#6E2A2A] bg-[#2B1414] text-[#F0A4A4]";
  }
}

function formatDockLiveStatus(status: LiveSearchStatusCode): string {
  switch (status) {
    case "connected":
      return "Live";
    case "polling":
      return "Auto-Check";
    case "connecting":
      return "Connecting";
    case "reconnecting":
      return "Reconnecting";
    case "auth_required":
      return "Sign-In Required";
    case "cloudflare_blocked":
      return "Blocked";
    case "rate_limited":
      return "Rate Limited";
    case "error":
      return "Error";
    default:
      return "Stopped";
  }
}

export function RightDock() {
  const rightDockOpen = useAppStore((s) => s.rightDockOpen);
  const toggleRightDock = useAppStore((s) => s.toggleRightDock);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const league = settings.league;

  const tradeHudLayout = hudLayouts.find((w) => w.widgetId === "trade_whispers");
  const tradeHudOpen =
    (tradeHudLayout?.visible ?? true) && settings.tradeWhispersHudMode !== "hidden";

  const handleToggleTradeHud = async () => {
    const nextVisible = !tradeHudOpen;
    if (nextVisible && settings.tradeWhispersHudMode === "hidden") {
      await updateSettings({ tradeWhispersHudMode: "auto" });
    }
    await updateHudLayout(
      tradeHudLayout
        ? { ...tradeHudLayout, visible: nextVisible, collapsed: false }
        : {
            widgetId: "trade_whispers",
            x: 928,
            y: 56,
            width: 320,
            height: null,
            visible: nextVisible,
            collapsed: false,
          },
    );
  };

  const liveStatuses = useComplexQueryStore((s) => s.liveStatuses);
  const alerts = useComplexQueryStore((s) => s.alerts);
  const alertsMuted = useComplexQueryStore((s) => s.alertsMuted);
  const toggleAlertsMuted = useComplexQueryStore((s) => s.toggleAlertsMuted);
  const markAlertsSeen = useComplexQueryStore((s) => s.markAlertsSeen);
  const removeAlert = useComplexQueryStore((s) => s.removeAlert);
  const clearAlerts = useComplexQueryStore((s) => s.clearAlerts);
  const stopLive = useComplexQueryStore((s) => s.stopLive);
  const togglePollFallback = useComplexQueryStore((s) => s.togglePollFallback);

  const whispers = useTradeCompanionStore((s) => s.whispers);
  const whisperToast = useTradeCompanionStore((s) => s.toast);
  const runWhisperAction = useTradeCompanionStore((s) => s.runSingleAction);
  const setWhisperStatus = useTradeCompanionStore((s) => s.setStatus);
  const openPurchaseBar = useMerchantStore((s) => s.openPurchaseBar);

  const [dockTab, setDockTab] = useState<DockTab>("alerts");
  const [showAllWhispers, setShowAllWhispers] = useState(false);
  const [copiedId, setCopiedId] = useState<number | null>(null);

  const visibleStatuses = useMemo(
    () => Object.values(liveStatuses).filter((s) => s.status !== "stopped"),
    [liveStatuses],
  );

  const unseenAlertsCount = useMemo(
    () => alerts.filter((a) => !a.seen).length,
    [alerts],
  );

  const activeWhispers = useMemo(
    () => whispers.filter((w) => w.status === "active"),
    [whispers],
  );

  const displayedWhispers = useMemo(
    () => (showAllWhispers ? whispers.slice(0, 40) : activeWhispers),
    [showAllWhispers, whispers, activeWhispers],
  );

  if (!rightDockOpen) return null;

  const handleCopyAlertWhisper = async (alert: LiveSearchAlertRecord) => {
    if (!alert.whisper) return;
    try {
      await copyTextToClipboard(alert.whisper);
      setCopiedId(alert.id);
      if (!alert.seen) {
        void markAlertsSeen(alert.id);
      }
      setTimeout(() => setCopiedId((cur) => (cur === alert.id ? null : cur)), 1600);
    } catch {
      // ignore
    }
  };

  const handleLogPurchase = (w: TradeWhisperRecord) => {
    openPurchaseBar(null, null, buildPurchaseDraftFromWhisper(w));
  };

  const isMuted = dockTab === "alerts" ? alertsMuted : !settings.whisperSoundEnabled;

  return (
    <aside className="flex h-full w-[320px] shrink-0 flex-col border-l border-[#2A251F] bg-[#12100E]">
      {/* Dock Header */}
      <div className="flex items-center justify-between border-b border-[#2A251F] px-3 py-2.5">
        <div className="flex items-center gap-2">
          <Radio className="h-3.5 w-3.5 text-[#C2A677]" />
          <span className="font-display text-xs font-semibold tracking-wide text-[#EDE5D5]">
            Live Companion Dock
          </span>
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => {
              if (dockTab === "alerts") {
                toggleAlertsMuted();
              } else {
                void updateSettings({
                  whisperSoundEnabled: !settings.whisperSoundEnabled,
                });
              }
            }}
            title={
              dockTab === "alerts"
                ? alertsMuted
                  ? "Unmute live alert chime"
                  : "Mute live alert chime"
                : settings.whisperSoundEnabled
                  ? "Mute trade whisper chime"
                  : "Enable trade whisper chime"
            }
            className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            {isMuted ? (
              <VolumeX className="h-3.5 w-3.5 text-[#E05A5A]" />
            ) : (
              <Volume2 className="h-3.5 w-3.5 text-[#C2A677]" />
            )}
          </button>
          <button
            type="button"
            onClick={toggleRightDock}
            aria-label="Close dock"
            className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Tabbed Toggle: Live Alerts | Whispers */}
      <div className="grid grid-cols-2 border-b border-[#2A251F] bg-[#161412] p-1">
        <button
          type="button"
          onClick={() => setDockTab("alerts")}
          className={`flex items-center justify-center gap-1.5 rounded-[3px] px-2 py-1.5 text-[11.5px] font-medium transition-colors ${
            dockTab === "alerts"
              ? "border border-[#6E5D42]/80 bg-[#3E362A]/75 text-[#EDE5D5]"
              : "border border-transparent text-[#857C6E] hover:text-[#C5BCB0]"
          }`}
        >
          <Bell className="h-3.5 w-3.5 text-[#D99B38]" />
          <span>Live Alerts</span>
          {unseenAlertsCount > 0 && (
            <span className="rounded-[2px] bg-[#D99B38] px-1 text-[9.5px] font-bold text-[#0D0C0A] tabular-nums">
              {unseenAlertsCount}
            </span>
          )}
        </button>

        <button
          type="button"
          onClick={() => setDockTab("whispers")}
          className={`flex items-center justify-center gap-1.5 rounded-[3px] px-2 py-1.5 text-[11.5px] font-medium transition-colors ${
            dockTab === "whispers"
              ? "border border-[#6E5D42]/80 bg-[#3E362A]/75 text-[#EDE5D5]"
              : "border border-transparent text-[#857C6E] hover:text-[#C5BCB0]"
          }`}
        >
          <MessageSquare className="h-3.5 w-3.5 text-[#74DF84]" />
          <span>Whispers</span>
          {activeWhispers.length > 0 && (
            <span className="rounded-[2px] bg-[#1A3020] border border-[#294D33] px-1 text-[9.5px] font-bold text-[#74DF84] tabular-nums">
              {activeWhispers.length}
            </span>
          )}
        </button>
      </div>

      {/* Body */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden p-2.5">
        {dockTab === "alerts" ? (
          <div className="flex min-h-0 flex-1 flex-col rounded-[4px] border border-[#2A251F] bg-[#161412]">
            <div className="flex items-center justify-between border-b border-[#221E19] px-3 py-2">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-[#EDE5D5]">
                <Bell className="h-3.5 w-3.5 text-[#D99B38]" />
                <span>Live Search Alerts</span>
              </div>
              <div className="flex items-center gap-1">
                {unseenAlertsCount > 0 && (
                  <button
                    type="button"
                    onClick={() => void markAlertsSeen(undefined, league)}
                    title="Mark all alerts read"
                    className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#74DF84]"
                  >
                    <CheckCheck className="h-3.5 w-3.5" />
                  </button>
                )}
                {alerts.length > 0 && (
                  <button
                    type="button"
                    onClick={() => void clearAlerts(league)}
                    title="Clear alerts for league"
                    className="rounded p-1 text-[#857C6E] hover:bg-[#2C1717] hover:text-[#E05A5A]"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            </div>

            {visibleStatuses.length > 0 && (
              <div className="flex flex-col gap-1 border-b border-[#221E19] bg-[#13110F] p-2">
                {visibleStatuses.map((sub) => (
                  <div
                    key={sub.queryId}
                    className="flex flex-col gap-1 rounded-[3px] border border-[#24201A] bg-[#181613] px-2 py-1.5 text-[11px]"
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <span className="truncate font-medium text-[#EDE5D5]">
                        {sub.queryName}
                      </span>
                      <div className="flex shrink-0 items-center gap-1">
                        <span
                          className={`rounded-[2px] border px-1 py-0.2 text-[9px] font-semibold ${pillColor(
                            sub.status,
                          )}`}
                        >
                          {formatDockLiveStatus(sub.status)}
                        </span>
                        {isRunning(sub.status) && (
                          <button
                            type="button"
                            title="Stop live search"
                            onClick={() => void stopLive(sub.queryId)}
                            className="rounded p-0.5 text-[#857C6E] hover:text-[#E05A5A]"
                          >
                            <Square className="h-3 w-3" />
                          </button>
                        )}
                      </div>
                    </div>
                    {(sub.status === "auth_required" || sub.status === "cloudflare_blocked") && (
                      <div className="flex items-center gap-1.5 pt-0.5">
                        <button
                          type="button"
                          onClick={() => setActiveRoute("settings")}
                          className="inline-flex items-center gap-1 rounded-[2px] border border-[#4A4033] bg-[#241E17] px-1.5 py-0.5 text-[9.5px] text-[#DFC38E] hover:text-[#EDE5D5]"
                        >
                          <Settings className="h-2.5 w-2.5" />
                          <span>Refresh Session</span>
                        </button>
                        {!sub.pollFallbackEnabled && (
                          <button
                            type="button"
                            onClick={() => void togglePollFallback(sub.queryId, true, true)}
                            className="rounded-[2px] border border-[#594722] bg-[#261E10] px-1.5 py-0.5 text-[9.5px] text-[#DFC38E] hover:text-[#EDE5D5]"
                          >
                            Auto-Check (45s)
                          </button>
                        )}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}

            <div className="flex-1 divide-y divide-[#221E19] overflow-y-auto">
              {alerts.length === 0 ? (
                <div className="p-3">
                  <p className="text-[11.5px] leading-relaxed text-[#857C6E]">
                    {visibleStatuses.length > 0
                      ? "Listening for newly listed items matching your active PoE 2 live searches…"
                      : "No live alerts yet. Start a Live Search (or 45s Auto-Check) from the Complex Query Builder."}
                  </p>
                  <button
                    type="button"
                    onClick={() => setActiveRoute("query")}
                    className="mt-2.5 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[11px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                  >
                    Open Query Builder
                  </button>
                </div>
              ) : (
                alerts.map((alert) => {
                  const kind = slugToKind(alert.priceCurrency);
                  const isCopied = copiedId === alert.id;
                  return (
                    <div
                      key={alert.id}
                      onClick={() => {
                        if (!alert.seen) void markAlertsSeen(alert.id);
                      }}
                      className={`group flex flex-col gap-1.5 px-2.5 py-2 transition-colors hover:bg-[#1C1915] ${
                        alert.seen ? "" : "bg-[#1D1913]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-1 text-[10px]">
                        <div className="flex min-w-0 items-center gap-1.5">
                          {!alert.seen && (
                            <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#D99B38]" />
                          )}
                          <span className="truncate font-medium text-[#A48B62]">
                            {alert.queryName}
                          </span>
                        </div>
                        <div className="flex shrink-0 items-center gap-1 text-[#857C6E] tabular-nums">
                          <span>{formatRelSecs(alert.receivedAt)}</span>
                          <button
                            type="button"
                            aria-label="Dismiss alert"
                            onClick={(e) => {
                              e.stopPropagation();
                              void removeAlert(alert.id);
                            }}
                            className="rounded p-0.5 opacity-0 transition-opacity group-hover:opacity-100 hover:text-[#E05A5A]"
                          >
                            <X className="h-3 w-3" />
                          </button>
                        </div>
                      </div>

                      <div className="flex items-center justify-between gap-2">
                        <div className="min-w-0 flex-1">
                          <PoEItemTooltip
                            name={alert.itemName}
                            baseType={alert.baseType}
                            rarity={alert.rarity}
                            itemJson={alert.itemJson}
                            preferSide="left"
                          >
                            <div className="inline-flex max-w-full cursor-default items-center gap-2">
                              <div className="flex h-[28px] w-[28px] shrink-0 items-center justify-center rounded-[3px] border border-[#2C261F] bg-[#110F0D]">
                                {alert.iconUrl ? (
                                  <AssetImage
                                    src={alert.iconUrl}
                                    alt={alert.itemName}
                                    width={22}
                                    height={22}
                                    className="h-[22px] w-[22px] object-contain"
                                    fallback={<Gem className="h-3 w-3 text-[#6E5D42]" />}
                                  />
                                ) : (
                                  <Gem className="h-3 w-3 text-[#6E5D42]" />
                                )}
                              </div>
                              <div className="min-w-0">
                                <div
                                  className={`truncate text-[11.5px] font-medium leading-tight ${rarityTextClass(
                                    alert.rarity,
                                  )}`}
                                >
                                  {alert.itemName}
                                </div>
                                {alert.baseType && alert.baseType !== alert.itemName && (
                                  <div className="truncate text-[10px] text-[#857C6E]">
                                    {alert.baseType}
                                  </div>
                                )}
                              </div>
                            </div>
                          </PoEItemTooltip>
                        </div>

                        <div className="flex shrink-0 flex-col items-end tabular-nums">
                          <span className="inline-flex items-center gap-1 text-[12px] font-semibold text-[#EDE5D5]">
                            {formatCompactNumber(alert.priceAmount)}
                            {kind ? (
                              <CurrencyGlyph kind={kind} size={13} />
                            ) : (
                              <span className="text-[10px] font-normal text-[#A48B62]">
                                {alert.priceCurrency}
                              </span>
                            )}
                          </span>
                          {alert.weightedScore !== null && (
                            <span className="inline-flex items-center gap-0.5 text-[9.5px] font-semibold text-[#DFC38E]">
                              <Scale className="h-2.5 w-2.5" />
                              {formatCompactNumber(alert.weightedScore)}
                            </span>
                          )}
                        </div>
                      </div>

                      <div className="flex items-center justify-between gap-2 text-[10.5px]">
                        <span className="truncate text-[#857C6E]">{alert.accountName}</span>
                        {alert.whisper ? (
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              void handleCopyAlertWhisper(alert);
                            }}
                            className={`inline-flex items-center gap-1 rounded-[2px] border px-2 py-0.5 text-[10px] font-medium transition-colors ${
                              isCopied
                                ? "border-[#294D33] bg-[#1A3020] text-[#74DF84]"
                                : "border-[#4A4033] bg-[#1F1C18] text-[#EDE5D5] hover:border-[#8C7653]"
                            }`}
                          >
                            {isCopied ? (
                              <>
                                <Check className="h-2.5 w-2.5" />
                                <span>Copied</span>
                              </>
                            ) : (
                              <>
                                <MessageSquare className="h-2.5 w-2.5 text-[#C2A677]" />
                                <span>Copy Whisper</span>
                              </>
                            )}
                          </button>
                        ) : alert.isSecurable ? (
                          <span className="inline-flex items-center gap-1 rounded-[2px] border border-[#6E5D42]/70 bg-[#292217] px-1.5 py-0.5 text-[9.5px] font-semibold text-[#DFC38E]">
                            <Coins className="h-2.5 w-2.5" />
                            <span>Merchant</span>
                          </span>
                        ) : null}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>
        ) : (
          /* Trade Whispers Tab inside Right Dock */
          <div className="flex min-h-0 flex-1 flex-col rounded-[4px] border border-[#2A251F] bg-[#161412]">
            <div className="flex items-center justify-between border-b border-[#221E19] px-3 py-2">
              <span className="text-xs font-semibold text-[#EDE5D5]">
                {showAllWhispers ? "All Recent Whispers" : "Active Trade Whispers"}
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => void handleToggleTradeHud()}
                  title={
                    tradeHudOpen
                      ? "Hide Trade Whispers overlay card (whispers stay logged here)"
                      : "Reopen Trade Whispers overlay card"
                  }
                  className={`inline-flex items-center gap-1 rounded-[2px] border px-1.5 py-0.5 text-[10px] font-medium transition-colors ${
                    tradeHudOpen
                      ? "border-[#2A251F] bg-[#1F1C18] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                      : "border-[#593E20] bg-[#241A10] text-[#D99B38] hover:border-[#8C7653]"
                  }`}
                >
                  {tradeHudOpen ? (
                    <Eye className="h-2.5 w-2.5 text-[#74DF84]" />
                  ) : (
                    <EyeOff className="h-2.5 w-2.5" />
                  )}
                  <span>{tradeHudOpen ? "HUD" : "Reopen HUD"}</span>
                </button>
                <button
                  type="button"
                  onClick={() => setShowAllWhispers((v) => !v)}
                  className="rounded-[2px] border border-[#2A251F] bg-[#1F1C18] px-1.5 py-0.5 text-[10px] text-[#C5BCB0] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                >
                  {showAllWhispers ? "Active Only" : `History (${whispers.length})`}
                </button>
              </div>
            </div>

            {whisperToast && (
              <div className="border-b border-[#221E19] bg-[#1A3020]/50 px-2.5 py-1.5">
                <GainBadge variant="gain" className="w-full justify-start truncate text-[10px]">
                  {whisperToast}
                </GainBadge>
              </div>
            )}

            <div className="flex flex-1 flex-col gap-2 overflow-y-auto p-2">
              {displayedWhispers.length === 0 ? (
                <div className="p-2">
                  <p className="text-[11.5px] leading-relaxed text-[#857C6E]">
                    {whispers.length === 0
                      ? "Listening for PoE 2 trade whispers via Client.txt. Every action button copies a single command to clipboard."
                      : "No active trade whispers. Toggle History above or view the full log in Trade Hub."}
                  </p>
                  <div className="mt-2.5 flex flex-wrap gap-1.5">
                    <button
                      type="button"
                      onClick={() => setActiveRoute("trade")}
                      className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[10.5px] text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                    >
                      Open Trade Hub
                    </button>
                    <button
                      type="button"
                      onClick={() => setActiveRoute("settings")}
                      className="rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[10.5px] text-[#857C6E] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                    >
                      Configure Client.txt
                    </button>
                  </div>
                </div>
              ) : (
                displayedWhispers.map((w) => (
                  <WhisperCard
                    key={w.id}
                    whisper={w}
                    variant="dock"
                    onAction={async (whisper, action) => {
                      await runWhisperAction(whisper, action);
                    }}
                    onSetStatus={setWhisperStatus}
                    onLogPurchase={handleLogPurchase}
                  />
                ))
              )}
            </div>
          </div>
        )}
      </div>
    </aside>
  );
}
