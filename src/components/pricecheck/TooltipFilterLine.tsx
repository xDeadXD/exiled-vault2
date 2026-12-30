import type { ReactNode } from "react";
import { POE2_MARKS, resolveTooltipArt } from "@/lib/assets";
import type { ModHoverAnchor } from "./ModHoverCard";

interface LineProps {
  label: string;
  color?: string;
  active?: boolean;
  tag?: string;
  title?: string;
  danger?: string;
  toggle?: () => void;
  children: ReactNode;
  hover?: Omit<ModHoverAnchor, "rect">;
  onHover?: (anchor: ModHoverAnchor | null) => void;
}

export function TooltipFilterLine({ label, color, active, tag, title, danger, toggle, children, hover, onHover }: LineProps) {
  function show(el: HTMLElement) {
    if (!onHover || !hover || el.querySelector("input:focus")) return;
    onHover({ ...hover, rect: el.getBoundingClientRect() });
  }
  const backing = tag === "D" ? resolveTooltipArt(POE2_MARKS.abyss) : null;
  return (
    <div className="poe-filter-line" data-active={!!active} style={{ color }} title={title}
      onMouseEnter={e => show(e.currentTarget)} onMouseLeave={() => onHover?.(null)}
      onFocusCapture={e => e.target instanceof HTMLInputElement ? onHover?.(null) : show(e.currentTarget)}
      onBlur={() => onHover?.(null)}>
      {backing && <span aria-hidden className="pointer-events-none absolute inset-0 -z-10 opacity-20"
        style={{ background: 'url("' + backing + '") center / auto 100% no-repeat' }} />}
      {toggle && <button className="poe-filter-toggle" type="button" aria-label={label}
        aria-pressed={!!active} onClick={toggle} />}
      {active && tag && <span aria-hidden className="poe-roll-tag">{tag}</span>}
      <span className="poe-line-text">{children}</span>
      {danger && <span className="poe-line-danger" data-severity={danger} title={danger}>!</span>}
    </div>
  );
}
