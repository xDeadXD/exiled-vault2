import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  ArrowLeft,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Coins,
  ExternalLink,
  Eye,
  HelpCircle,
  Layers,
  Loader2,
  LogIn,
  MessageSquare,
  RefreshCw,
  Scale,
  ShieldAlert,
  SlidersHorizontal,
} from "lucide-react";
import {
  PoeButton,
  PoeCloseButton,
  PoeDivider,
  PoeHeaderBanner,
  PoeInputWell,
  PoePanel,
  PoePlate,
  PoeTabBar,
} from "@/components/poe2";
import "@/components/poe2/pricecheck.css";
import { CurrencyConverterWidget } from "@/components/economy/CurrencyConverterWidget";
import { PoEItemNameplate } from "@/components/items/PoEItemNameplate";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { CurrencyExchangeCard } from "@/components/pricecheck/CurrencyExchangeCard";
import { ModHoverCard, type ModHoverAnchor } from "@/components/pricecheck/ModHoverCard";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { FlatSelect } from "@/components/ui/FlatSelect";
import { globalTrade2SearchOriginForLocale } from "@/lib/clipboardLocales";
import { openComplexQueryWithJson } from "@/lib/complexQuery";
import { formatCompactNumber } from "@/lib/formatPrice";
import {
  buildPriceCheckTradeJson,
  buildSafeTradeSiteUrlForLocale,
  copyTextToClipboard,
  loadDevSampleFixtures,
  openTradeUrlExternal,
  syncTradeStaticData,
  type DevSampleFixture,
} from "@/lib/priceCheck";
import { isTauriRuntime, type HudInteractiveRect } from "@/lib/tauri";
import { sanitizeUserError } from "@/lib/errors";
import { useAppStore } from "@/store/useAppStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import {
  RANGE_AUTO_SEARCH_DEBOUNCE_MS,
  usePriceCheckStore,
  type PriceCheckPresetId,
} from "@/store/usePriceCheckStore";
import type {
  ModScoreDetail,
  ParsedItemMod,
  ParsedPoe2Item,
  PriceCheckFilterState,
  PriceCheckListedAge,
  PriceCheckSaleMode,
  PriceCheckTriState,
  TradeListingRow,
  WaystoneModDangerMatch,
} from "@/types/app";

interface PriceCheckPopupProps {
  x: number;
  y: number;
  league: string;
  hotkeyLabel: string;
  initialRawText?: string | null;
  triggerNonce?: number;
  dimBackdrop?: boolean;
  onInteractiveRectsChange?: (rects: HudInteractiveRect[]) => void;
  onPointerDraggingChange?: (dragging: boolean) => void;
  onClose: () => void;
}

type DisplayCurrencyPref = "auto" | "exalt" | "divine";
type ResizeDir = "e" | "w" | "s" | "se" | "sw";

interface SavedPopupSize {
  width: number;
  height: number | null;
}

interface PropertyRowSpec {
  key: string;
  label: string;
  displayValue: string;
  minKey: keyof PriceCheckFilterState;
  maxKey?: keyof PriceCheckFilterState;
  defaultMin?: number;
  defaultMax?: number;
  isInteger?: boolean;
  score5?: number;
  accentValue?: boolean;
  q20Tag?: boolean;
  tooltip?: string;
  section: "meta" | "sockets" | "combat";
}

const EQUIP_SIZE_KEY = "exilevault2.pc_size.equip.v6";
const EXCHANGE_SIZE_KEY = "exilevault2.pc_size.exchange.v1";

function loadSavedSize(key: string, fallbackWidth: number): SavedPopupSize {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return { width: fallbackWidth, height: null };
    const parsed = JSON.parse(raw) as Partial<SavedPopupSize>;
    const width =
      typeof parsed.width === "number" && Number.isFinite(parsed.width)
        ? Math.round(parsed.width)
        : fallbackWidth;
    const height =
      typeof parsed.height === "number" && Number.isFinite(parsed.height)
        ? Math.round(parsed.height)
        : null;
    return { width, height };
  } catch {
    return { width: fallbackWidth, height: null };
  }
}

function savePopupSize(key: string, size: SavedPopupSize): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(size));
  } catch {
    // ignore storage errors
  }
}

const CURRENCY_SLUG_NAME_ALIASES: Record<string, string[]> = {
  "vaal orb": ["vaal"],
  "regal orb": ["regal"],
  "orb of alchemy": ["alch", "alchemy"],
  "orb of augmentation": ["aug", "augment"],
  "orb of transmutation": ["transmute"],
  "orb of chance": ["chance"],
  "artificer's orb": ["artificer"],
  "gemcutter's prism": ["gcp"],
  "mirror of kalandra": ["mirror"],
  "fracturing orb": ["fracturing"],
  "chaos orb": ["chaos"],
  "exalted orb": ["exalt", "exalted"],
  "divine orb": ["divine"],
  "orb of annulment": ["annul"],
};

function currencySlugToKind(slug: string): CurrencyKind | null {
  const s = slug.trim().toLowerCase();
  if (s === "divine") return "divine";
  if (s === "exalt" || s === "exalted") return "exalt";
  if (s === "chaos") return "chaos";
  if (s === "annul") return "annul";
  if (s === "mirror") return "mirror";
  return null;
}

function toHoverRect(el: HTMLElement): ModHoverAnchor["rect"] {
  const r = el.getBoundingClientRect();
  return {
    top: r.top,
    bottom: r.bottom,
    left: r.left,
    right: r.right,
    width: r.width,
    height: r.height,
  };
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

function extractRequiresLevel(item: ParsedPoe2Item): number | null {
  if (item.requiresLevel !== null && item.requiresLevel !== undefined && item.requiresLevel > 0) {
    return item.requiresLevel;
  }
  for (const req of item.requirements ?? []) {
    const m = req.match(/level\s*:?\s*(\d+)/i);
    if (m) {
      const n = Number.parseInt(m[1], 10);
      if (Number.isFinite(n) && n > 0) return n;
    }
  }
  return null;
}

function scoreColorClass(score5: number): string {
  if (score5 >= 4.0) return "text-[#EAE0CC]";
  if (score5 >= 3.0) return "text-[#C9C0B0]";
  if (score5 >= 1.5) return "text-[#9A9082]";
  return "text-[#6E665B]";
}

function MergeBranchIcon() {
  return (
    <svg
      width="12"
      height="12"
      viewBox="0 0 12 12"
      fill="none"
      aria-hidden="true"
      className="inline-block shrink-0 text-[#B8AA92]"
    >
      <path
        d="M6 1.5V6.2M6 1.5L3.6 3.9M6 1.5L8.4 3.9M6 6.2L2.7 10.5M6 6.2L9.3 10.5"
        stroke="currentColor"
        strokeWidth="1.25"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function renderTierBadge(
  mod: ParsedItemMod,
  isUnique: boolean,
  forceExplicitView = false,
): { text: string; colorClass: string } {
  if (isUnique) {
    const hasVariableRange = mod.rollRanges.some((r) => Math.abs(r.max - r.min) > 1e-6);
    if (
      hasVariableRange &&
      mod.rollPercentile !== null &&
      mod.rollPercentile !== undefined &&
      Number.isFinite(mod.rollPercentile)
    ) {
      return {
        text: `${Math.round(mod.rollPercentile)}%`,
        colorClass: "text-[#B47AEA]",
      };
    }
    if (mod.group === "desecrated") return { text: "D", colorClass: "text-[#60C060]" };
    if (mod.group === "enchant") return { text: "En", colorClass: "text-[#B8DAF2]" };
    if (mod.group === "crafted") return { text: "C", colorClass: "text-[#B8DAF2]" };
    if (mod.group === "implicit") return { text: "Im", colorClass: "text-[#8888FF]" };
    return { text: "", colorClass: "" };
  }

  if (mod.group === "crafted") {
    return {
      text: mod.tier !== null ? `C${mod.tier}` : "C",
      colorClass: "text-[#B8DAF2]",
    };
  }
  if (mod.group === "enchant") {
    return { text: "En", colorClass: "text-[#B8DAF2]" };
  }
  if (mod.isBonded) return { text: "B", colorClass: "text-[#B8DAF2]" };
  if (mod.group === "rune") return { text: "R", colorClass: "text-[#C8C8C8]" };
  if (mod.group === "skill") return { text: "Sk", colorClass: "text-[#7F7F7F]" };

  if (mod.group === "fractured" && !forceExplicitView) {
    return { text: "F", colorClass: "text-[#A29162]" };
  }
  if (mod.group === "desecrated" && !forceExplicitView) {
    return { text: "D", colorClass: "text-[#60C060]" };
  }

  if (mod.affixKind === "Prefix") {
    return {
      text: mod.tier !== null ? `P${mod.tier}` : "P",
      colorClass: mod.tier === 1 ? "text-[#E67373]" : "text-[#D47A7A]",
    };
  }
  if (mod.affixKind === "Suffix") {
    return {
      text: mod.tier !== null ? `S${mod.tier}` : "S",
      colorClass: "text-[#8888FF]",
    };
  }

  switch (mod.group) {
    case "implicit":
      return { text: "Im", colorClass: "text-[#8888FF]" };
    case "fractured":
      return { text: "F", colorClass: "text-[#A29162]" };
    case "desecrated":
      return { text: "D", colorClass: "text-[#60C060]" };
    default:
      return {
        text: mod.tier !== null ? `T${mod.tier}` : "",
        colorClass: "text-[#8888FF]",
      };
  }
}

function renderMergedTierTokens(label: string) {
  const parts = label.split("+").map((p) => p.trim());
  return (
    <span className="inline-flex items-center justify-center gap-[1px] whitespace-nowrap text-[9px] font-semibold tabular-nums">
      {parts.map((tok, i) => {
        const cls = tok.startsWith("P")
          ? "text-[#E67373]"
          : tok.startsWith("S")
            ? "text-[#8888FF]"
            : tok.startsWith("C")
              ? "text-[#B8DAF2]"
              : tok === "F"
                ? "text-[#A29162]"
                : tok === "D"
                  ? "text-[#60C060]"
                  : "text-[#A7B5D4]";
        return (
          <span key={`${tok}-${i}`} className="inline-flex items-center gap-[1px]">
            {i > 0 && <span className="text-[#7F7F7F]">+</span>}
            <span className={cls}>{tok}</span>
          </span>
        );
      })}
    </span>
  );
}

function getModButtonStyle(
  mod: ParsedItemMod,
  opts: {
    matched: boolean;
    enabled: boolean;
    coveredCross: boolean;
    isDeadly: boolean;
    isCaution: boolean;
    forceExplicitView?: boolean;
  },
): string {
  const { matched, enabled, coveredCross, isDeadly, isCaution, forceExplicitView } = opts;

  if (mod.group === "rune") {
    if (!matched) {
      return mod.isBonded
        ? "cursor-default border-transparent bg-transparent text-[#B8DAF2]/80"
        : "cursor-default border-transparent bg-transparent text-[#C8C8C8]/80";
    }
    if (enabled) {
      return "border-[#5280A6] bg-[#14202C] text-[#CBE6FA]";
    }
    return mod.isBonded
      ? "border-transparent bg-transparent text-[#B8DAF2] hover:bg-[#141C24]"
      : "border-transparent bg-transparent text-[#C8C8C8] hover:bg-[#1A1815]";
  }
  if (mod.group === "skill") {
    if (!matched) {
      return "cursor-default border-transparent bg-transparent text-[#7F7F7F]";
    }
    if (enabled) {
      return "border-[#5280A6] bg-[#14202C] text-[#CBE6FA]";
    }
    return "border-transparent bg-transparent text-[#B5C4D4] hover:bg-[#141C24]";
  }
  if (isDeadly) {
    return enabled
      ? "border-[#B03E3E] bg-[#361517] text-[#FFD8D8]"
      : "border-[#632626] bg-[#211112] text-[#F2A6A6] hover:border-[#8C3737]";
  }
  if (isCaution) {
    return enabled
      ? "border-[#A6742B] bg-[#32230F] text-[#FFECB8]"
      : "border-[#59411A] bg-[#1E170C] text-[#F2CD88] hover:border-[#7E5B24]";
  }

  const effectiveGroup = forceExplicitView ? "explicit" : mod.group;
  switch (effectiveGroup) {
    case "fractured":
      return enabled
        ? "border-[#8A774C] bg-[#221D13] text-[#C2AE7A]"
        : !matched
          ? "cursor-default border-transparent bg-transparent text-[#A29162]/85"
          : "border-transparent bg-transparent text-[#A29162] hover:bg-[#191610]";
    case "desecrated":
      return enabled
        ? "border-[#3E7E3E] bg-[#132213] text-[#80DF80]"
        : !matched
          ? "cursor-default border-transparent bg-transparent text-[#60C060]/85"
          : "border-transparent bg-transparent text-[#60C060] hover:bg-[#121C12]";
    case "crafted":
    case "enchant":
      return enabled
        ? "border-[#5280A6] bg-[#14202C] text-[#CBE6FA]"
        : !matched
          ? "cursor-default border-transparent bg-transparent text-[#B8DAF2]/85"
          : "border-transparent bg-transparent text-[#B8DAF2] hover:bg-[#141C24]";
    default:
      if (!matched) {
        return "cursor-default border-transparent bg-transparent text-[#9E9E9E]";
      }
      if (enabled) {
        return "border-[#4A539E] bg-[#161A30] text-[#9E9EFF]";
      }
      if (coveredCross) {
        return "border-transparent bg-transparent text-[#7F7F7F] hover:text-[#C8C8C8]";
      }
      return "border-transparent bg-transparent text-[#8888FF] hover:bg-[#141622]";
  }
}

function renderModTextContent(mod: ParsedItemMod) {
  const clean = mod.text.replace(/\n/g, " ");
  if (mod.group === "skill") {
    const colonIdx = clean.indexOf(":");
    if (colonIdx > 0 && colonIdx < clean.length - 1) {
      const prefix = clean.slice(0, colonIdx + 1);
      const skillName = clean.slice(colonIdx + 1).trim();
      return (
        <span className="line-clamp-2">
          <span className="text-[#7F7F7F]">{prefix} </span>
          <span className="text-[#8888FF]">{skillName}</span>
        </span>
      );
    }
  }
  return <span className="line-clamp-2">{clean}</span>;
}

function renderScoreBreakdown(breakdown?: string | null, score5?: number) {
  if (breakdown) {
    const parts = breakdown.split("+").map((p) => p.trim());
    return (
      <span className="inline-flex items-center justify-end gap-0.5 whitespace-nowrap text-[9.5px] font-medium tabular-nums">
        {parts.map((tok, i) => {
          const v = Number.parseFloat(tok);
          return (
            <span key={`${tok}-${i}`} className="inline-flex items-center gap-0.5">
              {i > 0 && <span className="text-[#6E665B]">+</span>}
              <span className={Number.isFinite(v) ? scoreColorClass(v) : "text-[#9A9082]"}>
                {tok}
              </span>
            </span>
          );
        })}
      </span>
    );
  }
  if (score5 !== undefined && score5 > 0) {
    return (
      <span className={`text-[10.5px] font-medium tabular-nums ${scoreColorClass(score5)}`}>
        {score5.toFixed(1)}
      </span>
    );
  }
  return null;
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

export function PriceCheckPopup({
  x,
  y,
  league,
  hotkeyLabel,
  initialRawText,
  triggerNonce = 0,
  dimBackdrop = false,
  onInteractiveRectsChange,
  onPointerDraggingChange,
  onClose,
}: PriceCheckPopupProps) {
  const developerMode = useAppStore((s) => s.settings.developerMode);
  const parsedItem = usePriceCheckStore((s) => s.parsedItem);
  const sourceLocale = usePriceCheckStore((s) => s.sourceLocale);
  const localeWarning = usePriceCheckStore((s) => s.localeWarning);
  const couldValue = usePriceCheckStore((s) => s.couldValue);
  const waystoneDanger = usePriceCheckStore((s) => s.waystoneDanger);
  const exchangeUnavailable = usePriceCheckStore((s) => s.exchangeUnavailable);
  const canUseWeightedSum = usePriceCheckStore((s) => s.canUseWeightedSum);
  const quickValuation = usePriceCheckStore((s) => s.quickValuation);
  const unidentifiedCandidates = usePriceCheckStore((s) => s.unidentifiedCandidates);
  const selectedUnidentifiedUnique = usePriceCheckStore((s) => s.selectedUnidentifiedUnique);
  const unidentifiedSearchAny = usePriceCheckStore((s) => s.unidentifiedSearchAny);
  const filters = usePriceCheckStore((s) => s.filters);
  const activePreset = usePriceCheckStore((s) => s.activePreset);
  const dirtyFilters = usePriceCheckStore((s) => s.dirtyFilters);
  const parsing = usePriceCheckStore((s) => s.parsing);
  const searching = usePriceCheckStore((s) => s.searching);
  const searchStartedAtMs = usePriceCheckStore((s) => s.searchStartedAtMs);
  const rateLimitUntilMs = usePriceCheckStore((s) => s.rateLimitUntilMs);
  const result = usePriceCheckStore((s) => s.result);
  const resultLocale = usePriceCheckStore((s) => s.resultLocale);
  const error = usePriceCheckStore((s) => s.error);

  const parseAndCheck = usePriceCheckStore((s) => s.parseAndCheck);
  const updateFilters = usePriceCheckStore((s) => s.updateFilters);
  const updateFiltersAndSearch = usePriceCheckStore((s) => s.updateFiltersAndSearch);
  const updateModFilter = usePriceCheckStore((s) => s.updateModFilter);
  const toggleCombinedMod = usePriceCheckStore((s) => s.toggleCombinedMod);
  const updateCombinedMod = usePriceCheckStore((s) => s.updateCombinedMod);
  const relaxAllFilters = usePriceCheckStore((s) => s.relaxAllFilters);
  const applyPreset = usePriceCheckStore((s) => s.applyPreset);
  const selectUnidentifiedUnique = usePriceCheckStore((s) => s.selectUnidentifiedUnique);
  const searchAnyUnidentifiedUnique = usePriceCheckStore((s) => s.searchAnyUnidentifiedUnique);
  const reopenUnidentifiedPicker = usePriceCheckStore((s) => s.reopenUnidentifiedPicker);
  const runSearch = usePriceCheckStore((s) => s.runSearch);
  const cancelSearch = usePriceCheckStore((s) => s.cancelSearch);

  const [nowMs, setNowMs] = useState(() => Date.now());
  const [candidateArtRetry, setCandidateArtRetry] = useState<Record<string, number>>({});
  const [candidateArtUnavailable, setCandidateArtUnavailable] = useState<Record<string, boolean>>({});

  useEffect(() => {
    if (!searching && rateLimitUntilMs === null) return;
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 250);
    return () => window.clearInterval(id);
  }, [searching, rateLimitUntilMs]);

  useEffect(() => {
    return () => {
      usePriceCheckStore.getState().resetSession();
    };
  }, []);

  const handleClose = () => {
    usePriceCheckStore.getState().resetSession();
    onClose();
  };

  const showCancelButton = Boolean(
    searching && searchStartedAtMs !== null && nowMs - searchStartedAtMs >= 2500,
  );
  const rateLimitRemainingSecs =
    rateLimitUntilMs !== null ? Math.max(0, Math.ceil((rateLimitUntilMs - nowMs) / 1000)) : 0;
  const hasRateLimitBanner = rateLimitUntilMs !== null;

  const [pasteOpen, setPasteOpen] = useState(false);
  const [pasteDraft, setPasteDraft] = useState("");
  const [showHiddenMods, setShowHiddenMods] = useState(false);
  const [forceTradeOnExchange, setForceTradeOnExchange] = useState(false);
  const [hoverAnchor, setHoverAnchor] = useState<ModHoverAnchor | null>(null);
  const [displayCurr, setDisplayCurr] = useState<DisplayCurrencyPref>("auto");
  const [converterOpen, setConverterOpen] = useState(false);
  const [copiedListingId, setCopiedListingId] = useState<string | null>(null);
  const [devSamples, setDevSamples] = useState<DevSampleFixture[]>([]);

  const dialogRef = useRef<HTMLDivElement>(null);

  const currencySnap = useEconomyStore((s) => s.categories[categoryCacheKey(league, "currency")]);
  const loadEconomyCategory = useEconomyStore((s) => s.loadCategory);

  useEffect(() => {
    if (league && (!currencySnap || currencySnap.isStale || Date.now() / 1000 - currencySnap.fetchedAt >= 1800)) {
      void loadEconomyCategory(league, "currency", false);
    }
  }, [league, loadEconomyCategory, triggerNonce]);

  const currencyIconBySlug = useMemo(() => {
    const map = new Map<string, string>();
    if (!currencySnap) return map;
    for (const row of currencySnap.items) {
      if (!row.iconUrl) continue;
      const nameLow = row.name.toLowerCase();
      map.set(row.id.toLowerCase(), row.iconUrl);
      map.set(nameLow, row.iconUrl);
      const aliases = CURRENCY_SLUG_NAME_ALIASES[nameLow];
      if (aliases) {
        for (const a of aliases) map.set(a, row.iconUrl);
      }
    }
    return map;
  }, [currencySnap]);

  const leagueRef = useRef(league);
  leagueRef.current = league;

  useEffect(() => {
    const trimmed = initialRawText?.trim() ?? "";
    let cancelled = false;

    // Let StrictMode clean up its first mount before starting the single parse for this trigger.
    queueMicrotask(() => {
      if (cancelled) return;

      setShowHiddenMods(false);
      setForceTradeOnExchange(false);
      setHoverAnchor(null);
      if (trimmed) {
        setPasteOpen(false);
        void parseAndCheck(leagueRef.current, trimmed, true);
      } else {
        // An empty trigger opens Paste without reading the clipboard again.
        usePriceCheckStore.getState().resetSession();
        setPasteOpen(true);
      }
    });

    return () => {
      cancelled = true;
    };
  }, [initialRawText, triggerNonce, parseAndCheck]);

  useEffect(() => {
    if (developerMode && !isTauriRuntime()) {
      void loadDevSampleFixtures().then(setDevSamples);
    }
  }, [developerMode]);

  const isExchangeCardMode = Boolean(
    (quickValuation?.isExchangeFastPath || exchangeUnavailable) && !forceTradeOnExchange && !result,
  );
  const isCurrency = parsedItem?.rarity === "Currency";
  const isUnique = parsedItem?.rarity === "Unique";
  const isGem = parsedItem?.rarity === "Gem";
  const isWaystone = Boolean(
    parsedItem && (parsedItem.tradeCategory === "map.waystone" || waystoneDanger?.isWaystone),
  );
  const showUnidentifiedPicker = Boolean(
    parsedItem &&
      parsedItem.rarity === "Unique" &&
      parsedItem.unidentified &&
      unidentifiedCandidates.length > 1 &&
      !selectedUnidentifiedUnique &&
      !unidentifiedSearchAny,
  );
  const canChangeUnidentifiedItem = Boolean(
    parsedItem &&
      parsedItem.rarity === "Unique" &&
      parsedItem.unidentified &&
      unidentifiedCandidates.length > 1 &&
      (Boolean(selectedUnidentifiedUnique) || unidentifiedSearchAny),
  );
  const showScoringCol = !isUnique && !isWaystone && !isGem;

  // Wider TIERING (64px) & SCORING (66px) so 3-part merged tags like "P5 + P7 + S1" & "2.8 + 2.6 + 5.0" never clip
  const gridColsClass = showScoringCol
    ? "grid-cols-[68px_1fr_66px_46px_46px]"
    : "grid-cols-[56px_1fr_46px_46px]";

  // -------------------------------------------------------------------------
  // Moveable + Multi-Edge Resizable Window Geometry (Persisted per mode)
  // -------------------------------------------------------------------------
  const sizeStorageKey = isExchangeCardMode ? EXCHANGE_SIZE_KEY : EQUIP_SIZE_KEY;
  const defaultWidth = isExchangeCardMode ? 464 : 736;
  const minWidth = isExchangeCardMode ? 396 : 510;
  const minHeight = isExchangeCardMode ? 240 : 380;

  const [size, setSize] = useState<SavedPopupSize>(() =>
    loadSavedSize(sizeStorageKey, defaultWidth),
  );
  const [pos, setPos] = useState<{ left: number; top: number }>(() => {
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const w = Math.min(defaultWidth, vw - 24);
    const maxH = Math.max(460, Math.min(Math.round(vh * 0.92), 880));
    return {
      left: Math.max(12, Math.min(Math.round(x), vw - w - 12)),
      top: Math.max(12, Math.min(Math.round(y), Math.max(12, vh - maxH - 12))),
    };
  });
  const [interacting, setInteracting] = useState(false);
  const [refreshingTradeData, setRefreshingTradeData] = useState(false);

  // Reload saved size when toggling between Equipment & Currency Exchange modes
  useEffect(() => {
    const loaded = loadSavedSize(sizeStorageKey, defaultWidth);
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const clampedW = Math.max(minWidth, Math.min(loaded.width, vw - 24));
    const clampedH =
      loaded.height !== null ? Math.max(minHeight, Math.min(loaded.height, vh - 24)) : null;
    setSize({ width: clampedW, height: clampedH });
    setPos((prev) => ({
      left: Math.max(8, Math.min(prev.left, vw - clampedW - 8)),
      top: Math.max(8, Math.min(prev.top, vh - 80)),
    }));
  }, [sizeStorageKey, defaultWidth, minWidth, minHeight]);

  // Re-anchor smoothly near cursor when triggered for a fresh item
  useEffect(() => {
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const w = Math.max(minWidth, Math.min(size.width, vw - 24));
    const estH = size.height ?? Math.min(Math.round(vh * 0.9), 860);
    setPos({
      left: Math.max(12, Math.min(Math.round(x), vw - w - 12)),
      top: Math.max(12, Math.min(Math.round(y), Math.max(12, vh - estH - 12))),
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [x, y, triggerNonce]);

  const activePointerCleanupRef = useRef<(() => void) | null>(null);
  const lastReportedRectsSigRef = useRef("");

  const publishInteractiveRects = useCallback(() => {
    if (!onInteractiveRectsChange) return;
    const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
    const padCss = 6;
    const rects: HudInteractiveRect[] = [];

    const pushEl = (widgetId: string, el: HTMLElement | null) => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) return;
      rects.push({
        widgetId,
        x: Math.round((r.left - padCss) * dpr),
        y: Math.round((r.top - padCss) * dpr),
        width: Math.round((r.width + padCss * 2) * dpr),
        height: Math.round((r.height + padCss * 2) * dpr),
      });
    };

    pushEl("price_check_popup", dialogRef.current);
    if (typeof document !== "undefined") {
      const portals = document.querySelectorAll<HTMLElement>('[role="listbox"]');
      portals.forEach((node, idx) => pushEl(`price_check_listbox_${idx}`, node));
    }

    const sig = rects
      .map((r) => `${r.widgetId}:${r.x},${r.y},${r.width},${r.height}`)
      .join("|");
    if (sig !== lastReportedRectsSigRef.current) {
      lastReportedRectsSigRef.current = sig;
      onInteractiveRectsChange(rects);
    }
  }, [onInteractiveRectsChange]);

  useLayoutEffect(() => {
    if (!onInteractiveRectsChange) return;
    publishInteractiveRects();
    const rafId =
      typeof window !== "undefined"
        ? window.requestAnimationFrame(() => publishInteractiveRects())
        : 0;
    const ro =
      typeof ResizeObserver !== "undefined" && dialogRef.current
        ? new ResizeObserver(() => publishInteractiveRects())
        : null;
    if (ro && dialogRef.current) {
      ro.observe(dialogRef.current);
    }
    const mo =
      typeof MutationObserver !== "undefined" && typeof document !== "undefined"
        ? new MutationObserver(() => publishInteractiveRects())
        : null;
    if (mo && typeof document !== "undefined") {
      mo.observe(document.body, { childList: true, subtree: true });
    }
    return () => {
      if (rafId && typeof window !== "undefined") window.cancelAnimationFrame(rafId);
      ro?.disconnect();
      mo?.disconnect();
    };
  }, [
    publishInteractiveRects,
    onInteractiveRectsChange,
    pos.left,
    pos.top,
    size.width,
    size.height,
    isExchangeCardMode,
    showUnidentifiedPicker,
    pasteOpen,
    converterOpen,
    showHiddenMods,
    parsing,
    result,
  ]);

  useEffect(() => {
    return () => {
      activePointerCleanupRef.current?.();
      activePointerCleanupRef.current = null;
      onPointerDraggingChange?.(false);
      if (onInteractiveRectsChange) {
        lastReportedRectsSigRef.current = "";
        onInteractiveRectsChange([]);
      }
    };
  }, [onInteractiveRectsChange, onPointerDraggingChange]);

  // Keep window listeners as a fallback if WebView2 releases capture outside a handle.
  const trackPointer = (
    e: React.PointerEvent<HTMLDivElement>,
    move: (event: PointerEvent) => void,
    onFinish?: () => void,
  ) => {
    const { currentTarget: handle, pointerId } = e;
    const onMove = (ev: PointerEvent) => {
      if (ev.pointerId === pointerId) move(ev);
    };
    const cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onPointerEnd);
      window.removeEventListener("pointercancel", onPointerEnd);
      window.removeEventListener("blur", finish);
      handle.removeEventListener("lostpointercapture", onPointerEnd);
      if (handle.hasPointerCapture(pointerId)) handle.releasePointerCapture(pointerId);
      activePointerCleanupRef.current = null;
      onPointerDraggingChange?.(false);
    };
    const finish = () => {
      cleanup();
      setInteracting(false);
      onFinish?.();
    };
    const onPointerEnd = (ev: PointerEvent) => {
      if (ev.pointerId === pointerId) finish();
    };
    activePointerCleanupRef.current = cleanup;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onPointerEnd);
    window.addEventListener("pointercancel", onPointerEnd);
    window.addEventListener("blur", finish);
    handle.addEventListener("lostpointercapture", onPointerEnd);
    try {
      handle.setPointerCapture(pointerId);
    } catch {
      // Window listeners still end the interaction if the native pointer has gone away.
    }
  };

  const startDragMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest("button, input, textarea")) return;
    e.preventDefault();
    activePointerCleanupRef.current?.();
    setHoverAnchor(null);
    setInteracting(true);
    onPointerDraggingChange?.(true);

    const startClientX = e.clientX;
    const startClientY = e.clientY;
    const startLeft = pos.left;
    const startTop = pos.top;
    const curW = dialogRef.current?.getBoundingClientRect().width ?? size.width;

    const onMove = (ev: PointerEvent) => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const nextLeft = Math.max(8, Math.min(startLeft + (ev.clientX - startClientX), vw - curW - 8));
      const nextTop = Math.max(8, Math.min(startTop + (ev.clientY - startClientY), vh - 64));
      setPos({ left: Math.round(nextLeft), top: Math.round(nextTop) });
    };

    trackPointer(e, onMove);
  };

  const startResize = (dir: ResizeDir) => (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    activePointerCleanupRef.current?.();
    setHoverAnchor(null);
    setInteracting(true);
    onPointerDraggingChange?.(true);

    const rect = dialogRef.current?.getBoundingClientRect();
    const startW = rect ? rect.width : size.width;
    const startH = rect ? rect.height : (size.height ?? 620);
    const startLeft = pos.left;
    const startTop = pos.top;
    const startClientX = e.clientX;
    const startClientY = e.clientY;

    let latestSize: SavedPopupSize = { width: Math.round(startW), height: size.height };

    const onMove = (ev: PointerEvent) => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const dx = ev.clientX - startClientX;
      const dy = ev.clientY - startClientY;
      const maxW = Math.min(isExchangeCardMode ? 760 : 960, vw - 16);
      const maxH = vh - startTop - 10;

      let nextW = startW;
      let nextLeft = startLeft;
      let nextH: number | null = size.height;

      if (dir.includes("e")) {
        nextW = Math.max(minWidth, Math.min(startW + dx, Math.min(maxW, vw - startLeft - 8)));
      }
      if (dir.includes("w")) {
        const rawW = Math.max(minWidth, Math.min(startW - dx, maxW));
        const candidateLeft = startLeft + (startW - rawW);
        if (candidateLeft >= 8) {
          nextW = rawW;
          nextLeft = candidateLeft;
        } else {
          nextLeft = 8;
          nextW = Math.max(minWidth, startLeft + startW - 8);
        }
      }
      if (dir.includes("s")) {
        nextH = Math.round(Math.max(minHeight, Math.min(startH + dy, Math.max(minHeight, maxH))));
      }

      latestSize = { width: Math.round(nextW), height: nextH };
      setSize(latestSize);
      if (dir.includes("w")) {
        setPos({ left: Math.round(nextLeft), top: startTop });
      }
    };

    trackPointer(e, onMove, () => savePopupSize(sizeStorageKey, latestSize));
  };

  const resetPopupSize = () => {
    const reset: SavedPopupSize = { width: defaultWidth, height: null };
    setSize(reset);
    savePopupSize(sizeStorageKey, reset);
  };

  const scoreDetailByModIndex = useMemo(() => {
    const map = new Map<number, ModScoreDetail>();
    for (const d of couldValue?.modScores ?? []) {
      map.set(d.modIndex, d);
    }
    return map;
  }, [couldValue]);

  const dangerByModIndex = useMemo(() => {
    const map = new Map<number, WaystoneModDangerMatch>();
    for (const m of waystoneDanger?.matches ?? []) {
      map.set(m.modIndex, m);
    }
    return map;
  }, [waystoneDanger]);

  const propScores = couldValue?.propertyScores ?? {};

  const propertyRows = useMemo<PropertyRowSpec[]>(() => {
    if (!parsedItem || isExchangeCardMode || isCurrency) return [];
    const rows: PropertyRowSpec[] = [];

    if (parsedItem.itemLevel !== null) {
      rows.push({
        key: "ilvl",
        label: "Item Level",
        displayValue: String(parsedItem.itemLevel),
        minKey: "minItemLevel",
        maxKey: "maxItemLevel",
        defaultMin: parsedItem.itemLevel,
        isInteger: true,
        section: "meta",
      });
    }

    if (
      parsedItem.unidentified &&
      parsedItem.unidentifiedTier !== null &&
      parsedItem.unidentifiedTier !== undefined &&
      parsedItem.unidentifiedTier > 0
    ) {
      rows.push({
        key: "unid_tier",
        label: "Unidentified Tier",
        displayValue: `Tier ${parsedItem.unidentifiedTier}`,
        minKey: "minUnidentifiedTier",
        maxKey: "maxUnidentifiedTier",
        defaultMin: parsedItem.unidentifiedTier,
        isInteger: true,
        accentValue: true,
        section: "meta",
      });
    }

    const reqLvl = extractRequiresLevel(parsedItem);
    if (reqLvl !== null) {
      rows.push({
        key: "reqlvl",
        label: "Requires Level",
        displayValue: String(reqLvl),
        minKey: "minRequiresLevel",
        maxKey: "maxRequiresLevel",
        defaultMax: reqLvl,
        isInteger: true,
        section: "meta",
      });
    }

    if (!isGem && parsedItem.sockets && parsedItem.sockets > 0) {
      rows.push({
        key: "sockets",
        label: "Rune Sockets",
        displayValue: String(parsedItem.sockets),
        minKey: "minSockets",
        maxKey: "maxSockets",
        defaultMin: parsedItem.sockets,
        defaultMax: parsedItem.sockets,
        isInteger: true,
        score5: propScores.sockets,
        section: "sockets",
      });
    }

    if (parsedItem.quality !== null && parsedItem.quality > 0) {
      rows.push({
        key: "quality",
        label: "Quality",
        displayValue: `+${parsedItem.quality}%`,
        minKey: "minQuality",
        maxKey: "maxQuality",
        defaultMin: parsedItem.quality,
        isInteger: true,
        accentValue: true,
        section: "combat",
      });
    }

    if (parsedItem.weaponStats) {
      const ws = parsedItem.weaponStats;
      if (ws.totalDps > 0) {
        const q20Dps =
          ws.q20Applied && ws.totalDpsQ20 !== null && ws.totalDpsQ20 !== undefined
            ? ws.totalDpsQ20
            : null;
        const showQ20 = q20Dps !== null && Math.abs(q20Dps - ws.totalDps) >= 0.05;
        const effectiveDps = showQ20 ? q20Dps! : ws.totalDps;
        rows.push({
          key: "dps",
          label: "DPS",
          displayValue: showQ20
            ? `${ws.totalDps.toFixed(1)} → ${q20Dps!.toFixed(1)}`
            : ws.totalDps.toFixed(2),
          minKey: "minDps",
          maxKey: "maxDps",
          defaultMin: Number(effectiveDps.toFixed(2)),
          score5: propScores.dps,
          accentValue: true,
          q20Tag: showQ20,
          tooltip: showQ20
            ? "Projected at 20% Quality (Physical Damage scaled) to match Path of Exile 2 Trade listings"
            : undefined,
          section: "combat",
        });
      }
      if (ws.physicalDps > 0) {
        const q20Pdps =
          ws.q20Applied && ws.physicalDpsQ20 !== null && ws.physicalDpsQ20 !== undefined
            ? ws.physicalDpsQ20
            : null;
        const showQ20 = q20Pdps !== null && Math.abs(q20Pdps - ws.physicalDps) >= 0.05;
        const effectivePdps = showQ20 ? q20Pdps! : ws.physicalDps;
        rows.push({
          key: "pdps",
          label: "Physical DPS",
          displayValue: showQ20
            ? `${ws.physicalDps.toFixed(1)} → ${q20Pdps!.toFixed(1)}`
            : ws.physicalDps.toFixed(2),
          minKey: "minPdps",
          maxKey: "maxPdps",
          defaultMin: Number(effectivePdps.toFixed(2)),
          score5: propScores.pdps,
          accentValue: true,
          q20Tag: showQ20,
          tooltip: showQ20
            ? "Projected at 20% Quality to match Path of Exile 2 Trade listings"
            : undefined,
          section: "combat",
        });
      }
      if (ws.elementalDps > 0) {
        rows.push({
          key: "edps",
          label: "Elemental DPS",
          displayValue: ws.elementalDps.toFixed(2),
          minKey: "minEdps",
          maxKey: "maxEdps",
          defaultMin: Number(ws.elementalDps.toFixed(2)),
          score5: propScores.edps,
          accentValue: true,
          section: "combat",
        });
      }
      if (ws.critChance !== null) {
        rows.push({
          key: "crit",
          label: "Critical Hit Chance",
          displayValue: `${ws.critChance.toFixed(2)}%`,
          minKey: "minCrit",
          maxKey: "maxCrit",
          defaultMin: ws.critChance,
          score5: propScores.crit,
          section: "combat",
        });
      }
      if (ws.attacksPerSecond > 0) {
        rows.push({
          key: "aps",
          label: "Attacks per Second",
          displayValue: ws.attacksPerSecond.toFixed(2),
          minKey: "minAps",
          maxKey: "maxAps",
          defaultMin: ws.attacksPerSecond,
          score5: propScores.aps,
          accentValue: true,
          section: "combat",
        });
      }
    }

    if (parsedItem.defenseStats) {
      const d = parsedItem.defenseStats;
      if (d.armour) {
        const rawAr = Math.round(d.armour);
        const q20Ar =
          d.q20Applied && d.armourQ20 !== null && d.armourQ20 !== undefined
            ? Math.round(d.armourQ20)
            : null;
        const showQ20 = q20Ar !== null && q20Ar !== rawAr;
        rows.push({
          key: "ar",
          label: "Armour",
          displayValue: showQ20 ? `${rawAr} → ${q20Ar}` : String(rawAr),
          minKey: "minArmour",
          maxKey: "maxArmour",
          defaultMin: showQ20 ? q20Ar! : rawAr,
          isInteger: true,
          score5: propScores.ar,
          accentValue: true,
          q20Tag: showQ20,
          tooltip: showQ20
            ? "Projected at 20% Quality to match Path of Exile 2 Trade listings"
            : undefined,
          section: "combat",
        });
      }
      if (d.evasion) {
        const rawEv = Math.round(d.evasion);
        const q20Ev =
          d.q20Applied && d.evasionQ20 !== null && d.evasionQ20 !== undefined
            ? Math.round(d.evasionQ20)
            : null;
        const showQ20 = q20Ev !== null && q20Ev !== rawEv;
        rows.push({
          key: "ev",
          label: "Evasion Rating",
          displayValue: showQ20 ? `${rawEv} → ${q20Ev}` : String(rawEv),
          minKey: "minEvasion",
          maxKey: "maxEvasion",
          defaultMin: showQ20 ? q20Ev! : rawEv,
          isInteger: true,
          score5: propScores.ev,
          accentValue: true,
          q20Tag: showQ20,
          tooltip: showQ20
            ? "Projected at 20% Quality to match Path of Exile 2 Trade listings"
            : undefined,
          section: "combat",
        });
      }
      if (d.energyShield) {
        const rawEs = Math.round(d.energyShield);
        const q20Es =
          d.q20Applied && d.energyShieldQ20 !== null && d.energyShieldQ20 !== undefined
            ? Math.round(d.energyShieldQ20)
            : null;
        const showQ20 = q20Es !== null && q20Es !== rawEs;
        rows.push({
          key: "es",
          label: "Energy Shield",
          displayValue: showQ20 ? `${rawEs} → ${q20Es}` : String(rawEs),
          minKey: "minEnergyShield",
          maxKey: "maxEnergyShield",
          defaultMin: showQ20 ? q20Es! : rawEs,
          isInteger: true,
          score5: propScores.es,
          accentValue: true,
          q20Tag: showQ20,
          tooltip: showQ20
            ? "Projected at 20% Quality to match Path of Exile 2 Trade listings"
            : undefined,
          section: "combat",
        });
      }
      if (d.runicWard) {
        const rawW = Math.round(d.runicWard);
        const q20W =
          d.q20Applied && d.runicWardQ20 !== null && d.runicWardQ20 !== undefined
            ? Math.round(d.runicWardQ20)
            : null;
        const showQ20 = q20W !== null && q20W !== rawW;
        rows.push({
          key: "ward",
          label: "Runic Ward",
          displayValue: showQ20 ? `${rawW} → ${q20W}` : String(rawW),
          minKey: "minRunicWard",
          maxKey: "maxRunicWard",
          defaultMin: showQ20 ? q20W! : rawW,
          isInteger: true,
          score5: propScores.ward,
          accentValue: true,
          q20Tag: showQ20,
          tooltip: showQ20
            ? "Projected at 20% Quality to match Path of Exile 2 Trade listings"
            : undefined,
          section: "combat",
        });
      }
      if (d.blockChance) {
        rows.push({
          key: "block",
          label: "Block Chance",
          displayValue: `${d.blockChance}%`,
          minKey: "minBlock",
          maxKey: "maxBlock",
          defaultMin: d.blockChance,
          isInteger: true,
          section: "combat",
        });
      }
      if (d.spirit) {
        rows.push({
          key: "spirit",
          label: "Spirit",
          displayValue: String(Math.round(d.spirit)),
          minKey: "minSpirit",
          maxKey: "maxSpirit",
          defaultMin: Math.round(d.spirit),
          isInteger: true,
          score5: propScores.spirit,
          accentValue: true,
          section: "combat",
        });
      }
    }

    if (parsedItem.waystoneStats && isWaystone) {
      const w = parsedItem.waystoneStats;
      if (w.tier !== null && w.tier !== undefined) {
        rows.push({
          key: "waystone_tier",
          label: "Waystone Tier",
          displayValue: String(w.tier),
          minKey: "minWaystoneTier",
          maxKey: "maxWaystoneTier",
          defaultMin: w.tier,
          isInteger: true,
          section: "combat",
        });
      }
      if (w.revives !== null && w.revives !== undefined) {
        rows.push({
          key: "waystone_revives",
          label: "Revives Available",
          displayValue: String(w.revives),
          minKey: "minWaystoneRevives",
          maxKey: "maxWaystoneRevives",
          defaultMin: w.revives,
          defaultMax: w.revives === 0 ? 0 : undefined,
          isInteger: true,
          section: "combat",
        });
      }
      if (w.itemRarity !== null && w.itemRarity !== undefined) {
        rows.push({
          key: "waystone_iir",
          label: "Item Rarity",
          displayValue: `+${Math.round(w.itemRarity)}%`,
          minKey: "minWaystoneIir",
          maxKey: "maxWaystoneIir",
          defaultMin: Math.round(w.itemRarity),
          isInteger: true,
          accentValue: true,
          section: "combat",
        });
      }
      if (w.packSize !== null && w.packSize !== undefined) {
        rows.push({
          key: "waystone_pack",
          label: "Pack Size",
          displayValue: `+${Math.round(w.packSize)}%`,
          minKey: "minWaystonePackSize",
          maxKey: "maxWaystonePackSize",
          defaultMin: Math.round(w.packSize),
          isInteger: true,
          accentValue: true,
          section: "combat",
        });
      }
      if (w.monsterRarity !== null && w.monsterRarity !== undefined) {
        rows.push({
          key: "waystone_monster_rarity",
          label: "Monster Rarity",
          displayValue: `+${Math.round(w.monsterRarity)}%`,
          minKey: "minWaystoneMonsterRarity",
          maxKey: "maxWaystoneMonsterRarity",
          defaultMin: Math.round(w.monsterRarity),
          isInteger: true,
          accentValue: true,
          section: "combat",
        });
      }
      if (w.monsterEffectiveness !== null && w.monsterEffectiveness !== undefined) {
        rows.push({
          key: "waystone_monster_eff",
          label: "Monster Effectiveness",
          displayValue: `+${Math.round(w.monsterEffectiveness)}%`,
          minKey: "minWaystoneMonsterEffectiveness",
          maxKey: "maxWaystoneMonsterEffectiveness",
          defaultMin: Math.round(w.monsterEffectiveness),
          isInteger: true,
          accentValue: true,
          section: "combat",
        });
      }
      if (w.waystoneDropChance !== null && w.waystoneDropChance !== undefined) {
        rows.push({
          key: "waystone_drop",
          label: "Waystone Drop Chance",
          displayValue: `+${Math.round(w.waystoneDropChance)}%`,
          minKey: "minWaystoneDropChance",
          maxKey: "maxWaystoneDropChance",
          defaultMin: Math.round(w.waystoneDropChance),
          isInteger: true,
          accentValue: true,
          section: "combat",
        });
      }
    }

    if (isGem) {
      if (parsedItem.gemLevel !== null) {
        rows.push({
          key: "gem_level",
          label: "Gem Level",
          displayValue: String(parsedItem.gemLevel),
          minKey: "minGemLevel",
          defaultMin: parsedItem.gemLevel,
          isInteger: true,
          section: "combat",
        });
      }
      if (parsedItem.gemSockets !== null) {
        rows.push({
          key: "gem_sockets",
          label: "Support Sockets",
          displayValue: String(parsedItem.gemSockets),
          minKey: "minGemSockets",
          defaultMin: parsedItem.gemSockets,
          isInteger: true,
          section: "combat",
        });
      }
    }

    return rows;
  }, [parsedItem, isExchangeCardMode, isCurrency, isGem, propScores]);

  const combinedModRows = filters?.combinedMods ?? [];
  // Cross-group merges without a direct stat need the same Count controls as other groups.
  const sameStatMergedRows = useMemo(
    () => combinedModRows.filter((c) => c.isSameStatMerge && (c.singleStatId || c.pseudoStatId)),
    [combinedModRows],
  );
  const crossElementCombinedRows = useMemo(
    () => combinedModRows.filter((c) => !c.isSameStatMerge || !(c.singleStatId || c.pseudoStatId)),
    [combinedModRows],
  );

  const eleResCombinedRow = useMemo(
    () => crossElementCombinedRows.find((c) => c.id === "combined_ele_res") ?? null,
    [crossElementCombinedRows],
  );

  const eleResMemberIndices = useMemo(() => {
    const set = new Set<number>();
    for (const mIdx of eleResCombinedRow?.memberModIndices ?? []) {
      set.add(mIdx);
    }
    return set;
  }, [eleResCombinedRow]);

  const mergedMemberIndices = useMemo(() => {
    const set = new Set<number>();
    for (const c of sameStatMergedRows) {
      for (const mIdx of c.memberModIndices) set.add(mIdx);
    }
    return set;
  }, [sameStatMergedRows]);

  const coveredByEnabledCrossCombined = useMemo(() => {
    const set = new Set<number>();
    for (const c of crossElementCombinedRows) {
      if (c.enabled) {
        for (const mIdx of c.memberModIndices) set.add(mIdx);
      }
    }
    return set;
  }, [crossElementCombinedRows]);

  const isCraftingBaseView = activePreset === "crafting_base";

  const { visibleSameStatRows, hiddenSameStatRows } = useMemo(() => {
    if (isCraftingBaseView) {
      return {
        visibleSameStatRows: sameStatMergedRows.filter((c) => c.enabled),
        hiddenSameStatRows: [] as typeof sameStatMergedRows,
      };
    }
    if (eleResMemberIndices.size === 0) {
      return {
        visibleSameStatRows: sameStatMergedRows,
        hiddenSameStatRows: [] as typeof sameStatMergedRows,
      };
    }
    const vis: typeof sameStatMergedRows = [];
    const hid: typeof sameStatMergedRows = [];
    for (const c of sameStatMergedRows) {
      const coveredByEleRes =
        c.memberModIndices.length > 0 &&
        c.memberModIndices.every((mIdx) => eleResMemberIndices.has(mIdx));
      if (coveredByEleRes && !c.enabled) {
        hid.push(c);
      } else {
        vis.push(c);
      }
    }
    return { visibleSameStatRows: vis, hiddenSameStatRows: hid };
  }, [isCraftingBaseView, sameStatMergedRows, eleResMemberIndices]);

  const visibleCrossCombinedRows = useMemo(
    () =>
      isCraftingBaseView
        ? crossElementCombinedRows.filter((c) => c.enabled)
        : crossElementCombinedRows,
    [isCraftingBaseView, crossElementCombinedRows],
  );

  const { visibleModRows, hiddenModRows } = useMemo(() => {
    if (!parsedItem || !filters) {
      return { visibleModRows: [], hiddenModRows: [] };
    }

    const primaryByModIdx = new Map<number, { fIdx: number; filter: (typeof filters.mods)[number] }>();
    const twinByModIdx = new Map<number, { fIdx: number; filter: (typeof filters.mods)[number] }>();
    const hasExplicitMapping = filters.mods.some(
      (mf) => mf.sourceModIndex !== undefined && mf.sourceModIndex !== null,
    );

    if (hasExplicitMapping) {
      filters.mods.forEach((mf, fIdx) => {
        if (mf.sourceModIndex === undefined || mf.sourceModIndex === null) return;
        if (mf.isFracturedTwin) {
          twinByModIdx.set(mf.sourceModIndex, { fIdx, filter: mf });
        } else {
          primaryByModIdx.set(mf.sourceModIndex, { fIdx, filter: mf });
        }
      });
    } else {
      let cursor = 0;
      for (let modIndex = 0; modIndex < parsedItem.mods.length; modIndex += 1) {
        const mod = parsedItem.mods[modIndex];
        if (mod.statId && cursor < filters.mods.length) {
          primaryByModIdx.set(modIndex, { fIdx: cursor, filter: filters.mods[cursor] });
          cursor += 1;
        }
      }
    }

    const visible: {
      rowKey: string;
      mod: ParsedItemMod;
      modIndex: number;
      filterIdx: number | null;
      filter: (typeof filters.mods)[number] | null;
      scoreDetail: ModScoreDetail | null;
      dangerMatch: WaystoneModDangerMatch | null;
      isExplicitTwinView: boolean;
      isFracturedTwinView: boolean;
    }[] = [];
    const hidden: typeof visible = [];

    for (let modIndex = 0; modIndex < parsedItem.mods.length; modIndex += 1) {
      const mod = parsedItem.mods[modIndex];
      const scoreDetail = scoreDetailByModIndex.get(modIndex) ?? null;
      const dangerMatch = dangerByModIndex.get(modIndex) ?? null;
      const primary = primaryByModIdx.get(modIndex) ?? null;
      const fracTwin = twinByModIdx.get(modIndex) ?? null;

      if (mod.group === "fractured" && fracTwin && primary) {
        // 1. Explicit row (S1..S8 / P1..P8 in #8888FF) for Normal search (Exact / Broad)
        const expRow = {
          rowKey: `${mod.key}-exp`,
          mod,
          modIndex,
          filterIdx: primary.fIdx,
          filter: primary.filter,
          scoreDetail,
          dangerMatch,
          isExplicitTwinView: true,
          isFracturedTwinView: false,
        };
        // 2. Fractured row (F in #A29162) — hidden on Exact/Broad, primary shown on Crafting Base!
        const fracRow = {
          rowKey: `${mod.key}-frac`,
          mod,
          modIndex,
          filterIdx: fracTwin.fIdx,
          filter: fracTwin.filter,
          scoreDetail,
          dangerMatch,
          isExplicitTwinView: false,
          isFracturedTwinView: true,
        };

        if (isCraftingBaseView) {
          visible.push(fracRow);
          if (primary.filter.enabled) visible.push(expRow);
          else hidden.push(expRow);
        } else {
          const coveredByCombinedOrEleRes =
            mergedMemberIndices.has(modIndex) || eleResMemberIndices.has(modIndex);
          if (coveredByCombinedOrEleRes && !primary.filter.enabled) {
            hidden.push(expRow);
          } else {
            visible.push(expRow);
          }
          if (fracTwin.filter.enabled) {
            visible.push(fracRow);
          } else {
            hidden.push(fracRow);
          }
        }
        continue;
      }

      const filterIdx = primary?.fIdx ?? null;
      const filter = primary?.filter ?? null;
      const row = {
        rowKey: mod.key,
        mod,
        modIndex,
        filterIdx,
        filter,
        scoreDetail,
        dangerMatch,
        isExplicitTwinView: false,
        isFracturedTwinView: mod.group === "fractured",
      };

      if (isCraftingBaseView) {
        if (mod.group === "fractured" || Boolean(filter?.enabled)) {
          visible.push(row);
        } else {
          hidden.push(row);
        }
      } else {
        const coveredByCombinedOrEleRes =
          mergedMemberIndices.has(modIndex) || eleResMemberIndices.has(modIndex);
        if (mod.group === "rune" || (coveredByCombinedOrEleRes && !filter?.enabled)) {
          hidden.push(row);
        } else {
          visible.push(row);
        }
      }
    }

    return { visibleModRows: visible, hiddenModRows: hidden };
  }, [
    parsedItem,
    filters,
    scoreDetailByModIndex,
    dangerByModIndex,
    mergedMemberIndices,
    eleResMemberIndices,
    isCraftingBaseView,
  ]);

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

  const displayError = error
    ? sanitizeUserError(error, "Price check request failed.", developerMode)
    : null;
  const tradeWarning = result?.warning
    ? sanitizeUserError(result.warning, "Some listings could not be loaded.", developerMode)
    : null;
  const isTooComplexError = Boolean(
    displayError && displayError.toLowerCase().includes("too complex"),
  );

  const handleOpenLogin = async () => {
    if (isTauriRuntime()) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("auth_open_login_window");
        return;
      } catch {
        // Fallback: open Settings in main window where GGG Login lives
      }
    }
    useAppStore.getState().setActiveRoute("settings");
    handleClose();
  };

  const handleParseDraft = () => {
    if (!pasteDraft.trim()) return;
    setPasteOpen(false);
    setForceTradeOnExchange(false);
    setHoverAnchor(null);
    void parseAndCheck(league, pasteDraft, true);
  };

  const unmatchedModCount = useMemo(() => {
    if (!parsedItem) return 0;
    return parsedItem.mods.filter((m) => !m.statId && m.group !== "skill").length;
  }, [parsedItem]);

  const readOnlyWaystoneMeta = useMemo<{ label: string; value: string }[]>(() => {
    if (!parsedItem?.waystoneStats) return [];
    const w = parsedItem.waystoneStats;
    const out: { label: string; value: string }[] = [];
    if (w.monsterLevel !== null && w.monsterLevel !== undefined) {
      out.push({ label: "Monster Level", value: String(w.monsterLevel) });
    }
    if (w.magicMonsters !== null && w.magicMonsters !== undefined) {
      out.push({ label: "Magic Monsters", value: `+${Math.round(w.magicMonsters)}%` });
    }
    if (w.rareMonsters !== null && w.rareMonsters !== undefined) {
      out.push({ label: "Rare Monsters", value: `+${Math.round(w.rareMonsters)}%` });
    }
    if (w.monsterMagicPackSize !== null && w.monsterMagicPackSize !== undefined) {
      out.push({
        label: "Monster Magic Pack Size",
        value: `+${Math.round(w.monsterMagicPackSize)}%`,
      });
    }
    if (w.delirious !== null && w.delirious !== undefined) {
      out.push({ label: "Delirious", value: `${Math.round(w.delirious)}%` });
    }
    if (w.remainingUses !== null && w.remainingUses !== undefined) {
      out.push({ label: "Remaining Uses", value: String(w.remainingUses) });
    }
    return out;
  }, [parsedItem]);

  const handleOpenCurrentTradeUrl = useCallback(() => {
    if (!parsedItem || !filters) return;
    const currentQueryJson = buildPriceCheckTradeJson(parsedItem, filters, false, sourceLocale);
    const origin = (
      globalTrade2SearchOriginForLocale(sourceLocale) ?? "https://www.pathofexile.com"
    ).replace(/\/+$/, "");
    const canReuseQueryId = Boolean(
      !dirtyFilters &&
        result?.queryId &&
        result.queryJson === currentQueryJson &&
        result.league === league &&
        (resultLocale ?? sourceLocale) === sourceLocale,
    );
    const matchingPublicUrl = canReuseQueryId
      ? `${origin}/trade2/search/poe2/${encodeURIComponent(league)}/${result!.queryId}`
      : "";
    const url = buildSafeTradeSiteUrlForLocale(
      league,
      matchingPublicUrl,
      currentQueryJson,
      sourceLocale,
    );
    void openTradeUrlExternal(url);
  }, [parsedItem, filters, dirtyFilters, result, resultLocale, league, sourceLocale]);

  const handleRefreshTradeDataAndReparse = async () => {
    if (refreshingTradeData) return;
    setRefreshingTradeData(true);
    try {
      await syncTradeStaticData(true, sourceLocale);
      if (parsedItem?.rawText && usePriceCheckStore.getState().parsedItem === parsedItem) {
        await parseAndCheck(league, parsedItem.rawText, false);
      }
    } finally {
      setRefreshingTradeData(false);
    }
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

  const handleKeyDownInside = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      handleClose();
      return;
    }
    if (e.key === "Enter" && !pasteOpen && parsedItem && !showUnidentifiedPicker) {
      const tag = (e.target as HTMLElement)?.tagName?.toLowerCase();
      if (tag === "input") {
        e.preventDefault();
        void runSearch(league);
      }
    }
  };

  const canToggleBaseVsCat = Boolean(
    parsedItem && !isUnique && !isCurrency && !isGem && parsedItem.tradeCategory,
  );

  const nameplateSubtitle = useMemo(() => {
    if (
      !parsedItem ||
      !filters ||
      !parsedItem.name.trim() ||
      !parsedItem.baseType ||
      parsedItem.baseType === parsedItem.name
    ) {
      return undefined;
    }
    const labelText = filters.matchBaseType
      ? parsedItem.baseType
      : `${parsedItem.itemClass || "Any"} (${parsedItem.baseType})`;

    return (
      <button
        type="button"
        disabled={!canToggleBaseVsCat}
        onClick={() =>
          canToggleBaseVsCat && updateFilters({ matchBaseType: !filters.matchBaseType })
        }
        title={
          canToggleBaseVsCat
            ? filters.matchBaseType
              ? `Filtering exact base "${parsedItem.baseType}". Click to broaden to ${parsedItem.itemClass || "Category"}.`
              : `Broadened to ${parsedItem.itemClass || "Category"}. Click to lock exact base "${parsedItem.baseType}".`
            : undefined
        }
        style={{ textShadow: "0 1px 2px rgba(0,0,0,0.95)" }}
        className={`font-poe inline-flex max-w-full items-center gap-1 truncate text-[15.5px] font-normal leading-[1.15] tracking-[0.025em] opacity-95 ${rarityTextClass(
          parsedItem.rarity,
        )} ${
          canToggleBaseVsCat ? "cursor-pointer hover:brightness-110 hover:underline" : "cursor-default"
        }`}
      >
        <span className="truncate">{labelText}</span>
        {canToggleBaseVsCat && (
          <span className="border border-[#6E5D42]/70 bg-[#0E0C0A]/80 px-1 py-[0.5px] font-sans text-[8.5px] font-medium tracking-normal uppercase text-[#D8C293]">
            {filters.matchBaseType ? "Base" : "Class"}
          </span>
        )}
      </button>
    );
  }, [parsedItem, filters, canToggleBaseVsCat, updateFilters]);

  const dangerousSummaryMatches = useMemo(() => {
    if (!waystoneDanger?.isWaystone) return [];
    return waystoneDanger.matches.filter(
      (m) => m.severity === "Deadly" || m.severity === "Caution",
    );
  }, [waystoneDanger]);

  const metaRows = propertyRows.filter((r) => r.section === "meta");
  const socketRows = propertyRows.filter((r) => r.section === "sockets");
  const combatRows = propertyRows.filter((r) => r.section === "combat");

  const renderPropertyRow = (prop: PropertyRowSpec) => {
    if (!filters) return null;
    const curMin = filters[prop.minKey] as number | null | undefined;
    const curMax = prop.maxKey ? (filters[prop.maxKey] as number | null | undefined) : null;
    const active =
      (curMin !== null && curMin !== undefined) || (curMax !== null && curMax !== undefined);

    return (
      <div
        key={prop.key}
        className={`grid ${gridColsClass} items-center gap-x-1.5`}
      >
        <span />
        <button
          type="button"
          onClick={() => {
            const patch: Partial<PriceCheckFilterState> = {};
            if (active) {
              (patch as Record<string, unknown>)[prop.minKey] = null;
              if (prop.maxKey) (patch as Record<string, unknown>)[prop.maxKey] = null;
            } else {
              if (prop.defaultMin !== undefined) {
                (patch as Record<string, unknown>)[prop.minKey] = prop.defaultMin;
              }
              if (prop.maxKey && prop.defaultMax !== undefined) {
                (patch as Record<string, unknown>)[prop.maxKey] = prop.defaultMax;
              }
            }
            updateFilters(patch);
          }}
          aria-pressed={active}
          className={`poe-market-toggle font-poe ${
            active
              ? "border-[#544A3C] bg-[#1D1A16] text-[#9A9A9A]"
              : "border-transparent bg-transparent text-[#7F7F7F] hover:bg-[#161411] hover:text-[#A5A5A5]"
          }`}
        >
          <span className="truncate">{prop.label}:</span>
          <span
            className={`tabular-nums ${prop.accentValue ? "text-[#8888FF]" : "text-[#C8C8C8]"}`}
          >
            {prop.displayValue}
          </span>
          {prop.q20Tag && (
            <span
              title={prop.tooltip}
              className="font-sans shrink-0 border border-[#6E5D42]/80 bg-[#241D12] px-1 py-[0.5px] text-[8.5px] font-semibold tracking-wide text-[#DFC38E] uppercase"
            >
              Q20
            </span>
          )}
        </button>

        {showScoringCol && (
          <div className="flex items-center justify-end pr-1">
            {renderScoreBreakdown(null, prop.score5)}
          </div>
        )}

        <InlineRangeInputs
          active={active}
          minVal={curMin ?? null}
          maxVal={curMax ?? null}
          minPlaceholder={prop.defaultMin !== undefined ? String(prop.defaultMin) : "min"}
          maxPlaceholder={prop.defaultMax !== undefined ? String(prop.defaultMax) : "max"}
          hideMax={!prop.maxKey}
          onChangeMin={(v) => {
            const patch: Partial<PriceCheckFilterState> = {};
            (patch as Record<string, unknown>)[prop.minKey] =
              v !== null && prop.isInteger ? Math.round(v) : v;
            updateFilters(patch, RANGE_AUTO_SEARCH_DEBOUNCE_MS);
          }}
          onChangeMax={(v) => {
            if (!prop.maxKey) return;
            const patch: Partial<PriceCheckFilterState> = {};
            (patch as Record<string, unknown>)[prop.maxKey] =
              v !== null && prop.isInteger ? Math.round(v) : v;
            updateFilters(patch, RANGE_AUTO_SEARCH_DEBOUNCE_MS);
          }}
          onSubmitEnter={() => void runSearch(league)}
        />
      </div>
    );
  };

  // Auto-focus dialog on open / fresh Ctrl+D trigger so Esc and Enter respond immediately
  useEffect(() => {
    if (!parsing && parsedItem && !pasteOpen) {
      dialogRef.current?.focus({ preventScroll: true });
    }
  }, [parsing, parsedItem, triggerNonce, pasteOpen, showUnidentifiedPicker]);

  const enabledModFilterCount = useMemo(() => {
    if (!filters) return 0;
    return (
      filters.mods.filter((m) => m.enabled).length +
      (filters.combinedMods ?? []).filter((c) => c.enabled).length
    );
  }, [filters]);

  const handleDropWeakestMod = useCallback(() => {
    if (!filters) return;
    type Candidate =
      | { kind: "mod"; index: number; score: number }
      | { kind: "combined"; id: string; score: number };
    const candidates: Candidate[] = [];
    filters.mods.forEach((mf, idx) => {
      if (!mf.enabled) return;
      const detail =
        mf.sourceModIndex !== undefined && mf.sourceModIndex !== null
          ? scoreDetailByModIndex.get(mf.sourceModIndex)
          : undefined;
      const score = detail ? (detail.score5 ?? detail.weight / 20) : 2.5;
      candidates.push({ kind: "mod", index: idx, score });
    });
    for (const cf of filters.combinedMods ?? []) {
      if (!cf.enabled) continue;
      candidates.push({ kind: "combined", id: cf.id, score: cf.score5 ?? 3.0 });
    }
    if (candidates.length === 0) return;
    candidates.sort((a, b) => a.score - b.score);
    const weakest = candidates[0];
    if (weakest.kind === "mod") {
      updateModFilter(weakest.index, { enabled: false }, null);
    } else {
      updateCombinedMod(weakest.id, { enabled: false }, null);
    }
    void runSearch(league);
  }, [filters, scoreDetailByModIndex, updateModFilter, updateCombinedMod, runSearch, league]);

  const pickerVisible = showUnidentifiedPicker && !parsing && Boolean(filters);
  const hasListingsPane = Boolean(result || (searching && !dirtyFilters));
  const viewportMaxH =
    typeof window !== "undefined" ? Math.max(320, window.innerHeight - pos.top - 12) : 860;

  return (
    <>
      {/* Full-screen backdrop ONLY in main-window modal preview; HUD mode stays click-through outside dialog */}
      {dimBackdrop && (
        <div
          aria-hidden="true"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) handleClose();
          }}
          className="pointer-events-auto fixed inset-0 z-40 bg-[#080705]/65 backdrop-blur-[2px]"
        />
      )}

      {/* Moveable & Resizable Evaluate-Style Obsidian-Gold Card */}
      <PoePanel
        variant="recessed"
        ref={dialogRef}
        role="dialog"
        aria-label="ExileVault II Price Check"
        tabIndex={-1}
        onKeyDown={handleKeyDownInside}
        style={{
          left: `${pos.left}px`,
          top: `${pos.top}px`,
          width: `${size.width}px`,
          height: size.height !== null ? `${size.height}px` : undefined,
          maxHeight: `${viewportMaxH}px`,
        }}
        className={`poe-evaluate ${interacting ? "select-none" : ""}`}
      >
        {/* The title and picker share a drag handle. Controls stay outside the drag path. */}
        <div
          onPointerDown={startDragMove}
          onDoubleClick={resetPopupSize}
          title="Drag to move · Double-click to reset size"
          className={pickerVisible ? "poe-pick-header" : "poe-eval-bar"}
        >
          {pickerVisible ? (
            <PoeHeaderBanner onClose={handleClose} closeLabel="Close Price Check">
              Select Item
            </PoeHeaderBanner>
          ) : (
            <div className="flex min-w-0 items-center gap-1.5">
              <Scale size={15} className="shrink-0" />
              <span className="truncate">Evaluate · {league}</span>
            </div>
          )}
          <div
            className="poe-eval-actions"
            onPointerDown={(e) => e.stopPropagation()}
            onDoubleClick={(e) => e.stopPropagation()}
          >
            <PoeButton
              size="xs"
              variant={pasteOpen ? "gold" : "iron"}
              aria-pressed={pasteOpen}
              onClick={() => setPasteOpen((v) => !v)}
              title="Paste Path of Exile 2 item text"
            >
              <ClipboardPaste className="h-3 w-3" />
              <span>Paste</span>
            </PoeButton>
            {!isExchangeCardMode && !showUnidentifiedPicker && (
              <PoeButton
                size="xs"
                variant="ghost"
                disabled={!parsedItem}
                onClick={() => void runSearch(league)}
                title="Refresh live trade listings"
                className="poe-eval-icon"
              >
                <RefreshCw className={`h-3 w-3 ${searching ? "animate-spin text-[#DFC38E]" : ""}`} />
              </PoeButton>
            )}
            {!pickerVisible && (
              <PoeCloseButton onClick={handleClose} aria-label="Close Price Check" title="Close (Esc)" />
            )}
          </div>
        </div>

        {/* Paste Drawer */}
        {pasteOpen && (
          <div className="shrink-0 border-b border-[#2A251F] bg-[#13110E] px-3 py-2.5">
            <div className="flex items-center justify-between text-[11px] text-[#C5BCB0]">
              <span>Paste PoE 2 Ctrl+C / Ctrl+Alt+C item text</span>
              <PoeButton
                size="xs"
                variant="bronze"
                onClick={handleParseDraft}
                disabled={!pasteDraft.trim()}
              >
                Evaluate
              </PoeButton>
            </div>
            <textarea
              rows={3}
              value={pasteDraft}
              onChange={(e) => setPasteDraft(e.target.value)}
              placeholder="Rarity: Rare&#10;Golem Edge&#10;Soaring Spear&#10;--------..."
              className="poe-input-well poe-paste"
            />
            {developerMode && devSamples.length > 0 && (
              <div className="mt-2 flex flex-wrap gap-1.5">
                {devSamples.map((s) => (
                  <PoeButton
                    size="xs"
                    key={s.id}
                    type="button"
                    onClick={() => {
                      setPasteDraft(s.rawText);
                      setPasteOpen(false);
                      setForceTradeOnExchange(false);
                      setHoverAnchor(null);
                      void parseAndCheck(league, s.rawText, true);
                    }}
                  >
                    <span className={rarityTextClass(s.rarity)}>{s.label}</span>
                  </PoeButton>
                ))}
              </div>
            )}
          </div>
        )}

        {/* Parsing Spinner */}
        {parsing && (
          <div className="flex items-center justify-center gap-2 py-12 text-[12px] text-[#C5BCB0]">
            <Loader2 className="h-4 w-4 animate-spin text-[#C2A677]" />
            <span>Evaluating item…</span>
          </div>
        )}

        {/* Empty State */}
        {!parsing && !parsedItem && (
          <div className="flex flex-col items-center justify-center gap-2 px-6 py-9 text-center">
            <Scale className="h-6 w-6 text-[#6E5D42]" />
            <div className="font-display text-[15px] font-semibold text-[#EDE5D5]">
              No Item Loaded
            </div>
            <p className="text-[11.5px] leading-relaxed text-[#857C6E]">
              Hover an item in Path of Exile 2 and press{" "}
              <code className="text-[#EDE5D5]">{hotkeyLabel}</code>, or click{" "}
              <strong className="text-[#C5BCB0]">Paste</strong> above.
            </p>
            {displayError && (
              <div className="mt-1 border border-[#5C2B2B] bg-[#281414] px-3 py-1.5 text-[11px] text-[#F0A4A4]">
                {displayError}
              </div>
            )}
          </div>
        )}

        {/* Active Item Content */}
        {!parsing && parsedItem && filters && (
          <div className="poe-eval-body flex min-h-0 flex-1 flex-col overflow-y-auto">
            {showUnidentifiedPicker ? (
              /* UNIDENTIFIED UNIQUE DISAMBIGUATION: ExileVault II "Select Item" 3-Column Art Picker */
              <div className="flex min-h-[238px] flex-1 flex-col overflow-hidden">
                <div className="poe-pick-info">
                  <div className="mt-1 flex items-center justify-center gap-1.5 text-[11.5px] text-[#857C6E]">
                    <span>Unidentified</span>
                    <span className="font-poe text-[14.5px] text-[#AF6025]">
                      {parsedItem.baseType}
                    </span>
                    <span className="text-[#5A5248]">·</span>
                    <span className="tabular-nums">
                      {unidentifiedCandidates.length} Uniques
                    </span>
                  </div>
                  <p>
                    Choose the matching artwork to search unidentified listings.
                  </p>
                  <PoeDivider />
                </div>

                <div className="min-h-0 flex-1 overflow-y-auto px-3 py-1.5">
                  <div className="grid grid-cols-3 gap-2">
                    {unidentifiedCandidates.map((cand) => {
                      const candKey = `${cand.name}::${cand.baseType}::${cand.disc ?? ""}`;
                      const hasPrice = Boolean(cand.priceExalt && cand.priceExalt > 0);
                      const useDiv = Boolean(
                        hasPrice && cand.priceDivine && cand.priceDivine >= 1,
                      );
                      const priceLabel = hasPrice
                        ? useDiv
                          ? `~${formatCompactNumber(cand.priceDivine!)} div`
                          : `~${formatCompactNumber(cand.priceExalt!)} ex`
                        : null;
                      const retryNonce = candidateArtRetry[candKey] ?? 0;
                      const artUnavailable = Boolean(candidateArtUnavailable[candKey]);

                      return (
                        <button
                          key={candKey}
                          type="button"
                          onClick={() => void selectUnidentifiedUnique(league, cand)}
                          className="poe-candidate group"
                        >
                          {priceLabel && (
                            <PoePlate tone={useDiv ? "gold" : "currency"} className="poe-candidate-price" title="Market price">
                              {priceLabel}
                            </PoePlate>
                          )}

                          <div className="poe-art-slot relative">
                            <AssetImage
                              src={cand.iconUrl}
                              fallbackUrls={cand.iconUrls}
                              retryNonce={retryNonce}
                              alt={cand.name}
                              width={44}
                              height={44}
                              loading="eager"
                              className="h-[44px] w-[44px] object-contain drop-shadow-[0_2px_6px_rgba(0,0,0,0.85)] transition-transform duration-150 group-hover:scale-105"
                              onLoaded={() =>
                                setCandidateArtUnavailable((prev) =>
                                  prev[candKey] ? { ...prev, [candKey]: false } : prev,
                                )
                              }
                              onExhausted={() =>
                                setCandidateArtUnavailable((prev) =>
                                  prev[candKey] ? prev : { ...prev, [candKey]: true },
                                )
                              }
                              fallback={
                                <div className="flex h-[44px] w-[44px] flex-col items-center justify-center">
                                  <UniqueArtFallbackEmblem />
                                </div>
                              }
                            />
                          </div>

                          <div className="flex min-w-0 w-full flex-col items-center">
                            <span className="font-poe line-clamp-2 text-[14px] font-medium leading-[1.2] text-[#F3EEE4] group-hover:text-[#FAF2E1]">
                              {cand.name}
                            </span>
                            <span className="mt-0.5 w-full truncate text-[10.5px] text-[#857C6E]">
                              {cand.baseType}
                            </span>
                            {artUnavailable && (
                              <span
                                role="button"
                                tabIndex={0}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setCandidateArtUnavailable((prev) => ({ ...prev, [candKey]: false }));
                                  setCandidateArtRetry((prev) => ({
                                    ...prev,
                                    [candKey]: (prev[candKey] ?? 0) + 1,
                                  }));
                                }}
                                onKeyDown={(e) => {
                                  if (e.key === "Enter" || e.key === " ") {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    setCandidateArtUnavailable((prev) => ({ ...prev, [candKey]: false }));
                                    setCandidateArtRetry((prev) => ({
                                      ...prev,
                                      [candKey]: (prev[candKey] ?? 0) + 1,
                                    }));
                                  }
                                }}
                                className="mt-0.5 text-[9.5px] text-[#D99B38] underline decoration-dotted hover:text-[#F3EEE4]"
                                title="Artwork unavailable — click to retry loading"
                              >
                                Art unavailable · Retry
                              </span>
                            )}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="shrink-0 border-t border-[#24201B] bg-[#110F0D] px-3 py-2">
                  <PoeButton
                    variant="bronze"
                    onClick={() => void searchAnyUnidentifiedUnique(league)}
                    className="w-full"
                  >
                    <span>Search Any Unidentified {parsedItem.baseType}</span>
                  </PoeButton>
                </div>
              </div>
            ) : (
              <>
                {/* 2. Official 3-Part In-Game PoE 2 Nameplate */}
                <div className="shrink-0 px-2.5 pt-2 pb-1.5">
                  <PoEItemNameplate
                    name={parsedItem.name}
                    baseType={parsedItem.baseType}
                    rarity={parsedItem.rarity}
                    tradeCategory={parsedItem.tradeCategory}
                    waystoneTier={parsedItem.waystoneStats?.tier ?? null}
                    subtitleNode={isExchangeCardMode ? undefined : nameplateSubtitle}
                  />
                </div>

                {/* Compact "← Change Item" subbar whenever a Unique was picked (or "Search Any" was used) */}
                {canChangeUnidentifiedItem && (
                  <div className="mx-2.5 mb-1.5 flex shrink-0 items-center justify-between gap-2 border border-[#383024] bg-[#14120F] px-2 py-1 text-[10.5px]">
                    <PoeButton
                      size="xs"
                      onClick={reopenUnidentifiedPicker}
                    >
                      <ArrowLeft className="h-3 w-3" />
                      <span>Change Item</span>
                    </PoeButton>
                    <span className="truncate text-[#857C6E]">
                      {unidentifiedSearchAny
                        ? `Searching all unidentified Unique ${parsedItem.baseType}s`
                        : `${unidentifiedCandidates.length} Uniques share ${parsedItem.baseType}`}
                    </span>
                  </div>
                )}

                {/* FAST PATH: Currency Exchange Card */}
            {isExchangeCardMode && (!quickValuation || !Number.isFinite(quickValuation.exaltPerDivine) ||
              !(Number(quickValuation.exaltPerDivine) > 0)) ? (
              <div className="flex flex-1 flex-col items-center justify-center gap-3 text-[#E5C98B]">
                Exchange prices are unavailable.
                <PoeButton
                  variant="bronze" onClick={() => {
                  setForceTradeOnExchange(true);
                  void runSearch(league);
                }}>Search trade listings</PoeButton>
              </div>
            ) : isExchangeCardMode && quickValuation ? (
              <div className="shrink-0">
                <CurrencyExchangeCard
                  league={league}
                  item={parsedItem}
                  valuation={quickValuation}
                  searchingTrade={searching}
                  onSearchTradeAnyway={() => {
                    setForceTradeOnExchange(true);
                    void runSearch(league);
                  }}
                  onOpenTradeSite={() =>
                    void openTradeUrlExternal(
                      `https://www.pathofexile.com/trade2/exchange/poe2/${encodeURIComponent(league)}`,
                    )
                  }
                />
              </div>
            ) : (
              <>
                {/* Waystone Danger Callout Bar */}
                {isWaystone && dangerousSummaryMatches.length > 0 && (
                  <div className="mx-2.5 mb-1.5 shrink-0 border border-[#6E2A2A] bg-[#211111] px-2.5 py-1.5">
                    <div className="flex flex-wrap items-center justify-between gap-1.5">
                      <div className="flex items-center gap-1.5 text-[11px] font-semibold text-[#F28C8C]">
                        <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
                        <span>Waystone Danger Warning</span>
                      </div>
                      <div className="flex items-center gap-1.5 text-[10px] font-semibold tabular-nums">
                        {(waystoneDanger?.deadlyCount ?? 0) > 0 && (
                          <span className="border border-[#7E2D2D] bg-[#361515] px-1.5 py-[1px] text-[#FF8C8C]">
                            {waystoneDanger?.deadlyCount} Deadly
                          </span>
                        )}
                        {(waystoneDanger?.cautionCount ?? 0) > 0 && (
                          <span className="border border-[#73511E] bg-[#2D200E] px-1.5 py-[1px] text-[#F0B85A]">
                            {waystoneDanger?.cautionCount} Caution
                          </span>
                        )}
                      </div>
                    </div>
                    <div className="mt-1 flex flex-wrap gap-1">
                      {dangerousSummaryMatches.map((dm) => (
                        <span
                          key={`${dm.modIndex}-${dm.modId}`}
                          title={dm.description}
                          className={`border px-1.5 py-[1px] text-[10px] font-medium ${
                            dm.severity === "Deadly"
                              ? "border-[#6E2A2A] bg-[#2D1414] text-[#F5A4A4]"
                              : "border-[#63481E] bg-[#261B0D] text-[#ECC072]"
                          }`}
                        >
                          {dm.label}
                        </span>
                      ))}
                    </div>
                  </div>
                )}

                {/* 3. Evaluate Filter & Modifier Grid (Flex-expands cleanly when resized!) */}
                {!isCurrency && (
                  <div
                    className={`flex min-h-[100px] flex-col px-2.5 ${
                      hasListingsPane ? "shrink" : "flex-1"
                    }`}
                  >
                    <div
                      onScroll={() => setHoverAnchor(null)}
                      className={`poe-eval-filters flex flex-col gap-[2px] overflow-y-auto py-1 pr-0.5 ${
                        hasListingsPane
                          ? size.height !== null
                            ? "max-h-[48vh]"
                            : "max-h-[430px]"
                          : "flex-1"
                      }`}
                    >
                      {/* Top Meta Block: Item Rarity Grade + Item Level + Requires Level + Rune Sockets */}
                      {!isUnique && (
                        <div className={`grid ${gridColsClass} items-center gap-x-1.5`}>
                          <span />
                          <div className="font-poe flex h-[22px] items-center gap-1.5 pl-1 text-[14px] text-[#b5aa96]">
                            <span>{isWaystone ? "Rarity:" : "Item Rarity:"}</span>
                            <span className={rarityTextClass(parsedItem.rarity)}>
                              {parsedItem.rarity}
                            </span>
                          </div>
                          {showScoringCol && <span />}
                          <div className="col-span-2">
                            <FlatSelect
                              ariaLabel="Filter rarity"
                              compact
                              value={filters.rarityFilter ?? ""}
                              onChange={(val) => updateFilters({ rarityFilter: val || null })}
                              options={[
                                { value: "", label: "Any" },
                                { value: "rare", label: "Rare" },
                                { value: "magic", label: "Magic" },
                                { value: "normal", label: "Normal" },
                                { value: "nonunique", label: "Non-Unique" },
                                { value: "unique", label: "Unique" },
                              ]}
                            />
                          </div>
                        </div>
                      )}

                      {metaRows.map(renderPropertyRow)}

                      {socketRows.length > 0 && (
                        <div className="mt-1 flex flex-col gap-[2px]">
                          {socketRows.map(renderPropertyRow)}
                        </div>
                      )}

                      {/* Keep the column strip aligned with the filter rows. */}
                      {(combatRows.length > 0 ||
                        visibleSameStatRows.length > 0 ||
                        visibleCrossCombinedRows.length > 0 ||
                        visibleModRows.length > 0) && (
                        <div
                          className={`poe-market-strip grid ${gridColsClass} items-center gap-x-1.5`}
                        >
                          <span className="text-center">Tiering</span>
                          <span className="pl-1">Stats</span>
                          {showScoringCol && <span className="pr-1 text-right">Scoring</span>}
                          <span className="text-center">Min</span>
                          <span className="text-center">Max</span>
                        </div>
                      )}

                      {/* Weapon / Defense / Quality / Waystone / Gem Properties */}
                      {combatRows.map(renderPropertyRow)}

                      {/* Unmapped read-only Waystone / Tablet metadata (Monster Level, counts, Delirious, Uses) */}
                      {readOnlyWaystoneMeta.length > 0 && (
                        <div className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 border-t border-[#231F1A] px-2 pt-1 text-[10.5px] text-[#9A9184]">
                          {readOnlyWaystoneMeta.map((meta) => (
                            <span key={meta.label} className="inline-flex items-center gap-1">
                              <span className="text-[#7E766B]">{meta.label}:</span>
                              <span className="font-medium text-[#C8C0B4] tabular-nums">
                                {meta.value}
                              </span>
                            </span>
                          ))}
                        </div>
                      )}

                      {parsedItem.waystoneStats?.ambiguousFields &&
                        parsedItem.waystoneStats.ambiguousFields.length > 0 && (
                          <div className="mt-1 flex items-center gap-1.5 border border-[#6E5228] bg-[#241A10] px-2 py-1 text-[10px] text-[#E6BA67]">
                            <AlertTriangle className="h-3 w-3 shrink-0 text-[#D99B38]" />
                            <span>
                              Conflicting duplicate Waystone{" "}
                              {parsedItem.waystoneStats.ambiguousFields.join(", ")} detected —
                              suppressed its filter bound. Re-copy the item in-game to verify.
                            </span>
                          </div>
                        )}

                      {combatRows.length > 0 && <div className="h-[2px]" />}

                      {/* Same-Stat Merged Rows (SVG merge icon + P + S1 + 3.8 + 5.0) */}
                      {visibleSameStatRows.map((cf) => (
                        <div
                          key={cf.id}
                          className={`grid ${gridColsClass} items-center gap-x-1.5`}
                        >
                          <div className="flex items-center justify-center">
                            {cf.mergedTierLabel ? (
                              renderMergedTierTokens(cf.mergedTierLabel)
                            ) : (
                              <MergeBranchIcon />
                            )}
                          </div>

                          <button
                            type="button"
                            onClick={() => toggleCombinedMod(cf.id)}
                            onMouseEnter={(e) =>
                              setHoverAnchor({
                                rect: toHoverRect(e.currentTarget),
                                combined: cf,
                                autoSelected: cf.enabled,
                              })
                            }
                            onMouseLeave={() => setHoverAnchor(null)}
                            aria-pressed={cf.enabled}
                            className={`poe-market-toggle font-poe ${
                              cf.enabled
                                ? "border-[#4A539E] bg-[#161A30] text-[#9E9EFF]"
                                : "border-transparent bg-transparent text-[#8888FF] hover:bg-[#141622]"
                            }`}
                          >
                            <span title="Merged same-stat rolls" className="inline-flex shrink-0">
                              <MergeBranchIcon />
                            </span>
                            <span className="line-clamp-2">
                              {cf.mergedDisplayText || cf.summaryText}
                            </span>
                          </button>

                          {showScoringCol && (
                            <div className="flex items-center justify-end pr-1">
                              {renderScoreBreakdown(cf.mergedScoreBreakdown, cf.score5)}
                            </div>
                          )}

                          <InlineRangeInputs
                            active={cf.enabled}
                            minVal={cf.min}
                            maxVal={cf.max}
                            minPlaceholder={String(cf.totalValue)}
                            onChangeMin={(v) =>
                              updateCombinedMod(
                                cf.id,
                                { min: v, enabled: true },
                                RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                              )
                            }
                            onChangeMax={(v) =>
                              updateCombinedMod(
                                cf.id,
                                { max: v, enabled: true },
                                RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                              )
                            }
                            onSubmitEnter={() => void runSearch(league)}
                          />
                        </div>
                      ))}

                      {/* Cross-Element Combined Rows (`Total Elemental Resistance`, `SUM` / `CNT ≥K`) */}
                      {visibleCrossCombinedRows.map((cf) => {
                        const isCount = cf.mode === "count";
                        const showModeToggle = !cf.pseudoStatId && cf.statEntries.length > 0;
                        return (
                          <div
                            key={cf.id}
                            className={`grid ${gridColsClass} items-center gap-x-1.5`}
                          >
                            <span
                              title={
                                cf.id === "combined_ele_res"
                                  ? "Total Elemental Resistance (matches any Fire, Cold, or Lightning resistance total)"
                                  : "Combined cross-element stat group"
                              }
                              className="flex items-center justify-center text-[#E5C98B]"
                            >
                              <Layers className="h-3 w-3" />
                            </span>

                            <div className="flex min-w-0 items-center gap-1">
                              <button
                                type="button"
                                onClick={() => toggleCombinedMod(cf.id)}
                                onMouseEnter={(e) =>
                                  setHoverAnchor({
                                    rect: toHoverRect(e.currentTarget),
                                    combined: cf,
                                    autoSelected: cf.enabled,
                                  })
                                }
                                onMouseLeave={() => setHoverAnchor(null)}
                                aria-pressed={cf.enabled}
                                className={`poe-market-toggle font-poe flex-1 ${
                                  cf.enabled
                                    ? "border-[#8A6F3E] bg-[#261E12] text-[#FAF0D2]"
                                    : "border-[#322A1F] bg-[#16130F] text-[#E6D4B0] hover:border-[#6E5D42]"
                                }`}
                              >
                                <span className="truncate font-medium">{cf.summaryText}</span>
                              </button>

                              {showModeToggle && (
                                <button
                                  type="button"
                                  disabled={!canUseWeightedSum}
                                  title={canUseWeightedSum ? "Switch match type" : "Sign in to use Weighted Sum"}
                                  onClick={() =>
                                    updateCombinedMod(cf.id, {
                                      mode: isCount ? "weight" : "count",
                                      enabled: true,
                                    })
                                  }
                                  className={`h-[21px] shrink-0 border px-1 text-[8.5px] font-semibold uppercase tabular-nums ${
                                    isCount
                                      ? "border-[#4A6A9C] bg-[#18253A] text-[#A8C4FF]"
                                      : "border-[#6E5D42] bg-[#241D12] text-[#E8CF96]"
                                  }`}
                                >
                                  {isCount ? `Count ≥${cf.countMin}` : "Sum"}
                                </button>
                              )}
                            </div>

                            {showScoringCol && (
                              <div className="flex items-center justify-end pr-1">
                                {renderScoreBreakdown(null, cf.score5)}
                              </div>
                            )}

                            {isCount ? (
                              <InlineRangeInputs
                                active={cf.enabled}
                                minVal={cf.countMin}
                                maxVal={cf.perStatMin}
                                minLabel="Minimum matching stats"
                                maxLabel="Minimum value per stat"
                                minPlaceholder="count"
                                maxPlaceholder="each"
                                onChangeMin={(v) =>
                                  updateCombinedMod(
                                    cf.id,
                                    {
                                      countMin: v !== null ? Math.max(1, Math.round(v)) : 1,
                                      enabled: true,
                                    },
                                    RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                  )
                                }
                                onChangeMax={(v) => updateCombinedMod(cf.id, { perStatMin: v, enabled: true }, RANGE_AUTO_SEARCH_DEBOUNCE_MS)}
                                onSubmitEnter={() => void runSearch(league)}
                              />
                            ) : (
                              <InlineRangeInputs
                                active={cf.enabled}
                                minVal={cf.min}
                                maxVal={cf.max}
                                minPlaceholder={String(cf.totalValue)}
                                onChangeMin={(v) =>
                                  updateCombinedMod(
                                    cf.id,
                                    { min: v, enabled: true },
                                    RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                  )
                                }
                                onChangeMax={(v) =>
                                  updateCombinedMod(
                                    cf.id,
                                    { max: v, enabled: true },
                                    RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                  )
                                }
                                onSubmitEnter={() => void runSearch(league)}
                              />
                            )}
                          </div>
                        );
                      })}

                      {/* Intrinsic Modifier Rows (Fontin `font-poe`) */}
                      {visibleModRows.map(
                        ({
                          rowKey,
                          mod,
                          modIndex,
                          filterIdx,
                          filter,
                          scoreDetail,
                          dangerMatch,
                          isExplicitTwinView,
                          isFracturedTwinView,
                        }) => {
                          const ambiguousList = filter?.ambiguousMatches?.length
                            ? filter.ambiguousMatches
                            : (mod.ambiguousMatches ?? []);
                          const isUnresolvedAmbiguous =
                            !filter?.statId && ambiguousList.length > 0;
                          const matched =
                            filterIdx !== null && filter !== null && Boolean(filter.statId);
                          const enabled = Boolean(filter?.enabled);
                          const cap =
                            filter?.valueCapability ??
                            mod.valueCapability ??
                            (mod.primaryValue !== null ? "numeric" : "presenceOnly");
                          const isPresenceOnly = cap === "presenceOnly";
                          const declaredOpts = filter?.statOptions ?? mod.statOptions ?? [];
                          const hasDeclaredOption =
                            (cap === "optionOnly" || cap === "numericAndOption") &&
                            declaredOpts.length > 0;
                          const distinguishableAlts = isUnresolvedAmbiguous
                            ? buildDistinguishableAltOptions(ambiguousList)
                            : null;
                          const tierBadge = renderTierBadge(mod, isUnique, isExplicitTwinView);
                          const coveredCross = coveredByEnabledCrossCombined.has(modIndex);
                          const canToggleScope = Boolean(
                            !isExplicitTwinView &&
                              !isFracturedTwinView &&
                              matched &&
                              enabled &&
                              mod.explicitStatId &&
                              ["desecrated", "crafted"].includes(mod.group),
                          );
                          const isDeadly = dangerMatch?.severity === "Deadly";
                          const isCaution = dangerMatch?.severity === "Caution";
                          const isBonus = dangerMatch?.severity === "Bonus";
                          const hideScoreForGroup =
                            mod.group === "skill" || mod.group === "rune";
                          const rowScore5 = hideScoreForGroup
                            ? 0
                            : (scoreDetail?.score5 ??
                              (scoreDetail && scoreDetail.weight > 0
                                ? Math.round((scoreDetail.weight / 20) * 10) / 10
                                : 0));

                          return (
                            <div
                              key={rowKey}
                              className={`grid ${gridColsClass} items-center gap-x-1.5`}
                            >
                              <div className="flex items-center justify-center text-[10.5px] font-semibold tabular-nums">
                                <span className={tierBadge.colorClass}>{tierBadge.text}</span>
                              </div>

                              <div className="flex min-w-0 items-center gap-1">
                                <button
                                  type="button"
                                  disabled={!matched}
                                  title={
                                    isUnresolvedAmbiguous
                                      ? "This modifier has multiple matches"
                                      : !matched
                                        ? "Not searchable on Path of Exile 2 Trade"
                                        : undefined
                                  }
                                  onClick={() => {
                                    if (matched && filterIdx !== null && filter) {
                                      updateModFilter(filterIdx, { enabled: !filter.enabled });
                                    }
                                  }}
                                  onMouseEnter={(e) =>
                                    setHoverAnchor({
                                      rect: toHoverRect(e.currentTarget),
                                      mod,
                                      scoreDetail,
                                      autoSelected: Boolean(scoreDetail?.autoSelected),
                                    })
                                  }
                                  onMouseLeave={() => setHoverAnchor(null)}
                                  aria-pressed={enabled}
                                  className={`poe-market-toggle font-poe flex-1 ${getModButtonStyle(
                                    mod,
                                    {
                                      matched,
                                      enabled,
                                      coveredCross,
                                      isDeadly,
                                      isCaution,
                                      forceExplicitView: isExplicitTwinView,
                                    },
                                  )}`}
                                >
                                  {renderModTextContent(mod)}
                                  {(isDeadly || isCaution || isBonus) && (
                                    <span
                                      className={`font-sans shrink-0 px-1 py-[1px] text-[8.5px] font-bold uppercase ${
                                        isDeadly
                                          ? "bg-[#4A1919] text-[#FF9494]"
                                          : isCaution
                                            ? "bg-[#3B2910] text-[#F2BE66]"
                                            : "bg-[#17301F] text-[#74DF84]"
                                      }`}
                                    >
                                      {dangerMatch?.severity}
                                    </span>
                                  )}
                                </button>

                                {canToggleScope && filterIdx !== null && filter && (
                                  <button
                                    type="button"
                                    onClick={() =>
                                      updateModFilter(filterIdx, {
                                        useExplicitStat: !filter.useExplicitStat,
                                      })
                                    }
                                    title={
                                      filter.useExplicitStat
                                        ? `Matching any explicit roll (click to filter specifically as ${mod.group})`
                                        : `Filtering strictly as ${mod.group} modifier (click for any explicit)`
                                    }
                                    className={`h-[21px] shrink-0 border px-1 text-[8.5px] font-medium transition-colors ${
                                      !filter.useExplicitStat && mod.group === "fractured"
                                        ? "border-[#7A6940] bg-[#221D13] text-[#D8C18B] hover:border-[#9F8852]"
                                        : "border-[#383128] bg-[#171513] text-[#B8AE9E] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                                    }`}
                                  >
                                    {filter.useExplicitStat
                                      ? "Any"
                                      : mod.group === "fractured"
                                        ? "Frac"
                                        : mod.group === "desecrated"
                                          ? "Des"
                                          : "Craft"}
                                  </button>
                                )}
                              </div>

                              {showScoringCol && (
                                <div className="flex items-center justify-end pr-1">
                                  {renderScoreBreakdown(null, rowScore5)}
                                </div>
                              )}

                              {isUnresolvedAmbiguous && filterIdx !== null ? (
                                distinguishableAlts ? (
                                  <div className="col-span-2">
                                    <FlatSelect
                                      ariaLabel="Resolve ambiguous modifier"
                                      compact
                                      value=""
                                      placeholder="Choose match…"
                                      options={distinguishableAlts}
                                      onChange={(chosenId) => {
                                        const alt = ambiguousList.find((a) => a.statId === chosenId);
                                        if (!alt) return;
                                        updateModFilter(filterIdx, {
                                          statId: alt.statId,
                                          explicitStatId: alt.explicitStatId ?? null,
                                          valueCapability: alt.valueCapability ?? "presenceOnly",
                                          statOptions: alt.options ?? [],
                                          min: null,
                                          max: null,
                                          option: null,
                                          enabled: true,
                                        });
                                      }}
                                    />
                                  </div>
                                ) : (
                                  <div
                                    title="This modifier has multiple matches"
                                    className="col-span-2 truncate text-right text-[9px] text-[#D99B38]"
                                  >
                                    Multiple matches
                                  </div>
                                )
                              ) : matched && filter && filterIdx !== null ? (
                                isPresenceOnly ? (
                                  <div className="col-span-2 text-center text-[9.5px] text-[#6E665A]">
                                    —
                                  </div>
                                ) : hasDeclaredOption && cap === "optionOnly" ? (
                                  <div className="col-span-2">
                                    <FlatSelect
                                      ariaLabel="Select modifier option"
                                      compact
                                      value={encodeTypedOptVal(filter.option)}
                                      placeholder="Select…"
                                      options={declaredOpts.map((o) => ({
                                        value: encodeTypedOptVal(o.id),
                                        label: o.text,
                                      }))}
                                      onChange={(key) =>
                                        updateModFilter(filterIdx, {
                                          option: decodeTypedOptVal(key),
                                          enabled: true,
                                        })
                                      }
                                    />
                                  </div>
                                ) : (
                                  <InlineRangeInputs
                                    active={enabled}
                                    minVal={filter.min}
                                    maxVal={filter.max}
                                    minPlaceholder={
                                      mod.primaryValue !== null ? String(mod.primaryValue) : "min"
                                    }
                                    disabledNumeric={mod.primaryValue === null}
                                    onChangeMin={(v) =>
                                      updateModFilter(
                                        filterIdx,
                                        { min: v, enabled: true },
                                        RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                      )
                                    }
                                    onChangeMax={(v) =>
                                      updateModFilter(
                                        filterIdx,
                                        { max: v, enabled: true },
                                        RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                      )
                                    }
                                    onSubmitEnter={() => void runSearch(league)}
                                  />
                                )
                              ) : (
                                <div className="col-span-2 text-center text-[9.5px] text-[#5B554C]">
                                  —
                                </div>
                              )}
                            </div>
                          );
                        },
                      )}

                      {/* Collapsible Hidden Mods (Socketed Augments, Individual Ele Res & Merged Members) */}
                      {(hiddenSameStatRows.length > 0 || hiddenModRows.length > 0) && (
                        <div className="mt-1 flex flex-col gap-[2px]">
                          <div className={`grid ${gridColsClass} items-center gap-x-1.5`}>
                            <span />
                            <button
                              type="button"
                              onClick={() => setShowHiddenMods((v) => !v)}
                              className="mx-auto flex items-center justify-center gap-1 px-2 py-0.5 text-[10.5px] text-[#8E867A] transition-colors hover:bg-[#191714] hover:text-[#DFD6C5]"
                            >
                              {showHiddenMods ? (
                                <>
                                  <ChevronUp className="h-3 w-3" />
                                  <span>Collapse Hidden Mods</span>
                                </>
                              ) : (
                                <>
                                  <ChevronDown className="h-3 w-3" />
                                  <span>
                                    Show {hiddenSameStatRows.length + hiddenModRows.length} Hidden{" "}
                                    {hiddenSameStatRows.length + hiddenModRows.length === 1
                                      ? "Mod"
                                      : "Mods"}
                                  </span>
                                </>
                              )}
                            </button>
                          </div>

                          {showHiddenMods && (
                            <div className="flex flex-col gap-[2px]">
                              {hiddenSameStatRows.map((cf) => (
                                <div
                                  key={cf.id}
                                  className={`grid ${gridColsClass} items-center gap-x-1.5 opacity-85`}
                                >
                                  <div className="flex items-center justify-center">
                                    {cf.mergedTierLabel ? (
                                      renderMergedTierTokens(cf.mergedTierLabel)
                                    ) : (
                                      <MergeBranchIcon />
                                    )}
                                  </div>

                                  <button
                                    type="button"
                                    onClick={() => toggleCombinedMod(cf.id)}
                                    onMouseEnter={(e) =>
                                      setHoverAnchor({
                                        rect: toHoverRect(e.currentTarget),
                                        combined: cf,
                                        autoSelected: cf.enabled,
                                      })
                                    }
                                    onMouseLeave={() => setHoverAnchor(null)}
                                    aria-pressed={cf.enabled}
                                    className={`poe-market-toggle font-poe ${
                                      cf.enabled
                                        ? "border-[#4A539E] bg-[#161A30] text-[#9E9EFF]"
                                        : "border-transparent bg-transparent text-[#8888FF] hover:bg-[#141622]"
                                    }`}
                                  >
                                    <span
                                      title="Merged same-stat rolls"
                                      className="inline-flex shrink-0"
                                    >
                                      <MergeBranchIcon />
                                    </span>
                                    <span className="line-clamp-2">
                                      {cf.mergedDisplayText || cf.summaryText}
                                    </span>
                                  </button>

                                  {showScoringCol && (
                                    <div className="flex items-center justify-end pr-1">
                                      {renderScoreBreakdown(cf.mergedScoreBreakdown, cf.score5)}
                                    </div>
                                  )}

                                  <InlineRangeInputs
                                    active={cf.enabled}
                                    minVal={cf.min}
                                    maxVal={cf.max}
                                    minPlaceholder={String(cf.totalValue)}
                                    onChangeMin={(v) =>
                                      updateCombinedMod(
                                        cf.id,
                                        { min: v, enabled: true },
                                        RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                      )
                                    }
                                    onChangeMax={(v) =>
                                      updateCombinedMod(
                                        cf.id,
                                        { max: v, enabled: true },
                                        RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                      )
                                    }
                                    onSubmitEnter={() => void runSearch(league)}
                                  />
                                </div>
                              ))}
                              {hiddenModRows.map(
                                ({
                                  rowKey,
                                  mod,
                                  filterIdx,
                                  filter,
                                  scoreDetail,
                                  isExplicitTwinView,
                                }) => {
                                  const matched = filterIdx !== null && filter !== null;
                                  const enabled = Boolean(filter?.enabled);
                                  const isRune = mod.group === "rune";
                                  const tierBadge = renderTierBadge(mod, isUnique, isExplicitTwinView);
                                  const hideScoreForGroup =
                                    mod.group === "skill" || mod.group === "rune";
                                  const rowScore5 = hideScoreForGroup
                                    ? 0
                                    : (scoreDetail?.score5 ??
                                      (scoreDetail && scoreDetail.weight > 0
                                        ? Math.round((scoreDetail.weight / 20) * 10) / 10
                                        : 0));

                                  return (
                                    <div
                                      key={rowKey}
                                      className={`grid ${gridColsClass} items-center gap-x-1.5 opacity-85`}
                                    >
                                      <span
                                        className={`text-center text-[10px] font-semibold ${tierBadge.colorClass}`}
                                      >
                                        {tierBadge.text}
                                      </span>

                                      <button
                                        type="button"
                                        disabled={!matched}
                                        title={
                                          !matched
                                            ? "Not searchable on Path of Exile 2 Trade"
                                            : isRune
                                              ? "Click to include this socketed rune/augment modifier in your Trade search"
                                              : undefined
                                        }
                                        onClick={() => {
                                          if (filterIdx !== null && filter) {
                                            updateModFilter(filterIdx, { enabled: !filter.enabled });
                                          }
                                        }}
                                        onMouseEnter={(e) =>
                                          setHoverAnchor({
                                            rect: toHoverRect(e.currentTarget),
                                            mod,
                                            scoreDetail,
                                            autoSelected: false,
                                          })
                                        }
                                        onMouseLeave={() => setHoverAnchor(null)}
                                        aria-pressed={enabled}
                                        className={`poe-market-toggle font-poe ${getModButtonStyle(
                                          mod,
                                          {
                                            matched,
                                            enabled,
                                            coveredCross: false,
                                            isDeadly: false,
                                            isCaution: false,
                                            forceExplicitView: isExplicitTwinView,
                                          },
                                        )}`}
                                      >
                                      {renderModTextContent(mod)}
                                    </button>

                                    {showScoringCol && (
                                      <div className="flex items-center justify-end pr-1">
                                        {!isRune && renderScoreBreakdown(null, rowScore5)}
                                      </div>
                                    )}

                                    {matched && filter && filterIdx !== null ? (
                                      (filter.valueCapability ??
                                        mod.valueCapability ??
                                        (mod.primaryValue !== null ? "numeric" : "presenceOnly")) ===
                                      "presenceOnly" ? (
                                        <div className="col-span-2 text-center text-[9.5px] text-[#6E665A]">
                                          —
                                        </div>
                                      ) : (
                                        <InlineRangeInputs
                                          active={enabled}
                                          minVal={filter.min}
                                          maxVal={filter.max}
                                          minPlaceholder={
                                            mod.primaryValue !== null ? String(mod.primaryValue) : "min"
                                          }
                                          disabledNumeric={mod.primaryValue === null}
                                          onChangeMin={(v) =>
                                            updateModFilter(
                                              filterIdx,
                                              { min: v, enabled: true },
                                              RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                            )
                                          }
                                          onChangeMax={(v) =>
                                            updateModFilter(
                                              filterIdx,
                                              { max: v, enabled: true },
                                              RANGE_AUTO_SEARCH_DEBOUNCE_MS,
                                            )
                                          }
                                          onSubmitEnter={() => void runSearch(league)}
                                        />
                                      )
                                    ) : (
                                      <div
                                        title="Not searchable on Path of Exile 2 Trade"
                                        className="col-span-2 text-center text-[9.5px] text-[#5A6A76]"
                                      >
                                        {isRune ? "Socketed" : "—"}
                                      </div>
                                    )}
                                  </div>
                                );
                              })}
                            </div>
                          )}
                        </div>
                      )}

                      {/* Discreet Refresh Trade Data strip when unmatched modifiers exist (never on Currency) */}
                      {!isCurrency && unmatchedModCount > 0 && (
                        <div className="mt-1.5 flex items-center justify-between gap-2 border border-[#3B3328]/80 bg-[#14120F] px-2.5 py-1 text-[10.5px] text-[#A49B8D]">
                          <span>
                            {unmatchedModCount} {unmatchedModCount === 1 ? "modifier is" : "modifiers are"} not searchable on Trade yet.
                          </span>
                          <PoeButton
                            size="xs"
                            disabled={refreshingTradeData}
                            onClick={() => void handleRefreshTradeDataAndReparse()}
                          >
                            <RefreshCw
                              className={`h-2.5 w-2.5 ${refreshingTradeData ? "animate-spin" : ""}`}
                            />
                            <span>{refreshingTradeData ? "Refreshing..." : "Refresh Trade Data"}</span>
                          </PoeButton>
                        </div>
                      )}

                      {/* Clickable Corrupted / Twice Corrupted / Fractured Rows */}
                      <div className="mt-1.5 flex flex-col gap-[2px]">
                        <div className={`grid ${gridColsClass} items-center gap-x-1.5`}>
                          <span />
                          <button
                            type="button"
                            onClick={() => {
                              const next: PriceCheckTriState =
                                filters.corrupted === "any"
                                  ? "no"
                                  : filters.corrupted === "no"
                                    ? "yes"
                                    : "any";
                              updateFilters({ corrupted: next });
                            }}
                            title="Click to cycle Corrupted filter (Any / No / Yes)"
                            className={`poe-market-state font-poe flex h-[23px] items-center border text-[14.5px] font-normal tracking-normal transition-colors focus:outline-none ${
                              filters.corrupted === "yes"
                                ? "border-[#632626] bg-[#220A0A]/90 text-[#D20000]"
                                : filters.corrupted === "no"
                                  ? "border-[#4A4135] bg-[#1C1915] text-[#C8C8C8]"
                                  : parsedItem.corrupted
                                    ? "border-transparent bg-transparent text-[#D20000]/80 hover:bg-[#191212]"
                                    : "border-transparent bg-transparent text-[#7F7F7F] hover:bg-[#161411]"
                            }`}
                          >
                            Corrupted
                          </button>
                          {showScoringCol && <span />}
                          <div className="col-span-2">
                            <FlatSelect
                              ariaLabel="Corrupted filter"
                              compact
                              value={filters.corrupted}
                              onChange={(val) =>
                                updateFilters({ corrupted: val as PriceCheckTriState })
                              }
                              options={[
                                { value: "any", label: "Any" },
                                { value: "no", label: "No" },
                                { value: "yes", label: "Yes" },
                              ]}
                            />
                          </div>
                        </div>

                        {(parsedItem.twiceCorrupted || filters.twiceCorrupted !== "any") && (
                          <div className={`grid ${gridColsClass} items-center gap-x-1.5`}>
                            <span />
                            <button
                              type="button"
                              onClick={() => {
                                const next: PriceCheckTriState =
                                  filters.twiceCorrupted === "any"
                                    ? "yes"
                                    : filters.twiceCorrupted === "yes"
                                      ? "no"
                                      : "any";
                                updateFilters({ twiceCorrupted: next });
                              }}
                              title="Click to cycle Twice Corrupted filter (Any / Yes / No)"
                              className={`poe-market-state font-poe flex h-[23px] items-center border text-[14.5px] font-normal tracking-normal transition-colors focus:outline-none ${
                                filters.twiceCorrupted === "yes"
                                  ? "border-[#632626] bg-[#220A0A]/90 text-[#D20000]"
                                  : filters.twiceCorrupted === "no"
                                    ? "border-[#4A4135] bg-[#1C1915] text-[#C8C8C8]"
                                    : "border-transparent bg-transparent text-[#D20000]/80 hover:bg-[#191212]"
                              }`}
                            >
                              Twice Corrupted
                            </button>
                            {showScoringCol && <span />}
                            <div className="col-span-2">
                              <FlatSelect
                                ariaLabel="Twice Corrupted filter"
                                compact
                                value={filters.twiceCorrupted}
                                onChange={(val) =>
                                  updateFilters({ twiceCorrupted: val as PriceCheckTriState })
                                }
                                options={[
                                  { value: "any", label: "Any" },
                                  { value: "no", label: "No" },
                                  { value: "yes", label: "Yes" },
                                ]}
                              />
                            </div>
                          </div>
                        )}

                        {(parsedItem.mods.some((m) => m.group === "fractured") ||
                          (filters.fractured && filters.fractured !== "any")) && (
                          <div className={`grid ${gridColsClass} items-center gap-x-1.5`}>
                            <span />
                            <button
                              type="button"
                              onClick={() => {
                                const cur = filters.fractured ?? "any";
                                const next: PriceCheckTriState =
                                  cur === "any" ? "yes" : cur === "yes" ? "no" : "any";
                                updateFilters({ fractured: next });
                              }}
                              title="Click to cycle Fractured filter (Any / Yes / No)"
                              className={`poe-market-state font-poe flex h-[23px] items-center border text-[14.5px] font-normal tracking-normal transition-colors focus:outline-none ${
                                filters.fractured === "yes"
                                  ? "border-[#7A6940] bg-[#221D13]/90 text-[#A29162]"
                                  : filters.fractured === "no"
                                    ? "border-[#4A4135] bg-[#1C1915] text-[#C8C8C8]"
                                    : "border-transparent bg-transparent text-[#A29162]/85 hover:bg-[#191610]"
                              }`}
                            >
                              Fractured
                            </button>
                            {showScoringCol && <span />}
                            <div className="col-span-2">
                              <FlatSelect
                                ariaLabel="Fractured filter"
                                compact
                                value={filters.fractured ?? "any"}
                                onChange={(val) =>
                                  updateFilters({ fractured: val as PriceCheckTriState })
                                }
                                options={[
                                  { value: "any", label: "Any" },
                                  { value: "no", label: "No" },
                                  { value: "yes", label: "Yes" },
                                ]}
                              />
                            </div>
                          </div>
                        )}
                        {(parsedItem.unidentified ||
                          (filters.identified && filters.identified !== "any")) && (
                          <div className={`grid ${gridColsClass} items-center gap-x-1.5`}>
                            <span />
                            <button
                              type="button"
                              onClick={() => {
                                const cur = filters.identified ?? "any";
                                const next: PriceCheckTriState =
                                  cur === "no" ? "any" : cur === "any" ? "yes" : "no";
                                updateFilters({ identified: next });
                              }}
                              title="Click to cycle Identified status (Unidentified / Any / Identified)"
                              className={`poe-market-state font-poe flex h-[23px] items-center border text-[14.5px] font-normal tracking-normal transition-colors focus:outline-none ${
                                filters.identified === "no"
                                  ? "border-[#6E2D2D] bg-[#240D0D]/90 text-[#E06A6A]"
                                  : filters.identified === "yes"
                                    ? "border-[#4A4135] bg-[#1C1915] text-[#C8C8C8]"
                                    : parsedItem.unidentified
                                      ? "border-transparent bg-transparent text-[#E06A6A]/80 hover:bg-[#191212]"
                                      : "border-transparent bg-transparent text-[#7F7F7F] hover:bg-[#161411]"
                              }`}
                            >
                              {filters.identified === "yes" ? "Identified" : "Unidentified"}
                            </button>
                            {showScoringCol && <span />}
                            <div className="col-span-2">
                              <FlatSelect
                                ariaLabel="Identified status filter"
                                compact
                                value={filters.identified ?? "any"}
                                onChange={(val) =>
                                  updateFilters({ identified: val as PriceCheckTriState })
                                }
                                options={[
                                  { value: "no", label: "Unidentified" },
                                  { value: "any", label: "Any" },
                                  { value: "yes", label: "Identified" },
                                ]}
                              />
                            </div>
                          </div>
                        )}
                      </div>
                    </div>
                  </div>
                )}

                {/* 4. Three Clean Presets + Prominent 1-Click Base ⇄ Class Toggle */}
                {!isCurrency && (
                  <div className="poe-presets">
                    <PoeTabBar<PriceCheckPresetId | "">
                      aria-label="Search presets"
                      value={activePreset ?? ""}
                      onValueChange={(id) => {
                        if (id) void applyPreset(league, id);
                      }}
                      tabs={[
                        { value: "exact_match", label: "Exact Match" },
                        { value: "broad_10", label: "Broad (-10%)" },
                        { value: "crafting_base", label: "Crafting Base" },
                      ]}
                    />

                    {canToggleBaseVsCat && (
                      <PoeButton
                        size="xs"
                        variant={filters.matchBaseType ? "bronze" : "iron"}
                        onClick={() =>
                          updateFilters({ matchBaseType: !filters.matchBaseType })
                        }
                        title={
                          filters.matchBaseType
                            ? `Searching exact base "${parsedItem.baseType}". Click to broaden to all ${parsedItem.itemClass || "items in this class"}.`
                            : `Searching all ${parsedItem.itemClass || "items in this class"}. Click to lock exact base "${parsedItem.baseType}".`
                        }
                        className="poe-match-mode"
                      >
                        <span className="shrink-0 text-[9px] font-semibold tracking-wider text-[#9A8B74] uppercase">
                          {filters.matchBaseType ? "Base" : "Class"}
                        </span>
                        <span className="truncate">
                          {filters.matchBaseType
                            ? parsedItem.baseType
                            : parsedItem.itemClass || "Category"}
                        </span>
                      </PoeButton>
                    )}
                  </div>
                )}

                {/* 5. Error / "Query is too complex" Login CTA + Ornate Search Button */}
                {isTooComplexError ? (
                  <div className="mx-2.5 mt-1.5 mb-2 flex shrink-0 flex-col gap-2">
                    <div className="flex items-start gap-2 border border-[#592626] bg-[#1D1212] px-3 py-2 text-[11.5px] text-[#E6DDD0]">
                      <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-[#E04F4F]" />
                      <span className="leading-snug">{displayError}</span>
                    </div>
                    <div className="grid grid-cols-2 gap-2">
                      <PoeButton
                        size="sm"
                        variant="bronze"
                        onClick={() => void handleOpenLogin()}
                      >
                        <LogIn className="h-3.5 w-3.5 text-[#DFC38E]" />
                        <span>Login</span>
                      </PoeButton>
                      <PoeButton
                        size="sm"
                        disabled={searching}
                        onClick={() => void runSearch(league)}
                      >
                        <RefreshCw className={`h-3.5 w-3.5 ${searching ? "animate-spin" : ""}`} />
                        <span>Search</span>
                      </PoeButton>
                    </div>
                  </div>
                ) : (
                  <>
                    {hasRateLimitBanner ? (
                      <div className="mx-2.5 mt-1.5 flex shrink-0 items-center justify-between gap-2 border border-[#6E5228] bg-[#241A10] px-2.5 py-1.5 text-[11px] text-[#E6BA67]">
                        <div className="flex min-w-0 items-center gap-1.5">
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#D99B38]" />
                          <span className="truncate tabular-nums">
                            {rateLimitRemainingSecs > 0
                              ? `Trade is busy — ready in ${rateLimitRemainingSecs}s`
                              : "Ready to retry"}
                          </span>
                        </div>
                        <PoeButton
                          size="xs"
                          variant="bronze"
                          onClick={() => void runSearch(league)}
                        >
                          <RefreshCw className={`h-2.5 w-2.5 ${searching ? "animate-spin" : ""}`} />
                          <span>Search</span>
                        </PoeButton>
                      </div>
                    ) : (
                      (displayError || tradeWarning) && (
                        <div className="mx-2.5 mt-1.5 flex shrink-0 items-start gap-1.5 border border-[#593E20] bg-[#241A10] px-2.5 py-1.5 text-[10.5px] text-[#D99B38]">
                          <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                          <span className="leading-snug">{displayError || tradeWarning}</span>
                        </div>
                      )
                    )}

                    {!result && (
                      <div className="flex shrink-0 items-center gap-1.5 px-2.5 pt-1.5 pb-1.5">
                        <PoeButton
                          size="md"
                          variant="bronze"
                          disabled={Boolean(localeWarning)}
                          onClick={() => void runSearch(league)}
                          className="flex-1"
                        >
                          {searching ? (
                            <>
                              <Loader2 className="h-3.5 w-3.5 animate-spin text-[#DFC38E]" />
                              <span>Searching…</span>
                            </>
                          ) : (
                            <span>Search</span>
                          )}
                        </PoeButton>
                        {showCancelButton && (
                          <PoeButton
                            size="xs"
                            onClick={cancelSearch}
                          >
                            Cancel
                          </PoeButton>
                        )}
                      </div>
                    )}
                  </>
                )}

                {/* 6. Estimated Value + Live Market Listings */}
                {hasListingsPane && (
                  <>
                    {estimatedDisplay && (
                      <div className="poe-estimate">
                        <div className="flex flex-col">
                          <div className="flex items-center gap-1 text-[9.5px] tracking-wider text-[#857C6E] uppercase">
                            <span>Estimated Value</span>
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

                    {/* Trade Status + 3-Dropdown Bar */}
                    <div className="shrink-0 px-2.5 pt-1.5 pb-1.5">
                      <div className="flex items-center justify-between gap-2 text-[10.5px]">
                        <span className="font-medium text-[#9A9184] tabular-nums">
                          {result
                            ? `${result.fetchedCount} / ${result.totalMatches.toLocaleString("en-US")}`
                            : "0 / 0"}
                        </span>

                        {parsedItem && filters && !localeWarning ? (
                          <button
                            type="button"
                            onClick={handleOpenCurrentTradeUrl}
                            className="inline-flex items-center gap-1 text-[#8A8276] transition-colors hover:text-[#EDE5D5]"
                          >
                            <span>{result ? "Results from" : "Open on"}</span>
                            <span className="font-medium text-[#E5DDD0] hover:underline">
                              pathofexile.com/trade2
                            </span>
                            <ExternalLink className="h-2.5 w-2.5 text-[#A48B62]" />
                          </button>
                        ) : quickValuation?.isExchangeFastPath ? (
                          <button
                            type="button"
                            onClick={() => setForceTradeOnExchange(false)}
                            className="text-[#C8AE79] hover:underline"
                          >
                            ← Back to Currency Exchange
                          </button>
                        ) : (
                          <span className="text-[#857C6E]">pathofexile.com/trade2</span>
                        )}

                        <div className="flex items-center gap-1">
                          {(dirtyFilters || searching) && (
                            <PoeButton
                              size="xs"
                              variant="bronze"
                              onClick={() => void runSearch(league)}
                              title="Search immediately with current filters"
                            >
                              {searching ? (
                                <>
                                  <Loader2 className="h-2.5 w-2.5 animate-spin text-[#DFC38E]" />
                                  <span>Updating…</span>
                                </>
                              ) : (
                                <span>Search</span>
                              )}
                            </PoeButton>
                          )}
                          {showCancelButton && (
                            <PoeButton
                              size="xs"
                              onClick={cancelSearch}
                            >
                              Cancel
                            </PoeButton>
                          )}
                          <button
                            type="button"
                            onClick={() => void runSearch(league)}
                            title="Refresh results"
                            className="flex h-[20px] w-[20px] items-center justify-center text-[#9A9184] transition-colors hover:bg-[#1E1B17] hover:text-[#EDE5D5]"
                          >
                            <RefreshCw className={`h-3 w-3 ${searching ? "animate-spin" : ""}`} />
                          </button>
                        </div>
                      </div>

                      <div className="mt-1.5 grid grid-cols-3 gap-1.5">
                        <FlatSelect
                          ariaLabel="Display currency"
                          value={displayCurr}
                          onChange={(val) => setDisplayCurr(val as DisplayCurrencyPref)}
                          options={[
                            { value: "auto", label: "Auto Currency" },
                            { value: "exalt", label: "Exalted Orb" },
                            { value: "divine", label: "Divine Orb" },
                          ]}
                        />

                        <FlatSelect
                          ariaLabel="Buyout mode"
                          value={filters.saleMode}
                          onChange={(val) =>
                            void updateFiltersAndSearch(league, {
                              saleMode: val as PriceCheckSaleMode,
                            })
                          }
                          options={[
                            { value: "available", label: "All Buyout" },
                            { value: "securable", label: "Instant Buyout" },
                            { value: "onlineleague", label: "Online In-Person" },
                            { value: "any", label: "Any Status" },
                          ]}
                        />

                        <FlatSelect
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
                      </div>
                    </div>

                    {/* Market Listings Table (Flex-expands cleanly when resized!) */}
                    <div
                      className={`flex min-h-[120px] flex-1 flex-col overflow-hidden ${
                        size.height === null ? "max-h-[260px]" : ""
                      }`}
                    >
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
                            {showCancelButton && (
                              <PoeButton
                                size="xs"
                                onClick={cancelSearch}
                              >
                                Cancel
                              </PoeButton>
                            )}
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
                              <div
                                key={row.id}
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
                                      aria-label="Inspect listed item tooltip"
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
                                  <span>{formatCompactNumber(displayPriceAmt)}×</span>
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
                                  {row.itemQuality !== null ? `${row.itemQuality}%` : "0%"}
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
                                      onClick={handleOpenCurrentTradeUrl}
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
                            );
                          })
                        )}
                      </div>
                    </div>
                  </>
                )}
              </>
            )}
              </>
            )}
          </div>
        )}

        {/* 7. Slim Bottom Strip (`Edit in Complex Query` + Collapsible Converter + Corner Resize Grip) */}
        <div className="shrink-0 border-t border-[#24201B] bg-[#13110F]">
          {converterOpen && (
            <div className="border-b border-[#24201B] px-2.5 py-2">
              <CurrencyConverterWidget league={league} compact />
            </div>
          )}
          <div className="relative flex h-[24px] items-center justify-between pr-4 pl-2.5">
            {parsedItem && filters && !isExchangeCardMode && !showUnidentifiedPicker ? (
              <button
                type="button"
                onClick={() => {
                  const queryJson = buildPriceCheckTradeJson(parsedItem, filters, true, sourceLocale);
                  const displayName = parsedItem.name.trim()
                    ? parsedItem.name
                    : parsedItem.unidentified && parsedItem.baseType
                      ? `Unidentified ${parsedItem.baseType}`
                      : parsedItem.baseType;
                  const suggestedName =
                    parsedItem.baseType &&
                    parsedItem.name.trim() &&
                    parsedItem.baseType !== parsedItem.name
                      ? `${parsedItem.name} (${parsedItem.baseType})`
                      : displayName;
                  if (isTauriRuntime()) {
                    void openComplexQueryWithJson(
                      queryJson,
                      suggestedName,
                      sourceLocale,
                      league,
                    ).finally(() => {
                      onClose();
                    });
                  } else {
                    void useComplexQueryStore
                      .getState()
                      .loadFromTradeJson(queryJson, {
                        name: suggestedName,
                        sourceLabel: "Price Check",
                        sourceLocale,
                      })
                      .then(() => {
                        onClose();
                        useAppStore.getState().setActiveRoute("query");
                      });
                  }
                }}
                title="Open this item in Complex Query Builder (weights, count groups, Live Search)"
                className="inline-flex items-center gap-1 text-[10px] text-[#A89370] transition-colors hover:text-[#EDE5D5]"
              >
                <SlidersHorizontal className="h-3 w-3" />
                <span>Edit in Complex Query</span>
              </button>
            ) : (
              <span />
            )}

            <span
              aria-hidden="true"
              className="pointer-events-none absolute top-1/2 left-1/2 h-[2px] w-9 -translate-x-1/2 -translate-y-1/2 bg-[#3A342C]"
            />

            <button
              type="button"
              onClick={() => setConverterOpen((v) => !v)}
              className="inline-flex items-center gap-1 text-[10px] text-[#8A8276] transition-colors hover:text-[#EDE5D5]"
            >
              <span>Converter</span>
              {converterOpen ? (
                <ChevronDown className="h-3 w-3" />
              ) : (
                <ChevronUp className="h-3 w-3" />
              )}
            </button>
          </div>
        </div>

        {/* Multi-Edge & Corner Resize Handles */}
        <div
          aria-hidden="true"
          onPointerDown={startResize("e")}
          className="absolute top-7 right-0 bottom-3 z-[60] w-[5px] cursor-ew-resize"
        />
        <div
          aria-hidden="true"
          onPointerDown={startResize("w")}
          className="absolute top-7 bottom-3 left-0 z-[60] w-[5px] cursor-ew-resize"
        />
        <div
          aria-hidden="true"
          onPointerDown={startResize("s")}
          className="absolute right-3 bottom-0 left-3 z-[60] h-[5px] cursor-ns-resize"
        />
        <div
          aria-hidden="true"
          onPointerDown={startResize("sw")}
          className="absolute bottom-0 left-0 z-[65] h-3.5 w-3.5 cursor-nesw-resize"
        />
        <div
          aria-hidden="true"
          title="Drag to resize"
          onPointerDown={startResize("se")}
          className="absolute right-0 bottom-0 z-[65] flex h-3.5 w-3.5 cursor-nwse-resize items-end justify-end p-[2px] text-[#6E604C] hover:text-[#C8AE79]"
        >
          <svg width="9" height="9" viewBox="0 0 9 9" fill="none">
            <path
              d="M8.5 1.5L1.5 8.5M8.5 5L5 8.5"
              stroke="currentColor"
              strokeWidth="1.2"
              strokeLinecap="round"
            />
          </svg>
        </div>
      </PoePanel>

      {/* Viewport-Clamped Fixed Portal Hover Card */}
      <ModHoverCard anchor={hoverAnchor} />
    </>
  );
}

function InlineRangeInputs({
  active,
  minVal,
  maxVal,
  minPlaceholder,
  maxPlaceholder = "max",
  minLabel = "Filter minimum",
  maxLabel = "Filter maximum",
  hideMax = false,
  disabledNumeric = false,
  onChangeMin,
  onChangeMax,
  onSubmitEnter,
}: {
  active: boolean;
  minVal: number | null;
  maxVal: number | null;
  minPlaceholder: string;
  maxPlaceholder?: string;
  minLabel?: string;
  maxLabel?: string;
  hideMax?: boolean;
  disabledNumeric?: boolean;
  onChangeMin: (v: number | null) => void;
  onChangeMax: (v: number | null) => void;
  onSubmitEnter?: () => void;
}) {
  const [minDraft, setMinDraft] = useState(() => (minVal === null ? "" : String(minVal)));
  const [maxDraft, setMaxDraft] = useState(() => (maxVal === null ? "" : String(maxVal)));
  const minFocusedRef = useRef(false);
  const maxFocusedRef = useRef(false);

  useEffect(() => {
    if (!minFocusedRef.current) {
      setMinDraft(minVal === null ? "" : String(minVal));
    }
  }, [minVal]);

  useEffect(() => {
    if (!maxFocusedRef.current) {
      setMaxDraft(maxVal === null ? "" : String(maxVal));
    }
  }, [maxVal]);

  if (disabledNumeric) {
    return (
      <div className="col-span-2">
        <span
          className={`flex h-[22px] w-full items-center justify-center border text-[9.5px] ${
            active
              ? "border-[#4A539E] bg-[#161A30] text-[#9E9EFF]"
              : "border-[#2A251F] bg-[#161412] text-[#6E675D]"
          }`}
        >
          {active ? "Matched" : "Toggle"}
        </span>
      </div>
    );
  }

  const parseDraft = (raw: string): { commit: boolean; value: number | null } => {
    const s = raw.replace(",", ".").trim();
    if (s === "") return { commit: true, value: null };
    // Allow in-progress negative/decimal typing ("-", ".", "-.", "1.") without stripping
    if (s === "-" || s === "." || s === "-." || s.endsWith(".")) {
      return { commit: false, value: null };
    }
    const n = Number.parseFloat(s);
    if (Number.isFinite(n)) return { commit: true, value: n };
    return { commit: false, value: null };
  };

  return (
    <>
      <PoeInputWell
        type="text"
        inputMode="decimal"
        aria-label={minLabel} title={minLabel}
        placeholder={minPlaceholder}
        value={minDraft}
        onFocus={() => {
          minFocusedRef.current = true;
        }}
        onBlur={() => {
          minFocusedRef.current = false;
          const s = minDraft.replace(",", ".").trim();
          if (s === "") {
            if (minVal !== null) onChangeMin(null);
            setMinDraft("");
          } else {
            const n = Number.parseFloat(s);
            if (Number.isFinite(n)) {
              if (n !== minVal) onChangeMin(n);
              setMinDraft(String(n));
            } else {
              setMinDraft(minVal === null ? "" : String(minVal));
            }
          }
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            e.stopPropagation();
            const s = minDraft.replace(",", ".").trim();
            if (s === "") {
              if (minVal !== null) onChangeMin(null);
            } else {
              const n = Number.parseFloat(s);
              if (Number.isFinite(n) && n !== minVal) onChangeMin(n);
            }
            onSubmitEnter?.();
          }
        }}
        onChange={(e) => {
          const nextRaw = e.target.value;
          setMinDraft(nextRaw);
          const parsed = parseDraft(nextRaw);
          if (parsed.commit) onChangeMin(parsed.value);
        }}
        className="poe-range"
        data-active={active}
      />
      {hideMax ? (
        <div className="flex h-[22px] items-center justify-center border border-[#221E1A] bg-[#12100E] text-[10px] text-[#504A42]">
          -
        </div>
      ) : (
        <PoeInputWell
          type="text"
          inputMode="decimal"
          aria-label={maxLabel} title={maxLabel}
          placeholder={maxPlaceholder}
          value={maxDraft}
          onFocus={() => {
            maxFocusedRef.current = true;
          }}
          onBlur={() => {
            maxFocusedRef.current = false;
            const s = maxDraft.replace(",", ".").trim();
            if (s === "") {
              if (maxVal !== null) onChangeMax(null);
              setMaxDraft("");
            } else {
              const n = Number.parseFloat(s);
              if (Number.isFinite(n)) {
                if (n !== maxVal) onChangeMax(n);
                setMaxDraft(String(n));
              } else {
                setMaxDraft(maxVal === null ? "" : String(maxVal));
              }
            }
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              e.stopPropagation();
              const s = maxDraft.replace(",", ".").trim();
              if (s === "") {
                if (maxVal !== null) onChangeMax(null);
              } else {
                const n = Number.parseFloat(s);
                if (Number.isFinite(n) && n !== maxVal) onChangeMax(n);
              }
              onSubmitEnter?.();
            }
          }}
          onChange={(e) => {
            const nextRaw = e.target.value;
            setMaxDraft(nextRaw);
            const parsed = parseDraft(nextRaw);
            if (parsed.commit) onChangeMax(parsed.value);
          }}
          className="poe-range"
          data-active={active}
        />
      )}
    </>
  );
}

function encodeTypedOptVal(val: unknown): string {
  if (typeof val === "number" && Number.isFinite(val)) return `n:${val}`;
  if (typeof val === "string") return `s:${val}`;
  return "";
}

function decodeTypedOptVal(key: string): string | number | null {
  if (!key) return null;
  if (key.startsWith("n:")) {
    const n = Number(key.slice(2));
    return Number.isFinite(n) ? n : null;
  }
  if (key.startsWith("s:")) return key.slice(2);
  return key;
}

function buildDistinguishableAltOptions(
  alts: { statId: string; statText: string; group: string; scope?: string | null }[],
): { value: string; label: string }[] | null {
  if (alts.length < 2) return null;
  const labels = alts.map((a) => {
    const parts = [a.statText.replace(/\n/g, " / ")];
    if (a.scope) parts.push(`(${a.scope})`);
    else if (a.group) parts.push(`[${a.group}]`);
    return parts.join(" ");
  });
  if (new Set(labels.map((l) => l.toLowerCase())).size !== labels.length) {
    return null;
  }
  return alts.map((a, idx) => ({ value: a.statId, label: labels[idx] }));
}

function UniqueArtFallbackEmblem() {
  return (
    <svg
      width="28"
      height="28"
      viewBox="0 0 28 28"
      fill="none"
      aria-hidden="true"
      className="opacity-85"
    >
      <path
        d="M14 2.5L24.5 14L14 25.5L3.5 14L14 2.5Z"
        fill="#24150B"
        stroke="#9E5322"
        strokeWidth="1.4"
      />
      <path
        d="M14 6.5L20.5 14L14 21.5L7.5 14L14 6.5Z"
        fill="#351C0D"
        stroke="#DFC38E"
        strokeWidth="0.9"
        strokeOpacity="0.65"
      />
      <path d="M14 10.5L17.5 14L14 17.5L10.5 14L14 10.5Z" fill="#AF6025" />
    </svg>
  );
}
