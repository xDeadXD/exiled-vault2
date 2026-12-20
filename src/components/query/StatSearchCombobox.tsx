import { PoeButton, PoePlate, PoeInputWell, type PoePlateTone } from "@/components/poe2";
import { useEffect, useMemo, useRef, useState } from "react";
import { Search, X } from "lucide-react";
import { useAppStore } from "@/store/useAppStore";
import type { TradeCatalogStat } from "@/types/app";

interface StatSearchComboboxProps {
  stats: TradeCatalogStat[];
  statById: Record<string, TradeCatalogStat>;
  valueId: string;
  onSelect: (statId: string) => void;
}

const STAT_GROUP_BADGES: Record<string, { label: string; tone: PoePlateTone }> = {
  explicit: { label: "Explicit", tone: "magic" },
  implicit: { label: "Implicit", tone: "currency" },
  enchant: { label: "Enchant", tone: "magic" },
  rune: { label: "Rune", tone: "gem" },
  fractured: { label: "Fractured", tone: "gold" },
  desecrated: { label: "Desecrated", tone: "gem" },
  crafted: { label: "Crafted", tone: "magic" },
  pseudo: { label: "Pseudo", tone: "iron" },
  skill: { label: "Skill", tone: "gold" },
  sanctum: { label: "Sanctum", tone: "iron" },
};

const QUICK_GROUP_FILTERS = [
  "all",
  "explicit",
  "implicit",
  "rune",
  "fractured",
  "desecrated",
  "pseudo",
] as const;

/**
 * Instant tokenized fuzzy search combobox across all ~8,300 live PoE 2 `/api/trade2/data/stats` entries.
 */
export function StatSearchCombobox({
  stats,
  statById,
  valueId,
  onSelect,
}: StatSearchComboboxProps) {
  const selectedStat = valueId ? statById[valueId] : undefined;
  const developerMode = useAppStore((s) => s.settings.developerMode);
  const displayFallback =
    valueId && !selectedStat
      ? developerMode
        ? valueId
        : stats.length === 0
          ? "Loading modifier…"
          : "Selected modifier"
      : valueId;
  const resolvedDisplay = selectedStat?.text ?? displayFallback;

  const [query, setQuery] = useState(resolvedDisplay);
  const [groupFilter, setGroupFilter] =
    useState<(typeof QUICK_GROUP_FILTERS)[number]>("all");
  const [open, setOpen] = useState(false);
  const [openUpward, setOpenUpward] = useState(false);
  const [highlightIdx, setHighlightIdx] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);

  const openDropdown = () => {
    if (rootRef.current && typeof window !== "undefined") {
      const rect = rootRef.current.getBoundingClientRect();
      setOpenUpward(window.innerHeight - rect.bottom < 290 && rect.top > 260);
    }
    setOpen(true);
  };

  useEffect(() => {
    setQuery(resolvedDisplay);
  }, [resolvedDisplay]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
        setQuery(resolvedDisplay);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open, resolvedDisplay]);

  const matches = useMemo(() => {
    const raw = query.trim().toLowerCase();
    const tokens = raw.split(/\s+/).filter(Boolean);
    const results: { stat: TradeCatalogStat; score: number }[] = [];

    for (const s of stats) {
      if (groupFilter !== "all" && s.group !== groupFilter) continue;
      if (tokens.length === 0) {
        results.push({ stat: s, score: s.group === "explicit" ? 20 : 10 });
        if (results.length >= 60) break;
        continue;
      }

      const textLow = s.text.toLowerCase();
      const idLow = s.id.toLowerCase();
      let ok = true;
      for (const tok of tokens) {
        if (!textLow.includes(tok) && !idLow.includes(tok) && s.group !== tok) {
          ok = false;
          break;
        }
      }
      if (!ok) continue;

      let score = 0;
      if (textLow === raw || idLow === raw) score += 120;
      else if (textLow.startsWith(raw)) score += 60;
      else if (textLow.includes(raw)) score += 35;
      // Prefer explicit/pseudo slightly over niche groups when tie-breaking
      if (s.group === "explicit") score += 12;
      else if (s.group === "pseudo") score += 10;
      else if (s.group === "implicit") score += 6;
      // Shorter templates are usually more direct matches ("# to maximum Life" over long conditional mods)
      score -= Math.min(30, Math.floor(s.text.length / 4));

      results.push({ stat: s, score });
      if (results.length >= 300) break;
    }

    results.sort((a, b) => b.score - a.score || a.stat.text.length - b.stat.text.length);
    return results.slice(0, 50).map((r) => r.stat);
  }, [stats, query, groupFilter]);

  useEffect(() => {
    setHighlightIdx(0);
  }, [matches.length, query, groupFilter]);

  const selectedBadge = selectedStat ? STAT_GROUP_BADGES[selectedStat.group] : null;

  return (
    <div ref={rootRef} className="relative min-w-0 flex-1">
      <div className="relative flex items-center">
        {selectedBadge && !open ? (
          <PoePlate tone={selectedBadge.tone} className="poe-tag pointer-events-none absolute left-1.5">
            {selectedBadge.label}
          </PoePlate>
        ) : (
          <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#857C6E]" />
        )}

        <PoeInputWell
          type="text"
          value={query}
          onFocus={() => {
            openDropdown();
            if (selectedStat && query === selectedStat.text) {
              setQuery("");
            }
          }}
          onChange={(e) => {
            setQuery(e.target.value);
            openDropdown();
          }}
          onKeyDown={(e) => {
            if (!open && e.key === "ArrowDown") {
              openDropdown();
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
                onSelect(matches[highlightIdx].id);
                setQuery(matches[highlightIdx].text);
                setOpen(false);
              }
            } else if (e.key === "Escape") {
              setOpen(false);
              setQuery(selectedStat?.text ?? valueId);
            }
          }}
          placeholder="Search PoE 2 stat (e.g. maximum Life, Fire Resistance, + to Level of)..."
          className={`poe-field h-[32px] w-full border border-[#2A251F] bg-[#110F0D] pr-7 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none ${
            selectedBadge && !open ? "poe-field-badged" : "pl-8"
          }`}
        />

        {valueId && (
          <PoeButton
            size="xs"
            aria-label="Clear stat selection"
            onClick={() => {
              onSelect("");
              setQuery("");
              setOpen(true);
            }}
            className="poe-icon-action absolute right-2"
          >
            <X className="h-3 w-3" />
          </PoeButton>
        )}
      </div>

      {open && (
        <div
          className={`poe-option-list poe-scroll absolute left-0 z-50 w-full min-w-[340px] overflow-hidden border border-[#4A4033] bg-[#141210] shadow-[0_18px_36px_rgba(0,0,0,0.9)] ${
            openUpward ? "bottom-[calc(100%+4px)]" : "top-[calc(100%+4px)]"
          }`}
        >
          {/* Quick Group Filter Bar */}
          <div className="flex flex-wrap items-center gap-1 border-b border-[#221E19] bg-[#110F0D] px-2 py-1.5">
            {QUICK_GROUP_FILTERS.map((g) => (
              <PoeButton
                size="xs"
                variant={groupFilter === g ? "gold" : "iron"}
                key={g}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => setGroupFilter(g)}
                className="capitalize"
              >
                {g}
              </PoeButton>
            ))}
            <span className="ml-auto text-[10px] text-[#6E665A] tabular-nums">
              {matches.length} shown
            </span>
          </div>

          <div role="listbox" className="max-h-[250px] overflow-y-auto py-1">
            {matches.length === 0 ? (
              <div className="px-3 py-4 text-center text-[11.5px] text-[#857C6E]">
                No matching PoE 2 stats found.
              </div>
            ) : (
              matches.map((st, idx) => {
                const active = idx === highlightIdx;
                const badge = STAT_GROUP_BADGES[st.group] ?? {
                  label: developerMode ? st.group : "Stat",
                  tone: "iron",
                };
                return (
                  <button
                    key={st.id}
                    type="button"
                    role="option"
                    aria-selected={active}
                    onMouseEnter={() => setHighlightIdx(idx)}
                    onClick={() => {
                      onSelect(st.id);
                      setQuery(st.text);
                      setOpen(false);
                    }}
                    className={`poe-option flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[11.5px] transition-colors ${
                      active
                        ? "bg-[#3E362A]/85 text-[#EDE5D5]"
                        : "text-[#C5BCB0] hover:bg-[#1F1C18]"
                    }`}
                  >
                    <PoePlate tone={badge.tone} className="poe-tag w-[68px] shrink-0">
                      {badge.label}
                    </PoePlate>
                    <span className="min-w-0 flex-1 truncate">{st.text.replace(/\n/g, " / ")}</span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
