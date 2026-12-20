import type { ComponentPropsWithRef } from "react";

export type PoePlateTone =
  | "gold"
  | "rare"
  | "magic"
  | "unique"
  | "gem"
  | "currency"
  | "crimson"
  | "iron";

export interface PoePlateProps extends ComponentPropsWithRef<"span"> {
  tone?: PoePlateTone;
}

export function PoePlate({ tone = "iron", className = "", ...props }: PoePlateProps) {
  return <span {...props} className={`poe-plate poe-plate--${tone} font-poe ${className}`} />;
}
