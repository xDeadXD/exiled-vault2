import type { ComponentPropsWithRef } from "react";

export function PoeDivider({ className = "", ...props }: ComponentPropsWithRef<"hr">) {
  return <hr {...props} className={`poe-divider ${className}`} />;
}
