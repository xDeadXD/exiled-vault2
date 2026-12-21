import { PoeButton, PoePanel, PoeInputWell } from "@/components/poe2";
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
import { getLocaleProfile, normalizeGameLanguageSetting } from "@/lib/clipboardLocales";
import { extractHistorySourceLocale, extractRawTextFromHistoryJson } from "@/lib/clipboardParser";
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
    // Reconstruct minimal fallback header using the item's recorded sourceLocale (never force
    // English headers onto a localized item).
    const savedLoc = normalizeGameLanguageSetting(extractHistorySourceLocale(row.parsedItemJson));
    const locale = savedLoc === "auto" ? "en" : savedLoc;
    const cb = getLocaleProfile(locale).clipboard;
    const rarityLabel = cb.rarityLabels[0] ?? "Rarity";
    const ilvlLabel = cb.itemLevelLabels[0] ?? "Item Level";
    const rKey = row.rarity.toLowerCase() as keyof typeof cb.rarities;
    const localizedRarity = cb.rarities[rKey]?.[0] ?? row.rarity;
    const lines = [`${rarityLabel}: ${localizedRarity}`, row.itemName];
    if (row.baseType && row.baseType !== row.itemName) lines.push(row.baseType);
    if (row.itemLevel) lines.push("--------", `${ilvlLabel}: ${row.itemLevel}`);
    onReopenItem(lines.join("\n"));
  };

  return (
    <div className="flex min-h-[360px] min-w-0 flex-1 flex-col gap-3">
      {/* Toolbar */}
      <PoePanel variant="recessed" className="poe-card flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-[240px]">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[#857C6E]" />
            <PoeInputWell
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search price check history..."
              className="poe-field h-[32px] w-full pr-2.5 pl-8"
            />
          </div>

          <div className="poe-inset inline-flex overflow-hidden border border-[#2A251F] bg-[#110F0D]">
            {RARITY_FILTERS.map((r) => (
              <PoeButton
                variant={rarityFilter === r ? "gold" : "iron"}
                key={r}
                onClick={() => setRarityFilter(r)}
              >
                {r}
              </PoeButton>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          <PoeButton
            variant="bronze"
            onClick={onOpenNewCheck}
            className="h-[32px]"
          >
            <ClipboardPaste className="h-3.5 w-3.5 text-[#DFC38E]" />
            <span>Paste &amp; Price Check</span>
          </PoeButton>

          {history.length > 0 && (
            confirmClear ? (
              <div className="flex items-center gap-1">
                <PoeButton
                  variant="crimson"
                  onClick={() => {
                    setConfirmClear(false);
                    void clearHistory(league);
                  }}
                  className="h-[32px]"
                >
                  Confirm Clear ({history.length})
                </PoeButton>
                <PoeButton
                  onClick={() => setConfirmClear(false)}
                  className="h-[32px]"
                >
                  Cancel
                </PoeButton>
              </div>
            ) : (
              <PoeButton
                variant="crimson"
                onClick={() => setConfirmClear(true)}
                className="h-[32px]"
              >
                <Trash2 className="h-3.5 w-3.5" />
                <span>Clear History</span>
              </PoeButton>
            )
          )}
        </div>
      </PoePanel>

      {/* Dense History Table */}
      <PoePanel variant="recessed" className="poe-card poe-history flex min-h-0 flex-1 flex-col overflow-hidden">
        <div className="flex min-h-0 flex-1 flex-col overflow-x-auto">
          <div className="flex min-h-0 min-w-[920px] flex-1 flex-col">
            <div className="poe-strip sticky top-0 z-10 grid grid-cols-[minmax(190px,1fr)_52px_124px_118px_62px_106px_168px] items-center gap-2.5 px-4 py-2 text-[11px] font-medium text-[#857C6E]">
              <span className="truncate">Item (Hover for Tooltip)</span>
              <span className="text-center">iLvl</span>
              <span className="text-right">Median Value</span>
              <span className="text-right">Min – Mean</span>
              <span className="text-right">Listed</span>
              <span className="text-right">Checked</span>
              <span className="text-right">Actions</span>
            </div>

            <div className="flex-1 divide-y divide-[#221E19]">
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
                    className="grid grid-cols-[minmax(190px,1fr)_52px_124px_118px_62px_106px_168px] items-center gap-2.5 px-4 py-2 text-[12px] transition-colors hover:bg-[#1D1A16]"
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
                      <div className="poe-inset flex h-[34px] w-[34px] shrink-0 items-center justify-center border border-[#2C261F] bg-[#110F0D]">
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
                  <PoeButton
                    size="xs"
                    onClick={() => handleReopen(row)}
                    title="Reopen in Price Check popup"
                    className="h-[26px]"
                  >
                    <RotateCcw className="h-3 w-3 text-[#C2A677]" />
                    <span>Reopen</span>
                  </PoeButton>
                  {row.queryJson && row.queryJson !== "{}" && (
                    <PoeButton
                      size="xs"
                      onClick={() => {
                        const suggestedName =
                          row.baseType && row.baseType !== row.itemName
                            ? `${row.itemName} (${row.baseType})`
                            : row.itemName;
                        const savedLoc = normalizeGameLanguageSetting(
                          extractHistorySourceLocale(row.parsedItemJson),
                        );
                        void loadFromTradeJson(row.queryJson, {
                          name: suggestedName,
                          sourceLabel: "Price Check History",
                          sourceLocale: savedLoc === "auto" ? "en" : savedLoc,
                        })
                          .then(() => setActiveRoute("query"))
                          .catch(() => {});
                      }}
                      title="Edit in Complex Query Builder"
                      className="h-[26px] w-[26px]"
                    >
                      <SlidersHorizontal className="h-3 w-3" />
                    </PoeButton>
                  )}
                  {row.tradeUrl && (
                    <PoeButton
                      size="xs"
                      onClick={() => void openTradeUrlExternal(row.tradeUrl)}
                      title="Open on pathofexile.com/trade2"
                      className="h-[26px] w-[26px]"
                    >
                      <ExternalLink className="h-3 w-3" />
                    </PoeButton>
                  )}
                  <PoeButton
                    size="xs"
                    variant="crimson"
                    onClick={() => void deleteHistory(row.id)}
                    title="Delete entry"
                    className="h-[26px] w-[26px]"
                  >
                    <Trash2 className="h-3 w-3" />
                  </PoeButton>
                </div>
              </div>
            ))
          )}
            </div>
          </div>
        </div>
      </PoePanel>
    </div>
  );
}
