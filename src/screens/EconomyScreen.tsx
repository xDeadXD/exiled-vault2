import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Bookmark,
  ExternalLink,
  Gem,
  RefreshCw,
  Search,
} from "lucide-react";
import { CurrencyConverterWidget } from "@/components/economy/CurrencyConverterWidget";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { SparklinePlaceholder } from "@/components/ui/SparklinePlaceholder";
import { POE2_ECONOMY_CATEGORY_ICONS } from "@/lib/assets";
import { normalizeSearchText, searchAllEconomyItems } from "@/lib/economy";
import {
  formatCompactNumber,
  formatSyncTimestamp,
  formatVolume24h,
  resolveEconomyRowPrice,
} from "@/lib/formatPrice";
import { openTradeUrlExternal } from "@/lib/priceCheck";
import { isTauriRuntime, listenTauriEvent } from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import type {
  CurrencyDenominator,
  EconomyItemRow,
  GlobalSearchItemMatch,
} from "@/types/app";

interface CategoryDef {
  id: string;
  label: string;
  section: "personal" | "general";
}

export const ECONOMY_CATEGORIES: CategoryDef[] = [
  { id: "favorites", label: "Favorites", section: "personal" },
  { id: "currency", label: "Currency", section: "general" },
  { id: "essences", label: "Essences", section: "general" },
  { id: "delirium", label: "Delirium", section: "general" },
  { id: "breach", label: "Breach", section: "general" },
  { id: "abyss", label: "Abyss", section: "general" },
  { id: "atziris-temple", label: "Atziri's Temple", section: "general" },
  { id: "fragments", label: "Fragments", section: "general" },
  { id: "runes", label: "Runes", section: "general" },
  { id: "ritual", label: "Ritual", section: "general" },
  { id: "soul-cores", label: "Soul Cores", section: "general" },
  { id: "idols", label: "Idols", section: "general" },
  { id: "uncut-gems", label: "Uncut Gems", section: "general" },
  { id: "expedition", label: "Expedition", section: "general" },
  { id: "verisium", label: "Verisium & Alloys", section: "general" },
  { id: "forgemarks", label: "Forgemarks", section: "general" },
  { id: "gems", label: "Gems", section: "general" },
];

type SortColumn = "item" | "price" | "volume" | "history";

export function EconomyScreen() {
  const league = useAppStore((s) => s.settings.league);
  const selectedCategory = useEconomyStore((s) => s.selectedCategory);
  const setSelectedCategory = useEconomyStore((s) => s.setSelectedCategory);
  const categories = useEconomyStore((s) => s.categories);
  const loadingCategories = useEconomyStore((s) => s.loadingCategories);
  const errorCategories = useEconomyStore((s) => s.errorCategories);
  const favorites = useEconomyStore((s) => s.favorites);
  const loadCategory = useEconomyStore((s) => s.loadCategory);
  const toggleFavorite = useEconomyStore((s) => s.toggleFavorite);
  const searchFocusQuery = useEconomyStore((s) => s.searchFocusQuery);
  const searchFocusNonce = useEconomyStore((s) => s.searchFocusNonce);
  const jumpToItem = useEconomyStore((s) => s.jumpToItem);

  const [denominator, setDenominator] = useState<CurrencyDenominator>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [crossCategoryMatches, setCrossCategoryMatches] = useState<GlobalSearchItemMatch[]>([]);
  const [crossWarming, setCrossWarming] = useState(false);
  const [sortCol, setSortCol] = useState<SortColumn>("price");
  const [sortDir, setSortDir] = useState<"asc" | "desc">("desc");

  // Apply focus query when jumping from Global Item Search or cross-category matches
  useEffect(() => {
    if (searchFocusNonce > 0) {
      setSearchQuery(searchFocusQuery);
    }
  }, [searchFocusNonce, searchFocusQuery]);

  // Cross-category fallback search when typing in EconomyScreen's search box
  useEffect(() => {
    const trimmed = searchQuery.trim();
    if (trimmed.length < 2) {
      setCrossCategoryMatches([]);
      setCrossWarming(false);
      return;
    }

    let cancelled = false;
    let requestId = 0;
    const runCross = async () => {
      const id = ++requestId;
      try {
        const res = await searchAllEconomyItems(league, trimmed, 24);
        if (cancelled || id !== requestId) return;
        const other = res.results.filter((m) => m.category !== selectedCategory);
        setCrossCategoryMatches(other.slice(0, 10));
        setCrossWarming(res.warmingInBackground);
      } catch {
        if (!cancelled && id === requestId) {
          setCrossCategoryMatches([]);
          setCrossWarming(false);
        }
      }
    };

    const timer = window.setTimeout(() => {
      void runCross();
    }, 110);

    let unlistenTauri: (() => void) | null = null;
    if (isTauriRuntime()) {
      void listenTauriEvent<string>("economy-search-cache-warmed", (warmedLeague) => {
        if (!cancelled && warmedLeague === league) void runCross();
      }).then((fn) => {
        if (cancelled) fn();
        else unlistenTauri = fn;
      });
    }
    const onDevWarmed = () => {
      if (!cancelled) void runCross();
    };
    window.addEventListener("ev-dev-economy-search-warmed", onDevWarmed);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      unlistenTauri?.();
      window.removeEventListener("ev-dev-economy-search-warmed", onDevWarmed);
    };
  }, [league, searchQuery, selectedCategory]);

  const cacheKey = categoryCacheKey(league, selectedCategory);
  const snapshot = categories[cacheKey];
  const isLoading = Boolean(loadingCategories[cacheKey]);
  const errorMsg = errorCategories[cacheKey];

  useEffect(() => {
    if (!snapshot && !isLoading && !errorMsg) {
      void loadCategory(league, selectedCategory, false);
    }
  }, [league, selectedCategory, snapshot, isLoading, errorMsg, loadCategory]);

  const activeCategory =
    ECONOMY_CATEGORIES.find((c) => c.id === selectedCategory) ?? ECONOMY_CATEGORIES[1];

  const handleSort = (col: SortColumn) => {
    if (sortCol === col) {
      setSortDir((d) => (d === "desc" ? "asc" : "desc"));
    } else {
      setSortCol(col);
      setSortDir(col === "item" ? "asc" : "desc");
    }
  };

  const renderSortIcon = (col: SortColumn) => {
    if (sortCol !== col) return null;
    return sortDir === "desc" ? (
      <ArrowDown className="ml-1 inline h-3 w-3 text-[#C2A677]" />
    ) : (
      <ArrowUp className="ml-1 inline h-3 w-3 text-[#C2A677]" />
    );
  };

  const favoriteKeySet = useMemo(() => {
    const s = new Set<string>();
    for (const f of favorites) {
      s.add(`${f.itemId}::${f.category}`);
      s.add(f.itemId);
    }
    return s;
  }, [favorites]);

  const filteredAndSorted = useMemo(() => {
    const list = snapshot?.items ?? [];
    const q = searchQuery.trim().toLowerCase();
    const normQ = normalizeSearchText(searchQuery);
    const filtered = q
      ? list.filter((row) => {
          if (
            row.name.toLowerCase().includes(q) ||
            row.detailsId.toLowerCase().includes(q) ||
            row.subCategory.toLowerCase().includes(q)
          ) {
            return true;
          }
          return (
            normQ.length > 0 &&
            (normalizeSearchText(row.name).includes(normQ) ||
              normalizeSearchText(row.detailsId).includes(normQ))
          );
        })
      : list;

    const dir = sortDir === "desc" ? -1 : 1;
    return [...filtered].sort((a, b) => {
      switch (sortCol) {
        case "item":
          return a.name.localeCompare(b.name) * dir;
        case "price":
          return (a.priceDivine - b.priceDivine) * dir;
        case "volume":
          return (a.volume24h - b.volume24h) * dir;
        case "history":
          return (a.change7dPercent - b.change7dPercent) * dir;
      }
    });
  }, [snapshot?.items, searchQuery, sortCol, sortDir]);

  const personalItems = ECONOMY_CATEGORIES.filter((c) => c.section === "personal");
  const generalItems = ECONOMY_CATEGORIES.filter((c) => c.section === "general");

  const buildPriceTooltip = (row: EconomyItemRow) => {
    const parts = [`${formatCompactNumber(row.priceDivine)} Divine`];
    if (row.priceExalt !== null) parts.push(`${formatCompactNumber(row.priceExalt)} Exalt`);
    if (row.priceChaos !== null) parts.push(`${formatCompactNumber(row.priceChaos)} Chaos`);
    if (row.priceAnnul !== null) parts.push(`${formatCompactNumber(row.priceAnnul)} Annul`);
    return parts.join(" · ");
  };

  return (
    <div className="flex h-full overflow-hidden">
      {/* Secondary Category Sidebar matching 02_economy.png (188px) with real PoE 2 icons */}
      <aside className="flex h-full w-[188px] shrink-0 flex-col overflow-y-auto border-r border-[#2A251F] bg-[#12100E] py-3">
        <div className="px-3 pb-1.5 text-[10px] font-semibold tracking-[0.12em] text-[#857C6E] uppercase">
          Personal
        </div>
        {personalItems.map((cat) => {
          const active = cat.id === selectedCategory;
          return (
            <button
              key={cat.id}
              type="button"
              onClick={() => setSelectedCategory(cat.id)}
              className={`flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-[12.5px] transition-colors ${
                active
                  ? "border-l-2 border-[#8C7653] bg-[#24201A] font-medium text-[#EDE5D5]"
                  : "border-l-2 border-transparent text-[#C5BCB0] hover:bg-[#191613] hover:text-[#EDE5D5]"
              }`}
            >
              <span className="flex min-w-0 items-center gap-2.5">
                <Bookmark
                  className={`h-4 w-4 shrink-0 ${
                    favorites.length > 0 ? "fill-[#C2A677]/25 text-[#D4B47B]" : "text-[#D4B47B]"
                  }`}
                />
                <span className="truncate">{cat.label}</span>
              </span>
              {favorites.length > 0 && (
                <span className="rounded-[3px] border border-[#3A332A] bg-[#1A1713] px-1.5 py-0.2 text-[10px] font-semibold text-[#C5BCB0] tabular-nums">
                  {favorites.length}
                </span>
              )}
            </button>
          );
        })}

        <div className="mt-4 px-3 pb-1.5 text-[10px] font-semibold tracking-[0.12em] text-[#857C6E] uppercase">
          General
        </div>
        <div className="flex flex-col">
          {generalItems.map((cat) => {
            const active = cat.id === selectedCategory;
            const iconUrl = POE2_ECONOMY_CATEGORY_ICONS[cat.id];
            return (
              <button
                key={cat.id}
                type="button"
                onClick={() => setSelectedCategory(cat.id)}
                className={`flex w-full items-center gap-2.5 px-3 py-[6.5px] text-left text-[12.5px] transition-colors ${
                  active
                    ? "border-l-2 border-[#8C7653] bg-[#24201A] font-medium text-[#EDE5D5]"
                    : "border-l-2 border-transparent text-[#C5BCB0] hover:bg-[#191613] hover:text-[#EDE5D5]"
                }`}
              >
                <span className="flex h-[20px] w-[20px] shrink-0 items-center justify-center">
                  <AssetImage
                    src={iconUrl}
                    alt={cat.label}
                    width={20}
                    height={20}
                    loading="eager"
                    className="h-[20px] w-[20px] object-contain drop-shadow-[0_1px_2px_rgba(0,0,0,0.85)]"
                    fallback={<Gem className="h-3.5 w-3.5 text-[#A48B62]" />}
                  />
                </span>
                <span className="truncate">{cat.label}</span>
              </button>
            );
          })}
        </div>
      </aside>

      {/* Right Table Workspace */}
      <div className="flex flex-1 flex-col overflow-hidden px-6 py-4">
        {/* Header + Currency Denominator Segmented Bar */}
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h1 className="font-display text-[25px] font-semibold leading-tight text-[#EDE5D5]">
              {activeCategory.label}
            </h1>
            <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[12px] text-[#857C6E] tabular-nums">
              <span>7d</span>
              <span>·</span>
              <span>{league}</span>
              <span>·</span>
              <span>
                {snapshot?.fetchedAt
                  ? formatSyncTimestamp(snapshot.fetchedAt)
                  : isLoading
                    ? "Syncing live poe.ninja..."
                    : "Awaiting sync"}
              </span>
              {snapshot?.isStale && (
                <span className="rounded-[2px] border border-[#593E20] bg-[#241A10] px-1.5 py-0.2 text-[10px] font-medium text-[#D99B38]">
                  Cached (Offline)
                </span>
              )}
            </div>
          </div>

          <div className="flex items-center gap-2">
            {/* Manual Refresh Button */}
            <button
              type="button"
              disabled={isLoading}
              onClick={() => void loadCategory(league, selectedCategory, true)}
              title="Refresh live poe.ninja prices"
              className="flex h-[32px] w-[32px] items-center justify-center rounded-[4px] border border-[#2A251F] bg-[#141210] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:bg-[#1F1C18] hover:text-[#EDE5D5] disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${isLoading ? "animate-spin text-[#C2A677]" : ""}`} />
            </button>

            {/* Currency Denominator Toggle matching 02_economy.png (ALL | Exalt | Chaos | Annul | Divine) */}
            <div
              role="group"
              aria-label="Currency denominator"
              className="flex items-center overflow-hidden rounded-[4px] border border-[#2A251F] bg-[#141210]"
            >
              <button
                type="button"
                onClick={() => setDenominator("all")}
                className={`h-[32px] px-3 text-[11.5px] font-semibold tracking-wide transition-colors ${
                  denominator === "all"
                    ? "bg-[#3E362A] text-[#EDE5D5]"
                    : "text-[#857C6E] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                }`}
              >
                ALL
              </button>
              {(
                [
                  { id: "exalt", label: "Quote prices in Exalted Orb" },
                  { id: "chaos", label: "Quote prices in Chaos Orb" },
                  { id: "annul", label: "Quote prices in Orb of Annulment" },
                  { id: "divine", label: "Quote prices in Divine Orb" },
                ] as const
              ).map((curr) => (
                <button
                  key={curr.id}
                  type="button"
                  aria-label={curr.label}
                  aria-pressed={denominator === curr.id}
                  data-denominator={curr.id}
                  title={curr.label}
                  onClick={() => setDenominator(curr.id)}
                  className={`flex h-[32px] items-center justify-center border-l border-[#2A251F] px-2.5 transition-colors ${
                    denominator === curr.id
                      ? "bg-[#3E362A] ring-1 ring-[#8C7653] ring-inset"
                      : "hover:bg-[#1F1C18]"
                  }`}
                >
                  <CurrencyGlyph kind={curr.id} size={18} className="pointer-events-none" />
                </button>
              ))}
            </div>
          </div>
        </div>

        {/* Bidirectional Live Currency Converter */}
        <CurrencyConverterWidget league={league} extraItems={snapshot?.items} />

        {/* Full-Width Search Bar */}
        <div className="relative mt-3">
          <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-[#857C6E]" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder={`Search ${activeCategory.label.toLowerCase()}...`}
            className="h-[38px] w-full rounded-[4px] border border-[#2A251F] bg-[#110F0D] pr-3 pl-9 text-[13px] text-[#EDE5D5] placeholder-[#857C6E] transition-colors focus:border-[#6E5D42] focus:outline-none"
          />
        </div>

        {/* Warning / Offline Banner */}
        {(errorMsg || snapshot?.warning) && (
          <div className="mt-3 flex items-center justify-between gap-3 rounded-[4px] border border-[#593E20] bg-[#241A10] px-3.5 py-2 text-[12px] text-[#D99B38]">
            <div className="flex items-center gap-2">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
              <span>{errorMsg ?? snapshot?.warning}</span>
            </div>
            <button
              type="button"
              onClick={() => void loadCategory(league, selectedCategory, true)}
              className="rounded-[3px] border border-[#6E5D42] bg-[#1A140F] px-2.5 py-0.5 text-[11px] font-medium text-[#EDE5D5] hover:bg-[#2A2117]"
            >
              Retry
            </button>
          </div>
        )}

        {/* Dense Sortable Table matching 02_economy.png */}
        <div className="mt-4 flex min-h-0 flex-1 flex-col overflow-hidden">
          <div className="grid grid-cols-[1fr_152px_112px_176px_64px] items-center gap-3 border-b border-[#2A251F] px-3 pb-2.5 text-[12px] font-medium text-[#857C6E]">
            <button
              type="button"
              onClick={() => handleSort("item")}
              className="text-left transition-colors hover:text-[#EDE5D5]"
            >
              Item{renderSortIcon("item")}
            </button>
            <button
              type="button"
              onClick={() => handleSort("price")}
              className="text-right transition-colors hover:text-[#EDE5D5]"
            >
              Price{renderSortIcon("price")}
            </button>
            <button
              type="button"
              onClick={() => handleSort("volume")}
              className="text-right transition-colors hover:text-[#EDE5D5]"
            >
              24h Volume{renderSortIcon("volume")}
            </button>
            <button
              type="button"
              onClick={() => handleSort("history")}
              className="text-center transition-colors hover:text-[#EDE5D5]"
            >
              History{renderSortIcon("history")}
            </button>
            <span className="text-center">Actions</span>
          </div>

          {/* Table Rows Body */}
          <div className="mt-2 flex-1 space-y-1.5 overflow-y-auto pr-1 pb-2">
            {isLoading && !snapshot ? (
              Array.from({ length: 10 }).map((_, idx) => (
                <div
                  key={idx}
                  className="grid h-[52px] grid-cols-[1fr_152px_112px_176px_64px] items-center gap-3 rounded-[4px] border border-[#2A251F]/60 bg-[#161412] px-3 animate-pulse"
                >
                  <div className="flex items-center gap-3">
                    <div className="h-[36px] w-[36px] rounded-[4px] bg-[#1F1C18]" />
                    <div className="h-3.5 w-40 rounded bg-[#1F1C18]" />
                  </div>
                  <div className="ml-auto h-3.5 w-16 rounded bg-[#1F1C18]" />
                  <div className="ml-auto h-3.5 w-12 rounded bg-[#1F1C18]" />
                  <div className="ml-auto h-4 w-28 rounded bg-[#1F1C18]" />
                  <div className="mx-auto h-7 w-7 rounded bg-[#1F1C18]" />
                </div>
              ))
            ) : filteredAndSorted.length === 0 ? (
              crossCategoryMatches.length > 0 && searchQuery.trim() ? (
                <div className="mt-1 flex items-center justify-between rounded-[4px] border border-[#2A251F] bg-[#161412]/90 px-3.5 py-2.5 text-[12px] text-[#C5BCB0]">
                  <span>
                    No matches for <strong className="text-[#EDE5D5]">&ldquo;{searchQuery.trim()}&rdquo;</strong> in{" "}
                    <span className="text-[#EDE5D5]">{activeCategory.label}</span>.
                  </span>
                  <button
                    type="button"
                    onClick={() => setSearchQuery("")}
                    className="rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 py-0.5 text-[11px] text-[#857C6E] transition-colors hover:border-[#4A4033] hover:text-[#EDE5D5]"
                  >
                    Clear filter
                  </button>
                </div>
              ) : (
                <div className="mt-2 flex min-h-[260px] flex-col items-center justify-center rounded-[4px] border border-[#2A251F] bg-[#161412]/90 px-6 text-center">
                  <h2 className="font-display text-[16px] font-semibold text-[#EDE5D5]">
                    {selectedCategory === "favorites"
                      ? "No Favorited Items Yet"
                      : searchQuery.trim()
                        ? `No Matches for "${searchQuery}"`
                        : `No Live Listings in ${activeCategory.label}`}
                  </h2>
                  <p className="mt-1.5 max-w-[430px] text-[12.5px] leading-relaxed text-[#857C6E]">
                    {selectedCategory === "favorites"
                      ? "Bookmark any currency, fragment, rune, or gem in the Economy table to pin it here and on your Home screen."
                      : searchQuery.trim()
                        ? crossWarming
                          ? "Scanning other market categories for matches..."
                          : "Try clearing your search query or switching to another category."
                        : `poe.ninja currently reports 0 active exchange listings for ${activeCategory.label} in ${league}.`}
                  </p>
                  {selectedCategory === "favorites" && (
                    <button
                      type="button"
                      onClick={() => setSelectedCategory("currency")}
                      className="mt-3.5 rounded-[3px] border border-[#6E5D42] bg-[#1F1C18] px-3.5 py-1.5 text-[12px] font-medium text-[#EDE5D5] transition-colors hover:bg-[#3E362A]/70"
                    >
                      Browse Currency
                    </button>
                  )}
                </div>
              )
            ) : (
              filteredAndSorted.map((row) => {
                const formatted = resolveEconomyRowPrice(row, denominator);
                const isFav =
                  favoriteKeySet.has(`${row.id}::${row.category}`) ||
                  favoriteKeySet.has(row.id);
                const isNeutralChange = Math.abs(row.change7dPercent) < 0.005;
                const isPositiveChange = row.change7dPercent > 0;
                const rowTintStyle = isNeutralChange
                  ? { background: "#161412" }
                  : isPositiveChange
                    ? {
                        background:
                          "linear-gradient(90deg, rgba(46, 108, 56, 0.20) 0%, rgba(26, 56, 33, 0.14) 55%, rgba(18, 34, 22, 0.09) 100%), #131210",
                      }
                    : {
                        background:
                          "linear-gradient(90deg, rgba(124, 42, 42, 0.20) 0%, rgba(68, 24, 24, 0.14) 55%, rgba(36, 17, 17, 0.09) 100%), #131210",
                      };
                const rowBorderCls = isNeutralChange
                  ? "border-[#25211B] hover:border-[#4A4033]"
                  : isPositiveChange
                    ? "border-[#233627] hover:border-[#3A5F41]"
                    : "border-[#382323] hover:border-[#603636]";
                const iconColCls = isNeutralChange
                  ? "bg-[#221F1B]"
                  : isPositiveChange
                    ? "bg-[#242D23]/90"
                    : "bg-[#2C201F]/90";

                return (
                  <div
                    key={`${row.category}::${row.id}`}
                    style={rowTintStyle}
                    className={`grid h-[54px] grid-cols-[1fr_152px_112px_176px_64px] items-center gap-3 overflow-hidden rounded-[4px] border pr-3 pl-0 transition-colors ${rowBorderCls}`}
                  >
                    {/* Seamless Full-Height Tinted Left Icon Column + Name */}
                    <div className="flex h-full min-w-0 items-center gap-3.5">
                      <div
                        className={`flex h-full w-[56px] shrink-0 items-center justify-center ${iconColCls}`}
                      >
                        <AssetImage
                          src={row.iconUrl}
                          alt={row.name}
                          width={34}
                          height={34}
                          className="h-[34px] w-[34px] object-contain drop-shadow-[0_2px_4px_rgba(0,0,0,0.9)]"
                          fallback={<Gem className="h-4 w-4 text-[#6E5D42]" />}
                        />
                      </div>
                      <span className="truncate text-[13.5px] font-medium text-[#EDE5D5]">
                        {row.name}
                      </span>
                    </div>

                    {/* Price: Forward (`7.83K [Div]`) or Reverse (`1.84 ↔ 1 [Div]`) */}
                    <div
                      title={buildPriceTooltip(row)}
                      className="flex items-center justify-end gap-1.5 text-[13px] font-semibold text-[#EDE5D5] tabular-nums"
                    >
                      {formatted.mode === "forward" ? (
                        <>
                          <span>{formatted.text}</span>
                          <CurrencyGlyph kind={formatted.currency} size={17} />
                        </>
                      ) : (
                        <>
                          <span>{formatted.text}</span>
                          <span className="text-[11px] font-normal text-[#857C6E]">↔</span>
                          <span>1</span>
                          <CurrencyGlyph kind={formatted.currency} size={17} />
                        </>
                      )}
                    </div>

                    {/* 24h Volume */}
                    <div
                      title={`Est. 24h units traded · Hourly value: ${formatCompactNumber(row.volumePrimaryHourly)} Div/hr`}
                      className="text-right text-[12.5px] font-medium text-[#C5BCB0] tabular-nums"
                    >
                      {formatVolume24h(row.volume24h)}
                    </div>

                    {/* 7-day Sparkline + % */}
                    <div className="flex justify-end">
                      <SparklinePlaceholder
                        points={row.sparklinePoints}
                        deltaPercent={row.change7dPercent}
                      />
                    </div>

                    {/* Favorite Bookmark Action */}
                    <div className="flex justify-center">
                      <button
                        type="button"
                        aria-label={
                          isFav
                            ? `Remove ${row.name} from favorites`
                            : `Add ${row.name} to favorites`
                        }
                        aria-pressed={isFav}
                        onClick={() => void toggleFavorite(row, league)}
                        className={`flex h-[30px] w-[30px] items-center justify-center rounded-[4px] border transition-colors ${
                          isFav
                            ? "border-[#8C7653] bg-[#3E362A]/75 text-[#E8C882]"
                            : "border-[#2A251F] bg-[#141210] text-[#857C6E] hover:border-[#4A4033] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                        }`}
                      >
                        <Bookmark
                          className={`h-3.5 w-3.5 ${isFav ? "fill-[#E8C882]" : ""}`}
                        />
                      </button>
                    </div>
                  </div>
                );
              })
            )}

            {/* Cross-Category Fallback Section (never a dead end when searching on another tab) */}
            {searchQuery.trim().length >= 2 && crossCategoryMatches.length > 0 && (
              <div className="mt-4 rounded-[4px] border border-[#4A4033] bg-[#141210] p-3">
                <div className="mb-2 flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="font-display text-[12.5px] font-semibold tracking-wide text-[#EDE5D5]">
                      Matches in Other Categories
                    </span>
                    <span className="rounded-[2px] border border-[#2A251F] bg-[#161412] px-1.5 py-0.2 text-[10.5px] text-[#C2A677] tabular-nums">
                      {crossCategoryMatches.length}
                    </span>
                  </div>
                  {crossWarming && (
                    <span className="text-[11px] text-[#857C6E]">
                      Scanning remaining categories...
                    </span>
                  )}
                </div>
                <div className="grid grid-cols-1 gap-1.5 lg:grid-cols-2">
                  {crossCategoryMatches.map((m, idx) => {
                    const useDiv = m.priceDivine >= 1;
                    const priceText = useDiv
                      ? m.priceDivine >= 100
                        ? formatCompactNumber(m.priceDivine)
                        : m.priceDivine.toFixed(m.priceDivine >= 10 ? 1 : 2).replace(/\.00$/, "")
                      : m.priceExalt && m.priceExalt > 0
                        ? m.priceExalt >= 100
                          ? formatCompactNumber(m.priceExalt)
                          : m.priceExalt.toFixed(m.priceExalt >= 10 ? 1 : 2).replace(/\.00$/, "")
                        : null;
                    const hasDelta = !m.isUnique && Math.abs(m.change7dPercent) >= 0.05;
                    const posDelta = m.change7dPercent > 0;

                    return (
                      <button
                        key={`${m.category}::${m.id}::${idx}`}
                        type="button"
                        onClick={() => {
                          if (m.isUnique) {
                            if (m.tradeUrl) void openTradeUrlExternal(m.tradeUrl);
                            return;
                          }
                          jumpToItem(league, m.category, m.name);
                        }}
                        className="flex items-center justify-between gap-2.5 rounded-[4px] border border-[#2A251F] bg-[#161412] px-2.5 py-1.5 text-left transition-colors hover:border-[#6E5D42] hover:bg-[#1F1C18]"
                      >
                        <div className="flex min-w-0 items-center gap-2.5">
                          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[3px] bg-[#221F1B]">
                            <AssetImage
                              src={m.iconUrl}
                              alt={m.name}
                              width={22}
                              height={22}
                              className="h-[22px] w-[22px] object-contain"
                              fallback={<Gem className="h-3.5 w-3.5 text-[#6E5D42]" />}
                            />
                          </div>
                          <div className="min-w-0">
                            <div
                              className={`truncate text-[12.5px] font-medium ${
                                m.isUnique ? "text-[#AF6025]" : "text-[#EDE5D5]"
                              }`}
                            >
                              {m.name}
                            </div>
                            <div className="text-[10.5px] text-[#857C6E]">{m.categoryLabel}</div>
                          </div>
                        </div>

                        <div className="flex shrink-0 items-center gap-2 tabular-nums">
                          {hasDelta && (
                            <span
                              className={`text-[11px] font-medium ${
                                posDelta ? "text-[#74DF84]" : "text-[#E05A5A]"
                              }`}
                            >
                              {posDelta ? "+" : ""}
                              {m.change7dPercent.toFixed(1)}%
                            </span>
                          )}
                          {priceText && (
                            <span className="flex items-center gap-1 text-[12px] font-semibold text-[#EDE5D5]">
                              <span>{priceText}</span>
                              <CurrencyGlyph kind={useDiv ? "divine" : "exalt"} size={14} />
                            </span>
                          )}
                          {m.isUnique && m.tradeUrl && (
                            <ExternalLink className="h-3 w-3 text-[#C2A677]" />
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
