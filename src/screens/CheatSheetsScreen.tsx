import { useState } from "react";
import { BookOpen } from "lucide-react";
import { CheatSheetsPanel } from "@/components/cheatsheets/CheatSheetsPanel";
import { WaystoneRegexPanel } from "@/components/cheatsheets/WaystoneRegexPanel";
import { OrnateFrame } from "@/components/ornaments/OrnateFrame";
import { SubtabFiligree } from "@/components/ornaments/SubtabFiligree";

type ScreenTab = "waystone" | "cheatsheets";

/**
 * Standalone PoE 2 Quick Reference & Waystone Regex Screen.
 * Mirrors the integrated Trade Hub tabs so both flows share identical state & components.
 */
export function CheatSheetsScreen({ initialTab = "cheatsheets" }: { initialTab?: ScreenTab }) {
  const [tab, setTab] = useState<ScreenTab>(initialTab);

  return (
    <div className="flex h-full flex-col gap-4 overflow-y-auto p-5">
      <OrnateFrame innerClassName="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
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
      </OrnateFrame>

      <div className="flex items-center gap-7 border-b border-[#2A251F] px-2 pb-2.5">
        {(
          [
            { id: "waystone", label: "Waystone Regex Builder" },
            { id: "cheatsheets", label: "PoE 2 Cheat Sheets" },
          ] as const
        ).map((item) => {
          const active = tab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              className={`relative px-1.5 py-1 text-[13px] font-medium transition-colors ${
                active ? "text-[#EDE5D5]" : "text-[#857C6E] hover:text-[#C5BCB0]"
              }`}
            >
              <span>{item.label}</span>
              {active && <SubtabFiligree />}
            </button>
          );
        })}
      </div>

      {tab === "waystone" ? (
        <WaystoneRegexPanel />
      ) : (
        <CheatSheetsPanel onOpenWaystoneBuilder={() => setTab("waystone")} />
      )}
    </div>
  );
}
