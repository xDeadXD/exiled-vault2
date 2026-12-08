/**
 * Antique-gold underline with a delicate centered SVG scrollwork fleuron
 * directly beneath active sub-tabs (matching 04_character_mapping.png).
 */
export function SubtabFiligree() {
  return (
    <div
      aria-hidden="true"
      className="pointer-events-none absolute right-0 -bottom-[9px] left-0 flex flex-col items-center"
    >
      <div className="h-[1.5px] w-full bg-gradient-to-r from-transparent via-[#A48B62] to-transparent" />
      <svg
        width="44"
        height="10"
        viewBox="0 0 44 10"
        fill="none"
        className="-mt-[1px]"
      >
        {/* Left scroll */}
        <path
          d="M20 1.5 C16.5 1.5, 15.5 7.5, 11.5 7 C9.2 6.7, 9.2 4.2, 11 4.2 C12.2 4.2, 12.4 5.4, 11.4 5.8"
          stroke="#A48B62"
          strokeWidth="1.05"
          strokeLinecap="round"
        />
        {/* Right scroll */}
        <path
          d="M24 1.5 C27.5 1.5, 28.5 7.5, 32.5 7 C34.8 6.7, 34.8 4.2, 33 4.2 C31.8 4.2, 31.6 5.4, 32.6 5.8"
          stroke="#A48B62"
          strokeWidth="1.05"
          strokeLinecap="round"
        />
        {/* Center drop diamond */}
        <path
          d="M22 1 L24.2 4.2 L22 7.5 L19.8 4.2 Z"
          fill="#161412"
          stroke="#C2A677"
          strokeWidth="1"
        />
      </svg>
    </div>
  );
}
