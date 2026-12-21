import { PoeButton, PoePanel, PoeInputWell, PoePlate } from "@/components/poe2";
import { Eye, EyeOff, Plus, Scale, Trash2 } from "lucide-react";
import { StatSearchCombobox } from "@/components/query/StatSearchCombobox";
import { FlatSelect } from "@/components/ui/FlatSelect";
import type {
  ComplexStatFilterRow,
  ComplexStatGroup,
  StatCombinatorType,
  TradeCatalogStat,
} from "@/types/app";

function encodeTypedOptionKey(val: unknown): string {
  if (typeof val === "number" && Number.isFinite(val)) return `n:${val}`;
  if (typeof val === "string") return `s:${val}`;
  return "";
}

function decodeTypedOptionKey(key: string): string | number | undefined {
  if (!key) return undefined;
  if (key.startsWith("n:")) {
    const n = Number(key.slice(2));
    return Number.isFinite(n) ? n : undefined;
  }
  if (key.startsWith("s:")) return key.slice(2);
  return key;
}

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
    <PoePanel variant="recessed" className="poe-card flex shrink-0 flex-col gap-2.5">
      <div className="poe-strip flex flex-wrap items-center justify-between gap-2">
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
            <PoeButton
              size="xs"
              key={c.id}
              onClick={() => onAddGroup(c.id)}
              title={c.desc}
            >
              <Plus className="h-3 w-3 text-[#A48B62]" />
              <span>{c.label}</span>
            </PoeButton>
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
            className={`poe-inset border bg-[#161412] p-3 transition-opacity ${accent} ${
              group.disabled ? "opacity-55" : ""
            }`}
          >
            {/* Group Header */}
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#221E19] pb-2">
              <div className="flex flex-wrap items-center gap-2">
                <PoeButton
                  size="xs"
                  onClick={() => onUpdateGroup(gIdx, { disabled: !group.disabled })}
                  title={group.disabled ? "Enable group" : "Mute group"}
                  className="poe-icon-action"
                >
                  {group.disabled ? (
                    <EyeOff className="h-3.5 w-3.5 text-[#857C6E]" />
                  ) : (
                    <Eye className="h-3.5 w-3.5 text-[#C2A677]" />
                  )}
                </PoeButton>

                <span className="text-[11px] font-medium text-[#857C6E] tabular-nums">
                  Group #{gIdx + 1}
                </span>

                <div className="poe-inset flex overflow-hidden border border-[#2A251F] bg-[#110F0D]">
                  {COMBINATORS.map((c) => {
                    const active =
                      group.type === c.id || (c.id === "weight" && group.type === "weight2");
                    return (
                      <PoeButton
                        size="xs"
                        variant={active ? "gold" : "iron"}
                        key={c.id}
                        onClick={() => onUpdateGroup(gIdx, { type: c.id })}
                        title={c.desc}
                      >
                        {c.label}
                      </PoeButton>
                    );
                  })}
                </div>

                {isCount && (
                  <div className="flex items-center gap-1.5 text-[11px] text-[#C5BCB0]">
                    <span>Match:</span>
                    <PoeInputWell
                      type="number"
                      min="1"
                      aria-label={`Group ${gIdx + 1} min count`}
                      value={group.min ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { min: parseOptNum(e.target.value) })
                      }
                      placeholder="Min"
                      className="poe-field h-[24px] w-[54px] tabular-nums text-right"
                    />
                    <PoeInputWell
                      type="number"
                      min="1"
                      aria-label={`Group ${gIdx + 1} max count`}
                      value={group.max ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { max: parseOptNum(e.target.value) })
                      }
                      placeholder="Max"
                      className="poe-field h-[24px] w-[54px] tabular-nums text-right"
                    />
                  </div>
                )}

                {isWeight && (
                  <div className="flex items-center gap-1.5 text-[11px] text-[#DFC38E]">
                    <Scale className="h-3 w-3 text-[#C2A677]" />
                    <span>Sum:</span>
                    <PoeInputWell
                      type="number"
                      step="any"
                      aria-label={`Group ${gIdx + 1} min weighted sum`}
                      value={group.min ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { min: parseOptNum(e.target.value) })
                      }
                      placeholder="Min"
                      className="poe-field h-[24px] w-[62px] tabular-nums text-right"
                    />
                    <PoeInputWell
                      type="number"
                      step="any"
                      aria-label={`Group ${gIdx + 1} max weighted sum`}
                      value={group.max ?? ""}
                      onChange={(e) =>
                        onUpdateGroup(gIdx, { max: parseOptNum(e.target.value) })
                      }
                      placeholder="Max"
                      className="poe-field h-[24px] w-[62px] tabular-nums text-right"
                    />
                  </div>
                )}
              </div>

              <div className="flex items-center gap-1.5">
                <PoeButton
                  variant="bronze"
                  onClick={() => onAddRow(gIdx)}
                >
                  <Plus className="h-3 w-3 text-[#A48B62]" />
                  <span>Add Stat</span>
                </PoeButton>
                {groups.length > 1 && (
                  <PoeButton
                    size="xs"
                    variant="crimson"
                    onClick={() => onRemoveGroup(gIdx)}
                    aria-label={`Remove stat group ${gIdx + 1}`}
                    className="poe-icon-action"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </PoeButton>
                )}
              </div>
            </div>

            {/* Stat Rows */}
            <div className="mt-2.5 flex flex-col gap-2">
              {group.filters.length === 0 ? (
                <div className="poe-inset flex items-center justify-between border border-dashed border-[#2A251F] bg-[#13110F] px-3 py-2 text-[11.5px] text-[#857C6E]">
                  <span>No stat filters in this group yet.</span>
                  <PoeButton
                    size="xs"
                    variant="ghost"
                    onClick={() => onAddRow(gIdx)}
                  >
                    + Add your first stat
                  </PoeButton>
                </div>
              ) : (
                group.filters.map((row, rIdx) => {
                  const statMeta = row.id ? statById[row.id] : undefined;
                  const cap = statMeta?.valueCapability;
                  const isPresenceOnly = cap === "presenceOnly";
                  const declaredOptions = statMeta?.options ?? [];
                  const showOptionSelect =
                    (cap === "optionOnly" || cap === "numericAndOption") &&
                    declaredOptions.length > 0;
                  const showNumeric = !isPresenceOnly && cap !== "optionOnly";
                  const hasOpaqueUnsupportedOption =
                    row.option !== undefined &&
                    row.option !== null &&
                    !showOptionSelect &&
                    !(typeof row.option === "string" || typeof row.option === "number");
                  const canWeight = isWeight && !isPresenceOnly && cap !== "optionOnly";

                  return (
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
                        className="poe-check shrink-0"
                      />

                      <StatSearchCombobox
                        stats={statsCatalog}
                        statById={statById}
                        valueId={row.id}
                        onSelect={(statId) => onUpdateRow(gIdx, rIdx, { id: statId })}
                      />

                      {showOptionSelect && (
                        <div className="w-[150px] shrink-0">
                          <FlatSelect
                            ariaLabel="Stat option choice"
                            value={encodeTypedOptionKey(row.option)}
                            placeholder="Select option…"
                            options={declaredOptions.map((o) => ({
                              value: encodeTypedOptionKey(o.id),
                              label: o.text,
                            }))}
                            onChange={(k) =>
                              onUpdateRow(gIdx, rIdx, { option: decodeTypedOptionKey(k) })
                            }
                          />
                        </div>
                      )}

                      {hasOpaqueUnsupportedOption && (
                        <PoePlate
                          tone="crimson"
                          title="Imported option format is not editable; remove row or clear before searching"
                          className="shrink-0"
                        >
                          Opaque Option
                        </PoePlate>
                      )}

                      {isPresenceOnly && (
                        <PoePlate
                          tone={isWeight ? "crimson" : "iron"}
                          title={
                            isWeight
                              ? "Presence-only modifiers cannot be scored in a Weighted Sum group"
                              : "Presence-only modifier (no numeric roll)"
                          }
                          className="shrink-0"
                        >
                          {isWeight ? "No Weight" : "Presence"}
                        </PoePlate>
                      )}

                      {showNumeric && (
                        <>
                          <PoeInputWell
                            type="number"
                            step="any"
                            aria-label="Stat min"
                            value={row.min !== null && row.min !== undefined ? String(row.min) : ""}
                            onChange={(e) =>
                              onUpdateRow(gIdx, rIdx, { min: parseOptNum(e.target.value) })
                            }
                            placeholder="Min"
                            className="poe-field h-[32px] w-[66px] shrink-0 tabular-nums text-right"
                          />

                          <PoeInputWell
                            type="number"
                            step="any"
                            aria-label="Stat max"
                            value={row.max !== null && row.max !== undefined ? String(row.max) : ""}
                            onChange={(e) =>
                              onUpdateRow(gIdx, rIdx, { max: parseOptNum(e.target.value) })
                            }
                            placeholder="Max"
                            className="poe-field h-[32px] w-[66px] shrink-0 tabular-nums text-right"
                          />
                        </>
                      )}

                      {canWeight && (
                        <PoeInputWell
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
                          className="poe-field h-[32px] w-[56px] shrink-0 tabular-nums text-right"
                        />
                      )}

                      <PoeButton
                        size="xs"
                        variant="crimson"
                        onClick={() => onRemoveRow(gIdx, rIdx)}
                        aria-label="Remove stat filter row"
                        className="poe-icon-action shrink-0"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </PoeButton>
                    </div>
                  );
                })
              )}
            </div>
          </div>
        );
      })}
    </PoePanel>
  );
}
