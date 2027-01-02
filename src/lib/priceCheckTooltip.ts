import type { ParsedItemMod, PriceCheckFilterState, PriceCheckTriState, RollTarget } from "@/types/app";

const styles: Record<string, [number, string, string]> = {
  skill: [0, "#8888FF", ""],
  enchant: [1, "#B8DAF1", "En"],
  rune: [2, "#B8DAF1", "R"],
  implicit: [3, "#8888FF", "Im"],
  fractured: [4, "#A29162", "F"],
  explicit: [5, "#8888FF", ""],
  desecrated: [6, "#60C060", "D"],
  crafted: [7, "#B8DAF1", "C"],
  cultivated: [8, "#AD3340", "V"],
  mutated: [9, "#AD3340", "M"],
};

type DisplayMod = Pick<ParsedItemMod, "group" | "text"> & Partial<ParsedItemMod>;
const affixColors = { Prefix: "#E8787C", Suffix: "#7CAFF4" };
export const rollColor = "#C17BE9";

function classifyModifier(mod: DisplayMod) {
  const group = mod.cultivated ? "cultivated" : mod.mutated ? "mutated" : mod.group;
  const [order, baseColor, badge] = styles[group] ?? styles.explicit;
  const affix = mod.affixKind === "Prefix" || mod.affixKind === "Suffix" ? mod.affixKind : null;
  const tag = affix ? affix[0] + (mod.tier ?? "") : mod.isBonded ? "B" : badge;
  return { group, order, baseColor, tag, affix } as const;
}

export function modifierAppearance(mod: DisplayMod) {
  const { group, baseColor, tag, affix } = classifyModifier(mod);
  const color = group === "rune" && !mod.isBonded ? "#B4B4FF" : baseColor;
  const affixColor = affix ? affixColors[affix] : undefined;
  const modLevel = mod.modLevel != null && Number.isInteger(mod.modLevel) && mod.modLevel > 0
    ? mod.modLevel : null;
  // The parser scores fixed ranges as 100%, but they have no variable roll to show.
  const fixed = mod.rollRanges?.length && mod.rollRanges.every(r => r.min === r.max);
  const pct = mod.rollPercentile;
  const rollPercent = !fixed && typeof pct === "number" && Number.isFinite(pct) && pct >= 0 ? Math.round(pct) : null;
  return { group, color, tag, affix, affixColor, modLevel, rollPercent };
}

export function orderedModifiers<T extends DisplayMod>(mods: T[]) {
  return mods.map((mod, index) => {
    const { order, baseColor, tag } = classifyModifier(mod);
    const color = mod.group === "rune" && mod.isBonded ? "#C7C0A5" : baseColor;
    const section =
      mod.group === "implicit"
        ? "implicit"
        : order === 0
          ? "skills"
          : order < 3
            ? "runes"
            : order === 3
              ? "implicit"
              : "affixes";
    return { mod, index, color, tag, order, section };
  }).sort((a, b) => a.order - b.order);
}

// The matcher counts literal numeric tokens too. Never infer an editable span from digits alone.
export function rollSpan(text: string, target?: RollTarget | null) {
  if (!target) return null;
  const tokens = [...text.matchAll(/[+−-]?\d+(?:[.,]\d+)?/g)];
  const first = tokens[target.firstToken], last = tokens[target.lastToken];
  if (!first || !last || last.index < first.index) return null;
  return {
    before: text.slice(0, first.index),
    plus: first[0].startsWith("+"),
    after: text.slice(last.index + last[0].length),
    average: target.kind === "midpoint",
  };
}

export const propertyKinds: Record<string, string> = {
  ilvl: "item_level", ar: "armour", ev: "evasion", es: "energy_shield", crit: "crit_chance",
  aps: "attacks_per_second", gem_level: "level", gem_sockets: "sockets", waystone_iir: "waystone_item_rarity",
  waystone_pack: "waystone_pack_size", waystone_monster_eff: "waystone_monster_effectiveness",
  waystone_drop: "waystone_drop_chance",
};
const propertyOrder = [
  "level", "quality", "physical_damage", "pdps", "elemental_damage", "fire_damage",
  "cold_damage", "lightning_damage", "chaos_damage", "edps", "dps", "crit_chance",
  "attacks_per_second", "reload_time", "armour", "evasion", "energy_shield", "ward", "block",
  "spirit", "sockets", "item_level", "waystone_tier", "waystone_revives", "waystone_item_rarity",
  "waystone_pack_size", "waystone_monster_rarity", "waystone_monster_effectiveness", "waystone_drop_chance",
];

export function propertyRank(kind: string) {
  const rank = propertyOrder.indexOf(kind);
  return rank === -1 ? propertyOrder.length : rank;
}

export const damageColors: Record<string, string> = {
  fire_damage: "#960000", cold_damage: "#366492", lightning_damage: "#FFD700", chaos_damage: "#D02090",
};

export const statusNames = {
  corrupted: "Corrupted", twiceCorrupted: "Twice Corrupted", sanctified: "Sanctified",
  mirrored: "Mirrored", identified: "Identified", fractured: "Fractured Item",
};
export type Status = keyof typeof statusNames;
export function statusPatch(filters: PriceCheckFilterState, key: Status, value: PriceCheckTriState) {
  const patch: Partial<PriceCheckFilterState> = { [key]: value };
  if (key === "twiceCorrupted" && value === "yes") patch.corrupted = "yes";
  if (key === "corrupted" && value !== "yes" && filters.twiceCorrupted === "yes") patch.twiceCorrupted = "any";
  return patch;
}

export function clampPopupWidth(width: number, viewport: number) {
  return Math.min(Math.max(1, viewport - 24), Math.min(520, Math.max(460, Math.round(width))));
}
