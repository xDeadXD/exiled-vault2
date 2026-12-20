import type { ReactNode } from "react";
import { PoePlate, type PoePlateTone } from "@/components/poe2";

interface BadgeProps {
  children: ReactNode;
  variant?: "gain" | "loss" | "optional" | "neutral" | "warn";
  className?: string;
}

const tones: Record<NonNullable<BadgeProps["variant"]>, PoePlateTone> = {
  gain: "gem",
  loss: "crimson",
  optional: "currency",
  neutral: "iron",
  warn: "gold",
};

export function GainBadge({ children, variant = "gain", className = "" }: BadgeProps) {
  return (
    <PoePlate tone={tones[variant]} className={`tabular-nums ${className}`}>
      {children}
    </PoePlate>
  );
}
