import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";

export interface SelectOption {
  value: string;
  label: string;
}

interface SelectFieldProps {
  id?: string;
  ariaLabel?: string;
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  compact?: boolean;
  wrapperClassName?: string;
  buttonClassName?: string;
}

/** Keep focus on the trigger. The HUD measures portalled listboxes for click-through. */
export function SelectField({
  id, ariaLabel, value, options, onChange, compact = false,
  wrapperClassName = "", buttonClassName = "",
}: SelectFieldProps) {
  const menuId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [cursor, setCursor] = useState<number | null>(null);
  const selected = Math.max(0, options.findIndex((opt) => opt.value === value));
  const open = cursor !== null && options.length > 0;
  const active = Math.min(cursor ?? selected, options.length - 1);

  useLayoutEffect(() => {
    if (!open) return;
    const button = trigger.current!;
    const list = menu.current!;
    const place = () => {
      const rect = button.getBoundingClientRect();
      const below = window.innerHeight - rect.bottom - 8;
      const above = rect.top - 8;
      const up = below < Math.min(260, list.scrollHeight) && above > below;
      const width = Math.min(window.innerWidth - 12, Math.max(rect.width, 162));
      Object.assign(list.style, {
        width: `${width}px`,
        left: `${Math.max(6, Math.min(rect.left, window.innerWidth - width - 6))}px`,
        maxHeight: `${Math.min(260, up ? above : below)}px`,
        top: up ? "auto" : `${rect.bottom + 2}px`,
        bottom: up ? `${window.innerHeight - rect.top + 2}px` : "auto",
      });
    };
    const dismiss = (event: Event) => {
      const target = event.target;
      if (target instanceof Node && (list.contains(target) || button.contains(target))) return;
      setCursor(null);
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("focusin", dismiss, true);
    window.addEventListener("scroll", dismiss, true);
    window.addEventListener("pointerdown", dismiss, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("focusin", dismiss, true);
      window.removeEventListener("scroll", dismiss, true);
      window.removeEventListener("pointerdown", dismiss, true);
    };
  }, [open, options.length]);

  useLayoutEffect(() => {
    if (open) menu.current?.children[active]?.scrollIntoView({ block: "nearest" });
  }, [active, open]);

  const choose = (index: number) => {
    setCursor(null);
    onChange(options[index].value);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (!options.length) return;
    switch (event.key) {
      case "ArrowDown": setCursor(open ? Math.min(active + 1, options.length - 1) : selected); break;
      case "ArrowUp": setCursor(open ? Math.max(0, active - 1) : selected); break;
      case "Home": setCursor(0); break;
      case "End": setCursor(options.length - 1); break;
      case "Enter":
      case " ":
        if (open) choose(active);
        else setCursor(selected);
        break;
      case "Escape":
        if (!open) return;
        setCursor(null);
        break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <div className={`inline-block min-w-0 ${wrapperClassName}`}>
      <button
        ref={trigger}
        type="button"
        role="combobox"
        id={id}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-activedescendant={open ? `${menuId}-${active}` : undefined}
        onClick={() => setCursor(open ? null : selected)}
        onBlur={() => setCursor(null)}
        onKeyDown={onKeyDown}
        className={`poe-input-well poe-select font-poe ${compact ? "h-[28px]" : "h-[34px]"} ${buttonClassName}`}
      >
        <span className="block truncate">{options[selected]?.label ?? value}</span>
      </button>
      {open && createPortal(
        <div
          ref={menu}
          id={menuId}
          role="listbox"
          aria-label={ariaLabel}
          className="poe-choice-list poe-scroll"
          onMouseDown={(e) => { e.preventDefault(); e.stopPropagation(); }}
          onClick={(e) => e.stopPropagation()}
        >
          {options.map((opt, index) => (
            <div
              key={opt.value}
              id={`${menuId}-${index}`}
              role="option"
              aria-selected={opt.value === value}
              data-current={active === index || undefined}
              onClick={() => choose(index)}
            >
              {opt.label}
            </div>
          ))}
        </div>,
        document.body,
      )}
    </div>
  );
}
