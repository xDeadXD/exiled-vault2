import type {
  CompiledWaystoneClause,
  CompiledWaystoneRegex,
  WaystoneCatalog,
  WaystoneClauseOutcome,
  WaystoneModDefinition,
  WaystoneRarityFilter,
  WaystoneRegexSelection,
  WaystoneRegexSelectionInput,
  WaystoneSectionCounts,
  WaystoneTestResult,
  WaystoneTriState,
  WaystoneValidationError,
  WaystoneWantMode,
} from "@/types/app";

export const POE2_STASH_SEARCH_MAX_CHARS = 250;
export const MAX_WAYSTONE_TOOLTIP_BYTES = 64 * 1024;
const MAX_CUSTOM_FRAGMENT_CHARS = 240;
const MAX_CUSTOM_NESTING_DEPTH = 8;

const VALID_TRI_STATES = new Set<string>(["any", "only", "exclude"]);
const VALID_RARITIES = new Set<string>(["any", "normal", "magic", "rare"]);
const VALID_WANT_MODES = new Set<string>(["any", "all"]);

export type WaystoneBoundKey =
  | "minTier"
  | "maxTier"
  | "minRevives"
  | "maxRevives"
  | "minIir"
  | "maxIir"
  | "minPackSize"
  | "maxPackSize"
  | "minMonsterRarity"
  | "maxMonsterRarity"
  | "minMonsterEffectiveness"
  | "maxMonsterEffectiveness"
  | "minWaystoneChance"
  | "maxWaystoneChance";

export const WAYSTONE_BOUND_KEYS: readonly WaystoneBoundKey[] = [
  "minTier",
  "maxTier",
  "minRevives",
  "maxRevives",
  "minIir",
  "maxIir",
  "minPackSize",
  "maxPackSize",
  "minMonsterRarity",
  "maxMonsterRarity",
  "minMonsterEffectiveness",
  "maxMonsterEffectiveness",
  "minWaystoneChance",
  "maxWaystoneChance",
] as const;

export function createEmptyWaystoneSelection(): WaystoneRegexSelection {
  return {
    avoidModIds: [],
    wantModIds: [],
    customInclude: "",
    customExclude: "",
    minIir: null,
    minPackSize: null,
    minWaystoneChance: null,
    minTier: null,
    maxTier: null,
    minRevives: null,
    maxRevives: null,
    maxIir: null,
    maxPackSize: null,
    minMonsterRarity: null,
    maxMonsterRarity: null,
    minMonsterEffectiveness: null,
    maxMonsterEffectiveness: null,
    maxWaystoneChance: null,
    corrupted: "any",
    unidentified: "any",
    delirious: "any",
    overrunByAbyss: "any",
    rarity: "any",
    wantMode: "any",
  };
}

export function selectionToBoundDrafts(
  selection: WaystoneRegexSelection,
): Record<WaystoneBoundKey, string> {
  const out = {} as Record<WaystoneBoundKey, string>;
  for (const key of WAYSTONE_BOUND_KEYS) {
    const val = selection[key];
    out[key] = val === null || val === undefined ? "" : String(val);
  }
  return out;
}

export function normalizeWaystoneSelection(
  raw?: WaystoneRegexSelectionInput | Record<string, unknown> | null,
): WaystoneRegexSelection {
  const base = createEmptyWaystoneSelection();
  if (!raw || typeof raw !== "object") return base;
  const r = raw as Record<string, unknown>;

  const asNullableNumber = (v: unknown): number | null => {
    if (v === null || v === undefined) return null;
    if (typeof v === "number") return v;
    return Number.NaN;
  };

  return {
    avoidModIds: Array.isArray(r.avoidModIds) ? r.avoidModIds.map(String) : [],
    wantModIds: Array.isArray(r.wantModIds) ? r.wantModIds.map(String) : [],
    customInclude: typeof r.customInclude === "string" ? r.customInclude : "",
    customExclude: typeof r.customExclude === "string" ? r.customExclude : "",
    minIir: asNullableNumber(r.minIir),
    minPackSize: asNullableNumber(r.minPackSize),
    minWaystoneChance: asNullableNumber(r.minWaystoneChance),
    minTier: asNullableNumber(r.minTier),
    maxTier: asNullableNumber(r.maxTier),
    minRevives: asNullableNumber(r.minRevives),
    maxRevives: asNullableNumber(r.maxRevives),
    maxIir: asNullableNumber(r.maxIir),
    maxPackSize: asNullableNumber(r.maxPackSize),
    minMonsterRarity: asNullableNumber(r.minMonsterRarity),
    maxMonsterRarity: asNullableNumber(r.maxMonsterRarity),
    minMonsterEffectiveness: asNullableNumber(r.minMonsterEffectiveness),
    maxMonsterEffectiveness: asNullableNumber(r.maxMonsterEffectiveness),
    maxWaystoneChance: asNullableNumber(r.maxWaystoneChance),
    corrupted: (r.corrupted === undefined ? "any" : r.corrupted) as WaystoneTriState,
    unidentified: (r.unidentified === undefined ? "any" : r.unidentified) as WaystoneTriState,
    delirious: (r.delirious === undefined ? "any" : r.delirious) as WaystoneTriState,
    overrunByAbyss: (r.overrunByAbyss === undefined ? "any" : r.overrunByAbyss) as WaystoneTriState,
    rarity: (r.rarity === undefined ? "any" : r.rarity) as WaystoneRarityFilter,
    wantMode: (r.wantMode === undefined ? "any" : r.wantMode) as WaystoneWantMode,
  };
}

export type ParsedBoundResult =
  | { ok: true; value: number | null }
  | { ok: false; error: string };

/**
 * Strictly parses a raw numeric bound string without clamping, swapping, or partial parsing.
 * Empty trimmed input alone means unset (`null`). Accepts unsigned ASCII digit strings including `"0"`.
 */
export function parseWaystoneBoundInput(
  raw: string,
  domainMin: number,
  domainMax: number,
  label: string,
): ParsedBoundResult {
  const trimmed = raw.trim();
  if (trimmed === "") return { ok: true, value: null };
  if (!/^\d+$/.test(trimmed)) {
    return { ok: false, error: `${label} must be a whole number (${domainMin}–${domainMax}).` };
  }
  if (trimmed.length > 9) {
    return { ok: false, error: `${label} must be between ${domainMin} and ${domainMax}.` };
  }
  const n = Number(trimmed);
  if (!Number.isSafeInteger(n) || n < domainMin || n > domainMax) {
    return { ok: false, error: `${label} must be between ${domainMin} and ${domainMax}.` };
  }
  return { ok: true, value: n };
}

export function effectiveMaxChars(catalogMax?: number | null): number {
  if (!catalogMax || catalogMax <= 0) return POE2_STASH_SEARCH_MAX_CHARS;
  return Math.min(catalogMax, POE2_STASH_SEARCH_MAX_CHARS);
}

function compareOrdinal(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function scalarLen(s: string): number {
  return Array.from(s).length;
}

function isValidQuantifierBrace(inner: string): boolean {
  if (!inner) return false;
  const parts = inner.split(",");
  if (parts.length === 1) {
    return /^\d+$/.test(parts[0]);
  }
  if (parts.length === 2) {
    if (!/^\d+$/.test(parts[0])) return false;
    if (parts[1] === "") return true;
    if (!/^\d+$/.test(parts[1])) return false;
    return Number(parts[0]) <= Number(parts[1]);
  }
  return false;
}

export function validateSafeRegexFragmentTs(fragment: string): string | null {
  if (!fragment) return "Pattern cannot be empty.";
  if (scalarLen(fragment) > MAX_CUSTOM_FRAGMENT_CHARS) {
    return `Pattern exceeds ${MAX_CUSTOM_FRAGMENT_CHARS} characters.`;
  }
  if (fragment.includes('"')) {
    return 'Double quotes (") cannot appear inside a search pattern.';
  }
  for (const ch of fragment) {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp < 0x20 || cp === 0x7f) {
      return "Control characters are not allowed in search patterns.";
    }
  }

  const chars = Array.from(fragment);
  let i = 0;
  let parenDepth = 0;
  let inBracket = false;
  let inBrace = false;
  let braceBuf = "";

  while (i < chars.length) {
    const c = chars[i];
    if (c === "\\") {
      if (i + 1 >= chars.length) {
        return "Pattern ends with a trailing escape (\\).";
      }
      const next = chars[i + 1];
      if (!inBracket && next >= "1" && next <= "9") {
        return "Backreferences (\\1..\\9) are not supported.";
      }
      i += 2;
      continue;
    }
    if (inBracket) {
      if (c === "]") inBracket = false;
      i += 1;
      continue;
    }
    if (inBrace) {
      if (c === "}") {
        if (!isValidQuantifierBrace(braceBuf)) {
          return `Invalid quantifier '{${braceBuf}}' in pattern.`;
        }
        braceBuf = "";
        inBrace = false;
      } else {
        braceBuf += c;
      }
      i += 1;
      continue;
    }
    if (c === "[") {
      inBracket = true;
      if (i + 1 < chars.length && chars[i + 1] === "^") i += 1;
      if (i + 1 < chars.length && chars[i + 1] === "]") i += 1;
    } else if (c === "]") {
      return "Unmatched closing bracket ']'.";
    } else if (c === "(") {
      parenDepth += 1;
      if (parenDepth > MAX_CUSTOM_NESTING_DEPTH) {
        return `Pattern nesting exceeds ${MAX_CUSTOM_NESTING_DEPTH} levels.`;
      }
      if (i + 1 < chars.length && chars[i + 1] === "?") {
        if (!(i + 2 < chars.length && chars[i + 2] === ":")) {
          return "Lookaround and inline regex flags (?= / ?! / ?i) are not supported.";
        }
      }
    } else if (c === ")") {
      if (parenDepth === 0) return "Unmatched closing parenthesis ')'.";
      parenDepth -= 1;
    } else if (c === "{") {
      inBrace = true;
      braceBuf = "";
    } else if (c === "}") {
      return "Unmatched closing brace '}'.";
    }
    i += 1;
  }

  if (inBracket) return "Unclosed character class '['.";
  if (inBrace) return "Unclosed quantifier brace '{'.";
  if (parenDepth > 0) return "Unclosed group '('.";

  try {
    // Validate JS regex syntax cleanly
    new RegExp(fragment, "i");
  } catch (err) {
    return `Invalid regular expression: ${err instanceof Error ? err.message : String(err)}`;
  }

  return null;
}

export function splitCustomFragmentsTs(
  raw: string,
  fieldName: string,
): { ok: true; fragments: string[] } | { ok: false; error: string } {
  if (!raw.trim()) return { ok: true, fragments: [] };
  if (raw.includes('"')) {
    return { ok: false, error: 'Remove double quotes (") — quotes are added automatically.' };
  }
  for (const ch of raw) {
    const cp = ch.codePointAt(0) ?? 0;
    if ((cp < 0x20 || cp === 0x7f) && ch !== "\r" && ch !== "\n" && ch !== "\t") {
      return { ok: false, error: "Control characters are not allowed in custom tokens." };
    }
  }

  const chars = Array.from(raw);
  const fragments: string[] = [];
  let cur = "";
  let i = 0;
  let parenDepth = 0;
  let inBracket = false;
  let inBrace = false;
  let lastSepChar: string | null = null;

  while (i < chars.length) {
    const c = chars[i];
    if (c === "\\") {
      if (i + 1 >= chars.length) {
        return { ok: false, error: "Pattern ends with a trailing escape (\\)." };
      }
      cur += c + chars[i + 1];
      i += 2;
      continue;
    }
    if (inBracket) {
      cur += c;
      if (c === "]") inBracket = false;
      i += 1;
      continue;
    }
    if (inBrace) {
      cur += c;
      if (c === "}") inBrace = false;
      i += 1;
      continue;
    }

    if (parenDepth === 0 && (c === "|" || c === "," || c === "\n" || c === "\r")) {
      const trimmed = cur.trim();
      if (!trimmed) {
        if (c === "|" || c === ",") {
          return {
            ok: false,
            error: `Empty token around '${c}' in ${fieldName}. Remove duplicate or leading separators.`,
          };
        }
      } else {
        fragments.push(trimmed);
      }
      cur = "";
      lastSepChar = c === "|" || c === "," ? c : null;
      i += 1;
      continue;
    }

    if (c === "[") {
      inBracket = true;
      cur += c;
      if (i + 1 < chars.length && chars[i + 1] === "^") {
        i += 1;
        cur += chars[i];
      }
      if (i + 1 < chars.length && chars[i + 1] === "]") {
        i += 1;
        cur += chars[i];
      }
    } else if (c === "]") {
      return { ok: false, error: "Unmatched closing bracket ']'." };
    } else if (c === "(") {
      parenDepth += 1;
      cur += c;
    } else if (c === ")") {
      if (parenDepth === 0) return { ok: false, error: "Unmatched closing parenthesis ')'." };
      parenDepth -= 1;
      cur += c;
    } else if (c === "{") {
      inBrace = true;
      cur += c;
    } else if (c === "}") {
      return { ok: false, error: "Unmatched closing brace '}'." };
    } else {
      cur += c;
    }
    if (!/\s/.test(c)) lastSepChar = null;
    i += 1;
  }

  if (inBracket) return { ok: false, error: "Unclosed character class '['." };
  if (inBrace) return { ok: false, error: "Unclosed quantifier brace '{'." };
  if (parenDepth > 0) return { ok: false, error: "Unclosed group '('." };

  const tail = cur.trim();
  if (tail) {
    fragments.push(tail);
  } else if (lastSepChar) {
    return {
      ok: false,
      error: `Trailing separator '${lastSepChar}' in ${fieldName}. Remove it or finish the pattern.`,
    };
  }

  for (const frag of fragments) {
    if (frag.startsWith("!")) {
      return {
        ok: false,
        error: "Do not prefix custom tokens with '!'. Use Custom Exclude instead.",
      };
    }
    const err = validateSafeRegexFragmentTs(frag);
    if (err) return { ok: false, error: err };
  }

  return { ok: true, fragments };
}

/**
 * Exact minimal-length unsigned decimal integer range regex compiler.
 * Mirrors Rust `compile_int_range_regex(lo, hi)` identically across every endpoint and tie break.
 */
export function compileIntRangeRegex(lo: number, hi: number | null): string {
  if (!Number.isInteger(lo) || lo < 0) return "";
  if (hi === null) return compileOpenUpperRange(lo);
  if (!Number.isInteger(hi) || hi < 0 || lo > hi) return "";

  const wLo = decimalWidth(lo);
  const wHi = decimalWidth(hi);
  const alts: string[] = [];
  for (let w = wLo; w <= wHi; w++) {
    const blockMin = w === 1 ? 0 : Math.pow(10, w - 1);
    const blockMax = Math.pow(10, w) - 1;
    const segLo = Math.max(lo, blockMin);
    const segHi = Math.min(hi, blockMax);
    alts.push(...compileFixedWidth(segLo, segHi, w));
  }
  return alts.join("|");
}

function compileOpenUpperRange(lo: number): string {
  if (lo === 0) return "\\d+";
  if (lo === 1) return "[1-9]\\d*";
  const w = decimalWidth(lo);
  const powLo = Math.pow(10, w - 1);
  if (lo === powLo) {
    return `\\d{${w},}`;
  }
  const maxSameWidth = Math.pow(10, w) - 1;
  const alts = compileFixedWidth(lo, maxSameWidth, w);
  alts.push(`\\d{${w + 1},}`);
  return alts.join("|");
}

function decimalWidth(n: number): number {
  if (n < 10) return 1;
  if (n < 100) return 2;
  if (n < 1000) return 3;
  if (n < 10000) return 4;
  return String(n).length;
}

function compileFixedWidth(lo: number, hi: number, width: number): string[] {
  if (width === 0) return [""];
  if (width === 1) return [formatDigitClass(lo, hi)];
  const pow10 = Math.pow(10, width - 1);
  const fullHi = pow10 * 10 - 1;
  if (lo === 0 && hi === fullHi) {
    return [formatDigitRun(width)];
  }

  const dLo = Math.floor(lo / pow10);
  const dHi = Math.floor(hi / pow10);
  const merged: { start: number; end: number; subAlts: string[] }[] = [];

  for (let d = dLo; d <= dHi; d++) {
    const subLo = d === dLo ? lo % pow10 : 0;
    const subHi = d === dHi ? hi % pow10 : pow10 - 1;
    const subAlts = compileFixedWidth(subLo, subHi, width - 1);
    const last = merged[merged.length - 1];
    if (
      last &&
      last.end + 1 === d &&
      last.subAlts.length === subAlts.length &&
      last.subAlts.every((s, idx) => s === subAlts[idx])
    ) {
      last.end = d;
    } else {
      merged.push({ start: d, end: d, subAlts });
    }
  }

  const out: string[] = [];
  for (const { start, end, subAlts } of merged) {
    const head = formatDigitClass(start, end);
    if (subAlts.length === 1) {
      out.push(`${head}${subAlts[0]}`);
    } else {
      const factored = `${head}(${subAlts.join("|")})`;
      const unfactoredVec = subAlts.map((s) => `${head}${s}`);
      const unfactoredJoined = unfactoredVec.join("|");
      if (
        factored.length < unfactoredJoined.length ||
        (factored.length === unfactoredJoined.length && compareOrdinal(factored, unfactoredJoined) <= 0)
      ) {
        out.push(factored);
      } else {
        out.push(...unfactoredVec);
      }
    }
  }
  return out;
}

function formatDigitClass(lo: number, hi: number): string {
  if (lo === hi) return String(lo);
  if (lo === 0 && hi === 9) return "\\d";
  if (hi === lo + 1) return `[${lo}${hi}]`;
  return `[${lo}-${hi}]`;
}

function formatDigitRun(k: number): string {
  if (k === 0) return "";
  if (k === 1) return "\\d";
  if (k === 2) return "\\d\\d";
  return `\\d{${k}}`;
}

export function groupIfTopLevelAlt(pattern: string): string {
  const chars = Array.from(pattern);
  let i = 0;
  let depth = 0;
  let inBracket = false;
  while (i < chars.length) {
    const c = chars[i];
    if (c === "\\") {
      i += 2;
      continue;
    }
    if (inBracket) {
      if (c === "]") inBracket = false;
      i += 1;
      continue;
    }
    if (c === "[") inBracket = true;
    else if (c === "(") depth += 1;
    else if (c === ")") depth = Math.max(0, depth - 1);
    else if (c === "|" && depth === 0) return `(${pattern})`;
    i += 1;
  }
  return pattern;
}

function isRegexMetaToken(tok: string): boolean {
  return /[()|[\]\\.*+?^${}]/.test(tok);
}

function toAsciiLower(s: string): string {
  return s.replace(/[A-Z]/g, (c) => String.fromCharCode(c.charCodeAt(0) + 32));
}

function insertDedupeKey(
  tok: string,
  seenExact: Set<string>,
  seenPlainLower: Set<string>,
): boolean {
  if (isRegexMetaToken(tok)) {
    if (seenExact.has(tok)) return false;
    seenExact.add(tok);
    return true;
  }
  const low = toAsciiLower(tok);
  if (seenPlainLower.has(low)) return false;
  seenPlainLower.add(low);
  return true;
}

function collectAndCompactCatalogTokens(
  ids: string[],
  byId: Map<string, WaystoneModDefinition>,
): { tokens: string[]; saved: number } {
  const ungrouped: string[] = [];
  const groups = new Map<
    string,
    { prefix: string; suffix: string; items: { part: string; raw: string }[] }
  >();

  for (const id of ids) {
    const def = byId.get(id);
    if (!def) continue;
    const raw = def.regexToken.trim();
    if (!raw) continue;
    if (def.compactGroup && def.compactPart) {
      const bucket = groups.get(def.compactGroup) ?? {
        prefix: def.compactPrefix ?? "",
        suffix: def.compactSuffix ?? "",
        items: [],
      };
      bucket.items.push({ part: def.compactPart, raw });
      groups.set(def.compactGroup, bucket);
    } else {
      ungrouped.push(raw);
    }
  }

  let saved = 0;
  const tokens: string[] = [];
  for (const [, bucket] of [...groups.entries()].sort((a, b) => compareOrdinal(a[0], b[0]))) {
    if (bucket.items.length >= 2) {
      const equivalent = bucket.items.every(
        (it) =>
          toAsciiLower(`${bucket.prefix}${it.part}${bucket.suffix}`) === toAsciiLower(it.raw),
      );
      const rawLen =
        bucket.items.reduce((acc, it) => acc + scalarLen(it.raw), 0) + (bucket.items.length - 1);
      const compacted = `${bucket.prefix}(${bucket.items.map((it) => it.part).join("|")})${bucket.suffix}`;
      const compLen = scalarLen(compacted);
      if (equivalent && compLen < rawLen) {
        saved += rawLen - compLen;
        tokens.push(compacted);
      } else {
        for (const it of bucket.items) tokens.push(it.raw);
      }
    } else if (bucket.items[0]) {
      tokens.push(bucket.items[0].raw);
    }
  }

  tokens.push(...ungrouped);

  const deduped: string[] = [];
  const seenExact = new Set<string>();
  const seenPlainLower = new Set<string>();
  for (const t of tokens) {
    if (insertDedupeKey(t, seenExact, seenPlainLower)) {
      deduped.push(t);
    }
  }

  const plain = deduped.filter((t) => !isRegexMetaToken(t)).map(toAsciiLower);
  const out: string[] = [];
  for (const t of deduped) {
    const isPlain = !isRegexMetaToken(t);
    const low = toAsciiLower(t);
    const subsumed = isPlain && plain.some((p) => p.length < low.length && low.includes(p));
    if (subsumed) {
      saved += scalarLen(t) + 1;
    } else {
      out.push(t);
    }
  }
  return { tokens: out, saved };
}

function dedupeTokensAgainst(customFrags: string[], existingCatalog: string[]): string[] {
  const seenExact = new Set<string>();
  const seenPlainLower = new Set<string>();
  for (const t of existingCatalog) insertDedupeKey(t, seenExact, seenPlainLower);
  const out: string[] = [];
  for (const frag of customFrags) {
    if (insertDedupeKey(frag, seenExact, seenPlainLower)) out.push(frag);
  }
  return out;
}

function validateBoundPair(
  field: string,
  label: string,
  minVal: number | null,
  maxVal: number | null,
  domainMin: number,
  domainMax: number,
  errors: WaystoneValidationError[],
) {
  if (minVal !== null) {
    if (!Number.isSafeInteger(minVal) || minVal < domainMin || minVal > domainMax) {
      errors.push({
        field: `${field}Min`,
        message: `${label} Min must be between ${domainMin} and ${domainMax}.`,
      });
    }
  }
  if (maxVal !== null) {
    if (!Number.isSafeInteger(maxVal) || maxVal < domainMin || maxVal > domainMax) {
      errors.push({
        field: `${field}Max`,
        message: `${label} Max must be between ${domainMin} and ${domainMax}.`,
      });
    }
  }
  if (
    minVal !== null &&
    maxVal !== null &&
    Number.isSafeInteger(minVal) &&
    Number.isSafeInteger(maxVal) &&
    minVal > maxVal
  ) {
    errors.push({
      field,
      message: `${label} Min (${minVal}) cannot exceed Max (${maxVal}).`,
    });
  }
}

function formatPropLabel(
  name: string,
  minVal: number | null,
  maxVal: number | null,
  unit: string,
): string {
  if (minVal !== null && maxVal !== null) {
    return minVal === maxVal ? `${name} = ${minVal}${unit}` : `${name} ${minVal}–${maxVal}${unit}`;
  }
  if (minVal !== null) return `${name} ≥ ${minVal}${unit}`;
  if (maxVal !== null) return `${name} ≤ ${maxVal}${unit}`;
  return name;
}

function compileOmittedZeroPercentClause(
  labelPat: string,
  minVal: number | null,
  maxVal: number | null,
): { pattern: string; negated: boolean } | null {
  if (minVal === null && maxVal === null) return null;
  if (minVal === 0 && maxVal === null) return null;
  if (minVal !== null && minVal > 0) {
    const r = groupIfTopLevelAlt(compileIntRangeRegex(minVal, maxVal));
    return { pattern: `${labelPat}\\+${r}%`, negated: false };
  }
  if ((minVal === null || minVal === 0) && maxVal === 0) {
    return { pattern: `${labelPat}\\+[1-9]`, negated: true };
  }
  if ((minVal === null || minVal === 0) && maxVal !== null && maxVal > 0) {
    const r = groupIfTopLevelAlt(compileIntRangeRegex(maxVal + 1, null));
    return { pattern: `${labelPat}\\+${r}%`, negated: true };
  }
  return null;
}

export function compileWaystoneRegexLocal(
  catalog: WaystoneCatalog,
  rawSelection: WaystoneRegexSelectionInput,
  gameLanguage?: string | null,
): CompiledWaystoneRegex {
  const selection = normalizeWaystoneSelection(rawSelection);
  const maxChars = effectiveMaxChars(catalog.maxChars);
  const byId = new Map<string, WaystoneModDefinition>();
  for (const m of catalog.mods) byId.set(m.id, m);

  const errors: WaystoneValidationError[] = [];

  // Validate enums strictly
  if (!VALID_TRI_STATES.has(String(selection.corrupted))) {
    errors.push({ field: "corrupted", message: "Invalid Corrupted filter option." });
  }
  if (!VALID_TRI_STATES.has(String(selection.unidentified))) {
    errors.push({ field: "unidentified", message: "Invalid Unidentified filter option." });
  }
  if (!VALID_TRI_STATES.has(String(selection.delirious))) {
    errors.push({ field: "delirious", message: "Invalid Delirious filter option." });
  }
  if (!VALID_TRI_STATES.has(String(selection.overrunByAbyss))) {
    errors.push({ field: "overrunByAbyss", message: "Invalid Overrun by Abyss filter option." });
  }
  if (!VALID_RARITIES.has(String(selection.rarity))) {
    errors.push({ field: "rarity", message: "Invalid Rarity filter option." });
  }
  if (!VALID_WANT_MODES.has(String(selection.wantMode))) {
    errors.push({ field: "wantMode", message: "Invalid Wanted match mode." });
  }

  // Validate mod IDs
  const avoidIds: string[] = [];
  const avoidSeen = new Set<string>();
  const unknownIds: string[] = [];
  for (const id of selection.avoidModIds) {
    if (avoidSeen.has(id)) continue;
    avoidSeen.add(id);
    if (!byId.has(id)) unknownIds.push(id);
    avoidIds.push(id);
  }

  const wantIds: string[] = [];
  const wantSeen = new Set<string>();
  for (const id of selection.wantModIds) {
    if (wantSeen.has(id)) continue;
    wantSeen.add(id);
    if (!byId.has(id) && !unknownIds.includes(id)) unknownIds.push(id);
    wantIds.push(id);
  }

  if (unknownIds.length > 0) {
    errors.push({
      field: "mods",
      message: `Selection contains unrecognized modifier(s): ${unknownIds.join(", ")}. Remove them or update your catalog before copying.`,
    });
  }

  const overlapping = avoidIds.filter((id) => wantSeen.has(id));
  if (overlapping.length > 0) {
    const names = overlapping.map((id) => byId.get(id)?.label ?? id);
    errors.push({
      field: "mods",
      message: `Modifier cannot be both avoided and wanted: ${names.join(", ")}.`,
    });
  }

  if (selection.overrunByAbyss === "exclude" && wantSeen.has("overrun_abyssal")) {
    errors.push({
      field: "overrunByAbyss",
      message: "Cannot both want 'Overrun by the Abyssal' and set Overrun by Abyss to Exclude.",
    });
  }
  if (selection.overrunByAbyss === "only" && avoidSeen.has("overrun_abyssal")) {
    errors.push({
      field: "overrunByAbyss",
      message: "Cannot both avoid 'Overrun by the Abyssal' and set Overrun by Abyss to Only.",
    });
  }

  // Validate custom fragments
  let customExcludeFrags: string[] = [];
  const excParsed = splitCustomFragmentsTs(selection.customExclude, "Custom Exclude");
  if (excParsed.ok) customExcludeFrags = excParsed.fragments;
  else errors.push({ field: "customExclude", message: excParsed.error });

  let customIncludeFrags: string[] = [];
  const incParsed = splitCustomFragmentsTs(selection.customInclude, "Custom Include");
  if (incParsed.ok) customIncludeFrags = incParsed.fragments;
  else errors.push({ field: "customInclude", message: incParsed.error });

  // Validate all 7 property pairs
  validateBoundPair("tier", "Waystone Tier", selection.minTier, selection.maxTier, 1, 16, errors);
  validateBoundPair("revives", "Revives Available", selection.minRevives, selection.maxRevives, 0, 6, errors);
  validateBoundPair("iir", "Item Rarity %", selection.minIir, selection.maxIir, 0, 999, errors);
  validateBoundPair("packSize", "Pack Size %", selection.minPackSize, selection.maxPackSize, 0, 999, errors);
  validateBoundPair("monsterRarity", "Monster Rarity %", selection.minMonsterRarity, selection.maxMonsterRarity, 0, 999, errors);
  validateBoundPair("monsterEffectiveness", "Monster Effectiveness %", selection.minMonsterEffectiveness, selection.maxMonsterEffectiveness, 0, 999, errors);
  validateBoundPair("waystoneChance", "Waystone Drop Chance %", selection.minWaystoneChance, selection.maxWaystoneChance, 0, 999, errors);

  if (errors.length > 0) {
    return {
      regex: "",
      charCount: 0,
      utf16Len: 0,
      maxChars,
      exceedsLimit: false,
      exceedsUtf16Limit: false,
      overageChars: 0,
      savedChars: 0,
      avoidClause: null,
      wantClause: null,
      numericClauses: [],
      clauses: [],
      sectionCounts: { avoid: 0, want: 0, props: 0, status: 0, custom: 0 },
      errors,
      warning: null,
    };
  }

  const clauses: CompiledWaystoneClause[] = [];
  const sectionCounts: WaystoneSectionCounts = {
    avoid: 0,
    want: 0,
    props: 0,
    status: 0,
    custom: 0,
  };
  let savedChars = 0;

  const addSectionCount = (sec: string, count: number) => {
    if (sec === "avoid") sectionCounts.avoid += count;
    else if (sec === "want") sectionCounts.want += count;
    else if (sec === "props") sectionCounts.props += count;
    else if (sec === "status") sectionCounts.status += count;
    else if (sec === "custom") sectionCounts.custom += count;
  };

  const pushClause = (
    clause: CompiledWaystoneClause,
    altSpans?: { len: number; sec: string }[],
  ) => {
    const leadingSpace = clauses.length > 0 ? 1 : 0;
    if (altSpans) {
      const overhead = leadingSpace + (clause.negated ? 1 : 0) + 2;
      addSectionCount(clause.section, overhead);
      altSpans.forEach((span, idx) => {
        addSectionCount(span.sec, (idx > 0 ? 1 : 0) + span.len);
      });
    } else {
      addSectionCount(clause.section, leadingSpace + scalarLen(clause.text));
    }
    clauses.push(clause);
  };

  // 1. Avoid clause
  const avoidCat = collectAndCompactCatalogTokens(avoidIds, byId);
  savedChars += avoidCat.saved;
  const avoidCustom = dedupeTokensAgainst(customExcludeFrags, avoidCat.tokens);

  let avoidClause: string | null = null;
  if (avoidCat.tokens.length > 0 || avoidCustom.length > 0) {
    const spans: { len: number; sec: string }[] = [];
    const parts: string[] = [];
    for (const tok of avoidCat.tokens) {
      parts.push(tok);
      spans.push({ len: scalarLen(tok), sec: "avoid" });
    }
    for (const tok of avoidCustom) {
      parts.push(tok);
      spans.push({ len: scalarLen(tok), sec: "custom" });
    }
    const pattern = parts.join("|");
    const text = `!"${pattern}"`;
    const owner = avoidCat.tokens.length === 0 ? "custom" : "avoid";
    const label =
      avoidCat.tokens.length === 0
        ? "Custom Exclude"
        : avoidCustom.length === 0
          ? "Avoided Modifiers"
          : "Avoided Modifiers & Custom Exclude";
    pushClause({ section: owner, key: "avoid", text, pattern, negated: true, label }, spans);
    avoidClause = text;
  }

  // 2. Want clause(s)
  let wantClause: string | null = null;
  if (selection.wantMode === "any") {
    const wantCat = collectAndCompactCatalogTokens(wantIds, byId);
    savedChars += wantCat.saved;
    const wantCustom = dedupeTokensAgainst(customIncludeFrags, wantCat.tokens);
    if (wantCat.tokens.length > 0 || wantCustom.length > 0) {
      const spans: { len: number; sec: string }[] = [];
      const parts: string[] = [];
      for (const tok of wantCat.tokens) {
        parts.push(tok);
        spans.push({ len: scalarLen(tok), sec: "want" });
      }
      for (const tok of wantCustom) {
        parts.push(tok);
        spans.push({ len: scalarLen(tok), sec: "custom" });
      }
      const pattern = parts.join("|");
      const text = `"${pattern}"`;
      const owner = wantCat.tokens.length === 0 ? "custom" : "want";
      const label =
        wantCat.tokens.length === 0
          ? "Custom Include"
          : wantCustom.length === 0
            ? "Wanted Modifiers (Any)"
            : "Wanted Modifiers & Custom Include (Any)";
      pushClause({ section: owner, key: "want", text, pattern, negated: false, label }, spans);
      wantClause = text;
    }
  } else {
    const wantTexts: string[] = [];
    const seenExact = new Set<string>();
    const seenPlainLower = new Set<string>();
    for (const id of wantIds) {
      const def = byId.get(id);
      if (!def) continue;
      const tok = def.regexToken.trim();
      if (!tok || !insertDedupeKey(tok, seenExact, seenPlainLower)) continue;
      const text = `"${tok}"`;
      wantTexts.push(text);
      pushClause({
        section: "want",
        key: `want:${id}`,
        text,
        pattern: tok,
        negated: false,
        label: `Want: ${def.label}`,
      });
    }
    customIncludeFrags.forEach((frag, idx) => {
      if (!insertDedupeKey(frag, seenExact, seenPlainLower)) return;
      const text = `"${frag}"`;
      wantTexts.push(text);
      pushClause({
        section: "custom",
        key: `custom_include:${idx}`,
        text,
        pattern: frag,
        negated: false,
        label: `Custom Include: ${frag}`,
      });
    });
    if (wantTexts.length > 0) wantClause = wantTexts.join(" ");
  }

  // 3. Property clauses (exact 7-property order)
  const numericClauses: string[] = [];

  if (selection.minTier !== null || selection.maxTier !== null) {
    const lo = selection.minTier ?? 1;
    const hi = selection.maxTier ?? 16;
    const r = groupIfTopLevelAlt(compileIntRangeRegex(lo, hi));
    const pattern = `waystone( tier: | \\(tier )${r}\\b`;
    const text = `"${pattern}"`;
    numericClauses.push(text);
    pushClause({
      section: "props",
      key: "tier",
      text,
      pattern,
      negated: false,
      label: formatPropLabel("Waystone Tier", selection.minTier, selection.maxTier, ""),
    });
  }

  if (selection.minRevives !== null || selection.maxRevives !== null) {
    const isZeroAllNoop = selection.minRevives === 0 && selection.maxRevives === null;
    if (!isZeroAllNoop) {
      const lo = selection.minRevives ?? 0;
      const hi = selection.maxRevives !== null ? selection.maxRevives : 9;
      const r = groupIfTopLevelAlt(compileIntRangeRegex(lo, hi));
      const pattern = `revives available: ${r}`;
      const text = `"${pattern}"`;
      numericClauses.push(text);
      pushClause({
        section: "props",
        key: "revives",
        text,
        pattern,
        negated: false,
        label: formatPropLabel("Revives Available", selection.minRevives, selection.maxRevives, ""),
      });
    }
  }

  const percentSpecs: [string, string, string, number | null, number | null][] = [
    ["iir", "Item Rarity", "item rarity: ", selection.minIir, selection.maxIir],
    ["packSize", "Pack Size", "(^|\\n)(monster )?pack size: ", selection.minPackSize, selection.maxPackSize],
    ["monsterRarity", "Monster Rarity", "monster rarity: ", selection.minMonsterRarity, selection.maxMonsterRarity],
    [
      "monsterEffectiveness",
      "Monster Effectiveness",
      "monster effectiveness: ",
      selection.minMonsterEffectiveness,
      selection.maxMonsterEffectiveness,
    ],
    ["waystoneChance", "Waystone Drop Chance", "waystone drop chance: ", selection.minWaystoneChance, selection.maxWaystoneChance],
  ];

  for (const [key, displayName, labelPat, minV, maxV] of percentSpecs) {
    const compiledProp = compileOmittedZeroPercentClause(labelPat, minV, maxV);
    if (!compiledProp) continue;
    const text = compiledProp.negated ? `!"${compiledProp.pattern}"` : `"${compiledProp.pattern}"`;
    numericClauses.push(text);
    pushClause({
      section: "props",
      key,
      text,
      pattern: compiledProp.pattern,
      negated: compiledProp.negated,
      label: formatPropLabel(displayName, minV, maxV, "%"),
    });
  }

  // 4. Status clauses
  const triSpecs: [string, string, string, WaystoneTriState][] = [
    ["corrupted", "Corrupted", "(^|\\n)corrupted(\\n|$)", selection.corrupted],
    ["unidentified", "Unidentified", "(^|\\n)unidentified(\\n|$)", selection.unidentified],
    ["delirious", "Delirious", "players in (area|map) are \\d+% delirious\\b", selection.delirious],
    ["overrunByAbyss", "Overrun by Abyss", "overrun by (the )?abyss(al)?\\b", selection.overrunByAbyss],
  ];

  for (const [key, name, pat, state] of triSpecs) {
    if (state === "only") {
      const text = `"${pat}"`;
      pushClause({
        section: "status",
        key,
        text,
        pattern: pat,
        negated: false,
        label: `Status: ${name} Only`,
      });
    } else if (state === "exclude") {
      const text = `!"${pat}"`;
      pushClause({
        section: "status",
        key,
        text,
        pattern: pat,
        negated: true,
        label: `Status: Exclude ${name}`,
      });
    }
  }

  if (selection.rarity !== "any") {
    const rarityLabel =
      selection.rarity === "normal" ? "Normal" : selection.rarity === "magic" ? "Magic" : "Rare";
    const pat = `(^|\\n)rarity: ${selection.rarity}(\\n|$)`;
    const text = `"${pat}"`;
    pushClause({
      section: "status",
      key: "rarity",
      text,
      pattern: pat,
      negated: false,
      label: `Rarity: ${rarityLabel}`,
    });
  }

  const regex = clauses.map((c) => c.text).join(" ");
  const charCount = scalarLen(regex);
  const utf16Len = regex.length;
  const exceedsLimit = charCount > maxChars;
  const exceedsUtf16Limit = utf16Len > maxChars;
  const overageChars = Math.max(0, charCount - maxChars);

  const lang = (gameLanguage ?? "").trim();
  const nonEnglish = Boolean(lang && lang.toLowerCase() !== "auto" && lang.toLowerCase() !== "en");
  const warnings: string[] = [];
  if (exceedsLimit) {
    warnings.push(
      `Exceeds PoE 2's ${maxChars}-character stash search limit by ${overageChars} chars — remove a few mods or shorten custom tokens.`,
    );
  } else if (exceedsUtf16Limit) {
    warnings.push(
      `Exceeds PoE 2's ${maxChars}-unit text limit by ${utf16Len - maxChars} units due to extended characters — shorten custom tokens before copying.`,
    );
  }
  if (nonEnglish && regex.length > 0) {
    warnings.push(
      `Stash search terms are currently in English and will not match localized tooltips when PoE 2 runs in '${lang}'.`,
    );
  }

  return {
    regex,
    charCount,
    utf16Len,
    maxChars,
    exceedsLimit,
    exceedsUtf16Limit,
    overageChars,
    savedChars,
    avoidClause,
    wantClause,
    numericClauses,
    clauses,
    sectionCounts,
    errors,
    warning: warnings.length > 0 ? warnings.join(" ") : null,
  };
}

export interface TokenizedStashClause {
  negated: boolean;
  pattern: string;
  rawText: string;
}

export function tokenizeStashSearchQuery(
  query: string,
): { ok: true; tokens: TokenizedStashClause[] } | { ok: false; error: string } {
  const chars = Array.from(query);
  const tokens: TokenizedStashClause[] = [];
  let i = 0;

  while (i < chars.length) {
    while (i < chars.length && /\s/.test(chars[i])) i += 1;
    if (i >= chars.length) break;

    const startClause = i;
    let negated = false;
    if (chars[i] === "!") {
      negated = true;
      i += 1;
    }
    if (i >= chars.length || /\s/.test(chars[i])) {
      return { ok: false, error: "Dangling '!' without a search term." };
    }
    if (chars[i] === '"') {
      i += 1;
      const startPat = i;
      let closed = false;
      while (i < chars.length) {
        if (chars[i] === '"') {
          closed = true;
          break;
        }
        i += 1;
      }
      if (!closed) {
        return { ok: false, error: 'Unterminated quote (") in search query.' };
      }
      const pattern = chars.slice(startPat, i).join("");
      i += 1;
      if (i < chars.length && !/\s/.test(chars[i])) {
        return { ok: false, error: 'Expected space after closing quote (") in search query.' };
      }
      if (!pattern) {
        return { ok: false, error: 'Empty quoted term ("") in search query.' };
      }
      tokens.push({ negated, pattern, rawText: chars.slice(startClause, i).join("") });
    } else {
      const startPat = i;
      while (i < chars.length && !/\s/.test(chars[i])) {
        if (chars[i] === '"') {
          return { ok: false, error: 'Unexpected quote (") inside bare search term.' };
        }
        i += 1;
      }
      const pattern = chars.slice(startPat, i).join("");
      tokens.push({ negated, pattern, rawText: chars.slice(startClause, i).join("") });
    }
  }

  return { ok: true, tokens };
}

export function normalizeWaystoneTooltipTs(
  raw: string,
): { ok: true; text: string } | { ok: false; error: string } {
  const byteLen = new TextEncoder().encode(raw).byteLength;
  if (byteLen > MAX_WAYSTONE_TOOLTIP_BYTES) {
    return {
      ok: false,
      error: "Pasted text is too large (max 64 KiB). Paste a single Waystone item tooltip.",
    };
  }
  const cleaned = raw.replace(/^\uFEFF/, "").replace(/\r\n/g, "\n").replace(/\r/g, "\n").trim();
  if (!cleaned) {
    return {
      ok: false,
      error: "Paste a Path of Exile 2 Waystone (Ctrl+C in game) or pick an example.",
    };
  }
  const lines = cleaned.split("\n").map((l) => l.trim().toLowerCase());
  const hasWaystone = lines.some(
    (l) =>
      l === "item class: waystones" ||
      l.startsWith("waystone tier:") ||
      l.startsWith("waystone (tier "),
  );
  const isOtherClass = lines.some(
    (l) => l.startsWith("item class:") && l !== "item class: waystones",
  );
  if (isOtherClass || !hasWaystone) {
    return {
      ok: false,
      error:
        "This does not look like a Path of Exile 2 Waystone tooltip. Copy a Waystone with Ctrl+C in game.",
    };
  }
  return { ok: true, text: cleaned };
}

export function evaluateRawStashQueryAgainstNormalizedTs(
  query: string,
  metadata: CompiledWaystoneClause[],
  normalizedTooltip: string,
): WaystoneTestResult {
  const parsed = tokenizeStashSearchQuery(query);
  if (!parsed.ok) {
    return {
      status: "invalid",
      query,
      summary: parsed.error,
      error: parsed.error,
      firstFailure: null,
      failures: [],
      clauses: [],
    };
  }

  if (metadata.length > 0) {
    const agrees =
      metadata.length === parsed.tokens.length &&
      metadata.every(
        (m, idx) =>
          m.negated === parsed.tokens[idx].negated &&
          m.pattern === parsed.tokens[idx].pattern &&
          m.text === parsed.tokens[idx].rawText,
      );
    if (!agrees) {
      return {
        status: "invalid",
        query,
        summary: "Rendered search query disagreed with clause metadata.",
        error: "Internal search tokenization mismatch.",
        firstFailure: null,
        failures: [],
        clauses: [],
      };
    }
  }

  const lines = normalizedTooltip.split("\n");
  const outcomes: WaystoneClauseOutcome[] = [];
  const failures: WaystoneClauseOutcome[] = [];

  for (let idx = 0; idx < parsed.tokens.length; idx++) {
    const tok = parsed.tokens[idx];
    const meta = metadata[idx];
    const section = meta?.section ?? (tok.negated ? "avoid" : "want");
    const key = meta?.key ?? `clause:${idx}`;
    const label = meta?.label ?? tok.rawText;

    let re: RegExp;
    try {
      re = new RegExp(tok.pattern, "i");
    } catch (err) {
      const msg = `Clause '${label}' failed to compile: ${err instanceof Error ? err.message : String(err)}`;
      return {
        status: "invalid",
        query,
        summary: msg,
        error: msg,
        firstFailure: null,
        failures: [],
        clauses: [],
      };
    }

    const match = re.exec(normalizedTooltip);
    const passed = tok.negated ? match === null : match !== null;

    let matchedText: string | null = null;
    let matchedLine: string | null = null;
    let lineNumber: number | null = null;
    if (match !== null) {
      const before = normalizedTooltip.slice(0, match.index);
      const lineIdx = before.split("\n").length - 1;
      matchedText = match[0].trim();
      matchedLine = lines[lineIdx] ?? "";
      lineNumber = lineIdx + 1;
    }

    const reason = passed
      ? tok.negated
        ? `Passed: ${label} not present.`
        : matchedLine
          ? `Matched ${label} on "${matchedLine}".`
          : `Matched ${label}.`
      : tok.negated
        ? matchedLine
          ? `Excluded by ${label}: matched "${matchedLine}".`
          : `Excluded by ${label}.`
        : `Missing required filter: ${label}.`;

    const outcome: WaystoneClauseOutcome = {
      section,
      key,
      label,
      text: tok.rawText,
      pattern: tok.pattern,
      negated: tok.negated,
      passed,
      matchedText,
      matchedLine,
      lineNumber,
      reason,
    };
    if (!passed) failures.push(outcome);
    outcomes.push(outcome);
  }

  const firstFailure = failures[0] ?? null;
  return {
    status: firstFailure ? "excluded" : "match",
    query,
    summary: firstFailure ? firstFailure.reason : `Matched all ${outcomes.length} search clauses.`,
    error: null,
    firstFailure,
    failures,
    clauses: outcomes,
  };
}

export function evaluateWaystoneTooltipLocal(
  catalog: WaystoneCatalog,
  selection: WaystoneRegexSelectionInput,
  tooltipRaw: string,
  gameLanguage?: string | null,
): WaystoneTestResult {
  const compiled = compileWaystoneRegexLocal(catalog, selection, gameLanguage);
  if (compiled.errors.length > 0) {
    return {
      status: "invalid",
      query: "",
      summary: "Fix invalid filter fields before testing.",
      error: compiled.errors[0].message,
      firstFailure: null,
      failures: [],
      clauses: [],
    };
  }
  if (compiled.exceedsLimit || compiled.exceedsUtf16Limit) {
    return {
      status: "invalid",
      query: compiled.regex,
      summary: "Search exceeds PoE 2's 250-character limit.",
      error:
        compiled.warning ??
        `Search exceeds PoE 2's ${compiled.maxChars} character limit.`,
      firstFailure: null,
      failures: [],
      clauses: [],
    };
  }

  const normalized = normalizeWaystoneTooltipTs(tooltipRaw);
  if (!normalized.ok) {
    return {
      status: "invalid",
      query: compiled.regex,
      summary: normalized.error,
      error: normalized.error,
      firstFailure: null,
      failures: [],
      clauses: [],
    };
  }

  if (!compiled.regex) {
    return {
      status: "match",
      query: "",
      summary: "No filters — matches every Waystone.",
      error: null,
      firstFailure: null,
      failures: [],
      clauses: [],
    };
  }

  return evaluateRawStashQueryAgainstNormalizedTs(
    compiled.regex,
    compiled.clauses,
    normalized.text,
  );
}
