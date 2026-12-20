import type { ComponentPropsWithRef } from "react";

export function PoeCloseButton({
  type = "button",
  className = "",
  "aria-label": label = "Close",
  ...props
}: Omit<ComponentPropsWithRef<"button">, "children">) {
  return (
    <button
      {...props}
      type={type}
      aria-label={label}
      className={`poe-close-button ${className}`}
    />
  );
}
