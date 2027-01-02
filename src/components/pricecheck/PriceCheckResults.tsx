import { Fragment, lazy, Suspense, useMemo, useState } from "react";
import { ArrowUp, Check, Coins, Eye, HelpCircle, Loader2, MessageSquare, RefreshCw } from "lucide-react";
import { PoeButton } from "@/components/poe2";
import { PoEItemTooltip } from "@/components/items/PoEItemTooltip";
import { PoEItemSeparator } from "@/components/items/PoEItemSeparator";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { FlatSelect } from "@/components/ui/FlatSelect";
import { globalTrade2SearchOriginForLocale } from "@/lib/clipboardLocales";
import { formatCompactNumber } from "@/lib/formatPrice";
import { copyTextToClipboard, openTradeUrlExternal } from "@/lib/priceCheck";
import { appraiseItem, type ItemAppraisal } from "@/lib/itemAppraisal";
import { estimateFromItem, estimatePrice, type PriceEstimate } from "@/lib/priceEstimate";
import { usePriceCheckStore } from "@/store/usePriceCheckStore";
import type { ParsedPoe2Item, PriceCheckFilterState, PriceCheckListedAge, TradeListingRow } from "@/types/app";

type DisplayCurrencyPref = "auto" | "exalt" | "divine";

function currencySlugToKind(slug: string): CurrencyKind | null {
  const s = slug.trim().toLowerCase();
  if (s === "divine") return "divine";
  if (s === "exalt" || s === "exalted") return "exalt";
  if (s === "chaos") return "chaos";
  if (s === "annul") return "annul";
  if (s === "mirror") return "mirror";
  return null;
}

function formatListedAgeShort(iso: string): string {
  if (!iso) return "—";
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return "—";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return `${diffSec}s ago`;
  const min = Math.floor(diffSec / 60);
  if (min < 60) return `${min}m ago`;
  const hr = Math.floor(min / 60);
  if (hr < 24) return `${hr}h ago`;
  const days = Math.floor(hr / 24);
  if (days < 30) return `${days}d ago`;
  return `${Math.floor(days / 30)}mo ago`;
}

function EstimateStrip({ appraisal, estimate, rate, displayCurr, status, partial, baseOnly }: {
  appraisal: ItemAppraisal | null;
  estimate: PriceEstimate | null;
  rate: number | null;
  displayCurr: DisplayCurrencyPref;
  status: string;
  partial: boolean;
  baseOnly: boolean;
}) {
  const quote = estimate?.kind === "estimate" ? estimate : null;
  if (!quote && !appraisal) {
    return estimate?.kind === "insufficient" ? <div className="poe-estimate poe-estimate-empty">
      <span className="font-poe">{baseOnly ? "Base estimate" : "Estimated value"}{status}</span>
      <span>{estimate.reason}</span>
    </div> : null;
  }

  const canConvert = rate != null && Number.isFinite(rate) && rate > 0;
  const convert = quote?.currency === "exalt" && canConvert &&
    (displayCurr === "divine" || (displayCurr === "auto" && quote.value >= rate));
  const unit = convert ? "divine" : quote?.currency ?? "exalt";
  const format = (amount: number) => {
    const value = convert ? amount / rate : amount;
    return value < 0.001 ? "<0.001" : formatCompactNumber(value);
  };
  const low = quote && format(quote.low);
  const high = quote && format(quote.high);
  const range = low === high ? low : low + "–" + high;
  const basis = quote?.source === "sales" ? quote.sales + " past sales"
    : quote?.source === "unique" ? "Unique price index" : quote?.sellers + " sellers";
  const label = quote ? baseOnly ? "Base estimate" : "Estimated value" : baseOnly ? "Base appraisal" : "Item appraisal";
  return (
    <details className="poe-estimate">
      <summary title="Show the item properties and pricing evidence">
        <span>
          <span className="poe-estimate-label font-poe">
            {label}{quote?.source === "listings" && status}<HelpCircle size={12} aria-hidden />
          </span>
          <span className="poe-estimate-evidence">
            {quote ? <>{basis} · <span data-confidence={quote.confidence}>{quote.confidence} confidence</span></>
              : estimate?.kind === "insufficient" ? estimate.reason : "Based on item properties"}
          </span>
        </span>
        {quote && quote.source !== "unique" &&
          <span className="poe-estimate-range">Typical {range} {unit === "divine" ? "div" : "ex"}</span>}
        {quote ? <span className="poe-estimate-price">
          <span aria-hidden>≈</span> {format(quote.value)}
          <CurrencyGlyph kind={unit} size={18} />
          <span className="sr-only">{unit === "divine" ? "Divine Orbs" : "Exalted Orbs"}</span>
        </span> : <span className="poe-estimate-grade font-poe">{appraisal?.grade}</span>}
      </summary>
      <div className="poe-estimate-explanation">
        {appraisal && <div className="poe-appraisal-factors">
          <strong>{appraisal.grade} · {appraisal.score}/100</strong>
          {appraisal.details.map(detail => <div key={detail}>{detail}</div>)}
        </div>}
        {!quote && <p>Item strength is rated from the gear itself. There isn’t enough reliable price data for a currency estimate.</p>}
        {quote?.source === "sales" && <p>
          Based on {quote.sales} of your sales in this league over the past 21 days.
          {quote.relatedSales > 0 ? ` ${quote.relatedSales} used a different base in the same equipment slot.` : " All used the same base."}
          {quote.learnedFromSales
            ? " Your sale history also shows how much the differences in rolls and item properties affected price."
            : " Prices are adjusted for differences in rolls and item properties."}
        </p>}
        {quote?.source === "unique" && <p>
          The cached price for this unique and base is adjusted for its variable rolls, extra sockets, quality and crafting restrictions.
        </p>}
        {quote?.source === "listings" && <>
          <p>
            {quote.closeMatches} close {quote.closeMatches === 1 ? "match" : "matches"} among {quote.sellers} sellers.
            {" "}This estimate uses asking prices{appraisal ? " adjusted for the differences in your gear" : ""}.
            {quote.adjustedRoll && <> Prices varied consistently with your roll of <strong>{quote.adjustedRoll}</strong>.</>}
          </p>
          <p>
            {partial && "Only the lowest-priced page was sampled. "}
            {quote.duplicates > 0 && `${quote.duplicates} repeat ${quote.duplicates === 1 ? "listing" : "listings"} skipped. `}
            {quote.outliers > 0 && `${quote.outliers} extreme ${quote.outliers === 1 ? "price" : "prices"} excluded. `}
          </p>
        </>}
        {quote && quote.source !== "unique" && <p>The range covers the middle half of the weighted estimates.</p>}
        {quote && canConvert && <p>1 Divine ≈ {formatCompactNumber(rate)} Exalted.</p>}
      </div>
    </details>
  );
}

interface ResultsProps {
  compare?: boolean;
  league: string;
  parsedItem: ParsedPoe2Item;
  filters: PriceCheckFilterState;
  currencyIconBySlug: Map<string, string>;
  canToggleBaseVsCat: boolean;
  enabledModFilterCount: number;
  handleDropWeakestMod: () => void;
  handleOpenCurrentTradeUrl: () => void;
  showCancelButton: boolean;
  onExchange?: () => void;
}

const UpgradeComparison = lazy(() => import("@/components/build/ComparisonHost"));

export function PriceCheckResults({ compare, league, parsedItem, filters, currencyIconBySlug, canToggleBaseVsCat,
  enabledModFilterCount, handleDropWeakestMod, handleOpenCurrentTradeUrl, showCancelButton, onExchange }: ResultsProps) {
  const { runSearch, cancelSearch, updateFiltersAndSearch, relaxAllFilters } = usePriceCheckStore.getState();
  const searching = usePriceCheckStore(s => s.searching);
  const result = usePriceCheckStore(s => s.result);
  const blocked = usePriceCheckStore(s => s.pendingDrafts.size > 0 || !!s.localeWarning);
  const limited = usePriceCheckStore(s => s.rateLimitUntilMs !== null);
  const stale = usePriceCheckStore(s => s.dirtyFilters || !!s.rateLimitUntilMs || !!s.error) || blocked;
  const [displayCurr, setDisplayCurr] = useState<DisplayCurrencyPref>("auto");
  const [copiedListingId, setCopiedListingId] = useState<string | null>(null);
  const signal = usePriceCheckStore(s => s.couldValue);
  const context = usePriceCheckStore(s => s.appraisal?.league === league ? s.appraisal : null);
  const quick = usePriceCheckStore(s => s.quickValuation);
  const locale = usePriceCheckStore(s => s.resultLocale ?? s.sourceLocale ?? "en");
  const craftingBase = usePriceCheckStore(s => s.activePreset === "crafting_base");
  const sourceHost = globalTrade2SearchOriginForLocale(locale ?? "en")?.replace(/^https:\/\/(?:www\.)?/, "");
  const appraisal = useMemo(() => appraiseItem(parsedItem, signal, craftingBase), [parsedItem, signal, craftingBase]);
  const independent = useMemo(() => appraisal && context
    ? estimateFromItem(parsedItem, appraisal, signal, locale, quick, context) : null,
    [parsedItem, appraisal, context, signal, locale, quick]);
  const estimate = useMemo(() => independent ?? (
    result?.listings.length && (!result.league || result.league === league) && Boolean(result.craftingBase) === craftingBase
      ? estimatePrice(parsedItem, result, signal, locale, appraisal) : null
  ), [parsedItem, result, league, signal, locale, appraisal, independent, craftingBase]);
  const strip = <EstimateStrip appraisal={appraisal} estimate={estimate} displayCurr={displayCurr}
    baseOnly={appraisal?.baseOnly ?? craftingBase}
    rate={(independent ? context?.rate : result?.stats.divineToExalt) ?? null}
    partial={!!result && result.totalMatches > result.fetchedCount}
    status={stale ? " · Previous" : searching ? " · Updating…" : ""} />;
  if (!result && !searching) return strip;

  const openResults = () => {
    if (!result?.tradeUrl) return handleOpenCurrentTradeUrl();
    void openTradeUrlExternal(result.tradeUrl).catch(() => {
      usePriceCheckStore.setState({ error: "Could not open the trade results." });
    });
  };

  const handleCopyWhisper = (row: TradeListingRow) => {
    if (!row.whisper) return;
    void copyTextToClipboard(row.whisper).then(() => {
      setCopiedListingId(row.id);
      setTimeout(() => {
        setCopiedListingId((cur) => (cur === row.id ? null : cur));
      }, 1500);
    });
  };
  return <>
    <PoEItemSeparator item={{ ...parsedItem, state: parsedItem }} />
    {strip}
    <div className="poe-results-source">
      <span title="Listings fetched / total matches">
        {result ? result.fetchedCount + " / " + result.totalMatches.toLocaleString("en-US") : "Searching…"}
      </span>
      <button type="button" disabled={blocked || !result} onClick={openResults}
        title="Open these results on the official trade site">
        Results from <span>{sourceHost ? sourceHost + "/trade2" : "Trade"}</span>
      </button>
      <button type="button" className="poe-refresh-results" aria-label="Refresh trade results"
        title="Refresh trade results" disabled={blocked || searching || limited}
        onClick={() => void runSearch(league)}>
        <RefreshCw size={14} className={searching ? "animate-spin" : ""} aria-hidden />
      </button>
    </div>
    <div className="poe-results-tools">
      <FlatSelect compact
        ariaLabel="Display currency"
        value={displayCurr}
        onChange={(val) => setDisplayCurr(val as DisplayCurrencyPref)}
        options={[
          { value: "auto", label: "Auto Currency" },
          { value: "exalt", label: "Exalted Orb" },
          { value: "divine", label: "Divine Orb" },
        ]}
      />
      <FlatSelect compact
        ariaLabel="Listed age"
        value={filters.listedAge ?? ""}
        onChange={(val) =>
          void updateFiltersAndSearch(league, {
            listedAge: (val || null) as PriceCheckListedAge | null,
          })
        }
        options={[
          { value: "", label: "Any Time" },
          { value: "1hour", label: "Last Hour" },
          { value: "1day", label: "Last Day" },
          { value: "1week", label: "7 Days" },
        ]}
      />
      {onExchange && <PoeButton size="xs" onClick={onExchange}>Exchange</PoeButton>}
      {showCancelButton && <PoeButton size="xs" onClick={cancelSearch}>Cancel</PoeButton>}
      {!searching && !limited && stale && <PoeButton size="xs" disabled={blocked} onClick={() => void runSearch(league)}>Search</PoeButton>}
    </div>
    <div className="poe-listing-dock">
      <div className="poe-listing-grid poe-market-strip">
        <span aria-hidden="true" />
        <span className="inline-flex items-center gap-0.5 text-[#EDE5D5]">
          <ArrowUp className="h-3 w-3 shrink-0 text-[#B8B0A2]" />
          <span>Price</span>
        </span>
        <span className="text-center">iLvl</span>
        <span className="text-center">Q%</span>
        <span>Account</span>
        <span className="text-right">Listed</span>
      </div>

      <div className="poe-listings">
        {searching && !result ? (
          <div className="flex items-center justify-center gap-2.5 py-8 text-[11.5px] text-[#857C6E]">
            <Loader2 className="h-3.5 w-3.5 animate-spin text-[#C2A677]" />
            <span>Searching…</span>
          </div>
        ) : result && result.listings.length === 0 ? (
          <div className="flex flex-col items-center justify-center gap-2 px-4 py-5 text-center text-[11.5px] text-[#857C6E]">
            <span>No matching listings for the current filters.</span>
            <div className="flex flex-wrap items-center justify-center gap-1.5">
              <PoeButton
                size="xs"
                variant="bronze"
                onClick={() => {
                  relaxAllFilters(0.15, null);
                  void runSearch(league);
                }}
              >
                Relax -15%
              </PoeButton>
              {canToggleBaseVsCat && filters.matchBaseType && (
                <PoeButton
                  size="xs"
                  onClick={() =>
                    void updateFiltersAndSearch(league, { matchBaseType: false })
                  }
                >
                  Switch to {parsedItem.itemClass || "Class"}
                </PoeButton>
              )}
              {enabledModFilterCount > 0 && (
                <PoeButton
                  size="xs"
                  onClick={handleDropWeakestMod}
                >
                  Drop weakest mod
                </PoeButton>
              )}
            </div>
          </div>
        ) : (
          (result?.listings ?? []).map((row) => {
            const rawKind = currencySlugToKind(row.priceCurrency);
            const isCopied = copiedListingId === row.id;

            let displayPriceAmt = row.priceAmount;
            let displayKind: CurrencyKind | null = rawKind;
            let displaySlug = row.priceCurrency;
            if (displayCurr === "exalt" && row.valueExalt !== null) {
              displayPriceAmt = row.valueExalt;
              displayKind = "exalt";
              displaySlug = "exalt";
            } else if (displayCurr === "divine" && row.valueDivine !== null) {
              displayPriceAmt = row.valueDivine;
              displayKind = "divine";
              displaySlug = "divine";
            }

            const dynamicIconUrl = !displayKind
              ? (currencyIconBySlug.get(displaySlug.toLowerCase()) ?? null)
              : null;

            return (
              <Fragment key={row.id}>
              <div
                className="poe-listing-grid group"
              >
                <div className="flex items-center justify-center">
                  <PoEItemTooltip
                    name={row.itemName || parsedItem.name}
                    baseType={row.baseType || parsedItem.baseType}
                    rarity={row.rarity || parsedItem.rarity}
                    itemJson={row.itemJson}
                    preferSide="left"
                  >
                    <span
                      tabIndex={0} aria-label="Inspect listed item tooltip"
                      className="flex h-[18px] w-[18px] cursor-help items-center justify-center text-[#8A8276] transition-colors hover:text-[#EDE5D5]"
                    >
                      <Eye className="h-3.5 w-3.5" />
                    </span>
                  </PoEItemTooltip>
                </div>

                <div
                  title={
                    row.valueExalt !== null
                      ? `${row.priceAmount} ${row.priceCurrency} (≈ ${formatCompactNumber(row.valueExalt)} ex)`
                      : `${row.priceAmount} ${row.priceCurrency}`
                  }
                  className="flex items-center gap-1 font-semibold text-[#EDE5D5] tabular-nums"
                >
                  <span>{Number.isFinite(displayPriceAmt) && displayPriceAmt > 0 ? formatCompactNumber(displayPriceAmt) + "×" : "—"}</span>
                  {displayKind ? (
                    <CurrencyGlyph kind={displayKind} size={15} />
                  ) : dynamicIconUrl ? (
                    <AssetImage
                      src={dynamicIconUrl}
                      alt={displaySlug}
                      width={15}
                      height={15}
                      loading="eager"
                      className="inline-block h-[15px] w-[15px] shrink-0 object-contain"
                      fallback={
                        <span className="truncate text-[10px] font-normal text-[#A48B62]">
                          {displaySlug}
                        </span>
                      }
                    />
                  ) : (
                    <span className="truncate text-[10px] font-normal text-[#A48B62]">
                      {displaySlug}
                    </span>
                  )}
                </div>

                <span className="text-center text-[11px] text-[#A8A092] tabular-nums">
                  {row.itemLevel ?? "—"}
                </span>

                <span className="text-center text-[11px] text-[#A8A092] tabular-nums">
                  {row.itemQuality != null ? `${row.itemQuality}%` : "—"}
                </span>

                <div className="flex min-w-0 items-center justify-between gap-1.5">
                  <span
                    title={row.accountName}
                    className="truncate text-[11px] text-[#C8C0B4]"
                  >
                    {row.accountName}
                  </span>

                  {row.whisper ? (
                    <button
                      type="button"
                      onClick={() => handleCopyWhisper(row)}
                      title="Click to copy trade whisper"
                      className={`flex h-[18px] w-[18px] shrink-0 items-center justify-center transition-opacity ${
                        isCopied
                          ? "text-[#74DF84] opacity-100"
                          : "text-[#A89E8E] opacity-40 group-hover:opacity-100 hover:text-[#EDE5D5]"
                      }`}
                    >
                      {isCopied ? (
                        <Check className="h-3 w-3" />
                      ) : (
                        <MessageSquare className="h-3 w-3" />
                      )}
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={blocked} onClick={handleOpenCurrentTradeUrl}
                      title={
                        row.goldFee
                          ? `Instant Buyout (${row.goldFee.toLocaleString("en-US")} Gold fee) — open on trade site`
                          : "Instant Buyout — open on trade site"
                      }
                      className="flex h-[18px] w-[18px] shrink-0 items-center justify-center text-[#C2A46D] opacity-40 transition-opacity group-hover:opacity-100 hover:text-[#EDE5D5]"
                    >
                      <Coins className="h-3 w-3" />
                    </button>
                  )}
                </div>

                <span className="text-right text-[10px] text-[#8A8276] tabular-nums">
                  {formatListedAgeShort(row.indexedAt)}
                </span>
              </div>
              {compare && !stale && <Suspense fallback={null}>
                <UpgradeComparison key={row.itemJson} listing={row} />
              </Suspense>}
              </Fragment>
            );
          })
        )}
      </div>
    </div>
  </>;
}
