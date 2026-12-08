import { ExternalLink, Search, TrendingDown, TrendingUp } from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import type { ParsedPoe2Item, QuickValuation } from "@/types/app";

interface CurrencyExchangeCardProps {
  item: ParsedPoe2Item;
  valuation: QuickValuation;
  searchingTrade: boolean;
  onSearchTradeAnyway: () => void;
  onOpenTradeSite?: () => void;
}

function formatRatio(val: number): string {
  if (!Number.isFinite(val) || val <= 0) return "—";
  if (val >= 100) return val.toFixed(0);
  if (val >= 10) return val.toFixed(1);
  if (val >= 1) return val.toFixed(2);
  if (val >= 0.01) return val.toFixed(3);
  return val.toFixed(4);
}

function formatUpdatedAge(fetchedAt?: number | null): string {
  if (!fetchedAt) return "Live cache";
  const diffSec = Math.max(0, Math.floor(Date.now() / 1000) - fetchedAt);
  if (diffSec < 60) return "Updated just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `Updated ${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  return `Updated ${hrs}h ago`;
}

function SparklineSvg({ points, positive }: { points: number[]; positive: boolean }) {
  if (!points || points.length < 2) {
    return (
      <div className="flex h-[34px] w-[112px] items-center justify-center rounded-[2px] border border-[#24201A] bg-[#110F0D] text-[10px] text-[#6E655A]">
        7d trend
      </div>
    );
  }
  const w = 112;
  const h = 34;
  const pad = 3;
  const min = Math.min(...points);
  const max = Math.max(...points);
  const span = max - min || 1;
  const coords = points.map((v, i) => {
    const x = pad + (i / (points.length - 1)) * (w - pad * 2);
    const y = h - pad - ((v - min) / span) * (h - pad * 2);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const stroke = positive ? "#74DF84" : "#E05A5A";
  const fillId = positive ? "ev-spark-up" : "ev-spark-dn";
  const areaPoints = `${pad},${h - pad} ${coords.join(" ")} ${w - pad},${h - pad}`;

  return (
    <svg
      width={w}
      height={h}
      viewBox={`0 0 ${w} ${h}`}
      className="shrink-0 overflow-visible rounded-[2px] border border-[#24201A] bg-[#110F0D]"
    >
      <defs>
        <linearGradient id={fillId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={stroke} stopOpacity="0.28" />
          <stop offset="100%" stopColor={stroke} stopOpacity="0.02" />
        </linearGradient>
      </defs>
      <polygon points={areaPoints} fill={`url(#${fillId})`} />
      <polyline
        fill="none"
        stroke={stroke}
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
        points={coords.join(" ")}
      />
    </svg>
  );
}

/**
 * Dedicated compact `poe.ninja` Currency Exchange Card rendered immediately (<10ms)
 * for all 14 exchangeable PoE 2 categories without auto-querying `/api/trade2/search`.
 */
export function CurrencyExchangeCard({
  item,
  valuation,
  searchingTrade,
  onSearchTradeAnyway,
  onOpenTradeSite,
}: CurrencyExchangeCardProps) {
  const stackSize = Math.max(1, valuation.stackSize ?? item.stackSize ?? 1);
  const isDivine = item.name.toLowerCase() === "divine orb";
  const isExalt = item.name.toLowerCase() === "exalted orb";
  const change7d = valuation.change7dPercent ?? 0;
  const isUp = change7d >= 0;

  const inversePerDivine =
    valuation.unitDivine > 0 ? 1 / valuation.unitDivine : null;
  const inversePerExalt =
    valuation.unitExalt > 0 && valuation.unitExalt < 1 ? 1 / valuation.unitExalt : null;

  return (
    <div className="flex flex-col gap-2.5 px-3 py-2.5">
      {/* Header Badge + Category + Updated Age */}
      <div className="flex items-center justify-between gap-2 text-[11px]">
        <div className="flex items-center gap-2">
          {valuation.iconUrl && (
            <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[3px] border border-[#3E352A] bg-[#12100E]">
              <AssetImage
                src={valuation.iconUrl}
                alt={item.name}
                width={22}
                height={22}
                className="h-[22px] w-[22px] object-contain"
              />
            </div>
          )}
          <div className="flex flex-col">
            <span className="text-[11px] font-semibold tracking-wide text-[#DFC38E]">
              Currency Exchange · {valuation.category || "Exchange"}
            </span>
            <span className="text-[10px] text-[#857C6E]">
              Instant poe.ninja rate · {formatUpdatedAge(valuation.fetchedAt)}
            </span>
          </div>
        </div>

        <span
          className={`inline-flex items-center gap-0.5 rounded-[2px] border px-1.5 py-0.5 text-[10.5px] font-semibold tabular-nums ${
            isUp
              ? "border-[#284D31] bg-[#16291B] text-[#74DF84]"
              : "border-[#5B2525] bg-[#281313] text-[#E05A5A]"
          }`}
        >
          {isUp ? (
            <TrendingUp className="h-3 w-3" />
          ) : (
            <TrendingDown className="h-3 w-3" />
          )}
          <span>
            {isUp ? "+" : ""}
            {change7d.toFixed(1)}%
          </span>
        </span>
      </div>

      {/* Primary Unit Price Grid (Exalt + Divine Forward & Reverse Ratios) */}
      <div className="grid grid-cols-2 gap-2">
        <div className="flex flex-col justify-between rounded-[3px] border border-[#342C22] bg-[#181512] px-2.5 py-2">
          <span className="text-[9.5px] font-medium tracking-wider text-[#857C6E] uppercase">
            Unit · Exalted
          </span>
          <div className="mt-1 flex items-center gap-1.5 text-[16px] font-semibold text-[#F4EAD5] tabular-nums">
            <span>{formatRatio(valuation.unitExalt)}</span>
            <CurrencyGlyph kind="exalt" size={16} />
          </div>
          <span className="mt-0.5 text-[10px] text-[#9E9484] tabular-nums">
            {isExalt
              ? "Base currency"
              : inversePerExalt
                ? `${formatRatio(inversePerExalt)}× per 1 Ex`
                : `1× = ${formatRatio(valuation.unitExalt)} Ex`}
          </span>
        </div>

        <div className="flex flex-col justify-between rounded-[3px] border border-[#493C29] bg-[#1B1712] px-2.5 py-2">
          <span className="text-[9.5px] font-medium tracking-wider text-[#A48B62] uppercase">
            Unit · Divine
          </span>
          <div className="mt-1 flex items-center gap-1.5 text-[16px] font-semibold text-[#F6E4B4] tabular-nums">
            <span>{formatRatio(valuation.unitDivine)}</span>
            <CurrencyGlyph kind="divine" size={16} />
          </div>
          <span className="mt-0.5 text-[10px] text-[#9E9484] tabular-nums">
            {isDivine
              ? valuation.exaltPerDivine
                ? `1× Div = ${formatRatio(valuation.exaltPerDivine)} Ex`
                : "1× Divine"
              : inversePerDivine && inversePerDivine > 1.05
                ? `${formatRatio(inversePerDivine)}× per 1 Div`
                : `1× = ${formatRatio(valuation.unitDivine)} Div`}
          </span>
        </div>
      </div>

      {/* Chaos & Annul Equivalents Row */}
      {(valuation.unitChaos || valuation.unitAnnul) && (
        <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#26221C] bg-[#141210] px-2.5 py-1.5 text-[11px] text-[#C5BCB0] tabular-nums">
          <span className="text-[10px] tracking-wider text-[#857C6E] uppercase">Also worth</span>
          <div className="flex items-center gap-3">
            {valuation.unitChaos !== null &&
              valuation.unitChaos !== undefined &&
              valuation.unitChaos > 0 && (
                <span className="inline-flex items-center gap-1">
                  <span className="font-medium text-[#EDE5D5]">
                    {formatRatio(valuation.unitChaos)}
                  </span>
                  <CurrencyGlyph kind="chaos" size={13} />
                </span>
              )}
            {valuation.unitAnnul !== null &&
              valuation.unitAnnul !== undefined &&
              valuation.unitAnnul > 0 && (
                <span className="inline-flex items-center gap-1">
                  <span className="font-medium text-[#EDE5D5]">
                    {formatRatio(valuation.unitAnnul)}
                  </span>
                  <CurrencyGlyph kind="annul" size={13} />
                </span>
              )}
          </div>
        </div>
      )}

      {/* Stack Value Highlight when stackSize > 1 */}
      {stackSize > 1 && (
        <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#2E5236] bg-[#152619] px-2.5 py-2">
          <div className="flex flex-col">
            <span className="text-[10px] font-semibold tracking-wider text-[#74DF84] uppercase">
              Stack Value (×{stackSize.toLocaleString("en-US")})
            </span>
            <span className="text-[10px] text-[#A2CFA9] tabular-nums">
              {stackSize} × {formatRatio(valuation.unitExalt)} Ex
            </span>
          </div>
          <div className="flex items-center gap-3 text-[13.5px] font-semibold text-[#EDE5D5] tabular-nums">
            <span className="inline-flex items-center gap-1">
              <span>{formatCompactNumber(valuation.stackExalt)}</span>
              <CurrencyGlyph kind="exalt" size={14} />
            </span>
            <span className="inline-flex items-center gap-1 text-[#F6E4B4]">
              <span>{formatRatio(valuation.stackDivine)}</span>
              <CurrencyGlyph kind="divine" size={14} />
            </span>
          </div>
        </div>
      )}

      {/* 7-Day Sparkline + 24h Volume */}
      <div className="flex items-center justify-between gap-2 rounded-[3px] border border-[#26221C] bg-[#141210] px-2.5 py-2">
        <div className="flex flex-col gap-0.5 text-[11px]">
          <span className="text-[9.5px] tracking-wider text-[#857C6E] uppercase">
            7-Day Market Trend
          </span>
          <span className="text-[11.5px] font-medium text-[#C5BCB0] tabular-nums">
            {valuation.volume24h && valuation.volume24h > 0
              ? `24h Vol: ${formatCompactNumber(valuation.volume24h)}`
              : "Active poe.ninja market"}
          </span>
        </div>
        <SparklineSvg points={valuation.sparkline7d ?? []} positive={isUp} />
      </div>

      {/* Unobtrusive Secondary Action: Search Trade Site Anyway */}
      <div className="flex items-center justify-between gap-2 pt-0.5">
        <button
          type="button"
          disabled={searchingTrade}
          onClick={onSearchTradeAnyway}
          className="inline-flex items-center gap-1.5 rounded-[3px] border border-[#2E2922] bg-[#181613] px-2.5 py-1 text-[11px] text-[#9E9587] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5] disabled:opacity-50"
        >
          <Search className="h-3 w-3" />
          <span>{searchingTrade ? "Searching Trade..." : "Search Trade Site Anyway"}</span>
        </button>

        {onOpenTradeSite && (
          <button
            type="button"
            onClick={onOpenTradeSite}
            className="inline-flex items-center gap-1 rounded-[3px] px-2 py-1 text-[10.5px] text-[#857C6E] transition-colors hover:text-[#DFC38E]"
          >
            <span>Open Trade</span>
            <ExternalLink className="h-3 w-3" />
          </button>
        )}
      </div>
    </div>
  );
}
