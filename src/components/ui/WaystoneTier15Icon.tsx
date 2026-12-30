interface WaystoneTier15IconProps {
  size?: number;
  className?: string;
}

export function WaystoneTier15Icon({ size = 20, className }: WaystoneTier15IconProps) {
  return (
    <svg
      aria-hidden="true"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      className={className}
      fill="none"
      stroke="currentColor"
      strokeWidth="1.55"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <g transform="rotate(18 12 12)">
        {/* Stone face, lower edge and the metal bands around the rim. */}
        <ellipse cx="12" cy="10.5" rx="10.5" ry="9" />
        <path d="M1.5 10.5V13a10.5 9.5 0 0 0 21 0v-2.5 M8 19v2.7 M16 19v2.7" />
        <path d="M5 3.8l2 2.2 2.6-1.5-1-2.5 M19 3.8l-2 2.2-2.6-1.5 1-2.5" />
        <path d="M1.5 10.5h2 M20.5 10.5h2 M5.5 17.5l1.5-1.9 M18.5 17.5 17 15.6" />
        {/* The Tier 15 inscription has a wedge and two flared strokes. */}
        <path d="M9 7.5 6 10.5l3 3" strokeWidth="1.8" />
        <path
          fill="currentColor"
          stroke="none"
          d="M11 7.2h3.8l-1 1.3-.8 4 .6 1.3H10l1-1.3.8-4z M15.7 7.2h3.8l-1 1.3-.8 4 .6 1.3h-3.8l1-1.3.8-4z"
        />
      </g>
    </svg>
  );
}
