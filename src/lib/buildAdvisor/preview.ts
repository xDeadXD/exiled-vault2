import rules from "../../../data/build_advisor_rules.json";
import { useAppStore } from "@/store/useAppStore";
import type {
  Build,
  Detail,
  Profile,
  Mutation,
  Preferences,
  Candidate,
  Library,
} from "@/types/buildAdvisor";
import { facts, listing, exported } from "./facts";
import { evaluate, legal } from "./evaluate";

const invalid = "Choose a valid Path of Building 2 export.";
const limit = 8388608;
const guard = (ok: unknown) => {
  if (!ok) throw Error(invalid);
};
const bytes = (s: string) => new TextEncoder().encode(s).length;
export async function inflate(code: string) {
  guard(code.length <= 2796204);
  const raw = code.trim();
  guard(/^[\w-]+={0,2}$/.test(raw));
  const binary = atob(raw.replaceAll("-", "+").replaceAll("_", "/"));
  const canonical = btoa(binary).replaceAll("+", "-").replaceAll("/", "_");
  guard(
    binary.length <= 2097152 &&
      (raw === canonical || raw === canonical.replace(/=+$/, "")),
  );
  const reader = new Blob([Uint8Array.from(binary, (c) => c.charCodeAt(0))])
    .stream()
    .pipeThrough(new DecompressionStream("deflate"))
    .getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0,
    xml = "";
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      size += value.byteLength;
      guard(size <= limit);
      xml += decoder.decode(value, { stream: true });
    }
    return xml + decoder.decode();
  } finally {
    await reader.cancel();
  }
}
export function parseXml(input: string): Build {
  guard(
    bytes(input) <= limit && !/<!DOCTYPE|<!ENTITY|<\?(?!xml\s)/i.test(input),
  );
  const root = new DOMParser().parseFromString(
    input,
    "application/xml",
  ).documentElement;
  guard(
    root.tagName === "PathOfBuilding2" && !root.querySelector("parsererror"),
  );
  let count = 0;
  const visit = (n: Element, depth: number) => {
    guard(
      n.localName !== "include" &&
        n.tagName.length <= 256 &&
        ++count <= 120000 &&
        depth <= 64 &&
        n.attributes.length <= 96,
    );
    for (const attr of Array.from(n.attributes))
      guard(attr.name.length <= 256 && bytes(attr.value) <= 262144);
    for (const c of Array.from(n.childNodes)) {
      if (c.nodeType === 1) visit(c as Element, depth + 1);
      else guard(bytes(c.nodeValue ?? "") <= 262144);
    }
  };
  visit(root, 1);
  const children = (n: Element | undefined, k: string) =>
    n ? Array.from(n.children).filter((c) => c.tagName === k) : [];
  const one = (k: string) => {
    const a = children(root, k);
    guard(a.length <= 1);
    return a[0];
  };
  const attr = (n: Element | undefined, k: string) => n?.getAttribute(k) ?? "";
  const set = (n: Element, k: string) => {
    const sets = children(n, k),
      id = attr(n, "active" + k);
    guard(
      sets.length <= 64 &&
        new Set(sets.map((x) => attr(x, "id"))).size === sets.length,
    );
    if (!sets.length) return n;
    if (!id && sets.length === 1) return sets[0];
    const found = sets.find((x) => attr(x, "id") === id);
    guard(found);
    return found!;
  };
  const b = one("Build");
  guard(b);
  const items = one("Items"),
    active = set(items, "ItemSet"),
    skills = set(one("Skills"), "SkillSet");
  const tree = one("Tree"),
    spec = children(tree, "Spec")[(+attr(tree, "activeSpec") || 1) - 1];
  const group = children(skills, "Skill")[
    (+(attr(b, "mainSkillIndex") || attr(b, "mainSocketGroup")) || 1) - 1
  ];
  const gems = children(group, "Gem").filter(
    (n) =>
      attr(n, "enabled") !== "false" &&
      !(attr(n, "gemId") + attr(n, "skillId")).includes("Support"),
  );
  const weaponSet = Number(
    attr(active, "weaponSet") ||
      attr(items, "weaponSet") ||
      ([items, active].some((n) => attr(n, "useSecondWeaponSet") === "true")
        ? 2
        : 1),
  );
  guard([1, 2, 3].includes(weaponSet));
  const conflict =
    attr(group, "enabled") === "false" ||
    attr(group, "set" + weaponSet) === "false";
  const level = Number(attr(b, "level"));
  const result: Build = {
    className: attr(b, "className"),
    ascendancy: attr(b, "ascendClassName") || attr(b, "ascendancy"),
    level: level >= 1 && level <= 100 ? level : null,
    weaponSet,
    conflict,
    itemSet: attr(active, "id"),
    skillSet: attr(skills, "id"),
    tree: attr(spec, "treeVersion"),
    config: attr(one("Config"), "activeConfigSet"),
    inferredOffence: "",
    skill:
      (!conflict &&
      gems.length === 1 &&
      ["", "1"].includes(attr(group, "mainActiveSkill"))
        ? attr(gems[0], "nameSpec")
        : "") ||
      attr(b, "mainSkillName") ||
      attr(group, "label"),
    singleSkill:
      children(b, "FullDPSSkill").length === 1 &&
      attr(children(b, "FullDPSSkill")[0], "count") === "1",
    stats: Object.create(null),
    gear: {},
  };
  const conflicts = new Set<string>();
  guard(
    children(b, "PlayerStat").length <= 4096 &&
      children(skills, "Skill").length <= 2048,
  );
  for (const n of children(b, "PlayerStat")) {
    const k = attr(n, "stat"),
      v = Number(attr(n, "value"));
    guard(k.length <= 80 && attr(n, "value") !== "" && Math.abs(v) <= 1e15);
    if (k in result.stats && result.stats[k] !== v) {
      delete result.stats[k];
      conflicts.add(k);
    }
    if (!conflicts.has(k)) result.stats[k] = v;
  }
  const map = new Map<string, string>(),
    seen = new Set<string>();
  for (const n of children(items, "Item")) {
    const id = attr(n, "id"),
      text = n.textContent ?? "";
    guard(
      map.size < 2048 &&
        bytes(text) <= 131072 &&
        !map.has(id) &&
        /^[1-9]\d*$/.test(id),
    );
    map.set(id, text);
  }
  for (const n of children(active, "Slot")) {
    const id = attr(n, "itemId"),
      name = attr(n, "name");
    guard(!seen.has(name) && name && seen.size < 256);
    seen.add(name);
    if (id === "0") continue;
    guard(map.has(id));
    const suffix = ["", " Swap", " Set 3"][weaponSet - 1];
    const slot =
      name.startsWith("Weapon") && suffix && name.endsWith(suffix)
        ? name.slice(0, -suffix.length)
        : name;
    if (name.startsWith("Weapon") && name !== slot + suffix) continue;
    if (
      !/^(Weapon [12]|Ring [123]|Flask [12]|Charm [1-6]|Helmet|Body Armour|Gloves|Boots|Amulet|Belt)$/.test(
        slot,
      )
    )
      continue;
    result.gear[slot] = {
      ...exported(map.get(id)!, slot),
      active: attr(n, "active") === "true",
    };
  }
  if (
    !conflict &&
    gems.length === 1 &&
    ["", "1"].includes(attr(group, "mainActiveSkill"))
  ) {
    const level = Number(attr(gems[0], "level"));
    result.skillLevel =
      Number.isInteger(level) && level >= 1 && level <= 40 ? level : null;
  }
  const profile = rules.skills[result.skill as keyof typeof rules.skills];
  if (
    !conflict &&
    Object.hasOwn(rules.skills, result.skill) &&
    (profile.kind === "spell" ||
      (profile.weapons as string[]).includes(result.gear["Weapon 1"]?.kind))
  )
    result.inferredOffence = profile.kind;
  return result;
}

// Browser-only previews are private to this page. Native builds always use the encrypted library.
const profiles = new Map<
  string,
  { profile: Profile; detail: Detail; league: string }
>();
let generation = 0,
  preview:
    | { token: string; base: Build; league: string; expires: number }
    | undefined;
const settings = () => useAppStore.getState().settings;
function library(): Library {
  const { league, upgradeComparisonEnabled } = settings();
  const list = [...profiles.values()]
    .filter((p) => p.league === league)
    .map((p) => p.profile);
  return {
    generation,
    league,
    who: null,
    enabled: !!upgradeComparisonEnabled,
    profiles: list,
    active: list.find((p) => p.active)?.id ?? null,
  };
}
function change(id: string | undefined, rev: number | undefined, m: Mutation) {
  const lib = library();
  let enabled = lib.enabled;
  if (m.action === "import") {
    if (
      !preview ||
      preview.token !== m.token ||
      preview.league !== lib.league ||
      Date.now() > preview.expires
    )
      throw Error("Import again to refresh the preview.");
    const fresh = crypto.randomUUID(),
      base = preview.base;
    for (const p of lib.profiles) p.active = false;
    profiles.set(fresh, {
      league: lib.league,
      profile: {
        id: fresh,
        label: m.label,
        binding: null,
        active: true,
        rev: 1,
        updatedAt: Date.now() / 1000,
      },
      detail: {
        base,
        current: { ...base.gear },
        preferences: m.preferences,
        overrides: [],
      },
    });
    preview = undefined;
    enabled ||= m.enable;
  } else if (m.action === "enable") {
    guard(!m.enable || lib.active);
    enabled = m.enable;
  } else {
    const entry = profiles.get(id ?? "");
    if (!entry || entry.profile.rev !== rev || entry.league !== lib.league)
      throw Error("Build changed.");
    const { profile, detail } = entry;
    if (m.action === "select")
      for (const p of lib.profiles) p.active = p.id === id;
    if (m.action === "clear") profile.active = false;
    if (m.action === "delete") {
      profiles.delete(profile.id);
      if (!profiles.size) enabled = false;
    }
    if (m.action === "options") {
      detail.preferences = m.preferences;
      profile.rev++;
    }
    if (m.action === "override") {
      const g = m.text === null ? detail.base.gear[m.slot] : facts(m.text);
      if (m.text !== null && g && !legal(detail.current, m.slot, g.kind))
        throw Error("Check the slot and weapon pairing.");
      const next = { ...detail.current };
      if (g) next[m.slot] = g;
      else delete next[m.slot];
      if (
        detail.overrides.some(
          (slot) => slot !== m.slot && !legal(next, slot, next[slot].kind),
        )
      )
        throw Error("Check the slot and weapon pairing.");
      detail.current = next;
      detail.overrides = detail.overrides.filter((k) => k !== m.slot);
      if (m.text !== null) detail.overrides.push(m.slot);
      profile.rev++;
    }
  }
  generation++;
  useAppStore.getState().setSettingsDirect({
    ...settings(),
    upgradeComparisonEnabled: enabled ? true : undefined,
  });
  window.dispatchEvent(new Event("build-advisor-changed"));
}
export async function previewCommand(
  command: string,
  args: Record<string, unknown>,
) {
  const lib = library(),
    detail = profiles.get(lib.active ?? "")?.detail;
  const token = String(args.token);
  switch (command) {
    case "build_list":
      return lib;
    case "build_get":
      return structuredClone(profiles.get(String(args.id))?.detail);
    case "build_import_preview": {
      const input = String(args.input);
      const base = parseXml(
        args.source === "code" ? await inflate(input) : input,
      );
      preview = {
        token,
        base,
        league: lib.league,
        expires: Date.now() + 120000,
      };
      return base;
    }
    case "build_import_cancel":
      if (preview?.token === token) preview = undefined;
      return;
    case "build_change":
      guard(args.generation === generation && args.league === lib.league);
      return change(
        args.id as string,
        args.rev as number,
        args.change as Mutation,
      );
    case "build_context":
      return lib.enabled && detail
        ? { token: String(generation), preferences: detail.preferences }
        : null;
    case "build_compare_batch": {
      if (!detail || !lib.enabled || token !== String(generation)) return [];
      return (args.candidates as Candidate[]).map((c) => {
        try {
          return evaluate(
            detail,
            c.source === "clipboard" ? facts(c.text) : listing(c.json, c.twice),
            !!args.actual,
          );
        } catch {
          return [];
        }
      });
    }
    default:
      throw Error("Open the desktop app for this action.");
  }
}
export const defaults: Preferences = {
  listings: false,
  actual: false,
  primary: "",
  offence: "",
};
