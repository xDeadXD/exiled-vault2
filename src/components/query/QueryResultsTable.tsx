import { Fragment, lazy, Suspense, useMemo, useState } from "react";
import { PoeButton, PoePanel, PoePlate } from "@/components/poe2";
import {
  ArrowDown,
  ArrowUp,
  Check,
  Coins,
  ExternalLink,
  Gem,
  MessageSquare,
  Scale,
} from "lucide-react";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import { copyTextToClipboard, openTradeUrlExternal } from "@/lib/priceCheck";
import type { ComplexQuerySearchResponse, TradeListingRow } from "@/types/app";

interface QueryResultsTableProps {
  compare?: boolean;
  result: ComplexQuerySearchResponse;
  onTriggerAutoRelax?: () => void;
  autoRelaxPct: number;
}

type LocalSortKey = "price" | "score" | "ilvl" | "listed";

function slugToKind(slug: string): CurrencyKind | null {
  const s = slug.trim().toLowerCase();
  if (s === "divine") return "divine";
  if (s === "exalt" || s === "exalted") return "exalt";
  if (s === "chaos") return "chaos";
  if (s === "annul") return "annul";
  if (s === "mirror") return "mirror";
  return null;
}

function formatAge(iso: string): string {
  if (!iso) return "—";
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return "—";
  const secs = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (secs < 60) return `${secs}s`;
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

const UpgradeComparison = lazy(() => import("@/components/build/ComparisonHost"));

export function QueryResultsTable({
  result,
  compare,
  onTriggerAutoRelax,
  autoRelaxPct,
}: QueryResultsTableProps) {
  const [sortKey, setSortKey] = useState<LocalSortKey>(
    result.hasWeightedGroups ? "score" : "price",
  );
  const [sortAsc, setSortAsc] = useState(!result.hasWeightedGroups);
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const showScoreCol =
    result.hasWeightedGroups ||
    result.listings.some((r) => r.weightedScore !== null && r.weightedScore !== undefined);

  const sortedRows = useMemo(() => {
    const arr = [...result.listings];
    arr.sort((a, b) => {
      if (sortKey === "score") {
        const aKnown =
          typeof a.weightedScore === "number" && Number.isFinite(a.weightedScore);
        const bKnown =
          typeof b.weightedScore === "number" && Number.isFinite(b.weightedScore);
        // Always sort unknown/unavailable scores strictly LAST — even below negative scores.
        if (!aKnown && !bKnown) return 0;
        if (!aKnown) return 1;
        if (!bKnown) return -1;
        const diff = (a.weightedScore as number) - (b.weightedScore as number);
        return sortAsc ? diff : -diff;
      }
      let diff = 0;
      if (sortKey === "price") {
        const av = a.valueExalt ?? a.priceAmount * 1000;
        const bv = b.valueExalt ?? b.priceAmount * 1000;
        diff = av - bv;
      } else if (sortKey === "ilvl") {
        diff = (a.itemLevel ?? 0) - (b.itemLevel ?? 0);
      } else {
        diff = (Date.parse(a.indexedAt) || 0) - (Date.parse(b.indexedAt) || 0);
      }
      return sortAsc ? diff : -diff;
    });
    return arr;
  }, [result.listings, sortKey, sortAsc]);

  const toggleSort = (key: LocalSortKey) => {
    if (sortKey === key) {
      setSortAsc((v) => !v);
    } else {
      setSortKey(key);
      setSortAsc(key === "price");
    }
  };

  const handleCopyWhisper = async (row: TradeListingRow) => {
    if (!row.whisper) return;
    try {
      await copyTextToClipboard(row.whisper);
      setCopiedId(row.id);
      setTimeout(() => setCopiedId((cur) => (cur === row.id ? null : cur)), 1600);
    } catch {
      // ignore clipboard error
    }
  };

  const gridCols = showScoreCol
    ? "grid-cols-[1fr_84px_124px_56px_46px_150px_54px_102px]"
    : "grid-cols-[1fr_124px_56px_46px_162px_54px_102px]";

  const renderSortIcon = (k: LocalSortKey) => {
    if (sortKey !== k) return null;
    return sortAsc ? (
      <ArrowUp className="h-3 w-3 text-[#C2A677]" />
    ) : (
      <ArrowDown className="h-3 w-3 text-[#C2A677]" />
    );
  };

  return (
    <PoePanel variant="recessed" className="poe-card flex shrink-0 flex-col overflow-hidden">
      {/* Summary Header Strip */}
      <div className="poe-strip flex flex-wrap items-center justify-between gap-2 px-4 py-2 text-[11.5px]">
        <div className="flex flex-wrap items-center gap-3 tabular-nums">
          <span className="font-semibold text-[#EDE5D5]">
            {result.fetchedCount} / {result.totalMatches.toLocaleString("en-US")} matches
          </span>
          {result.stats.medianExalt !== null && (
            <span className="inline-flex items-center gap-1 text-[#C5BCB0]">
              <span className="text-[#857C6E]">Median:</span>
              {result.stats.medianDivine !== null && result.stats.medianDivine >= 1 ? (
                <>
                  <strong className="text-[#EDE5D5]">
                    {formatCompactNumber(result.stats.medianDivine)}
                  </strong>
                  <CurrencyGlyph kind="divine" size={13} />
                </>
              ) : (
                <>
                  <strong className="text-[#EDE5D5]">
                    {formatCompactNumber(result.stats.medianExalt)}
                  </strong>
                  <CurrencyGlyph kind="exalt" size={13} />
                </>
              )}
            </span>
          )}
          {result.stats.minExalt !== null && result.stats.meanExalt !== null && (
            <span className="text-[#857C6E]">
              Min {formatCompactNumber(result.stats.minExalt)} · Mean{" "}
              {formatCompactNumber(result.stats.meanExalt)} ex
            </span>
          )}
        </div>

        {result.tradeUrl && (
          <PoeButton
            size="xs"
            variant="ghost"
            onClick={() => void openTradeUrlExternal(result.tradeUrl)}
          >
            <span>Open on pathofexile.com/trade2</span>
            <ExternalLink className="h-3 w-3" />
          </PoeButton>
        )}
      </div>

      <div className="poe-query-ledger max-h-[414px] overflow-x-auto">
        <div className={compare ? "min-w-[850px]" : "min-w-[890px]"}>
          <div
            className={`poe-strip sticky top-0 z-10 grid ${gridCols} items-center gap-2 border-b border-[#221E19] bg-[#1A1815] px-4 py-2 text-[10.5px] font-semibold text-[#857C6E] uppercase`}
          >
            <span>Item (Hover for Tooltip)</span>
            {showScoreCol && (
              <button
                type="button"
                onClick={() => toggleSort("score")}
                className="poe-row-action inline-flex items-center justify-end gap-1 hover:text-[#EDE5D5]"
              >
                <span>Weight</span>
                {renderSortIcon("score")}
              </button>
            )}
            <button
              type="button"
              onClick={() => toggleSort("price")}
              className="poe-row-action inline-flex items-center justify-end gap-1 hover:text-[#EDE5D5]"
            >
              <span>Price</span>
              {renderSortIcon("price")}
            </button>
            <button
              type="button"
              onClick={() => toggleSort("ilvl")}
              className="poe-row-action inline-flex items-center justify-center gap-0.5 hover:text-[#EDE5D5]"
            >
              <span>iLvl</span>
              {renderSortIcon("ilvl")}
            </button>
            <span className="text-center">Q%</span>
            <span>Seller</span>
            <button
              type="button"
              onClick={() => toggleSort("listed")}
              className="poe-row-action inline-flex items-center justify-end gap-0.5 hover:text-[#EDE5D5]"
            >
              <span>Age</span>
              {renderSortIcon("listed")}
            </button>
            <span className="text-right">Action</span>
          </div>

          {/* Rows */}
          <div className="divide-y divide-[#221E19]">
            {sortedRows.length === 0 ? (
              <div className="flex flex-col items-center justify-center gap-2 px-6 py-9 text-center">
                <p className="text-[12.5px] font-medium text-[#EDE5D5]">
                  0 listings matched these filters in {result.league}.
                </p>
                <p className="max-w-[440px] text-[11.5px] text-[#857C6E]">
                  Try loosening numeric thresholds with Auto-Relax or removing a restrictive stat row.
                </p>
                {onTriggerAutoRelax && (
                  <PoeButton
                    variant="bronze"
                    onClick={onTriggerAutoRelax}
                    className="mt-1"
                  >
                    Auto-Relax (-{autoRelaxPct}%) &amp; Re-Run
                  </PoeButton>
                )}
              </div>
            ) : (
              sortedRows.map((row) => {
                const kind = slugToKind(row.priceCurrency);
                const isCopied = copiedId === row.id;
                const title = row.itemName || row.baseType || "Listed Item";
                const rarity = row.rarity || "Rare";

                return (
                  <Fragment key={row.id}>
                  <div
                    className={`grid ${gridCols} items-center gap-2 px-4 py-2 text-[12px] transition-colors hover:bg-[#1D1A16]`}
                  >
                    {/* Item + Tooltip */}
                    <div className="min-w-0">
                      <PoEItemTooltip
                        name={title}
                        baseType={row.baseType || ""}
                        rarity={rarity}
                        itemJson={row.itemJson}
                      >
                        <div className="inline-flex max-w-full cursor-default items-center gap-2.5">
                          <div className="poe-inset flex h-[32px] w-[32px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#110F0D]">
                            {row.iconUrl ? (
                              <AssetImage
                                src={row.iconUrl}
                                alt={title}
                                width={24}
                                height={24}
                                className="h-[24px] w-[24px] object-contain"
                                fallback={<Gem className="h-3.5 w-3.5 text-[#6E5D42]" />}
                              />
                            ) : (
                              <Gem className="h-3.5 w-3.5 text-[#6E5D42]" />
                            )}
                          </div>
                          <div className="min-w-0">
                            <div className={`truncate text-[12px] font-medium ${rarityTextClass(rarity)}`}>
                              {title}
                            </div>
                            {row.baseType && row.baseType !== title && (
                              <div className="truncate text-[10.5px] text-[#857C6E]">
                                {row.baseType}
                              </div>
                            )}
                          </div>
                        </div>
                      </PoEItemTooltip>
                    </div>

                    {/* Weighted Sum Score Badge */}
                    {showScoreCol && (
                      <div className="flex justify-end tabular-nums">
                        {typeof row.weightedScore === "number" &&
                        Number.isFinite(row.weightedScore) ? (
                          <PoePlate
                            tone="gold"
                            title={
                              row.weightedGroupScores?.[0]?.hasStackedOverlap &&
                              row.weightedScoreSource === "server_sum"
                                ? "Server Weighted Sum (stacked overlapping explicit + subtype weights — not plain item total)"
                                : row.weightedScoreSource === "server_sum"
                                  ? "Official PoE 2 Trade weighted sum"
                                  : "Locally computed weighted sum"
                            }
                          >
                            <Scale className="h-2.5 w-2.5 text-[#C2A677]" />
                            {formatCompactNumber(row.weightedScore)}
                          </PoePlate>
                        ) : (
                          <span
                            title="Weighted score unavailable for this listing"
                            className="text-[11px] text-[#6E665A]"
                          >
                            —
                          </span>
                        )}
                      </div>
                    )}

                    {/* Price */}
                    <div className="flex flex-col items-end tabular-nums">
                      <span className="inline-flex items-center gap-1 font-semibold text-[#EDE5D5]">
                        {formatCompactNumber(row.priceAmount)}
                        {kind ? (
                          <CurrencyGlyph kind={kind} size={14} />
                        ) : (
                          <span className="text-[10.5px] font-normal text-[#A48B62]">
                            {row.priceCurrency}
                          </span>
                        )}
                      </span>
                      {row.valueExalt !== null &&
                        row.priceCurrency !== "exalted" &&
                        row.priceCurrency !== "exalt" && (
                          <span className="text-[10px] text-[#857C6E]">
                            ≈ {formatCompactNumber(row.valueExalt)} ex
                          </span>
                        )}
                    </div>

                    {/* iLvl */}
                    <span className="text-center text-[11.5px] text-[#C5BCB0] tabular-nums">
                      {row.itemLevel ?? "—"}
                    </span>

                    {/* Quality */}
                    <span className="text-center text-[11.5px] text-[#857C6E] tabular-nums">
                      {row.itemQuality !== null ? `${row.itemQuality}%` : "—"}
                    </span>

                    {/* Seller + Buyout Badge */}
                    <div className="flex min-w-0 items-center gap-1.5">
                      <span
                        title={row.accountName}
                        className="truncate text-[11.5px] text-[#C5BCB0]"
                      >
                        {row.accountName}
                      </span>
                      {row.isMerchant && (
                        <PoePlate
                          tone="gold"
                          title={
                            row.goldFee
                              ? `Merchant Instant Buyout (${row.goldFee.toLocaleString("en-US")} Gold fee)`
                              : "Merchant Instant Buyout"
                          }
                          className="shrink-0"
                        >
                          Merchant
                        </PoePlate>
                      )}
                    </div>

                    {/* Age */}
                    <span className="text-right text-[11px] text-[#857C6E] tabular-nums">
                      {formatAge(row.indexedAt)}
                    </span>

                    {/* Action (1-click ToS-safe Copy Whisper or Open Trade) */}
                    <div className="flex justify-end">
                      {row.whisper ? (
                        <PoeButton
                          size="xs"
                          variant={isCopied ? "gold" : "iron"}
                          onClick={() => void handleCopyWhisper(row)}
                          title="Copy trade whisper to clipboard (1 client action)"
                          className="h-[26px]"
                        >
                          {isCopied ? (
                            <>
                              <Check className="h-3 w-3" />
                              <span>Copied</span>
                            </>
                          ) : (
                            <>
                              <MessageSquare className="h-3 w-3 text-[#C2A677]" />
                              <span>Whisper</span>
                            </>
                          )}
                        </PoeButton>
                      ) : (
                        <PoeButton
                          variant="bronze"
                          onClick={() =>
                            result.tradeUrl && void openTradeUrlExternal(result.tradeUrl)
                          }
                          title="Merchant Instant Buyout — open listing on pathofexile.com/trade2"
                          className="h-[26px]"
                        >
                          <Coins className="h-3 w-3" />
                          <span>Buyout</span>
                        </PoeButton>
                      )}
                    </div>
                  </div>
                  {compare && <Suspense fallback={null}>
                    <UpgradeComparison key={row.itemJson} listing={row} />
                  </Suspense>}
                  </Fragment>
                );
              })
            )}
          </div>
        </div>
      </div>
    </PoePanel>
  );
}
