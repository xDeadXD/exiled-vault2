import { useEffect, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";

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

/**
 * Fully custom warm dark-umber RPG dropdown menu.
 * Avoids native OS `<select>` double-chevron artifacts and white popup menus.
 */
export function SelectField({
  id,
  ariaLabel,
  value,
  options,
  onChange,
  compact = false,
  wrapperClassName = "",
  buttonClassName = "",
}: SelectFieldProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onMouseDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const selected = options.find((o) => o.value === value) ?? options[0];

  return (
    <div ref={rootRef} className={`relative inline-block ${wrapperClassName}`}>
      <button
        id={id}
        type="button"
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`flex w-full items-center justify-between rounded-[3px] border border-[#2A251F] bg-[#110F0D] text-left text-[#EDE5D5] transition-colors hover:border-[#4A4033] focus:border-[#6E5D42] focus:outline-none ${
          compact ? "h-[28px] gap-1 px-2 text-[11.5px]" : "h-[34px] gap-2 px-3 text-[12.5px]"
        } ${buttonClassName}`}
      >
        <span className="truncate">{selected?.label ?? value}</span>
        <ChevronDown
          aria-hidden="true"
          className={`h-3.5 w-3.5 shrink-0 text-[#857C6E] transition-transform ${
            open ? "rotate-180 text-[#C2A677]" : ""
          }`}
        />
      </button>

      {open && (
        <div
          role="listbox"
          className="absolute top-[calc(100%+4px)] left-0 z-50 max-h-[240px] min-w-full overflow-y-auto rounded-[4px] border border-[#4A4033] bg-[#161412] py-1 shadow-[0_14px_30px_rgba(0,0,0,0.82)]"
        >
          {options.map((opt) => {
            const active = opt.value === value;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={active}
                onClick={() => {
                  onChange(opt.value);
                  setOpen(false);
                }}
                className={`flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left text-[12px] transition-colors ${
                  active
                    ? "bg-[#3E362A]/70 text-[#EDE5D5]"
                    : "text-[#C5BCB0] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                }`}
              >
                <span className="truncate">{opt.label}</span>
                {active && (
                  <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#C2A677]" />
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
