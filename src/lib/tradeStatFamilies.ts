import rawManifest from "../../data/trade_stat_families.json";
import type { ComplexStatFilterRow, ComplexStatGroup } from "@/types/app";

export interface TradeStatFamilySpec {
  id: string;
  label: string;
  displayTemplate: string;
  suffix: string;
  inclusiveExplicitId: string;
  coveredByExplicitIds: string[];
  independentIds: string[];
  totalGroupTermIds: string[];
  includedSourceGroups: string[];
  excludedSuffixes: string[];
  suppressorSuffixes: string[];
  searchAliases: string[];
  verifiedDeltaOverlap: boolean;
  negativeDeltaSupported: boolean;
}

export interface TradeStatFamilyManifest {
  version: string;
  inclusiveExplicitDomains: string[];
  families: TradeStatFamilySpec[];
}

export const TRADE_STAT_FAMILY_MANIFEST: TradeStatFamilyManifest =
  rawManifest as TradeStatFamilyManifest;

export function normalizeDomainAlias(domain: string): string {
  const low = domain.trim().toLowerCase();
  if (low === "augment" || low === "socketed") return "rune";
  if (low === "enchantment") return "enchant";
  return low;
}

export function isInclusiveExplicitDomain(domain: string): boolean {
  const norm = normalizeDomainAlias(domain);
  return TRADE_STAT_FAMILY_MANIFEST.inclusiveExplicitDomains.includes(norm);
}

export function splitStatDomainAndSuffix(statId: string): [string, string] | null {
  const clean = statId.trim();
  const dot = clean.indexOf(".");
  if (dot <= 0 || dot >= clean.length - 1) return null;
  return [clean.slice(0, dot), clean.slice(dot + 1)];
}

export function findStatFamilyById(familyId: string): TradeStatFamilySpec | null {
  return TRADE_STAT_FAMILY_MANIFEST.families.find((f) => f.id === familyId) ?? null;
}

export function findStatFamilyByStatId(statId: string): TradeStatFamilySpec | null {
  const parts = splitStatDomainAndSuffix(statId);
  if (!parts) return null;
  return findStatFamilyBySuffix(parts[1]);
}

export function findStatFamilyBySuffix(suffix: string): TradeStatFamilySpec | null {
  const clean = suffix.trim();
  return TRADE_STAT_FAMILY_MANIFEST.families.find((f) => f.suffix === clean) ?? null;
}

export function isFamilySuppressorStat(family: TradeStatFamilySpec, statId: string): boolean {
  const parts = splitStatDomainAndSuffix(statId);
  return Boolean(parts && family.suppressorSuffixes.includes(parts[1]));
}

export function isFamilyExcludedStat(family: TradeStatFamilySpec, statId: string): boolean {
  const parts = splitStatDomainAndSuffix(statId);
  return Boolean(parts && family.excludedSuffixes.includes(parts[1]));
}

function roundWeight(v: number): number {
  return Math.round(v * 10_000) / 10_000;
}

/**
 * Builds the exact canonical Trade2 weighted terms for a verified family total.
 * For `item_rarity`, emits strictly `explicit`, `implicit`, `rune`, `enchant` (`stat_3917489142`)
 * at weight `w` once each, with NO per-term bounds and NO overlapping fractured/crafted/desecrated terms.
 */
export function buildFamilyTotalWeightedRows(
  familyId: string,
  weight = 1,
): ComplexStatFilterRow[] {
  if (!Number.isFinite(weight)) {
    throw new Error("Weighted total coefficient must be a finite number.");
  }
  const family = findStatFamilyById(familyId);
  if (!family) {
    throw new Error(`Unknown verified stat family '${familyId}'.`);
  }
  return family.totalGroupTermIds.map((id) => ({
    id,
    min: null,
    max: null,
    weight: roundWeight(weight),
    disabled: false,
  }));
}

export interface AbsoluteFamilyWeightSpec {
  familyId: string;
  groupType: string;
  explicitWeight: number;
  subtypeWeights?: Record<string, number>;
  independentWeights?: Record<string, number>;
}

/**
 * Compiles desired *absolute* coefficients for a verified scalar family into exact non-double-
 * counting Trade2 wire rows (`E * inclusive + (S - E) * subtype`, emitting only nonzero deltas).
 * Blocks negative deltas when `negativeDeltaSupported` is false for that family/group type.
 */
export function compileAbsoluteFamilyWeights(
  spec: AbsoluteFamilyWeightSpec,
): ComplexStatFilterRow[] {
  const family = findStatFamilyById(spec.familyId);
  if (!family) {
    throw new Error(`Unknown verified stat family '${spec.familyId}'.`);
  }
  if (!family.verifiedDeltaOverlap) {
    throw new Error(`Custom subtype weight compilation is not verified for '${family.label}'.`);
  }
  if (!Number.isFinite(spec.explicitWeight)) {
    throw new Error("Explicit weight must be a finite number.");
  }

  const rows: ComplexStatFilterRow[] = [];
  const e = spec.explicitWeight;

  if (Math.abs(e) > 1e-12) {
    rows.push({
      id: family.inclusiveExplicitId,
      min: null,
      max: null,
      weight: roundWeight(e),
      disabled: false,
    });
  }

  const subtypeEntries = Object.entries(spec.subtypeWeights ?? {}).sort(([a], [b]) =>
    a.localeCompare(b),
  );
  for (const [rawDom, desiredS] of subtypeEntries) {
    if (!Number.isFinite(desiredS)) {
      throw new Error("Subtype weight must be a finite number.");
    }
    const dom = rawDom.trim().toLowerCase();
    const targetId = `${dom}.${family.suffix}`;
    if (!family.coveredByExplicitIds.includes(targetId)) {
      throw new Error(
        `Domain '${rawDom}' is not an inclusive-explicit subtype for '${family.label}'.`,
      );
    }
    const delta = roundWeight(desiredS - e);
    if (Math.abs(delta) <= 1e-12) continue;
    if (delta < 0 && !family.negativeDeltaSupported) {
      throw new Error(
        `Setting ${dom} weight (${desiredS}) below Explicit weight (${e}) requires a negative delta (${delta}), which is not verified for '${spec.groupType}' weighted groups. Lower the Explicit weight or use separate subtype weights.`,
      );
    }
    rows.push({
      id: targetId,
      min: null,
      max: null,
      weight: delta,
      disabled: false,
    });
  }

  const indMap = spec.independentWeights ?? {};
  for (const indId of family.independentIds) {
    const parts = splitStatDomainAndSuffix(indId);
    if (!parts) continue;
    const dom = parts[0];
    const w = indMap[dom] ?? indMap[indId];
    if (w === undefined) continue;
    if (!Number.isFinite(w)) {
      throw new Error("Independent weight must be a finite number.");
    }
    if (Math.abs(w) > 1e-12) {
      rows.push({
        id: indId,
        min: null,
        max: null,
        weight: roundWeight(w),
        disabled: false,
      });
    }
  }

  return rows;
}

export interface WeightedOverlapSubtype {
  statId: string;
  domain: string;
  wireWeight: number;
  effectiveWeight: number;
}

export interface WeightedOverlapNotice {
  suffix: string;
  familyId: string | null;
  familyLabel: string | null;
  verified: boolean;
  explicitId: string;
  explicitWeight: number;
  overlappingSubtypes: WeightedOverlapSubtype[];
  hasPerTermConstraints: boolean;
}

export interface WeightedGroupAnalysis {
  isWeightGroup: boolean;
  recognizedTotalFamilyId: string | null;
  recognizedTotalWeight: number | null;
  duplicateEnabledIds: string[];
  overlaps: WeightedOverlapNotice[];
  hasInclusiveExplicitRow: boolean;
}

export function analyzeWeightedGroup(group: ComplexStatGroup): WeightedGroupAnalysis {
  const isWeight = group.type === "weight" || group.type === "weight2";
  if (!isWeight) {
    return {
      isWeightGroup: false,
      recognizedTotalFamilyId: null,
      recognizedTotalWeight: null,
      duplicateEnabledIds: [],
      overlaps: [],
      hasInclusiveExplicitRow: false,
    };
  }

  const seenEnabled = new Set<string>();
  const dupes: string[] = [];
  const enabledRows: ComplexStatFilterRow[] = [];
  const explicitBySuffix = new Map<string, { row: ComplexStatFilterRow; w: number }>();
  const subtypesBySuffix = new Map<
    string,
    { row: ComplexStatFilterRow; dom: string; w: number }[]
  >();
  let hasInclusiveExplicitRow = false;

  for (const row of group.filters ?? []) {
    if (row.disabled) continue;
    const sid = row.id.trim();
    if (!sid) continue;
    if (seenEnabled.has(sid)) {
      if (!dupes.includes(sid)) dupes.push(sid);
    } else {
      seenEnabled.add(sid);
    }
    enabledRows.push(row);
    const w =
      typeof row.weight === "number" && Number.isFinite(row.weight) ? row.weight : 1;
    const parts = splitStatDomainAndSuffix(sid);
    if (parts) {
      const [dom, suf] = parts;
      if (dom === "explicit") {
        hasInclusiveExplicitRow = true;
        if (!explicitBySuffix.has(suf)) explicitBySuffix.set(suf, { row, w });
      } else if (isInclusiveExplicitDomain(dom)) {
        const list = subtypesBySuffix.get(suf) ?? [];
        list.push({ row, dom, w });
        subtypesBySuffix.set(suf, list);
      }
    }
  }

  let recognizedTotalFamilyId: string | null = null;
  let recognizedTotalWeight: number | null = null;
  if (dupes.length === 0) {
    for (const fam of TRADE_STAT_FAMILY_MANIFEST.families) {
      if (enabledRows.length === fam.totalGroupTermIds.length) {
        const rowIds = new Set(enabledRows.map((r) => r.id.trim()));
        const allMatch = fam.totalGroupTermIds.every((tid) => rowIds.has(tid));
        const unconstrained = enabledRows.every(
          (r) =>
            (r.min === null || r.min === undefined) &&
            (r.max === null || r.max === undefined) &&
            (r.option === null || r.option === undefined),
        );
        if (allMatch && unconstrained) {
          const firstW =
            typeof enabledRows[0].weight === "number" && Number.isFinite(enabledRows[0].weight)
              ? enabledRows[0].weight
              : 1;
          const sameW = enabledRows.every((r) => {
            const rw = typeof r.weight === "number" && Number.isFinite(r.weight) ? r.weight : 1;
            return Math.abs(rw - firstW) <= 1e-9;
          });
          if (sameW) {
            recognizedTotalFamilyId = fam.id;
            recognizedTotalWeight = roundWeight(firstW);
            break;
          }
        }
      }
    }
  }

  const overlaps: WeightedOverlapNotice[] = [];
  for (const [suf, expInfo] of explicitBySuffix.entries()) {
    const subs = subtypesBySuffix.get(suf);
    if (!subs || subs.length === 0) continue;
    const fam = findStatFamilyBySuffix(suf);
    const hasConstraints =
      (expInfo.row.min !== null && expInfo.row.min !== undefined) ||
      (expInfo.row.max !== null && expInfo.row.max !== undefined) ||
      (expInfo.row.option !== null && expInfo.row.option !== undefined) ||
      subs.some(
        (s) =>
          (s.row.min !== null && s.row.min !== undefined) ||
          (s.row.max !== null && s.row.max !== undefined) ||
          (s.row.option !== null && s.row.option !== undefined),
      );
    overlaps.push({
      suffix: suf,
      familyId: fam?.id ?? null,
      familyLabel: fam?.label ?? null,
      verified: Boolean(fam?.verifiedDeltaOverlap),
      explicitId: expInfo.row.id.trim(),
      explicitWeight: roundWeight(expInfo.w),
      overlappingSubtypes: subs.map((s) => ({
        statId: s.row.id.trim(),
        domain: s.dom,
        wireWeight: roundWeight(s.w),
        effectiveWeight: roundWeight(expInfo.w + s.w),
      })),
      hasPerTermConstraints: hasConstraints,
    });
  }
  overlaps.sort((a, b) => a.suffix.localeCompare(b.suffix));

  return {
    isWeightGroup: true,
    recognizedTotalFamilyId,
    recognizedTotalWeight,
    duplicateEnabledIds: dupes,
    overlaps,
    hasInclusiveExplicitRow,
  };
}

export function convertOverlappingGroupToFamilyTotal(
  group: ComplexStatGroup,
  familyId: string,
  weight = 1,
): ComplexStatGroup {
  if (group.type !== "weight" && group.type !== "weight2") {
    throw new Error("Family total conversion applies only to Weighted Sum groups.");
  }
  const family = findStatFamilyById(familyId);
  if (!family) {
    throw new Error(`Unknown verified stat family '${familyId}'.`);
  }
  const keptRows: ComplexStatFilterRow[] = [];
  const familyDisabledRows: ComplexStatFilterRow[] = [];
  for (const row of group.filters ?? []) {
    const parts = splitStatDomainAndSuffix(row.id);
    const belongs = Boolean(parts && parts[1] === family.suffix);
    if (belongs) {
      if (
        !row.disabled &&
        ((row.min !== null && row.min !== undefined) ||
          (row.max !== null && row.max !== undefined) ||
          (row.option !== null && row.option !== undefined))
      ) {
        throw new Error(
          "Cannot auto-convert rows with per-stat min/max or option constraints; clear those constraints first or keep custom weights.",
        );
      }
      if (row.disabled) {
        familyDisabledRows.push({ ...row });
      }
    } else {
      keptRows.push({ ...row });
    }
  }
  const totalRows = buildFamilyTotalWeightedRows(familyId, weight);
  return {
    ...group,
    filters: [...totalRows, ...keptRows, ...familyDisabledRows],
  };
}

export function deduplicateWeightedGroupOverlaps(
  group: ComplexStatGroup,
  suffix: string,
): ComplexStatGroup {
  if (group.type !== "weight" && group.type !== "weight2") return group;
  return {
    ...group,
    filters: (group.filters ?? []).map((row) => {
      if (row.disabled) return row;
      const parts = splitStatDomainAndSuffix(row.id);
      if (parts && parts[1] === suffix && isInclusiveExplicitDomain(parts[0])) {
        if (
          (row.min !== null && row.min !== undefined) ||
          (row.max !== null && row.max !== undefined) ||
          (row.option !== null && row.option !== undefined)
        ) {
          return row;
        }
        return { ...row, disabled: true };
      }
      return row;
    }),
  };
}
