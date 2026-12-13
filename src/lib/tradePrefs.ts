import type { PriceCheckSaleMode } from "@/types/app";

export const TRADE_SALE_MODE_STORAGE_KEY = "exilevault2.trade.sale_mode.v1";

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
