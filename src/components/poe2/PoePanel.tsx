import type { ComponentPropsWithRef, ReactNode } from "react";
import { PoeHeaderBanner } from "./PoeHeaderBanner";

export interface PoePanelProps extends ComponentPropsWithRef<"div"> {
  variant?: "elevated" | "recessed" | "obsidian";
  heading?: ReactNode;
  onClose?: () => void;
  closeLabel?: string;
}

export function PoePanel({
  variant = "elevated",
  heading,
  onClose,
  closeLabel,
  className = "",
  children,
  ...props
}: PoePanelProps) {
  return (
    <div {...props} className={`poe-panel poe-panel--${variant} poe-scroll ${className}`}>
      {heading != null && (
        <PoeHeaderBanner onClose={onClose} closeLabel={closeLabel}>
          {heading}
        </PoeHeaderBanner>
      )}
      {children}
    </div>
  );
}
