import type { ReactNode } from "react";

interface BadgeProps {
  children: ReactNode;
  variant?: "gain" | "loss" | "optional" | "neutral" | "warn";
  className?: string;
}

const VARIANT_CLASSES: Record<NonNullable<BadgeProps["variant"]>, string> = {
  gain: "bg-[#1A3020] text-[#74DF84] border-[#294D33]",
  loss: "bg-[#2C1717] text-[#E05A5A] border-[#4E2424]",
  optional: "bg-[#24201C] text-[#B8AEA0] border-[#3A332A] uppercase tracking-wider text-[10px]",
  neutral: "bg-[#1F1C18] text-[#C5BCB0] border-[#2A251F]",
  warn: "bg-[#241A10] text-[#D99B38] border-[#593E20]",
};

export function GainBadge({
  children,
  variant = "gain",
  className = "",
}: BadgeProps) {
  return (
    <span
      className={`inline-flex items-center rounded-[3px] border px-1.5 py-0.5 text-[11px] font-medium leading-tight tabular-nums ${VARIANT_CLASSES[variant]} ${className}`}
    >
      {children}
    </span>
  );
}
