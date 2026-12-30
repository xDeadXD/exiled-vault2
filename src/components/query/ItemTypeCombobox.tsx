import { PoeButton, PoePlate, PoeInputWell } from "@/components/poe2";
import { useEffect, useMemo, useRef, useState } from "react";
import { Search, Sparkles, X } from "lucide-react";
import type { TradeCatalogItem } from "@/types/app";

interface ItemTypeComboboxProps {
  items: TradeCatalogItem[];
  name: string | null | undefined;
  typeName: string | null | undefined;
  typeDiscriminator?: string | null;
  onSelect: (selection: {
    name: string | null;
    typeName: string | null;
    typeDiscriminator: string | null;
  }) => void;
}

/**
 * Searchable PoE 2 Base Type / Unique picker populated from live `/api/trade2/data/items`.
 */
export function ItemTypeCombobox({
  items,
  name,
  typeName,
  typeDiscriminator,
  onSelect,
}: ItemTypeComboboxProps) {
  const displayValue = useMemo(() => {
    const discSuffix = typeDiscriminator ? ` [${typeDiscriminator}]` : "";
    if (name && typeName) return `${name} (${typeName})${discSuffix}`;
    const primary = name || typeName || "";
    return primary ? `${primary}${discSuffix}` : "";
  }, [name, typeName, typeDiscriminator]);

  const [input, setInput] = useState(displayValue);
  const [open, setOpen] = useState(false);
  const [highlightIdx, setHighlightIdx] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setInput(displayValue);
  }, [displayValue]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open]);

  const matches = useMemo(() => {
    const q = input.trim().toLowerCase();
    if (!q) {
      return items.slice(0, 40);
    }
    const tokens = q.split(/\s+/).filter(Boolean);
    const scored: { item: TradeCatalogItem; score: number }[] = [];
    for (const item of items) {
      const hay = `${item.name ?? ""} ${item.baseType} ${item.disc ?? ""} ${item.groupLabel}`.toLowerCase();
      let allMatch = true;
      for (const t of tokens) {
        if (!hay.includes(t)) {
          allMatch = false;
          break;
        }
      }
      if (!allMatch) continue;
      let score = 0;
      const primary = (item.name ?? item.baseType).toLowerCase();
      if (primary === q) score += 100;
      else if (primary.startsWith(q)) score += 60;
      else if (item.baseType.toLowerCase().startsWith(q)) score += 40;
      if (item.isUnique) score += 5;
      scored.push({ item, score });
      if (scored.length >= 160) break;
    }
    scored.sort((a, b) => b.score - a.score || a.item.baseType.localeCompare(b.item.baseType));
    return scored.slice(0, 45).map((s) => s.item);
  }, [items, input]);

  useEffect(() => {
    setHighlightIdx(0);
  }, [matches.length, input]);

  const commitItem = (item: TradeCatalogItem) => {
    const disc = item.disc?.trim() ? item.disc.trim() : null;
    if (item.isUnique && item.name) {
      onSelect({ name: item.name, typeName: item.baseType, typeDiscriminator: disc });
    } else {
      onSelect({ name: null, typeName: item.baseType, typeDiscriminator: disc });
    }
    setOpen(false);
  };

  return (
    <div ref={rootRef} className="relative w-full">
      <div className="relative flex items-center">
        <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#857C6E]" />
        <PoeInputWell
          type="text"
          value={input}
          onFocus={() => setOpen(true)}
          onChange={(e) => {
            const val = e.target.value;
            setInput(val);
            setOpen(true);
            if (!val.trim()) {
              onSelect({ name: null, typeName: null, typeDiscriminator: null });
            }
          }}
          onKeyDown={(e) => {
            if (!open && (e.key === "ArrowDown" || e.key === "Enter")) {
              setOpen(true);
              return;
            }
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setHighlightIdx((i) => Math.min(matches.length - 1, i + 1));
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setHighlightIdx((i) => Math.max(0, i - 1));
            } else if (e.key === "Enter" && open) {
              e.preventDefault();
              if (matches[highlightIdx]) {
                commitItem(matches[highlightIdx]);
              } else if (input.trim()) {
                onSelect({ name: null, typeName: input.trim(), typeDiscriminator: null });
                setOpen(false);
              }
            } else if (e.key === "Escape") {
              setOpen(false);
            }
          }}
          placeholder="Base type or unique…"
          className="poe-field h-[34px] w-full pr-7 pl-8"
        />
        {(input || name || typeName) && (
          <PoeButton
            size="xs"
            aria-label="Clear item base"
            onClick={() => {
              setInput("");
              onSelect({ name: null, typeName: null, typeDiscriminator: null });
            }}
            className="poe-icon-action absolute right-2"
          >
            <X className="h-3.5 w-3.5" />
          </PoeButton>
        )}
      </div>

      {open && matches.length > 0 && (
        <div
          role="listbox"
          className="poe-option-list poe-scroll absolute top-[calc(100%+4px)] left-0 z-50 max-h-[260px] w-full overflow-y-auto border border-[#4A4033] bg-[#141210] py-1 shadow-[0_16px_32px_rgba(0,0,0,0.88)]"
        >
          {matches.map((item, idx) => {
            const active = idx === highlightIdx;
            const key = `${item.isUnique ? "u" : "b"}-${item.name ?? ""}-${item.baseType}-${item.disc ?? ""}`;
            return (
              <button
                key={key}
                type="button"
                role="option"
                aria-selected={active}
                onMouseEnter={() => setHighlightIdx(idx)}
                onClick={() => commitItem(item)}
                className={`poe-option flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left text-[12px] transition-colors ${
                  active
                    ? "bg-[#3E362A]/80 text-[#EDE5D5]"
                    : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                }`}
              >
                <div className="flex min-w-0 items-center gap-1.5">
                  {item.isUnique && (
                    <Sparkles className="h-3 w-3 shrink-0 text-[#E58742]" />
                  )}
                  <span
                    className={`truncate font-medium ${
                      item.isUnique ? "text-[#E58742]" : "text-[#EDE5D5]"
                    }`}
                  >
                    {item.isUnique && item.name ? item.name : item.baseType}
                  </span>
                  {item.isUnique && (
                    <span className="truncate text-[11px] text-[#857C6E]">
                      {item.baseType}
                    </span>
                  )}
                  {item.disc && (
                    <span className="shrink-0 border border-[#6B5024] bg-[#241A10] px-1 py-0 text-[9.5px] font-semibold uppercase tracking-wide text-[#D99B38]">
                      {item.disc}
                    </span>
                  )}
                </div>
                <PoePlate className="shrink-0">
                  {item.groupLabel}
                </PoePlate>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
