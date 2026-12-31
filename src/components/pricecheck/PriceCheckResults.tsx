import { Fragment, lazy, Suspense, useMemo, useState } from "react";
import { ArrowUp, Check, Coins, Eye, HelpCircle, Loader2, MessageSquare } from "lucide-react";
import { PoeButton } from "@/components/poe2";
import { PoEItemTooltip } from "@/components/items/PoEItemTooltip";
import { PoEItemSeparator } from "@/components/items/PoEItemSeparator";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { FlatSelect } from "@/components/ui/FlatSelect";
import { formatCompactNumber } from "@/lib/formatPrice";
import { copyTextToClipboard } from "@/lib/priceCheck";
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

function computeReliability(
  pricedCount: number,
  medianEx: number | null,
  p25Ex: number | null,
  p75Ex: number | null,
): { label: "High" | "Moderate" | "Low" | "Insufficient"; colorClass: string } {
  if (pricedCount <= 0 || !medianEx || medianEx <= 0) {
    return { label: "Insufficient", colorClass: "text-[#857C6E]" };
  }
  const spreadRatio =
    p25Ex !== null && p75Ex !== null ? Math.max(0, p75Ex - p25Ex) / medianEx : 1.0;
  if (pricedCount >= 10 && spreadRatio <= 0.35) {
    return { label: "High", colorClass: "text-[#74DF84]" };
  }
  if (pricedCount >= 5 && spreadRatio <= 0.85) {
    return { label: "Moderate", colorClass: "text-[#DFC38E]" };
  }
  return { label: "Low", colorClass: "text-[#E08A64]" };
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
  const estimatedDisplay = useMemo(() => {
    const st = result?.stats;
    if (st && st.medianExalt !== null) {
      const useDiv =
        (displayCurr === "divine" && st.medianDivine !== null) ||
        (displayCurr === "auto" && st.medianDivine !== null && st.medianDivine >= 1);
      const med = useDiv ? st.medianDivine! : st.medianExalt;
      const lo = useDiv ? (st.p25Divine ?? st.minDivine) : (st.p25Exalt ?? st.minExalt);
      const hi = useDiv ? (st.p75Divine ?? st.maxDivine) : (st.p75Exalt ?? st.maxExalt);
      const unitLabel = useDiv ? "div" : "ex";
      const rel = computeReliability(st.pricedCount, st.medianExalt, st.p25Exalt, st.p75Exalt);
      return {
        valueText: formatCompactNumber(med),
        kind: (useDiv ? "divine" : "exalt") as CurrencyKind,
        rangeText:
          lo !== null && hi !== null
            ? `${formatCompactNumber(lo)}–${formatCompactNumber(hi)}${unitLabel}`
            : "—",
        reliability: rel,
      };
    }
    return null;
  }, [result, displayCurr]);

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
    {estimatedDisplay && (
      <div className="poe-estimate">
        <div className="flex flex-col">
          <div className="flex items-center gap-1 text-[9.5px] tracking-wider text-[#857C6E] uppercase">
            <span>Estimated Value{stale ? " · Previous" : searching ? " · Updating…" : ""}</span>
            <span
              title={[
                result?.stats.divineToExalt
                  ? `Computed from live Path of Exile 2 trade listings normalized via poe.ninja (1 Divine = ${formatCompactNumber(result.stats.divineToExalt)} Exalt).`
                  : "Computed from live Path of Exile 2 trade listings.",
                (result?.stats.excludedOutlierCount ?? 0) > 0
                  ? `Excluded ${result?.stats.excludedOutlierCount} extreme low-tail outlier ${result?.stats.excludedOutlierCount === 1 ? "listing" : "listings"} from the headline estimate (all listings remain shown below).`
                  : null,
              ]
                .filter(Boolean)
                .join(" ")}
              className="inline-flex cursor-help items-center text-[#6E665A] hover:text-[#C5BCB0]"
            >
              <HelpCircle className="h-2.5 w-2.5" />
            </span>
          </div>
          <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[10px] text-[#857C6E] tabular-nums">
            <span>
              Range:{" "}
              <strong className="font-medium text-[#C5BCB0]">
                {estimatedDisplay.rangeText}
              </strong>
            </span>
            <span>·</span>
            <span>
              Confidence:{" "}
              <strong className={`font-medium ${estimatedDisplay.reliability.colorClass}`}>
                {estimatedDisplay.reliability.label}
              </strong>
            </span>
            {(result?.stats.excludedOutlierCount ?? 0) > 0 && (
              <>
                <span>·</span>
                <span
                  title="Extreme low-tail bait listings were excluded from Estimated Value while staying visible in the list below"
                  className="text-[#9E8B6C]"
                >
                  {result?.stats.excludedOutlierCount}{" "}
                  {result?.stats.excludedOutlierCount === 1
                    ? "outlier"
                    : "outliers"}{" "}
                  excluded
                </span>
              </>
            )}
          </div>
        </div>

        <div className="flex items-center gap-1.5 text-[17px] font-bold leading-none text-[#EDE5D5] tabular-nums">
          <span className="text-[13px] font-normal text-[#9E9588]">≈</span>
          <span>{estimatedDisplay.valueText}</span>
          <CurrencyGlyph kind={estimatedDisplay.kind} size={17} />
        </div>
      </div>
    )}
    <div className="poe-results-tools">
      <span>{result ? result.fetchedCount + " / " + result.totalMatches.toLocaleString("en-US") : "Searching…"}</span>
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
