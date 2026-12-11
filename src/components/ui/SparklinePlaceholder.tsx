import { formatPercentDelta } from "@/lib/formatPrice";

interface SparklinePlaceholderProps {
  points?: number[];
  deltaPercent?: number | null;
  width?: number;
  height?: number;
}

/**
 * Crisp 7-day SVG sparkline with vivid emerald green (gains) & coral red (losses).
 */
export function SparklinePlaceholder({
  points,
  deltaPercent = null,
  width = 88,
  height = 24,
}: SparklinePlaceholderProps) {
  const hasSeries = Array.isArray(points) && points.length >= 2;
  const derivedDelta =
    deltaPercent !== null && deltaPercent !== undefined
      ? deltaPercent
      : hasSeries && points
        ? points[points.length - 1] - points[0]
        : 0;
  const isNeutral = Math.abs(derivedDelta) < 0.005;
  const isPositive = derivedDelta >= 0;

  const stroke = hasSeries
    ? isNeutral
      ? "#6A6054"
      : isPositive
        ? "#3EE66B"
        : "#F25454"
    : "#4A4033";

  let pathD = `M 2 ${(height / 2).toFixed(1)} L ${(width - 2).toFixed(1)} ${(height / 2).toFixed(1)}`;
  if (hasSeries && points) {
    const min = Math.min(...points);
    const max = Math.max(...points);
    const span = max - min;
    const padX = 2.5;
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
    <div className="inline-flex items-center justify-end gap-3 tabular-nums">
      <svg
        width={width}
        height={height}
        viewBox={`0 0 ${width} ${height}`}
        fill="none"
        aria-hidden="true"
        className="shrink-0 overflow-visible"
        style={
          hasSeries && !isNeutral
            ? {
                filter: isPositive
                  ? "drop-shadow(0 0 3px rgba(62, 230, 107, 0.32))"
                  : "drop-shadow(0 0 3px rgba(242, 84, 84, 0.32))",
              }
            : undefined
        }
      >
        <path
          d={pathD}
          stroke={stroke}
          strokeWidth={hasSeries ? "2.05" : "1.1"}
          strokeDasharray={hasSeries ? undefined : "3 3"}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
      <span
        className={`min-w-[54px] text-right text-[12.5px] font-semibold ${
          deltaPercent === null
            ? "text-[#857C6E]"
            : isNeutral
              ? "text-[#857C6E]"
              : isPositive
                ? "text-[#4EE878]"
                : "text-[#F25F5F]"
        }`}
      >
        {deltaPercent === null ? "—" : formatPercentDelta(deltaPercent)}
      </span>
    </div>
  );
}
