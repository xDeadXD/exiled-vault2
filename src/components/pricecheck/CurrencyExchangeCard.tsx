import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeftRight, Check, ChevronDown, ExternalLink, RefreshCw } from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import type { ParsedPoe2Item, QuickValuation } from "@/types/app";

interface CurrencyExchangeCardProps {
  league: string;
  item: ParsedPoe2Item;
  valuation: QuickValuation;
  searchingTrade: boolean;
  onSearchTradeAnyway: () => void;
  onOpenTradeSite?: () => void;
}

interface TargetCurrencyOption {
  id: string;
  name: string;
  kind: CurrencyKind | null;
  iconUrl: string;
  unitExalt: number;
  unitDivine: number;
}

function coreKindFromName(name: string): CurrencyKind | null {
  const low = name.trim().toLowerCase();
  if (low === "divine orb" || low === "divine") return "divine";
  if (low === "exalted orb" || low === "exalt" || low === "exalted") return "exalt";
  if (low === "chaos orb" || low === "chaos") return "chaos";
  if (low === "orb of annulment" || low === "annul") return "annul";
  if (low === "mirror of kalandra" || low === "mirror") return "mirror";
  return null;
}

function formatConvertedAmount(val: number): string {
  if (!Number.isFinite(val) || val <= 0) return "0";
  if (val >= 1000) return Math.round(val).toLocaleString("en-US");
  if (val >= 100) return val.toFixed(0);
  if (val >= 10) return val.toFixed(1);
  if (val >= 1) return val.toFixed(2);
  if (val >= 0.01) return val.toFixed(3);
  return val.toFixed(4);
}

function formatUnitRate(val: number): string {
  if (!Number.isFinite(val) || val <= 0) return "—";
  if (val >= 1000) return Math.round(val).toLocaleString("en-US");
  if (val >= 100) return val.toFixed(0);
  if (val >= 10) return val.toFixed(1);
  if (val >= 1) return val.toFixed(2);
  if (val >= 0.01) return val.toFixed(3);
  return val.toFixed(4);
}

function formatUpdatedAge(fetchedAt?: number | null): string {
  if (!fetchedAt) return "Live cache";
  const diffSec = Math.max(0, Math.floor(Date.now() / 1000) - fetchedAt);
  if (diffSec < 60) return "just now";
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  return `${Math.floor(mins / 60)}h ago`;
}

function CurrencyIconBadge({
  iconUrl,
  kind,
  alt,
  size = 18,
}: {
  iconUrl?: string;
  kind?: CurrencyKind | null;
  alt: string;
  size?: number;
}) {
  if (iconUrl) {
    return (
      <AssetImage
        src={iconUrl}
        alt={alt}
        width={size}
        height={size}
        loading="eager"
        className="inline-block shrink-0 object-contain"
        fallback={
          kind ? (
            <CurrencyGlyph kind={kind} size={size} />
          ) : (
            <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-full border border-[#5A4B35] bg-[#1F1B15] text-[9px] font-bold text-[#DFC38E]">
              {alt.slice(0, 1).toUpperCase()}
            </span>
          )
        }
      />
    );
  }
  if (kind) return <CurrencyGlyph kind={kind} size={size} />;
  return (
    <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-full border border-[#5A4B35] bg-[#1F1B15] text-[9px] font-bold text-[#DFC38E]">
      {alt.slice(0, 1).toUpperCase()}
    </span>
  );
}

function ExchangeSparkline({ points, positive }: { points: number[]; positive: boolean }) {
  const w = 88;
  const h = 24;
  if (!points || points.length < 2) {
    return (
      <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} className="shrink-0">
        <line
          x1="2"
          y1={h / 2}
          x2={w - 2}
          y2={h / 2}
          stroke="#4F4940"
          strokeWidth="1.5"
          strokeDasharray="3 3"
        />
      </svg>
    );
  }
  const pad = 2.5;
  const min = Math.min(...points);
  const max = Math.max(...points);
  const span = max - min || 1;
  const coords = points.map((v, i) => {
    const x = pad + (i / (points.length - 1)) * (w - pad * 2);
    const y = h - pad - ((v - min) / span) * (h - pad * 2);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const stroke = positive ? "#4ADE80" : "#F87171";

  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} className="shrink-0 overflow-visible">
      <polyline
        fill="none"
        stroke={stroke}
        strokeWidth="2.05"
        strokeLinecap="round"
        strokeLinejoin="round"
        points={coords.join(" ")}
      />
    </svg>
  );
}

export function CurrencyExchangeCard({
  league,
  item,
  valuation,
  searchingTrade,
  onSearchTradeAnyway,
  onOpenTradeSite,
}: CurrencyExchangeCardProps) {
  const currencySnap = useEconomyStore((s) => s.categories[categoryCacheKey(league, "currency")]);
  const initialStock = Math.max(1, valuation.stackSize ?? item.stackSize ?? 1);
  const [stockDraft, setStockDraft] = useState<string>(String(initialStock));
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const dropdownRef = useRef<HTMLDivElement>(null);

  const itemNameLow = item.name.trim().toLowerCase();
  const d2e =
    valuation.exaltPerDivine && valuation.exaltPerDivine > 0
      ? valuation.exaltPerDivine
      : valuation.unitDivine > 0
        ? valuation.unitExalt / valuation.unitDivine
        : 0;

  // Build target currency list (Core 4 pinned first, plus liquid currencies from poe.ninja snapshot)
  const targetOptions = useMemo<TargetCurrencyOption[]>(() => {
    const iconByLow = new Map<string, string>();
    for (const row of currencySnap?.items ?? []) {
      if (row.iconUrl) iconByLow.set(row.name.toLowerCase(), row.iconUrl);
    }

    const list: TargetCurrencyOption[] = [];
    const seen = new Set<string>();
    const pushOpt = (opt: TargetCurrencyOption) => {
      const k = opt.name.toLowerCase();
      if (k === itemNameLow || seen.has(k) || opt.unitExalt <= 0) return;
      seen.add(k);
      list.push(opt);
    };

    if (d2e > 0) {
      pushOpt({
        id: "exalted",
        name: "Exalted Orb",
        kind: "exalt",
        iconUrl: iconByLow.get("exalted orb") ?? "",
        unitExalt: 1,
        unitDivine: 1 / d2e,
      });
      pushOpt({
        id: "divine",
        name: "Divine Orb",
        kind: "divine",
        iconUrl: iconByLow.get("divine orb") ?? "",
        unitExalt: d2e,
        unitDivine: 1,
      });
    } else {
      pushOpt({
        id: "exalted",
        name: "Exalted Orb",
        kind: "exalt",
        iconUrl: iconByLow.get("exalted orb") ?? "",
        unitExalt: 1,
        unitDivine: 0,
      });
    }

    const chaosRow = currencySnap?.items.find((r) => r.name.toLowerCase() === "chaos orb");
    const chaosEx =
      chaosRow?.priceExalt ??
      (valuation.unitChaos && valuation.unitChaos > 0 ? valuation.unitExalt / valuation.unitChaos : 0);
    if (chaosEx > 0) {
      pushOpt({
        id: "chaos",
        name: "Chaos Orb",
        kind: "chaos",
        iconUrl: chaosRow?.iconUrl ?? iconByLow.get("chaos orb") ?? "",
        unitExalt: chaosEx,
        unitDivine: d2e > 0 ? chaosEx / d2e : (chaosRow?.priceDivine ?? 0),
      });
    }

    const annulRow = currencySnap?.items.find((r) => r.name.toLowerCase() === "orb of annulment");
    const annulEx =
      annulRow?.priceExalt ??
      (valuation.unitAnnul && valuation.unitAnnul > 0 ? valuation.unitExalt / valuation.unitAnnul : 0);
    if (annulEx > 0) {
      pushOpt({
        id: "annul",
        name: "Orb of Annulment",
        kind: "annul",
        iconUrl: annulRow?.iconUrl ?? iconByLow.get("orb of annulment") ?? "",
        unitExalt: annulEx,
        unitDivine: d2e > 0 ? annulEx / d2e : (annulRow?.priceDivine ?? 0),
      });
    }

    const extraPreferred = [
      "Vaal Orb",
      "Regal Orb",
      "Orb of Alchemy",
      "Orb of Chance",
      "Fracturing Orb",
      "Mirror of Kalandra",
    ];
    for (const wanted of extraPreferred) {
      const hit = currencySnap?.items.find((r) => r.name.toLowerCase() === wanted.toLowerCase());
      if (!hit) continue;
      const uEx = hit.priceExalt ?? (d2e > 0 ? hit.priceDivine * d2e : 0);
      if (uEx > 0) {
        pushOpt({
          id: hit.id.toLowerCase(),
          name: hit.name,
          kind: coreKindFromName(hit.name),
          iconUrl: hit.iconUrl,
          unitExalt: uEx,
          unitDivine: hit.priceDivine,
        });
      }
    }

    return list;
  }, [currencySnap, itemNameLow, d2e, valuation.unitExalt, valuation.unitChaos, valuation.unitAnnul]);

  const defaultTargetId = useMemo(() => {
    if (itemNameLow === "divine orb") return "exalted";
    if (itemNameLow === "exalted orb") return "divine";
    if (valuation.unitDivine >= 0.05 && targetOptions.some((o) => o.id === "divine")) {
      return "divine";
    }
    return targetOptions[0]?.id ?? "exalted";
  }, [itemNameLow, valuation.unitDivine, targetOptions]);

  const [targetId, setTargetId] = useState<string>(defaultTargetId);

  useEffect(() => {
    setStockDraft(String(Math.max(1, valuation.stackSize ?? item.stackSize ?? 1)));
    setTargetId(defaultTargetId);
  }, [item.rawText, valuation.stackSize, item.stackSize, defaultTargetId]);

  useEffect(() => {
    if (!dropdownOpen) return;
    const onDown = (e: MouseEvent) => {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        setDropdownOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setDropdownOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [dropdownOpen]);

  const selectedTarget =
    targetOptions.find((o) => o.id === targetId) ??
    targetOptions[0] ?? {
      id: "exalted",
      name: "Exalted Orb",
      kind: "exalt" as CurrencyKind,
      iconUrl: "",
      unitExalt: 1,
      unitDivine: d2e > 0 ? 1 / d2e : 0,
    };

  const stockQty = useMemo(() => {
    const parsed = Number.parseInt(stockDraft.replace(/[^0-9]/g, ""), 10);
    return Number.isFinite(parsed) && parsed > 0 ? parsed : 1;
  }, [stockDraft]);

  // Direct hovered-currency icon resolution (valuation -> economy snapshot -> core glyph)
  const hoveredIconUrl = useMemo(() => {
    if (valuation.iconUrl) return valuation.iconUrl;
    const hit = currencySnap?.items.find((r) => r.name.toLowerCase() === itemNameLow);
    return hit?.iconUrl ?? "";
  }, [valuation.iconUrl, currencySnap, itemNameLow]);
  const hoveredKind = coreKindFromName(item.name);

  // Exact unit rate in chosen target currency
  const unitRateInTarget = useMemo(() => {
    if (selectedTarget.id === "exalted") return valuation.unitExalt;
    if (selectedTarget.id === "divine") return valuation.unitDivine;
    if (selectedTarget.id === "chaos" && valuation.unitChaos && valuation.unitChaos > 0) {
      return valuation.unitChaos;
    }
    if (selectedTarget.id === "annul" && valuation.unitAnnul && valuation.unitAnnul > 0) {
      return valuation.unitAnnul;
    }
    return selectedTarget.unitExalt > 0 ? valuation.unitExalt / selectedTarget.unitExalt : 0;
  }, [selectedTarget, valuation]);

  const convertedTotal = stockQty * unitRateInTarget;
  const change7d = valuation.change7dPercent ?? 0;
  const isUp = change7d >= 0;

  return (
    <div className="flex flex-col gap-2 px-3 pt-1 pb-2.5">
      {/* Editable STOCK Pill */}
      <div className="flex items-center justify-center">
        <label className="inline-flex items-center gap-1.5 rounded-[2px] border border-[#322B23] bg-[#181512] px-2.5 py-0.5 text-[11px] tracking-wider text-[#9A9081] uppercase">
          <span>Stock:</span>
          <input
            type="text"
            inputMode="numeric"
            aria-label="Currency stock quantity"
            value={stockDraft}
            onChange={(e) => setStockDraft(e.target.value.replace(/[^0-9]/g, "").slice(0, 7))}
            onBlur={() => setStockDraft(String(stockQty))}
            className="w-[46px] rounded-[2px] border border-[#3E352B] bg-[#0F0D0B] px-1 py-[0.5px] text-center text-[11.5px] font-semibold text-[#F2E8D5] tabular-nums focus:border-[#8C7653] focus:outline-none"
          />
        </label>
      </div>

      {/* Main Evaluate Conversion Strip: [Qty × HoveredIcon ⇄ Converted × TargetIcon] + [Sparkline + 7d %] */}
      <div className="flex items-center justify-between gap-3 rounded-[3px] border border-[#332C24] bg-[#13110E] px-3 py-2.5">
        <div className="flex min-w-0 flex-col gap-1">
          <div className="flex flex-wrap items-center gap-1.5 text-[15px] font-bold text-[#F4ECE0] tabular-nums">
            <span
              title={`${stockQty.toLocaleString("en-US")}× ${item.name}`}
              className="inline-flex items-center gap-1"
            >
              <span>{stockQty.toLocaleString("en-US")}</span>
              <span className="text-[12px] font-normal text-[#8E8577]">×</span>
              <CurrencyIconBadge
                iconUrl={hoveredIconUrl}
                kind={hoveredKind}
                alt={item.name}
                size={19}
              />
            </span>

            <ArrowLeftRight className="h-3.5 w-3.5 shrink-0 text-[#B3996A]" />

            <span
              title={`${formatConvertedAmount(convertedTotal)}× ${selectedTarget.name}`}
              className="inline-flex items-center gap-1 text-[#F7E7C0]"
            >
              <span>{formatConvertedAmount(convertedTotal)}</span>
              <span className="text-[12px] font-normal text-[#9F8F72]">×</span>
              <CurrencyIconBadge
                iconUrl={selectedTarget.iconUrl}
                kind={selectedTarget.kind}
                alt={selectedTarget.name}
                size={19}
              />
            </span>
          </div>

          <div className="flex items-center gap-1.5 text-[11px] text-[#9A9184] tabular-nums">
            <span>{stockQty.toLocaleString("en-US")}</span>
            <span>×</span>
            <span className="font-medium text-[#CFC6B8]">{formatUnitRate(unitRateInTarget)}</span>
            {valuation.category && valuation.category.toLowerCase() !== "other" && (
              <>
                <span className="text-[#6F675B]">·</span>
                <span className="truncate text-[10px] text-[#7D7468]">
                  {valuation.category}
                </span>
              </>
            )}
          </div>
        </div>

        <div className="flex shrink-0 flex-col items-end gap-0.5">
          <div className="flex items-center gap-1.5">
            <ExchangeSparkline points={valuation.sparkline7d ?? []} positive={isUp} />
            <span
              className={`text-[12px] font-semibold tabular-nums ${
                isUp ? "text-[#4ADE80]" : "text-[#F87171]"
              }`}
            >
              {isUp ? "+" : ""}
              {change7d.toFixed(1)}%
            </span>
          </div>
          <span className="text-[10px] text-[#857C6E] tabular-nums">
            last 7 days
            {valuation.volume24h && valuation.volume24h > 0
              ? ` · Vol ${formatCompactNumber(valuation.volume24h)}`
              : ""}
          </span>
        </div>
      </div>

      {/* Status + Trade Link + Search Trigger */}
      <div className="flex items-center justify-between gap-2 px-0.5 text-[10.5px] text-[#8E8578]">
        <span className="tabular-nums">poe.ninja · {formatUpdatedAge(valuation.fetchedAt)}</span>

        {onOpenTradeSite && (
          <button
            type="button"
            onClick={onOpenTradeSite}
            className="inline-flex items-center gap-1 text-[#A49B8D] transition-colors hover:text-[#EDE5D5]"
          >
            <span>Open on</span>
            <span className="font-medium text-[#E5DDD0] hover:underline">
              pathofexile.com/trade2
            </span>
            <ExternalLink className="h-2.5 w-2.5 text-[#A48B62]" />
          </button>
        )}

        <button
          type="button"
          disabled={searchingTrade}
          onClick={onSearchTradeAnyway}
          title="Query live trade listings instead of poe.ninja exchange cache"
          className="inline-flex items-center gap-1 rounded-[2px] border border-[#2E2922] bg-[#181613] px-1.5 py-0.5 text-[10px] text-[#B5ACA0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5] disabled:opacity-50"
        >
          <RefreshCw className={`h-2.5 w-2.5 ${searchingTrade ? "animate-spin" : ""}`} />
          <span>Listings</span>
        </button>
      </div>

      {/* Target Currency Icon Dropdown */}
      <div ref={dropdownRef} className="relative w-full">
        <button
          type="button"
          aria-label="Target conversion currency"
          aria-haspopup="listbox"
          aria-expanded={dropdownOpen}
          onClick={() => setDropdownOpen((v) => !v)}
          className="flex h-[30px] w-full items-center justify-between gap-2 rounded-[3px] border border-[#342E26] bg-[#151311] px-2.5 text-[12px] text-[#EAE2D3] transition-colors hover:border-[#5D4F3B] focus:outline-none"
        >
          <span className="flex min-w-0 items-center gap-2">
            <CurrencyIconBadge
              iconUrl={selectedTarget.iconUrl}
              kind={selectedTarget.kind}
              alt={selectedTarget.name}
              size={18}
            />
            <span className="truncate font-medium">{selectedTarget.name}</span>
          </span>
          <ChevronDown
            className={`h-3.5 w-3.5 shrink-0 text-[#8B8275] transition-transform ${
              dropdownOpen ? "rotate-180" : ""
            }`}
          />
        </button>

        {dropdownOpen && (
          <div
            role="listbox"
            className="absolute top-[calc(100%+3px)] left-0 z-[75] max-h-[210px] w-full overflow-y-auto rounded-[3px] border border-[#3E362C] bg-[#141210] py-0.5 shadow-[0_14px_30px_rgba(0,0,0,0.92)]"
          >
            {targetOptions.map((opt) => {
              const active = opt.id === selectedTarget.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="option"
                  aria-selected={active}
                  onClick={() => {
                    setTargetId(opt.id);
                    setDropdownOpen(false);
                  }}
                  className={`flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-[11.5px] transition-colors ${
                    active
                      ? "bg-[#26211B] font-medium text-[#F4ECE0]"
                      : "text-[#BEB6A8] hover:bg-[#1E1A16] hover:text-[#F4ECE0]"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-2">
                    <CurrencyIconBadge
                      iconUrl={opt.iconUrl}
                      kind={opt.kind}
                      alt={opt.name}
                      size={16}
                    />
                    <span className="truncate">{opt.name}</span>
                  </span>
                  {active && <Check className="h-3.5 w-3.5 shrink-0 text-[#C8AE79]" />}
                </button>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}