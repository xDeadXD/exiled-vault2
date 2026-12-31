import rules from "../../../data/build_advisor_rules.json";
import { parseFullPoe2ClipboardText } from "@/lib/clipboardParser";
import {
  allLocaleProfiles,
  detectClipboardLocale,
} from "@/lib/clipboardLocales";
import type { Gear } from "@/types/buildAdvisor";
import type { RichItemMetadata } from "@/types/app";

function apply(g: Gear, text: string) {
  const s = text.trim().toLowerCase();
  const conversion =
    /^gain deflection rating equal to (\d{1,3})% of (evasion rating|armour)$/.exec(
      s,
    );
  if (conversion) {
    const key =
      conversion[2] === "armour"
        ? "Armour to Deflection"
        : "Evasion to Deflection";
    g.raw[key] = (g.raw[key] ?? 0) + Number(conversion[1]);
    return;
  }
  const sensitive =
    /resist|strength|dexterity|intelligence|attribute|spirit|reserve|maximum life|deflect|chance to evade|bonded:|grants skill/.test(
      s,
    );
  const match = /^([+-]?\d+(?:\.\d+)?)(%?) (to|increased|reduced) (.+)$/.exec(
    s,
  );
  if (!match) {
    g.uncertain ||= sensitive;
    return;
  }
  const v = Number(match[1]) * (match[3] === "reduced" ? -1 : 1);
  if (Math.abs(v) > 1e6) {
    g.uncertain = true;
    return;
  }
  const add = (k: string) => (g.raw[k] = (g.raw[k] ?? 0) + v);
  let target = match[4];
  const levels = /^levels? of (.*(?:skills|skill gems))$/.exec(target);
  if (levels) {
    if (
      new TextEncoder().encode(levels[1]).length > 96 ||
      Object.keys(g.raw).length >= 64
    ) {
      g.uncertain = true;
      return;
    }
    add("Levels: " + levels[1]);
    return;
  }
  if (match[2] === "%" && match[3] !== "to") {
    const global = ["Ring", "Amulet", "Belt", "Quiver"].includes(g.kind);
    if (target === "global armour" || (global && target === "armour")) {
      add("Global Armour");
      return;
    }
    if (
      target === "global evasion rating" ||
      (global && target === "evasion rating")
    ) {
      add("Global Evasion");
      return;
    }
  }
  const maximum =
    target.startsWith("maximum ") && target.includes("resistance");
  if (maximum) target = target.slice(8);
  let matched = false;
  for (let part of target.split(" and ")) {
    if (target.includes("resistance") && !part.includes("resistance"))
      part += " resistance";
    if (target.includes(" and ") && part.endsWith(" resistances"))
      part = part.slice(0, -1);
    if (!Object.hasOwn(rules.targets, part)) continue;
    for (const key of rules.targets[part as keyof typeof rules.targets]) {
      const spell = [
        "Spell Damage",
        "Elemental Damage",
        "Cast Speed",
        "Spell Crit",
      ].includes(key);
      if (
        (key.endsWith("Resist") || spell) !== (match[2] === "%") ||
        spell === (match[3] === "to")
      ) {
        g.uncertain ||= sensitive;
        continue;
      }
      matched = true;
      if (
        ["Armour", "Evasion", "EnergyShield", "Ward", "Spirit"].includes(key) &&
        key in g.q20
      )
        continue;
      add(key + (maximum ? "Max" : ""));
    }
  }
  g.uncertain ||= sensitive && !matched;
}
export function facts(raw: string, slot?: string): Gear {
  const bad = "Paste one identified piece of equipment copied from the game.";
  if (raw.length > 65536 || raw.includes("\0")) throw Error(bad);
  const p = parseFullPoe2ClipboardText(raw, null, slot ? "en" : undefined);
  if (!p || (!slot && (p.unidentified || p.unrevealed))) throw Error(bad);
  const tc = p.tradeCategory ?? "";
  let kind =
    rules.slots[tc as keyof typeof rules.slots] ??
    (tc.startsWith("weapon.")
      ? tc.slice(7)
      : tc === "flask.charm"
        ? "Charm"
        : tc.startsWith("flask")
          ? "Flask"
          : "");
  if (Object.hasOwn(rules.weapons, p.baseType))
    kind = String(rules.weapons[p.baseType as keyof typeof rules.weapons][0]);
  if (!kind && p.baseType.endsWith(" Shortsword")) kind = "onesword";
  if (slot && !slot.startsWith("Weapon")) kind = slot.replace(/ \d+$/, "");
  if (!kind && !slot) throw Error(bad);
  const g: Gear = {
    name: p.name || p.baseType,
    kind: kind || "unknown",
    active: false,
    raw: {},
    q20: {},
    requirements: {},
    uncertain: !!p.unidentified,
  };
  const d = p.defenseStats,
    w = p.weaponStats;
  if (d) {
    for (const [k, v, q] of [
      ["Armour", d.armour, d.armourQ20],
      ["Evasion", d.evasion, d.evasionQ20],
      ["EnergyShield", d.energyShield, d.energyShieldQ20],
      ["Ward", d.runicWard, d.runicWardQ20],
      ["Spirit", d.spirit, d.spirit],
      ["Block", d.blockChance, d.blockChance],
    ] as const) {
      if (v != null) {
        g.raw[k] = v;
        g.q20[k] = q ?? v;
      }
    }
  }
  if (w) {
    const lines = raw.split(/\r?\n/);
    if (
      w.attacksPerSecond > 0 &&
      w.totalDps > 0 &&
      allLocaleProfiles().some((p) =>
        p.clipboard.attacksPerSecondLabels.some((k) =>
          lines.some((l) => l.startsWith(k)),
        ),
      )
    ) {
      Object.assign(g.raw, {
        pDPS: w.physicalDps,
        eDPS: w.elementalDps,
        cDPS: w.chaosDps,
        "Weapon DPS": w.totalDps,
        APS: w.attacksPerSecond,
      });
      Object.assign(g.q20, {
        pDPS: w.physicalDpsQ20 ?? w.physicalDps,
        "Weapon DPS": w.totalDpsQ20 ?? w.totalDps,
      });
    }
    if (w.critChance != null) g.raw["Crit Chance"] = w.critChance;
    if (w.reloadTime != null) g.raw.Reload = w.reloadTime;
  }
  if (p.sockets != null) g.raw.Sockets = p.sockets;
  for (const req of p.requirements) {
    for (const m of req.matchAll(
      /\b(str(?:ength)?|int(?:elligence)?|dex(?:terity)?|level):?\s*(\d+)|(\d+)\s*(str|dex|int)\b/gi,
    )) {
      const k = (m[1] ?? m[4]).slice(0, 3).toLowerCase();
      g.requirements[k === "lev" ? "Level" : k[0].toUpperCase() + k.slice(1)] =
        Number(m[2] ?? m[3]);
    }
  }
  if (p.requiresLevel != null) g.requirements.Level = p.requiresLevel;
  for (const mod of p.mods) apply(g, mod.text);
  const charm = /^Charm Slots: (\d+)/m.exec(raw);
  if (charm) g.raw["Charm Slots"] = Number(charm[1]);
  const locale = detectClipboardLocale(raw, "auto");
  if (
    !slot &&
    locale.kind === "resolved" &&
    locale.locale !== "en" &&
    p.mods.length
  )
    g.uncertain = true;
  return g;
}
export function listing(json: string, twice: boolean) {
  const m: RichItemMetadata = JSON.parse(json);
  if (
    !m.baseType ||
    m.tooltipState?.unrevealed ||
    m.properties.some((v) => /^unidentified/i.test(v))
  )
    throw Error("Incomplete equipment");
  const props = [...m.properties];
  if (m.quality != null && !props.some((s) => s.startsWith("Quality:")))
    props.push("Quality: +" + m.quality + "%");
  const head = [
    "Rarity: " + m.rarity,
    ...(/^(rare|unique)$/i.test(m.rarity) ? [m.name || m.baseType] : []),
    m.baseType,
  ];
  if (m.itemClass) head.unshift("Item Class: " + m.itemClass);
  const sections = [head.join("\n")];
  for (const [lines, tag] of [
    [props, ""],
    [m.requirements, ""],
    [m.enchantMods, "enchant"],
    [m.runeMods, "rune"],
    [m.implicitMods, "implicit"],
    [m.fracturedMods, "fractured"],
    [m.explicitMods, ""],
    [m.craftedMods, "crafted"],
    [m.desecratedMods, "desecrated"],
  ] as const) {
    if (lines?.length)
      sections.push(
        lines.map((l) => l + (tag ? " (" + tag + ")" : "")).join("\n"),
      );
  }
  if (twice || m.corrupted) sections.push("Corrupted");
  return facts(sections.join("\n--------\n"));
}
// Match the native export adapter, never add local affixes to displayed damage.
function reconstruct(
  name: string,
  lines: string[],
  props: string[],
  mods: string[],
) {
  const id = lines.find((l) => l.startsWith("Base Type Id: "))?.slice(14);
  const key = id && Object.hasOwn(rules.weapons, id) ? id : name;
  if (
    !Object.hasOwn(rules.weapons, key) ||
    props.some(
      (l) => l.includes(" Damage:") || l.startsWith("Attacks per Second:"),
    )
  )
    return;
  const [kind, base] = rules.weapons[key as keyof typeof rules.weapons] as [
    string,
    number[],
  ];
  const q = Number(
    lines
      .find((l) => l.startsWith("Quality: "))
      ?.slice(9)
      .replace(/[+%]/g, ""),
  );
  if (!(q >= 0 && q <= 100)) return;
  const values = [...base, ...Array(13 - base.length).fill(0)] as number[];
  const inc = [0, 0, 0, 0, 0],
    indexes = [0, 4, 6, 8, 10],
    types = ["Physical", "Fire", "Cold", "Lightning", "Chaos"];
  let speed = 0,
    crit = 0,
    critFlat = 0,
    reload = 0;
  for (const raw of mods) {
    const l = raw.split(" (")[0].trim();
    const flat =
      /^Adds (\d+) to (\d+) (Physical|Fire|Cold|Lightning|Chaos) Damage$/.exec(
        l,
      );
    const m = /^([+-]?\d+(?:\.\d+)?)% (increased|reduced|to) (.+)$/.exec(l);
    if (flat) {
      if (+flat[1] > 4294967295 || +flat[2] > 4294967295) return;
      const j = indexes[types.indexOf(flat[3])];
      values[j] += +flat[1];
      values[j + 1] += +flat[2];
    } else if (m) {
      const n = +m[1] * (m[2] === "reduced" ? -1 : 1);
      if (Math.abs(n) > 10000) return;
      switch (m[3]) {
        case "Attack Speed":
          speed += n;
          break;
        case "Reload Speed":
          reload += n;
          break;
        case "Critical Hit Chance":
        case "Critical Strike Chance":
          if (m[2] === "to") critFlat += n;
          else crit += n;
          break;
        case "Physical Damage":
          inc[0] += n;
          break;
        case "Elemental Damage":
          for (let i = 1; i < 4; i++) inc[i] += n;
          break;
        case "Fire Damage":
          inc[1] += n;
          break;
        case "Cold Damage":
          inc[2] += n;
          break;
        case "Lightning Damage":
          inc[3] += n;
          break;
      }
    } else if (
      /per Quality|instead of Physical Damage|No Physical Damage|Deals no Physical Damage/.test(
        l,
      )
    )
      return;
  }
  const aps = values[2] * (1 + speed / 100);
  if (aps <= 0 || (values[12] > 0 && reload + speed <= -100)) return;
  const elemental: string[] = [];
  for (let i = 0; i < 5; i++) {
    const j = indexes[i],
      f = (1 + inc[i] / 100) * (i === 0 ? 1 + q / 100 : 1);
    const lo = Math.round(values[j] * f),
      hi = Math.round(values[j + 1] * f);
    if (hi <= 0) continue;
    if (i === 0 || i === 4) props.push(types[i] + " Damage: " + lo + "-" + hi);
    else elemental.push(lo + "-" + hi);
  }
  if (elemental.length) props.push("Elemental Damage: " + elemental.join(", "));
  const round = (n: number) => (Math.round(n * 100) / 100).toFixed(2);
  props.push("Attacks per Second: " + round(aps));
  if (!props.some((l) => l.startsWith("Critical ")))
    props.push(
      "Critical Hit Chance: " +
        round((values[3] + critFlat) * (1 + crit / 100)) +
        "%",
    );
  if (values[12] > 0 && !props.some((l) => l.startsWith("Reload Time:")))
    props.push(
      "Reload Time: " + round(values[12] / (1 + (reload + speed) / 100)),
    );
  return kind;
}

export function exported(raw: string, slot: string) {
  const lines = raw
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const n = /^Rarity: (rare|unique|relic)$/i.test(lines[0]) ? 3 : 2;
  const head = lines.slice(0, n);
  if (!slot.startsWith("Weapon"))
    head.unshift(
      "Item Class: " +
        slot
          .replace(/^Ring \d+$/, "Rings")
          .replace(/^Charm \d+$/, "Charms")
          .replace(/^Flask \d+$/, "Flasks"),
    );
  const props: string[] = [],
    req: string[] = [],
    mods: string[] = [],
    states: string[] = [];
  let missingProperty = false;
  let uncertain = false,
    implicit = 0,
    variant = "";
  for (const line of lines.slice(n)) {
    const [k, v] = line.split(": ");
    if (
      /^(Item Level|Armour|Evasion Rating|Energy Shield|Runic Ward|Spirit|Charm Slots|Physical Damage|Elemental Damage|Fire Damage|Cold Damage|Lightning Damage|Chaos Damage|Attacks per Second|Critical Hit Chance|Critical Strike Chance|Sockets|Reload Time)$/.test(
        k,
      )
    )
      props.push(line);
    else if (k === "Evasion") props.push("Evasion Rating: " + v);
    else if (k === "Quality")
      props.push("Quality: +" + v.replace(/[+%]/g, "") + "%");
    else if (k === "LevelReq") req.push("Level: " + v);
    else if (k === "Variant") variant = v;
    else if (k === "Implicits") implicit = Number(v);
    else if (
      /^(Unique ID|Crafted|Prefix|Suffix|Rune|Source|Base Type Id|League|Variant Alt|Version|Selected Variant|Base Variant)$/.test(
        k,
      )
    )
      continue;
    else if (/^(CatalystQuality|Catalyst|QualityType)$/.test(k))
      uncertain = missingProperty = true;
    else if (/^(Corrupted|Mirrored|Twice Corrupted|Unidentified)$/.test(line))
      states.push(line);
    else {
      let suffix = implicit-- > 0 ? " (implicit)" : "";
      let rolls: number[] = [],
        skip = false,
        index = 0,
        missing = false;
      const text = line
        .replace(/\{([^{}]+)\}/g, (_, tag: string) => {
          if (tag.startsWith("range:"))
            rolls = tag.slice(6).split(",").map(Number);
          if (tag.startsWith("variant:")) {
            skip = !tag.slice(8).split(",").includes(variant);
            uncertain ||= !variant;
          }
          if (tag === "rune") suffix = " (rune)";
          return "";
        })
        .replace(/\((-?\d+)-(-?\d+)\)/g, (_, lo, hi) => {
          const r = rolls[rolls.length === 1 ? 0 : index++];
          if (!(r >= 0 && r <= 1)) missing = true;
          return String(Math.floor(+lo + r * (hi - lo) + 0.5));
        });
      if (skip) continue;
      missingProperty ||= missing && !text.includes("Bonded:");
      if (missing || text.includes("Bonded:")) {
        uncertain = true;
        continue;
      }
      mods.push(text + suffix);
    }
  }
  const rebuilt =
    slot.startsWith("Weapon") &&
    !missingProperty &&
    !states.includes("Unidentified")
      ? reconstruct(lines[n - 1], lines.slice(n), props, mods)
      : undefined;
  const g = facts(
    [head, props, req, mods, states]
      .filter((a) => a.length)
      .map((a) => a.join("\n"))
      .join("\n--------\n"),
    slot,
  );
  if (rebuilt) {
    g.kind = rebuilt;
    g.reconstructed = true;
  }
  g.uncertain ||= uncertain;
  return g;
}
