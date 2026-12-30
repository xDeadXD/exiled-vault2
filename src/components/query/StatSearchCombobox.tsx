import { PoeButton, PoePlate, PoeInputWell, type PoePlateTone } from "@/components/poe2";
import { useEffect, useMemo, useRef, useState } from "react";
import { Search, X } from "lucide-react";
import { TRADE_STAT_FAMILY_MANIFEST } from "@/lib/tradeStatFamilies";
import { useAppStore } from "@/store/useAppStore";
import type { TradeCatalogStat } from "@/types/app";

interface StatSearchComboboxProps {
  stats: TradeCatalogStat[];
  statById: Record<string, TradeCatalogStat>;
  valueId: string;
  onSelect: (statId: string) => void;
  inWeightGroup?: boolean;
  onSelectFamilyTotal?: (familyId: string) => void;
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
  "enchant",
  "rune",
  "fractured",
  "desecrated",
  "crafted",
  "pseudo",
  "skill",
] as const;

const PAGE_INITIAL = 50;
const PAGE_STEP = 100;

function formatStatDisplayLabel(stat: TradeCatalogStat): string {
  const flat = stat.text.replace(/\n/g, " / ");
  if (
    flat.toLowerCase().startsWith("when stealing #") ||
    flat.includes("#")
  ) {
    // Keep Headhunter stealing descriptions crystal clear & distinct across all 5 outcomes
    if (
      stat.id === "enchant.stat_1030618737" ||
      stat.id === "enchant.stat_507999380" ||
      stat.id === "enchant.stat_4029996157" ||
      stat.id === "enchant.stat_1263439668" ||
      stat.id === "enchant.stat_3139889462"
    ) {
      return flat.replace("#", "<Modifier>");
    }
  }
  return flat;
}

/**
 * Instant tokenized search combobox across all ~9,517 live PoE 2 `/api/trade2/data/stats` entries:
 * - Searches canonical text, merged aliases, and declared choice labels
 * - Deduplicates strictly by full stat ID while preserving group badges
 * - Hides internal DNT entries and raw IDs outside Developer Mode
 * - Supports incremental paging so every matching stat is reachable beyond 50
 */
export function StatSearchCombobox({
  stats,
  statById,
  valueId,
  onSelect,
  inWeightGroup = false,
  onSelectFamilyTotal,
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
  const resolvedDisplay = selectedStat ? formatStatDisplayLabel(selectedStat) : displayFallback;

  const [query, setQuery] = useState(resolvedDisplay);
  const [groupFilter, setGroupFilter] =
    useState<(typeof QUICK_GROUP_FILTERS)[number]>("all");
  const [open, setOpen] = useState(false);
  const [openUpward, setOpenUpward] = useState(false);
  const [highlightIdx, setHighlightIdx] = useState(0);
  const [visibleLimit, setVisibleLimit] = useState(PAGE_INITIAL);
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

  const allMatches = useMemo(() => {
    const raw = query.trim().toLowerCase();
    const tokens = raw.split(/\s+/).filter(Boolean);
    const seenIds = new Set<string>();
    const results: { stat: TradeCatalogStat; score: number }[] = [];

    for (const s of stats) {
      if (seenIds.has(s.id)) continue;
      if (groupFilter !== "all" && s.group !== groupFilter) continue;
      if (!developerMode && s.isInternalDnt && s.id !== valueId) continue;

      if (tokens.length === 0) {
        seenIds.add(s.id);
        results.push({ stat: s, score: s.group === "explicit" ? 20 : 10 });
        continue;
      }

      const textLow = formatStatDisplayLabel(s).toLowerCase();
      const rawTextLow = s.text.toLowerCase();
      const aliasLow = (s.aliases ?? []).join(" ").toLowerCase();
      const optionsLow = (s.options ?? []).map((o) => o.text).join(" ").toLowerCase();
      const idLow = developerMode ? s.id.toLowerCase() : "";
      const hay = `${textLow} ${rawTextLow} ${aliasLow} ${optionsLow}`;

      let ok = true;
      for (const tok of tokens) {
        if (!hay.includes(tok) && !(developerMode && idLow.includes(tok)) && s.group !== tok) {
          ok = false;
          break;
        }
      }
      if (!ok) continue;

      let score = 0;
      if (textLow === raw || rawTextLow === raw || (developerMode && idLow === raw)) score += 120;
      else if (textLow.startsWith(raw) || rawTextLow.startsWith(raw)) score += 60;
      else if (textLow.includes(raw) || rawTextLow.includes(raw)) score += 35;
      else if (aliasLow.includes(raw)) score += 28;
      else if (optionsLow.includes(raw)) score += 22;

      if (s.group === "explicit") score += 12;
      else if (s.group === "pseudo") score += 10;
      else if (s.group === "enchant") score += 8;
      else if (s.group === "implicit") score += 6;
      score -= Math.min(30, Math.floor(s.text.length / 4));

      seenIds.add(s.id);
      results.push({ stat: s, score });
    }

    results.sort(
      (a, b) =>
        b.score - a.score ||
        a.stat.text.length - b.stat.text.length ||
        a.stat.id.localeCompare(b.stat.id),
    );
    return results.map((r) => r.stat);
  }, [stats, query, groupFilter, developerMode, valueId]);

  useEffect(() => {
    setHighlightIdx(0);
    setVisibleLimit(PAGE_INITIAL);
  }, [query, groupFilter]);

  const matchingFamilies = useMemo(() => {
    if (!inWeightGroup || !onSelectFamilyTotal) return [];
    const raw = query.trim().toLowerCase();
    if (!raw) return TRADE_STAT_FAMILY_MANIFEST.families;
    const tokens = raw.split(/\s+/).filter(Boolean);
    return TRADE_STAT_FAMILY_MANIFEST.families.filter((fam) => {
      const hay = [fam.label, fam.displayTemplate, ...fam.searchAliases].join(" ").toLowerCase();
      return tokens.every((tok) => hay.includes(tok));
    });
  }, [inWeightGroup, onSelectFamilyTotal, query]);

  const visibleMatches = useMemo(
    () => allMatches.slice(0, visibleLimit),
    [allMatches, visibleLimit],
  );
  const remainingCount = Math.max(0, allMatches.length - visibleMatches.length);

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
            if (selectedStat && query === resolvedDisplay) {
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
              setHighlightIdx((i) => {
                const next = Math.min(visibleMatches.length - 1, i + 1);
                if (next >= visibleMatches.length - 3 && remainingCount > 0) {
                  setVisibleLimit((lim) => lim + PAGE_STEP);
                }
                return next;
              });
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setHighlightIdx((i) => Math.max(0, i - 1));
            } else if (e.key === "Enter" && open) {
              e.preventDefault();
              if (visibleMatches[highlightIdx]) {
                const chosen = visibleMatches[highlightIdx];
                onSelect(chosen.id);
                setQuery(formatStatDisplayLabel(chosen));
                setOpen(false);
              }
            } else if (e.key === "Escape") {
              setOpen(false);
              setQuery(resolvedDisplay);
            }
          }}
          placeholder="Search PoE 2 stat (e.g. maximum Life, When stealing, Allocates)..."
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
          className={`poe-option-list poe-scroll absolute left-0 z-50 w-full min-w-[360px] overflow-hidden border border-[#4A4033] bg-[#141210] shadow-[0_18px_36px_rgba(0,0,0,0.9)] ${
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
              {visibleMatches.length} / {allMatches.length.toLocaleString("en-US")}
            </span>
          </div>

          <div role="listbox" className="max-h-[260px] overflow-y-auto py-1">
            {matchingFamilies.length > 0 && onSelectFamilyTotal && (
              <div className="border-b border-[#2A251F] bg-[#181511] pb-1">
                {matchingFamilies.map((fam) => (
                  <button
                    key={`family-total-${fam.id}`}
                    type="button"
                    role="option"
                    aria-selected={false}
                    onClick={() => {
                      onSelectFamilyTotal(fam.id);
                      setOpen(false);
                    }}
                    className="poe-option flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[11.5px] text-[#EDE5D5] transition-colors hover:bg-[#3E362A]/85"
                  >
                    <PoePlate tone="gold" className="poe-tag w-[68px] shrink-0">
                      Total (4)
                    </PoePlate>
                    <span className="min-w-0 flex-1 truncate font-medium">
                      {fam.label} — Explicit (+Frac/Craft/Des) + Implicit + Rune + Enchant
                    </span>
                  </button>
                ))}
              </div>
            )}

            {visibleMatches.length === 0 ? (
              <div className="px-3 py-4 text-center text-[11.5px] text-[#857C6E]">
                No matching PoE 2 stats found.
              </div>
            ) : (
              <>
                {visibleMatches.map((st, idx) => {
                  const active = idx === highlightIdx;
                  const badge = STAT_GROUP_BADGES[st.group] ?? {
                    label: developerMode ? st.group : "Stat",
                    tone: "iron",
                  };
                  const label = formatStatDisplayLabel(st);
                  return (
                    <button
                      key={st.id}
                      type="button"
                      role="option"
                      aria-selected={active}
                      onMouseEnter={() => setHighlightIdx(idx)}
                      onClick={() => {
                        onSelect(st.id);
                        setQuery(label);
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
                      <span className="min-w-0 flex-1 truncate">
                        {label}
                        {inWeightGroup && st.group === "explicit" && (
                          <span className="ml-1.5 text-[10px] text-[#A48B62]">
                            · All explicit rolls (includes fractured, crafted and desecrated)
                          </span>
                        )}
                      </span>
                    </button>
                  );
                })}
                {remainingCount > 0 && (
                  <div className="border-t border-[#221E19] px-2.5 py-1.5 text-center">
                    <PoeButton
                      size="xs"
                      variant="iron"
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => setVisibleLimit((lim) => lim + PAGE_STEP)}
                    >
                      Show more ({remainingCount.toLocaleString("en-US")} remaining)
                    </PoeButton>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
