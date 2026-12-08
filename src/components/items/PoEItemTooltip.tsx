import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { PoEItemNameplate } from "@/components/items/PoEItemNameplate";
import { parseRichItemJson } from "@/lib/clipboardParser";
import type { RichItemMetadata } from "@/types/app";

interface PoEItemTooltipProps {
  name: string;
  baseType?: string;
  rarity: string;
  itemJson?: string;
  richItem?: RichItemMetadata | null;
  preferSide?: "right" | "left";
  children: React.ReactNode;
}

const RARITY_STYLES: Record<
  string,
  { border: string; headerBg: string; titleColor: string; barGradient: string }
> = {
  Unique: {
    border: "#8E4B1E",
    headerBg: "linear-gradient(180deg, #3A1E0D 0%, #241309 100%)",
    titleColor: "#DF7F3B",
    barGradient: "linear-gradient(90deg, transparent, #AF6025, transparent)",
  },
  Rare: {
    border: "#9B8A3F",
    headerBg: "linear-gradient(180deg, #352F14 0%, #211D0E 100%)",
    titleColor: "#F2E27D",
    barGradient: "linear-gradient(90deg, transparent, #B6A44B, transparent)",
  },
  Magic: {
    border: "#4B5D9E",
    headerBg: "linear-gradient(180deg, #19223E 0%, #121728 100%)",
    titleColor: "#889EFF",
    barGradient: "linear-gradient(90deg, transparent, #5E75C4, transparent)",
  },
  Currency: {
    border: "#7E6E52",
    headerBg: "linear-gradient(180deg, #2C251B 0%, #1B1712 100%)",
    titleColor: "#D6C5A4",
    barGradient: "linear-gradient(90deg, transparent, #9C8A67, transparent)",
  },
  Gem: {
    border: "#1C7A75",
    headerBg: "linear-gradient(180deg, #0E2B2A 0%, #0B1D1C 100%)",
    titleColor: "#33BFB8",
    barGradient: "linear-gradient(90deg, transparent, #1BA29B, transparent)",
  },
  Normal: {
    border: "#5A5247",
    headerBg: "linear-gradient(180deg, #24211D 0%, #181613 100%)",
    titleColor: "#DDD6CC",
    barGradient: "linear-gradient(90deg, transparent, #7A7063, transparent)",
  },
};

export function rarityTextClass(rarity: string): string {
  switch (rarity) {
    case "Unique":
      return "text-[#DF7F3B]";
    case "Rare":
      return "text-[#F2E27D]";
    case "Magic":
      return "text-[#889EFF]";
    case "Currency":
      return "text-[#D6C5A4]";
    case "Gem":
      return "text-[#33BFB8]";
    default:
      return "text-[#EDE5D5]";
  }
}

/**
 * Formats GGG trade2 displayMode=3 property strings like
 * `"Consumes {0} of {1} Charges on use: 20, 53"` into clean PoE 2 tooltip text
 * with interpolated numeric values highlighted in warm ivory.
 */
function renderTooltipProperty(raw: string) {
  const colonIdx = raw.indexOf(":");
  if (colonIdx > 0 && /\{\d+\}/.test(raw.slice(0, colonIdx))) {
    const template = raw.slice(0, colonIdx);
    const values = raw
      .slice(colonIdx + 1)
      .split(",")
      .map((v) => v.trim());
    const parts = template.split(/(\{\d+\})/g);
    return (
      <>
        {parts.map((part, idx) => {
          const m = /^\{(\d+)\}$/.exec(part);
          if (m) {
            const val = values[Number(m[1])] ?? "";
            return (
              <span key={idx} className="text-[#EDE5D5]">
                {val}
              </span>
            );
          }
          return <span key={idx}>{part}</span>;
        })}
      </>
    );
  }
  if (colonIdx > 0) {
    const label = raw.slice(0, colonIdx + 1);
    const val = raw.slice(colonIdx + 1).trim();
    if (val) {
      return (
        <>
          <span>{label} </span>
          <span className="text-[#EDE5D5]">{val}</span>
        </>
      );
    }
  }
  return raw;
}

/**
 * Authentic Path of Exile 2 dark-RPG hover item tooltip rendered in a fixed viewport-clamped portal.
 * Supports rarity frames, properties, requirements, implicit/explicit/enchant/rune mods,
 * inline `C` (Crafted), `F` (Fractured), and `D` (Desecrated) mod badges, Corrupted state,
 * and warm-gold italic flavour text.
 */
export function PoEItemTooltip({
  name,
  baseType,
  rarity,
  itemJson,
  richItem,
  preferSide = "right",
  children,
}: PoEItemTooltipProps) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ left: number; top: number }>({ left: 0, top: 0 });
  const triggerRef = useRef<HTMLDivElement>(null);
  const tooltipRef = useRef<HTMLDivElement>(null);

  const meta = richItem ?? (itemJson ? parseRichItemJson(itemJson) : null);
  const style = RARITY_STYLES[rarity] ?? RARITY_STYLES.Normal;

  const updatePosition = (measuredHeight?: number) => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const tooltipW = 340;
    const tooltipH = measuredHeight ?? 340;
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    let left = preferSide === "left" ? rect.left - tooltipW - 14 : rect.right + 14;
    let top = rect.top - 12;

    if (preferSide === "left" && left < 12) {
      left = Math.min(vw - tooltipW - 12, rect.right + 14);
    } else if (preferSide !== "left" && left + tooltipW > vw - 16) {
      left = Math.max(64, rect.left);
      top = rect.bottom + 8;
    }
    if (top + tooltipH > vh - 12) {
      top = Math.max(12, vh - tooltipH - 12);
    }
    if (top < 12) top = 12;

    setPos({ left, top });
  };

  useLayoutEffect(() => {
    if (!open || !tooltipRef.current) return;
    const h = tooltipRef.current.getBoundingClientRect().height;
    if (h > 0) {
      updatePosition(h);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, itemJson, preferSide]);

  useEffect(() => {
    if (!open) return;
    const close = () => setOpen(false);
    window.addEventListener("scroll", close, true);
    return () => window.removeEventListener("scroll", close, true);
  }, [open]);

  const displayName = meta?.name || name;
  const displayBase =
    meta?.baseType && meta.baseType !== displayName
      ? meta.baseType
      : baseType && baseType !== displayName
        ? baseType
        : "";

  const hasMods = Boolean(
    meta &&
      (meta.enchantMods.length > 0 ||
        meta.runeMods.length > 0 ||
        meta.implicitMods.length > 0 ||
        meta.fracturedMods.length > 0 ||
        meta.explicitMods.length > 0 ||
        meta.craftedMods.length > 0 ||
        meta.desecratedMods.length > 0),
  );

  return (
    <div
      ref={triggerRef}
      className="inline-flex min-w-0 items-center"
      onMouseEnter={() => {
        updatePosition();
        setOpen(true);
      }}
      onMouseLeave={() => setOpen(false)}
    >
      {children}

      {open &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            ref={tooltipRef}
            role="tooltip"
            style={{
              left: `${pos.left}px`,
              top: `${pos.top}px`,
              borderColor: style.border,
            }}
            className="pointer-events-none fixed z-[999] max-h-[calc(100vh-24px)] w-[336px] overflow-hidden rounded-[4px] border bg-[#0E0D0B]/97 text-center shadow-[0_18px_42px_rgba(0,0,0,0.92)] backdrop-blur-[4px]"
          >
            {/* Authentic 3-Part PoE 2 Rarity Nameplate */}
            <PoEItemNameplate
              name={displayName}
              baseType={displayBase}
              rarity={rarity}
              compact
              className="rounded-none border-x-0 border-t-0"
            />

            <div className="flex flex-col gap-1.5 px-3.5 py-2.5 text-[12px] leading-snug">
              {/* Properties & Item Level */}
              {(meta?.properties.length || meta?.itemLevel || (meta && meta.stackSize > 1)) && (
                <div className="flex flex-col gap-0.5 text-[#A59C8D] tabular-nums">
                  {meta?.properties.map((prop, i) => (
                    <div key={`p-${i}`}>{renderTooltipProperty(prop)}</div>
                  ))}
                  {meta && meta.stackSize > 1 && !meta.properties.some((p) => p.startsWith("Stack Size")) && (
                    <div>
                      Stack Size:{" "}
                      <span className="text-[#EDE5D5]">
                        {meta.stackSize}
                        {meta.maxStackSize ? `/${meta.maxStackSize}` : ""}
                      </span>
                    </div>
                  )}
                  {meta?.itemLevel && (
                    <div>
                      Item Level: <span className="text-[#EDE5D5]">{meta.itemLevel}</span>
                    </div>
                  )}
                </div>
              )}

              {/* Requirements */}
              {meta && meta.requirements.length > 0 && (
                <>
                  <div className="my-0.5 h-px w-full" style={{ background: style.barGradient }} />
                  <div className="text-[11.5px] text-[#9A9080] tabular-nums">
                    Requires {meta.requirements.join(", ")}
                  </div>
                </>
              )}

              {/* Enchant / Rune / Implicit Mods */}
              {meta &&
                (meta.enchantMods.length > 0 ||
                  meta.runeMods.length > 0 ||
                  meta.implicitMods.length > 0) && (
                  <>
                    <div
                      className="my-0.5 h-px w-full"
                      style={{ background: style.barGradient }}
                    />
                    <div className="flex flex-col gap-0.5">
                      {meta.enchantMods.map((m, i) => (
                        <div key={`en-${i}`} className="text-[#B8D4F5]">
                          {m}
                        </div>
                      ))}
                      {meta.runeMods.map((m, i) => {
                        const isBonded = m.toLowerCase().startsWith("bonded:");
                        return (
                          <div
                            key={`rn-${i}`}
                            className="flex items-start justify-center gap-1.5 text-[#94C9E8]"
                          >
                            <span
                              className={`mt-0.5 inline-flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-[2px] border text-[9.5px] font-bold ${
                                isBonded
                                  ? "border-[#4A8B9C] bg-[#122A32] text-[#9BE3F5]"
                                  : "border-[#3D7A96] bg-[#11242E] text-[#8FD4F0]"
                              }`}
                            >
                              {isBonded ? "B" : "R"}
                            </span>
                            <span>{m}</span>
                          </div>
                        );
                      })}
                      {meta.implicitMods.map((m, i) => (
                        <div key={`im-${i}`} className="text-[#8EB1F5]">
                          {m}
                        </div>
                      ))}
                    </div>
                  </>
                )}

              {/* Main Modifiers with F / C / D inline badges */}
              {meta &&
                (meta.fracturedMods.length > 0 ||
                  meta.explicitMods.length > 0 ||
                  meta.craftedMods.length > 0 ||
                  meta.desecratedMods.length > 0) && (
                  <>
                    <div
                      className="my-0.5 h-px w-full"
                      style={{ background: style.barGradient }}
                    />
                    <div className="flex flex-col gap-1">
                      {meta.fracturedMods.map((m, i) => (
                        <div
                          key={`fr-${i}`}
                          className="flex items-start justify-center gap-1.5 text-[#D2B27A]"
                        >
                          <span className="mt-0.5 inline-flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-[2px] border border-[#8E7344] bg-[#2D2415] text-[9.5px] font-bold text-[#E5C98E]">
                            F
                          </span>
                          <span>{m}</span>
                        </div>
                      ))}
                      {meta.explicitMods.map((m, i) => (
                        <div key={`ex-${i}`} className="text-[#8EB1F5]">
                          {m}
                        </div>
                      ))}
                      {meta.craftedMods.map((m, i) => (
                        <div
                          key={`cr-${i}`}
                          className="flex items-start justify-center gap-1.5 text-[#C6E2FF]"
                        >
                          <span className="mt-0.5 inline-flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-[2px] border border-[#4E7AA8] bg-[#142538] text-[9.5px] font-bold text-[#95C8FF]">
                            C
                          </span>
                          <span>{m}</span>
                        </div>
                      ))}
                      {meta.desecratedMods.map((m, i) => (
                        <div
                          key={`ds-${i}`}
                          className="flex items-start justify-center gap-1.5 text-[#7AE8B0]"
                        >
                          <span className="mt-0.5 inline-flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-[2px] border border-[#2F7D56] bg-[#122D20] text-[9.5px] font-bold text-[#74DF84]">
                            D
                          </span>
                          <span>{m}</span>
                        </div>
                      ))}
                    </div>
                  </>
                )}

              {!hasMods && !meta?.properties.length && (
                <div className="text-[11.5px] text-[#857C6E]">
                  {rarity} · {meta?.category || "Path of Exile 2 Item"}
                </div>
              )}

              {/* Corrupted / Twice Corrupted Status */}
              {meta?.corrupted && (
                <>
                  <div className="my-0.5 h-px w-full" style={{ background: style.barGradient }} />
                  <div className="font-semibold tracking-wide text-[#E05A5A]">
                    {meta.properties.some((p) => p.toLowerCase() === "twice corrupted")
                      ? "Twice Corrupted"
                      : "Corrupted"}
                  </div>
                </>
              )}

              {/* Flavour Text */}
              {meta && meta.flavourText.length > 0 && (
                <>
                  <div className="my-0.5 h-px w-full" style={{ background: style.barGradient }} />
                  <div className="space-y-0.5 text-[11.5px] italic text-[#AF7E46]">
                    {meta.flavourText.map((line, i) => (
                      <div key={`fl-${i}`}>{line}</div>
                    ))}
                  </div>
                </>
              )}

              {/* Trade Note */}
              {meta?.note && (
                <>
                  <div className="my-0.5 h-px w-full" style={{ background: style.barGradient }} />
                  <div className="font-mono text-[11px] text-[#C2A677]">{meta.note}</div>
                </>
              )}
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
