import { formatPercentDelta } from "@/lib/formatPrice";

interface SparklinePlaceholderProps {
  points?: number[];
  deltaPercent?: number | null;
  width?: number;
  height?: number;
}

/**
 * Inline 7-day SVG sparkline matching `02_economy.png`.
 * Renders crisp green/red polylines from live `poe.ninja` trend points,
 * or a muted dashed baseline when no trend series is present.
 */
export function SparklinePlaceholder({
  points,
  deltaPercent = null,
  width = 74,
  height = 22,
}: SparklinePlaceholderProps) {
  const hasSeries = Array.isArray(points) && points.length >= 2;
  const isNeutral = deltaPercent === null || Math.abs(deltaPercent) < 0.005;
  const isPositive = (deltaPercent ?? 0) >= 0;

  const stroke = hasSeries
    ? isNeutral
      ? "#5C5347"
      : isPositive
        ? "#5BE073"
        : "#E05A5A"
    : "#4A4033";

  let pathD = `M 2 ${(height / 2).toFixed(1)} L ${(width - 2).toFixed(1)} ${(height / 2).toFixed(1)}`;
  if (hasSeries && points) {
    const min = Math.min(...points);
    const max = Math.max(...points);
    const span = max - min;
    const padX = 2;
    const padY = 3.5;

    pathD = points
      .map((val, idx) => {
        const x = padX + (idx / (points.length - 1)) * (width - padX * 2);
        const norm = span > 1e-6 ? (val - min) / span : 0.5;
        const y = height - padY - norm * (height - padY * 2);
        return `${idx === 0 ? "M" : "L"} ${x.toFixed(1)} ${y.toFixed(1)}`;
      })
      .join(" ");
  }

  return (
    <div className="inline-flex items-center justify-end gap-2.5 tabular-nums">
      <svg
        width={width}
        height={height}
        viewBox={`0 0 ${width} ${height}`}
        fill="none"
        aria-hidden="true"
        className="shrink-0 overflow-visible"
      >
        <path
          d={pathD}
          stroke={stroke}
          strokeWidth={hasSeries ? "1.65" : "1.1"}
          strokeDasharray={hasSeries ? undefined : "3 3"}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
      <span
        className={`min-w-[50px] text-right text-[12px] font-medium ${
          deltaPercent === null
            ? "text-[#857C6E]"
            : isNeutral
              ? "text-[#857C6E]"
              : isPositive
                ? "text-[#6CE07E]"
                : "text-[#E05A5A]"
        }`}
      >
        {deltaPercent === null ? "—" : formatPercentDelta(deltaPercent)}
      </span>
    </div>
  );
}
