import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { deflateSync } from "node:zlib";
import ts from "typescript";
import * as React from "react";
import * as jsx from "react/jsx-runtime";
import { renderToStaticMarkup } from "react-dom/server";
import * as icons from "lucide-react";

const read = (path) =>
  readFileSync(new URL("../" + path, import.meta.url), "utf8");
const json = (path) => JSON.parse(read(path));
const v = json("src-tauri/tests/fixtures/v120/vectors.json");
function load(file, deps = {}) {
  const fileName = file.endsWith(".tsx") ? file : file + ".ts";
  const { outputText } = ts.transpileModule(read("src/" + fileName), {
    fileName,
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.CommonJS,
      jsx: ts.JsxEmit.ReactJSX,
    },
  });
  const exp = {};
  const modules = {
    react: React,
    "react/jsx-runtime": jsx,
    "lucide-react": icons,
    "../../../data/build_advisor_rules.json": {
      default: json("data/build_advisor_rules.json"),
    },
    ...deps,
  };
  new Function(
    "exports",
    "require",
    outputText.replaceAll("import.meta.env", "({DEV:true})"),
  )(exp, (k) => {
    assert.ok(k in modules, "unexpected module " + k);
    return modules[k];
  });
  return exp;
}
const locales = load("lib/clipboardLocales", {
  "../../data/poe2_client_locales.json": {
    default: json("data/poe2_client_locales.json"),
  },
});
const parser = load("lib/clipboardParser", {
  "@/lib/clipboardLocales": locales,
});
const facts = load("lib/buildAdvisor/facts", {
  "@/lib/clipboardParser": parser,
  "@/lib/clipboardLocales": locales,
});
const core = load("lib/buildAdvisor/evaluate", {
  "./avoidance": load("lib/buildAdvisor/avoidance"),
});
const preview = load("lib/buildAdvisor/preview", {
  "./facts": facts,
  "./evaluate": core,
  "@/store/useAppStore": {},
});
function detail() {
  const stats = Object.fromEntries(
    [...v.xml.matchAll(/<PlayerStat stat="([^"]+)" value="([^"]+)"/g)].map(
      ([, key, value]) => [key, Number(value)],
    ),
  );
  const items = Object.fromEntries(
    [...v.xml.matchAll(/<Item id="(\d+)">([^<]+)<\/Item>/g)].map(
      ([, id, raw]) => [id, raw],
    ),
  );
  const gear = Object.fromEntries(
    [
      ...v.xml
        .split('<ItemSet id="2"')[1]
        .matchAll(/<Slot name="([^"]+)" itemId="(\d+)"/g),
    ].map(([, slot, id]) => [slot, facts.exported(items[id], slot)]),
  );
  return {
    base: { stats, gear, level: 85, singleSkill: false },
    current: structuredClone(gear),
    preferences: {
      offence: "attack",
      primary: "",
      actual: false,
      listings: false,
    },
    overrides: [],
  };
}
test("all eight release sites agree and schema stays at 11", () => {
  const lock = json("package-lock.json");
  for (const value of [
    json("package.json").version,
    lock.version,
    lock.packages[""].version,
    json("src-tauri/tauri.conf.json").version,
  ])
    assert.equal(value, "1.2.0");
  assert.match(
    read("src-tauri/Cargo.toml"),
    /name = "exile-vault-2"\s+version = "1\.2\.0"/,
  );
  assert.match(
    read("src-tauri/Cargo.lock"),
    /name = "exile-vault-2"\s+version = "1\.2\.0"/,
  );
  assert.match(read("src/screens/SettingsScreen.tsx"), />v1\.2\.0</);
  for (const [p, n] of [
    ["src/lib/updater.ts", 3],
    ["vite.config.ts", 2],
  ])
    assert.equal(read(p).match(/1\.2\.0/g).length, n);
  assert.equal(
    [...read("src-tauri/src/db/migrations.rs").matchAll(/version: (\d+),/g)].at(
      -1,
    )[1],
    "11",
  );
  assert.match(
    read("src-tauri/src/db/mod.rs"),
    /AND key NOT GLOB 'build_advisor:\*'/,
  );
});
test("preview codec accepts padded and bare exports, rejects bombs, bad checksum and trailing data", async () => {
  const zip = deflateSync(v.xml);
  for (const code of [
    zip.toString("base64url"),
    zip.toString("base64").replaceAll("/", "_").replaceAll("+", "-"),
  ])
    assert.equal(await preview.inflate(code), v.xml);
  for (const bad of [
    zip.subarray(1),
    Buffer.concat([zip, zip]),
    deflateSync(Buffer.alloc(8388609, 65)),
    zip.subarray(0, -1),
  ])
    await assert.rejects(preview.inflate(bad.toString("base64url")));
  for (const code of ["a/b", "==", "eA===", "A", "a+b"])
    await assert.rejects(preview.inflate(code));
});
test("shared Rust and preview expected selectors, Q20 and thresholds", () => {
  const d = detail();
  for (const [k, slot, tier, gain] of v.expect) {
    const [c] = core.evaluate(d, facts.facts(v.items[k]), false);
    assert.equal(c.slot, slot);
    assert.equal(c.tier, tier);
    assert.ok(Math.abs(c.gain - gain) < 1e-6);
  }
  for (const [n, t] of v.thresholds) assert.equal(core.tier(n, false), t);
  const w = facts.facts(v.items.q0);
  assert.equal(w.q20.pDPS, 480);
  assert.equal(w.raw.pDPS, 400);
  assert.equal(core.evaluate(d, w, true)[0].tier, "Downgrade");
  for (const flag of ["Corrupted", "Mirrored", "Twice Corrupted"]) {
    const g = facts.facts(v.items.q0 + "\n--------\n" + flag);
    assert.equal(g.q20.pDPS, 400);
  }
  assert.equal(core.tier(10, true), "Sidegrade");
  assert.equal(core.tier(-1, true), "Downgrade");
});
test("hand conflicts, caster buckets, incomplete rates and no synthetic scores", () => {
  for (const [a, b, ok] of [
    ["bow", "Quiver", true],
    ["crossbow", "Quiver", false],
    ["wand", "Focus", true],
    ["spear", "Buckler", true],
    ["staff", "Focus", false],
    ["onesword", "dagger", true],
    ["dagger", "spear", false],
    ["wand", "wand", false],
  ])
    assert.equal(core.legal({ "Weapon 1": { kind: a } }, "Weapon 2", b), ok);
  const caster = facts.facts(v.items.caster);
  assert.equal(caster.raw["Levels: all spell skills"], 3);
  assert.equal(caster.raw["Cast Speed"], 10);
  assert.equal(core.evaluate(detail(), caster, false)[0].gain, null);
  assert.equal(
    facts.facts(v.items.bow.replace(/Attacks per Second:.*\n/, "")).raw.pDPS,
    undefined,
  );
  assert.throws(() => facts.facts("a".repeat(65537)));
});
test("dual rings choose the safe slot, reserve and attribute breaks remain visible", () => {
  const d = detail(),
    ring = facts.facts(v.items.ring);
  const [safe, unsafe] = core.evaluate(d, ring, false);
  assert.equal(safe.slot, "Ring 2");
  assert.equal(
    safe.rows.find((r) => r.total && r.metric === "ColdResist").after,
    75,
  );
  assert.equal(
    unsafe.rows.find((r) => r.total && r.metric === "FireResist").after,
    62,
  );
  for (const name of ["Str", "Fire", "Spirit"])
    assert.ok(unsafe.warnings.some((w) => w.includes(name)));
  delete d.base.stats.FireResistOverCap;
  assert.ok(
    core
      .evaluate(d, ring, false)[1]
      .warnings.some((w) => w.includes("may fall")),
  );
  const all = facts.facts(
    v.items.ring.replace(
      "+90 to maximum Life",
      "+15% to all Elemental Resistances\n+5 to all Attributes",
    ),
  );
  assert.equal(all.raw.ColdResist, 15);
  assert.equal(all.raw.ChaosResist, undefined);
  assert.equal(all.raw.Dex, 5);
});
test("override is relative to original totals and slot stats remain available through clamps", () => {
  const d = detail(),
    body = facts.facts(v.items.body);
  d.current["Body Armour"] = body;
  const [same] = core.evaluate(d, body, false);
  assert.equal(same.gain, 0);
  assert.equal(
    same.rows.find((r) => r.total && r.metric === "EnergyShield").before,
    6960,
  );
  for (const n of [0, undefined, 1e10]) {
    d.base.stats.EnergyShield = n;
    d.preferences.primary = "EnergyShield";
    const [c] = core.evaluate(d, body, false);
    assert.equal(c.gain, null);
    assert.ok(c.rows.some((r) => !r.total && r.metric === "EnergyShield"));
  }
});
test("listing conversion only uses actual item metadata", () => {
  const rich = parser.parseFullPoe2ClipboardText(v.items.body).richMeta;
  const before = JSON.stringify(rich);
  assert.equal(facts.listing(before, false).raw.EnergyShield, 780);
  assert.throws(() => facts.listing("{}", false));
  assert.throws(() =>
    facts.listing(
      JSON.stringify({ ...rich, properties: ["Unidentified"] }),
      false,
    ),
  );
  assert.equal(JSON.stringify(rich), before);
});
test("disabled Query result markup has no comparison DOM and never imports the lazy implementation", () => {
  const { QueryResultsTable } = load("components/query/QueryResultsTable.tsx", {
    "@/store/useAppStore": { useAppStore: (fn) => fn({ settings: {} }) },
    "@/components/poe2": {
      PoePanel: "section",
      PoeButton: "button",
      PoePlate: "span",
    },
    "@/components/items/PoEItemTooltip": {
      PoEItemTooltip: ({ children }) => children,
      rarityTextClass: () => "",
    },
    "@/components/ui/AssetImage": {},
    "@/components/ui/CurrencyPill": {},
    "@/lib/formatPrice": { formatCompactNumber: String },
    "@/lib/priceCheck": {},
    "@/lib/tauri": {},
    "@/lib/assets": {},
  });
  const row = {
    id: "item",
    itemName: "Body Armour",
    rarity: "Rare",
    priceAmount: null,
    priceCurrency: "",
    valueExalt: null,
    weightedScore: null,
    indexedAt: "",
  };
  const result = {
    listings: [row],
    totalMatches: 1,
    fetchedCount: 1,
    stats: { medianExalt: null, minExalt: null, meanExalt: null },
  };
  const html = renderToStaticMarkup(
    React.createElement(QueryResultsTable, { result, autoRelaxPct: 10 }),
  );
  assert.match(html, /Body Armour/);
  assert.doesNotMatch(html, /Estimate|advisor-|Equipped vs Candidate|<select/);
});
test("release exposes detection, no worker, downloader, engine asset or hotkey", () => {
  const bindings = read("src-tauri/src/lib.rs");
  assert.match(bindings, /build_advisor::pob2_detect_local/);
  assert.doesNotMatch(bindings, /pob2_install|build_refine|pob2_worker/);
  assert.doesNotMatch(
    read("src-tauri/tauri.conf.json"),
    /lua51|pob2|\.zip|externalBin/,
  );
  assert.doesNotMatch(read("src-tauri/src/hotkeys/mod.rs"), /build_advisor/);
  assert.doesNotMatch(
    read("src/components/layout/LeftRail.tsx"),
    /feMorphology|WaystoneTier15Icon/,
  );
  assert.match(read("src/components/layout/LeftRail.tsx"), /size=\{18\}/);
  assert.doesNotMatch(
    read("src/screens/BuildAdvisorScreen.tsx"),
    /<select|rounded-full/,
  );
});

test("all six calibrated defences and resources match native totals", () => {
  for (const [k, old, total, next, expected] of v.scales) {
    const d = detail(),
      g = {
        kind: "Body Armour",
        name: "Test",
        raw: { [k]: old },
        q20: {},
        requirements: {},
      };
    d.current = d.base.gear = { "Body Armour": g };
    d.preferences.primary = k;
    d.base.stats[k] = total;
    const [c] = core.evaluate(d, { ...g, raw: { [k]: next } }, true);
    assert.equal(c.metric, k);
    assert.equal(c.rows.find((r) => r.total && r.metric === k).after, expected);
  }
  const g = facts.facts(v.items.pair);
  for (const k of ["ColdResist", "FireResist"]) assert.equal(g.raw[k], 16);
  for (const k of ["Str", "Dex", "Int"]) assert.equal(g.raw[k], 7);
  assert.equal(g.raw.ChaosResistMax, 2);
});

function evasionBuild() {
  const d = detail();
  d.base.stats = { ...v.avoidance.stats };
  d.base.gear = {
    "Body Armour": facts.exported(v.avoidance.export, "Body Armour"),
  };
  d.current = structuredClone(d.base.gear);
  return d;
}

test("evade and deflect use character ratings, split chances and changed conversion mods", () => {
  const d = evasionBuild(),
    next = facts.facts(v.items.evasion);
  assert.equal(next.raw["Evasion to Deflection"], 25);
  const [c] = core.evaluate(d, next, true);
  assert.equal(c.metric, "Evasion");
  for (const [metric, start, end] of v.avoidance.expected) {
    const r = c.rows.find((r) => r.total && r.metric === metric);
    assert.deepEqual([r?.before, r?.after], [start, end], metric);
  }
  assert.ok(!c.rows.some((r) => r.metric === "Melee Evade"));
  const unmodified = structuredClone(next);
  delete unmodified.raw["Evasion to Deflection"];
  assert.equal(
    core
      .evaluate(d, unmodified, false)[0]
      .rows.find((r) => r.metric === "Deflect Chance").after,
    0,
  );
  d.current["Body Armour"] = next;
  assert.ok(
    core
      .evaluate(d, next, true)[0]
      .rows.some(
        (r) =>
          r.metric === "Deflect Chance" && r.before === 35 && r.delta === 0,
      ),
  );
});

test("global Evasion preserves imported passive and reduced Deflection", () => {
  const ring = facts.facts(
    "Item Class: Rings\nRarity: Rare\nWind Coil\nRuby Ring\n--------\nItem Level: 80\n--------\n20% increased Evasion Rating",
  );
  assert.equal(ring.raw["Global Evasion"], 20);
  for (const [start, end] of [
    [800, 840],
    [2400, 2520],
  ]) {
    const d = evasionBuild();
    d.base.stats.DeflectionRating = start;
    const [{ rows }] = core.evaluate(d, ring, true);
    assert.ok(
      rows.some((r) => r.total && r.metric === "Evasion" && r.after === 8400),
    );
    assert.ok(
      rows.some(
        (r) =>
          r.metric === "Deflection Rating" &&
          r.before === start &&
          r.after === end,
      ),
    );
    assert.ok(
      rows.some((r) => r.metric === "Chance to Evade" && r.after === 61),
    );
  }
});

test("first deflection source, missing data, caps and armour conversion mirror Rust", () => {
  const d = evasionBuild(),
    next = facts.facts(v.items.evasion);
  const s = d.base.stats;
  for (const gear of [d.current, d.base.gear])
    delete gear["Body Armour"].raw["Evasion to Deflection"];
  s.DeflectionRating = s.DeflectChance = 0;
  const get = (k) =>
    core.evaluate(d, next, true)[0].rows.find((r) => r.total && r.metric === k);
  assert.equal(get("Deflect Chance").after, 35);
  s.EvadeChance = 95;
  assert.equal(get("Chance to Evade").after, 95);
  assert.equal(get("Deflect Chance"), undefined);
  for (const k of Object.keys(s)) if (k.endsWith("Chance")) delete s[k];
  assert.equal(get("Chance to Evade"), undefined);
  assert.equal(get("Deflect Chance"), undefined);
  const affix = "\nGain Deflection Rating equal to 20% of Armour";
  d.current = d.base.gear = {
    "Body Armour": facts.exported(v.plateExport + affix, "Body Armour"),
  };
  Object.assign(s, { Armour: 4000, DeflectionRating: 800, DeflectChance: 21 });
  const [c] = core.evaluate(d, facts.facts(v.items.plate + affix), true);
  assert.ok(
    c.rows.some(
      (r) =>
        r.metric === "Deflection Rating" &&
        r.before === 800 &&
        r.after === 1200,
    ),
  );
});

test("build stat colours stay consistent between imported and compared names", () => {
  const { statTone } = load("components/build/statDisplay");
  const css = read("src/components/build/build.css");
  const palette = Object.fromEntries(
    [
      ...css.matchAll(
        /\[data-advisor-tone="(\w+)"\]\s*\{\s*--advisor-tone:\s*(#[\da-f]{6});/gi,
      ),
    ].map(([, tone, colour]) => [tone, colour.toLowerCase()]),
  );
  assert.deepEqual(palette, {
    fire: "#d63d0d",
    cold: "#326292",
    lightning: "#fed700",
    chaos: "#d41696",
    armour: "#e05030",
    evasion: "#70ff70",
    es: "#7070ff",
    physical: "#c79e3e",
  });
  for (const [tone, names] of Object.entries({
    cold: ["ColdResist", "Cold Max Hit"],
    fire: ["FireResistMax", "FireMaximumHitTaken"],
    chaos: ["ChaosResist", "cDPS"],
    lightning: ["LightningResist", "Lightning Max Hit"],
    evasion: [
      "Evasion",
      "Global Evasion",
      "Dex",
      "Dexterity",
      "EvadeChance",
      "Chance to Evade",
      "DeflectChance",
      "Deflect Chance",
      "Deflection Rating",
    ],
    armour: ["Armour", "Global Armour", "Str", "Strength"],
    es: ["EnergyShield", "Int", "Intelligence"],
    physical: ["PhysicalMaximumHitTaken", "Physical Max Hit", "pDPS"],
  })) {
    for (const name of names) assert.equal(statTone(name), tone);
    assert.ok(palette[tone]);
  }
  assert.equal(statTone("Life"), undefined);
});
test("manual equipped weapon restores the missing basis, typed channels and spell pools are bounded", () => {
  assert.equal(facts.exported(v.items.sword, "Weapon 1").kind, "onesword");
  const d = detail(),
    g = facts.facts(v.items.q0);
  d.base.gear["Weapon 1"].raw = {};
  d.current["Weapon 1"] = g;
  assert.ok(
    Math.abs(core.evaluate(d, facts.facts(v.items.bow), true)[0].gain - 22.4) <
      1e-6,
  );
  Object.assign(d.base.stats, {
    PhysicalDPS: 6000,
    ElementalDPS: 2000,
    ChaosDPS: 0,
  });
  assert.equal(core.evaluate(d, facts.facts(v.items.bow), true)[0].gain, null);
  g.raw.eDPS = 100;
  g.raw["Weapon DPS"] = 500;
  d.base.gear["Weapon 1"] = structuredClone(g);
  const next = structuredClone(g);
  Object.assign(next.raw, { pDPS: 500, "Weapon DPS": 600, APS: 2.5 });
  assert.equal(core.evaluate(d, next, true)[0].gain, 15);
  const wand = facts.facts(v.items.caster);
  d.base.gear["Weapon 1"] = d.current["Weapon 1"] = structuredClone(wand);
  d.preferences.offence = "spell";
  d.base.stats.SpellDamageInc = 100;
  wand.raw["Spell Damage"] = 65;
  assert.equal(core.evaluate(d, wand, true)[0].gain, 8);
  wand.raw["Levels: all spell skills"] = 4;
  assert.equal(core.evaluate(d, wand, true)[0].gain, null);
});

test("PoB weapon reconstruction and main skill DPS agree with native swaps", () => {
  const d = detail(),
    sword = facts.exported(v.weaponExport, "Weapon 1");
  assert.ok(sword.reconstructed);
  for (const [k, n] of Object.entries({
    "Weapon DPS": 441,
    pDPS: 117.9,
    eDPS: 323.1,
    "Crit Chance": 9.6,
    APS: 1.8,
  }))
    assert.ok(Math.abs(sword.raw[k] - n) < 1e-6, k + JSON.stringify(sword.raw));
  d.base.gear = d.current = { "Weapon 1": sword };
  Object.assign(d.base, {
    skill: "Charged Slash",
    inferredOffence: "attack",
    skillLevel: 16,
    stats: { TotalDPS: 17000 },
  });
  d.preferences.offence = "";
  const [c] = core.evaluate(d, facts.facts(v.items.newSword), true);
  assert.equal(c.skill, "Charged Slash");
  const r = c.rows.find((r) => r.metric === "Main Skill DPS");
  assert.deepEqual([r.before, r.after], [17000, 34000]);
  assert.ok(
    !facts.exported(
      v.weaponExport.replace("Kalguuran Shortsword", "Unmapped Sword"),
      "Weapon 1",
    ).reconstructed,
  );
});
test("armour, physical and weakest elemental maximum hits match the native character totals", () => {
  const d = detail();
  d.base.stats = { ...v.maxHit };
  d.base.gear = d.current = {
    "Body Armour": facts.exported(v.plateExport, "Body Armour"),
  };
  const [c] = core.evaluate(d, facts.facts(v.items.plate), true);
  for (const [key, start, end] of [
    ["Armour", 4000, 6000],
    ["Physical Max Hit", 2400, 2545.1278898819437],
    ["Elemental Max Hit", 8000, 5714.285714285715],
    ["Cold Max Hit", 8000, 8000],
  ]) {
    const r = c.rows.find((r) => r.total && r.metric === key);
    assert.ok(
      Math.abs(r.before - start) < 1e-6 && Math.abs(r.after - end) < 1e-6,
    );
  }
  assert.equal(c.gain, 50);
  assert.equal(c.tier, "Sidegrade");
  delete d.base.stats.FireResistOverCap;
  assert.ok(
    !core
      .evaluate(d, facts.facts(v.items.plate), true)[0]
      .rows.some((r) => r.metric === "Elemental Max Hit"),
  );
});
test("Arc level 20 to 21 uses the specific spell curve after equipped bonuses", () => {
  const d = detail(),
    wand = facts.facts(v.items.caster);
  d.base.gear = d.current = { "Weapon 1": structuredClone(wand) };
  Object.assign(d.base, {
    skill: "Arc",
    skillLevel: 17,
    inferredOffence: "spell",
  });
  d.preferences.offence = "";
  wand.raw["Levels: all spell skills"] = 4;
  const [c] = core.evaluate(d, wand, true);
  assert.ok(
    Math.abs(
      c.rows.find((r) => r.metric === "Main Skill DPS").after -
        (8000 * 700) / 616,
    ) < 1e-6,
  );
  assert.ok(
    c.rows.some(
      (r) => r.metric === "Skill Level" && r.before === 20 && r.after === 21,
    ),
  );
});

test("global armour and applicable levels on jewellery change the character totals", () => {
  const d = detail();
  d.base.skill = "Lightning Arrow";
  d.base.skillLevel = 20;
  d.base.stats.Armour = 4000;
  d.base.gear["Body Armour"] = d.current["Body Armour"] = facts.exported(
    v.plateExport,
    "Body Armour",
  );
  const ring = facts.facts(
    "Item Class: Rings\nRarity: Rare\nStorm Ring\nRuby Ring\n--------\nItem Level: 80\n--------\n20% increased Armour\n+1 to Level of all Projectile Skills",
  );
  const [c] = core.evaluate(d, ring, true);
  assert.ok(
    c.rows.some(
      (r) =>
        r.total &&
        r.metric === "Armour" &&
        r.before === 4000 &&
        r.after === 4200,
    ),
  );
  assert.ok(
    c.rows.some(
      (r) => r.metric === "Main Skill DPS" && Math.abs(r.after - 8384) < 1e-6,
    ),
  );
});
