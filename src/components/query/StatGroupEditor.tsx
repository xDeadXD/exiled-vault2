import { useEffect, useState } from "react";
import { PoeButton, PoePanel, PoeInputWell, PoePlate } from "@/components/poe2";
import { AlertTriangle, Eye, EyeOff, Plus, Scale, Trash2 } from "lucide-react";
import { StatSearchCombobox } from "@/components/query/StatSearchCombobox";
import { FlatSelect } from "@/components/ui/FlatSelect";
import {
  analyzeWeightedGroup,
  findStatFamilyById,
} from "@/lib/tradeStatFamilies";
import { useAppStore } from "@/store/useAppStore";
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
  onApplyFamilyTotal?: (groupIndex: number, familyId: string, weight?: number) => void;
  onDeduplicateOverlap?: (groupIndex: number, suffix: string) => void;
}

const COMBINATORS: { id: StatCombinatorType; label: string; desc: string }[] = [
  { id: "and", label: "AND", desc: "All enabled stats must match" },
  { id: "count", label: "COUNT", desc: "Match at least N enabled filters" },
  { id: "weight", label: "WEIGHT", desc: "Weighted sum score threshold (requires GGG login)" },
  { id: "weight2", label: "WEIGHT 2", desc: "Weighted sum v2 group (preserved separately from weight)" },
  { id: "not", label: "NOT", desc: "Exclude items matching these stats" },
  { id: "if", label: "IF", desc: "Conditional filter if stat is present" },
];

const GROUP_ACCENT_BORDER: Record<string, string> = {
  and: "border-[#2A251F]",
  count: "border-[#3B4B66]/70",
  weight: "border-[#6E5D42]/80",
  weight2: "border-[#8A6D3B]/85",
  not: "border-[#6B2D2D]/70",
  if: "border-[#2F5239]/70",
};

interface BufferedNumberInputProps {
  value: number | null | undefined;
  defaultOnBlank?: number | null;
  min?: number;
  ariaLabel: string;
  placeholder: string;
  title?: string;
  className?: string;
  onCommit: (val: number | null) => void;
}

/**
 * Buffers signed decimal edits (e.g. `""`, `"-"`, `"0."`, `"-0.5"`, `"0"`) while focused so
 * typing decimals or zero never gets prematurely coerced back to `1` or wiped mid-keystroke.
 */
function BufferedNumberInput({
  value,
  defaultOnBlank = null,
  min,
  ariaLabel,
  placeholder,
  title,
  className,
  onCommit,
}: BufferedNumberInputProps) {
  const formatted =
    value !== null && value !== undefined && Number.isFinite(value) ? String(value) : "";
  const [draft, setDraft] = useState(formatted);
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) {
      setDraft(formatted);
    }
  }, [formatted, focused]);

  const commitDraft = (raw: string) => {
    const trimmed = raw.trim();
    if (!trimmed) {
      onCommit(defaultOnBlank);
      setDraft(defaultOnBlank !== null ? String(defaultOnBlank) : "");
      return;
    }
    const parsed = Number(trimmed);
    if (!Number.isFinite(parsed)) {
      setDraft(formatted);
      return;
    }
    const clamped = min !== undefined ? Math.max(min, parsed) : parsed;
    onCommit(clamped);
    setDraft(String(clamped));
  };

  return (
    <PoeInputWell
      type="text"
      inputMode="decimal"
      aria-label={ariaLabel}
      value={focused ? draft : formatted}
      onFocus={() => {
        setFocused(true);
        setDraft(formatted);
      }}
      onChange={(e) => {
        const next = e.target.value;
        setDraft(next);
        const t = next.trim();
        // Commit live only when clearly complete (not intermediate "-", ".", trailing ".", or "-0")
        if (
          t !== "" &&
          t !== "-" &&
          t !== "+" &&
          t !== "." &&
          t !== "-." &&
          !t.endsWith(".") &&
          !(t === "-0")
        ) {
          const n = Number(t);
          if (Number.isFinite(n) && (min === undefined || n >= min)) {
            onCommit(n);
          }
        }
      }}
      onBlur={() => {
        setFocused(false);
        commitDraft(draft);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          commitDraft(draft);
          (e.currentTarget as HTMLInputElement).blur();
        } else if (e.key === "Escape") {
          setDraft(formatted);
          setFocused(false);
          (e.currentTarget as HTMLInputElement).blur();
        }
      }}
      placeholder={placeholder}
      title={title}
      className={className}
    />
  );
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
  onApplyFamilyTotal,
  onDeduplicateOverlap,
}: StatGroupEditorProps) {
  const developerMode = useAppStore((s) => s.settings.developerMode);
  const [keptCustomGroups, setKeptCustomGroups] = useState<Record<string, boolean>>({});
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
        const weightAnalysis = isWeight ? analyzeWeightedGroup(group) : null;
        const recognizedFamily = weightAnalysis?.recognizedTotalFamilyId
          ? findStatFamilyById(weightAnalysis.recognizedTotalFamilyId)
          : null;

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
                    const active = group.type === c.id;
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
                    <span>Match at least:</span>
                    <BufferedNumberInput
                      min={1}
                      ariaLabel={`Group ${gIdx + 1} min count`}
                      value={group.min}
                      onCommit={(v) => onUpdateGroup(gIdx, { min: v })}
                      placeholder="Min"
                      className="poe-field h-[24px] w-[54px] tabular-nums text-right"
                    />
                    <BufferedNumberInput
                      min={1}
                      ariaLabel={`Group ${gIdx + 1} max count`}
                      value={group.max}
                      onCommit={(v) => onUpdateGroup(gIdx, { max: v })}
                      placeholder="Max"
                      className="poe-field h-[24px] w-[54px] tabular-nums text-right"
                    />
                  </div>
                )}

                {isWeight && (
                  <div className="flex items-center gap-1.5 text-[11px] text-[#DFC38E]">
                    <Scale className="h-3 w-3 text-[#C2A677]" />
                    <span>{group.type === "weight2" ? "Sum (v2):" : "Sum:"}</span>
                    <BufferedNumberInput
                      ariaLabel={`Group ${gIdx + 1} min weighted sum`}
                      value={group.min}
                      onCommit={(v) => onUpdateGroup(gIdx, { min: v })}
                      placeholder="Min"
                      className="poe-field h-[24px] w-[62px] tabular-nums text-right"
                    />
                    <BufferedNumberInput
                      ariaLabel={`Group ${gIdx + 1} max weighted sum`}
                      value={group.max}
                      onCommit={(v) => onUpdateGroup(gIdx, { max: v })}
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

            {/* 1.0.1 Reassigned Allocation Review Notice (27417: Prospero's Pact -> Explosives Expert) */}
            {group.filters.some((f) => f.id.endsWith(".stat_2954116742|27417")) && (
              <div className="mt-2 flex items-start gap-2 border border-[#6B5024] bg-[#241A10] px-2.5 py-1.5 text-[11px] text-[#E6C58B]">
                <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
                <div>
                  <strong className="text-[#F2D59B]">Review Allocation Filter:</strong> PoE 2 1.0.1
                  changed this Passive allocation from{" "}
                  <span className="text-[#EDE5D5]">Prospero&apos;s Pact</span> to{" "}
                  <span className="text-[#EDE5D5]">Explosives Expert</span>. If this saved query
                  was authored before 1.0.1 for Prospero&apos;s Pact, re-select Prospero&apos;s
                  Pact from the modifier search.
                  {developerMode && " (27417 → Explosives Expert; Prospero's Pact is now 9609)"}
                </div>
              </div>
            )}

            {/* Weighted Group Breakdown & Overlap Notices */}
            {isWeight && weightAnalysis && (
              <div className="mt-2 flex flex-col gap-1.5">
                {recognizedFamily && (
                  <div className="flex flex-wrap items-center justify-between gap-2 border border-[#4E422E] bg-[#1C1812] px-2.5 py-1.5 text-[11px] text-[#E6D3AA]">
                    <span>
                      <strong>{recognizedFamily.label}</strong> · Explicit (+Fractured/Crafted/Desecrated) + Implicit + Rune + Enchant
                      {weightAnalysis.recognizedTotalWeight !== null
                        ? ` × ${weightAnalysis.recognizedTotalWeight}`
                        : ""}
                    </span>
                    <span className="text-[10.5px] text-[#A48B62] tabular-nums">
                      Bounds:{" "}
                      {group.min !== null && group.min !== undefined ? `≥ ${group.min}` : "any"}
                      {group.max !== null && group.max !== undefined ? ` · ≤ ${group.max}` : ""}
                    </span>
                  </div>
                )}

                {weightAnalysis.hasInclusiveExplicitRow &&
                  weightAnalysis.overlaps.length === 0 &&
                  !recognizedFamily && (
                    <div className="px-0.5 text-[10.5px] text-[#9F927B]">
                      All explicit rolls (includes fractured, crafted and desecrated).
                    </div>
                  )}

                {weightAnalysis.duplicateEnabledIds.length > 0 && (
                  <div className="flex items-center gap-2 border border-[#6B2D2D] bg-[#241313] px-2.5 py-1.5 text-[11px] text-[#F19A9A]">
                    <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                    <span>
                      Duplicate enabled modifiers detected in this group — disable or remove duplicate rows before searching.
                      {developerMode && ` (${weightAnalysis.duplicateEnabledIds.join(", ")})`}
                    </span>
                  </div>
                )}

                {weightAnalysis.overlaps.map((ov) => {
                  const keepKey = `${gIdx}:${ov.suffix}:${ov.overlappingSubtypes
                    .map((s) => `${s.domain}=${s.wireWeight}`)
                    .join(",")}`;
                  const kept = Boolean(keptCustomGroups[keepKey]);
                  const summaryParts = ov.overlappingSubtypes.map(
                    (s) =>
                      `${s.domain[0].toUpperCase()}${s.domain.slice(1)} counts as ${s.effectiveWeight}× (${ov.explicitWeight} Explicit + ${s.wireWeight} ${s.domain})`,
                  );
                  return (
                    <div
                      key={`overlap-${gIdx}-${ov.suffix}`}
                      className="flex flex-wrap items-center justify-between gap-2 border border-[#6B5024] bg-[#241A10] px-2.5 py-2 text-[11px] text-[#E6C58B]"
                    >
                      <div className="flex min-w-0 flex-1 items-start gap-2">
                        <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
                        <div className="min-w-0">
                          <div className="font-medium text-[#F2D59B]">
                            {ov.verified
                              ? "These rolls already count — All explicit rolls (includes fractured, crafted and desecrated)"
                              : "Possible overlap — All explicit rolls (includes fractured, crafted and desecrated)"}
                          </div>
                          <div className="mt-0.5 text-[10.5px] text-[#D1BC95]">
                            {summaryParts.join(" · ")}
                            {ov.hasPerTermConstraints &&
                              " · Per-stat bounds present: review manually before changing."}
                            {kept && " · Keeping custom stacked weights."}
                          </div>
                        </div>
                      </div>

                      {!kept && !ov.hasPerTermConstraints && (
                        <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                          {ov.familyId && onApplyFamilyTotal ? (
                            <PoeButton
                              size="xs"
                              variant="gold"
                              onClick={() =>
                                onApplyFamilyTotal(
                                  gIdx,
                                  ov.familyId!,
                                  ov.explicitWeight || 1,
                                )
                              }
                              title="Replace overlapping terms with Explicit + Implicit + Rune + Enchant"
                            >
                              Use {ov.familyLabel ?? "Total"} (4 terms)
                            </PoeButton>
                          ) : onDeduplicateOverlap ? (
                            <PoeButton
                              size="xs"
                              variant="gold"
                              onClick={() => onDeduplicateOverlap(gIdx, ov.suffix)}
                              title="Disable overlapping fractured/crafted/desecrated rows"
                            >
                              Remove duplicate overlap
                            </PoeButton>
                          ) : null}
                          <PoeButton
                            size="xs"
                            variant="iron"
                            onClick={() =>
                              setKeptCustomGroups((prev) => ({ ...prev, [keepKey]: true }))
                            }
                          >
                            Keep custom weights
                          </PoeButton>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}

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
                        inWeightGroup={isWeight}
                        onSelectFamilyTotal={
                          onApplyFamilyTotal
                            ? (familyId) => onApplyFamilyTotal(gIdx, familyId, 1)
                            : undefined
                        }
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
                          <BufferedNumberInput
                            ariaLabel="Stat min"
                            value={row.min}
                            onCommit={(v) => onUpdateRow(gIdx, rIdx, { min: v })}
                            placeholder="Min"
                            className="poe-field h-[32px] w-[66px] shrink-0 tabular-nums text-right"
                          />

                          <BufferedNumberInput
                            ariaLabel="Stat max"
                            value={row.max}
                            onCommit={(v) => onUpdateRow(gIdx, rIdx, { max: v })}
                            placeholder="Max"
                            className="poe-field h-[32px] w-[66px] shrink-0 tabular-nums text-right"
                          />
                        </>
                      )}

                      {canWeight && (
                        <BufferedNumberInput
                          ariaLabel="Stat weight"
                          value={
                            row.weight !== null && row.weight !== undefined ? row.weight : 1
                          }
                          defaultOnBlank={1}
                          onCommit={(v) => onUpdateRow(gIdx, rIdx, { weight: v ?? 1 })}
                          placeholder="Wt"
                          title="Weight multiplier (0 and signed decimals supported)"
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
