import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  ArrowLeft,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  ExternalLink,
  Loader2,
  LogIn,
  RefreshCw,
  Scale,
  ShieldAlert,
  SlidersHorizontal,
} from "lucide-react";
import {
  PoeButton,
  PoeCloseButton,
  PoeHeaderBanner,
  PoePlate,
} from "@/components/poe2";
import "@/components/poe2/pricecheck.css";
import { CurrencyConverterWidget } from "@/components/economy/CurrencyConverterWidget";
import { PoEItemNameplate } from "@/components/items/PoEItemNameplate";
import { PriceCheckTooltipBody, CurrencyDescription } from "@/components/pricecheck/PriceCheckTooltipBody";
import { PriceCheckResults } from "@/components/pricecheck/PriceCheckResults";
import { clampPopupWidth } from "@/lib/priceCheckTooltip";
import { CurrencyExchangeCard } from "@/components/pricecheck/CurrencyExchangeCard";
import { ModHoverCard, type ModHoverAnchor } from "@/components/pricecheck/ModHoverCard";
import { AssetImage } from "@/components/ui/AssetImage";
import { rarityTextClass } from "@/components/items/PoEItemTooltip";
import { FlatSelect } from "@/components/ui/FlatSelect";
import { globalTrade2SearchOriginForLocale } from "@/lib/clipboardLocales";
import { isVaalOverroll } from "@/lib/clipboardParser";
import { openComplexQueryWithJson } from "@/lib/complexQuery";
import { formatCompactNumber } from "@/lib/formatPrice";
import {
  buildPriceCheckTradeJson,
  buildSafeTradeSiteUrlForLocale,
  exportPriceCheckToComplexQueryJson,
  loadDevSampleFixtures,
  openTradeUrlExternal,
  syncTradeStaticData,
  type DevSampleFixture,
} from "@/lib/priceCheck";
import { isTauriRuntime, type HudInteractiveRect } from "@/lib/tauri";
import { BROAD_PERCENT_OPTIONS, normalizeBroadPercent } from "@/lib/tradePrefs";
import { sanitizeUserError } from "@/lib/errors";
import { useAppStore } from "@/store/useAppStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import { usePriceCheckStore } from "@/store/usePriceCheckStore";
import type {
  ModScoreDetail,
  ParsedPoe2Item,
  PriceCheckFilterState,
  PriceCheckSaleMode,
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

export interface PropertyRowSpec {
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

const UpgradeComparison = lazy(() => import("@/components/build/ComparisonHost"));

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
  const editing = usePriceCheckStore(s => s.pendingDrafts.size > 0);
  const { developerMode, upgradeComparisonEnabled } = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const parsedItem = usePriceCheckStore((s) => s.parsedItem);
  const sourceLocale = usePriceCheckStore((s) => s.sourceLocale);
  const localeWarning = usePriceCheckStore((s) => s.localeWarning);
  const couldValue = usePriceCheckStore((s) => s.couldValue);
  const waystoneDanger = usePriceCheckStore((s) => s.waystoneDanger);
  const exchangeUnavailable = usePriceCheckStore((s) => s.exchangeUnavailable);
  const quickValuation = usePriceCheckStore((s) => s.quickValuation);
  const unidentifiedCandidates = usePriceCheckStore((s) => s.unidentifiedCandidates);
  const selectedUnidentifiedUnique = usePriceCheckStore((s) => s.selectedUnidentifiedUnique);
  const unidentifiedSearchAny = usePriceCheckStore((s) => s.unidentifiedSearchAny);
  const filters = usePriceCheckStore((s) => s.filters);
  const broadPercent = usePriceCheckStore((s) => s.broadPercent);
  const activePreset = usePriceCheckStore((s) => s.activePreset);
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
  const updateCombinedMod = usePriceCheckStore((s) => s.updateCombinedMod);
  const applyPreset = usePriceCheckStore((s) => s.applyPreset);
  const setBroadPercent = usePriceCheckStore((s) => s.setBroadPercent);
  const selectUnidentifiedUnique = usePriceCheckStore((s) => s.selectUnidentifiedUnique);
  const searchAnyUnidentifiedUnique = usePriceCheckStore((s) => s.searchAnyUnidentifiedUnique);
  const reopenUnidentifiedPicker = usePriceCheckStore((s) => s.reopenUnidentifiedPicker);
  const runSearch = usePriceCheckStore((s) => s.runSearch);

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
  const [converterOpen, setConverterOpen] = useState(false);
  const [devSamples, setDevSamples] = useState<DevSampleFixture[]>([]);

  const dialogRef = useRef<HTMLDivElement>(null);
  const evalBodyRef = useRef<HTMLDivElement>(null);
  const [bodyOverflow, setBodyOverflow] = useState(false);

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

  // -------------------------------------------------------------------------
  // Fixed-Width Moveable PoE 2 Tooltip Geometry (Non-Resizable)
  // -------------------------------------------------------------------------
  const defaultWidth = isExchangeCardMode ? 464 : 492;
  const [viewport, setViewport] = useState(() => ({
    w: typeof window !== "undefined" ? window.innerWidth : 1280,
    h: typeof window !== "undefined" ? window.innerHeight : 800,
  }));
  const fixedWidth = clampPopupWidth(defaultWidth, viewport.w);
  const viewportMaxH = Math.max(1, viewport.h - 24);
  const [pos, setPos] = useState<{ left: number; top: number }>(() => {
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const w = clampPopupWidth(defaultWidth, vw);
    const estH = Math.min(Math.round(vh * 0.86), 720);
    return {
      left: Math.max(12, Math.min(Math.round(x), vw - w - 12)),
      top: Math.max(12, Math.min(Math.round(y), Math.max(12, vh - estH - 12))),
    };
  });
  const [interacting, setInteracting] = useState(false);
  const [refreshingTradeData, setRefreshingTradeData] = useState(false);

  const clampAndMeasureLayout = useCallback(() => {
    if (typeof window === "undefined") return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    setViewport((prev) => (prev.w === vw && prev.h === vh ? prev : { w: vw, h: vh }));
    const w = clampPopupWidth(defaultWidth, vw);
    const dialogH = dialogRef.current?.getBoundingClientRect().height ?? 0;
    if (!interacting) {
      setPos((prev) => {
        const left = Math.max(12, Math.min(prev.left, vw - w - 12));
        const maxTop = dialogH > 0 ? Math.max(12, Math.round(vh - dialogH - 12)) : Math.max(12, vh - 80);
        const top = Math.max(12, Math.min(prev.top, maxTop));
        return left === prev.left && top === prev.top ? prev : { left, top };
      });
    }
    const bodyEl = evalBodyRef.current;
    if (bodyEl) {
      const avail = bodyEl.clientHeight;
      if (avail > 0) {
        let nonDockH = 0;
        let hasDock = false;
        for (const child of Array.from(bodyEl.children)) {
          if (child instanceof HTMLElement) {
            if (child.classList.contains("poe-listing-dock")) {
              hasDock = true;
            } else {
              nonDockH += child.offsetHeight;
            }
          }
        }
        const nextOverflow = nonDockH + (hasDock ? 148 : 0) > avail + 1;
        setBodyOverflow((prev) => (prev === nextOverflow ? prev : nextOverflow));
      }
    }
  }, [defaultWidth, interacting]);

  useLayoutEffect(() => {
    clampAndMeasureLayout();
    window.addEventListener("resize", clampAndMeasureLayout);
    const ro =
      typeof ResizeObserver !== "undefined" && dialogRef.current
        ? new ResizeObserver(() => clampAndMeasureLayout())
        : null;
    if (ro && dialogRef.current) {
      ro.observe(dialogRef.current);
      // The details can expand while the outer dialog is already at its height limit.
      const estimate = dialogRef.current.querySelector(".poe-estimate");
      if (estimate) ro.observe(estimate);
    }
    return () => {
      window.removeEventListener("resize", clampAndMeasureLayout);
      ro?.disconnect();
    };
  }, [
    clampAndMeasureLayout,
    parsedItem,
    result,
    searching,
    showHiddenMods,
    pasteOpen,
    converterOpen,
    isExchangeCardMode,
    showUnidentifiedPicker,
  ]);

  // Re-anchor smoothly near cursor when triggered for a fresh item
  useEffect(() => {
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const w = clampPopupWidth(defaultWidth, vw);
    const curH = dialogRef.current?.getBoundingClientRect().height ?? 0;
    const estH = curH > 0 ? curH : Math.min(Math.round(vh * 0.86), 720);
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
    window.addEventListener("resize", publishInteractiveRects);
    window.addEventListener("scroll", publishInteractiveRects, true);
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
      window.removeEventListener("resize", publishInteractiveRects);
      window.removeEventListener("scroll", publishInteractiveRects, true);
      ro?.disconnect();
      mo?.disconnect();
    };
  }, [
    publishInteractiveRects,
    onInteractiveRectsChange,
    pos.left,
    pos.top,
    fixedWidth,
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
    const rect = dialogRef.current?.getBoundingClientRect();
    const curW = rect?.width ?? fixedWidth;
    const curH = rect?.height ?? 64;

    const onMove = (ev: PointerEvent) => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const nextLeft = Math.max(8, Math.min(startLeft + (ev.clientX - startClientX), vw - curW - 8));
      const maxTop = Math.max(8, vh - Math.min(curH, vh - 16) - 8);
      const nextTop = Math.max(8, Math.min(startTop + (ev.clientY - startClientY), maxTop));
      setPos({ left: Math.round(nextLeft), top: Math.round(nextTop) });
    };

    trackPointer(e, onMove);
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
        displayValue: String(parsedItem.unidentifiedTier),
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

    if (!isGem && parsedItem.sockets != null) {
      rows.push({
        key: "sockets",
        label: "Augment Sockets",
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

    if (parsedItem.quality != null) {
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
      if (d.armour != null) {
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
      if (d.evasion != null) {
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
      if (d.energyShield != null) {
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
      if (d.runicWard != null) {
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
      if (d.blockChance != null) {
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
      if (d.spirit != null) {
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
          maxKey: "maxGemLevel",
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
          maxKey: "maxGemSockets",
          defaultMin: parsedItem.gemSockets,
          isInteger: true,
          section: "combat",
        });
      }
    }

    return rows;
  }, [parsedItem, isExchangeCardMode, isCurrency, isGem, isWaystone, propScores]);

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
    return parsedItem.mods.filter(
      (m) => !m.statId && !(m.ambiguousMatches && m.ambiguousMatches.length > 0) && m.group !== "skill",
    ).length;
  }, [parsedItem]);


  const handleOpenCurrentTradeUrl = useCallback(() => {
    if (!parsedItem || !filters) return;
    const current = usePriceCheckStore.getState();
    if (current.pendingDrafts.size || !current.filters || current.parsedItem !== parsedItem || current.localeWarning) return;
    let currentQueryJson: string;
    try {
      currentQueryJson = buildPriceCheckTradeJson(parsedItem, current.filters, false, sourceLocale, current.capabilities);
    } catch (err) {
      usePriceCheckStore.setState({ error: sanitizeUserError(err, "Check your filters before opening Trade.", developerMode) });
      return;
    }
    const origin = (
      globalTrade2SearchOriginForLocale(sourceLocale) ?? "https://www.pathofexile.com"
    ).replace(/\/+$/, "");
    const canReuseQueryId = Boolean(
      !current.dirtyFilters &&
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
  }, [parsedItem, filters, result, resultLocale, league, sourceLocale, developerMode]);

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
  const canPriceBase = !isGem && !isCurrency && !isWaystone && parsedItem?.tradeCategory !== "map.tablet";

  const dangerousSummaryMatches = useMemo(() => {
    if (!waystoneDanger?.isWaystone) return [];
    return waystoneDanger.matches.filter(
      (m) => m.severity === "Deadly" || m.severity === "Caution",
    );
  }, [waystoneDanger]);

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
  const hasListingsPane = Boolean(result || searching);
  const holdingVaalRolls = activePreset === "broad_10" && parsedItem && filters?.mods.some(filter => {
    const mod = filter.sourceModIndex != null && parsedItem.mods[filter.sourceModIndex];
    return filter.enabled && mod && isVaalOverroll(parsedItem, mod) &&
      (filter.min === mod.primaryValue || filter.max === mod.primaryValue);
  });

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

      {/* Fixed-Width Pure PoE 2 Item Tooltip Shell (Zero Overlay Border / Resize Handles) */}
      <div
        ref={dialogRef}
        role="dialog"
        aria-label="ExileVault II Price Check"
        tabIndex={-1}
        onKeyDown={handleKeyDownInside}
        style={{
          left: `${pos.left}px`,
          top: `${pos.top}px`,
          width: `${fixedWidth}px`,
          maxHeight: `${viewportMaxH}px`,
        }}
        className={`poe-evaluate ${interacting ? "select-none" : ""}`}
      >
        {/* The title and picker share a drag handle. Controls stay outside the drag path. */}
        <div
          onPointerDown={startDragMove}
          title="Drag to move"
          className={pickerVisible ? "poe-pick-header" : "poe-eval-bar"}
        >
          {pickerVisible ? (
            <PoeHeaderBanner onClose={handleClose} closeLabel="Close Price Check">
              Select Item
            </PoeHeaderBanner>
          ) : (
            <div className="flex min-w-0 items-center gap-1.5">
              <span className="truncate" title={league}>{league}</span>
            </div>
          )}
          <div
            className="poe-eval-actions"
            onPointerDown={(e) => e.stopPropagation()}
            onDoubleClick={(e) => e.stopPropagation()}
          >
            {filters && parsedItem && !isExchangeCardMode && !showUnidentifiedPicker && !localeWarning && !parsing && (
              <div className="w-[123px]">
                <FlatSelect compact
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
              </div>
            )}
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
            {parsedItem && !parsing && !localeWarning && !isExchangeCardMode && !showUnidentifiedPicker && (
              <PoeButton
                size="xs"
                variant="ghost"
                disabled={editing || rateLimitRemainingSecs > 0}
                onClick={() => void runSearch(league)}
                title="Refresh live trade listings"
                className="poe-eval-icon"
              >
                <RefreshCw className={`h-3 w-3 ${searching ? "animate-spin text-[#DFC38E]" : ""}`} />
              </PoeButton>
            )}
            {filters && parsedItem && !parsing && !localeWarning && !isExchangeCardMode && !showUnidentifiedPicker && (
              <PoeButton size="xs" variant="ghost" disabled={editing} className="poe-eval-icon"
                title="Open on Trade" aria-label="Open on Trade" onClick={handleOpenCurrentTradeUrl}>
                <ExternalLink size={13} />
              </PoeButton>
            )}
            {!pickerVisible && (
              <PoeCloseButton onClick={handleClose} aria-label="Close Price Check" title="Close (Esc)" />
            )}
          </div>
        </div>

        {/* Paste Drawer */}
        {pasteOpen && (
          <div className="shrink-0 border-b border-[#1C1915] bg-[#090807] px-3 py-2.5">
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
          <div ref={evalBodyRef} className="poe-eval-body flex min-h-0 flex-1 flex-col" data-overflow={bodyOverflow}>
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
                  <div
                    aria-hidden="true"
                    className="mx-auto my-1.5 h-px w-[82%] bg-gradient-to-r from-transparent via-[#4A3D2B] to-transparent"
                  />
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

                <div className="shrink-0 border-t border-[#1C1915] bg-[#080706] px-3 py-2">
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
                <PoEItemNameplate {...parsedItem} state={parsedItem} />
                {isCurrency && <CurrencyDescription item={parsedItem} />}

                {/* Compact "← Change Item" subbar whenever a Unique was picked (or "Search Any" was used) */}
                {canChangeUnidentifiedItem && (
                  <div className="mx-2.5 mb-1.5 flex shrink-0 items-center justify-between gap-2 border border-[#2B251D] bg-[#0A0908] px-2 py-1 text-[10.5px]">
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

                {upgradeComparisonEnabled && !isCurrency && !isGem && !isWaystone &&
                  !parsedItem.unidentified && !localeWarning && !parsing && (
                  <Suspense fallback={null}>
                    <UpgradeComparison key={parsedItem.rawText} text={parsedItem.rawText} />
                  </Suspense>
                )}
                {!isCurrency && (
                  <PriceCheckTooltipBody item={parsedItem} filters={filters} properties={propertyRows}
                    league={league} score={scoreDetailByModIndex} danger={dangerByModIndex} onHover={setHoverAnchor}
                    showHidden={showHiddenMods} toggleHidden={() => setShowHiddenMods(v => !v)}
                    refresh={unmatchedModCount > 0 && (
                      <button type="button" className="poe-disclosure" disabled={refreshingTradeData}
                        onClick={() => void handleRefreshTradeDataAndReparse()}>
                        {refreshingTradeData ? "Refreshing…" : "Refresh filters · " + unmatchedModCount + " unmatched"}
                      </button>
                    )} />
                )}

                {/* 4. Three Clean Presets (with Configurable Persistent Broad %) + Fontin Base ⇄ Class Toggle */}
                {!isCurrency && (
                  <div className="poe-presets">
                    <div role="tablist" aria-label="Search presets" className="poe-tabs">
                      <button
                        type="button"
                        role="tab"
                        aria-selected={activePreset === "exact_match"}
                        onClick={() => void applyPreset(league, "exact_match")}
                        className="poe-tab font-poe"
                      >
                        Exact Match
                      </button>

                      <div
                        className="poe-broad-tab"
                        data-active={activePreset === "broad_10"}
                      >
                        <button
                          type="button"
                          role="tab"
                          aria-selected={activePreset === "broad_10"}
                          title={holdingVaalRolls ? "Click again to apply your Broad percentage to Vaal rolls too" : undefined}
                          onClick={() => void applyPreset(league, "broad_10")}
                          className="poe-tab poe-broad-trigger font-poe"
                        >
                          Broad
                        </button>
                        <div className="poe-broad-select-wrap">
                          <FlatSelect
                            compact
                            ariaLabel="Broad tolerance percentage"
                            className="poe-broad-select"
                            value={String(normalizeBroadPercent(broadPercent))}
                            onChange={(val) => {
                              const next = normalizeBroadPercent(val);
                              void updateSettings?.({ priceCheckBroadPercent: next });
                              void setBroadPercent(league, next);
                            }}
                            options={Array.from(
                              new Set<number>([
                                ...BROAD_PERCENT_OPTIONS,
                                normalizeBroadPercent(broadPercent),
                              ]),
                            )
                              .sort((a, b) => a - b)
                              .map((pct) => ({
                                value: String(pct),
                                label: `(-${pct}%)`,
                              }))}
                          />
                        </div>
                      </div>

                      {canPriceBase && <button
                        type="button"
                        role="tab"
                        aria-selected={activePreset === "crafting_base"}
                        onClick={() => void applyPreset(league, "crafting_base")}
                        title="Find modifiable items of this base and rarity. Keep item level, quality, augment sockets and fractured modifiers when present."
                        className="poe-tab font-poe"
                      >
                        Crafting Base
                      </button>}
                    </div>

                    {canToggleBaseVsCat && (
                      <PoeButton
                        size="xs"
                        variant={filters.matchBaseType ? "bronze" : "iron"}
                        onClick={() => {
                          if (!filters.matchBaseType && canPriceBase) {
                            void applyPreset(league, "crafting_base");
                          } else {
                            updateFilters({ matchBaseType: !filters.matchBaseType });
                          }
                        }}
                        title={
                          filters.matchBaseType
                            ? `Searching exact base "${parsedItem.baseType}". Click to broaden to all ${parsedItem.itemClass || "items in this class"}.`
                            : canPriceBase
                              ? `Find modifiable copies of "${parsedItem.baseType}" using Crafting Base.`
                              : `Searching all ${parsedItem.itemClass || "items in this class"}. Click to lock exact base "${parsedItem.baseType}".`
                        }
                        className="poe-match-mode"
                      >
                        <span className="font-poe shrink-0 text-[12px] font-normal tracking-[0.02em]">
                          {filters.matchBaseType ? "Base" : "Class"}
                        </span>
                      </PoeButton>
                    )}
                    {holdingVaalRolls && (
                      <span className="poe-vaal-hint" role="status">
                        Vaal overrolls held at Exact · Click Broad again to relax
                      </span>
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
                          disabled={editing || rateLimitRemainingSecs > 0 || searching}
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

                    {!hasListingsPane && !hasRateLimitBanner && (
                      <div className="flex shrink-0 items-center gap-1.5 px-2.5 pt-1.5 pb-1.5">
                        <PoeButton
                          size="md"
                          variant="bronze"
                          disabled={Boolean(localeWarning) || editing || rateLimitRemainingSecs > 0}
                          onClick={() => void runSearch(league)}
                          className="flex-1"
                        >
                          <span>Search</span>
                        </PoeButton>
                      </div>
                    )}
                  </>
                )}

                <PriceCheckResults compare={upgradeComparisonEnabled} league={league} parsedItem={parsedItem} filters={filters}
                  currencyIconBySlug={currencyIconBySlug} canToggleBaseVsCat={canToggleBaseVsCat}
                  enabledModFilterCount={enabledModFilterCount} handleDropWeakestMod={handleDropWeakestMod}
                  handleOpenCurrentTradeUrl={handleOpenCurrentTradeUrl} showCancelButton={showCancelButton}
                  onExchange={quickValuation?.isExchangeFastPath ? () => setForceTradeOnExchange(false) : undefined} />
              </>
            )}
              </>
            )}
          </div>
        )}

        {/* 7. Slim Bottom Strip (`Edit in Complex Query` + Collapsible Converter) */}
        <div className="shrink-0 border-t border-[#1C1915] bg-[#080706]">
          {converterOpen && (
            <div className="border-b border-[#1C1915] px-2.5 py-2">
              <CurrencyConverterWidget league={league} compact />
            </div>
          )}
          <div className="relative flex h-[24px] items-center justify-between px-2.5">
            {parsedItem && filters && !isExchangeCardMode && !showUnidentifiedPicker ? (
              <button
                type="button"
                onClick={() => {
                  const current = usePriceCheckStore.getState();
                  if (current.pendingDrafts.size || !current.filters || current.parsedItem !== parsedItem) return;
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
                  void exportPriceCheckToComplexQueryJson(
                    league,
                    parsedItem,
                    current.filters,
                    sourceLocale,
                  ).then((queryJson) => {
                    const latest = usePriceCheckStore.getState();
                    if (latest.parsedItem !== parsedItem || latest.filters !== current.filters || latest.pendingDrafts.size) return;
                    if (isTauriRuntime()) {
                      return openComplexQueryWithJson(
                        queryJson,
                        suggestedName,
                        sourceLocale,
                        league,
                      ).then(() => {
                        onClose();
                      });
                    } else {
                      return useComplexQueryStore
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
                  }).catch(err => {
                    if (usePriceCheckStore.getState().parsedItem === parsedItem) {
                      usePriceCheckStore.setState({ error: sanitizeUserError(err, "Could not export the current filters.", developerMode) });
                    }
                  });
                }}
                disabled={editing}
                title="Open this item in Complex Query Builder (weights, count groups, Live Search)"
                className="inline-flex items-center gap-1 text-[10px] text-[#A89370] transition-colors hover:text-[#EDE5D5]"
              >
                <SlidersHorizontal className="h-3 w-3" />
                <span>Edit in Complex Query</span>
              </button>
            ) : (
              <span />
            )}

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
      </div>

      {/* Viewport-Clamped Fixed Portal Hover Card */}
      <ModHoverCard anchor={hoverAnchor} />
    </>
  );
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
