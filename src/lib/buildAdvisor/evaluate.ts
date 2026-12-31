import rules from "../../../data/build_advisor_rules.json";
import { projectAvoidance } from "./avoidance";
import type {
  Gear,
  Slots,
  Values,
  Detail,
  Comparison,
} from "@/types/buildAdvisor";

const one = (k: string) => rules.one.includes(k);
const two = (k: string) => rules.two.includes(k);
const off = (k: string) =>
  ["Shield", "Buckler", "Focus", "Quiver", "sceptre"].includes(k);
export function slots(k: string): string[] {
  if (k === "Ring") return ["Ring 1", "Ring 2"];
  if (k === "Flask" || k === "Charm")
    return Array.from(
      { length: k === "Flask" ? 2 : 6 },
      (_, i) => k + " " + (i + 1),
    );
  if (["wand", "spear", "trap"].includes(k) || two(k)) return ["Weapon 1"];
  if (one(k)) return ["Weapon 1", "Weapon 2"];
  if (off(k)) return ["Weapon 2"];
  return Object.values(rules.slots).includes(k) ? [k] : [];
}
export function legal(current: Slots, slot: string, k: string) {
  if (!slots(k).includes(slot)) return false;
  if (!slot.startsWith("Weapon")) return true;
  const hand = (s: string) => (slot === s ? k : (current[s]?.kind ?? ""));
  const a = hand("Weapon 1"),
    b = hand("Weapon 2");
  if (a === "bow") return !b || b === "Quiver";
  if (two(a)) return !b;
  if (a && !one(a)) return false;
  return (
    !b ||
    (b !== "Quiver" &&
      (off(b) ||
        (one(b) &&
          !["spear", "wand"].includes(b) &&
          !["wand", "sceptre", ""].includes(a))))
  );
}
export function tier(g: number, warn: boolean) {
  const n = (Math.sign(g) * Math.round(Math.abs(g) * 1e6)) / 1e6;
  return warn && n >= 0.5
    ? "Sidegrade"
    : String(
        rules.tiers.find(([limit]) => n >= Number(limit))?.[1] ?? "Downgrade",
      );
}
const value = (g: Gear, k: string, actual: boolean) =>
  (actual ? undefined : g.q20[k]) ?? g.raw[k] ?? 0;
const globalKey = (k: string) =>
  k === "Armour" || k === "Evasion" ? "Global " + k : undefined;
function sums(gear: Slots, actual: boolean) {
  const out: Values = {};
  for (const [slot, g] of Object.entries(gear)) {
    if (/^(Charm|Flask|Ring 3)/.test(slot)) continue;
    for (const k of Object.keys(g.raw))
      out[k] = (out[k] ?? 0) + value(g, k, actual);
  }
  return out;
}
const channels = [
  ["pDPS", "PhysicalDPS"],
  ["eDPS", "ElementalDPS"],
  ["cDPS", "ChaosDPS"],
];
function hasChannels(s: Values) {
  const total = channels.reduce((t, [, k]) => t + s[k], 0);
  return (
    s.TotalDPS > 0 &&
    Math.abs(s.TotalDPS - total) <= s.TotalDPS * 0.01 &&
    channels.every(([, k]) => s[k] >= 0)
  );
}
function ratio(s: Values, a: Values, b: Values) {
  if (hasChannels(s)) {
    const total = channels.reduce((t, [, k]) => t + s[k], 0);
    let r = 0;
    for (const [k, p] of channels) {
      if (!a[k]) {
        if (s[p] > 0 || b[k] > 0) return null;
      } else r += ((s[p] / total) * (b[k] ?? 0)) / a[k];
    }
    return r;
  }
  return a["Weapon DPS"] > 0 ? (b["Weapon DPS"] ?? 0) / a["Weapon DPS"] : null;
}
function profile(d: Detail) {
  return Object.hasOwn(rules.skills, d.base.skill)
    ? rules.skills[d.base.skill as keyof typeof rules.skills]
    : undefined;
}
function levelFactors(
  d: Detail,
  old: Gear,
  item: Gear,
  base: Values,
  current: Values,
  c: Comparison,
  row: (k: string, a: number, b: number) => unknown,
) {
  const skill = profile(d);
  const changed = [...Object.keys(old.raw), ...Object.keys(item.raw)].some(
    (k) => k.startsWith("Levels:") && (old.raw[k] ?? 0) !== (item.raw[k] ?? 0),
  );
  if (!skill) return changed ? undefined : [1, 1];
  if (
    changed &&
    (skill.kind === "spell") !==
      ((d.preferences.offence || d.base.inferredOffence) === "spell")
  )
    return;
  const levels = (v: Values) =>
    Object.entries(v).reduce((sum, [k, n]) => {
      if (!k.startsWith("Levels: ")) return sum;
      const tag = k
        .slice(8)
        .replace(/^all /, "")
        .replace(/ (skills|skill gems)$/, "");
      return (
        sum +
        (["skills", "skill gems", skill.kind, ...skill.tags].includes(tag)
          ? n
          : 0)
      );
    }, 0);
  const original = levels(base),
    before = levels(current),
    after = before + levels(item.raw) - levels(old.raw);
  if (before === original && after === original) return [1, 1];
  const level = d.base.skillLevel;
  if (!level) return;
  const at = (plus: number) => skill.levels[level + plus - 1];
  if (!(at(original) > 0 && at(before) > 0 && at(after) > 0)) return;
  row("Skill Level", level + before, level + after);
  c.assumptions?.push(
    "Uses the selected skill’s base damage at each gem level.",
  );
  return [at(before) / at(original), at(after) / at(original)];
}
function offence(
  d: Detail,
  old: Gear,
  item: Gear,
  actual: boolean,
  base: Values,
  current: Values,
  c: Comparison,
  row: (k: string, a: number, b: number) => unknown,
  warn: (msg: string) => void,
) {
  const mode = d.preferences.offence || d.base.inferredOffence;
  const s = d.base.stats,
    hit = s.TotalDPS ?? s.AverageDamage * s.Speed;
  if (
    d.base.conflict ||
    !(hit > 0) ||
    old.kind === "unknown" ||
    mode === "off" ||
    (old.kind !== item.kind &&
      (!one(old.kind) || !one(item.kind)) &&
      mode !== "spell")
  )
    return;
  const total = Math.max(
    hit,
    s.CombinedDPS ?? 0,
    d.base.singleSkill ? (s.FullDPS ?? 0) : 0,
  );
  let a = 1,
    b = 1;
  const lev = levelFactors(d, old, item, base, current, c, row);
  if (!lev) return;
  const [la, lz] = lev;
  if (
    (mode === "attack" || mode === "alternating") &&
    !one(item.kind) &&
    !two(item.kind) &&
    la !== lz
  ) {
    const anchor = base["Weapon DPS"] ? base : sums(d.current, true);
    a = b = ratio(s, anchor, current) ?? 1;
  } else if (mode === "attack" || mode === "alternating") {
    const skill = profile(d);
    if (
      skill?.kind === "attack" &&
      skill.weapons.length &&
      !skill.weapons.includes(item.kind)
    )
      return;
    if (
      !old.raw["Weapon DPS"] ||
      !item.raw["Weapon DPS"] ||
      old.raw.Reload !== item.raw.Reload
    )
      return;
    const second = d.current["Weapon 2"];
    if (
      second &&
      one(second.kind) &&
      !off(second.kind) &&
      (mode !== "alternating" || !second.raw["Weapon DPS"])
    )
      return;
    if (mode === "alternating" && !d.current["Weapon 1"]?.raw["Weapon DPS"])
      return;
    const next = { ...current };
    for (const k of ["pDPS", "eDPS", "cDPS", "Weapon DPS"])
      next[k] =
        (current[k] ?? 0) + value(item, k, actual) - value(old, k, actual);
    const anchor = base["Weapon DPS"] ? base : sums(d.current, true);
    const r = ratio(s, anchor, current),
      q = ratio(s, anchor, next);
    if (r === null || q === null) return;
    if (old.reconstructed)
      c.assumptions?.push(
        "Equipped damage uses the weapon base and local modifiers.",
      );
    a = r;
    b = q;
    const chance = s.CritChance,
      mult = s.CritMultiplier,
      prev = old.raw["Crit Chance"],
      nextCrit = item.raw["Crit Chance"];
    if (
      mode === "attack" &&
      chance > 0 &&
      chance < 100 &&
      mult > 1 &&
      prev > 0 &&
      nextCrit > 0 &&
      prev !== nextCrit
    ) {
      const expected = (v: number) => 1 + (Math.min(100, v) / 100) * (mult - 1);
      b *= expected((chance * nextCrit) / prev) / expected(chance);
    }
  } else if (mode === "spell") {
    let partial = ["Spell Crit", "Elemental Damage"].some(
      (k) => (old.raw[k] ?? 0) !== (item.raw[k] ?? 0),
    );
    let changed = la !== lz;
    for (const [k, p] of [
      ["Spell Damage", "SpellDamageInc"],
      ["Cast Speed", "CastSpeedInc"],
    ]) {
      const net = (item.raw[k] ?? 0) - (old.raw[k] ?? 0),
        drift = (current[k] ?? 0) - (base[k] ?? 0);
      if (!net && !drift) continue;
      if (s[p] == null) {
        partial = true;
        continue;
      }
      const pool = 100 + s[p];
      if (!(pool > 0) || pool + drift + net <= 0) return;
      changed = true;
      a *= (pool + drift) / pool;
      b *= (pool + drift + net) / pool;
    }
    if (!changed) return;
    if (partial) warn("Partial DPS · some spell bonuses are unknown");
  } else return;
  const source = hit * a * la,
    target = hit * b * lz;
  return [total - hit + source, total - hit + target, source, target];
}

function projectMaxHits(
  s: Values,
  c: Comparison,
  row: (k: string, a: number, b: number) => unknown,
) {
  const life = s.LifeRecoverable ?? s.LifeUnreserved ?? s.Life,
    es = s.EnergyShield ?? 0,
    basePool = life + es;
  if (!(basePool > 0)) return;
  const pair = (metric: string, initial: number) => {
    const r = c.rows.find((r) => r.total && r.metric === metric);
    return r ? [r.before, r.after] : [initial, initial];
  };
  const shields = pair("EnergyShield", es);
  const pool = pair("Life", s.Life ?? 0).map(
    (v, i) => life + (v - (s.Life ?? 0)) + shields[i],
  );
  if (pool.some((v) => v <= 0)) return;
  const result: [string, number[]][] = [];
  if (s.PhysicalMaximumHitTaken > 0) {
    const armour = s.Armour ?? 0,
      armours = pair("Armour", armour);
    const phys = (p: number, a: number) =>
      Math.min((p + Math.sqrt(p * p + 0.4 * p * Math.max(a, 0))) * 0.5, p * 10);
    const anchor = phys(basePool, armour);
    result.push([
      "Physical Max Hit",
      pool.map(
        (v, i) => s.PhysicalMaximumHitTaken * (phys(v, armours[i]) / anchor),
      ),
    ]);
  }
  const elements: [string, number[]][] = [];
  for (const name of ["Fire", "Cold", "Lightning"]) {
    const start = s[name + "MaximumHitTaken"] ?? s.ElementalMaximumHitTaken,
      k = name + "Resist",
      resist = s[k];
    if (
      !(start > 0) ||
      resist == null ||
      c.warnings.some((w) => w.includes(name + " resistance may"))
    )
      continue;
    const resists = pair(k, resist);
    if (resist >= 100 || resists.some((v) => v >= 100)) continue;
    elements.push([
      name + " Max Hit",
      pool.map(
        (v, i) =>
          start * (v / basePool) * ((100 - resist) / (100 - resists[i])),
      ),
    ]);
  }
  if (elements.length === 3) {
    const minimum = [0, 1].map((i) =>
      Math.min(...elements.map(([, p]) => p[i])),
    );
    result.push(["Elemental Max Hit", minimum]);
    if (elements.every(([, p]) => p[0] === minimum[0] && p[1] === minimum[1]))
      elements.length = 0;
  }
  result.push(...elements);
  if (result.length)
    c.assumptions?.push(
      "Max hit uses your imported limits, Life, ES, armour and resistances. Other mitigation stays fixed. Elemental shows the weakest element.",
    );
  for (const [metric, [before, after]] of result) row(metric, before, after);
}

export function evaluate(d: Detail, item: Gear, actual: boolean): Comparison[] {
  if (["Charm", "Flask"].includes(item.kind)) return [];
  const s = d.base.stats,
    base = sums(d.base.gear, true),
    raw = sums(d.current, true),
    current = actual ? raw : sums(d.current, false);
  const drift = (k: string) => (raw[k] ?? 0) - (base[k] ?? 0);
  let best = 0,
    primary = "Life";
  for (const k of ["EnergyShield", "Armour", "Evasion", "Ward"]) {
    const share = Math.min(1, base[k] / s[k]);
    if (s[k] > 0 && share > best) {
      best = share;
      primary = k;
    }
  }
  if (Object.hasOwn(rules.guards, d.preferences.primary))
    primary = d.preferences.primary;
  const results = slots(item.kind).map((slot) => {
    const old: Gear = d.current[slot] ?? {
      name: "",
      kind: "",
      raw: {},
      q20: {},
      requirements: {},
      active: false,
      uncertain: false,
    };
    const c: Comparison = {
      slot,
      actual,
      equipped: old.name,
      skill: d.base.skill,
      assumptions: [],
      legal: legal(d.current, slot, item.kind),
      rows: [],
      warnings: [],
      gain: null,
      metric: null,
      tier: null,
    };
    let severe = 0,
      uncertain = 0;
    const warn = (message: string, hard = false) => {
      c.warnings.push(message);
      if (hard) severe++;
      else uncertain++;
    };
    const net = (k: string) => (item.raw[k] ?? 0) - (old.raw[k] ?? 0);
    const row = (
      metric: string,
      before: number,
      after: number,
      total = true,
    ) => {
      if (!Number.isFinite(before) || !Number.isFinite(after)) return null;
      const percent = before > 0 ? (100 * (after - before)) / before : null;
      c.rows.push({
        metric,
        before,
        after,
        total,
        percent,
        delta: after - before,
      });
      return percent;
    };
    for (const k of new Set([
      ...rules.metrics,
      ...[
        ...Object.keys(old.raw).sort(),
        ...Object.keys(item.raw).sort(),
      ].filter((k) => k.startsWith("Levels:") || k.endsWith("ResistMax")),
    ])) {
      if (!(k in old.raw || k in item.raw)) continue;
      if (
        [
          "pDPS",
          "eDPS",
          "cDPS",
          "Weapon DPS",
          "APS",
          "Crit Chance",
          "Reload",
        ].includes(k) &&
        (!(k in old.raw) || !(k in item.raw))
      )
        continue;
      row(k, value(old, k, actual), value(item, k, actual), false);
    }
    if (!c.legal) {
      warn("Check weapon setup and offhand", true);
      return { c, severe, uncertain };
    }
    if (
      old.uncertain ||
      item.uncertain ||
      d.base.conflict ||
      Object.entries(d.current).some(
        ([k, g]) => k === "Ring 3" || (g.active && /^(Charm|Flask)/.test(k)),
      )
    )
      warn("Check conditional bonuses");
    for (const name of ["Fire", "Cold", "Lightning", "Chaos"]) {
      const k = name + "Resist",
        m = k + "Max",
        display = s[k],
        change = net(k),
        extra = net(m);
      if (display == null) {
        if (change < 0 || extra < 0) warn("Check " + name + " resistance");
        continue;
      }
      const over = s[k + "OverCap"],
        cap = (s[m] ?? (over > 0 ? display : 75)) + drift(m);
      const uncapped =
        s[k + "Total"] ??
        (over >= 0 ? display + over : display < cap ? display : null);
      if (uncapped === null) {
        if (change < 0 || extra < 0 || drift(k) < 0)
          warn(name + " resistance may fall below cap");
        continue;
      }
      const a = Math.min(uncapped + drift(k), cap),
        b = Math.min(uncapped + drift(k) + change, cap + extra);
      row(k, a, b);
      if (extra < 0 || (b < a && b < cap + extra))
        warn(name + " resistance drops", true);
    }
    for (const k of ["Str", "Dex", "Int"]) {
      const req = item.requirements[k] ?? 0;
      if (s[k] == null) {
        if (req > 0 || net(k) < 0) warn("Check " + k);
        continue;
      }
      const a = s[k] + drift(k),
        after = a + net(k);
      row(k, a, after);
      const lost = Object.entries(d.current).some(([name, g]) => {
        const required = (g.requirements[k] ?? 0) + (g.raw[k] ?? 0);
        return name !== slot && required > Math.min(a, after) && required <= a;
      });
      if ((req > 0 && a - (old.raw[k] ?? 0) < req) || lost)
        warn("Needs more " + k, true);
      else if (after < a && (s["Req" + k] == null || after < s["Req" + k]))
        warn("Check " + k + " requirements");
    }
    if (item.requirements.Level > (d.base.level ?? 0))
      warn("Check level requirement", d.base.level != null);
    if (net("Spirit") < 0) {
      if (s.SpiritUnreserved == null) warn("Check Spirit reservation");
      else {
        const free = s.SpiritUnreserved + drift("Spirit");
        row("Free Spirit", free, free + net("Spirit"));
        if (free + net("Spirit") < 0) warn("Not enough Spirit", true);
      }
    }
    if (net("Charm Slots") < 0) warn("Check charm slots");
    const affects = (k: string) => {
      const key = globalKey(k);
      return (
        k in old.raw ||
        k in item.raw ||
        (key !== undefined && (key in old.raw || key in item.raw))
      );
    };
    const selected =
      !d.preferences.primary && !affects(primary)
        ? ((["EnergyShield", "Armour", "Evasion", "Ward"] as const).find(
            (k) => affects(k) && s[k] > 0 && base[k] >= rules.guards[k][0],
          ) ?? primary)
        : primary;
    for (const k of Object.keys(rules.guards).sort()) {
      const [min, max] = rules.guards[k as keyof typeof rules.guards],
        t = s[k],
        g = base[k] ?? 0;
      if (!(t > 0) || g < min) continue;
      const factor = k === "Spirit" ? 1 : t / g,
        m = Math.max(0.5, Math.min(max, factor));
      const key = globalKey(k);
      const global = key ? drift(key) / 100 : 0;
      const extra = key ? net(key) / 100 : 0;
      const before = current[k] ?? 0,
        after = before + value(item, k, actual) - value(old, k, actual);
      const a = t + m * (before - g) + before * global,
        z = t + m * (after - g) + after * (global + extra);
      if (a <= 0 || z < 0) continue;
      const pct = row(k, a, z);
      c.rows[c.rows.length - 1].scaling = [factor, m];
      if (k === selected && affects(k)) {
        if (factor === m) {
          c.gain = pct;
          c.metric = k;
        } else warn("Limited scaling estimate");
      }
    }
    projectAvoidance(c, s, base, raw, old, item, row);
    projectMaxHits(s, c, row);
    const weapon =
      slot.startsWith("Weapon") && (one(item.kind) || two(item.kind));
    const skillMod = [...Object.keys(old.raw), ...Object.keys(item.raw)].some(
      (k) =>
        k.startsWith("Levels:") || k === "Spell Damage" || k === "Cast Speed",
    );
    if (weapon || skillMod) {
      const mode = d.preferences.offence || d.base.inferredOffence;
      const pair = offence(d, old, item, actual, base, current, c, row, warn);
      if (pair) {
        row("Main Skill DPS", pair[2], pair[3]);
        const gain = row("DPS", pair[0], pair[1]);
        if (weapon || c.gain === null) {
          c.gain = gain;
          c.metric = "DPS";
        }
        c.basis =
          mode === "spell"
            ? "Uses supported spell bonuses and skill levels."
            : !base["Weapon DPS"]
              ? "Uses your pasted weapon as the damage baseline."
              : hasChannels(s)
                ? "Uses your build’s damage mix."
                : "Assumes equal scaling across weapon damage types.";
      } else if (weapon && old.kind !== "sceptre" && mode !== "off")
        c.warnings.push(
          slot === "Weapon 2" && !old.kind
            ? "Adding a second weapon changes the attack pattern"
            : !old.raw["Weapon DPS"] && item.raw["Weapon DPS"]
              ? "Paste equipped weapon to compare DPS"
              : !mode
                ? "Choose a damage profile in Builds"
                : "Main skill DPS unavailable for this swap",
        );
    }
    if (d.base.conflict || old.kind === "unknown") {
      c.gain = null;
      c.metric = null;
    }
    if (c.gain !== null) c.tier = tier(c.gain, severe + uncertain > 0);
    return { c, severe, uncertain };
  });
  const newHand = (c: Comparison) =>
    Number(c.slot === "Weapon 2" && one(item.kind) && !d.current["Weapon 2"]);
  return results
    .sort(
      (a, b) =>
        Number(b.c.legal) - Number(a.c.legal) ||
        newHand(a.c) - newHand(b.c) ||
        a.severe - b.severe ||
        a.uncertain - b.uncertain ||
        Number(a.c.gain == null) - Number(b.c.gain == null) ||
        (b.c.gain ?? 0) - (a.c.gain ?? 0) ||
        a.c.slot.localeCompare(b.c.slot),
    )
    .map((r) => r.c);
}
