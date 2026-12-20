import { PoeButton, PoeHeaderBanner, PoePanel, PoePlate, PoeTabBar } from "@/components/poe2";
import { useState } from "react";
import {
  Eye,
  EyeOff,
  Search,
} from "lucide-react";
import { CheatSheetsPanel } from "@/components/cheatsheets/CheatSheetsPanel";
import { WaystoneRegexPanel } from "@/components/cheatsheets/WaystoneRegexPanel";
import { MerchantHistoryPanel } from "@/components/merchant/MerchantHistoryPanel";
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
    <div className="poe-workspace poe-scroll flex h-full flex-col gap-4 overflow-y-auto p-5">
      <PoePanel variant="recessed" className="poe-page-heading poe-screen-heading">
        <PoeHeaderBanner as="h1">Trade Hub</PoeHeaderBanner>
        <div>
          <PoeButton
            variant={tradeHudOpen ? "gold" : "iron"}
            onClick={() => void handleToggleTradeHud()}
            title={
              tradeHudOpen
                ? "Hide Trade Whispers overlay card (whispers still log to Trade Hub & Dock)"
                : "Reopen Trade Whispers overlay card"
            }
          >
            {tradeHudOpen ? (
              <Eye className="h-3.5 w-3.5 text-[#74DF84]" />
            ) : (
              <EyeOff className="h-3.5 w-3.5" />
            )}
            <span>{tradeHudOpen ? "Trade HUD: On" : "Reopen Trade HUD"}</span>
          </PoeButton>
        </div>
        <div className="flex">
          <PoeButton
            variant="bronze"
            onClick={() => void handleOpenPriceCheck()}
          >
            <Search className="h-3.5 w-3.5 text-[#DFC38E]" />
            <span>Open Price Checker ({hotkeys.priceCheck})</span>
          </PoeButton>
        </div>
      </PoePanel>

      <PoeTabBar
        aria-label="Trade tools"
        value={activeTab}
        onValueChange={setActiveTab}
        tabs={[
          { value: "merchant", label: "Merchant History" },
          { value: "price-check", label: "Price Check History" },
          { value: "whispers", label: <>Trade Whispers {activeWhispersCount > 0 && <PoePlate tone="gem">{activeWhispersCount}</PoePlate>}</> },
          { value: "waystone", label: "Waystone Regex" },
          { value: "cheatsheets", label: "Cheat Sheets" },
        ]}
      />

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
