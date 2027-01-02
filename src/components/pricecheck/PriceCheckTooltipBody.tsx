import { Fragment, type ReactNode } from "react";
import { ChevronsDownUp, ChevronsUpDown } from "lucide-react";
import { PoEItemSeparator } from "@/components/items/PoEItemSeparator";
import { FlatSelect } from "@/components/ui/FlatSelect";
import { extractRequiresLevelToken, relaxedBoundsForMod } from "@/lib/clipboardParser";
import { getLocaleProfile } from "@/lib/clipboardLocales";
import { damageColors, orderedModifiers, propertyKinds, propertyRank, rollSpan, statusNames, statusPatch, type Status } from "@/lib/priceCheckTooltip";
import { usePriceCheckStore } from "@/store/usePriceCheckStore";
import type {
  CombinedModFilter, ModScoreDetail, ParsedPoe2Item, PriceCheckFilterState, PriceCheckTriState, WaystoneModDangerMatch,
} from "@/types/app";
import { InlineRollBox } from "./InlineRollBox";
import { TooltipFilterLine as Line } from "./TooltipFilterLine";
import type { PropertyRowSpec } from "./PriceCheckPopup";
import type { ModHoverAnchor } from "./ModHoverCard";

type BodyProps = {
  item: ParsedPoe2Item;
  filters: PriceCheckFilterState;
  properties: PropertyRowSpec[];
  league: string;
  score: Map<number, ModScoreDetail>;
  danger: Map<number, WaystoneModDangerMatch>;
  onHover: (anchor: ModHoverAnchor | null) => void;
  showHidden: boolean;
  toggleHidden: () => void;
  refresh?: ReactNode;
};

function rawLine(text: string, kind: string, augmented: boolean) {
  const parts = /^(.+?[:：])\s*(.*)$/.exec(text);
  if (!parts) return text;
  if (kind === "elemental_damage") {
    return <>{parts[1]} {parts[2].split(/,\s+/).map((part,i) => {
      const element = /\((fire|cold|lightning|chaos)\)/i.exec(part)?.[1]?.toLowerCase();
      return <Fragment key={i}>{i > 0 && ", "}<span style={{ color: damageColors[element + "_damage"] ?? "#FFFFFF" }}>
        {part.replace(/\s*\(augmented\)/ig, "")}
      </span></Fragment>;
    })}</>;
  }
  return <>{parts[1]} <span style={{ color: damageColors[kind] ?? (augmented ? "#8888FF" : "#FFFFFF") }}>
    {parts[2].replace(/\s*\(augmented\)/ig, "")}
  </span></>;
}

export function CurrencyDescription({ item }: { item: ParsedPoe2Item }) {
  const stack = item.displayProperties?.find(p => p.kind === "stack_size")?.text ??
    (item.maxStackSize ? `Stack Size: ${item.stackSize}/${item.maxStackSize}` : "");
  return <div className="poe-item-copy font-poe">
    {stack && <div>{rawLine(stack, "stack_size", false)}</div>}
    {item.descriptions?.map(t => <div key={t} className="text-[#8888FF]">{t}</div>)}
    {item.instructions?.map(t => <div key={t} className="italic">{t}</div>)}
  </div>;
}

const triOptions = [{ value: "any", label: "Any" }, { value: "yes", label: "Yes" }, { value: "no", label: "No" }];
const RARITY_LABELS: Record<string, string> = {
  rare: "Rare",
  magic: "Magic",
  normal: "Normal",
  nonunique: "Non-Unique",
  unique: "Unique",
};
const TRI_LABELS: Record<string, string> = {
  any: "Any",
  yes: "Yes",
  no: "No",
};
const SCOPE_GROUP_LABELS: Record<string, string> = {
  crafted: "Crafted",
  fractured: "Fractured",
  desecrated: "Desecrated",
};

function formatCapitalized(raw: string): string {
  return raw ? raw.charAt(0).toUpperCase() + raw.slice(1) : raw;
}

const modifiableStatuses: Status[] = ["corrupted", "twiceCorrupted", "mirrored", "sanctified"];

function StatusFilters({ item, filters, tier }: Pick<BodyProps, "item" | "filters"> & { tier?: ReactNode }) {
  const update = usePriceCheckStore(s => s.updateFilters);
  const misc = usePriceCheckStore(s => s.capabilities.supportedMiscFilters);
  const statuses = Object.keys(statusNames) as Status[];
  const available = (key: Status) => {
    if (key === "mirrored" || key === "sanctified") return !!misc?.includes(key);
    if (key === "fractured" && misc) return misc.includes("fractured_item") || misc.includes("fractured");
    if (key === "identified" && misc?.length) return misc.includes("identified");
    return true;
  };
  const facts = statuses.filter(k => k === "identified" ? item.unidentified :
    k === "corrupted" ? item.corrupted && !item.twiceCorrupted : item[k]);
  const modifiable = modifiableStatuses.every(k => filters[k] === "no");
  const constraints = statuses.filter(k => !(modifiable && modifiableStatuses.includes(k)) &&
    filters[k] && filters[k] !== "any" &&
    !(facts.includes(k) && filters[k] === (k === "identified" ? "no" : "yes")));
  return <>
    {facts.map(key => {
      const match = key === "identified" ? "no" : "yes";
      const active = filters[key] === match;
      const label = key === "identified" ? "Unidentified" : statusNames[key];
      const color = key === "corrupted" || key === "twiceCorrupted" ? "#D20000" :
        key === "identified" ? "#C45246" : key === "fractured" ? "#A29162" : "#EDE5D5";
      return <Fragment key={key}><Line color={color} active={active} label={label}
        title={available(key) ? undefined : "Unavailable on Trade"}
        toggle={available(key) ? () => update(statusPatch(filters, key, active ? "any" : match)) : undefined}>
        {label}
      </Line>{key === "identified" && tier}</Fragment>;
    })}
    <details className="poe-extra font-poe">
      <summary>More Filters{filters.rarityFilter && ` · ${RARITY_LABELS[filters.rarityFilter] ?? formatCapitalized(filters.rarityFilter)}`}
        {modifiable && " · Modifiable"}
        {constraints.map(k => ` · ${statusNames[k]} ${TRI_LABELS[filters[k] ?? ""] ?? formatCapitalized(filters[k] ?? "")}`)}</summary>
      <div className="grid grid-cols-2 gap-1 p-1">
        <label>Rarity<FlatSelect ariaLabel="Filter rarity" compact value={filters.rarityFilter ?? ""}
          onChange={v => update({ rarityFilter: v || null })}
          options={["", "rare", "magic", "normal", "nonunique", "unique"].map((value, i) =>
            ({ value, label: ["Any", "Rare", "Magic", "Normal", "Non-Unique", "Unique"][i] }))} /></label>
        {statuses.map(k => <label key={k}>{statusNames[k]}
          {available(k) ? <FlatSelect compact ariaLabel={statusNames[k]} value={filters[k] ?? "any"}
            options={triOptions} onChange={v => update(statusPatch(filters, k, v as PriceCheckTriState))} />
            : <span>Unavailable</span>}
        </label>)}
      </div>
    </details>
  </>;
}

export function PriceCheckTooltipBody({ item, filters, properties, league, score, danger, onHover,
  showHidden, toggleHidden, refresh }: BodyProps) {
  const state = usePriceCheckStore.getState();
  const pack = getLocaleProfile(state.sourceLocale).clipboard;
  const { decimalComma } = pack;
  const crafting = state.activePreset === "crafting_base";
  const frame = { ...item, state: item };
  const skills = new Set(item.grantedSkills);
  const renderedSkills = new Set<string>();
  const req = properties.find(p => p.key === "reqlvl");
  const extras = item.requirements.filter(t => !req || extractRequiresLevelToken(t, pack) !== req.defaultMax);
  const property = (p: PropertyRowSpec, augmented = false) => {
    const min = (filters[p.minKey] as number | null) ?? null;
    const max = p.maxKey ? (filters[p.maxKey] as number | null) ?? null : null;
    const enabled = min !== null || max !== null;
    const patch = (lo: number | null, hi: number | null, delay?: number | null) =>
      state.updateFilters({ [p.minKey]: lo, ...(p.maxKey ? { [p.maxKey]: hi } : {}) }, delay);
    const requires = p.key === "reqlvl";
    const label = requires ? "Requires: Level " :
      p.label + (p.key === "quality" && item.qualityType ? ` (${item.qualityType})` : "") + ": ";
    const percent = p.displayValue.endsWith("%");
    const [actual, projection] = p.displayValue.split(" → ");
    const positiveOnly = ["ilvl", "unid_tier", "gem_level", "reqlvl", "waystone_tier"].includes(p.key);
    return <Line key={p.key} active={enabled} label={label + p.displayValue}
      title={p.tooltip && `${p.displayValue} · ${p.tooltip}`}
      toggle={() => patch(enabled ? null : p.defaultMin ?? null, enabled ? null : p.defaultMax ?? null)}>
      {label}<span style={{ color: augmented || p.accentValue ? "#8888FF" : "#FFFFFF" }}>
        {enabled ? <><InlineRollBox id={p.key} league={league} label={p.label} bounds={{ min, max }}
          policy={{ domain: "nonnegative", decimalComma, integer: p.isInteger, floor: positiveOnly ? 1 : 0,
            ceiling: p.isInteger ? ["ilvl", "reqlvl", "quality"].includes(p.key) ? 2147483647 : 4294967295 : undefined }}
          plus={p.displayValue.startsWith("+")}
          commit={(b, delay) => patch(b.min, b.max, delay)} />{percent && "%"}</> : actual}
      </span>
      {p.q20Tag && <small className="poe-projection"> {enabled ? "" : `→ ${projection} `}Q20</small>}
      {requires && extras.map(t => <span key={t}>, {t}</span>)}
    </Line>;
  };

  const ordered: { kind: string; node: ReactNode }[] = [];
  const raw = item.displayProperties ?? [];
  const covered = new Set<string>();
  for (const prop of properties) {
    if (prop === req || prop.key === "unid_tier") continue;
    const kind = propertyKinds[prop.key] ?? prop.key;
    covered.add(kind);
    ordered.push({ kind, node: property(prop, raw.some(r => r.kind === kind && r.augmented)) });
  }
  const seen = new Set<string>();
  for (const { kind, text, augmented } of raw) {
    if (covered.has(kind) || seen.has(text) || skills.has(text) || item.requirements.includes(text)) continue;
    seen.add(text);
    ordered.push({ kind, node: <div key={text} className="px-6">{rawLine(text, kind, augmented)}</div> });
  }
  const info: ReactNode[] = [];
  if (item.itemClass && item.itemClass !== item.baseType) info.push(<div key="class">{item.itemClass}</div>);
  info.push(...ordered.sort((a,b) => propertyRank(a.kind) - propertyRank(b.kind)).map(o => o.node));
  if (item.radius && !raw.some(r => r.kind === "radius")) info.push(<div key="radius">Radius: {item.radius}</div>);
  if (item.limitedTo != null && !raw.some(r => r.kind === "limited_to")) info.push(<div key="limit">Limited to: {item.limitedTo}</div>);
  if (item.sockets && item.openAugmentSockets != null) info.push(<small key="open">{item.openAugmentSockets} open · {item.socketedRuneCount ?? 0} socketed</small>);
  if (item.waystoneStats?.ambiguousFields?.length) info.push(<small key="conflict">Conflicting Waystone values omitted. Copy again to verify.</small>);

  const requirements: ReactNode[] = [];
  if (req) requirements.push(property(req));
  else if (extras.length) requirements.push(<div key="req">Requires: {extras.join(", ")}</div>);
  const groups: Record<string, ReactNode[]> = { skills: requirements, runes: [], implicit: [], affixes: [] };
  const indices = new Map<number, number>();
  if (filters.mods.some(f => f.sourceModIndex != null)) {
    filters.mods.forEach((f, i) => {
      if (!f.isFracturedTwin && f.sourceModIndex != null) indices.set(f.sourceModIndex, i);
    });
  } else {
    let cursor = 0;
    item.mods.forEach((m, i) => { if (m.statId) indices.set(i, cursor++); });
  }
  const totals = filters.combinedMods ?? [];
  const merges = totals.filter(c => c.family !== "ambiguous_either");
  // Players can switch between a specific attribute and the total in one click.
  const foldingTotals = merges.filter(c => c.family !== "attributes");
  const folded = new Set(foldingTotals.flatMap(c => c.memberModIndices));
  const cross = new Set(foldingTotals.filter(c => !c.isSameStatMerge).flatMap(c => c.memberModIndices));
  let hidden = 0;
  const combined: ReactNode[] = [];
  const mergedAffixes = new Map<number, ReactNode>();
  for (const c of merges) {
    const covered = c.isSameStatMerge && c.memberModIndices.length > 0 && c.memberModIndices.every(i => cross.has(i));
    if (!c.enabled && (crafting || covered)) {
      hidden++;
      if (!showHidden) continue;
    }
    // Repeated rolls of one stat share an editable line at the explicit modifier's position.
    // Named totals such as Total Elemental Resistance stay below More Filters.
    if (c.family === "same_stat_merge") {
      const anchor = c.memberModIndices.find(i => item.mods[i]?.group === "explicit") ?? c.memberModIndices[0];
      const sources = [anchor, ...c.memberModIndices.filter(i => i !== anchor)].map(i => item.mods[i]).filter(Boolean);
      mergedAffixes.set(anchor, total(c, sources));
    } else {
      combined.push(total(c));
    }
  }

  for (const { mod, index, section } of orderedModifiers(item.mods)) {
    const merged = mergedAffixes.get(index);
    if (merged) groups.affixes.push(merged);
    const i = indices.get(index) ?? -1;
    const filter = filters.mods[i];
    const detail = score.get(index);
    const either = totals.find(c => c.id === `ambiguous_either_${index}`);
    const enabled = !!(filter?.enabled || either?.enabled);
    const grant = section === "skills" || item.grantedSkills.includes(mod.text);
    if (grant) {
      if (renderedSkills.has(mod.text)) continue;
      renderedSkills.add(mod.text);
      skills.delete(mod.text);
    }
    if (!enabled && (crafting || folded.has(index))) {
      hidden++;
      if (!showHidden) continue;
    }
    const alternatives = filter?.ambiguousMatches?.length ? filter.ambiguousMatches : mod.ambiguousMatches ?? [];
    const choices = buildDistinguishableAltOptions(alternatives);
    const selected = alternatives.find(a => a.statId === filter?.statId);
    const cap = filter?.valueCapability ?? mod.valueCapability;
    const span = cap === "numeric" || cap === "numericAndOption"
      ? rollSpan(mod.text, selected ? selected.rollTarget : mod.rollTarget) : null;
    const options = filter?.statOptions?.length ? filter.statOptions : mod.statOptions ?? [];
    const scope = filter?.explicitStatId && ["crafted", "fractured", "desecrated"].includes(mod.group);
    const seed = relaxedBoundsForMod(mod.primaryValue, mod.negated, true, 0);
    const toggle = filter?.statId ? () => state.updateModFilter(i, {
      enabled: !enabled,
      ...(!enabled && span && filter.min == null && filter.max == null ? seed : {}),
    }) : alternatives.length > 1 && !choices ? () => state.toggleAmbiguousMatchEither(index, alternatives) : undefined;
    const severity = danger.get(index)?.severity;
    groups[grant ? "skills" : section].push(<Fragment key={index}>
      <Line active={enabled} modifiers={[mod]} label={mod.text} toggle={toggle}
        title={!toggle && !choices ? "No matching Trade filter" : undefined}
        danger={severity === "Deadly" || severity === "Caution" ? severity : undefined}
        hover={{ mod, scoreDetail: detail, autoSelected: detail?.autoSelected }} onHover={onHover}>
        {mod.isBonded && !/^Bonded/i.test(mod.text) && "Bonded: "}
        {enabled && filter?.statId && span ? <>{span.before}
          <InlineRollBox id={`mod:${index}:${filter.statId}:${filter.useExplicitStat}`}
            label={mod.text} league={league} bounds={filter} plus={span.plus}
            placeholder={mod.primaryValue != null ? String(mod.negated ? Math.abs(mod.primaryValue) : mod.primaryValue) : undefined}
            policy={{ domain: mod.negated && !(filter.min !== null && filter.max === null) ? "negated" : "signed", decimalComma }}
            commit={(bounds, delay) => state.updateModFilter(i, bounds, delay)} />
          {span.average && <small> avg</small>}{span.after}</> : mod.text}
        {scope && <button type="button" className="poe-scope font-poe" aria-label="Include all explicit rolls"
          aria-pressed={filter.useExplicitStat} onClick={() => state.updateModFilter(i, { useExplicitStat: !filter.useExplicitStat })}>
          {filter.useExplicitStat ? "Any" : (SCOPE_GROUP_LABELS[mod.group] ?? formatCapitalized(mod.group))}
        </button>}
        {alternatives.length > 1 && !choices && <small> · Match either</small>}
      </Line>
      {choices && filter && <div className="poe-mod-choice"><FlatSelect compact ariaLabel="Choose modifier"
        placeholder="Choose match…" options={choices} value={filter.statId ?? ""}
        onChange={v => {
          const alt = alternatives.find(a => a.statId === v);
          if (!alt) return;
          const defaultAny = Boolean(
            alt.explicitStatId && ["crafted", "fractured", "desecrated"].includes(mod.group),
          );
          state.updateModFilter(i, { statId: v, explicitStatId: alt.explicitStatId ?? null, useExplicitStat: defaultAny,
            valueCapability: alt.valueCapability ?? "presenceOnly", statOptions: alt.options ?? [],
            min: null, max: null, option: null, enabled: true });
        }} /></div>}
      {filter && options.length > 0 && (cap === "optionOnly" || cap === "numericAndOption") &&
        <div className="poe-mod-choice"><FlatSelect compact ariaLabel="Modifier option"
          placeholder="Select…" value={encodeTypedOptVal(filter.option)}
          options={options.map(o => ({ value: encodeTypedOptVal(o.id), label: o.text }))}
          onChange={v => state.updateModFilter(i, { option: decodeTypedOptVal(v), enabled: true })} /></div>}
    </Fragment>);
  }
  skills.forEach(skill => requirements.push(<div key={skill} className="text-[#8888FF]">{skill}</div>));

  function total(c: CombinedModFilter, sources?: ParsedPoe2Item["mods"]) {
    const count = c.mode === "count";
    const direct = c.pseudoStatId || (c.isSameStatMerge && c.singleStatId);
    const modeChoice = !direct && c.statEntries.length > 0;
    const member = sources?.[0] ?? item.mods[c.memberModIndices[0]];
    const merged = c.isSameStatMerge ? rollSpan(c.label, member?.rollTarget) : null;
    const embeddedTotal = c.isSameStatMerge && /\d/.test(c.label);
    const unit = c.family === "ele_res" || c.label === "Total Item Rarity" ? "%" : "";
    const entries = Math.max(1, new Set(c.statEntries.map(s => s.id.trim()).filter(Boolean)).size);
    const update = (patch: Partial<CombinedModFilter>, delay?: number | null) => state.updateCombinedMod(c.id, patch, delay);
    return <Fragment key={c.id}>
      <Line label={c.label} modifiers={sources} color="#D5C4A1"
        active={c.enabled} onHover={onHover} hover={{ combined: c }}
        toggle={() => update({ enabled: !c.enabled, ...(!c.enabled && !count && c.min == null && c.max == null ? { min: c.totalValue } : {}) })}>
        {c.enabled && !count ? <>{merged ? merged.before : c.label + ": "}
          <InlineRollBox id={`total:${c.id}:sum`} label={c.label} bounds={c} league={league}
            plus={merged?.plus} policy={{ domain: "signed", decimalComma }} commit={update} />
          {merged?.average && <small> avg</small>}{merged?.after ?? unit}</>
          : embeddedTotal ? c.label : c.label + ": " + c.totalValue + unit}
        {modeChoice && <button type="button" className="poe-scope font-poe"
          title={count ? "Switch to Sum" : "Switch to approximate Count"}
          onClick={() => update({ mode: count ? "weight" : "count", countMin: Math.min(entries, Math.max(1, c.countMin)) })}>
          {count ? "Count ≈" : state.canUseWeightedSum ? "Sum" : "Sum · Sign in"}
        </button>}
      </Line>
      {c.enabled && count && <div className="poe-count">
        <FlatSelect compact ariaLabel="Match at least" value={String(c.countMin)}
          options={Array.from({ length: entries }, (_, i) => ({ value: String(i+1), label: `Match at least ${i+1}` }))}
          onChange={v => update({ countMin: Number(v) })} />
        each at least <InlineRollBox id={`total:${c.id}:count`} label="Minimum per modifier"
          bounds={{ min: c.perStatMin, max: null }} league={league} minimumOnly
          policy={{ domain: "signed", decimalComma }}
          commit={({ min }, delay) => update({ perStatMin: min }, delay)} />
      </div>}
    </Fragment>;
  }
  for (const line of item.veiledLines ?? []) {
    groups.affixes.push(<div key={line} className="text-[#60C060]">{line}</div>);
  }
  const tier = properties.find(p => p.key === "unid_tier");
  const statuses: ReactNode[] = [<StatusFilters key="status" item={item} filters={filters} tier={tier && property(tier)} />];
  const description = item.descriptions?.map(t => <div key={t} className="text-[#8888FF]">{t}</div>) ?? [];
  const flavor = item.flavourText.map(t => <div key={t} className="text-[#AF6025] italic">{t}</div>);
  const instructions = item.instructions?.map(t => <div key={t} className="italic">{t}</div>) ?? [];
  const blocks = { info, ...groups, description, flavor, instructions, statuses, combined };
  return <div className="poe-tooltip-body poe-item-copy font-poe" onScroll={() => onHover(null)}>
    {Object.entries(blocks).filter(([,lines]) => lines.length).map(([key, lines], i) =>
      <Fragment key={key}>{i > 0 && <PoEItemSeparator item={frame} />}{lines}</Fragment>)}
    {hidden > 0 && <button type="button" className="poe-disclosure" aria-expanded={showHidden} onClick={toggleHidden}>
      {showHidden ? <ChevronsDownUp aria-hidden size={13} /> : <ChevronsUpDown aria-hidden size={13} />}
      {showHidden ? "Hide" : "Show"} {hidden} Hidden {hidden === 1 ? "Mod" : "Mods"}
    </button>}
    {refresh}
  </div>;
}

function encodeTypedOptVal(val: unknown): string {
  if (typeof val === "number" && Number.isFinite(val)) return `n:${val}`;
  if (typeof val === "string") return `s:${val}`;
  return "";
}

function decodeTypedOptVal(key: string): string | number | null {
  if (!key) return null;
  if (key.startsWith("n:")) {
    const n = Number(key.slice(2));
    return Number.isFinite(n) ? n : null;
  }
  if (key.startsWith("s:")) return key.slice(2);
  return key;
}

function buildDistinguishableAltOptions(
  alts: { statId: string; statText: string; group: string; scope?: string | null }[],
): { value: string; label: string }[] | null {
  if (alts.length < 2) return null;
  const labels = alts.map((a) => {
    const parts = [a.statText.replace(/\n/g, " / ")];
    if (a.scope) parts.push(`(${a.scope})`);
    else if (a.group) parts.push(`[${a.group}]`);
    return parts.join(" ");
  });
  if (new Set(labels.map((l) => l.toLowerCase())).size !== labels.length) {
    return null;
  }
  return alts.map((a, idx) => ({ value: a.statId, label: labels[idx] }));
}
