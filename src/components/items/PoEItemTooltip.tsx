import { Fragment, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { PoEItemNameplate } from "@/components/items/PoEItemNameplate";
import { PoEItemSeparator } from "./PoEItemSeparator";
import { orderedModifiers } from "@/lib/priceCheckTooltip";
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
    titleColor: "#AF6025",
    barGradient: "linear-gradient(90deg, transparent, #AF6025, transparent)",
  },
  Rare: {
    border: "#9B8A3F",
    headerBg: "linear-gradient(180deg, #352F14 0%, #211D0E 100%)",
    titleColor: "#FFFF77",
    barGradient: "linear-gradient(90deg, transparent, #B6A44B, transparent)",
  },
  Magic: {
    border: "#4B5D9E",
    headerBg: "linear-gradient(180deg, #19223E 0%, #121728 100%)",
    titleColor: "#8888FF",
    barGradient: "linear-gradient(90deg, transparent, #5E75C4, transparent)",
  },
  Currency: {
    border: "#7E6E52",
    headerBg: "linear-gradient(180deg, #2C251B 0%, #1B1712 100%)",
    titleColor: "#AA9E82",
    barGradient: "linear-gradient(90deg, transparent, #9C8A67, transparent)",
  },
  Gem: {
    border: "#1C7A75",
    headerBg: "linear-gradient(180deg, #0E2B2A 0%, #0B1D1C 100%)",
    titleColor: "#1BA29B",
    barGradient: "linear-gradient(90deg, transparent, #1BA29B, transparent)",
  },
  Normal: {
    border: "#5A5247",
    headerBg: "linear-gradient(180deg, #24211D 0%, #181613 100%)",
    titleColor: "#FFFFFF",
    barGradient: "linear-gradient(90deg, transparent, #7A7063, transparent)",
  },
};

export function rarityTextClass(rarity: string): string {
  switch (rarity) {
    case "Unique":
      return "text-[#AF6025]";
    case "Rare":
      return "text-[#FFFF77]";
    case "Magic":
      return "text-[#8888FF]";
    case "Currency":
      return "text-[#AA9E82]";
    case "Gem":
      return "text-[#1BA29B]";
    default:
      return "text-[#FFFFFF]";
  }
}

function renderTooltipProperty(raw: string) {
  const colonIdx = raw.indexOf(":");
  if (colonIdx > 0 && /\{\d+\}/.test(raw.slice(0, colonIdx))) {
    const template = raw.slice(0, colonIdx);
    const isAugmented = raw.toLowerCase().includes("(augmented)");
    const cleanRest = raw.slice(colonIdx + 1).replace(/\s*\(augmented\)\s*/gi, "");
    const values = cleanRest.split(",").map((v) => v.trim());
    const parts = template.split(/(\{\d+\})/g);
    return (
      <>
        {parts.map((part, idx) => {
          const m = /^\{(\d+)\}$/.exec(part);
          if (m) {
            const val = values[Number(m[1])] ?? "";
            return (
              <span key={idx} className={isAugmented ? "text-[#8888FF]" : "text-[#FFFFFF]"}>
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
      const isAugmented = val.toLowerCase().includes("(augmented)");
      const cleanVal = val.replace(/\s*\(augmented\)\s*/gi, "").trim();
      return (
        <>
          <span>{label} </span>
          <span className={isAugmented ? "text-[#8888FF]" : "text-[#FFFFFF]"}>
            {cleanVal}
          </span>
        </>
      );
    }
  }
  return raw;
}

/**
 * Authentic Path of Exile 2 hover item tooltip rendered with Fontin SmallCaps and exact
 * PoE2DB/PoB2 hex colors (`#7F7F7F`, `#FFFFFF`, `#8888FF`, `#B8DAF2`, `#A29162`, `#60C060`, `#D20000`).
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
    const tooltipW = Math.min(352, window.innerWidth - 24);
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

  const displayName = meta?.name || name || meta?.baseType || baseType || "Unknown Item";
  const displayBase =
    meta?.baseType && meta.baseType !== displayName
      ? meta.baseType
      : baseType && baseType !== displayName
        ? baseType
        : "";

  const state = meta?.tooltipState;
  const frame = { name: displayName, baseType: displayBase, rarity, state, itemClass: meta?.itemClass };
  const legacy = meta ? [
    ["enchant", meta.enchantMods], ["rune", meta.runeMods], ["implicit", meta.implicitMods],
    ["fractured", meta.fracturedMods], ["explicit", meta.explicitMods], ["desecrated", meta.desecratedMods],
    ["crafted", meta.craftedMods],
  ] as const : [];
  const mods = orderedModifiers(state?.displayMods?.length ? state.displayMods :
    legacy.flatMap(([group, lines]) => lines.map(text => ({ group, text }))));
  const properties = meta?.properties.filter(t => !state?.veiledLines?.includes(t) && !/^(?:twice corrupted|corrupted|sanctified|mirrored|unidentified|fractured item)/i.test(t)) ?? [];
  const status = new Set(meta?.properties.filter(t => /^(?:sanctified|mirrored|unidentified|fractured item)/i.test(t)));
  if (state?.sanctified) status.add("Sanctified");
  if (state?.fractured) status.add("Fractured Item");
  const blocks: React.ReactNode[] = [];
  if (meta && (properties.length || meta.itemLevel || meta.stackSize > 1)) {
    blocks.push(<div className="text-[#7F7F7F]">
      {properties.map((prop, i) => <div key={i}>{renderTooltipProperty(prop)}</div>)}
      {meta.stackSize > 1 && !properties.some(p => /^Stack Size/i.test(p)) &&
        <div>Stack Size: <span className="text-white">{meta.stackSize}{meta.maxStackSize ? "/" + meta.maxStackSize : ""}</span></div>}
      {meta.itemLevel != null && !properties.some(p => /^Item Level/i.test(p)) &&
        <div>Item Level: <span className="text-white">{meta.itemLevel}</span></div>}
    </div>);
  }
  if (meta?.requirements.length) blocks.push(<div className="text-[#7F7F7F]">Requires: <span className="text-white">{meta.requirements.join(", ")}</span></div>);
  for (const section of ["skills", "runes", "implicit", "affixes"]) {
    const rows = mods.filter(m => m.section === section);
    if (rows.length) blocks.push(<div>{rows.map(({ mod, index, color }) =>
      <div key={index} style={{ color, whiteSpace: "pre-line" }}>{mod.text}</div>)}</div>);
  }
  if (state?.veiledLines?.length) blocks.push(<div className="text-[#60C060]">{state.veiledLines.join(" ")}</div>);
  if (state?.descriptions?.length) blocks.push(<div className="text-[#8888FF]">{state.descriptions.join(" ")}</div>);
  if (meta?.corrupted || status.size) blocks.push(<div>
    {meta?.corrupted && <div className="text-[#D20000]">
      {meta.properties.some(p => /^Twice Corrupted/i.test(p)) ? "Twice Corrupted" : "Corrupted"}
    </div>}
    {[...status].map(t => <div key={t} style={{ color: /fractured/i.test(t) ? "#A29162" : /unidentified/i.test(t) ? "#C45246" : "#EDE5D5" }}>{t}</div>)}
  </div>);
  if (meta?.flavourText.length) blocks.push(<div className="italic text-[#AF6025]">{meta.flavourText.map((t,i) => <div key={i}>{t}</div>)}</div>);
  if (state?.instructions?.length) blocks.push(<div className="italic text-[#7F7F7F]">{state.instructions.join(" ")}</div>);
  if (meta?.note) blocks.push(<div className="font-sans text-[11px] text-[#AA9E82]">{meta.note}</div>);
  if (!blocks.length) blocks.push(<div className="text-[#7F7F7F]">{rarity} · {meta?.category || "Path of Exile 2 Item"}</div>);

  return (
    <div
      ref={triggerRef}
      className="inline-flex max-w-full min-w-0 items-center"
      onMouseEnter={() => {
        updatePosition();
        setOpen(true);
      }}
      onMouseLeave={() => setOpen(false)}
      onFocus={() => { updatePosition(); setOpen(true); }}
      onBlur={() => setOpen(false)}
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
            className="font-poe pointer-events-none fixed z-[999] max-h-[calc(100vh-24px)] w-[352px] max-w-[calc(100vw-24px)] overflow-hidden rounded-[4px] border bg-[#0C0B09]/[0.97] text-center font-normal tracking-normal shadow-[0_18px_42px_rgba(0,0,0,0.92)]"
          >
            <PoEItemNameplate {...frame} compact className="rounded-none border-x-0 border-t-0" />
            <div className="flex flex-col px-3 py-1 text-[14.5px] leading-[1.18]">
              {blocks.map((node, i) => <Fragment key={i}>{i > 0 && <PoEItemSeparator item={frame} />}{node}</Fragment>)}
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}