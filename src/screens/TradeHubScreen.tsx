import { useState } from "react";
import {
  Eye,
  EyeOff,
  Gavel,
  Search,
} from "lucide-react";
import { CheatSheetsPanel } from "@/components/cheatsheets/CheatSheetsPanel";
import { WaystoneRegexPanel } from "@/components/cheatsheets/WaystoneRegexPanel";
import { MerchantHistoryPanel } from "@/components/merchant/MerchantHistoryPanel";
import { OrnateFrame } from "@/components/ornaments/OrnateFrame";
import { SubtabFiligree } from "@/components/ornaments/SubtabFiligree";
import { PriceCheckHistoryPanel } from "@/components/pricecheck/PriceCheckHistoryPanel";
import { TradeWhispersPanel } from "@/components/trade/TradeWhispersPanel";
import { isTauriRuntime, openPriceCheckDrawer } from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { useTradeCompanionStore } from "@/store/useTradeCompanionStore";

type HubTab = "merchant" | "price-check" | "whispers" | "waystone" | "cheatsheets";

export function TradeHubScreen() {
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const hudLayouts = useAppStore((s) => s.hudLayouts);
  const updateHudLayout = useAppStore((s) => s.updateHudLayout);
  const hotkeys = settings.hotkeys;
  const openPreviewPriceCheck = useAppStore((s) => s.openPreviewPriceCheck);
  const activeWhispersCount = useTradeCompanionStore(
    (s) => s.whispers.filter((w) => w.status === "active").length,
  );
  const [activeTab, setActiveTab] = useState<HubTab>("merchant");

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

  const handleOpenPriceCheck = async () => {
    if (isTauriRuntime()) {
      await openPriceCheckDrawer();
    } else {
      openPreviewPriceCheck({ x: 380, y: 16 });
    }
  };

  const handleOpenInAppPriceCheck = (rawText?: string) => {
    openPreviewPriceCheck({ x: 380, y: 16 }, rawText ?? null);
  };

  return (
    <div className="flex h-full flex-col gap-4 overflow-y-auto p-5">
      <OrnateFrame innerClassName="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
        <div className="flex items-center gap-3">
          <Gavel className="h-5 w-5 text-[#A48B62]" />
          <div>
            <h1 className="font-display text-[24px] font-semibold leading-tight text-[#EDE5D5]">
              Trade &amp; Merchant Hub
            </h1>
            <p className="text-[12.5px] text-[#857C6E]">
              Merchant sell &amp; purchase archive, instant overlay price checks, whisper companion,
              and waystone danger regex.
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void handleToggleTradeHud()}
            title={
              tradeHudOpen
                ? "Hide Trade Whispers overlay card (whispers still log to Trade Hub & Dock)"
                : "Reopen Trade Whispers overlay card"
            }
            className={`inline-flex items-center gap-1.5 rounded-[3px] border px-3 py-2 text-[12px] font-medium transition-colors ${
              tradeHudOpen
                ? "border-[#4A4033] bg-[#1F1C18] text-[#EDE5D5] hover:border-[#6E5D42]"
                : "border-[#593E20] bg-[#241A10] text-[#D99B38] hover:border-[#8C7653]"
            }`}
          >
            {tradeHudOpen ? (
              <Eye className="h-3.5 w-3.5 text-[#74DF84]" />
            ) : (
              <EyeOff className="h-3.5 w-3.5" />
            )}
            <span>{tradeHudOpen ? "Trade HUD: On" : "Reopen Trade HUD"}</span>
          </button>

          <button
            type="button"
            onClick={() => void handleOpenPriceCheck()}
            className="inline-flex items-center gap-2 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/75 px-3.5 py-2 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#4C4131]"
          >
            <Search className="h-3.5 w-3.5 text-[#DFC38E]" />
            <span>Open Price Checker ({hotkeys.priceCheck})</span>
          </button>
        </div>
      </OrnateFrame>

      {/* Sub-tabs with Filigree Active Underline */}
      <div className="flex flex-wrap items-center gap-7 border-b border-[#2A251F] px-2 pb-2.5">
        {(
          [
            { id: "merchant", label: "Merchant History" },
            { id: "price-check", label: "Price Check History" },
            { id: "whispers", label: "Trade Whispers" },
            { id: "waystone", label: "Waystone Regex" },
            { id: "cheatsheets", label: "Cheat Sheets" },
          ] as const
        ).map((tab) => {
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveTab(tab.id)}
              className={`relative flex items-center gap-1.5 px-1.5 py-1 text-[13px] font-medium transition-colors ${
                active ? "text-[#EDE5D5]" : "text-[#857C6E] hover:text-[#C5BCB0]"
              }`}
            >
              <span>{tab.label}</span>
              {tab.id === "whispers" && activeWhispersCount > 0 && (
                <span className="rounded-[2px] border border-[#294D33] bg-[#1A3020] px-1 py-0.2 text-[9.5px] font-semibold text-[#74DF84] tabular-nums">
                  {activeWhispersCount}
                </span>
              )}
              {active && <SubtabFiligree />}
            </button>
          );
        })}
      </div>

      {/* Merchant History (Slice 2B), Price Check History (Slice 3), Trade Whispers (Slice 5), Waystone Regex & Cheat Sheets (Slice 6) */}
      {activeTab === "merchant" ? (
        <MerchantHistoryPanel />
      ) : activeTab === "price-check" ? (
        <PriceCheckHistoryPanel
          onReopenItem={(raw) => handleOpenInAppPriceCheck(raw)}
          onOpenNewCheck={() => handleOpenInAppPriceCheck()}
        />
      ) : activeTab === "whispers" ? (
        <TradeWhispersPanel />
      ) : activeTab === "waystone" ? (
        <WaystoneRegexPanel />
      ) : (
        <CheatSheetsPanel onOpenWaystoneBuilder={() => setActiveTab("waystone")} />
      )}
    </div>
  );
}
