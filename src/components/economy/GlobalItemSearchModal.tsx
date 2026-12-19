import { useCallback, useEffect, useRef, useState } from "react";
import { ExternalLink, Gem, Loader2, Search, X } from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { searchAllEconomyItems } from "@/lib/economy";
import { formatCompactNumber } from "@/lib/formatPrice";
import { openTradeUrlExternal } from "@/lib/priceCheck";
import { isTauriRuntime, listenTauriEvent } from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { useEconomyStore } from "@/store/useEconomyStore";
import type { GlobalItemSearchResponse, GlobalSearchItemMatch } from "@/types/app";

function formatResultPrice(item: GlobalSearchItemMatch): {
  text: string;
  currency: "divine" | "exalt" | "chaos" | "annul";
} | null {
  if (item.priceDivine >= 1) {
    return {
      text:
        item.priceDivine >= 100
          ? formatCompactNumber(item.priceDivine)
          : item.priceDivine.toFixed(item.priceDivine >= 10 ? 1 : 2).replace(/\.00$/, ""),
      currency: "divine",
    };
  }
  if (item.priceExalt !== null && item.priceExalt > 0) {
    return {
      text:
        item.priceExalt >= 100
          ? formatCompactNumber(item.priceExalt)
          : item.priceExalt >= 10
            ? item.priceExalt.toFixed(1).replace(/\.0$/, "")
            : item.priceExalt.toFixed(2).replace(/\.00$/, ""),
      currency: "exalt",
    };
  }
  if (item.priceDivine > 0) {
    return {
      text: item.priceDivine.toFixed(2),
      currency: "divine",
    };
  }
  return null;
}

export function GlobalItemSearchModal() {
  const open = useEconomyStore((s) => s.globalSearchOpen);
  const setOpen = useEconomyStore((s) => s.setGlobalSearchOpen);
  const jumpToItem = useEconomyStore((s) => s.jumpToItem);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const league = useAppStore((s) => s.settings.league);

  const [query, setQuery] = useState("");
  const [response, setResponse] = useState<GlobalItemSearchResponse | null>(null);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [searching, setSearching] = useState(false);

  const inputRef = useRef<HTMLInputElement>(null);
  const requestId = useRef(0);
  const queryRef = useRef("");
  queryRef.current = query;

  const runSearch = useCallback(
    async (q: string) => {
      const id = ++requestId.current;
      setSearching(true);
      try {
        const res = await searchAllEconomyItems(league, q, 30);
        if (requestId.current === id && queryRef.current === q) {
          setResponse(res);
          setSelectedIndex(0);
        }
      } catch {
        // gracefully keep prior results
      } finally {
        if (requestId.current === id && queryRef.current === q) {
          setSearching(false);
        }
      }
    },
    [league],
  );

  // Focus input & trigger polite background warm on modal open
  useEffect(() => {
    if (!open) return;
    setSelectedIndex(0);
    const id = window.setTimeout(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    }, 10);
    void runSearch(queryRef.current);
    return () => window.clearTimeout(id);
  }, [open, runSearch, league]);

  // Run fast cached search as user types
  useEffect(() => {
    if (!open) return;
    const timer = window.setTimeout(() => {
      void runSearch(query);
    }, 60);
    return () => {
      ++requestId.current;
      window.clearTimeout(timer);
    };
  }, [open, query, runSearch]);

  // Auto-refresh results once polite background warm finishes populating missing categories
  useEffect(() => {
    if (!open) return;
    let disposed = false;
    let unlistenTauri: (() => void) | null = null;

    if (isTauriRuntime()) {
      void listenTauriEvent<string>("economy-search-cache-warmed", (warmedLeague) => {
        if (!disposed && warmedLeague === league) void runSearch(queryRef.current);
      }).then((fn) => {
        if (disposed) fn();
        else unlistenTauri = fn;
      });
    }

    const onDevWarmed = () => {
      if (!disposed) void runSearch(queryRef.current);
    };
    window.addEventListener("ev-dev-economy-search-warmed", onDevWarmed);

    return () => {
      disposed = true;
      unlistenTauri?.();
      window.removeEventListener("ev-dev-economy-search-warmed", onDevWarmed);
    };
  }, [open, runSearch, league]);

  const results = response?.results ?? [];

  const handleActivate = useCallback(
    (item: GlobalSearchItemMatch) => {
      if (item.isUnique) {
        if (item.tradeUrl) {
          void openTradeUrlExternal(item.tradeUrl);
        }
        setOpen(false);
        return;
      }
      setActiveRoute("economy");
      jumpToItem(league, item.category, item.name);
    },
    [jumpToItem, league, setActiveRoute, setOpen],
  );

  if (!open) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Global Item Search"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/68 px-4 pt-[11vh] backdrop-blur-[2px]"
    >
      <div className="flex w-full max-w-[640px] flex-col overflow-hidden rounded-[5px] border border-[#6E5D42] bg-[#141210] shadow-[0_24px_64px_rgba(0,0,0,0.92)]">
        {/* Search Input Header */}
        <div className="flex items-center gap-2.5 border-b border-[#2A251F] bg-[#110F0D] px-3.5 py-2.5">
          <Search className="h-4 w-4 shrink-0 text-[#C2A677]" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                setOpen(false);
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setSelectedIndex((i) => (results.length > 0 ? (i + 1) % results.length : 0));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setSelectedIndex((i) =>
                  results.length > 0 ? (i - 1 + results.length) % results.length : 0,
                );
              } else if (e.key === "Enter" && results[selectedIndex]) {
                e.preventDefault();
                handleActivate(results[selectedIndex]);
              }
            }}
            placeholder="Search all 16 Economy categories & Uniques (e.g. Aldurs Legacy, Runic Alloy, Bloodvial)..."
            className="w-full bg-transparent text-[13.5px] text-[#EDE5D5] placeholder:text-[#857C6E] focus:outline-none"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                setQuery("");
                inputRef.current?.focus();
              }}
              aria-label="Clear search"
              className="rounded-[3px] p-1 text-[#857C6E] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
          <kbd className="rounded-[3px] border border-[#2A251F] bg-[#161412] px-1.5 py-0.5 text-[10px] font-medium text-[#857C6E]">
            ESC
          </kbd>
        </div>

        {/* Results List */}
        <div className="max-h-[420px] overflow-y-auto p-1.5">
          {!query.trim() ? (
            <div className="px-4 py-8 text-center">
              <p className="font-display text-[14px] font-semibold text-[#EDE5D5]">
                Search Across All {response?.totalCategories ?? 16} Market Categories
              </p>
              <p className="mt-1 text-[12px] text-[#857C6E]">
                Type any currency, alloy, rune, soul core, omen, bloodvial, gem, or unique — apostrophes are optional.
              </p>
              <div className="mt-3.5 flex flex-wrap items-center justify-center gap-1.5">
                {["Aldurs Legacy", "Runic Alloy", "Bloodvial", "Hinekoras Lock"].map((ex) => (
                  <button
                    key={ex}
                    type="button"
                    onClick={() => {
                      setQuery(ex);
                      inputRef.current?.focus();
                    }}
                    className="rounded-[3px] border border-[#2A251F] bg-[#161412] px-2.5 py-1 text-[11.5px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                  >
                    {ex}
                  </button>
                ))}
              </div>
            </div>
          ) : results.length === 0 ? (
            <div className="px-4 py-8 text-center">
              <p className="font-display text-[14px] font-semibold text-[#EDE5D5]">
                {response?.warmingInBackground
                  ? `Searching remaining categories for "${query}"...`
                  : `No Matches for "${query}"`}
              </p>
              <p className="mt-1 text-[12px] text-[#857C6E]">
                {response?.warmingInBackground
                  ? `Loaded ${response.cachedCategories} of ${response.totalCategories} market categories — results update automatically.`
                  : `No live listings found in ${league}.`}
              </p>
            </div>
          ) : (
            <div className="space-y-0.5">
              {results.map((item, idx) => {
                const active = idx === selectedIndex;
                const price = formatResultPrice(item);
                const hasDelta = !item.isUnique && Math.abs(item.change7dPercent) >= 0.05;
                const posDelta = item.change7dPercent > 0;

                return (
                  <button
                    key={`${item.category}::${item.id}::${idx}`}
                    type="button"
                    onMouseEnter={() => setSelectedIndex(idx)}
                    onClick={() => handleActivate(item)}
                    className={`flex w-full items-center justify-between gap-3 rounded-[4px] border px-2.5 py-2 text-left transition-colors ${
                      active
                        ? "border-[#6E5D42] bg-[#242019]"
                        : "border-transparent bg-transparent hover:bg-[#1F1C18]"
                    }`}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#161412]">
                        <AssetImage
                          src={item.iconUrl}
                          alt={item.name}
                          width={26}
                          height={26}
                          className="h-[26px] w-[26px] object-contain"
                          fallback={<Gem className="h-3.5 w-3.5 text-[#6E5D42]" />}
                        />
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span
                            className={`truncate text-[13px] font-medium ${
                              item.isUnique ? "text-[#AF6025]" : "text-[#EDE5D5]"
                            }`}
                          >
                            {item.name}
                          </span>
                          <span className="shrink-0 rounded-[2px] border border-[#2A251F] bg-[#161412] px-1.5 py-0.2 text-[10px] font-medium text-[#A89C8B]">
                            {item.categoryLabel}
                          </span>
                        </div>
                        {item.baseType && (
                          <div className="truncate text-[11px] text-[#857C6E]">{item.baseType}</div>
                        )}
                      </div>
                    </div>

                    <div className="flex shrink-0 items-center gap-3 tabular-nums">
                      {hasDelta && (
                        <span
                          className={`text-[11px] font-medium ${
                            posDelta ? "text-[#74DF84]" : "text-[#E05A5A]"
                          }`}
                        >
                          {posDelta ? "+" : ""}
                          {item.change7dPercent.toFixed(1)}%
                        </span>
                      )}

                      {price ? (
                        <span className="flex items-center gap-1 text-[12.5px] font-semibold text-[#EDE5D5]">
                          <span>{price.text}</span>
                          <CurrencyGlyph kind={price.currency} size={15} />
                        </span>
                      ) : (
                        <span className="text-[11px] text-[#857C6E]">—</span>
                      )}

                      {item.isUnique && item.tradeUrl && (
                        <span
                          title="Open on Path of Exile 2 Trade"
                          className="inline-flex items-center gap-1 rounded-[3px] border border-[#4A4033] bg-[#161412] px-1.5 py-0.5 text-[10px] font-medium text-[#C2A677]"
                        >
                          Trade
                          <ExternalLink className="h-2.5 w-2.5" />
                        </span>
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        {/* Clean Player Footer */}
        <div className="flex items-center justify-between border-t border-[#2A251F] bg-[#110F0D] px-3.5 py-1.5 text-[11px] text-[#857C6E]">
          <div className="flex items-center gap-2">
            {(searching || response?.warmingInBackground) && (
              <Loader2 className="h-3 w-3 animate-spin text-[#C2A677]" />
            )}
            <span>
              {response?.warmingInBackground
                ? `Syncing market categories (${response.cachedCategories}/${response.totalCategories})...`
                : `Indexed ${response?.cachedCategories ?? 0}/${response?.totalCategories ?? 16} market categories · ${league}`}
            </span>
          </div>
          <div className="flex items-center gap-2.5">
            <span>↑↓ Navigate</span>
            <span>↵ Open</span>
          </div>
        </div>
      </div>
    </div>
  );
}
