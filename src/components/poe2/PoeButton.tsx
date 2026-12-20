import type { ComponentPropsWithRef } from "react";

export interface PoeButtonProps extends ComponentPropsWithRef<"button"> {
  variant?: "bronze" | "gold" | "iron" | "crimson" | "ghost";
  size?: "xs" | "sm" | "md";
}

export function PoeButton({
  variant = "iron",
  size = "sm",
  type = "button",
  className = "",
  ...props
}: PoeButtonProps) {
  return (
    <button
      {...props}
      type={type}
      className={`poe-button poe-button--${variant} poe-button--${size} font-poe ${className}`}
    />
  );
}
