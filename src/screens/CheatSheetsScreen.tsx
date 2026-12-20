import { PoePanel, PoeTabBar } from "@/components/poe2";
import { useState } from "react";
import { BookOpen } from "lucide-react";
import { CheatSheetsPanel } from "@/components/cheatsheets/CheatSheetsPanel";
import { WaystoneRegexPanel } from "@/components/cheatsheets/WaystoneRegexPanel";

type ScreenTab = "waystone" | "cheatsheets";

/**
 * Standalone PoE 2 Quick Reference & Waystone Regex Screen.
 * Mirrors the integrated Trade Hub tabs so both flows share identical state & components.
 */
export function CheatSheetsScreen({ initialTab = "cheatsheets" }: { initialTab?: ScreenTab }) {
  const [tab, setTab] = useState<ScreenTab>(initialTab);

  return (
    <div className="poe-workspace poe-scroll flex h-full flex-col gap-4 overflow-y-auto p-5">
      <PoePanel variant="recessed" className="poe-page-heading flex shrink-0 flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <BookOpen className="h-5 w-5 text-[#A48B62]" />
          <div>
            <h1 className="font-display text-[24px] font-semibold leading-tight text-[#EDE5D5]">
              PoE 2 Reference &amp; Waystone Regex
            </h1>
            <p className="text-[12.5px] text-[#857C6E]">
              250-char Waystone danger filter compiler, Runes &amp; Soul Cores, Pinnacle Bosses,
              Precursor Tablets, Essences, and Ritual Omens.
            </p>
          </div>
        </div>
      </PoePanel>

      <PoeTabBar
        aria-label="Reference tools"
        value={tab}
        onValueChange={setTab}
        tabs={[
          { value: "waystone", label: "Waystone Regex Builder" },
          { value: "cheatsheets", label: "PoE 2 Cheat Sheets" },
        ]}
      />

      {tab === "waystone" ? (
        <WaystoneRegexPanel />
      ) : (
        <CheatSheetsPanel onOpenWaystoneBuilder={() => setTab("waystone")} />
      )}
    </div>
  );
}
