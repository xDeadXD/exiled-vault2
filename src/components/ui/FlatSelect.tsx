import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check } from "lucide-react";

export interface FlatSelectOption {
  value: string;
  label: string;
}

interface FlatSelectProps {
  ariaLabel: string;
  value: string;
  options: FlatSelectOption[];
  placeholder?: string;
  compact?: boolean;
  disabled?: boolean;
  className?: string;
  onChange: (value: string) => void;
}

/**
 * Shared warm-umber PoE 2 dropdown control (zero native `<select>`).
 * Supports explicit unselected placeholders, full keyboard navigation
 * (ArrowDown/Up/Home/End/Enter/Space/Escape), focus return on close,
 * proper listbox ARIA attributes, and viewport-clamped portal placement.
 */
export function FlatSelect({
  ariaLabel,
  value,
  options,
  placeholder,
  compact = false,
  disabled = false,
  className = "",
  onChange,
}: FlatSelectProps) {
  const listboxId = useId();
  const [open, setOpen] = useState(false);
  const [highlightIdx, setHighlightIdx] = useState(0);
  const [menuRect, setMenuRect] = useState<{
    left: number;
    top: number;
    width: number;
    maxHeight: number;
    openUp: boolean;
  } | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const selectedIdx = options.findIndex((o) => o.value === value);
  const currentOption = selectedIdx >= 0 ? options[selectedIdx] : null;
  const currentLabel = currentOption?.label ?? placeholder ?? options[0]?.label ?? "";
  const showingPlaceholder = !currentOption && Boolean(placeholder);

  const closeMenu = (restoreFocus = false) => {
    setOpen(false);
    if (restoreFocus) {
      requestAnimationFrame(() => triggerRef.current?.focus());
    }
  };

  const openMenu = () => {
    if (disabled || options.length === 0) return;
    const r = rootRef.current?.getBoundingClientRect();
    if (!r) return;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const desiredHeight = Math.min(260, options.length * 28 + 10);
    const spaceBelow = vh - r.bottom - 12;
    const spaceAbove = r.top - 12;
    const openUp = spaceBelow < desiredHeight && spaceAbove > spaceBelow;
    const maxHeight = Math.max(110, Math.min(260, openUp ? spaceAbove : spaceBelow));
    const width = Math.max(96, Math.min(vw - 24, Math.round(r.width)));
    const left = Math.max(12, Math.min(Math.round(r.left), vw - width - 12));
    setMenuRect({
      left,
      top: openUp ? Math.round(r.top - 2) : Math.round(r.bottom + 2),
      width,
      maxHeight,
      openUp,
    });
    setHighlightIdx(selectedIdx >= 0 ? selectedIdx : 0);
    setOpen(true);
  };

  const toggleMenu = () => {
    if (open) closeMenu(false);
    else openMenu();
  };

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        rootRef.current &&
        !rootRef.current.contains(target) &&
        (!menuRef.current || !menuRef.current.contains(target))
      ) {
        closeMenu(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        closeMenu(true);
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setHighlightIdx((i) => Math.min(options.length - 1, i + 1));
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setHighlightIdx((i) => Math.max(0, i - 1));
      } else if (e.key === "Home") {
        e.preventDefault();
        setHighlightIdx(0);
      } else if (e.key === "End") {
        e.preventDefault();
        setHighlightIdx(Math.max(0, options.length - 1));
      } else if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        const opt = options[highlightIdx];
        if (opt) {
          onChange(opt.value);
          closeMenu(true);
        }
      }
    };
    const onScroll = (e: Event) => {
      if (menuRef.current && e.target instanceof Node && menuRef.current.contains(e.target)) {
        return;
      }
      closeMenu(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [open, options, highlightIdx, onChange]);

  const activeOptId = open && options[highlightIdx] ? `${listboxId}-opt-${highlightIdx}` : undefined;

  return (
    <div ref={rootRef} className={`relative w-full ${className}`}>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        aria-activedescendant={activeOptId}
        onClick={toggleMenu}
        onKeyDown={(e) => {
          if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Enter" || e.key === " ")) {
            e.preventDefault();
            openMenu();
          }
        }}
        className={`poe-market-select ${compact ? "poe-market-select--compact" : ""} ${
          showingPlaceholder ? "text-[#857C6E]" : ""
        }`}
      >
        <span className="truncate">{currentLabel}</span>
      </button>

      {open &&
        menuRect &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            ref={menuRef}
            id={listboxId}
            role="listbox"
            aria-label={ariaLabel}
            style={{
              left: `${menuRect.left}px`,
              top: `${menuRect.top}px`,
              minWidth: `${menuRect.width}px`,
              maxHeight: `${menuRect.maxHeight}px`,
              transform: menuRect.openUp ? "translateY(-100%)" : undefined,
            }}
            className="poe-market-options poe-scroll fixed z-[9999] overflow-y-auto"
          >
            {options.map((opt, idx) => {
              const selected = opt.value === value;
              const highlighted = idx === highlightIdx;
              return (
                <button
                  key={opt.value}
                  id={`${listboxId}-opt-${idx}`}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onMouseEnter={() => setHighlightIdx(idx)}
                  onClick={() => {
                    onChange(opt.value);
                    closeMenu(true);
                  }}
                  className={`flex w-full items-center justify-between gap-2 px-2 py-1 text-left text-[11px] transition-colors ${
                    selected
                      ? "bg-[#28241F] font-medium text-[#EDE5D5]"
                      : highlighted
                        ? "bg-[#1F1C18] text-[#EDE5D5]"
                        : "text-[#B5AEA2] hover:bg-[#1F1C18] hover:text-[#EDE5D5]"
                  }`}
                >
                  <span className="truncate">{opt.label}</span>
                  {selected && <Check className="h-3 w-3 shrink-0 text-[#C4A775]" />}
                </button>
              );
            })}
          </div>,
          document.body,
        )}
    </div>
  );
}
