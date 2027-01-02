import type { ReactNode } from "react";
import { POE2_MARKS, resolveTooltipArt } from "@/lib/assets";
import { modifierAppearance, rollColor } from "@/lib/priceCheckTooltip";
import type { ParsedItemMod } from "@/types/app";
import type { ModHoverAnchor } from "./ModHoverCard";

interface LineProps {
  label: string;
  color?: string;
  active?: boolean;
  modifiers?: ParsedItemMod[];
  title?: string;
  danger?: string;
  toggle?: () => void;
  children: ReactNode;
  hover?: Omit<ModHoverAnchor, "rect">;
  onHover?: (anchor: ModHoverAnchor | null) => void;
}

export function TooltipFilterLine({ label, color, active, modifiers, title, danger, toggle, children, hover, onHover }: LineProps) {
  function show(el: HTMLElement) {
    if (!onHover || !hover || el.querySelector("input:focus")) return;
    const mergedLevels = hover.combined && badges.some(b => b.level != null)
      ? badges.map(b => b.level != null ? `Lv ${b.level}` : b.tag).filter(Boolean).join(" + ")
      : undefined;
    onHover({ ...hover, mergedLevels, rect: el.getBoundingClientRect() });
  }
  const appearances = modifiers?.map(modifierAppearance) ?? [];
  const modifier = appearances[0];
  const backing = modifier?.group === "desecrated" ? resolveTooltipArt(POE2_MARKS.abyss) : null;
  // Keep each source's roll and tier opposite each other, including fixed rolls with only a tier.
  const badges = appearances.map((m, i) => ({
    percent: m.rollPercent, tag: m.affix || active ? m.tag : undefined, color: m.affixColor,
    level: m.affix ? m.modLevel : null,
    warning: i === 0 ? danger : undefined,
  })).filter(b => b.percent != null || b.tag || b.warning);
  const stacked = badges.length > 1;
  return (
    <div className="poe-filter-line" data-active={!!active} data-modifier={modifier?.group} data-stacked={stacked || undefined}
      style={{ color: modifier?.color ?? color }} title={title}
      onMouseEnter={e => show(e.currentTarget)} onMouseLeave={() => onHover?.(null)}
      onFocusCapture={e => e.target instanceof HTMLInputElement ? onHover?.(null) : show(e.currentTarget)}
      onBlur={() => onHover?.(null)}>
      {backing && <span aria-hidden className="pointer-events-none absolute inset-0 -z-10 opacity-20"
        style={{ background: 'url("' + backing + '") center / auto 100% no-repeat' }} />}
      {toggle && <button className="poe-filter-toggle" type="button" aria-label={label}
        aria-pressed={!!active} onClick={toggle} />}
      {badges.map(({ percent }, i) => percent != null && <span key={i} className="poe-roll-tag"
        style={{ color: rollColor, gridRow: stacked ? i + 1 : undefined }}>{percent}%</span>)}
      <span className="poe-line-text" style={stacked ? { gridRow: `1 / span ${badges.length}` } : undefined}>{children}</span>
      {badges.map(({ tag, color, level, warning }, i) => (tag || warning) && <span key={i} className="poe-line-end"
        style={stacked ? { gridRow: i + 1 } : undefined}>
        {warning && <span className="poe-line-danger" data-severity={warning} title={warning}>!</span>}
        {tag && <span className="poe-tier-tag" style={{ color }}>
          {level == null ? tag : <>
            <span className="poe-affix-tier">{tag}</span>
            <span className="poe-affix-level">Lv {level}</span>
          </>}
        </span>}
      </span>)}
    </div>
  );
}
