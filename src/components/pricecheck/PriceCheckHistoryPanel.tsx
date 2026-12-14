import { useEffect, useMemo, useState } from "react";
import {
  ClipboardPaste,
  ExternalLink,
  Gem,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { extractRawTextFromHistoryJson } from "@/lib/clipboardParser";
import { formatCompactNumber, formatSyncTimestamp } from "@/lib/formatPrice";
import { openTradeUrlExternal } from "@/lib/priceCheck";
import { useAppStore } from "@/store/useAppStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { usePriceCheckStore } from "@/store/usePriceCheckStore";
import type { PriceCheckHistoryRecord } from "@/types/app";

interface PriceCheckHistoryPanelProps {
  onReopenItem: (rawText: string) => void;
  onOpenNewCheck: () => void;
}

const RARITY_FILTERS = ["All", "Unique", "Rare", "Magic", "Currency", "Gem"] as const;

export function PriceCheckHistoryPanel({
  onReopenItem,
  onOpenNewCheck,
}: PriceCheckHistoryPanelProps) {
  const league = useAppStore((s) => s.settings.league);
  const hotkey = useAppStore((s) => s.settings.hotkeys.priceCheck);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);
  const loadFromTradeJson = useComplexQueryStore((s) => s.loadFromTradeJson);
  const history = usePriceCheckStore((s) => s.history);
  const loading = usePriceCheckStore((s) => s.historyLoading);
  const loadHistory = usePriceCheckStore((s) => s.loadHistory);
  const deleteHistory = usePriceCheckStore((s) => s.deleteHistory);
  const clearHistory = usePriceCheckStore((s) => s.clearHistory);

  const [search, setSearch] = useState("");
  const [rarityFilter, setRarityFilter] = useState<(typeof RARITY_FILTERS)[number]>("All");
  const [confirmClear, setConfirmClear] = useState(false);

  useEffect(() => {
    void loadHistory(league);
  }, [league, loadHistory]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return history.filter((row) => {
      if (rarityFilter !== "All" && row.rarity.toLowerCase() !== rarityFilter.toLowerCase()) {
        return false;
      }
      if (!q) return true;
      return (
        row.itemName.toLowerCase().includes(q) ||
        row.baseType.toLowerCase().includes(q) ||
        row.rarity.toLowerCase().includes(q)
      );
    });
  }, [history, search, rarityFilter]);

  const handleReopen = (row: PriceCheckHistoryRecord) => {
    const raw = extractRawTextFromHistoryJson(row.parsedItemJson);
    if (raw) {
      onReopenItem(raw);
      return;
    }
    // Minimal clean fallback reconstruction if older row lacks rawText
    const lines = [`Rarity: ${row.rarity}`, row.itemName];
    if (row.baseType && row.baseType !== row.itemName) lines.push(row.baseType);
    if (row.itemLevel) lines.push("--------", `Item Level: ${row.itemLevel}`);
    onReopenItem(lines.join("\n"));
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-[4px] border border-[#2A251F] bg-[#161412] px-3.5 py-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-[240px]">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search price check history..."
              className="h-[32px] w-full rounded-[3px] border border-[#2A251F] bg-[#110F0D] pr-2.5 pl-8 text-[12px] text-[#EDE5D5] placeholder-[#857C6E] focus:border-[#6E5D42] focus:outline-none"
            />
          </div>

          <div className="inline-flex overflow-hidden rounded-[3px] border border-[#2A251F] bg-[#110F0D]">
            {RARITY_FILTERS.map((r) => (
              <button
                key={r}
                type="button"
                onClick={() => setRarityFilter(r)}
                className={`px-2.5 py-1.5 text-[11px] font-medium transition-colors ${
                  rarityFilter === r
                    ? "bg-[#3E362A] text-[#EDE5D5]"
                    : "text-[#857C6E] hover:text-[#EDE5D5]"
                }`}
              >
                {r}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onOpenNewCheck}
            className="inline-flex h-[32px] items-center gap-1.5 rounded-[3px] border border-[#6E5D42] bg-[#3E362A]/75 px-3 text-[11.5px] font-medium text-[#EDE5D5] hover:bg-[#4D4232]"
          >
            <ClipboardPaste className="h-3.5 w-3.5 text-[#DFC38E]" />
            <span>Paste &amp; Price Check</span>
          </button>

          {history.length > 0 && (
            confirmClear ? (
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => {
                    setConfirmClear(false);
                    void clearHistory(league);
                  }}
                  className="h-[32px] rounded-[3px] border border-[#7A2F2F] bg-[#341515] px-2.5 text-[11px] font-medium text-[#F0A4A4] hover:bg-[#451B1B]"
                >
                  Confirm Clear ({history.length})
                </button>
                <button
                  type="button"
                  onClick={() => setConfirmClear(false)}
                  className="h-[32px] rounded-[3px] border border-[#2A251F] bg-[#141210] px-2 text-[11px] text-[#857C6E] hover:text-[#EDE5D5]"
                >
                  Cancel
                </button>
              </div>
            ) : (
              <button
                type="button"
                onClick={() => setConfirmClear(true)}
                className="inline-flex h-[32px] items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#141210] px-2.5 text-[11.5px] text-[#C5BCB0] hover:border-[#6E2A2A] hover:text-[#F0A4A4]"
              >
                <Trash2 className="h-3.5 w-3.5" />
                <span>Clear History</span>
              </button>
            )
          )}
        </div>
      </div>

      {/* Dense History Table */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[4px] border border-[#2A251F] bg-[#161412]">
        <div className="flex min-h-0 flex-1 flex-col overflow-x-auto">
          <div className="flex min-h-0 min-w-[780px] flex-1 flex-col">
            <div className="grid grid-cols-[minmax(190px,1fr)_52px_124px_118px_62px_106px_132px] items-center gap-2.5 border-b border-[#2A251F] bg-[#141210] px-4 py-2 text-[11px] font-medium text-[#857C6E]">
              <span className="truncate">Item (Hover for Tooltip)</span>
              <span className="text-center">iLvl</span>
              <span className="text-right">Median Value</span>
              <span className="text-right">Min – Mean</span>
              <span className="text-right">Listed</span>
              <span className="text-right">Checked</span>
              <span className="text-right">Actions</span>
            </div>

            <div className="flex-1 divide-y divide-[#221E19] overflow-y-auto">
              {loading && history.length === 0 ? (
                <div className="py-12 text-center text-[12px] text-[#857C6E]">
                  Loading price check history…
                </div>
              ) : filtered.length === 0 ? (
                <div className="flex flex-col items-center justify-center px-6 py-12 text-center">
                  <Search className="mb-2.5 h-7 w-7 text-[#6E5D42]" />
                  <h2 className="font-display text-[16px] font-semibold text-[#EDE5D5]">
                    {history.length === 0 ? "No Price Checks Recorded Yet" : "No Matching History"}
                  </h2>
                  <p className="mt-1 max-w-[460px] text-[12px] leading-relaxed text-[#857C6E]">
                    {history.length === 0
                      ? `Hover any item in Path of Exile 2 and press ${hotkey} to run a live trade check. The latest 200 checks are saved locally.`
                      : "Try clearing your search term or switching the rarity filter."}
                  </p>
                </div>
              ) : (
                filtered.map((row) => (
                  <div
                    key={row.id}
                    className="grid grid-cols-[minmax(190px,1fr)_52px_124px_118px_62px_106px_132px] items-center gap-2.5 px-4 py-2 text-[12px] transition-colors hover:bg-[#1D1A16]"
                  >
                    {/* Item + PoEItemTooltip (constrained to cell so text never overflows into iLvl) */}
                    <div className="min-w-0 overflow-hidden">
                      <PoEItemTooltip
                        name={row.itemName}
                        baseType={row.baseType}
                        rarity={row.rarity}
                        itemJson={row.parsedItemJson}
                      >
                        <div className="inline-flex max-w-full cursor-default items-center gap-2.5 overflow-hidden">
                      <div className="flex h-[34px] w-[34px] shrink-0 items-center justify-center rounded-[3px] border border-[#2C261F] bg-[#110F0D]">
                        {row.iconUrl ? (
                          <AssetImage
                            src={row.iconUrl}
                            alt={row.itemName}
                            width={26}
                            height={26}
                            className="h-[26px] w-[26px] object-contain"
                            fallback={<Gem className="h-3.5 w-3.5 text-[#6E5D42]" />}
                          />
                        ) : (
                          <Gem className="h-3.5 w-3.5 text-[#6E5D42]" />
                        )}
                      </div>
                      <div className="min-w-0">
                        <div
                          className={`truncate text-[12.5px] font-medium ${rarityTextClass(row.rarity)}`}
                        >
                          {row.itemName}
                        </div>
                        {row.baseType && row.baseType !== row.itemName && (
                          <div className="truncate text-[11px] text-[#857C6E]">{row.baseType}</div>
                        )}
                      </div>
                    </div>
                  </PoEItemTooltip>
                </div>

                {/* iLvl */}
                <div className="text-center text-[11.5px] text-[#C5BCB0] tabular-nums">
                  {row.itemLevel ?? "—"}
                </div>

                {/* Median Value */}
                <div className="flex flex-col items-end tabular-nums">
                  {row.medianDivine !== null && row.medianDivine >= 1 ? (
                    <>
                      <span className="inline-flex items-center gap-1 font-semibold text-[#EDE5D5]">
                        {formatCompactNumber(row.medianDivine)}
                        <CurrencyGlyph kind="divine" size={14} />
                      </span>
                      {row.medianExalt !== null && (
                        <span className="text-[10.5px] text-[#857C6E]">
                          {formatCompactNumber(row.medianExalt)} ex
                        </span>
                      )}
                    </>
                  ) : row.medianExalt !== null ? (
                    <>
                      <span className="inline-flex items-center gap-1 font-semibold text-[#EDE5D5]">
                        {formatCompactNumber(row.medianExalt)}
                        <CurrencyGlyph kind="exalt" size={14} />
                      </span>
                      {row.medianDivine !== null && row.medianDivine >= 0.01 && (
                        <span className="text-[10.5px] text-[#857C6E]">
                          {formatCompactNumber(row.medianDivine)} div
                        </span>
                      )}
                    </>
                  ) : (
                    <span className="text-[#857C6E]">—</span>
                  )}
                </div>

                {/* Min - Mean */}
                <div className="text-right text-[11px] text-[#C5BCB0] tabular-nums">
                  {row.minExalt !== null && row.meanExalt !== null
                    ? `${formatCompactNumber(row.minExalt)} – ${formatCompactNumber(row.meanExalt)} ex`
                    : "—"}
                </div>

                {/* Listings */}
                <div className="text-right text-[11.5px] text-[#C5BCB0] tabular-nums">
                  {row.listingCount.toLocaleString("en-US")}
                </div>

                {/* Checked Timestamp */}
                <div className="text-right text-[11px] text-[#857C6E] tabular-nums">
                  {formatSyncTimestamp(row.checkedAt)}
                </div>

                {/* Actions */}
                <div className="flex items-center justify-end gap-1">
                  <button
                    type="button"
                    onClick={() => handleReopen(row)}
                    title="Reopen in Price Check popup"
                    className="inline-flex h-[26px] items-center gap-1 rounded-[3px] border border-[#4A4033] bg-[#1F1C18] px-2 text-[10.5px] font-medium text-[#EDE5D5] hover:border-[#8C7653]"
                  >
                    <RotateCcw className="h-3 w-3 text-[#C2A677]" />
                    <span>Reopen</span>
                  </button>
                  {row.queryJson && row.queryJson !== "{}" && (
                    <button
                      type="button"
                      onClick={() => {
                        const suggestedName =
                          row.baseType && row.baseType !== row.itemName
                            ? `${row.itemName} (${row.baseType})`
                            : row.itemName;
                        void loadFromTradeJson(row.queryJson, {
                          name: suggestedName,
                          sourceLabel: "Price Check History",
                        })
                          .then(() => setActiveRoute("query"))
                          .catch(() => {});
                      }}
                      title="Edit in Complex Query Builder"
                      className="flex h-[26px] w-[26px] items-center justify-center rounded-[3px] border border-[#4A4033] bg-[#1F1C18] text-[#DFC38E] hover:border-[#8C7653] hover:text-[#EDE5D5]"
                    >
                      <SlidersHorizontal className="h-3 w-3" />
                    </button>
                  )}
                  {row.tradeUrl && (
                    <button
                      type="button"
                      onClick={() => void openTradeUrlExternal(row.tradeUrl)}
                      title="Open on pathofexile.com/trade2"
                      className="flex h-[26px] w-[26px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#141210] text-[#A48B62] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                    >
                      <ExternalLink className="h-3 w-3" />
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void deleteHistory(row.id)}
                    title="Delete entry"
                    className="flex h-[26px] w-[26px] items-center justify-center rounded-[3px] border border-[#2A251F] bg-[#141210] text-[#857C6E] hover:border-[#6E2A2A] hover:text-[#E05A5A]"
                  >
                    <Trash2 className="h-3 w-3" />
                  </button>
                </div>
              </div>
            ))
          )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
