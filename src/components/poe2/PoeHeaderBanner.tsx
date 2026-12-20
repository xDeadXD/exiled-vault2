import type { ComponentPropsWithRef } from "react";
import { PoeCloseButton } from "./PoeCloseButton";

export interface PoeHeaderBannerProps extends ComponentPropsWithRef<"h2"> {
  as?: "h1" | "h2";
  onClose?: () => void;
  closeLabel?: string;
}

/** The parchment is reserved for screen and modal titles. */
export function PoeHeaderBanner({
  as: Heading = "h2",
  className = "",
  children,
  onClose,
  closeLabel = "Close dialog",
  ...props
}: PoeHeaderBannerProps) {
  return (
    <div className="poe-header-banner">
      <Heading {...props} className={`poe-header-title ${className}`}>
        <span>{children}</span>
      </Heading>
      {onClose && <PoeCloseButton aria-label={closeLabel} onClick={onClose} />}
    </div>
  );
}
