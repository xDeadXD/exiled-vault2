import { AssetImage } from "@/components/ui/AssetImage";
import { POE2_CORE_CURRENCY_ICONS } from "@/lib/assets";

export type CurrencyKind = "divine" | "exalt" | "chaos" | "annul" | "mirror";

const CURRENCY_LABELS: Record<CurrencyKind, string> = {
  divine: "Divine Orb",
  exalt: "Exalted Orb",
  chaos: "Chaos Orb",
  annul: "Orb of Annulment",
  mirror: "Mirror of Kalandra",
};

function FallbackCurrencySvg({
  kind,
  size,
  className,
}: {
  kind: CurrencyKind;
  size: number;
  className: string;
}) {
  switch (kind) {
    case "divine":
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`inline-block shrink-0 ${className}`}
        >
          <circle cx="12" cy="12" r="9.5" fill="#9E825C" stroke="#D9BE8F" strokeWidth="1.2" />
          <circle cx="9.5" cy="11.2" r="1.1" fill="#2E2115" />
          <circle cx="14.5" cy="11.2" r="1.1" fill="#2E2115" />
          <path d="M9.5 15.2 Q12 16.8 14.5 15.2" stroke="#3D2E1E" strokeWidth="1.2" strokeLinecap="round" />
        </svg>
      );
    case "exalt":
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`inline-block shrink-0 ${className}`}
        >
          <circle cx="12" cy="12" r="9.5" fill="#C8933A" stroke="#E4BD69" strokeWidth="1.2" />
          <path d="M7.5 10.5 L12 6.5 L16.5 10.5 L15 16.5 L9 16.5 Z" fill="#8C6220" stroke="#F4D78B" strokeWidth="0.9" />
        </svg>
      );
    case "chaos":
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`inline-block shrink-0 ${className}`}
        >
          <rect x="4" y="4" width="16" height="16" rx="4.5" fill="#8E7550" stroke="#B89B6C" strokeWidth="1.2" />
          <circle cx="9.2" cy="10" r="1.2" fill="#241B10" />
          <circle cx="14.8" cy="10" r="1.2" fill="#241B10" />
        </svg>
      );
    case "annul":
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`inline-block shrink-0 ${className}`}
        >
          <ellipse cx="12" cy="12" rx="8.2" ry="9.5" fill="#8A9AB8" stroke="#C6D4EC" strokeWidth="1.2" />
          <circle cx="9.4" cy="10.8" r="1.1" fill="#1C2230" />
          <circle cx="14.6" cy="10.8" r="1.1" fill="#1C2230" />
        </svg>
      );
    case "mirror":
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`inline-block shrink-0 ${className}`}
        >
          <circle cx="12" cy="12" r="9.5" fill="#698AC4" stroke="#D4B47B" strokeWidth="1.6" />
          <ellipse cx="12" cy="12" rx="5.2" ry="6.6" fill="#9BC3F0" opacity="0.55" />
        </svg>
      );
  }
}

/**
 * Renders the real cached Path of Exile 2 official currency orb artwork via `AssetImage`,
 * falling back cleanly to a crisp vector emblem only if offline/unreachable.
 */
export function CurrencyGlyph({
  kind,
  size = 16,
  className = "",
}: {
  kind: CurrencyKind;
  size?: number;
  className?: string;
}) {
  return (
    <AssetImage
      src={POE2_CORE_CURRENCY_ICONS[kind]}
      alt={CURRENCY_LABELS[kind]}
      width={size}
      height={size}
      loading="eager"
      className={`inline-block shrink-0 object-contain drop-shadow-[0_1px_2px_rgba(0,0,0,0.75)] ${className}`}
      fallback={<FallbackCurrencySvg kind={kind} size={size} className={className} />}
    />
  );
}

interface CurrencyPillProps {
  amount: string | number;
  currency: CurrencyKind;
  prefix?: string;
  suffix?: string;
  size?: "sm" | "md" | "lg";
  className?: string;
}

export function CurrencyPill({
  amount,
  currency,
  prefix = "",
  suffix = "",
  size = "sm",
  className = "",
}: CurrencyPillProps) {
  const iconSize = size === "lg" ? 20 : size === "md" ? 17 : 15;
  const textSize =
    size === "lg"
      ? "text-xl font-semibold"
      : size === "md"
        ? "text-sm font-medium"
        : "text-xs font-medium";

  return (
    <span
      className={`inline-flex items-center gap-1.5 tabular-nums text-[#EDE5D5] ${textSize} ${className}`}
    >
      {prefix && <span className="text-[#857C6E]">{prefix}</span>}
      <span>{amount}</span>
      <CurrencyGlyph kind={currency} size={iconSize} />
      {suffix && <span className="text-[#857C6E]">{suffix}</span>}
    </span>
  );
}
