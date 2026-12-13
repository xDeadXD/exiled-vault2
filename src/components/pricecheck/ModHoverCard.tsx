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

function groupLabel(mod: ParsedItemMod): { text: string; badgeClass: string } {
  if (mod.group === "fractured") {
    return {
      text: mod.affixKind ? `Fractured ${mod.affixKind}` : "Fractured",
      badgeClass: "border-[#9F8248]/70 bg-[#2C2415] text-[#E6C782]",
    };
  }
  if (mod.group === "desecrated") {
    return {
      text: mod.affixKind ? `Desecrated ${mod.affixKind}` : "Desecrated",
      badgeClass: "border-[#3D8256]/70 bg-[#14281D] text-[#7BE3A0]",
    };
  }
  if (mod.group === "implicit") {
    return {
      text: "Implicit",
      badgeClass: "border-[#5D5346]/70 bg-[#221E1A] text-[#D8CEBE]",
    };
  }
  if (mod.group === "crafted") {
    return {
      text: "Crafted",
      badgeClass: "border-[#4A68A0]/70 bg-[#182338] text-[#A2BDF8]",
    };
  }
  if (mod.group === "enchant") {
    return {
      text: "Enchantment",
      badgeClass: "border-[#6F5898]/70 bg-[#231B33] text-[#C8B2F5]",
    };
  }
  if (mod.group === "rune") {
    return {
      text: mod.isBonded ? "Bonded Socketed Augment" : "Socketed Augment",
      badgeClass: "border-[#4F483E]/70 bg-[#1D1A16] text-[#A99F91]",
    };
  }
  if (mod.affixKind === "Prefix") {
    return {
      text: "Prefix",
      badgeClass: "border-[#6E5D42]/80 bg-[#272017] text-[#DFC38E]",
    };
  }
  if (mod.affixKind === "Suffix") {
    return {
      text: "Suffix",
      badgeClass: "border-[#4D648A]/80 bg-[#182132] text-[#A9C2F5]",
    };
  }
  return {
    text: "Explicit",
    badgeClass: "border-[#4A4033] bg-[#1F1C18] text-[#C5BCB0]",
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
      className="pointer-events-none fixed z-[9999] rounded-[4px] border border-[#6E5D42] bg-[#13110E]/97 p-2.5 text-[#EDE5D5] shadow-[0_14px_34px_rgba(0,0,0,0.88)] backdrop-blur-[4px]"
    >
      <div
        aria-hidden="true"
        className="mb-2 h-px w-full bg-gradient-to-r from-transparent via-[#9A8054]/80 to-transparent"
      />

      {combined ? (
        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-1.5">
            <span className="rounded-[2px] border border-[#8A7045] bg-[#2B2214] px-1.5 py-0.5 text-[10px] font-semibold tracking-wide text-[#F0D59B] uppercase">
              Combined Query
            </span>
            <span className="rounded-[2px] border border-[#3E362A] bg-[#1C1813] px-1.5 py-0.5 text-[10px] font-medium text-[#C5BCB0] tabular-nums">
              {combined.pseudoStatId && combined.mode !== "count"
                ? "Combined Total"
                : combined.mode === "count"
                  ? `Count ≥ ${combined.countMin}`
                  : "Weighted Sum"}
            </span>
          </div>

          <div className="font-poe text-[12px] font-semibold leading-snug text-[#F3E6C6]">
            {combined.label}
          </div>

          <div className="rounded-[3px] border border-[#28231D] bg-[#191612] px-2 py-1.5 text-[11px] text-[#C5BCB0]">
            <div className="flex items-center justify-between">
              <span className="text-[#857C6E]">Combined Value</span>
              <span className="font-semibold text-[#EDE5D5] tabular-nums">
                {combined.totalValue}
              </span>
            </div>
            <div className="mt-1 flex flex-col gap-0.5 border-t border-[#25201A] pt-1 text-[10.5px] text-[#9E9587]">
              {combined.statEntries.map((entry) => (
                <div key={entry.id} className="flex items-center justify-between gap-2">
                  <span className="truncate">{entry.label}</span>
                  {entry.weight > 1 && (
                    <span className="shrink-0 text-[#DFC38E] tabular-nums">×{entry.weight}</span>
                  )}
                </div>
              ))}
            </div>
          </div>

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
              {/* Affix Type + Tier Pill */}
              <div className="flex flex-wrap items-center justify-between gap-1.5">
                <div className="flex items-center gap-1.5">
                  <span
                    className={`rounded-[2px] border px-1.5 py-0.5 text-[10px] font-semibold tracking-wide uppercase ${grp.badgeClass}`}
                  >
                    {grp.text}
                  </span>
                  {mod.modName && (
                    <span className="truncate text-[11px] font-semibold text-[#EDE5D5]">
                      "{mod.modName}"
                    </span>
                  )}
                </div>

                {mod.tier !== null && mod.tier !== undefined && (
                  <span
                    className={`rounded-[2px] border px-1.5 py-0.5 text-[10px] font-bold tabular-nums ${
                      mod.tier === 1
                        ? "border-[#C8A14B] bg-[#362910] text-[#F9E097]"
                        : isTopTier
                          ? "border-[#8A7045] bg-[#261E12] text-[#E6C782]"
                          : "border-[#3B342B] bg-[#1C1915] text-[#B8AEA0]"
                    }`}
                  >
                    Tier {mod.tier}
                    {mod.maxTier ? ` / ${mod.maxTier}` : ""}
                  </span>
                )}
              </div>

              {/* Mod text */}
              <div className="text-[11.5px] leading-snug text-[#EDE5D5]">{mod.text}</div>

              {/* Mod Level & Roll Range Grid */}
              {(mod.modLevel || rangeText) && (
                <div className="flex flex-col gap-1.5 rounded-[3px] border border-[#28231D] bg-[#191612] px-2 py-1.5 text-[11px]">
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
                      <div className="h-1.5 w-full overflow-hidden rounded-full bg-[#2A251F]">
                        <div
                          style={{ width: `${Math.max(4, Math.min(100, pct))}%` }}
                          className={`h-full rounded-full ${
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

              {/* Plain-English Value Reason */}
              <div className="flex items-start gap-1.5 text-[10.5px] leading-relaxed">
                <span
                  className={`mt-1 h-1.5 w-1.5 shrink-0 rounded-full ${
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
