import { Eye, EyeOff, Plus, Scale, Trash2 } from "lucide-react";
import { StatSearchCombobox } from "@/components/query/StatSearchCombobox";
import type {
  ComplexStatFilterRow,
  ComplexStatGroup,
  StatCombinatorType,
  TradeCatalogStat,
} from "@/types/app";

interface StatGroupEditorProps {
  groups: ComplexStatGroup[];
  statsCatalog: TradeCatalogStat[];
  statById: Record<string, TradeCatalogStat>;
  onAddGroup: (type: StatCombinatorType) => void;
  onUpdateGroup: (index: number, patch: Partial<ComplexStatGroup>) => void;
  onRemoveGroup: (index: number) => void;
  onAddRow: (groupIndex: number) => void;
  onUpdateRow: (
    groupIndex: number,
    rowIndex: number,
    patch: Partial<ComplexStatFilterRow>,
  ) => void;
  onRemoveRow: (groupIndex: number, rowIndex: number) => void;
}

const COMBINATORS: { id: StatCombinatorType; label: string; desc: string }[] = [
  { id: "and", label: "AND", desc: "All enabled stats must match" },
  { id: "count", label: "COUNT", desc: "At least N enabled stats must match" },
  { id: "weight", label: "WEIGHT", desc: "Weighted sum score threshold (requires GGG login)" },
  { id: "not", label: "NOT", desc: "Exclude items matching these stats" },
  { id: "if", label: "IF", desc: "Conditional filter if stat is present" },
];

const GROUP_ACCENT_BORDER: Record<string, string> = {
  and: "border-[#2A251F]",
  count: "border-[#3B4B66]/70",
  weight: "border-[#6E5D42]/80",
  weight2: "border-[#6E5D42]/80",
  not: "border-[#6B2D2D]/70",
  if: "border-[#2F5239]/70",
};

function parseOptNum(raw: string): number | null {
  const t = raw.trim();
  if (!t) return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

export function StatGroupEditor({
  groups,
  statsCatalog,
  statById,
  onAddGroup,
  onUpdateGroup,
  onRemoveGroup,
  onAddRow,
  onUpdateRow,
  onRemoveRow,
}: StatGroupEditorProps) {
  return (
    <section className="flex shrink-0 flex-col gap-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="text-[13px] font-semibold text-[#EDE5D5]">
            Stat Filter Groups ({groups.length})
          </h2>
          <span className="text-[11px] text-[#857C6E]">
            Live PoE 2 stat catalog ({statsCatalog.length.toLocaleString("en-US")} stats)
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {COMBINATORS.map((c) => (
            <button
              key={c.id}
              type="button"
              onClick={() => onAddGroup(c.id)}
              title={c.desc}
              className="inline-flex items-center gap-1 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2.5 py-1 text-[11px] font-medium text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
            >
              <Plus className="h-3 w-3 text-[#A48B62]" />
              <span>{c.label}</span>
            </button>
          ))}
        </div>
      </div>

      {groups.map((group, gIdx) => {
        const isWeight = group.type === "weight" || group.type === "weight2";
        const isCount = group.type === "count";
        const accent = GROUP_ACCENT_BORDER[group.type] ?? "border-[#2A251F]";

        return (
          <div
            key={`stat-group-${gIdx}`}
            className={`rounded-[4px] border bg-[#161412] p-3 transition-opacity ${accent} ${
              group.disabled ? "opacity-55" : ""
            }`}
          >
            {/* Group Header */}
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#221E19] pb-2">
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => onUpdateGroup(gIdx, { disabled: !group.disabled })}
                  title={group.disabled ? "Enable group" : "Mute group"}
                  className="rounded p-1 text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                >
                  {group.disabled ? (
                    <EyeOff className="h-3.5 w-3.5 text-[#857C6E]" />
                  ) : (
                    <Eye className="h-3.5 w-3.5 text-[#C2A677]" />
                  )}
                </button>

                <span className="text-[11px] font-medium text-[#857C6E] tabular-nums">
                  Group #{gIdx + 1}
                </span>

                <div className="flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D]">
                  {COMBINATORS.map((c) => {
                    const active =
                      group.type === c.id || (c.id === "weight" && group.type === "weight2");
                    return (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() => onUpdateGroup(gIdx, { type: c.id })}
                        title={c.desc}
                        className={`px-2 py-0.5 text-[10.5px] font-semibold transition-colors ${
                          active
                            ? "bg-[#3E362A] text-[#EDE5D5]"
                            : "text-[#857C6E] hover:text-[#C5BCB0]"
                        }`}
                      >
                        {c.label}
                      </button>
                    );
                  })}
                </div>

                {isCount && (
                  <div className="flex items-center gap-1.5 text-[11px] text-[#C5BCB0]">
                    <span>Match:</span>
                    <input
                      type="number"
                      min="1"
                      aria-label={`Group ${gIdx + 1} min count`}
                      value={group.min ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { min: parseOptNum(e.target.value) })
                      }
                      placeholder="Min"
                      className="h-[24px] w-[54px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-1.5 text-right text-[11.5px] text-[#EDE5D5] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                    />
                    <input
                      type="number"
                      min="1"
                      aria-label={`Group ${gIdx + 1} max count`}
                      value={group.max ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { max: parseOptNum(e.target.value) })
                      }
                      placeholder="Max"
                      className="h-[24px] w-[54px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-1.5 text-right text-[11.5px] text-[#EDE5D5] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                    />
                  </div>
                )}

                {isWeight && (
                  <div className="flex items-center gap-1.5 text-[11px] text-[#DFC38E]">
                    <Scale className="h-3 w-3 text-[#C2A677]" />
                    <span>Sum:</span>
                    <input
                      type="number"
                      step="any"
                      aria-label={`Group ${gIdx + 1} min weighted sum`}
                      value={group.min ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { min: parseOptNum(e.target.value) })
                      }
                      placeholder="Min"
                      className="h-[24px] w-[62px] rounded-[3px] border border-[#6E5D42]/60 bg-[#110F0D] px-1.5 text-right text-[11.5px] text-[#EDE5D5] tabular-nums focus:border-[#A48B62] focus:outline-none"
                    />
                    <input
                      type="number"
                      step="any"
                      aria-label={`Group ${gIdx + 1} max weighted sum`}
                      value={group.max ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { max: parseOptNum(e.target.value) })
                      }
                      placeholder="Max"
                      className="h-[24px] w-[62px] rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-1.5 text-right text-[11.5px] text-[#EDE5D5] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                    />
                  </div>
                )}
              </div>

              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => onAddRow(gIdx)}
                  className="inline-flex items-center gap-1 rounded-[3px] border border-[#2A251F] bg-[#1F1C18] px-2 py-1 text-[11px] font-medium text-[#C5BCB0] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                >
                  <Plus className="h-3 w-3 text-[#A48B62]" />
                  <span>Add Stat</span>
                </button>
                {groups.length > 1 && (
                  <button
                    type="button"
                    onClick={() => onRemoveGroup(gIdx)}
                    aria-label={`Remove stat group ${gIdx + 1}`}
                    className="rounded p-1 text-[#857C6E] hover:bg-[#2C1717] hover:text-[#E05A5A]"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            </div>

            {/* Stat Rows */}
            <div className="mt-2.5 flex flex-col gap-2">
              {group.filters.length === 0 ? (
                <div className="flex items-center justify-between rounded-[3px] border border-dashed border-[#2A251F] bg-[#13110F] px-3 py-2 text-[11.5px] text-[#857C6E]">
                  <span>No stat filters in this group yet.</span>
                  <button
                    type="button"
                    onClick={() => onAddRow(gIdx)}
                    className="text-[#DFC38E] hover:underline"
                  >
                    + Add your first stat
                  </button>
                </div>
              ) : (
                group.filters.map((row, rIdx) => (
                  <div
                    key={`g-${gIdx}-r-${rIdx}`}
                    className={`flex items-center gap-1.5 ${row.disabled ? "opacity-50" : ""}`}
                  >
                    <input
                      type="checkbox"
                      checked={!row.disabled}
                      onChange={(e) =>
                        onUpdateRow(gIdx, rIdx, { disabled: !e.target.checked })
                      }
                      aria-label={`Enable stat filter ${rIdx + 1}`}
                      className="h-3.5 w-3.5 shrink-0 accent-[#A48B62]"
                    />

                    <StatSearchCombobox
                      stats={statsCatalog}
                      statById={statById}
                      valueId={row.id}
                      onSelect={(statId) => onUpdateRow(gIdx, rIdx, { id: statId })}
                    />

                    <input
                      type="number"
                      step="any"
                      aria-label="Stat min"
                      value={row.min !== null && row.min !== undefined ? String(row.min) : ""}
                      onChange={(e) =>
                        onUpdateRow(gIdx, rIdx, { min: parseOptNum(e.target.value) })
                      }
                      placeholder="Min"
                      className="h-[32px] w-[66px] shrink-0 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 text-right text-[12px] text-[#EDE5D5] placeholder-[#857C6E] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                    />

                    <input
                      type="number"
                      step="any"
                      aria-label="Stat max"
                      value={row.max !== null && row.max !== undefined ? String(row.max) : ""}
                      onChange={(e) =>
                        onUpdateRow(gIdx, rIdx, { max: parseOptNum(e.target.value) })
                      }
                      placeholder="Max"
                      className="h-[32px] w-[66px] shrink-0 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 text-right text-[12px] text-[#EDE5D5] placeholder-[#857C6E] tabular-nums focus:border-[#6E5D42] focus:outline-none"
                    />

                    {isWeight && (
                      <input
                        type="number"
                        step="any"
                        aria-label="Stat weight"
                        value={
                          row.weight !== null && row.weight !== undefined
                            ? String(row.weight)
                            : "1"
                        }
                        onChange={(e) =>
                          onUpdateRow(gIdx, rIdx, {
                            weight: parseOptNum(e.target.value) ?? 1,
                          })
                        }
                        placeholder="Wt"
                        title="Weight multiplier"
                        className="h-[32px] w-[56px] shrink-0 rounded-[3px] border border-[#6E5D42]/60 bg-[#110F0D] px-2 text-right text-[12px] text-[#DFC38E] placeholder-[#857C6E] tabular-nums focus:border-[#A48B62] focus:outline-none"
                      />
                    )}

                    <button
                      type="button"
                      onClick={() => onRemoveRow(gIdx, rIdx)}
                      aria-label="Remove stat filter row"
                      className="shrink-0 rounded p-1.5 text-[#857C6E] hover:bg-[#2C1717] hover:text-[#E05A5A]"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))
              )}
            </div>
          </div>
        );
      })}
    </section>
  );
}
