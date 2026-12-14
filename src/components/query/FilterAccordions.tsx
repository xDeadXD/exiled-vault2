import { useMemo, useState } from "react";
import { ChevronDown, ChevronRight, RotateCcw, X } from "lucide-react";
import { SelectField } from "@/components/ui/SelectField";
import { useAppStore } from "@/store/useAppStore";
import type {
  ComplexFilterGroup,
  ComplexFilterValue,
  TradeFilterFieldSchema,
  TradeFilterGroupSchema,
} from "@/types/app";

interface FilterAccordionsProps {
  schemaGroups: TradeFilterGroupSchema[];
  activeFilters: Record<string, ComplexFilterGroup>;
  onChangeFilter: (groupId: string, fieldId: string, value: ComplexFilterValue | null) => void;
  onClearGroup: (groupId: string) => void;
}

const GROUP_DISPLAY_ORDER = [
  "equipment_filters",
  "type_filters",
  "trade_filters",
  "misc_filters",
  "map_filters",
  "req_filters",
];

/**
 * Collapsible live-schema PoE 2 filter accordions driven directly by cached
 * `GET /api/trade2/data/filters` (zero hardcoded PoE 1 assumptions).
 * Note: `type_filters.category` & `type_filters.rarity` live in the top primary bar;
 * `type_filters` here surfaces `ilvl` & `quality`.
 */
export function FilterAccordions({
  schemaGroups,
  activeFilters,
  onChangeFilter,
  onClearGroup,
}: FilterAccordionsProps) {
  const [expanded, setExpanded] = useState<Record<string, boolean>>({
    equipment_filters: false,
    trade_filters: true,
    misc_filters: false,
    type_filters: false,
    map_filters: false,
    req_filters: false,
  });

  const orderedGroups = useMemo(() => {
    return schemaGroups
      .filter((g) => g.id !== "status_filters")
      .map((g) => {
        if (g.id === "type_filters") {
          return {
            ...g,
            title: g.title || "Type Filters",
            filters: g.filters.filter((f) => f.id !== "category" && f.id !== "rarity"),
          };
        }
        return g;
      })
      .filter((g) => g.filters.length > 0)
      .sort((a, b) => {
        const ia = GROUP_DISPLAY_ORDER.indexOf(a.id);
        const ib = GROUP_DISPLAY_ORDER.indexOf(b.id);
        return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
      });
  }, [schemaGroups]);

  // Active filter summary chips (always visible even when accordions are collapsed)
  const activeChips = useMemo(() => {
    const labelMap = new Map<string, string>();
    const optMap = new Map<string, string>();
    for (const g of schemaGroups) {
      for (const f of g.filters) {
        labelMap.set(`${g.id}.${f.id}`, f.text || f.id);
        for (const o of f.options) {
          if (o.id) optMap.set(`${g.id}.${f.id}.${o.id}`, o.text);
        }
      }
    }

    const chips: { groupId: string; fieldId: string; label: string; summary: string }[] = [];
    for (const [gid, grp] of Object.entries(activeFilters)) {
      for (const [fid, fv] of Object.entries(grp.filters)) {
        if (gid === "type_filters" && (fid === "category" || fid === "rarity")) continue;
        const parts: string[] = [];
        if (fv.option) {
          parts.push(optMap.get(`${gid}.${fid}.${fv.option}`) ?? fv.option);
        }
        if (fv.input) parts.push(fv.input);
        if (fv.min !== null && fv.min !== undefined && fv.max !== null && fv.max !== undefined) {
          parts.push(`${fv.min}–${fv.max}`);
        } else if (fv.min !== null && fv.min !== undefined) {
          parts.push(`≥ ${fv.min}`);
        } else if (fv.max !== null && fv.max !== undefined) {
          parts.push(`≤ ${fv.max}`);
        }
        if (parts.length > 0) {
          chips.push({
            groupId: gid,
            fieldId: fid,
            label: labelMap.get(`${gid}.${fid}`) ?? fid,
            summary: parts.join(" · "),
          });
        }
      }
    }
    return chips;
  }, [activeFilters, schemaGroups]);

  const parseNumInput = (raw: string): number | null => {
    const t = raw.trim();
    if (!t) return null;
    const n = Number(t);
    return Number.isFinite(n) ? n : null;
  };

  const developerMode = useAppStore((s) => s.settings.developerMode);
  const renderField = (groupId: string, field: TradeFilterFieldSchema) => {
    const cur = activeFilters[groupId]?.filters[field.id] ?? {};
    const hasOptions = field.options.length > 0;
    const hasInput = field.inputPlaceholder !== null;

    const selectOptions = field.options.map((o) => ({
      value: o.id ?? "",
      label: o.text || "Any",
    }));

    return (
      <div
        key={`${groupId}.${field.id}`}
        className={`flex items-center justify-between gap-2 rounded-[3px] border border-[#221E19] bg-[#13110F] px-2.5 py-1.5 ${
          field.fullSpan ? "col-span-full" : ""
        }`}
      >
        <span
          title={developerMode ? field.id : undefined}
          className="min-w-0 truncate text-[11.5px] font-medium text-[#C5BCB0]"
        >
          {field.text || field.id}
        </span>

        <div className="flex shrink-0 items-center gap-1.5">
          {hasInput && (
            <input
              type="text"
              value={cur.input ?? ""}
              onChange={(e) =>
                onChangeFilter(groupId, field.id, {
                  ...cur,
                  input: e.target.value || null,
                })
              }
              placeholder={field.inputPlaceholder ?? "Enter value..."}
              className="h-[28px] w-[190px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
          )}

          {hasOptions && (
            <SelectField
              ariaLabel={field.text || field.id}
              compact
              value={cur.option ?? ""}
              onChange={(val) =>
                onChangeFilter(groupId, field.id, {
                  ...cur,
                  option: val || null,
                })
              }
              wrapperClassName={
                field.minMax ? "w-[214px]" : field.fullSpan ? "w-[214px]" : "w-[154px]"
              }
              options={selectOptions}
            />
          )}

          {field.minMax && (
            <>
              <input
                type="number"
                step="any"
                aria-label={`${field.text || field.id} min`}
                value={cur.min !== null && cur.min !== undefined ? String(cur.min) : ""}
                onChange={(e) =>
                  onChangeFilter(groupId, field.id, {
                    ...cur,
                    min: parseNumInput(e.target.value),
                  })
                }
                placeholder="Min"
                className={`h-[28px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 text-right text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] tabular-nums focus:border-[#6E5D42] focus:outline-none ${
                  field.fullSpan ? "w-[82px]" : "w-[68px]"
                }`}
              />
              <input
                type="number"
                step="any"
                aria-label={`${field.text || field.id} max`}
                value={cur.max !== null && cur.max !== undefined ? String(cur.max) : ""}
                onChange={(e) =>
                  onChangeFilter(groupId, field.id, {
                    ...cur,
                    max: parseNumInput(e.target.value),
                  })
                }
                placeholder="Max"
                className={`h-[28px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 text-right text-[11.5px] text-[#EDE5D5] placeholder-[#857C6E] tabular-nums focus:border-[#6E5D42] focus:outline-none ${
                  field.fullSpan ? "w-[82px]" : "w-[68px]"
                }`}
              />
            </>
          )}
        </div>
      </div>
    );
  };

  if (orderedGroups.length === 0) {
    return null;
  }

  return (
    <section className="flex shrink-0 flex-col gap-2">
      {/* Active Filter Summary Chips */}
      {activeChips.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 rounded-[4px] border border-[#2A251F] bg-[#141210] px-3 py-2">
          <span className="mr-1 text-[10.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
            Active Filters:
          </span>
          {activeChips.map((chip) => (
            <span
              key={`${chip.groupId}.${chip.fieldId}`}
              className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2 py-0.5 text-[11px] text-[#EDE5D5] tabular-nums"
            >
              <span className="text-[#A48B62]">{chip.label}:</span>
              <span>{chip.summary}</span>
              <button
                type="button"
                aria-label={`Remove ${chip.label} filter`}
                onClick={() => onChangeFilter(chip.groupId, chip.fieldId, null)}
                className="text-[#857C6E] hover:text-[#E05A5A]"
              >
                <X className="h-3 w-3" />
              </button>
            </span>
          ))}
        </div>
      )}

      {/* 2-Column Collapsible Filter Accordions (`items-start` prevents sibling stretching; expanded panels span full width) */}
      <div className="grid grid-cols-1 items-start gap-2 xl:grid-cols-2">
        {orderedGroups.map((grp) => {
          const isOpen = Boolean(expanded[grp.id]);
          const activeCount = Object.keys(activeFilters[grp.id]?.filters ?? {}).filter(
            (fid) => !(grp.id === "type_filters" && (fid === "category" || fid === "rarity")),
          ).length;

          return (
            <div
              key={grp.id}
              className={`rounded-[4px] border border-[#2A251F] bg-[#161412] ${
                isOpen ? "xl:col-span-2" : ""
              }`}
            >
              <div className="flex items-center justify-between bg-[#141210] px-3 py-2">
                <button
                  type="button"
                  onClick={() =>
                    setExpanded((prev) => ({ ...prev, [grp.id]: !prev[grp.id] }))
                  }
                  className="flex flex-1 items-center gap-2 text-left text-[12px] font-semibold text-[#EDE5D5] hover:text-[#DFC38E]"
                >
                  {isOpen ? (
                    <ChevronDown className="h-3.5 w-3.5 text-[#A48B62]" />
                  ) : (
                    <ChevronRight className="h-3.5 w-3.5 text-[#857C6E]" />
                  )}
                  <span>{grp.title || grp.id}</span>
                  {activeCount > 0 && (
                    <span className="rounded-[2px] border border-[#6E5D42] bg-[#3E362A]/75 px-1.5 py-0.2 text-[10px] font-semibold text-[#DFC38E] tabular-nums">
                      {activeCount}
                    </span>
                  )}
                </button>

                {activeCount > 0 && (
                  <button
                    type="button"
                    onClick={() => onClearGroup(grp.id)}
                    title={`Reset ${grp.title || grp.id}`}
                    className="inline-flex items-center gap-1 rounded-[2px] px-1.5 py-0.5 text-[10.5px] text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                  >
                    <RotateCcw className="h-2.5 w-2.5" />
                    <span>Clear</span>
                  </button>
                )}
              </div>

              {isOpen && (
                <div className="grid grid-cols-1 gap-2 border-t border-[#221E19] p-3 md:grid-cols-2">
                  {grp.filters.map((f) => renderField(grp.id, f))}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}
