import { PoeDivider, PoePlate, type PoePlateTone } from "@/components/poe2";
import { createPortal } from "react-dom";
import type { CombinedModFilter, ModScoreDetail, ParsedItemMod } from "@/types/app";

export interface ModHoverAnchor {
  rect: { top: number; bottom: number; left: number; right: number; width: number; height: number };
  mod?: ParsedItemMod;
  scoreDetail?: ModScoreDetail | null;
  combined?: CombinedModFilter;
  autoSelected?: boolean;
}

interface ModHoverCardProps {
  anchor: ModHoverAnchor | null;
}

function groupLabel(mod: ParsedItemMod): { text: string; tone: PoePlateTone } {
  if (mod.cultivated) {
    return {
      text: "Cultivated",
      tone: "crimson",
    };
  }
  if (mod.mutated) {
    return {
      text: "Mutated",
      tone: "crimson",
    };
  }
  if (mod.group === "fractured") {
    return {
      text: mod.affixKind ? `Fractured ${mod.affixKind}` : "Fractured",
      tone: "gold",
    };
  }
  if (mod.group === "desecrated") {
    return {
      text: mod.affixKind ? `Desecrated ${mod.affixKind}` : "Desecrated",
      tone: "gem",
    };
  }
  if (mod.group === "implicit") {
    return {
      text: "Implicit",
      tone: "iron",
    };
  }
  if (mod.group === "crafted") {
    return {
      text: "Crafted",
      tone: "magic",
    };
  }
  if (mod.group === "enchant") {
    return {
      text: "Enchantment",
      tone: "magic",
    };
  }
  if (mod.group === "rune") {
    return {
      text: mod.isBonded ? "Bonded Socketed Augment" : "Socketed Augment",
      tone: "currency",
    };
  }
  if (mod.affixKind === "Prefix") {
    return {
      text: "Prefix",
      tone: "gold",
    };
  }
  if (mod.affixKind === "Suffix") {
    return {
      text: "Suffix",
      tone: "magic",
    };
  }
  return {
    text: "Explicit",
    tone: "iron",
  };
}

function formatRangeText(mod: ParsedItemMod): string | null {
  if (!mod.rollRanges || mod.rollRanges.length === 0) return null;
  if (mod.rollRanges.length >= 2) {
    const r0 = mod.rollRanges[0];
    const r1 = mod.rollRanges[1];
    return `(${r0.min}–${r0.max}) to (${r1.min}–${r1.max})`;
  }
  const r0 = mod.rollRanges[0];
  if (Math.abs(r0.min - r0.max) < 1e-6) {
    return `${r0.min}`;
  }
  return `${r0.min}–${r0.max}`;
}

/**
 * Viewport-clamped `position: fixed` portal hover popover (`document.body`) so hovering any
 * modifier row inside the scrollable mod list is NEVER clipped by `overflow-y: auto`.
 */
export function ModHoverCard({ anchor }: ModHoverCardProps) {
  if (!anchor || typeof document === "undefined") return null;

  const cardW = 286;
  const estH = 176;
  const margin = 10;
  const vw = window.innerWidth;
  const vh = window.innerHeight;

  // Prefer placing to the left of the popup if space allows, otherwise to the right, otherwise clamped
  let left = anchor.rect.left - cardW - 10;
  if (left < margin) {
    left = anchor.rect.right + 10;
  }
  if (left + cardW > vw - margin) {
    left = Math.max(margin, vw - cardW - margin);
  }
  let top = anchor.rect.top - 8;
  if (top + estH > vh - margin) {
    top = Math.max(margin, vh - estH - margin);
  }
  if (top < margin) {
    top = margin;
  }

  const combined = anchor.combined;
  const mod = anchor.mod;

  return createPortal(
    <div
      style={{ left: `${Math.round(left)}px`, top: `${Math.round(top)}px`, width: `${cardW}px` }}
      className="pointer-events-none fixed z-[9999] border border-[#342C21] bg-[#080706]/[0.96] p-2.5 text-[#EDE5D5] shadow-[0_14px_34px_rgba(0,0,0,0.92)] backdrop-blur-[4px]"
    >
      <PoeDivider />

      {combined ? (
        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-1.5">
            <PoePlate tone="gold">Combined Query</PoePlate>
            <PoePlate className="tabular-nums">
              {combined.pseudoStatId && combined.mode !== "count"
                ? "Combined Total"
                : combined.mode === "count"
                  ? `Count ≥ ${combined.countMin}`
                  : "Weighted Sum"}
            </PoePlate>
          </div>

          <div className="font-poe text-[12px] font-semibold leading-snug text-[#F3E6C6]">
            {combined.label}
          </div>

          <div className="poe-inset border border-[#28231D] bg-[#191612] px-2 py-1.5 text-[11px] text-[#C5BCB0]">
            <div className="flex items-center justify-between">
              <span className="text-[#857C6E]">Combined Value</span>
              <span className="font-semibold text-[#EDE5D5] tabular-nums">
                {combined.totalValue}
              </span>
            </div>
            <div className="mt-1 flex flex-col gap-0.5 border-t border-[#25201A] pt-1 text-[10.5px] text-[#9E9587]">
              {combined.statEntries.map((entry) => (
                <div key={entry.id} className="flex items-center justify-between gap-2">
                  <span className="truncate">{/\bstat_\d+/.test(entry.label) ? "Matching modifier" : entry.label}</span>
                  {entry.weight > 1 && (
                    <span className="shrink-0 text-[#DFC38E] tabular-nums">×{entry.weight}</span>
                  )}
                </div>
              ))}
            </div>
          </div>

          {(combined.mergedTierLabel || combined.mergedScoreBreakdown) && (
            <div className="text-[11px] text-[#D7BC86] tabular-nums">
              {[combined.mergedTierLabel, combined.mergedScoreBreakdown].filter(Boolean).join(" · ")}
            </div>
          )}
          <p className="text-[10.5px] leading-relaxed text-[#A89E8E]">
            {combined.valueReason}
          </p>
        </div>
      ) : mod ? (
        (() => {
          const grp = groupLabel(mod);
          const rangeText = formatRangeText(mod);
          const pct =
            typeof mod.rollPercentile === "number" && Number.isFinite(mod.rollPercentile)
              ? Math.round(mod.rollPercentile)
              : null;
          const isTopTier = mod.tier !== null && mod.tier !== undefined && mod.tier <= 2;
          const reason =
            anchor.scoreDetail?.reason ||
            (anchor.autoSelected
              ? "Auto-selected for price comparison."
              : "Check manually to include in search.");

          return (
            <div className="flex flex-col gap-2">
              {/* Affix and tier */}
              <div className="flex flex-wrap items-center justify-between gap-1.5">
                <div className="flex items-center gap-1.5">
                  <PoePlate tone={grp.tone}>{grp.text}</PoePlate>
                  {mod.modName && (
                    <span className="truncate text-[11px] font-semibold text-[#EDE5D5]">
                      "{mod.modName}"
                    </span>
                  )}
                </div>

                {mod.tier !== null && mod.tier !== undefined && (
                  <PoePlate tone={mod.tier === 1 ? "rare" : isTopTier ? "gold" : "iron"}>
                    Tier {mod.tier}
                    {mod.maxTier ? ` / ${mod.maxTier}` : ""}
                  </PoePlate>
                )}
              </div>

              {/* Mod text */}
              <div className="text-[11.5px] leading-snug text-[#EDE5D5]">{mod.text}</div>

              {/* Mod Level & Roll Range Grid */}
              {(mod.modLevel || rangeText) && (
                <div className="flex flex-col gap-1.5 poe-inset border border-[#28231D] bg-[#191612] px-2 py-1.5 text-[11px]">
                  {mod.modLevel && (
                    <div className="flex items-center justify-between">
                      <span className="text-[#857C6E]">Mod Level (Req. iLvl)</span>
                      <span className="font-semibold text-[#DFC38E] tabular-nums">
                        {mod.modLevel}
                      </span>
                    </div>
                  )}
                  {rangeText && (
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[#857C6E]">Tier Roll Range</span>
                      <span className="font-medium text-[#EDE5D5] tabular-nums">{rangeText}</span>
                    </div>
                  )}
                  {pct !== null && (
                    <div className="mt-0.5 flex flex-col gap-1">
                      <div className="flex items-center justify-between text-[10px]">
                        <span className="text-[#857C6E]">Roll Quality</span>
                        <span
                          className={`font-semibold tabular-nums ${
                            pct >= 80
                              ? "text-[#74DF84]"
                              : pct >= 45
                                ? "text-[#DFC38E]"
                                : "text-[#C5BCB0]"
                          }`}
                        >
                          {pct}%
                        </span>
                      </div>
                      <div className="h-1.5 w-full overflow-hidden bg-[#2A251F]">
                        <div
                          style={{ width: `${Math.max(4, Math.min(100, pct))}%` }}
                          className={`h-full ${
                            pct >= 80
                              ? "bg-gradient-to-r from-[#45A857] to-[#74DF84]"
                              : pct >= 45
                                ? "bg-gradient-to-r from-[#8C703E] to-[#DFC38E]"
                                : "bg-[#6E6356]"
                          }`}
                        />
                      </div>
                    </div>
                  )}
                </div>
              )}

              {anchor.scoreDetail?.score5 != null && (
                <div className="flex justify-between text-[11px] text-[#D7BC86]">
                  <span>Smart Value</span><span>{anchor.scoreDetail.score5.toFixed(1)} / 5</span>
                </div>
              )}
              {/* Plain-English Value Reason */}
              <div className="flex items-start gap-1.5 text-[10.5px] leading-relaxed">
                <span
                  className={`mt-1 h-1.5 w-1.5 shrink-0 ${
                    anchor.autoSelected ? "bg-[#74DF84]" : "bg-[#857C6E]"
                  }`}
                />
                <span className={anchor.autoSelected ? "text-[#C8E8CD]" : "text-[#9E9587]"}>
                  {reason}
                </span>
              </div>
            </div>
          );
        })()
      ) : null}
    </div>,
    document.body,
  );
}
