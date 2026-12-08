import type { ReactNode } from "react";

interface OrnateFrameProps {
  children: ReactNode;
  className?: string;
  innerClassName?: string;
}

/**
 * Corner scrollwork SVG matching the delicate antique-gold filigree
 * framing headers in 03_stash_tracker.png and the workspace in 05_campaign_guide.png.
 */
function CornerScroll({
  position,
}: {
  position: "tl" | "tr" | "bl" | "br";
}) {
  const transformMap: Record<typeof position, string> = {
    tl: "",
    tr: "scale(-1, 1)",
    bl: "scale(1, -1)",
    br: "scale(-1, -1)",
  };

  const posClassMap: Record<typeof position, string> = {
    tl: "-top-[7px] -left-[7px]",
    tr: "-top-[7px] -right-[7px]",
    bl: "-bottom-[7px] -left-[7px]",
    br: "-bottom-[7px] -right-[7px]",
  };

  return (
    <svg
      width="28"
      height="28"
      viewBox="0 0 28 28"
      fill="none"
      aria-hidden="true"
      className={`pointer-events-none absolute z-10 ${posClassMap[position]}`}
      style={{ transform: transformMap[position] }}
    >
      {/* Primary curled flourish joining frame borders */}
      <path
        d="M7 24 C7 15, 7 10.5, 11.5 7.5 C14.5 5.8, 19 7, 24 7"
        stroke="#9A835C"
        strokeWidth="1.25"
        strokeLinecap="round"
      />
      {/* Left outer filigree spiral */}
      <path
        d="M7 14.5 C2.8 14.5, 1.5 10.2, 4.6 8 C6.8 6.5, 9.6 8.8, 8.4 11.2 C7.5 12.6, 5.4 12.2, 5.6 10.6"
        stroke="#B3986B"
        strokeWidth="1.15"
        strokeLinecap="round"
      />
      {/* Top outer filigree spiral */}
      <path
        d="M14.5 7 C14.5 2.8, 10.2 1.5, 8 4.6 C6.5 6.8, 8.8 9.6, 11.2 8.4 C12.6 7.5, 12.2 5.4, 10.6 5.6"
        stroke="#B3986B"
        strokeWidth="1.15"
        strokeLinecap="round"
      />
      {/* Inner delicate diamond leaf accent */}
      <path
        d="M11.6 11.6 L14.2 12.7 L12.7 14.2 L11.6 11.6 Z"
        fill="#A48B62"
        opacity="0.9"
      />
    </svg>
  );
}

export function OrnateFrame({
  children,
  className = "",
  innerClassName = "",
}: OrnateFrameProps) {
  return (
    <div
      className={`relative rounded-[3px] border border-[#6E5D42] bg-[#151310] shadow-[inset_0_0_28px_rgba(110,93,66,0.1)] ${className}`}
    >
      <CornerScroll position="tl" />
      <CornerScroll position="tr" />
      <CornerScroll position="bl" />
      <CornerScroll position="br" />
      <div className={`relative z-0 ${innerClassName}`}>{children}</div>
    </div>
  );
}
