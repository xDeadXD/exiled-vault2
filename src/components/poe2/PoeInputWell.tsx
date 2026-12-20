import type { ComponentPropsWithRef } from "react";

export type PoeInputWellProps = ComponentPropsWithRef<"input">;

export function PoeInputWell({ className = "", ...props }: PoeInputWellProps) {
  return <input {...props} className={`poe-input-well ${className}`} />;
}
