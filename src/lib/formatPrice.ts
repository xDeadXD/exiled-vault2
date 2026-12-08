import type { CoreCurrencyCode, CurrencyDenominator, EconomyItemRow } from "@/types/app";

/**
 * Formats compact numbers matching `02_economy.png` (`7.83K`, `2.85K`, `12.6`, `3.34`, `145K`, `83`).
 */
export function formatCompactNumber(value: number): string {
  if (!Number.isFinite(value)) return "—";
  const abs = Math.abs(value);
  const sign = value < 0 ? "-" : "";

  if (abs >= 1_000_000) {
    return `${sign}${formatThreeSig(abs / 1_000_000)}M`;
  }
  if (abs >= 1_000) {
    return `${sign}${formatThreeSig(abs / 1_000)}K`;
  }
  if (abs >= 100) {
    return `${sign}${Math.round(abs)}`;
  }
  if (abs >= 10) {
    return `${sign}${trimZeros(abs.toFixed(1))}`;
  }
  if (abs >= 1) {
    return `${sign}${trimZeros(abs.toFixed(2))}`;
  }
  if (abs >= 0.01) {
    return `${sign}${trimZeros(abs.toFixed(2))}`;
  }
  return `${sign}${trimZeros(abs.toFixed(3))}`;
}

/**
 * Formats numbers on Home Market Watch cards matching `01_home.png` (`7,830`, `392`, `1,050`, `23`).
 */
export function formatHomeAmount(value: number): string {
  if (!Number.isFinite(value)) return "—";
  const abs = Math.abs(value);
  const sign = value < 0 ? "-" : "";

  if (abs >= 100) {
    return `${sign}${Math.round(abs).toLocaleString("en-US")}`;
  }
  if (abs >= 10) {
    return `${sign}${trimZeros(abs.toFixed(1))}`;
  }
  return `${sign}${trimZeros(abs.toFixed(2))}`;
}

/**
 * Formats signed absolute currency deltas on Home Market Watch cards (`+249`, `+2.02`, `-73.2`).
 */
export function formatSignedDelta(value: number): string {
  if (!Number.isFinite(value) || Math.abs(value) < 0.005) return "0";
  const prefix = value > 0 ? "+" : "-";
  const abs = Math.abs(value);
  if (abs >= 100) {
    return `${prefix}${Math.round(abs).toLocaleString("en-US")}`;
  }
  if (abs >= 10) {
    return `${prefix}${trimZeros(abs.toFixed(1))}`;
  }
  return `${prefix}${trimZeros(abs.toFixed(2))}`;
}

/**
 * Formats 7-day percentage change matching `02_economy.png` (`+21.6%`, `+128%`, `+3.58%`, `-6.46%`).
 */
export function formatPercentDelta(pct: number): string {
  if (!Number.isFinite(pct)) return "—";
  const sign = pct > 0 ? "+" : pct < 0 ? "-" : "";
  const abs = Math.abs(pct);
  if (abs >= 100) return `${sign}${Math.round(abs)}%`;
  if (abs >= 10) return `${sign}${trimZeros(abs.toFixed(1))}%`;
  return `${sign}${trimZeros(abs.toFixed(2))}%`;
}

export function formatVolume24h(vol: number): string {
  if (!Number.isFinite(vol) || vol <= 0) return "—";
  if (vol < 1) return "<1";
  return formatCompactNumber(vol);
}

export function formatSyncTimestamp(epochSecs: number): string {
  if (!epochSecs || epochSecs <= 0) return "Not synced";
  const date = new Date(epochSecs * 1000);
  return date.toLocaleString("en-US", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export interface FormattedRowPrice {
  mode: "forward" | "reverse";
  text: string;
  currency: CoreCurrencyCode;
  numericValue: number;
}

export function getPriceInCurrency(
  row: EconomyItemRow,
  currency: CoreCurrencyCode,
): number | null {
  switch (currency) {
    case "divine":
      return row.priceDivine;
    case "exalt":
      return row.priceExalt;
    case "chaos":
      return row.priceChaos;
    case "annul":
      return row.priceAnnul;
  }
}

export function getDeltaInCurrency(
  row: EconomyItemRow,
  currency: CoreCurrencyCode,
): number | null {
  switch (currency) {
    case "divine":
      return row.deltaDivine7d;
    case "exalt":
      return row.deltaExalt7d;
    case "chaos":
      return row.deltaChaos7d;
    case "annul":
      return row.deltaAnnul7d;
  }
}

function asCoreCurrency(raw: string): CoreCurrencyCode {
  if (raw === "exalt" || raw === "chaos" || raw === "annul" || raw === "divine") {
    return raw;
  }
  return "divine";
}

/**
 * Resolves the forward (`7.83K [Div]`) or reverse (`1.84 ↔ 1 [Div]`) price display
 * for an Economy table row given the active denominator toggle.
 */
export function resolveEconomyRowPrice(
  row: EconomyItemRow,
  denominator: CurrencyDenominator,
): FormattedRowPrice {
  const chosen: CoreCurrencyCode =
    denominator === "all" ? asCoreCurrency(row.defaultDisplayCurrency) : denominator;

  const rawVal = getPriceInCurrency(row, chosen);
  const effectiveCurrency: CoreCurrencyCode =
    rawVal !== null && rawVal > 0 ? chosen : "divine";
  const val = rawVal !== null && rawVal > 0 ? rawVal : row.priceDivine;

  if (val >= 0.995) {
    return {
      mode: "forward",
      text: formatCompactNumber(val),
      currency: effectiveCurrency,
      numericValue: val,
    };
  }

  const inverse = val > 0 ? 1 / val : 0;
  return {
    mode: "reverse",
    text: formatCompactNumber(inverse),
    currency: effectiveCurrency,
    numericValue: val,
  };
}

/**
 * Resolves the price & 7d signed delta currency for Home Screen Market Watch cards (`01_home.png`).
 * Uses Divine when item >= 1 Divine (except Divine Orb itself, which shows Exalts!), else Exalts.
 */
export function resolveHomeCardDisplay(row: EconomyItemRow): {
  currency: CoreCurrencyCode;
  priceText: string;
  deltaText: string;
  deltaValue: number;
} {
  let currency: CoreCurrencyCode;
  if (row.id === "divine") {
    currency = row.priceExalt ? "exalt" : "chaos";
  } else if (row.priceDivine >= 1.0) {
    currency = "divine";
  } else if (row.priceExalt !== null && row.priceExalt > 0) {
    currency = "exalt";
  } else {
    currency = "divine";
  }

  const price = getPriceInCurrency(row, currency) ?? row.priceDivine;
  const delta = getDeltaInCurrency(row, currency) ?? row.deltaDivine7d;

  return {
    currency,
    priceText: formatHomeAmount(price),
    deltaText: formatSignedDelta(delta),
    deltaValue: delta,
  };
}

function formatThreeSig(n: number): string {
  if (n >= 100) return `${Math.round(n)}`;
  if (n >= 10) return trimZeros(n.toFixed(1));
  return trimZeros(n.toFixed(2));
}

function trimZeros(str: string): string {
  return str.replace(/(\.\d*?[1-9])0+$/, "$1").replace(/\.0+$/, "");
}
