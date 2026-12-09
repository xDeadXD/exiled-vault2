import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Coins,
  ExternalLink,
  Eye,
  HelpCircle,
  Info,
  Layers,
  Loader2,
  MessageSquare,
  RefreshCw,
  Scale,
  ShieldAlert,
  SlidersHorizontal,
  Sparkles,
  Star,
  X,
} from "lucide-react";
import { CurrencyConverterWidget } from "@/components/economy/CurrencyConverterWidget";
import { PoEItemNameplate } from "@/components/items/PoEItemNameplate";
import { PoEItemTooltip, rarityTextClass } from "@/components/items/PoEItemTooltip";
import { CurrencyExchangeCard } from "@/components/pricecheck/CurrencyExchangeCard";
import { ModHoverCard, type ModHoverAnchor } from "@/components/pricecheck/ModHoverCard";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { openComplexQueryWithJson } from "@/lib/complexQuery";
import { formatCompactNumber } from "@/lib/formatPrice";
import {
  buildPriceCheckTradeJson,
  copyTextToClipboard,
  loadDevSampleFixtures,
  openTradeUrlExternal,
  type DevSampleFixture,
} from "@/lib/priceCheck";
import { isTauriRuntime } from "@/lib/tauri";
import { useAppStore } from "@/store/useAppStore";
import { useComplexQueryStore } from "@/store/useComplexQueryStore";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import {
  usePriceCheckStore,
  type PriceCheckPresetId,
} from "@/store/usePriceCheckStore";
import type {
  CouldValueSignal,
  ModScoreDetail,
  ParsedItemMod,
  PriceCheckFilterState,
  PriceCheckListedAge,
  PriceCheckSaleMode,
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
  onClose: () => void;
}

type DisplayCurrencyPref = "auto" | "exalt" | "divine";

interface PropertyRowSpec {
  key: string;
  label: string;
  displayValue: string;
  minKey: keyof PriceCheckFilterState;
  maxKey?: keyof PriceCheckFilterState;
  defaultMin: number;
  isInteger?: boolean;
  autoReason?: string;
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
  if (diffSec < 60) return `${diffSec}s`;
  const min = Math.floor(diffSec / 60);
  if (min < 60) return `${min}m`;
  const hr = Math.floor(min / 60);
  if (hr < 24) return `${hr}h`;
  const days = Math.floor(hr / 24);
  if (days < 30) return `${days}d`;
  return `${Math.floor(days / 30)}mo`;
}

function formatModGutterTag(mod: ParsedItemMod): { text: string; colorClass: string } {
  if (mod.affixKind === "Prefix" && mod.tier !== null) {
    return { text: `P${mod.tier}`, colorClass: "text-[#8BA8D9]" };
  }
  if (mod.affixKind === "Suffix" && mod.tier !== null) {
    return { text: `S${mod.tier}`, colorClass: "text-[#A79AE6]" };
  }
  if (mod.isBonded) return { text: "B", colorClass: "text-[#92DFF5]" };
  switch (mod.group) {
    case "enchant":
      return { text: "En", colorClass: "text-[#B8D4F5]" };
    case "implicit":
      return { text: "Im", colorClass: "text-[#8FAEE6]" };
    case "fractured":
      return { text: "F", colorClass: "text-[#E4C684]" };
    case "desecrated":
      return { text: "D", colorClass: "text-[#74DF84]" };
    case "crafted":
      return { text: "C", colorClass: "text-[#95C8FF]" };
    case "rune":
      return { text: "R", colorClass: "text-[#8FD4F0]" };
    case "skill":
      return { text: "Sk", colorClass: "text-[#DFC38E]" };
    default:
      return { text: mod.tier !== null ? `T${mod.tier}` : "E", colorClass: "text-[#7E96C2]" };
  }
}

function couldValueTierStyle(tier: string): {
  pillCls: string;
  barCls: string;
} {
  switch (tier) {
    case "High Potential":
      return {
        pillCls: "border-[#2F6A40] bg-[#162C1D] text-[#7CE58C]",
        barCls: "bg-gradient-to-r from-[#56B868] to-[#DFC38E]",
      };
    case "Decent / Sellable":
      return {
        pillCls: "border-[#6E5D42] bg-[#282013] text-[#E9D199]",
        barCls: "bg-[#C8A866]",
      };
    case "Crafting Base":
      return {
        pillCls: "border-[#7A5E35] bg-[#261C10] text-[#DFB574]",
        barCls: "bg-[#C88E46]",
      };
    case "Niche / Check":
      return {
        pillCls: "border-[#3C4F78] bg-[#172033] text-[#9EB7F5]",
        barCls: "bg-[#6C8AD6]",
      };
    default:
      return {
        pillCls: "border-[#36312B] bg-[#1A1816] text-[#9A9184]",
        barCls: "bg-[#635B51]",
      };
  }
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
  onClose,
}: PriceCheckPopupProps) {
  const parsedItem = usePriceCheckStore((s) => s.parsedItem);
  const couldValue = usePriceCheckStore((s) => s.couldValue);
  const waystoneDanger = usePriceCheckStore((s) => s.waystoneDanger);
  const quickValuation = usePriceCheckStore((s) => s.quickValuation);
  const filters = usePriceCheckStore((s) => s.filters);
  const activePreset = usePriceCheckStore((s) => s.activePreset);
  const dirtyFilters = usePriceCheckStore((s) => s.dirtyFilters);
  const parsing = usePriceCheckStore((s) => s.parsing);
  const searching = usePriceCheckStore((s) => s.searching);
  const result = usePriceCheckStore((s) => s.result);
  const error = usePriceCheckStore((s) => s.error);

  const parseAndCheck = usePriceCheckStore((s) => s.parseAndCheck);
  const updateFilters = usePriceCheckStore((s) => s.updateFilters);
  const updateFiltersAndSearch = usePriceCheckStore((s) => s.updateFiltersAndSearch);
  const updateModFilter = usePriceCheckStore((s) => s.updateModFilter);
  const toggleCombinedMod = usePriceCheckStore((s) => s.toggleCombinedMod);
  const updateCombinedMod = usePriceCheckStore((s) => s.updateCombinedMod);
  const applyPreset = usePriceCheckStore((s) => s.applyPreset);
  const runSearch = usePriceCheckStore((s) => s.runSearch);

  const [pasteOpen, setPasteOpen] = useState(false);
  const [pasteDraft, setPasteDraft] = useState("");
  const [showSocketedAugments, setShowSocketedAugments] = useState(false);
  const [forceTradeOnExchange, setForceTradeOnExchange] = useState(false);
  const [hoverAnchor, setHoverAnchor] = useState<ModHoverAnchor | null>(null);
  const [displayCurr, setDisplayCurr] = useState<DisplayCurrencyPref>("auto");
  const [converterOpen, setConverterOpen] = useState(false);
  const [copiedListingId, setCopiedListingId] = useState<string | null>(null);
  const [devSamples, setDevSamples] = useState<DevSampleFixture[]>([]);

  const currencySnap = useEconomyStore((s) => s.categories[categoryCacheKey(league, "currency")]);
  const loadEconomyCategory = useEconomyStore((s) => s.loadCategory);

  useEffect(() => {
    if (!currencySnap && league) {
      void loadEconomyCategory(league, "currency", false);
    }
  }, [currencySnap, league, loadEconomyCategory]);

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

  useEffect(() => {
    setShowSocketedAugments(false);
    setForceTradeOnExchange(false);
    setHoverAnchor(null);
    if (initialRawText && initialRawText.trim().length > 0) {
      setPasteOpen(false);
      void parseAndCheck(league, initialRawText, true);
    } else if (isTauriRuntime()) {
      void parseAndCheck(league, null, true);
    } else if (!usePriceCheckStore.getState().parsedItem) {
      setPasteOpen(true);
    }
  }, [initialRawText, triggerNonce, league, parseAndCheck]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      void loadDevSampleFixtures().then(setDevSamples);
    }
  }, []);

  const isExchangeCardMode = Boolean(
    quickValuation?.isExchangeFastPath && !forceTradeOnExchange && !result,
  );
  const isCurrency = parsedItem?.rarity === "Currency";
  const isUnique = parsedItem?.rarity === "Unique";
  const isGem = parsedItem?.rarity === "Gem";
  const isWaystone = Boolean(
    parsedItem &&
      (parsedItem.tradeCategory === "map.waystone" || waystoneDanger?.isWaystone),
  );

  // Unified self-contained frame (`492px` equipment, `432px` Exchange Card), viewport-clamped
  const clampedBox = useMemo(() => {
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const width = isExchangeCardMode ? 448 : 544;
    const maxHeight = Math.max(440, Math.min(Math.round(vh * 0.90), 840));
    const left = Math.max(12, Math.min(Math.round(x), vw - width - 12));
    const top = Math.max(12, Math.min(Math.round(y), Math.max(12, vh - maxHeight - 12)));
    return { left, top, width, maxHeight };
  }, [x, y, isExchangeCardMode]);

  const autoPropReasonByKey = useMemo(() => {
    const map = new Map<string, string>();
    for (const p of couldValue?.selectedProperties ?? []) {
      map.set(p.key, p.reason);
    }
    return map;
  }, [couldValue]);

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

  const propertyRows = useMemo<PropertyRowSpec[]>(() => {
    if (!parsedItem || isExchangeCardMode || isCurrency) return [];
    const rows: PropertyRowSpec[] = [];
    if (parsedItem.weaponStats) {
      if (parsedItem.weaponStats.physicalDps > 0) {
        rows.push({
          key: "pdps",
          label: "Physical DPS",
          displayValue: parsedItem.weaponStats.physicalDps.toFixed(1),
          minKey: "minPdps",
          maxKey: "maxPdps",
          defaultMin: Math.floor(parsedItem.weaponStats.physicalDps * 0.9),
          autoReason: autoPropReasonByKey.get("pdps"),
        });
      }
      if (
        parsedItem.weaponStats.elementalDps > 0 &&
        parsedItem.weaponStats.elementalDps >= parsedItem.weaponStats.totalDps * 0.4
      ) {
        rows.push({
          key: "edps",
          label: "Elemental DPS",
          displayValue: parsedItem.weaponStats.elementalDps.toFixed(1),
          minKey: "minEdps",
          defaultMin: Math.floor(parsedItem.weaponStats.elementalDps * 0.9),
          autoReason: autoPropReasonByKey.get("edps"),
        });
      }
      if (
        parsedItem.weaponStats.totalDps > 0 &&
        Math.abs(parsedItem.weaponStats.totalDps - parsedItem.weaponStats.physicalDps) > 1
      ) {
        rows.push({
          key: "dps",
          label: "Total DPS",
          displayValue: parsedItem.weaponStats.totalDps.toFixed(1),
          minKey: "minDps",
          maxKey: "maxDps",
          defaultMin: Math.floor(parsedItem.weaponStats.totalDps * 0.9),
          autoReason: autoPropReasonByKey.get("dps"),
        });
      }
    }
    if (parsedItem.defenseStats) {
      const d = parsedItem.defenseStats;
      if (d.armour) {
        rows.push({
          key: "ar",
          label: "Armour",
          displayValue: String(Math.round(d.armour)),
          minKey: "minArmour",
          maxKey: "maxArmour",
          defaultMin: Math.floor(d.armour * 0.9),
          isInteger: true,
          autoReason: autoPropReasonByKey.get("ar"),
        });
      }
      if (d.evasion) {
        rows.push({
          key: "ev",
          label: "Evasion Rating",
          displayValue: String(Math.round(d.evasion)),
          minKey: "minEvasion",
          maxKey: "maxEvasion",
          defaultMin: Math.floor(d.evasion * 0.9),
          isInteger: true,
          autoReason: autoPropReasonByKey.get("ev"),
        });
      }
      if (d.energyShield) {
        rows.push({
          key: "es",
          label: "Energy Shield",
          displayValue: String(Math.round(d.energyShield)),
          minKey: "minEnergyShield",
          maxKey: "maxEnergyShield",
          defaultMin: Math.floor(d.energyShield * 0.9),
          isInteger: true,
          autoReason: autoPropReasonByKey.get("es"),
        });
      }
      if (d.runicWard) {
        rows.push({
          key: "ward",
          label: "Runic Ward",
          displayValue: String(Math.round(d.runicWard)),
          minKey: "minRunicWard",
          maxKey: "maxRunicWard",
          defaultMin: Math.floor(d.runicWard * 0.9),
          isInteger: true,
          autoReason: autoPropReasonByKey.get("ward"),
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
          autoReason: autoPropReasonByKey.get("spirit"),
        });
      }
    }
    if (parsedItem.waystoneStats) {
      const w = parsedItem.waystoneStats;
      if (w.tier !== null) {
        rows.push({
          key: "waystone_tier",
          label: "Waystone Tier",
          displayValue: String(w.tier),
          minKey: "minWaystoneTier",
          maxKey: "maxWaystoneTier",
          defaultMin: w.tier,
          isInteger: true,
          autoReason: autoPropReasonByKey.get("waystone_tier"),
        });
      }
      if (w.itemRarity) {
        rows.push({
          key: "waystone_iir",
          label: "Item Rarity",
          displayValue: `+${Math.round(w.itemRarity)}%`,
          minKey: "minWaystoneIir",
          maxKey: "maxWaystoneIir",
          defaultMin: Math.floor(w.itemRarity * 0.9),
          isInteger: true,
          autoReason: autoPropReasonByKey.get("waystone_iir"),
        });
      }
      if (w.packSize) {
        rows.push({
          key: "waystone_pack",
          label: "Pack Size",
          displayValue: `+${Math.round(w.packSize)}%`,
          minKey: "minWaystonePackSize",
          maxKey: "maxWaystonePackSize",
          defaultMin: Math.floor(w.packSize * 0.9),
          isInteger: true,
          autoReason: autoPropReasonByKey.get("waystone_pack"),
        });
      }
    }
    if (parsedItem.sockets && parsedItem.sockets > 0) {
      const sockCount = parsedItem.socketedRuneCount ?? 0;
      const openCount =
        parsedItem.openAugmentSockets ?? Math.max(0, parsedItem.sockets - sockCount);
      rows.push({
        key: "sockets",
        label: "Augmentable Sockets",
        displayValue:
          sockCount > 0 ? `${parsedItem.sockets} (${openCount} open)` : String(parsedItem.sockets),
        minKey: "minSockets",
        maxKey: "maxSockets",
        defaultMin: parsedItem.sockets,
        isInteger: true,
        autoReason: autoPropReasonByKey.get("sockets"),
      });
    }
    return rows;
  }, [parsedItem, isExchangeCardMode, isCurrency, autoPropReasonByKey]);

  // Split ALL modifiers into Intrinsic (ALWAYS 100% VISIBLE — zero hidden mods!) vs Socketed Augments
  const { intrinsicModRows, socketedAugmentRows } = useMemo(() => {
    if (!parsedItem || !filters) {
      return { intrinsicModRows: [], socketedAugmentRows: [] };
    }
    let cursor = 0;
    const intrinsic = [];
    const augments = [];

    for (let modIndex = 0; modIndex < parsedItem.mods.length; modIndex += 1) {
      const mod = parsedItem.mods[modIndex];
      const scoreDetail = scoreDetailByModIndex.get(modIndex) ?? null;
      const dangerMatch = dangerByModIndex.get(modIndex) ?? null;
      let filterIdx: number | null = null;
      let filter = null;
      if (mod.statId && cursor < filters.mods.length) {
        filterIdx = cursor;
        filter = filters.mods[cursor];
        cursor += 1;
      }
      const row = { mod, modIndex, filterIdx, filter, scoreDetail, dangerMatch };
      if (mod.group === "rune") {
        augments.push(row);
      } else {
        intrinsic.push(row);
      }
    }

    return { intrinsicModRows: intrinsic, socketedAugmentRows: augments };
  }, [parsedItem, filters, scoreDetailByModIndex, dangerByModIndex]);

  const combinedModRows = filters?.combinedMods ?? [];

  const coveredMemberModIndices = useMemo(() => {
    const set = new Set<number>();
    for (const c of combinedModRows) {
      if (c.enabled) {
        for (const mIdx of c.memberModIndices) set.add(mIdx);
      }
    }
    return set;
  }, [combinedModRows]);

  const emptyAffixLines = useMemo(() => {
    if (!parsedItem) return [];
    const hasAffixData = parsedItem.mods.some(
      (m) => m.affixKind === "Prefix" || m.affixKind === "Suffix",
    );
    if (!hasAffixData) return [];
    const maxSlots = parsedItem.rarity === "Rare" ? 3 : parsedItem.rarity === "Magic" ? 1 : 0;
    if (maxSlots === 0) return [];
    const prefixes = parsedItem.mods.filter((m) => m.affixKind === "Prefix").length;
    const suffixes = parsedItem.mods.filter((m) => m.affixKind === "Suffix").length;
    const lines: string[] = [];
    if (prefixes < maxSlots) {
      const n = maxSlots - prefixes;
      lines.push(`${n} Open ${n === 1 ? "Prefix" : "Prefixes"}`);
    }
    if (suffixes < maxSlots) {
      const n = maxSlots - suffixes;
      lines.push(`${n} Open ${n === 1 ? "Suffix" : "Suffixes"}`);
    }
    return lines;
  }, [parsedItem]);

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

    if (quickValuation) {
      const useDiv =
        displayCurr === "divine" ||
        (displayCurr === "auto" && quickValuation.unitDivine >= 1);
      return {
        valueText: formatCompactNumber(
          useDiv ? quickValuation.unitDivine : quickValuation.unitExalt,
        ),
        kind: (useDiv ? "divine" : "exalt") as CurrencyKind,
        rangeText: quickValuation.source === "poe.ninja" ? "poe.ninja" : "Market estimate",
        reliability: { label: "Cached", colorClass: "text-[#C5BCB0]" },
      };
    }

    return null;
  }, [quickValuation, result, displayCurr]);

  const handleParseDraft = () => {
    if (!pasteDraft.trim()) return;
    setPasteOpen(false);
    setForceTradeOnExchange(false);
    setHoverAnchor(null);
    void parseAndCheck(league, pasteDraft, true);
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
    if (e.key === "Enter" && !pasteOpen && parsedItem && !searching) {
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
    if (!parsedItem || !filters || !parsedItem.baseType || parsedItem.baseType === parsedItem.name) {
      return undefined;
    }
    const labelText = (() => {
      if (filters.matchBaseType) return parsedItem.baseType;
      const cls = parsedItem.itemClass || "Any";
      const singular = cls.toLowerCase().replace(/s$/, "");
      if (singular.length >= 4 && parsedItem.baseType.toLowerCase().includes(singular)) {
        return `${cls} (Any Base)`;
      }
      return `${cls} (${parsedItem.baseType})`;
    })();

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
        className={`font-poe inline-flex max-w-full items-center gap-1 truncate text-[15px] font-medium leading-[1.15] tracking-[0.035em] text-[#EDE5D5]/95 ${
          canToggleBaseVsCat ? "cursor-pointer hover:text-white hover:underline" : "cursor-default"
        }`}
      >
        <span className="truncate">{labelText}</span>
        {canToggleBaseVsCat && (
          <span className="rounded-[2px] border border-[#6E5D42]/70 bg-[#0E0C0A]/80 px-1 py-[0.5px] font-sans text-[8.5px] font-medium tracking-normal uppercase text-[#D8C293]">
            {filters.matchBaseType ? "Base" : "Class"}
          </span>
        )}
      </button>
    );
  }, [parsedItem, filters, canToggleBaseVsCat, updateFilters]);

  const activeFilterCount = useMemo(() => {
    if (!filters) return 0;
    let c = filters.mods.filter((m) => m.enabled).length;
    c += (filters.combinedMods ?? []).filter((cm) => cm.enabled).length;
    for (const p of propertyRows) {
      const minV = filters[p.minKey];
      const maxV = p.maxKey ? filters[p.maxKey] : null;
      if ((minV !== null && minV !== undefined) || (maxV !== null && maxV !== undefined)) {
        c += 1;
      }
    }
    return c;
  }, [filters, propertyRows]);

  const noValuableModsDetected = Boolean(
    parsedItem &&
      !isUnique &&
      !isCurrency &&
      !isGem &&
      !isWaystone &&
      couldValue &&
      couldValue.selectedModIndices.length === 0 &&
      couldValue.selectedProperties.length === 0 &&
      !(couldValue.combinedMods ?? []).some((c) => c.enabled),
  );

  const dangerousSummaryMatches = useMemo(() => {
    if (!waystoneDanger?.isWaystone) return [];
    return waystoneDanger.matches.filter(
      (m) => m.severity === "Deadly" || m.severity === "Caution",
    );
  }, [waystoneDanger]);

  const socketsBadgeInfo = useMemo(() => {
    if (!parsedItem || !parsedItem.sockets || parsedItem.sockets <= 0) return null;
    const total = parsedItem.sockets;
    const socketed = parsedItem.socketedRuneCount ?? 0;
    const bonded = parsedItem.bondedRuneCount ?? 0;
    const open = parsedItem.openAugmentSockets ?? Math.max(0, total - socketed);
    const detail =
      socketed > 0
        ? bonded > 0
          ? `${socketed} socketed · ${bonded} bonded · ${open} open`
          : `${socketed} socketed · ${open} open`
        : `${total} open`;
    return { total, socketed, bonded, open, detail };
  }, [parsedItem]);

  return (
    <>
      <div
        aria-hidden="true"
        onMouseDown={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
        className={`pointer-events-auto fixed inset-0 z-40 ${
          dimBackdrop ? "bg-[#080705]/65 backdrop-blur-[2px]" : "bg-transparent"
        }`}
      />

      {/* Unified Self-Contained Obsidian-Gold PoE 2 Card */}
      <div
        role="dialog"
        aria-label="ExileVault II Price Check"
        onKeyDown={handleKeyDownInside}
        style={{
          left: `${clampedBox.left}px`,
          top: `${clampedBox.top}px`,
          width: `${clampedBox.width}px`,
          maxHeight: `${clampedBox.maxHeight}px`,
        }}
        className="pointer-events-auto fixed z-50 flex max-w-[calc(100vw-24px)] flex-col overflow-hidden rounded-[3px] border border-[#443A2E] bg-[#0D0C0A]/97 text-[#EDE5D5] shadow-[0_22px_60px_rgba(0,0,0,0.95),0_0_0_1px_rgba(110,93,66,0.24)] backdrop-blur-[6px]"
      >
        {/* 1. Native 28px Titlebar */}
        <div className="flex h-[28px] shrink-0 items-center justify-between border-b border-[#24201B] bg-[#141210] px-2.5">
          <div className="flex min-w-0 items-center gap-1.5">
            <Scale className="h-3.5 w-3.5 shrink-0 text-[#B39869]" />
            <span className="truncate text-[11px] font-medium text-[#9D9487]">
              ExileVault II · Price Check{" "}
              <span className="text-[#E5DDD0]">({league})</span>
            </span>
          </div>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setPasteOpen((v) => !v)}
              title="Paste Path of Exile 2 item text"
              className={`flex h-[20px] items-center gap-1 rounded-[2px] px-1.5 text-[10px] transition-colors ${
                pasteOpen
                  ? "bg-[#30281E] text-[#EDE5D5]"
                  : "text-[#8C8375] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
              }`}
            >
              <ClipboardPaste className="h-3 w-3" />
              <span>Paste</span>
            </button>
            {!isExchangeCardMode && (
              <button
                type="button"
                disabled={searching || !parsedItem}
                onClick={() => void runSearch(league)}
                title="Refresh live trade listings"
                className="flex h-[20px] w-[20px] items-center justify-center rounded-[2px] text-[#8C8375] transition-colors hover:bg-[#1F1C18] hover:text-[#EDE5D5] disabled:opacity-40"
              >
                <RefreshCw className={`h-3 w-3 ${searching ? "animate-spin text-[#DFC38E]" : ""}`} />
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              aria-label="Close Price Check"
              title="Close (Esc)"
              className="flex h-[20px] w-[20px] items-center justify-center rounded-[2px] text-[#8C8375] transition-colors hover:bg-[#2E1818] hover:text-[#F0A4A4]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {/* Paste Drawer */}
        {pasteOpen && (
          <div className="shrink-0 border-b border-[#2A251F] bg-[#13110E] px-3 py-2.5">
            <div className="flex items-center justify-between text-[11px] text-[#C5BCB0]">
              <span>Paste PoE 2 Ctrl+C / Ctrl+Alt+C item text</span>
              <button
                type="button"
                onClick={handleParseDraft}
                disabled={!pasteDraft.trim()}
                className="rounded-[2px] border border-[#6E5D42] bg-[#3E362A] px-2.5 py-0.5 text-[11px] font-medium text-[#EDE5D5] hover:bg-[#4F4434] disabled:opacity-45"
              >
                Evaluate
              </button>
            </div>
            <textarea
              rows={3}
              value={pasteDraft}
              onChange={(e) => setPasteDraft(e.target.value)}
              placeholder="Rarity: Rare&#10;Storm Stride&#10;Sekhema Sandals&#10;--------..."
              className="mt-1.5 w-full rounded-[2px] border border-[#2A251F] bg-[#0B0A08] p-1.5 font-mono text-[10.5px] text-[#EDE5D5] placeholder-[#6E665A] focus:border-[#6E5D42] focus:outline-none"
            />
            {devSamples.length > 0 && (
              <div className="mt-2 flex flex-wrap gap-1.5">
                {devSamples.map((s) => (
                  <button
                    key={s.id}
                    type="button"
                    onClick={() => {
                      setPasteDraft(s.rawText);
                      setPasteOpen(false);
                      setForceTradeOnExchange(false);
                      setHoverAnchor(null);
                      void parseAndCheck(league, s.rawText, true);
                    }}
                    className="rounded-[2px] border border-[#2D2822] bg-[#1B1815] px-2 py-0.5 text-[10px] transition-colors hover:border-[#6E5D42]"
                  >
                    <span className={rarityTextClass(s.rarity)}>{s.label}</span>
                  </button>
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
            {error && (
              <div className="mt-1 rounded-[2px] border border-[#5C2B2B] bg-[#281414] px-3 py-1.5 text-[11px] text-[#F0A4A4]">
                {error}
              </div>
            )}
          </div>
        )}

        {/* Active Item Content */}
        {!parsing && parsedItem && filters && (
          <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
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

            {/* FAST PATH: All 14 poe.ninja Currency Exchange Categories (<10ms, 0 Trade2 Calls) */}
            {isExchangeCardMode && quickValuation ? (
              <CurrencyExchangeCard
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
            ) : (
              <>
                {/* 2B. Waystone Danger Callout Bar */}
                {isWaystone && dangerousSummaryMatches.length > 0 && (
                  <div className="mx-2.5 mb-1.5 shrink-0 rounded-[3px] border border-[#6E2A2A] bg-[#211111] px-2.5 py-1.5">
                    <div className="flex flex-wrap items-center justify-between gap-1.5">
                      <div className="flex items-center gap-1.5 text-[11px] font-semibold text-[#F28C8C]">
                        <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-[#E05A5A]" />
                        <span>Waystone Danger Warning</span>
                      </div>
                      <div className="flex items-center gap-1.5 text-[10px] font-semibold tabular-nums">
                        {(waystoneDanger?.deadlyCount ?? 0) > 0 && (
                          <span className="rounded-[2px] border border-[#7E2D2D] bg-[#361515] px-1.5 py-[1px] text-[#FF8C8C]">
                            {waystoneDanger?.deadlyCount} Deadly
                          </span>
                        )}
                        {(waystoneDanger?.cautionCount ?? 0) > 0 && (
                          <span className="rounded-[2px] border border-[#73511E] bg-[#2D200E] px-1.5 py-[1px] text-[#F0B85A]">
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
                          className={`rounded-[2px] border px-1.5 py-[1px] text-[10px] font-medium ${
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

                {/* 3. Item Metadata (iLvl + Augmentable Sockets) + Value Signal Strip */}
                {!isCurrency && (
                  <div className="mx-2.5 mb-1.5 flex shrink-0 flex-col gap-1.5 rounded-[3px] border border-[#24201B] bg-[#141210] px-2.5 py-1.5">
                    <div className="flex flex-wrap items-center justify-between gap-1.5 text-[10.5px]">
                      <div className="flex flex-wrap items-center gap-1.5 tabular-nums">
                        {parsedItem.itemLevel !== null && (
                          <button
                            type="button"
                            onClick={() =>
                              updateFilters({
                                minItemLevel:
                                  filters.minItemLevel !== null ? null : parsedItem.itemLevel,
                                maxItemLevel:
                                  filters.minItemLevel !== null
                                    ? null
                                    : (filters.maxItemLevel ?? null),
                              })
                            }
                            title="Click to toggle Item Level filter"
                            className={`rounded-[2px] border px-1.5 py-[1px] transition-colors ${
                              filters.minItemLevel !== null || (filters.maxItemLevel ?? null) !== null
                                ? "border-[#46639C] bg-[#22314F] text-[#B8CCFF]"
                                : "border-[#2D2822] bg-[#1A1815] text-[#B5ADA0] hover:border-[#4A4033]"
                            }`}
                          >
                            iLvl <strong className="text-[#EDE5D5]">{parsedItem.itemLevel}</strong>
                          </button>
                        )}

                        {parsedItem.quality !== null && parsedItem.quality > 0 && (
                          <span className="rounded-[2px] border border-[#2A251F] bg-[#1A1815] px-1.5 py-[1px] text-[#A8A092]">
                            Q <strong className="text-[#EDE5D5]">+{parsedItem.quality}%</strong>
                          </span>
                        )}

                        {socketsBadgeInfo && (
                          <button
                            type="button"
                            onClick={() =>
                              updateFilters({
                                minSockets:
                                  filters.minSockets !== null ? null : socketsBadgeInfo.total,
                                maxSockets:
                                  filters.minSockets !== null
                                    ? null
                                    : (filters.maxSockets ?? null),
                              })
                            }
                            title={`Augmentable Sockets: ${socketsBadgeInfo.total} (${socketsBadgeInfo.detail}). Replaceable socketed runes are excluded from price filters.`}
                            className={`rounded-[2px] border px-1.5 py-[1px] transition-colors ${
                              filters.minSockets !== null || (filters.maxSockets ?? null) !== null
                                ? "border-[#46639C] bg-[#22314F] text-[#B8CCFF]"
                                : "border-[#2D2822] bg-[#1A1815] text-[#B5ADA0] hover:border-[#4A4033]"
                            }`}
                          >
                            Sockets <strong className="text-[#DFC38E]">{socketsBadgeInfo.total}</strong>
                            {socketsBadgeInfo.socketed > 0 && (
                              <span className="ml-1 text-[9.5px] text-[#8FD4F0]">
                                ({socketsBadgeInfo.open} open)
                              </span>
                            )}
                          </button>
                        )}

                        <button
                          type="button"
                          onClick={() =>
                            updateFilters({
                              corrupted:
                                filters.corrupted === "no"
                                  ? "any"
                                  : filters.corrupted === "any"
                                    ? "yes"
                                    : "no",
                            })
                          }
                          title="Cycle Corrupted filter (Modifiable / Any / Corrupted)"
                          className={`rounded-[2px] border px-1.5 py-[1px] font-medium transition-colors ${
                            parsedItem.twiceCorrupted
                              ? "border-[#7A2D2D] bg-[#301516] text-[#F08888]"
                              : filters.corrupted === "yes" ||
                                  (parsedItem.corrupted && filters.corrupted !== "no")
                                ? "border-[#6A2B2B] bg-[#2A1516] text-[#E68282]"
                                : filters.corrupted === "no"
                                  ? "border-[#394A6B] bg-[#1D2534] text-[#9BB4F0]"
                                  : "border-[#2F2B26] bg-[#1A1816] text-[#9A9285]"
                          }`}
                        >
                          {parsedItem.twiceCorrupted
                            ? "Twice Corrupted"
                            : filters.corrupted === "yes"
                              ? "Corrupted"
                              : filters.corrupted === "no"
                                ? "Modifiable"
                                : parsedItem.corrupted
                                  ? "Corrupted · Any"
                                  : "Any Corrupt"}
                        </button>

                        {parsedItem.mirrored && (
                          <span className="rounded-[2px] border border-[#354E70] bg-[#162333] px-1.5 py-[1px] text-[#92B4F2]">
                            Mirrored
                          </span>
                        )}
                      </div>

                      <div className="w-[104px] shrink-0">
                        <FlatSelect
                          ariaLabel="Filter rarity"
                          compact
                          value={filters.rarityFilter ?? ""}
                          onChange={(val) => updateFilters({ rarityFilter: val || null })}
                          options={[
                            { value: "", label: "Any Rarity" },
                            { value: "nonunique", label: "Non-Unique" },
                            { value: "rare", label: "Rare" },
                            { value: "magic", label: "Magic" },
                            { value: "normal", label: "Normal" },
                            { value: "unique", label: "Unique" },
                          ]}
                        />
                      </div>
                    </div>

                    {couldValue && <CouldValueStrip signal={couldValue} />}
                  </div>
                )}

                {/* 4. Unified Aligned Filter & Modifier Grid — ALL Intrinsic Mods Always Visible */}
                {!isCurrency && (
                  <div className="flex shrink-0 flex-col px-2.5">
                    <div className="grid shrink-0 grid-cols-[28px_1fr_54px_54px] items-center gap-x-1.5 border-b border-[#24201B] pb-1 text-[9.5px] font-semibold tracking-wider text-[#857C6E] uppercase">
                      <span className="text-center">Tier</span>
                      <div className="flex items-center justify-between pr-1">
                        <span>
                          Filters ({activeFilterCount} active) · Hover mod for details
                        </span>
                        {emptyAffixLines.length > 0 && (
                          <span className="font-normal tracking-normal normal-case text-[#7D7569]">
                            {emptyAffixLines.join(" · ")}
                          </span>
                        )}
                      </div>
                      <span className="border-l border-[#26221D] pl-1 text-center">Min</span>
                      <span className="text-center">Max</span>
                    </div>

                    <div
                      onScroll={() => setHoverAnchor(null)}
                      className={`flex flex-col gap-[3px] overflow-y-auto py-1.5 pr-0.5 ${
                        isWaystone && dangerousSummaryMatches.length > 0
                          ? "max-h-[224px]"
                          : "max-h-[268px]"
                      }`}
                    >
                      {/* Honest notice when 0 valuable modifiers crossed the threshold */}
                      {noValuableModsDetected && activeFilterCount === 0 && (
                        <div className="mb-0.5 flex items-center gap-1.5 rounded-[2px] border border-[#2B2620] bg-[#151311] px-2 py-1 text-[10.5px] text-[#9A9184]">
                          <Info className="h-3 w-3 shrink-0 text-[#857C6E]" />
                          <span>
                            No high-value modifiers detected — select modifiers manually to narrow results.
                          </span>
                        </div>
                      )}

                      {/* Active Item Level filter row */}
                      {parsedItem.itemLevel !== null &&
                        (filters.minItemLevel !== null || (filters.maxItemLevel ?? null) !== null) && (
                          <div className="grid grid-cols-[28px_1fr_54px_54px] items-center gap-x-1.5">
                            <span className="text-center text-[10px] font-semibold text-[#8BA8D9]">
                              iL
                            </span>
                            <button
                              type="button"
                              onClick={() =>
                                updateFilters({ minItemLevel: null, maxItemLevel: null })
                              }
                              className="flex h-[24px] min-w-0 items-center justify-between rounded-[2px] border border-[#455F94] bg-[#223250] px-2 text-[11.5px] text-[#BDD0FF] transition-colors hover:bg-[#2A3D61]"
                            >
                              <span>Item Level</span>
                              <strong className="tabular-nums">{parsedItem.itemLevel}</strong>
                            </button>
                            <InlineRangeInputs
                              active
                              minVal={filters.minItemLevel}
                              maxVal={filters.maxItemLevel ?? null}
                              minPlaceholder={String(parsedItem.itemLevel)}
                              onChangeMin={(v) =>
                                updateFilters({ minItemLevel: v !== null ? Math.round(v) : null })
                              }
                              onChangeMax={(v) =>
                                updateFilters({ maxItemLevel: v !== null ? Math.round(v) : null })
                              }
                            />
                          </div>
                        )}

                      {/* Synthesized Combined Complex-Query Rows (`SUM` / `CNT ≥K`) */}
                      {combinedModRows.map((cf) => {
                        const isCount = cf.mode === "count";
                        return (
                          <div
                            key={cf.id}
                            className="grid grid-cols-[28px_1fr_54px_54px] items-center gap-x-1.5"
                          >
                            <span
                              title="Combined group matching cross-element equivalents"
                              className="flex items-center justify-center gap-0.5 text-[10.5px] font-bold text-[#E5C98B]"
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
                                className={`flex h-[24px] min-w-0 flex-1 items-center justify-between gap-1.5 rounded-[2px] border px-2 text-left text-[11px] leading-none transition-colors tabular-nums focus:outline-none ${
                                  cf.enabled
                                    ? "border-[#8C7141] bg-[#2D2415] text-[#F5E3BA]"
                                    : "border-[#382F22] bg-[#1A1611] text-[#D4C3A1] hover:border-[#6E5D42] hover:text-[#F5E3BA]"
                                }`}
                              >
                                <span className="truncate font-medium">{cf.summaryText}</span>
                              </button>

                              <button
                                type="button"
                                onClick={() =>
                                  updateCombinedMod(cf.id, {
                                    mode: isCount ? "weight" : "count",
                                    enabled: true,
                                  })
                                }
                                title={
                                  isCount
                                    ? `Count mode (at least ${cf.countMin} matching mods). Click to switch to Weighted Sum.`
                                    : "Weighted Sum mode. Click to switch to Count mode."
                                }
                                className={`h-[22px] shrink-0 rounded-[2px] border px-1.5 text-[9px] font-semibold uppercase tabular-nums transition-colors ${
                                  isCount
                                    ? "border-[#4A6A9C] bg-[#18253A] text-[#A8C4FF]"
                                    : "border-[#6E5D42] bg-[#241D12] text-[#E8CF96]"
                                }`}
                              >
                                {isCount ? `CNT≥${cf.countMin}` : "SUM"}
                              </button>
                            </div>

                            {isCount ? (
                              <InlineRangeInputs
                                active={cf.enabled}
                                minVal={cf.countMin}
                                maxVal={null}
                                minPlaceholder={String(cf.countMin)}
                                hideMax
                                onChangeMin={(v) =>
                                  updateCombinedMod(cf.id, {
                                    countMin: v !== null ? Math.max(1, Math.round(v)) : 1,
                                    enabled: true,
                                  })
                                }
                                onChangeMax={() => {}}
                              />
                            ) : (
                              <InlineRangeInputs
                                active={cf.enabled}
                                minVal={cf.min}
                                maxVal={cf.max}
                                minPlaceholder={String(cf.totalValue)}
                                onChangeMin={(v) =>
                                  updateCombinedMod(cf.id, { min: v, enabled: true })
                                }
                                onChangeMax={(v) =>
                                  updateCombinedMod(cf.id, { max: v, enabled: true })
                                }
                              />
                            )}
                          </div>
                        );
                      })}

                      {/* Combat / Defense / Waystone / Augmentable Sockets Property Rows */}
                      {propertyRows.map((prop) => {
                        const curMin = filters[prop.minKey] as number | null | undefined;
                        const curMax = prop.maxKey
                          ? (filters[prop.maxKey] as number | null | undefined)
                          : null;
                        const active =
                          (curMin !== null && curMin !== undefined) ||
                          (curMax !== null && curMax !== undefined);
                        const isSmartPicked = Boolean(prop.autoReason);

                        return (
                          <div
                            key={prop.key}
                            className="grid grid-cols-[28px_1fr_54px_54px] items-center gap-x-1.5"
                          >
                            <span
                              title={prop.autoReason || prop.label}
                              className="flex items-center justify-center text-[10px] font-semibold text-[#C8AE79]"
                            >
                              {isSmartPicked ? (
                                <Star className="h-3 w-3 fill-[#DFC38E] text-[#DFC38E]" />
                              ) : (
                                "Pr"
                              )}
                            </span>

                            <button
                              type="button"
                              onClick={() => {
                                const patch: Partial<PriceCheckFilterState> = {};
                                (patch as Record<string, unknown>)[prop.minKey] = active
                                  ? null
                                  : prop.defaultMin;
                                if (prop.maxKey && active) {
                                  (patch as Record<string, unknown>)[prop.maxKey] = null;
                                }
                                updateFilters(patch);
                              }}
                              title={
                                prop.autoReason
                                  ? `${prop.autoReason} (click to toggle)`
                                  : `Click to filter by ${prop.label}`
                              }
                              className={`flex h-[24px] min-w-0 items-center justify-between rounded-[2px] border px-2 text-[11.5px] transition-colors tabular-nums focus:outline-none ${
                                active
                                  ? "border-[#455F94] bg-[#223250] text-[#C0D3FF]"
                                  : "border-[#26221D] bg-[#191715] text-[#C2BAB0] hover:border-[#3D362D] hover:bg-[#201D1A] hover:text-[#EDE5D5]"
                              }`}
                            >
                              <span className="truncate font-medium">{prop.label}</span>
                              <strong className={active ? "text-[#DCE6FF]" : "text-[#9AB4F2]"}>
                                {prop.displayValue}
                              </strong>
                            </button>

                            <InlineRangeInputs
                              active={active}
                              minVal={curMin ?? null}
                              maxVal={curMax ?? null}
                              minPlaceholder={String(prop.defaultMin)}
                              hideMax={!prop.maxKey}
                              onChangeMin={(v) => {
                                const patch: Partial<PriceCheckFilterState> = {};
                                (patch as Record<string, unknown>)[prop.minKey] =
                                  v !== null && prop.isInteger ? Math.round(v) : v;
                                updateFilters(patch);
                              }}
                              onChangeMax={(v) => {
                                if (!prop.maxKey) return;
                                const patch: Partial<PriceCheckFilterState> = {};
                                (patch as Record<string, unknown>)[prop.maxKey] =
                                  v !== null && prop.isInteger ? Math.round(v) : v;
                                updateFilters(patch);
                              }}
                            />
                          </div>
                        );
                      })}

                      {/* ALL Intrinsic Modifier Rows (Never Hidden) */}
                      {intrinsicModRows.map(
                        ({ mod, modIndex, filterIdx, filter, scoreDetail, dangerMatch }) => {
                          const matched = filterIdx !== null && filter !== null;
                          const enabled = Boolean(filter?.enabled);
                          const gutter = formatModGutterTag(mod);
                          const isAutoSelected = Boolean(scoreDetail?.autoSelected);
                          const coveredByCombined = coveredMemberModIndices.has(modIndex);
                          const canToggleScope = Boolean(
                            matched &&
                              enabled &&
                              mod.explicitStatId &&
                              ["fractured", "desecrated", "crafted"].includes(mod.group),
                          );
                          const isDeadly = dangerMatch?.severity === "Deadly";
                          const isCaution = dangerMatch?.severity === "Caution";
                          const isBonus = dangerMatch?.severity === "Bonus";

                          return (
                            <div
                              key={mod.key}
                              className="grid grid-cols-[28px_1fr_54px_54px] items-center gap-x-1.5"
                            >
                              <div className="flex items-center justify-center gap-0.5 text-[9.5px] font-semibold tabular-nums">
                                {isAutoSelected && (
                                  <Star className="h-2.5 w-2.5 shrink-0 fill-[#DFC38E] text-[#DFC38E]" />
                                )}
                                <span className={gutter.colorClass}>{gutter.text}</span>
                              </div>

                              <div className="flex min-w-0 items-center gap-1">
                                <button
                                  type="button"
                                  disabled={!matched}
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
                                      autoSelected: isAutoSelected,
                                    })
                                  }
                                  onMouseLeave={() => setHoverAnchor(null)}
                                  className={`flex h-[24px] min-w-0 flex-1 items-center justify-between gap-1.5 rounded-[2px] border px-2 text-left text-[11.5px] leading-none transition-colors tabular-nums focus:outline-none ${
                                    !matched
                                      ? "cursor-default border-transparent bg-transparent text-[#6E675C]"
                                      : isDeadly
                                        ? enabled
                                          ? "border-[#A13D3D] bg-[#3B181A] text-[#FFD0D0]"
                                          : "border-[#632626] bg-[#241213] text-[#F2A6A6] hover:border-[#8C3737]"
                                        : isCaution
                                          ? enabled
                                            ? "border-[#966826] bg-[#35250F] text-[#FFE0A6]"
                                            : "border-[#59411A] bg-[#21190D] text-[#E8C17A] hover:border-[#7E5B24]"
                                          : enabled
                                            ? "border-[#466196] bg-[#223250] text-[#C4D6FF]"
                                            : coveredByCombined
                                              ? "border-[#2D271E] bg-[#151310] text-[#8E8474] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                                              : "border-[#25211D] bg-[#191715] text-[#CFC7B9] hover:border-[#3E372E] hover:bg-[#201D1A] hover:text-[#EDE5D5]"
                                  }`}
                                >
                                  <span className="truncate">{mod.text.replace(/\n/g, " ")}</span>
                                  <div className="flex shrink-0 items-center gap-1">
                                    {coveredByCombined && !enabled && (
                                      <span className="rounded-[2px] bg-[#262015] px-1 py-[1px] text-[8.5px] font-semibold text-[#C9B17E]">
                                        In Σ
                                      </span>
                                    )}
                                    {(isDeadly || isCaution || isBonus) && (
                                      <span
                                        className={`rounded-[2px] px-1 py-[1px] text-[8.5px] font-bold uppercase ${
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
                                  </div>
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
                                        ? "Matching any explicit roll (click for exact tag)"
                                        : `Requiring exact ${mod.group} tag (click for any explicit)`
                                    }
                                    className="h-[22px] shrink-0 rounded-[2px] border border-[#383128] bg-[#171513] px-1.5 text-[9px] font-medium text-[#B8AE9E] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
                                  >
                                    {filter.useExplicitStat ? "Any" : "Tag"}
                                  </button>
                                )}
                              </div>

                              {matched && filter && filterIdx !== null ? (
                                <InlineRangeInputs
                                  active={enabled}
                                  minVal={filter.min}
                                  maxVal={filter.max}
                                  minPlaceholder={
                                    mod.primaryValue !== null ? String(mod.primaryValue) : "—"
                                  }
                                  disabledNumeric={mod.primaryValue === null}
                                  onChangeMin={(v) =>
                                    updateModFilter(filterIdx, { min: v, enabled: true })
                                  }
                                  onChangeMax={(v) =>
                                    updateModFilter(filterIdx, { max: v, enabled: true })
                                  }
                                />
                              ) : (
                                <div className="col-span-2 text-center text-[9.5px] text-[#5B554C]">
                                  —
                                </div>
                              )}
                            </div>
                          );
                        },
                      )}

                      {/* Separated Replaceable Socketed Augments (`rune` / `Bonded:`) Section */}
                      {socketedAugmentRows.length > 0 && (
                        <div className="mt-1 border-t border-[#221E1A] pt-1">
                          <button
                            type="button"
                            onClick={() => setShowSocketedAugments((v) => !v)}
                            className="flex w-full items-center justify-between rounded-[2px] px-1.5 py-0.5 text-[10px] text-[#7D9BB0] transition-colors hover:bg-[#16191D] hover:text-[#A4D0EB]"
                          >
                            <span>
                              Socketed Augments ({socketedAugmentRows.length}) · Excluded from
                              pricing
                            </span>
                            {showSocketedAugments ? (
                              <ChevronUp className="h-3 w-3" />
                            ) : (
                              <ChevronDown className="h-3 w-3" />
                            )}
                          </button>

                          {showSocketedAugments && (
                            <div className="mt-1 flex flex-col gap-[2px]">
                              {socketedAugmentRows.map(({ mod, scoreDetail }) => {
                                const gutter = formatModGutterTag(mod);
                                return (
                                  <div
                                    key={mod.key}
                                    className="grid grid-cols-[28px_1fr_54px_54px] items-center gap-x-1.5 opacity-80"
                                  >
                                    <span
                                      className={`text-center text-[9.5px] font-semibold ${gutter.colorClass}`}
                                    >
                                      {gutter.text}
                                    </span>
                                    <div
                                      onMouseEnter={(e) =>
                                        setHoverAnchor({
                                          rect: toHoverRect(e.currentTarget),
                                          mod,
                                          scoreDetail,
                                          autoSelected: false,
                                        })
                                      }
                                      onMouseLeave={() => setHoverAnchor(null)}
                                      className="flex h-[22px] items-center truncate rounded-[2px] border border-[#22303B] bg-[#11171D] px-2 text-[11px] text-[#8BBAD4]"
                                    >
                                      <span className="truncate">
                                        {mod.text.replace(/\n/g, " ")}
                                      </span>
                                    </div>
                                    <div className="col-span-2 text-center text-[9.5px] text-[#5A6A76]">
                                      Socketed
                                    </div>
                                  </div>
                                );
                              })}
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  </div>
                )}

                {/* 5. Four One-Click Presets */}
                {!isCurrency && (
                  <div className="flex shrink-0 flex-wrap items-center justify-center gap-1.5 border-t border-[#221E1A] bg-[#12100E] px-2.5 py-1.5 text-[10.5px]">
                    {(
                      [
                        { id: "smart_value", label: "Smart Value", isStar: true },
                        { id: "high_tier_strict", label: "High-Tier Strict" },
                        { id: "broad_15", label: "Broad (-15%)" },
                        { id: "crafting_base", label: "Crafting Base" },
                      ] as { id: PriceCheckPresetId; label: string; isStar?: boolean }[]
                    ).map((p) => {
                      const active = activePreset === p.id;
                      return (
                        <button
                          key={p.id}
                          type="button"
                          disabled={searching}
                          onClick={() => void applyPreset(league, p.id)}
                          className={`inline-flex items-center gap-1 rounded-[2px] border px-2 py-0.5 transition-colors disabled:opacity-50 ${
                            active
                              ? "border-[#7E6A49] bg-[#2D2418] font-medium text-[#F2E5C6]"
                              : "border-[#2A251F] bg-[#181614] text-[#9A9184] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                          }`}
                        >
                          <span
                            className={`text-[10px] leading-none ${
                              active ? "text-[#E5C98B]" : "text-[#7A7062]"
                            }`}
                          >
                            {p.isStar ? "★" : active ? "◆" : "◇"}
                          </span>
                          <span>{p.label}</span>
                        </button>
                      );
                    })}
                  </div>
                )}

                {/* 6. Recessed Estimated Value Strip */}
                <div className="flex shrink-0 items-center justify-between gap-3 border-y border-[#28241F] bg-[#0B0A08] px-3.5 py-1.5">
                  <div className="flex flex-col">
                    <div className="flex items-center gap-1 text-[9.5px] tracking-wider text-[#857C6E] uppercase">
                      <span>Estimated Value</span>
                      <span
                        title={
                          result?.stats.divineToExalt
                            ? `Computed from live Path of Exile 2 trade listings normalized via poe.ninja (1 Divine = ${formatCompactNumber(result.stats.divineToExalt)} Exalt).`
                            : "Computed from live Path of Exile 2 trade listings or cached market rates."
                        }
                        className="inline-flex cursor-help items-center text-[#6E665A] hover:text-[#C5BCB0]"
                      >
                        <HelpCircle className="h-2.5 w-2.5" />
                      </span>
                    </div>
                    <div className="mt-0.5 flex items-center gap-2 text-[10px] text-[#857C6E] tabular-nums">
                      <span>
                        Range:{" "}
                        <strong className="font-medium text-[#C5BCB0]">
                          {estimatedDisplay?.rangeText ?? "—"}
                        </strong>
                      </span>
                      <span>·</span>
                      <span>
                        Confidence:{" "}
                        <strong
                          className={`font-medium ${estimatedDisplay?.reliability.colorClass ?? "text-[#857C6E]"}`}
                        >
                          {estimatedDisplay?.reliability.label ?? "—"}
                        </strong>
                      </span>
                    </div>
                  </div>

                  <div className="flex items-center gap-1.5 text-[18px] font-bold leading-none text-[#EDE5D5] tabular-nums">
                    {searching && !estimatedDisplay ? (
                      <Loader2 className="h-4 w-4 animate-spin text-[#C2A677]" />
                    ) : estimatedDisplay ? (
                      <>
                        <span className="text-[14px] font-normal text-[#9E9588]">≈</span>
                        <span>{estimatedDisplay.valueText}</span>
                        <CurrencyGlyph kind={estimatedDisplay.kind} size={18} />
                      </>
                    ) : (
                      <span className="text-[14px] font-normal text-[#857C6E]">—</span>
                    )}
                  </div>
                </div>

                {/* Warning / Error Banner */}
                {(error || result?.warning) && (
                  <div className="mx-2.5 mt-1.5 flex shrink-0 items-start gap-1.5 rounded-[2px] border border-[#593E20] bg-[#241A10] px-2.5 py-1.5 text-[10.5px] text-[#D99B38]">
                    <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                    <span className="leading-snug">{error || result?.warning}</span>
                  </div>
                )}

                {/* 7. Trade Status + 3-Dropdown Filter Bar */}
                <div className="shrink-0 px-2.5 pt-1.5 pb-1.5">
                  <div className="flex items-center justify-between gap-2 text-[10.5px]">
                    <span className="font-medium text-[#9A9184] tabular-nums">
                      {result
                        ? `${result.fetchedCount} / ${result.totalMatches.toLocaleString("en-US")} listed`
                        : "0 / 0 listed"}
                    </span>

                    {result?.tradeUrl ? (
                      <button
                        type="button"
                        onClick={() => void openTradeUrlExternal(result.tradeUrl)}
                        className="inline-flex items-center gap-1 text-[#8A8276] transition-colors hover:text-[#EDE5D5]"
                      >
                        <span>Open on</span>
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

                    <button
                      type="button"
                      disabled={searching}
                      onClick={() => void runSearch(league)}
                      className={`inline-flex items-center gap-1 rounded-[2px] border px-2 py-0.5 text-[10.5px] font-semibold transition-colors disabled:opacity-50 ${
                        dirtyFilters
                          ? "border-[#A47A36] bg-[#332715] text-[#F5E4BE] hover:bg-[#42321B]"
                          : "border-[#2D2822] bg-[#181614] text-[#A89F91] hover:border-[#4A4033] hover:text-[#EDE5D5]"
                      }`}
                    >
                      <RefreshCw className={`h-3 w-3 ${searching ? "animate-spin" : ""}`} />
                      <span>Search</span>
                    </button>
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

                {/* 8. Market Listings Table */}
                <div className="flex min-h-[156px] max-h-[264px] flex-1 flex-col overflow-hidden">
                  <div className="grid shrink-0 grid-cols-[26px_96px_38px_40px_1fr_44px] items-center gap-1.5 border-y border-[#2A2622] bg-[#1A1816] px-2.5 py-1 text-[10px] font-medium text-[#B5ADA0]">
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

                  <div className="min-h-0 flex-1 divide-y divide-[#1B1917] overflow-y-auto">
                    {searching && !result ? (
                      <div className="flex items-center justify-center gap-2 py-8 text-[11.5px] text-[#857C6E]">
                        <Loader2 className="h-3.5 w-3.5 animate-spin text-[#C2A677]" />
                        <span>Fetching live listings…</span>
                      </div>
                    ) : !result ? (
                      <div className="px-4 py-6 text-center text-[11.5px] text-[#857C6E]">
                        Adjust filters above and click Search.
                      </div>
                    ) : result.listings.length === 0 ? (
                      <div className="px-4 py-6 text-center text-[11.5px] text-[#857C6E]">
                        No matching listings. Click{" "}
                        <button
                          type="button"
                          onClick={() => void applyPreset(league, "broad_15")}
                          className="font-semibold text-[#DFC38E] underline"
                        >
                          Broad (-15%)
                        </button>{" "}
                        to widen bounds.
                      </div>
                    ) : (
                      result.listings.map((row) => {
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
                            className="group grid h-[26px] grid-cols-[26px_96px_38px_40px_1fr_44px] items-center gap-1.5 px-2.5 text-[11.5px] transition-colors hover:bg-[#1A1815]"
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
                                  className="flex h-[18px] w-[18px] cursor-help items-center justify-center rounded-[2px] text-[#8A8276] transition-colors hover:text-[#EDE5D5]"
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
                                  className={`flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-[2px] transition-opacity ${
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
                                  onClick={() =>
                                    result.tradeUrl && void openTradeUrlExternal(result.tradeUrl)
                                  }
                                  title={
                                    row.goldFee
                                      ? `Instant Buyout (${row.goldFee.toLocaleString("en-US")} Gold fee) — open on trade site`
                                      : "Instant Buyout — open on trade site"
                                  }
                                  className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-[2px] text-[#C2A46D] opacity-40 transition-opacity group-hover:opacity-100 hover:text-[#EDE5D5]"
                                >
                                  <Coins className="h-3 w-3" />
                                </button>
                              )}
                            </div>

                            <span className="text-right text-[10.5px] text-[#8A8276] tabular-nums">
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
          </div>
        )}

        {/* 9. Slim Bottom Strip (`Edit in Complex Query` + Collapsible Converter) */}
        <div className="shrink-0 border-t border-[#24201B] bg-[#13110F]">
          {converterOpen && (
            <div className="border-b border-[#24201B] px-2.5 py-2">
              <CurrencyConverterWidget league={league} compact />
            </div>
          )}
          <div className="relative flex h-[24px] items-center justify-between px-2.5">
            {parsedItem && filters && !isExchangeCardMode ? (
              <button
                type="button"
                onClick={() => {
                  const queryJson = buildPriceCheckTradeJson(parsedItem, filters, true);
                  const suggestedName =
                    parsedItem.baseType && parsedItem.baseType !== parsedItem.name
                      ? `${parsedItem.name} (${parsedItem.baseType})`
                      : parsedItem.name;
                  if (isTauriRuntime()) {
                    void openComplexQueryWithJson(queryJson, suggestedName).finally(() => {
                      onClose();
                    });
                  } else {
                    void useComplexQueryStore
                      .getState()
                      .loadFromTradeJson(queryJson, {
                        name: suggestedName,
                        sourceLabel: "Price Check",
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
              className="pointer-events-none absolute top-1/2 left-1/2 h-[2px] w-9 -translate-x-1/2 -translate-y-1/2 rounded-full bg-[#3A342C]"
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
      </div>

      {/* Viewport-Clamped Fixed Portal Hover Card (Never Clipped by Scroll Container) */}
      <ModHoverCard anchor={hoverAnchor} />
    </>
  );
}

function CouldValueStrip({ signal }: { signal: CouldValueSignal }) {
  const st = couldValueTierStyle(signal.tier);
  const reasonsSummary = signal.reasons.slice(0, 3).join(" · ");
  return (
    <div className="flex items-center justify-between gap-2 border-t border-[#221E1A] pt-1.5">
      <div className="flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden">
        <span
          className={`inline-flex shrink-0 items-center gap-1 rounded-[2px] border px-1.5 py-[1px] text-[10px] font-semibold ${st.pillCls}`}
        >
          <Sparkles className="h-2.5 w-2.5" />
          <span>{signal.tier}</span>
        </span>
        {reasonsSummary && (
          <span
            title={signal.reasons.join(" · ")}
            className="min-w-0 truncate text-[10px] text-[#B8AFA0]"
          >
            {reasonsSummary}
          </span>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-1.5 tabular-nums">
        <div className="h-[4px] w-[42px] overflow-hidden rounded-full bg-[#24201B]">
          <div
            style={{ width: `${Math.max(4, Math.min(100, signal.score))}%` }}
            className={`h-full rounded-full ${st.barCls}`}
          />
        </div>
      </div>
    </div>
  );
}

function InlineRangeInputs({
  active,
  minVal,
  maxVal,
  minPlaceholder,
  hideMax = false,
  disabledNumeric = false,
  onChangeMin,
  onChangeMax,
}: {
  active: boolean;
  minVal: number | null;
  maxVal: number | null;
  minPlaceholder: string;
  hideMax?: boolean;
  disabledNumeric?: boolean;
  onChangeMin: (v: number | null) => void;
  onChangeMax: (v: number | null) => void;
}) {
  if (disabledNumeric) {
    return (
      <div className="col-span-2 border-l border-[#26221D] pl-1.5">
        <span
          className={`flex h-[22px] w-full items-center justify-center rounded-[2px] border text-[9.5px] ${
            active
              ? "border-[#466196] bg-[#223250] text-[#B8CCFF]"
              : "border-[#2A251F] bg-[#161412] text-[#6E675D]"
          }`}
        >
          {active ? "Matched" : "Toggle"}
        </span>
      </div>
    );
  }

  const inputCls = active
    ? "border-[#544A3C] bg-[#1C1A17] text-[#EDE5D5] placeholder-[#827A6E]"
    : "border-[#2B2620] bg-[#141210] text-[#857C6E] placeholder-[#5A544B] hover:border-[#423B33]";

  return (
    <>
      <div className="flex h-[22px] items-center border-l border-[#26221D] pl-1.5">
        <input
          type="text"
          inputMode="decimal"
          aria-label="Filter minimum"
          placeholder={minPlaceholder}
          value={minVal === null ? "" : String(minVal)}
          onChange={(e) => {
            const s = e.target.value.replace(",", ".").trim();
            if (s === "") {
              onChangeMin(null);
            } else {
              const n = Number.parseFloat(s);
              if (Number.isFinite(n)) onChangeMin(n);
            }
          }}
          className={`h-[22px] w-full rounded-[2px] border px-1 text-center text-[11px] tabular-nums focus:border-[#8C7653] focus:outline-none ${inputCls}`}
        />
      </div>
      {hideMax ? (
        <div className="flex h-[22px] items-center justify-center rounded-[2px] border border-[#221E1A] bg-[#12100E] text-[10px] text-[#504A42]">
          —
        </div>
      ) : (
        <input
          type="text"
          inputMode="decimal"
          aria-label="Filter maximum"
          placeholder="max"
          value={maxVal === null ? "" : String(maxVal)}
          onChange={(e) => {
            const s = e.target.value.replace(",", ".").trim();
            if (s === "") {
              onChangeMax(null);
            } else {
              const n = Number.parseFloat(s);
              if (Number.isFinite(n)) onChangeMax(n);
            }
          }}
          className={`h-[22px] w-full rounded-[2px] border px-1 text-center text-[11px] tabular-nums focus:border-[#8C7653] focus:outline-none ${inputCls}`}
        />
      )}
    </>
  );
}

function FlatSelect({
  ariaLabel,
  value,
  options,
  compact = false,
  onChange,
}: {
  ariaLabel: string;
  value: string;
  options: { value: string; label: string }[];
  compact?: boolean;
  onChange: (value: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const currentLabel = options.find((o) => o.value === value)?.label ?? options[0]?.label ?? "";

  return (
    <div ref={rootRef} className="relative w-full">
      <button
        type="button"
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`flex w-full items-center justify-between gap-1 rounded-[2px] border text-left transition-colors focus:outline-none ${
          compact
            ? "h-[22px] border-[#302B25] bg-[#181614] px-2 text-[10px] text-[#DDD5C7] hover:border-[#4D453B]"
            : "h-[26px] border-[#2C2722] bg-[#151311] px-2 text-[11px] text-[#DDD5C7] hover:border-[#4A433A]"
        }`}
      >
        <span className="truncate">{currentLabel}</span>
        <ChevronDown
          className={`h-3 w-3 shrink-0 text-[#857C6E] transition-transform ${
            open ? "rotate-180" : ""
          }`}
        />
      </button>

      {open && (
        <div
          role="listbox"
          aria-label={ariaLabel}
          className="absolute top-[calc(100%+2px)] left-0 z-[70] min-w-full overflow-hidden rounded-[2px] border border-[#3B342B] bg-[#141210] py-0.5 shadow-[0_12px_26px_rgba(0,0,0,0.92)]"
        >
          {options.map((opt) => {
            const selected = opt.value === value;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={selected}
                onClick={() => {
                  setOpen(false);
                  if (opt.value !== value) onChange(opt.value);
                }}
                className={`flex w-full items-center justify-between px-2 py-1 text-left text-[11px] transition-colors ${
                  selected
                    ? "bg-[#28241F] font-medium text-[#EDE5D5]"
                    : "text-[#B5AEA2] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                }`}
              >
                <span className="truncate">{opt.label}</span>
                {selected && <Check className="h-3 w-3 shrink-0 text-[#C4A775]" />}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}