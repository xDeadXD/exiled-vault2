export type RollBounds = { min: number | null; max: number | null };
export type RollPolicy = {
  domain: "signed" | "negated" | "nonnegative";
  integer?: boolean;
  floor?: number;
  ceiling?: number;
  decimalComma?: boolean;
};
export type RollResult =
  | { kind: "valid"; bounds: RollBounds }
  | { kind: "incomplete" }
  | { kind: "invalid"; reason: string };

const digits = String.raw`\d+(?:\.\d+)?`;
const maxOnly = new RegExp(`^--[ \\t]*(-?` + digits + ")$");
const signedRange = new RegExp(`^(-?` + digits + ")[ \\t]*--[ \\t]*(-?" + digits + ")$");
const range = new RegExp("^(" + digits + ")[ \\t]*-[ \\t]*(" + digits + ")$");
const scalar = new RegExp("^-?" + digits + "$");

function plain(n: number) {
  const [mantissa, exponent] = String(n).split("e");
  if (!exponent) return mantissa;
  const sign = n < 0 ? "-" : "";
  const s = mantissa.replace(/[-.]/g, "");
  const pos = Number(exponent) + 1;
  if (pos <= 0) return sign + "0." + "0".repeat(-pos) + s;
  return sign + (pos >= s.length ? s.padEnd(pos, "0") : s.slice(0, pos) + "." + s.slice(pos));
}

function normalized(s: string) {
  return s.replace(/^-/, "").replace(/^0+(?=\d)/, "").replace(/(\.\d*?)0+$/, "$1").replace(/\.$/, "");
}

export function parseInlineRoll(raw: string, policy: RollPolicy): RollResult {
  const invalid = (reason: string): RollResult => ({ kind: "invalid", reason });
  if (/[\r\n]/.test(raw) || raw.length > 128) return invalid("Enter one number or range");
  let text = raw.trim().replaceAll("−", "-");
  if (policy.decimalComma) text = text.replaceAll(",", ".");
  let lo: string | undefined, hi: string | undefined;
  const maximum = maxOnly.exec(text);
  const pair = signedRange.exec(text) ?? range.exec(text);
  if (maximum) hi = maximum[1];
  else if (pair) [, lo, hi] = pair;
  else if (scalar.test(text)) {
    if (policy.domain === "negated") hi = "-" + text.replace(/^-/, "");
    else if (text.startsWith("-") && policy.domain === "nonnegative") hi = text.slice(1);
    else lo = text;
  } else if (/^[\d. \t-]*$/.test(text) && (!text || /[-.]$/.test(text))) {
    return { kind: "incomplete" };
  } else return invalid("Enter one number or range");

  const floor = policy.floor ?? (policy.domain === "nonnegative" ? 0 : -Infinity);
  for (const token of [lo, hi]) {
    if (token === undefined) continue;
    const n = Number(token);
    if (!Number.isFinite(n) || Math.abs(n) > Number.MAX_SAFE_INTEGER ||
        normalized(token) !== normalized(plain(n))) return invalid("Number is too precise");
    if (policy.integer && !Number.isInteger(n)) return invalid("Use whole numbers");
    if (n < floor || n > (policy.ceiling ?? Infinity)) return invalid("Outside the allowed range");
  }
  const min = lo === undefined ? null : Number(lo) || 0;
  const max = hi === undefined ? null : Number(hi) || 0;
  if (min !== null && max !== null && min > max) return invalid("Minimum exceeds maximum");
  return { kind: "valid", bounds: { min, max } };
}

export function formatInlineRoll({ min, max }: RollBounds, policy: RollPolicy): string {
  const format = (n: number) => policy.decimalComma ? plain(n).replace(".", ",") : plain(n);
  if (max === null) return min === null ? "" : format(min);
  if (min !== null) return format(min) + (min < 0 || max < 0 ? " -- " : "-") + format(max);
  if (policy.domain === "negated" && max <= 0) return format(-max);
  return (max < 0 ? "-- " : "--") + format(max);
}
