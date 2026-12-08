/**
 * Custom antique-gold & crimson RPG emblem for the 36px frameless top bar.
 */
export function AppEmblem({ size = 18 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className="shrink-0"
    >
      <rect
        x="1.5"
        y="1.5"
        width="21"
        height="21"
        rx="3"
        fill="#1E1713"
        stroke="#8C7653"
        strokeWidth="1.5"
      />
      <rect
        x="4"
        y="4"
        width="16"
        height="16"
        rx="1.5"
        stroke="#5E4C35"
        strokeWidth="0.9"
      />
      <path
        d="M12 5.2 L18.2 12 L12 18.8 L5.8 12 Z"
        fill="#2D1714"
        stroke="#C4A676"
        strokeWidth="1.2"
      />
      <circle cx="12" cy="12" r="2.7" fill="#C44438" stroke="#E5C896" strokeWidth="0.9" />
    </svg>
  );
}
