/**
 * Sculpted antique-gold SVG scroll flourish sitting along the right edge
 * of the active 48px left-rail navigation block (matching all 5 reference screenshots).
 */
export function RailActiveFiligree() {
  return (
    <>
      {/* Top & bottom subtle antique-gold hairlines */}
      <span
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 top-0 h-px bg-gradient-to-r from-[#6E5D42]/45 via-[#9A835C]/85 to-[#B89D70]"
      />
      <span
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 bottom-0 h-px bg-gradient-to-r from-[#6E5D42]/45 via-[#9A835C]/85 to-[#B89D70]"
      />
      {/* Right-edge sculpted gold scroll ornament */}
      <svg
        width="12"
        height="46"
        viewBox="0 0 12 46"
        fill="none"
        aria-hidden="true"
        className="pointer-events-none absolute top-1/2 -right-[7px] z-20 -translate-y-1/2"
      >
        <path
          d="M2.2 1 L2.2 45"
          stroke="#9A835C"
          strokeWidth="1.35"
          strokeLinecap="round"
        />
        {/* Upper flourish curl */}
        <path
          d="M2.2 11.5 C7.5 11.5, 9.5 15, 7 17.8 C5.3 19.6, 3.2 18.2, 4.2 16.4"
          stroke="#B89D70"
          strokeWidth="1.15"
          strokeLinecap="round"
        />
        {/* Center sculpted diamond */}
        <path
          d="M2.2 19.5 L7.8 23 L2.2 26.5"
          stroke="#D1B584"
          strokeWidth="1.25"
          strokeLinejoin="round"
          fill="#3E362A"
        />
        {/* Lower flourish curl */}
        <path
          d="M2.2 34.5 C7.5 34.5, 9.5 31, 7 28.2 C5.3 26.4, 3.2 27.8, 4.2 29.6"
          stroke="#B89D70"
          strokeWidth="1.15"
          strokeLinecap="round"
        />
      </svg>
    </>
  );
}
