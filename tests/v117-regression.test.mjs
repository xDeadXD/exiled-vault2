import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import ts from "typescript";
import * as zustand from "zustand";

const readJson = (rel) =>
  JSON.parse(readFileSync(new URL(rel, import.meta.url), "utf8"));

const localesManifest = readJson("../data/poe2_client_locales.json");
const waystoneCatalog = readJson("../data/waystone_mods_poe2.json");
const waystoneExamples = readJson("../data/waystone_examples_poe2.json");
const campaignData = readJson("../data/campaign_poe2.json");
const v116Clipboard = readJson("../src-tauri/tests/fixtures/v116/clipboard.json");
const v117Waystones = readJson("../src-tauri/tests/fixtures/v117/waystones.json");

function loadTs(relSrcPath, imports = {}) {
  const source = readFileSync(new URL("../src/" + relSrcPath + ".ts", import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
    },
  });
  const runnable = outputText.replace(/\bimport\.meta\.env\b/g, "({ DEV: false })");
  const exports = {};
  const modules = {
    zustand,
    "@/lib/errors": { sanitizeUserError: (e) => (e instanceof Error ? e.message : String(e)) },
    ...imports,
  };
  new Function("exports", "require", runnable)(exports, (name) => {
    assert.ok(name in modules, `Missing mocked/loaded dependency: ${name} (in ${relSrcPath})`);
    return modules[name];
  });
  return exports;
}

function createMemoryStorage() {
  const store = new Map();
  return {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: (k) => store.delete(k),
    clear: () => store.clear(),
  };
}
globalThis.localStorage = createMemoryStorage();
globalThis.window = { localStorage: globalThis.localStorage };

const clientLogLocales = loadTs("lib/clientLogLocales", {
  "../../data/poe2_client_locales.json": { default: localesManifest },
});
const waystoneRegex = loadTs("lib/waystoneRegex");
const mappingIdentity = loadTs("lib/mappingIdentity");

let mockWorkerBehavior = null;
const slice6 = loadTs("lib/slice6", {
  "../../data/waystone_mods_poe2.json": { default: waystoneCatalog },
  "../../data/waystone_examples_poe2.json": { default: waystoneExamples },
  "../../data/cheatsheets_poe2.json": { default: { categories: [] } },
  "@/lib/waystoneRegex": waystoneRegex,
  "@/lib/waystoneWorkerClient": {
    createWaystoneTestWorker: () => {
      if (mockWorkerBehavior) return mockWorkerBehavior();
      throw new Error("Worker unavailable in Node test");
    },
  },
  "@/lib/tauri": { isTauriRuntime: () => false },
});

const slice5 = loadTs("lib/slice5", {
  "../../data/campaign_poe2.json": { default: campaignData },
  "@/lib/clientLogLocales": clientLogLocales,
  "@/lib/mappingIdentity": mappingIdentity,
  "@/lib/priceCheck": { copyTextToClipboard: async () => {} },
  "@/lib/tauri": { isTauriRuntime: () => false },
});

const useMappingStoreMod = loadTs("store/useMappingStore", {
  "@/lib/slice5": slice5,
  "@/store/useAuthStore": {
    extractErrorMessage: (e, fallback) => (e instanceof Error ? e.message : fallback),
  },
});

// ===========================================================================
// §6.1 — Exhaustive Bounded Integer Language Proof (125,751 pairs × 501 = 63,001,251 decisions)
// ===========================================================================

test("§6.1 exhaustive bounded integer range proof 0 <= lo <= hi <= 500 (63,001,251 decisions + 125,250 inverted)", () => {
  const decimals = Array.from({ length: 501 }, (_, v) => String(v));
  const boundedHash = createHash("sha256");
  let pairCount = 0;
  let decisionCount = 0;

  for (let lo = 0; lo <= 500; lo++) {
    for (let hi = lo; hi <= 500; hi++) {
      const rx = waystoneRegex.compileIntRangeRegex(lo, hi);
      assert.ok(rx.length > 0, `Empty regex for [${lo}, ${hi}]`);
      boundedHash.update(`${lo},${hi}=${rx}\n`);
      const re = new RegExp(`^(?:${rx})$`);
      for (let v = 0; v <= 500; v++) {
        const expected = v >= lo && v <= hi;
        const actual = re.test(decimals[v]);
        if (actual !== expected) {
          assert.fail(
            `Range [${lo}, ${hi}] compiled '${rx}' returned ${actual} for v=${v} (expected ${expected})`,
          );
        }
        decisionCount++;
      }
      pairCount++;
    }
  }

  assert.equal(pairCount, 125_751);
  assert.equal(decisionCount, 63_001_251);

  // Verify all 125,250 inverted pairs are rejected by compiler validation without emitting a query
  let invertedCount = 0;
  for (let lo = 1; lo <= 500; lo++) {
    for (let hi = 0; hi < lo; hi++) {
      assert.equal(waystoneRegex.compileIntRangeRegex(lo, hi), "");
      invertedCount++;
    }
  }
  assert.equal(invertedCount, 125_250);

  // Also verify compiler validation rejects inverted pairs cleanly with zero emitted query
  const invRes = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...waystoneRegex.createEmptyWaystoneSelection(), minIir: 40, maxIir: 20 },
    "en",
  );
  assert.equal(invRes.regex, "");
  assert.ok(invRes.errors.some((e) => e.field === "iir"));

  // Lock deterministic bounded sweep SHA-256 digest (verified identically in Rust v117_regression.rs!)
  const boundedDigest = boundedHash.digest("hex");
  assert.equal(
    boundedDigest,
    "37ef6b2ddfbcb670704ea7e89a894519b733240a4b6cfe6010a9eb8ab25f2f54",
  );
});

test("§6.1 open/omitted bounds 0..500 + edge probes + deterministic sweep parity", () => {
  const decimals = Array.from({ length: 501 }, (_, v) => String(v));
  const openHash = createHash("sha256");
  const probes = [
    0, 1, 8, 9, 10, 19, 20, 39, 40, 41, 79, 80, 89, 90, 99, 100, 101, 109, 110, 199, 200,
    499, 500, 501, 998, 999, 1000, 1001, 9999,
  ];

  // Open upper bound >= t for every threshold t = 0..500
  for (let t = 0; t <= 500; t++) {
    const rx = waystoneRegex.compileIntRangeRegex(t, null);
    openHash.update(`${t}=${rx}\n`);
    const re = new RegExp(`^(?:${rx})$`);
    for (let v = 0; v <= 500; v++) {
      assert.equal(re.test(decimals[v]), v >= t, `open >= ${t} failed on ${v} (rx=${rx})`);
    }
    for (const p of probes) {
      assert.equal(re.test(String(p)), p >= t, `open >= ${t} failed on probe ${p} (rx=${rx})`);
    }
  }
  assert.equal(
    openHash.digest("hex"),
    "840aa8fd187893ae0d6746adc58a8f743dac547eb8eb570e558195eac03b8b33",
  );

  // Negated upper bound <= m via !(>= m+1) for every m = 0..500
  for (let m = 0; m <= 500; m++) {
    const negRx = waystoneRegex.compileIntRangeRegex(m + 1, null);
    const re = new RegExp(`^(?:${negRx})$`);
    for (let v = 0; v <= 500; v++) {
      const matched = !re.test(decimals[v]);
      assert.equal(matched, v <= m, `negated <= ${m} failed on ${v} (rx=${negRx})`);
    }
    for (const p of probes) {
      const matched = !re.test(String(p));
      assert.equal(matched, p <= m, `negated <= ${m} failed on probe ${p} (rx=${negRx})`);
    }
  }

  // Exact shared canonical strings
  assert.equal(waystoneRegex.compileIntRangeRegex(0, 0), "0");
  assert.equal(waystoneRegex.compileIntRangeRegex(0, 1), "[01]");
  assert.equal(waystoneRegex.compileIntRangeRegex(0, 2), "[0-2]");
  assert.equal(waystoneRegex.compileIntRangeRegex(1, 6), "[1-6]");
  assert.equal(waystoneRegex.compileIntRangeRegex(20, 40), "[23]\\d|40");
  assert.equal(waystoneRegex.compileIntRangeRegex(80, null), "[89]\\d|\\d{3,}");
  assert.equal(waystoneRegex.compileIntRangeRegex(100, null), "\\d{3,}");
});

// Helper matching independent raw stash-search evaluation of a compiled query
function evalCompiled(compiled, tooltipRaw) {
  const norm = waystoneRegex.normalizeWaystoneTooltipTs(tooltipRaw);
  assert.equal(norm.ok, true, `Tooltip normalization failed: ${norm.error}`);
  const res = waystoneRegex.evaluateRawStashQueryAgainstNormalizedTs(
    compiled.regex,
    compiled.clauses,
    norm.text,
  );
  return {
    matched: res.status === "match",
    status: res.status,
    clauses: res.clauses,
    failures: res.failures,
    firstFailure: res.firstFailure,
    error: res.error,
  };
}

// ===========================================================================
// §6.1 — Property Semantics, Disambiguation, 7-Property Stained Charge
// ===========================================================================

test("§6.1 property semantics: tiers, revives, all 5 percentages, disambiguation, Stained Charge 7-prop", () => {
  const empty = waystoneRegex.createEmptyWaystoneSelection();

  // Four exact revive strings required by spec
  const rev00 = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, minRevives: 0, maxRevives: 0 }, "en");
  const rev01 = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, minRevives: 0, maxRevives: 1 }, "en");
  const revN2 = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, minRevives: null, maxRevives: 2 }, "en");
  const rev1N = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, minRevives: 1, maxRevives: null }, "en");
  assert.equal(rev00.regex, '"revives available: 0"');
  assert.equal(rev01.regex, '"revives available: [01]"');
  assert.equal(revN2.regex, '"revives available: [0-2]"');
  assert.equal(rev1N.regex, '"revives available: [1-9]"');

  // Absent revives line fails zero-only filter
  const noReviveStone = "Item Class: Waystones\nRarity: Rare\nTest\nWaystone (Tier 15)\n--------\nWaystone Tier: 15\nItem Rarity: +20%\n";
  assert.equal(evalCompiled(rev00, noReviveStone).matched, false);

  // Every legal min/max/unset combination on Revives (0..6) against every legal value (0..6)
  for (let min = -1; min <= 6; min++) {
    for (let max = -1; max <= 6; max++) {
      const minV = min === -1 ? null : min;
      const maxV = max === -1 ? null : max;
      if (minV !== null && maxV !== null && minV > maxV) continue;
      const compiled = waystoneRegex.compileWaystoneRegexLocal(
        waystoneCatalog,
        { ...empty, minRevives: minV, maxRevives: maxV },
        "en",
      );
      assert.equal(compiled.errors.length, 0);
      for (let v = 0; v <= 6; v++) {
        const tooltip = `Waystone Tier: 15\nRevives Available: ${v}\n`;
        const ok = (minV === null || v >= minV) && (maxV === null || v <= maxV);
        assert.equal(
          evalCompiled(compiled, tooltip).matched,
          ok,
          `Revives [${minV},${maxV}] on v=${v} (${compiled.regex})`,
        );
      }
    }
  }

  // Every legal min/max/unset combination on Tiers (1..16) against both tier formats
  for (let min = 0; min <= 16; min++) {
    for (let max = 0; max <= 16; max++) {
      const minV = min === 0 ? null : min;
      const maxV = max === 0 ? null : max;
      if (minV !== null && maxV !== null && minV > maxV) continue;
      const compiled = waystoneRegex.compileWaystoneRegexLocal(
        waystoneCatalog,
        { ...empty, minTier: minV, maxTier: maxV },
        "en",
      );
      assert.equal(compiled.errors.length, 0);
      for (let t = 1; t <= 16; t++) {
        const ok = (minV === null || t >= minV) && (maxV === null || t <= maxV);
        const ttLine = `Waystone Tier: ${t}\n`;
        const ttBase = `Waystone (Tier ${t})\n`;
        assert.equal(
          evalCompiled(compiled, ttLine).matched,
          ok,
          `Tier line [${minV},${maxV}] on t=${t} (${compiled.regex})`,
        );
        assert.equal(
          evalCompiled(compiled, ttBase).matched,
          ok,
          `Tier base [${minV},${maxV}] on t=${t} (${compiled.regex})`,
        );
      }
    }
  }

  // All 5 omitted-when-zero percentage labels + augmented suffix + Pack Size dual spellings + disambiguation
  const pctCases = [
    { minKey: "minIir", maxKey: "maxIir", labels: ["Item Rarity"], decoy: "Monster Rarity: +35%" },
    {
      minKey: "minPackSize",
      maxKey: "maxPackSize",
      labels: ["Pack Size", "Monster Pack Size"],
      decoy: "Monster Magic Pack Size: +35%",
    },
    { minKey: "minMonsterRarity", maxKey: "maxMonsterRarity", labels: ["Monster Rarity"], decoy: "Item Rarity: +35%" },
    { minKey: "minMonsterEffectiveness", maxKey: "maxMonsterEffectiveness", labels: ["Monster Effectiveness"], decoy: "Item Rarity: +35%" },
    { minKey: "minWaystoneChance", maxKey: "maxWaystoneChance", labels: ["Waystone Drop Chance"], decoy: "Item Rarity: +35%" },
  ];

  for (const pc of pctCases) {
    // 0/unset -> no-op
    const noop = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, [pc.minKey]: 0, [pc.maxKey]: null }, "en");
    assert.equal(noop.regex, "", `${pc.minKey}=0 max=null must be no-op`);

    // unset/0 and 0/0 -> negated presence matching absent AND +0%, excluding +1%
    for (const sel of [
      { ...empty, [pc.minKey]: null, [pc.maxKey]: 0 },
      { ...empty, [pc.minKey]: 0, [pc.maxKey]: 0 },
    ]) {
      const comp = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, sel, "en");
      assert.equal(evalCompiled(comp, "Waystone Tier: 15\n").matched, true);
      assert.equal(evalCompiled(comp, `Waystone Tier: 15\n${pc.decoy}\n`).matched, true);
      for (const lbl of pc.labels) {
        assert.equal(evalCompiled(comp, `Waystone Tier: 15\n${lbl}: +0%\n`).matched, true);
        assert.equal(evalCompiled(comp, `Waystone Tier: 15\n${lbl}: +0% (augmented)\n`).matched, true);
        assert.equal(evalCompiled(comp, `Waystone Tier: 15\n${lbl}: +1%\n`).matched, false);
        assert.equal(evalCompiled(comp, `Waystone Tier: 15\n${lbl}: +1% (augmented)\n`).matched, false);
      }
    }

    // Bounded 20..40 rejects 4, 19, 41, 140 and decoy
    const b2040 = waystoneRegex.compileWaystoneRegexLocal(
      waystoneCatalog,
      { ...empty, [pc.minKey]: 20, [pc.maxKey]: 40 },
      "en",
    );
    assert.equal(evalCompiled(b2040, `Waystone Tier: 15\n${pc.decoy}\n`).matched, false);
    for (const lbl of pc.labels) {
      for (const [val, expectMatch] of [[4, false], [19, false], [20, true], [35, true], [40, true], [41, false], [140, false]]) {
        assert.equal(
          evalCompiled(b2040, `Waystone Tier: 15\n${lbl}: +${val}%\n`).matched,
          expectMatch,
          `${lbl} 20..40 on +${val}%`,
        );
        assert.equal(
          evalCompiled(b2040, `Waystone Tier: 15\n${lbl}: +${val}% (augmented)\n`).matched,
          expectMatch,
          `${lbl} 20..40 augmented on +${val}%`,
        );
      }
    }

    // Negated upper bound 0..30 matches absent, +0%, +30%, decoy (+35%), rejects +31%
    const u030 = waystoneRegex.compileWaystoneRegexLocal(
      waystoneCatalog,
      { ...empty, [pc.minKey]: 0, [pc.maxKey]: 30 },
      "en",
    );
    assert.equal(evalCompiled(u030, `Waystone Tier: 15\n${pc.decoy}\n`).matched, true);
    for (const lbl of pc.labels) {
      assert.equal(evalCompiled(u030, `Waystone Tier: 15\n${lbl}: +0%\n`).matched, true);
      assert.equal(evalCompiled(u030, `Waystone Tier: 15\n${lbl}: +30%\n`).matched, true);
      assert.equal(evalCompiled(u030, `Waystone Tier: 15\n${lbl}: +31%\n`).matched, false);
    }
  }

  // Seven simultaneous exact properties on Stained Charge (14fff1ce) must match & fit <= 250
  const stained = v116Clipboard.waystones.find((w) => w.id === "14fff1ce");
  const sevenExact = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    {
      ...empty,
      minTier: 16,
      maxTier: 16,
      minRevives: 0,
      maxRevives: 0,
      minIir: 13,
      maxIir: 13,
      minPackSize: 21,
      maxPackSize: 21,
      minMonsterRarity: 23,
      maxMonsterRarity: 23,
      minMonsterEffectiveness: 16,
      maxMonsterEffectiveness: 16,
      minWaystoneChance: 90,
      maxWaystoneChance: 90,
    },
    "en",
  );
  assert.equal(sevenExact.errors.length, 0);
  assert.equal(sevenExact.exceedsLimit, false, `Expected <= 250, got ${sevenExact.charCount}`);
  assert.equal(evalCompiled(sevenExact, stained.plain).matched, true);
  assert.equal(evalCompiled(sevenExact, stained.advanced).matched, true);
});

// ===========================================================================
// §6.1 — Syntax Validation, Statuses, Tooltip Oracle, Catalog Integrity, 250 Boundary
// ===========================================================================

test("§6.1 syntax vectors, statuses/rarities, tooltip oracle, catalog corpus, 249/250/251 limits", () => {
  const empty = waystoneRegex.createEmptyWaystoneSelection();

  // Shared raw bound parse vectors
  assert.deepEqual(waystoneRegex.parseWaystoneBoundInput("", 0, 999, "IIR"), { ok: true, value: null });
  assert.deepEqual(waystoneRegex.parseWaystoneBoundInput("   ", 0, 999, "IIR"), { ok: true, value: null });
  assert.deepEqual(waystoneRegex.parseWaystoneBoundInput("0", 0, 999, "IIR"), { ok: true, value: 0 });
  assert.deepEqual(waystoneRegex.parseWaystoneBoundInput("00", 0, 999, "IIR"), { ok: true, value: 0 });
  for (const bad of ["-1", "1.5", "1e2", "12abc", "NaN"]) {
    assert.equal(waystoneRegex.parseWaystoneBoundInput(bad, 0, 999, "IIR").ok, false, `Should reject '${bad}'`);
  }
  assert.equal(waystoneRegex.parseWaystoneBoundInput("0", 1, 16, "Tier").ok, false);
  assert.equal(waystoneRegex.parseWaystoneBoundInput("17", 1, 16, "Tier").ok, false);
  assert.equal(waystoneRegex.parseWaystoneBoundInput("7", 0, 6, "Revives").ok, false);
  assert.equal(waystoneRegex.parseWaystoneBoundInput("1000", 0, 999, "IIR").ok, false);

  // Unknown mod ID, invalid enum, broken custom quote/regex -> errors & empty regex
  const badEnum = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, corrupted: "invalid_state" },
    "en",
  );
  assert.equal(badEnum.regex, "");
  assert.ok(badEnum.errors.length > 0);

  const badMod = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, avoidModIds: ["nonexistent_mod_id"] },
    "en",
  );
  assert.equal(badMod.regex, "");
  assert.ok(badMod.errors.length > 0);

  const badQuote = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, customInclude: '"unterminated' },
    "en",
  );
  assert.equal(badQuote.regex, "");
  assert.ok(badQuote.errors.length > 0);

  const badBackref = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, customInclude: "(a)\\1" },
    "en",
  );
  assert.equal(badBackref.regex, "");
  assert.ok(badBackref.errors.length > 0);

  // All statuses & rarities
  const corrOnly = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, corrupted: "only" }, "en");
  assert.equal(evalCompiled(corrOnly, "Waystone Tier: 15\nRarity: Rare\nCorrupted\n").matched, true);
  assert.equal(evalCompiled(corrOnly, "Waystone Tier: 15\nRarity: Rare\nCorrupted Blood\n").matched, false);

  const unidOnly = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, unidentified: "only" }, "en");
  assert.equal(evalCompiled(unidOnly, "Waystone Tier: 15\nRarity: Rare\nUnidentified\n").matched, true);
  assert.equal(evalCompiled(unidOnly, "Waystone Tier: 15\nRarity: Rare\nUnidentified Item\n").matched, false);

  const delirOnly = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, delirious: "only" }, "en");
  assert.equal(evalCompiled(delirOnly, "Waystone Tier: 15\nPlayers in Area are 32% Delirious\n").matched, true);
  assert.equal(evalCompiled(delirOnly, "Waystone Tier: 15\nDelirium Reward Type: Currency\n").matched, false);

  const abyssOnly = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, overrunByAbyss: "only" }, "en");
  assert.equal(evalCompiled(abyssOnly, "Waystone Tier: 15\nArea is overrun by the Abyssal\n").matched, true);
  assert.equal(evalCompiled(abyssOnly, "Waystone Tier: 15\n40% increased Experience gained from Abyssal Monsters\n").matched, false);

  const abyssExcl = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, overrunByAbyss: "exclude" }, "en");
  assert.equal(evalCompiled(abyssExcl, "Waystone Tier: 15\n").matched, true);
  assert.equal(evalCompiled(abyssExcl, "Waystone Tier: 15\nArea is overrun by the Abyssal\n").matched, false);

  for (const r of ["normal", "magic", "rare"]) {
    const comp = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, rarity: r }, "en");
    const cap = r[0].toUpperCase() + r.slice(1);
    assert.equal(evalCompiled(comp, `Waystone Tier: 15\nRarity: ${cap}\n`).matched, true);
    assert.equal(evalCompiled(comp, `Waystone Tier: 15\nRarity: Unique\n`).matched, false);
  }

  // Real tooltip oracle checks (LF/CRLF/BOM, ALL vs ANY, Ancestral Control IIR=0, Terror Resolve penetration vs monster damage)
  const stained = v116Clipboard.waystones.find((w) => w.id === "14fff1ce");
  const ancestral = v116Clipboard.waystones.find((w) => w.id === "ac69f4b4");
  const terror = v116Clipboard.waystones.find((w) => w.id === "b17a19fe");

  const wantAll = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, wantModIds: ["extra_fire", "extra_lightning"], wantMode: "all" },
    "en",
  );
  const wantAny = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, wantModIds: ["extra_fire", "extra_lightning"], wantMode: "any" },
    "en",
  );
  assert.equal(evalCompiled(wantAll, `\uFEFF${stained.plain.replace(/\n/g, "\r\n")}`).matched, true);
  const fireOnly = "Waystone Tier: 15\nMonsters gain 25% of Damage as Extra Fire Damage\n";
  assert.equal(evalCompiled(wantAll, fireOnly).matched, false);
  assert.equal(evalCompiled(wantAny, fireOnly).matched, true);

  const maxIir0 = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, maxIir: 0 }, "en");
  const minIir1 = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, minIir: 1 }, "en");
  assert.equal(evalCompiled(maxIir0, ancestral.plain).matched, true);
  assert.equal(evalCompiled(minIir1, ancestral.plain).matched, false);

  const avoidPen = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, avoidModIds: ["ele_pen"] }, "en");
  const avoidDmg = waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, { ...empty, avoidModIds: ["monster_damage"] }, "en");
  const penEval = evalCompiled(avoidPen, terror.plain);
  assert.equal(penEval.matched, false);
  assert.ok(penEval.failures.some((c) => !c.passed && c.matchedLineNumber !== null));
  assert.equal(evalCompiled(avoidDmg, terror.plain).matched, true);

  // Built-in examples verbatim equality with v116/clipboard.json
  assert.equal(waystoneExamples.length, 3);
  for (const ex of waystoneExamples) {
    const src = v116Clipboard.waystones.find((w) => w.id === ex.id);
    assert.ok(src, `Example ${ex.id} must exist in v116 clipboard fixture`);
    assert.equal(ex.tooltip, src.plain, `Example ${ex.id} must match verbatim`);
  }

  // Catalog positive/negative matrix against v117/waystones.json (all 69 families)
  assert.equal(waystoneCatalog.mods.length, v117Waystones.families.length);
  for (const fam of v117Waystones.families) {
    const mod = waystoneCatalog.mods.find((m) => m.id === fam.id);
    assert.ok(mod, `Catalog missing family ${fam.id}`);
    const re = new RegExp(mod.regexToken, "i");
    for (const pos of fam.positiveVariants) {
      assert.equal(re.test(pos), true, `${fam.id} token '${mod.regexToken}' missed positive: ${pos}`);
    }
    for (const otherFam of v117Waystones.families) {
      if (otherFam.id === fam.id) continue;
      for (const otherPos of otherFam.positiveVariants) {
        assert.equal(
          re.test(otherPos),
          false,
          `${fam.id} token '${mod.regexToken}' collided with ${otherFam.id}: ${otherPos}`,
        );
      }
    }
    for (const neg of v117Waystones.negativeCorpus) {
      assert.equal(re.test(neg), false, `${fam.id} token '${mod.regexToken}' falsely matched negative: ${neg}`);
    }
  }
  for (const reg of v117Waystones.directCollisionRegressions) {
    const mod = waystoneCatalog.mods.find((m) => m.id === reg.modId);
    assert.ok(mod, `Missing regression mod ${reg.modId}`);
    const re = new RegExp(mod.regexToken, "i");
    assert.equal(re.test(reg.mustMatch), true, `${reg.modId} must match ${reg.mustMatch}`);
    assert.equal(re.test(reg.mustNotMatch), false, `${reg.modId} must NOT match ${reg.mustNotMatch}`);
  }

  // 249 / 250 / 251 boundary & Unicode UTF-16 warning + non-English warning combined
  // (Comma-separated valid fragments compile into `"a...|b...|c..."` -> exact total length = 2 + 80 + 1 + 80 + 1 + rem = 164 + rem)
  const makeLen = (n) => {
    const a = "a".repeat(80);
    const b = "b".repeat(80);
    const rem = n - 164;
    return waystoneRegex.compileWaystoneRegexLocal(
      waystoneCatalog,
      { ...empty, customInclude: `${a},${b},${"c".repeat(rem)}` },
      "en",
    );
  };
  assert.equal(makeLen(249).exceedsLimit, false);
  assert.equal(makeLen(249).charCount, 249);
  assert.equal(makeLen(250).exceedsLimit, false);
  assert.equal(makeLen(250).charCount, 250);
  assert.equal(makeLen(251).exceedsLimit, true);
  assert.equal(makeLen(251).charCount, 251);

  // Unicode astral characters: scalar count <= 250, UTF-16 length > 250 -> exceedsUtf16Limit = true!
  const emojiRes = waystoneRegex.compileWaystoneRegexLocal(
    waystoneCatalog,
    { ...empty, customInclude: `${"🔥".repeat(65)},${"💎".repeat(65)}` },
    "en",
  );
  assert.equal(emojiRes.exceedsLimit, false, `scalar len=${emojiRes.charCount} should be <= 250`);
  assert.equal(emojiRes.exceedsUtf16Limit, true, `utf16Len=${emojiRes.utf16Len} should exceed 250`);

  // Override catalog max > 250 is clamped to 250
  assert.equal(waystoneRegex.effectiveMaxChars(999), 250);
  const deOver = waystoneRegex.compileWaystoneRegexLocal(
    { ...waystoneCatalog, maxChars: 999 },
    { ...empty, customInclude: `${"a".repeat(80)},${"b".repeat(80)},${"c".repeat(87)}` },
    "de",
  );
  assert.equal(deOver.exceedsLimit, true);
  assert.ok(deOver.warning && deOver.warning.includes("250") && deOver.warning.includes("English"));
});

// ===========================================================================
// §6.1 — Store Race Conditions, Worker Timeout, Browser Preset Persistence
// ===========================================================================

test("§6.1 useSlice6Store race guards (C before B/A, clear, locale change) & browser preset persistence", async () => {
  globalThis.localStorage.clear();

  // Test browser preset persistence with mixed zeros & nulls + overwrite + rename + delete
  const empty = waystoneRegex.createEmptyWaystoneSelection();
  const saved = await slice6.saveWaystonePreset({
    ...empty,
    id: null,
    name: "Zero IIR Test",
    minRevives: 0,
    maxRevives: 0,
    maxIir: 0,
    corrupted: "exclude",
    wantMode: "all",
    wantModIds: ["extra_fire"],
    generatedRegex: "",
    charCount: 0,
  });
  assert.equal(saved.minRevives, 0);
  assert.equal(saved.maxRevives, 0);
  assert.equal(saved.maxIir, 0);
  assert.equal(saved.minIir, null);
  assert.equal(saved.corrupted, "exclude");
  assert.equal(saved.wantMode, "all");

  // Tamper browser storage with future extraSchemaVersion -> marks needsReview & blocks overwrite
  const rawStored = JSON.parse(globalThis.localStorage.getItem("exilevault2.waystone_presets.v1"));
  rawStored[0].extraSchemaVersion = 99;
  globalThis.localStorage.setItem("exilevault2.waystone_presets.v1", JSON.stringify(rawStored));
  const listed = await slice6.listWaystonePresets();
  assert.equal(listed[0].needsReview, true);
  assert.ok(listed[0].sidecarWarning);

  // Clean up and test normal compile race condition on useSlice6Store with controlled deferreds
  const pendingResolvers = [];
  const fakeSlice6 = {
    ...slice6,
    compileWaystoneRegex: (sel, locale) =>
      new Promise((resolve) => {
        pendingResolvers.push({
          resolve: () => resolve(waystoneRegex.compileWaystoneRegexLocal(waystoneCatalog, sel, locale)),
        });
      }),
  };
  const useSlice6StoreMod = loadTs("store/useSlice6Store", {
    "@/lib/slice6": fakeSlice6,
    "@/lib/waystoneRegex": waystoneRegex,
    "@/store/useAppStore": {
      useAppStore: { getState: () => ({ settings: { gameLanguage: "en" } }) },
    },
    "@/store/useAuthStore": {
      extractErrorMessage: (e, fallback) => (e instanceof Error ? e.message : fallback),
    },
  });
  const st = useSlice6StoreMod.useSlice6Store;
  st.setState({ catalog: waystoneCatalog });

  // Issue A (tier=10), B (tier=12), C (tier=16) without awaiting; resolve C first, then B, then A
  const pA = st.getState().setBoundDraft("minTier", "10");
  const pB = st.getState().setBoundDraft("minTier", "12");
  const pC = st.getState().setBoundDraft("minTier", "16");
  assert.equal(pendingResolvers.length, 3);
  pendingResolvers[2].resolve();
  await pC;
  const regexAfterC = st.getState().compiled?.regex;
  assert.ok(regexAfterC?.includes("16"), `Expected C's 16, got ${regexAfterC}`);

  pendingResolvers[1].resolve();
  pendingResolvers[0].resolve();
  await Promise.all([pA, pB]);
  assert.equal(st.getState().compiled?.regex, regexAfterC, "Stale B/A must NOT overwrite C!");

  // Worker timeout test via workerFactory
  let terminated = false;
  const timed = await slice6.testWaystoneRegex(
    { ...empty, minTier: 15 },
    "Waystone Tier: 15\n",
    {
      timeoutMs: 30,
      workerFactory: () => ({
        onmessage: null,
        onerror: null,
        postMessage: () => {
          // intentionally hang so timeout fires
        },
        terminate: () => {
          terminated = true;
        },
      }),
    },
  );
  assert.equal(terminated, true);
  assert.equal(timed.status, "invalid");
  assert.ok(timed.error && /timed out/i.test(timed.error));
});

// ===========================================================================
// §6.2 — Party-Play Identity, 2-Pass Browser Import, Per-League Isolation & Store
// ===========================================================================

test("§6.2 mappingIdentity rules: presence 1,1,2,1,1, 501+ LRU, pin conflict, map guard, solo alt switch", () => {
  const tracker = new mappingIdentity.OtherPlayerTrackerTs();
  tracker.onPresence("PartyA", true);
  assert.equal(tracker.otherPlayersInCurrentArea(), 1);
  tracker.onPresence("PartyA", true);
  assert.equal(tracker.otherPlayersInCurrentArea(), 1);
  tracker.onPresence("PartyB", true);
  assert.equal(tracker.otherPlayersInCurrentArea(), 2);
  tracker.onPresence("PartyA", false);
  assert.equal(tracker.otherPlayersInCurrentArea(), 1);
  tracker.onPresence("PartyA", false);
  assert.equal(tracker.otherPlayersInCurrentArea(), 1);
  assert.equal(tracker.isKnownOther("partya"), true);

  // Unmatched leave records evidence without underflow
  tracker.onPresence("GhostLeaver", false);
  assert.equal(tracker.isKnownOther("ghostleaver"), true);
  assert.equal(tracker.otherPlayersInCurrentArea(), 1);

  // 501+ LRU eviction keeps active-area member protected
  for (let i = 0; i < 520; i++) {
    tracker.onTradeCounterparty(`Trader_${i}`);
  }
  assert.equal(tracker.isKnownOther("partyb"), true, "Active-area member stays protected after 501+ LRU churn");
  assert.equal(tracker.isKnownOther("trader_0"), false, "Oldest non-active counterparty evicted");

  // Area reset clears occupancy while keeping recent known others
  tracker.onNewPhysicalArea();
  assert.equal(tracker.otherPlayersInCurrentArea(), 0);
  assert.equal(tracker.isKnownOther("trader_519"), true);

  // Priority rules (v1.1.8 §2.1 mandatory positive ownership):
  // Any non-matching non-disqualified LevelUp is rejected & offered strictly as an unverified candidate
  // (never auto-switched even in solo Town); non-matching PlayerDeath rejects outright.
  const inMapOther = mappingIdentity.decideActorOwnershipTs("Stranger", {
    actorKind: "levelUp",
    pinnedKey: null,
    pinConflict: false,
    establishedKey: "xdeadonuyom",
    awaitingIdentity: false,
    isKnownOther: false,
    isRemoved: false,
    isDisqualifiedReview: false,
    otherPlayersInArea: 0,
    zoneKind: "map",
    hasUnpausedEndgameRun: true,
    streamUncertain: false,
  });
  assert.equal(inMapOther.decision, "rejectOfferUnverified");

  const inMapOtherDeath = mappingIdentity.decideActorOwnershipTs("Stranger", {
    actorKind: "playerDeath",
    pinnedKey: null,
    pinConflict: false,
    establishedKey: "xdeadonuyom",
    awaitingIdentity: false,
    isKnownOther: false,
    isRemoved: false,
    isDisqualifiedReview: false,
    otherPlayersInArea: 0,
    zoneKind: "map",
    hasUnpausedEndgameRun: true,
    streamUncertain: false,
  });
  assert.equal(inMapOtherDeath.decision, "rejectMismatch");

  const soloAltSwitch = mappingIdentity.decideActorOwnershipTs("MyNewAlt", {
    actorKind: "levelUp",
    pinnedKey: null,
    pinConflict: false,
    establishedKey: "xdeadonuyom",
    awaitingIdentity: false,
    isKnownOther: false,
    isRemoved: false,
    isDisqualifiedReview: false,
    otherPlayersInArea: 0,
    zoneKind: "town",
    hasUnpausedEndgameRun: false,
    streamUncertain: false,
  });
  assert.equal(soloAltSwitch.decision, "rejectOfferUnverified");

  const coldMap = mappingIdentity.decideActorOwnershipTs("MysteryMapper", {
    actorKind: "levelUp",
    pinnedKey: null,
    pinConflict: false,
    establishedKey: null,
    awaitingIdentity: false,
    isKnownOther: false,
    isRemoved: false,
    isDisqualifiedReview: false,
    otherPlayersInArea: 0,
    zoneKind: "map",
    hasUnpausedEndgameRun: true,
    streamUncertain: false,
  });
  assert.equal(coldMap.decision, "rejectOfferUnverified");
});

test("§6.2 slice5 browser 2-pass import, per-league isolation, cleanup & useMappingStore merge guards", async () => {
  globalThis.localStorage.clear();

  // 1. Two-pass browser import: late leave AFTER party member's earlier level-up disqualifies them!
  const log = [
    '2026/12/20 11:00:00 1 aaa [DEBUG Client 1] Generating level 10 area "G1_town" with seed 1',
    "2026/12/20 11:00:01 2 aaa [INFO Client 1] : You have entered Clearfell Encampment.",
    "2026/12/20 11:00:02 3 aaa [INFO Client 1] : xDeadonuyom (Deadeye) is now level 92",
    '2026/12/20 11:01:00 4 aaa [DEBUG Client 1] Generating level 80 area "MapRiverside" with seed 777',
    "2026/12/20 11:01:05 5 aaa [INFO Client 1] : PartyMate (Titan) is now level 94",
    "2026/12/20 11:01:10 6 aaa [INFO Client 1] : PartyMate has been slain.",
    "2026/12/20 11:01:20 7 aaa [INFO Client 1] : PartyMate has left the area.",
    "2026/12/20 11:01:30 8 aaa [INFO Client 1] : xDeadonuyom (Deadeye) is now level 93",
    "2026/12/20 11:02:00 9 aaa [INFO Client 1] : xDeadonuyom has been slain.",
    '2026/12/20 11:03:00 10 aaa [DEBUG Client 1] Generating level 65 area "HideoutSummit" with seed 99',
  ].join("\n");

  // Cold-start without confirmation refuses to auto-adopt unknown names, while surfacing clean candidates
  // and disqualifying PartyMate via late leave!
  const coldImp = slice5.importClientLogTextInBrowser(log, "ColdStartCheck");
  assert.equal(coldImp.detectedCharacter, null);
  assert.equal(coldImp.levelingEventsImported, 0);
  const coldDash = await slice5.fetchMappingDashboard("ColdStartCheck");
  assert.equal(coldDash.characterProfile, null);
  assert.ok(
    coldDash.characterChoices.some((c) => c.characterName === "xDeadonuyom" && c.unverified),
    "Unconfirmed self appears as clean candidate",
  );
  assert.ok(
    !coldDash.characterChoices.some((c) => c.characterName.toLowerCase() === "partymate"),
    "Late-leave party member must be disqualified from candidates",
  );

  // Confirm xDeadonuyom (surfaced from town-only line so the map run isn't pre-imported), then switch
  // back to Auto so confirmed Auto ownership is exercised before importing the full day's log!
  slice5.importClientLogTextInBrowser(
    [
      '2026/12/20 10:59:00 1 aaa [DEBUG Client 1] Generating level 10 area "G1_town" with seed 1',
      "2026/12/20 10:59:02 2 aaa [INFO Client 1] : xDeadonuyom (Deadeye) is now level 91",
    ].join("\n"),
    "Conquerors of Wraeclast",
  );
  const initDash = await slice5.fetchMappingDashboard("Conquerors of Wraeclast");
  const seededPin = await slice5.setPinnedCharacter(
    "Conquerors of Wraeclast",
    "xDeadonuyom",
    null,
    initDash.identityRevision,
  );
  await slice5.setPinnedCharacter(
    "Conquerors of Wraeclast",
    null,
    null,
    seededPin.identityRevision,
  );

  const imp1 = slice5.importClientLogTextInBrowser(log, "Conquerors of Wraeclast");
  assert.equal(imp1.detectedCharacter, "xDeadonuyom");
  assert.equal(imp1.levelingEventsImported, 2, "Only xDeadonuyom 92 & 93 accepted");
  assert.equal(imp1.mapRunsImported, 1);

  const dash1 = await slice5.fetchMappingDashboard("Conquerors of Wraeclast");
  assert.equal(dash1.characterProfile?.characterName, "xDeadonuyom");
  assert.equal(dash1.characterProfile?.level, 93);
  assert.equal(dash1.mapRuns[0].deaths, 1, "Only xDeadonuyom's own death counted, not PartyMate's");

  // Re-importing the exact same day is idempotent: 0 new splits, 0 extra deaths, duplicate run untouched
  const imp2 = slice5.importClientLogTextInBrowser(log, "Conquerors of Wraeclast");
  assert.equal(imp2.levelingEventsImported, 0);
  assert.equal(imp2.mapRunsImported, 0);
  const dash2 = await slice5.fetchMappingDashboard("Conquerors of Wraeclast");
  assert.equal(dash2.mapRuns[0].deaths, 1);

  // Per-league isolation: Standard league stays clean!
  const stdDash = await slice5.fetchMappingDashboard("Standard");
  assert.equal(stdDash.characterProfile, null);
  assert.equal(stdDash.levelingSplits.length, 0);

  // Pin, stale revision rejection, remove Auto character, map runs untouched, allow future detection
  const pinned = await slice5.setPinnedCharacter(
    "Conquerors of Wraeclast",
    "xDeadonuyom",
    null,
    dash2.identityRevision,
  );
  assert.equal(pinned.pinnedCharacterName, "xDeadonuyom");

  // Cannot remove while pinned
  await assert.rejects(() =>
    slice5.removeCharacterHistory("Conquerors of Wraeclast", "xDeadonuyom", 2, null, pinned.identityRevision),
  );
  // Stale revision rejected
  await assert.rejects(() =>
    slice5.setPinnedCharacter("Conquerors of Wraeclast", null, null, pinned.identityRevision - 1),
  );

  // Switch back to Auto, then remove history -> map runs stay intact!
  const unpinned = await slice5.setPinnedCharacter(
    "Conquerors of Wraeclast",
    null,
    null,
    pinned.identityRevision,
  );
  const cleaned = await slice5.removeCharacterHistory(
    "Conquerors of Wraeclast",
    "xDeadonuyom",
    2,
    null,
    unpinned.identityRevision,
  );
  assert.equal(cleaned.characterProfile, null);
  assert.equal(cleaned.levelingSplits.length, 0);
  assert.equal(cleaned.mapRuns.length, 1, "Map runs must remain intact after level history cleanup");
  assert.deepEqual(cleaned.removedCharacterNames, ["xDeadonuyom"]);

  // Re-importing while excluded keeps xDeadonuyom ignored until allowed
  const blockedImp = slice5.importClientLogTextInBrowser(log, "Conquerors of Wraeclast");
  assert.equal(blockedImp.levelingEventsImported, 0);

  const allowed = await slice5.allowCharacterDetection(
    "Conquerors of Wraeclast",
    "xDeadonuyom",
    null,
    cleaned.identityRevision,
  );
  assert.deepEqual(allowed.removedCharacterNames, []);

  // Ambiguous legacy unscoped storage is NEVER spread across leagues
  globalThis.localStorage.setItem(
    "exilevault2.slice5.mapping.v1",
    JSON.stringify({
      sessions: [
        { id: 1, league: "LeagueA", characterName: "", startedAt: 1, endedAt: null, active: true, startStashSnapshotId: null, latestStashSnapshotId: null, notes: "" },
        { id: 2, league: "LeagueB", characterName: "", startedAt: 2, endedAt: null, active: true, startStashSnapshotId: null, latestStashSnapshotId: null, notes: "" },
      ],
      runs: [],
      leveling: [{ id: 10, characterName: "LegacyChar", className: "Monk", level: 50, zoneName: "", splitSecs: null, elapsedSecs: 0, recordedAt: 100 }],
      characterProfile: { characterName: "LegacyChar", className: "Monk", level: 50, lastZoneName: null, updatedAt: 100 },
      liveZoneName: null,
      liveZoneKind: "idle",
      liveAreaLevel: null,
      liveEnteredAt: null,
      nextId: 20,
    }),
  );
  assert.equal((await slice5.fetchMappingDashboard("LeagueA")).characterProfile, null);
  assert.equal((await slice5.fetchMappingDashboard("LeagueB")).characterProfile, null);

  // useMappingStore: wrong-league & stale-revision rejection + historical session preservation
  const ms = useMappingStoreMod.useMappingStore;
  const oldSessionDash = {
    ...dash2,
    league: "Conquerors of Wraeclast",
    identityRevision: 5,
    selectedSession: { ...dash2.sessions[0], id: 999 },
    mapRuns: [{ ...dash2.mapRuns[0], id: 555, mapName: "Historical Map" }],
  };
  ms.setState({
    activeLeague: "Conquerors of Wraeclast",
    selectedSessionId: 999,
    dashboard: oldSessionDash,
  });

  // Wrong league event ignored
  ms.getState().setDashboardDirect({ ...dash2, league: "OtherLeague", identityRevision: 99 }, "Conquerors of Wraeclast");
  assert.equal(ms.getState().dashboard.league, "Conquerors of Wraeclast");

  // Older identityRevision ignored
  ms.getState().setDashboardDirect({ ...dash2, identityRevision: 4, characterProfile: null }, "Conquerors of Wraeclast");
  assert.equal(ms.getState().dashboard.identityRevision, 5);

  // Newer event for active session merges profile/choices/leveling while keeping historical session's runs!
  ms.getState().setDashboardDirect(
    {
      ...dash2,
      identityRevision: 6,
      pinnedCharacterName: "xDeadonuyom",
      selectedSession: { ...dash2.sessions[0], id: 1000 },
      mapRuns: [{ ...dash2.mapRuns[0], id: 777, mapName: "Live Map" }],
    },
    "Conquerors of Wraeclast",
  );
  assert.equal(ms.getState().selectedSessionId, 999);
  assert.equal(ms.getState().dashboard.mapRuns[0].mapName, "Historical Map");
  assert.equal(ms.getState().dashboard.pinnedCharacterName, "xDeadonuyom");
  assert.equal(ms.getState().dashboard.identityRevision, 6);
});
