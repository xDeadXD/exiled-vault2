/**
 * Small centered horizontal scrollwork flourish used on the top & bottom edges
 * of amber callout banners (matching the setup banner in 03_stash_tracker.png).
 */
export function BannerFiligree({ edge }: { edge: "top" | "bottom" }) {
  return (
    <svg
      width="48"
      height="10"
      viewBox="0 0 48 10"
      fill="none"
      aria-hidden="true"
      className={`pointer-events-none absolute left-1/2 -translate-x-1/2 ${
        edge === "top" ? "-top-[5px]" : "-bottom-[5px] rotate-180"
      }`}
    >
      <path
        d="M4 5 C11 5, 14 1.5, 19 4.5 C21 5.8, 22.5 5, 24 2.5 C25.5 5, 27 5.8, 29 4.5 C34 1.5, 37 5, 44 5"
        stroke="#6E5D42"
        strokeWidth="1.05"
        strokeLinecap="round"
      />
      <circle cx="24" cy="5.5" r="1.3" fill="#8C7653" />
    </svg>
  );
}
