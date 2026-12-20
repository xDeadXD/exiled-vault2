import { useRef, type KeyboardEvent, type ReactNode } from "react";

export interface PoeTab<T extends string> {
  value: T;
  label: ReactNode;
  disabled?: boolean;
  panelId?: string;
}

export interface PoeTabBarProps<T extends string> {
  tabs: readonly PoeTab<T>[];
  value: T;
  onValueChange: (value: T) => void;
  "aria-label": string;
  className?: string;
}

export function PoeTabBar<T extends string>({
  tabs,
  value,
  onValueChange,
  className = "",
  "aria-label": label,
}: PoeTabBarProps<T>) {
  const buttons = useRef(new Map<T, HTMLButtonElement>());
  const enabled = tabs.filter((tab) => !tab.disabled);
  const focusable = enabled.find((tab) => tab.value === value) ?? enabled[0];

  const navigate = (event: KeyboardEvent<HTMLButtonElement>, current: PoeTab<T>) => {
    const index = enabled.indexOf(current);
    const count = enabled.length;
    if (index < 0) return;
    let next: PoeTab<T>;
    switch (event.key) {
      case "ArrowLeft": next = enabled[(index + count - 1) % count]; break;
      case "ArrowRight": next = enabled[(index + 1) % count]; break;
      case "Home": next = enabled[0]; break;
      case "End": next = enabled[count - 1]; break;
      default: return;
    }
    event.preventDefault();
    buttons.current.get(next.value)?.focus();
    if (next.value !== value) onValueChange(next.value);
  };

  return (
    <div role="tablist" aria-label={label} className={`poe-tabs poe-scroll ${className}`}>
      {tabs.map((tab) => (
        <button
          key={tab.value}
          ref={(node) => {
            if (node) buttons.current.set(tab.value, node);
            else buttons.current.delete(tab.value);
          }}
          type="button"
          className="poe-tab font-poe"
          role="tab"
          id={tab.panelId && `${tab.panelId}-tab`}
          aria-controls={tab.panelId}
          aria-selected={tab.value === value}
          tabIndex={tab === focusable ? 0 : -1}
          disabled={tab.disabled}
          onKeyDown={(e) => navigate(e, tab)}
          onClick={() => onValueChange(tab.value)}
        >
          {tab.label}
        </button>
      ))}
    </div>
  );
}
