import type { ComponentPropsWithRef, CSSProperties, MouseEventHandler, ReactNode } from "react";
import { PoeCloseButton } from "./PoeCloseButton";

export interface PoeHudShellProps extends ComponentPropsWithRef<"div"> {
  heading: ReactNode;
  headerProps?: Omit<ComponentPropsWithRef<"div">, "children">;
  actions?: ReactNode;
  onClose: MouseEventHandler<HTMLButtonElement>;
  closeLabel: string;
  closeTitle?: string;
  surfaceOpacity?: number;
  dragging?: boolean;
  editing?: boolean;
}

export function PoeHudShell({
  heading,
  headerProps,
  actions,
  closeLabel,
  closeTitle,
  onClose,
  surfaceOpacity = 0.92,
  dragging,
  editing,
  className = "",
  children,
  style,
  ...props
}: PoeHudShellProps) {
  // The React 19 ref in props belongs to the measured outer box. Capture stays on the header.
  const shellStyle = { "--poe-opacity": surfaceOpacity, ...style } as CSSProperties;
  return (
    <div
      {...props}
      className={`poe-hud poe-scroll ${className}`}
      style={shellStyle}
      data-dragging={dragging || undefined}
      data-editing={editing || undefined}
    >
      <div
        {...headerProps}
        className={`poe-hud-handle font-poe ${headerProps?.className ?? ""}`}
      >
        <div className="poe-hud-heading">{heading}</div>
        <div
          className="poe-hud-controls"
          onPointerDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
        >
          {actions}
          <PoeCloseButton aria-label={closeLabel} title={closeTitle} onClick={onClose} />
        </div>
      </div>
      {children}
    </div>
  );
}
