import { useMemo, useState } from "react";
import { ArrowLeftRight, Check, Copy } from "lucide-react";
import { AssetImage } from "@/components/ui/AssetImage";
import { CurrencyGlyph, type CurrencyKind } from "@/components/ui/CurrencyPill";
import { formatCompactNumber } from "@/lib/formatPrice";
import { copyTextToClipboard } from "@/lib/priceCheck";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import type { EconomyItemRow } from "@/types/app";

interface CurrencyOption {
  id: string;
  label: string;
  shortLabel: string;
  valueInDivine: number;
  coreKind?: CurrencyKind;
  iconUrl?: string;
}

interface CurrencyConverterWidgetProps {
  league: string;
  compact?: boolean;
  /** Optional extra items from the currently viewed Economy category (e.g. Essences, Runes, Fragments). */
  extraItems?: EconomyItemRow[];
}

function formatConverterValue(val: number): string {
  if (!Number.isFinite(val) || val === 0) return "0";
  const abs = Math.abs(val);
  if (abs >= 1000) return String(Math.round(val * 10) / 10);
  if (abs >= 10) return String(Math.round(val * 100) / 100);
  if (abs >= 0.01) return String(Math.round(val * 1000) / 1000);
  return Number(val.toPrecision(3)).toString();
}

function formatUnitRateDisplay(rate: number): string {
  if (!Number.isFinite(rate) || rate <= 0) return "—";
  if (rate >= 0.01) return formatCompactNumber(rate);
  return Number(rate.toPrecision(3)).toString();
}

/**
 * Bidirectional PoE 2 Currency Converter powered by live `EconomyService` (`poe.ninja`) rates.
 * Supports core orbs (`Divine`, `Exalt`, `Chaos`, `Annul`, `Mirror`) plus any item present in
 * the loaded Economy category snapshot.
 */
export function CurrencyConverterWidget({
  league,
  compact = false,
  extraItems,
}: CurrencyConverterWidgetProps) {
  const rates = useEconomyStore((s) => s.ratesByLeague[league]);
  const currencySnap = useEconomyStore((s) => s.categories[categoryCacheKey(league, "currency")]);

  const options = useMemo<CurrencyOption[]>(() => {
    const out: CurrencyOption[] = [];
    const seen = new Set<string>();

    const d2e = rates?.divineToExalt && rates.divineToExalt > 0 ? rates.divineToExalt : null;
    const d2c = rates?.divineToChaos && rates.divineToChaos > 0 ? rates.divineToChaos : null;
    const d2a = rates?.divineToAnnul && rates.divineToAnnul > 0 ? rates.divineToAnnul : null;

    const push = (opt: CurrencyOption) => {
      if (seen.has(opt.id) || !Number.isFinite(opt.valueInDivine) || opt.valueInDivine <= 0) return;
      seen.add(opt.id);
      out.push(opt);
    };

    push({
      id: "divine",
      label: "Divine Orb",
      shortLabel: "Div",
      valueInDivine: 1,
      coreKind: "divine",
    });

    if (d2e) {
      push({
        id: "exalted",
        label: "Exalted Orb",
        shortLabel: "Ex",
        valueInDivine: 1 / d2e,
        coreKind: "exalt",
      });
    }
    if (d2c) {
      push({
        id: "chaos",
        label: "Chaos Orb",
        shortLabel: "Chaos",
        valueInDivine: 1 / d2c,
        coreKind: "chaos",
      });
    }
    if (d2a) {
      push({
        id: "annul",
        label: "Orb of Annulment",
        shortLabel: "Annul",
        valueInDivine: 1 / d2a,
        coreKind: "annul",
      });
    }

    // Pull Mirror of Kalandra & other high-volume currencies from live `currency` snapshot
    const sourceRows = [...(currencySnap?.items ?? []), ...(extraItems ?? [])];
    const mirrorRow = sourceRows.find(
      (r) => r.id.toLowerCase() === "mirror" || r.name.toLowerCase() === "mirror of kalandra",
    );
    if (mirrorRow && mirrorRow.priceDivine > 0) {
      push({
        id: "mirror",
        label: "Mirror of Kalandra",
        shortLabel: "Mirror",
        valueInDivine: mirrorRow.priceDivine,
        coreKind: "mirror",
        iconUrl: mirrorRow.iconUrl,
      });
    }

    if (!compact) {
      for (const row of sourceRows) {
        if (out.length >= 40) break;
        if (!row.priceDivine || row.priceDivine <= 0) continue;
        const normId = row.id.toLowerCase();
        if (
          normId === "divine" ||
          normId === "exalted" ||
          normId === "exalt" ||
          normId === "chaos" ||
          normId === "annul" ||
          normId === "mirror"
        ) {
          continue;
        }
        push({
          id: `${row.category}:${row.id}`,
          label: row.name,
          shortLabel: row.name,
          valueInDivine: row.priceDivine,
          iconUrl: row.iconUrl,
        });
      }
    }

    return out;
  }, [rates, currencySnap?.items, extraItems, compact]);

  const [fromId, setFromId] = useState("divine");
  const [toId, setToId] = useState("exalted");
  const [activeSide, setActiveSide] = useState<"from" | "to">("from");
  const [fromInput, setFromInput] = useState("1");
  const [toInput, setToInput] = useState("");
  const [copied, setCopied] = useState(false);

  const fromOpt =
    options.find((o) => o.id === fromId) ?? options[0] ?? null;
  const toOpt =
    options.find((o) => o.id === toId) ??
    options.find((o) => o.id !== fromOpt?.id) ??
    options[0] ??
    null;

  const hasLiveRates = options.length >= 2 && fromOpt !== null && toOpt !== null;

  const { displayFrom, displayTo, unitRate } = useMemo(() => {
    if (!fromOpt || !toOpt) {
      return { displayFrom: fromInput, displayTo: "—", unitRate: null };
    }
    const ratio = fromOpt.valueInDivine / toOpt.valueInDivine;
    if (activeSide === "from") {
      const n = Number.parseFloat(fromInput);
      const calc = Number.isFinite(n) && n >= 0 ? formatConverterValue(n * ratio) : "";
      return { displayFrom: fromInput, displayTo: calc, unitRate: ratio };
    }
    const n = Number.parseFloat(toInput);
    const calc = Number.isFinite(n) && n >= 0 && ratio > 0 ? formatConverterValue(n / ratio) : "";
    return { displayFrom: calc, displayTo: toInput, unitRate: ratio };
  }, [fromOpt, toOpt, activeSide, fromInput, toInput]);

  const handleSwap = () => {
    if (!fromOpt || !toOpt) return;
    setFromId(toOpt.id);
    setToId(fromOpt.id);
    setActiveSide("from");
    setFromInput(displayTo || "1");
  };

  const handleCopy = () => {
    if (!displayTo || displayTo === "—" || !toOpt) return;
    void copyTextToClipboard(`${displayTo} ${toOpt.label}`).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    });
  };

  if (!hasLiveRates) {
    return compact ? null : (
      <div className="mt-3 flex items-center justify-between rounded-[4px] border border-[#2A251F] bg-[#161412] px-3.5 py-2 text-[11.5px] text-[#857C6E]">
        <span>Currency Converter awaiting live poe.ninja exchange rates for {league}…</span>
      </div>
    );
  }

  const renderGlyph = (opt: CurrencyOption, size: number) => {
    if (opt.coreKind) return <CurrencyGlyph kind={opt.coreKind} size={size} />;
    if (opt.iconUrl) {
      return (
        <AssetImage
          src={opt.iconUrl}
          alt={opt.label}
          width={size}
          height={size}
          className="shrink-0 object-contain"
        />
      );
    }
    return null;
  };

  if (compact) {
    return (
      <div className="flex flex-wrap items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2.5 py-1.5 text-[11px]">
        <span className="text-[10px] font-semibold tracking-wider text-[#857C6E] uppercase">
          Convert
        </span>
        <div className="flex items-center gap-1 rounded-[2px] border border-[#2A251F] bg-[#161412] px-1.5 py-0.5">
          {renderGlyph(fromOpt, 13)}
          <input
            aria-label="Convert from amount"
            type="text"
            inputMode="decimal"
            value={displayFrom}
            onChange={(e) => {
              setActiveSide("from");
              setFromInput(e.target.value.replace(",", "."));
            }}
            className="w-[56px] bg-transparent text-right font-semibold text-[#EDE5D5] tabular-nums focus:outline-none"
          />
          <select
            aria-label="From currency"
            value={fromOpt.id}
            onChange={(e) => setFromId(e.target.value)}
            className="bg-[#161412] text-[10.5px] text-[#C5BCB0] focus:outline-none"
          >
            {options.map((o) => (
              <option key={o.id} value={o.id}>
                {o.shortLabel}
              </option>
            ))}
          </select>
        </div>

        <button
          type="button"
          onClick={handleSwap}
          title="Swap currencies"
          className="flex h-[22px] w-[22px] items-center justify-center rounded-[2px] border border-[#2A251F] bg-[#1A1714] text-[#A48B62] hover:border-[#6E5D42] hover:text-[#EDE5D5]"
        >
          <ArrowLeftRight className="h-3 w-3" />
        </button>

        <div className="flex items-center gap-1 rounded-[2px] border border-[#2A251F] bg-[#161412] px-1.5 py-0.5">
          {renderGlyph(toOpt, 13)}
          <input
            aria-label="Convert to amount"
            type="text"
            inputMode="decimal"
            value={displayTo}
            onChange={(e) => {
              setActiveSide("to");
              setToInput(e.target.value.replace(",", "."));
            }}
            className="w-[64px] bg-transparent text-right font-semibold text-[#DFC38E] tabular-nums focus:outline-none"
          />
          <select
            aria-label="To currency"
            value={toOpt.id}
            onChange={(e) => setToId(e.target.value)}
            className="bg-[#161412] text-[10.5px] text-[#C5BCB0] focus:outline-none"
          >
            {options.map((o) => (
              <option key={o.id} value={o.id}>
                {o.shortLabel}
              </option>
            ))}
          </select>
        </div>

        {unitRate !== null && (
          <span className="ml-auto text-[10px] text-[#857C6E] tabular-nums">
            1:{formatUnitRateDisplay(unitRate)}
          </span>
        )}
      </div>
    );
  }

  return (
    <div className="mt-3 flex flex-wrap items-center justify-between gap-2.5 rounded-[4px] border border-[#2A251F] bg-[#161412] px-3.5 py-2.5">
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-display text-[12px] font-semibold tracking-wide text-[#C2A677]">
          Converter
        </span>

        {/* From Input + Selector */}
        <div className="flex h-[32px] items-center gap-1.5 rounded-[3px] border border-[#2A251F] bg-[#110F0D] px-2 focus-within:border-[#6E5D42]">
          {renderGlyph(fromOpt, 16)}
          <input
            aria-label="Converter source amount"
            type="text"
            inputMode="decimal"
            value={displayFrom}
            onChange={(e) => {
              setActiveSide("from");
              setFromInput(e.target.value.replace(",", "."));
            }}
            className="w-[68px] bg-transparent text-right text-[12.5px] font-semibold text-[#EDE5D5] tabular-nums focus:outline-none"
          />
          <select
            aria-label="Converter source currency"
            value={fromOpt.id}
            onChange={(e) => setFromId(e.target.value)}
            className="max-w-[140px] border-l border-[#2A251F] bg-[#110F0D] pl-1.5 text-[12px] text-[#C5BCB0] focus:outline-none"
          >
            {options.map((o) => (
              <option key={o.id} value={o.id}>
                {o.label}
              </option>
            ))}
          </select>
        </div>

        <button
          type="button"
          onClick={handleSwap}
          aria-label="Swap converter currencies"
          title="Swap currencies"
          className="flex h-[30px] w-[30px] items-center justify-center rounded-[3px] border border-[#3B3328] bg-[#1F1C18] text-[#C2A677] transition-colors hover:border-[#6E5D42] hover:bg-[#2C251C] hover:text-[#EDE5D5]"
        >
          <ArrowLeftRight className="h-3.5 w-3.5" />
        </button>

        {/* To Input + Selector (Bidirectional) */}
        <div className="flex h-[32px] items-center gap-1.5 rounded-[3px] border border-[#3A3124] bg-[#110F0D] px-2 focus-within:border-[#8C7653]">
          {renderGlyph(toOpt, 16)}
          <input
            aria-label="Converter target amount"
            type="text"
            inputMode="decimal"
            value={displayTo}
            onChange={(e) => {
              setActiveSide("to");
              setToInput(e.target.value.replace(",", "."));
            }}
            className="w-[78px] bg-transparent text-right text-[12.5px] font-semibold text-[#DFC38E] tabular-nums focus:outline-none"
          />
          <select
            aria-label="Converter target currency"
            value={toOpt.id}
            onChange={(e) => setToId(e.target.value)}
            className="max-w-[140px] border-l border-[#2A251F] bg-[#110F0D] pl-1.5 text-[12px] text-[#C5BCB0] focus:outline-none"
          >
            {options.map((o) => (
              <option key={o.id} value={o.id}>
                {o.label}
              </option>
            ))}
          </select>
        </div>

        {/* Quick Amount Chips */}
        <div className="hidden items-center gap-1 xl:flex">
          {["1", "5", "10", "50"].map((preset) => (
            <button
              key={preset}
              type="button"
              onClick={() => {
                setActiveSide("from");
                setFromInput(preset);
              }}
              className={`h-[26px] rounded-[3px] border px-2 text-[11px] font-medium tabular-nums transition-colors ${
                activeSide === "from" && fromInput === preset
                  ? "border-[#6E5D42] bg-[#3E362A]/80 text-[#EDE5D5]"
                  : "border-[#2A251F] bg-[#141210] text-[#857C6E] hover:border-[#4A4033] hover:text-[#EDE5D5]"
              }`}
            >
              {preset}
            </button>
          ))}
        </div>
      </div>

      {/* Live Rate Readout + Copy */}
      <div className="flex items-center gap-2.5 text-[11.5px] text-[#857C6E] tabular-nums">
        {unitRate !== null && (
          <span>
            1 {fromOpt.shortLabel} ={" "}
            <strong className="font-semibold text-[#EDE5D5]">
              {formatUnitRateDisplay(unitRate)}
            </strong>{" "}
            {toOpt.shortLabel}
          </span>
        )}
        <button
          type="button"
          onClick={handleCopy}
          title="Copy converted value"
          className="inline-flex h-[26px] items-center gap-1 rounded-[3px] border border-[#2A251F] bg-[#141210] px-2 text-[11px] text-[#C5BCB0] transition-colors hover:border-[#6E5D42] hover:text-[#EDE5D5]"
        >
          {copied ? (
            <>
              <Check className="h-3 w-3 text-[#74DF84]" />
              <span className="text-[#74DF84]">Copied</span>
            </>
          ) : (
            <>
              <Copy className="h-3 w-3 text-[#A48B62]" />
              <span>Copy</span>
            </>
          )}
        </button>
      </div>
    </div>
  );
}
