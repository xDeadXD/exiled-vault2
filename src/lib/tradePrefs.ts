import type { PriceCheckSaleMode } from "@/types/app";

export const TRADE_SALE_MODE_STORAGE_KEY = "exilevault2.trade.sale_mode.v1";
export const TRADE_BROAD_PERCENT_STORAGE_KEY = "exilevault2.trade.broad_percent.v1";
export const DEFAULT_BROAD_PERCENT = 5;
export const BROAD_PERCENT_OPTIONS = [1, 2, 3, 5, 8, 10, 15, 20, 25, 30] as const;

export function normalizeBroadPercent(
  value: unknown,
  fallback: number = DEFAULT_BROAD_PERCENT,
): number {
  const n = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(50, Math.max(1, Math.round(n)));
}

export function loadSavedBroadPercent(): number {
  if (typeof window === "undefined") return DEFAULT_BROAD_PERCENT;
  try {
    const raw = window.localStorage.getItem(TRADE_BROAD_PERCENT_STORAGE_KEY);
    if (raw === null || raw.trim() === "") return DEFAULT_BROAD_PERCENT;
    return normalizeBroadPercent(raw, DEFAULT_BROAD_PERCENT);
  } catch {
    return DEFAULT_BROAD_PERCENT;
  }
}

export function saveBroadPercent(percent: number): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(
      TRADE_BROAD_PERCENT_STORAGE_KEY,
      String(normalizeBroadPercent(percent)),
    );
  } catch {
    // ignore storage quota/privacy errors
  }
}

export function subscribeBroadPercentStorage(
  onChange: (percent: number) => void,
): () => void {
  if (typeof window === "undefined") return () => {};
  const handler = (ev: StorageEvent) => {
    if (ev.key !== TRADE_BROAD_PERCENT_STORAGE_KEY) return;
    onChange(normalizeBroadPercent(ev.newValue, DEFAULT_BROAD_PERCENT));
  };
  window.addEventListener("storage", handler);
  return () => window.removeEventListener("storage", handler);
}

const VALID_SALE_MODES: ReadonlySet<string> = new Set<PriceCheckSaleMode>([
  "available",
  "securable",
  "onlineleague",
  "any",
]);

export function isValidSaleMode(value: unknown): value is PriceCheckSaleMode {
  return typeof value === "string" && VALID_SALE_MODES.has(value);
}

export function normalizeSaleMode(
  value: unknown,
  fallback: PriceCheckSaleMode = "available",
): PriceCheckSaleMode {
  return isValidSaleMode(value) ? value : fallback;
}

export function loadSavedSaleMode(): PriceCheckSaleMode {
  if (typeof window === "undefined") return "available";
  try {
    const raw = window.localStorage.getItem(TRADE_SALE_MODE_STORAGE_KEY);
    return normalizeSaleMode(raw, "available");
  } catch {
    return "available";
  }
}

export function saveSaleMode(mode: PriceCheckSaleMode): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(TRADE_SALE_MODE_STORAGE_KEY, normalizeSaleMode(mode));
  } catch {
    // ignore storage quota/privacy errors
  }
}

export function subscribeSaleModeStorage(
  onChange: (mode: PriceCheckSaleMode) => void,
): () => void {
  if (typeof window === "undefined") return () => {};
  const handler = (ev: StorageEvent) => {
    if (ev.key !== TRADE_SALE_MODE_STORAGE_KEY) return;
    onChange(normalizeSaleMode(ev.newValue, "available"));
  };
  window.addEventListener("storage", handler);
  return () => window.removeEventListener("storage", handler);
}
