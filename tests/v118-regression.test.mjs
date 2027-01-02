import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import ts from "typescript";
import * as zustand from "zustand";

const readJson = (rel) =>
  JSON.parse(readFileSync(new URL(rel, import.meta.url), "utf8"));

const pkgJson = readJson("../package.json");
const pkgLockJson = readJson("../package-lock.json");
const tauriConfJson = readJson("../src-tauri/tauri.conf.json");
const cargoTomlText = readFileSync(new URL("../src-tauri/Cargo.toml", import.meta.url), "utf8");
const layoutsJson = readJson("../data/stash_tab_layouts.json");
const localesManifest = readJson("../data/poe2_client_locales.json");
const uniqueIconManifest = readJson("../data/unique_icon_urls_poe2.json");
const tradeStatFamiliesManifest = readJson("../data/trade_stat_families.json");
const campaignData = readJson("../data/campaign_poe2.json");

const statsAppendix = readJson("../src-tauri/tests/fixtures/v118/stats_appendix.json");
const itemsAppendix = readJson("../src-tauri/tests/fixtures/v118/items_appendix.json");
const filtersV118 = readJson("../src-tauri/tests/fixtures/v118/filters_v118.json");
const vectors = readJson("../src-tauri/tests/fixtures/v118/vectors.json");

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
    assert.ok(name in modules, `Missing dependency: ${name} (in ${relSrcPath})`);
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
const memStorage = createMemoryStorage();
const listeners = new Map();
globalThis.localStorage = memStorage;
globalThis.window = {
  localStorage: memStorage,
  dispatchEvent: (ev) => {
    for (const fn of listeners.get(ev.type) ?? []) fn(ev);
    return true;
  },
  addEventListener: (type, fn) => {
    const arr = listeners.get(type) ?? [];
    arr.push(fn);
    listeners.set(type, arr);
  },
  removeEventListener: (type, fn) => {
    const arr = listeners.get(type) ?? [];
    listeners.set(type, arr.filter((x) => x !== fn));
  },
};
if (typeof globalThis.CustomEvent === "undefined") {
  globalThis.CustomEvent = class CustomEvent {
    constructor(type, init = {}) {
      this.type = type;
      this.detail = init.detail;
    }
  };
}

const clipboardLocales = loadTs("lib/clipboardLocales", {
  "../../data/poe2_client_locales.json": { default: localesManifest },
});
const clientLogLocales = loadTs("lib/clientLogLocales", {
  "../../data/poe2_client_locales.json": { default: localesManifest },
});
const clipboardParser = loadTs("lib/clipboardParser", {
  "@/lib/clipboardLocales": clipboardLocales,
});
const tradeStatFamilies = loadTs("lib/tradeStatFamilies", {
  "../../data/trade_stat_families.json": { default: tradeStatFamiliesManifest },
});
const modScorer = loadTs("lib/modScorer", {
  "@/lib/clipboardParser": clipboardParser,
  "@/lib/tradeStatFamilies": tradeStatFamilies,
});
const assetsLib = loadTs("lib/assets", {
  "@/lib/campaignIcons": { CAMPAIGN_REWARD_ICON_URLS: [] },
  "@/lib/classArt": { POE2_ACT_MAP_BACKGROUNDS: {} },
  "@/lib/tauri": { isTauriRuntime: () => false },
});
const priceCheck = loadTs("lib/priceCheck", {
  "../../data/unique_icon_urls_poe2.json": { default: uniqueIconManifest },
  "@/lib/assets": assetsLib,
  "@/lib/clipboardLocales": clipboardLocales,
  "@/lib/clipboardParser": clipboardParser,
  "@/lib/modScorer": modScorer,
  "@/lib/slice6": { detectDangerousWaystoneModsLocal: () => null },
  "@/lib/tauri": { isTauriRuntime: () => false },
  "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
  "@/lib/tradeStatFamilies": tradeStatFamilies,
  "@/store/useAppStore": {
    useAppStore: {
      getState: () => ({
        settings: {
          league: "Conquerors of Wraeclast",
          gameLanguage: "auto",
          developerMode: false,
          priceCheckAutoSelect: true,
        },
      }),
    },
  },
  "@/store/useEconomyStore": {
    categoryCacheKey: (l, c) => `${l}::${c}`,
    useEconomyStore: { getState: () => ({ categories: {}, loadCategory: async () => {} }) },
  },
});
const complexQuery = loadTs("lib/complexQuery", {
  "@/lib/clipboardLocales": clipboardLocales,
  "@/lib/clipboardParser": clipboardParser,
  "@/lib/priceCheck": priceCheck,
  "@/lib/tauri": { isTauriRuntime: () => false },
  "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
  "@/lib/tradeStatFamilies": tradeStatFamilies,
  "@/store/useEconomyStore": {
    categoryCacheKey: (l, c) => `${l}::${c}`,
    useEconomyStore: { getState: () => ({ categories: {}, ratesByLeague: {} }) },
  },
});
const mappingIdentity = loadTs("lib/mappingIdentity");
const classArt = loadTs("lib/classArt");
const updaterLib = loadTs("lib/updater", {
  "@/lib/tauri": { isTauriRuntime: () => false },
});

function buildResolverFromItemsAppendix() {
  const byLower = new Map();
  for (const grp of itemsAppendix.result) {
    for (const e of grp.entries) {
      if (e.flags?.unique && e.name) continue;
      const base = (e.type ?? "").trim();
      if (!base) continue;
      const tc = priceCheck.refineCategory(grp.id.toLowerCase(), base);
      byLower.set(base.toLowerCase(), {
        baseType: base,
        itemClass: grp.label || grp.id,
        tradeCategory: tc,
        uiCategory: grp.label || grp.id,
      });
    }
  }
  return {
    resolveBase: (b) => byLower.get(b.trim().toLowerCase()) ?? null,
    extractMagicBase: (full) => byLower.get(full.trim().toLowerCase()) ?? null,
  };
}

// ===========================================================================
// §1 — Query Weights, Total Rarity, Overlap Analysis & Listing Scorer (TS Parity)
// ===========================================================================

test("only elemental resistance gets a single modifier summary", () => {
  const ring = clipboardParser.parseFullPoe2ClipboardText(
    vectors.mixedRarityGoldRingClipboard, buildResolverFromItemsAppendix(),
  );
  priceCheck.annotateDevMods(ring, priceCheck.compileDevStatsIndex(statsAppendix), "en");
  ring.mods = ring.mods.filter(m => m.group === "explicit");
  const filters = priceCheck.buildDevSuggestedFilters(ring);
  assert.ok(filters.mods.some(m => m.statId === "explicit.stat_3917489142"));
  const { combinedMods } = modScorer.scoreItemDev(ring, null);
  assert.equal(combinedMods.length, 1);
  assert.equal(combinedMods[0].family, "ele_res");
  assert.equal(combinedMods[0].memberModIndices.length, 1);
  assert.equal(combinedMods[0].totalValue, 38);

  ring.mods = ring.mods.filter(m => m.statId === "explicit.stat_3917489142");
  assert.equal(ring.mods.length, 1);
  assert.deepEqual(modScorer.synthesizeSameStatMergesTs(ring, 0.1, modScorer.classifyPoe2Slot(ring)), []);
});

test("v1.1.8 §1: mixed-source Total Item Rarity, suppressor withholding, weight2, overlap & scorer", () => {
  const statsIndex = priceCheck.compileDevStatsIndex(statsAppendix);
  const resolver = buildResolverFromItemsAppendix();

  // 1. Mixed-source Gold Ring: 14% implicit + 26% explicit + 15% fractured + 8% rune = 63%
  const ring = clipboardParser.parseFullPoe2ClipboardText(
    vectors.mixedRarityGoldRingClipboard,
    resolver,
  );
  assert.ok(ring);
  priceCheck.annotateDevMods(ring, statsIndex, "en");

  const fracMod = ring.mods.find((m) => m.group === "fractured");
  assert.equal(fracMod.statId, "fractured.stat_3917489142");
  assert.equal(fracMod.matchedGroup, "fractured");
  assert.equal(fracMod.matchProvenance, "sameGroup");
  assert.equal(fracMod.explicitStatId, "explicit.stat_3917489142");

  const filters = priceCheck.buildDevSuggestedFilters(ring);
  const fracFilters = filters.mods.filter((m) => m.statId === "fractured.stat_3917489142");
  assert.equal(fracFilters.length, 1, "No fractured twin split in TS");
  assert.equal(fracFilters[0].useExplicitStat, true);
  assert.ok(!filters.mods.some((m) => m.isFracturedTwin));

  const merges = modScorer.synthesizeSameStatMergesTs(ring, 0.1, modScorer.classifyPoe2Slot(ring));
  const rarity = merges.find((c) => c.family === "item_rarity");
  assert.ok(rarity);
  assert.equal(rarity.totalValue, 63);
  assert.equal(rarity.min, 56);
  assert.deepEqual(
    rarity.statEntries.map((e) => e.id),
    [
      "explicit.stat_3917489142",
      "implicit.stat_3917489142",
      "rune.stat_3917489142",
      "enchant.stat_3917489142",
    ],
  );

  // Suppressor withholds automatic Total Item Rarity
  const sup = clipboardParser.parseFullPoe2ClipboardText(
    vectors.suppressorRarityClipboard,
    resolver,
  );
  priceCheck.annotateDevMods(sup, statsIndex, "en");
  const supMerges = modScorer.synthesizeSameStatMergesTs(sup, 0.1, modScorer.classifyPoe2Slot(sup));
  assert.ok(!supMerges.some((c) => c.family === "item_rarity"));

  // Unique display-only total
  const uniq = clipboardParser.parseFullPoe2ClipboardText(
    vectors.uniqueRarityClipboard,
    resolver,
  );
  priceCheck.annotateDevMods(uniq, statsIndex, "en");
  const uniqSig = modScorer.scoreItemDev(uniq, null);
  const uniqRarity = (uniqSig.combinedMods ?? []).find((c) => c.family === "item_rarity");
  assert.ok(uniqRarity);
  assert.equal(uniqRarity.totalValue, 65);
  assert.equal(uniqRarity.enabled, false);

  // Overlap analysis & absolute-weight compiler (positive delta vs gated negative delta)
  const overlapGrp = {
    type: "weight",
    min: 10,
    max: null,
    disabled: false,
    filters: [
      { id: "explicit.stat_3917489142", min: null, max: null, weight: 2, disabled: false },
      { id: "fractured.stat_3917489142", min: null, max: null, weight: 4, disabled: false },
    ],
  };
  const analysis = tradeStatFamilies.analyzeWeightedGroup(overlapGrp);
  assert.equal(analysis.overlaps.length, 1);
  assert.equal(analysis.overlaps[0].verified, true);
  assert.equal(analysis.overlaps[0].overlappingSubtypes[0].effectiveWeight, 6);

  const posRows = tradeStatFamilies.compileAbsoluteFamilyWeights({
    familyId: "item_rarity",
    groupType: "weight",
    explicitWeight: 2,
    subtypeWeights: { fractured: 6 },
    independentWeights: {},
  });
  assert.ok(posRows.some((r) => r.id === "fractured.stat_3917489142" && r.weight === 4));
  assert.throws(() =>
    tradeStatFamilies.compileAbsoluteFamilyWeights({
      familyId: "item_rarity",
      groupType: "weight",
      explicitWeight: 3,
      subtypeWeights: { fractured: 1 },
      independentWeights: {},
    }),
  );

  // Complex query weight2 round-trip + overlap scoring + shifted hash protection + unknown vs negative
  const weight2Doc = {
    name: null,
    typeName: "Gold Ring",
    typeDiscriminator: null,
    status: "available",
    sort: { "statgroup.0": "desc" },
    filters: {},
    stats: [
      {
        type: "weight2",
        min: 0,
        max: null,
        disabled: false,
        filters: [
          { id: "explicit.stat_3917489142", min: null, max: null, weight: 2, option: null, disabled: false },
          { id: "fractured.stat_3917489142", min: null, max: null, weight: 4, option: null, disabled: false },
          { id: "implicit.stat_3917489142", min: null, max: null, weight: 0, option: null, disabled: false },
        ],
      },
    ],
  };
  const wire = complexQuery.serializeComplexQueryLocal(weight2Doc);
  assert.equal(wire.query.stats[0].type, "weight2");
  assert.equal(wire.query.stats[0].value.min, 0);
  assert.equal(wire.query.stats[0].filters[2].value.weight, 0);
  const rt = complexQuery.parseTrade2RawJsonLocal(JSON.stringify(wire));
  assert.equal(rt.stats[0].type, "weight2");
  assert.equal(rt.stats[0].filters[2].weight, 0);

  // Live overlap math parity: (22 + 16)*2 + 16*4 + 14*0 = 140
  const sOverlap = complexQuery.computeDevWeightedScores(
    vectors.sanitizedListings.fracturedOverlapListing,
    weight2Doc,
    statsIndex,
    false,
  );
  assert.equal(sOverlap.primaryScore, 140);

  // Shifted hash offset must NEVER score +85 Life as 85% Rarity
  const rarityOnlyDoc = {
    name: null,
    typeName: null,
    typeDiscriminator: null,
    status: "available",
    sort: {},
    filters: {},
    stats: [
      {
        type: "weight",
        min: 10,
        max: null,
        disabled: false,
        filters: [{ id: "explicit.stat_3917489142", min: null, max: null, weight: 1, option: null, disabled: false }],
      },
    ],
  };
  const sShift = complexQuery.computeDevWeightedScores(
    vectors.sanitizedListings.shiftedHashIndexListing,
    rarityOnlyDoc,
    statsIndex,
    false,
  );
  assert.notEqual(sShift.primaryScore, 85);

  // Locale decimal comma & negative vs unknown
  assert.equal(
    complexQuery.computeDevWeightedScores(
      vectors.sanitizedListings.localeDecimalSumListing,
      rarityOnlyDoc,
      statsIndex,
      true,
    ).primaryScore,
    54.5,
  );
  assert.equal(
    complexQuery.computeDevWeightedScores(
      vectors.sanitizedListings.negativeSumListing,
      rarityOnlyDoc,
      statsIndex,
      false,
    ).primaryScore,
    -12.5,
  );
  assert.equal(
    complexQuery.computeDevWeightedScores(
      vectors.sanitizedListings.unknownScoreListing,
      rarityOnlyDoc,
      statsIndex,
      false,
    ).primaryScore,
    null,
  );
  assert.equal(
    complexQuery.computeDevWeightedScores(
      vectors.sanitizedListings.trueZeroScoreListing,
      rarityOnlyDoc,
      statsIndex,
      false,
    ).primaryScore,
    0,
  );
});

// ===========================================================================
// §2 — Positive Ownership, Class Freshness & Scoped Class Splash Art (v2)
// ===========================================================================

test("v1.1.8 §2: classArt normalization (Witch/Witchhunter, Lich, Master-at-Arms) & v2 scoped override", () => {
  memStorage.clear();

  // 1. All 10 base classes + 25 ascendancies + Unicode/hyphen cases + no reverse-substring bug!
  for (const tc of vectors.classArtCases) {
    const resolved = classArt.resolveCharacterArt(tc.input);
    if (tc.expectedKey === null) {
      assert.equal(resolved.isNeutral, true, `${tc.input} should use neutral fallback`);
      assert.equal(resolved.displayLabel, tc.input, `${tc.input} preserves original display text`);
    } else {
      assert.equal(resolved.canonicalId, tc.expectedKey, `Input ${tc.input} resolved to ${resolved.canonicalId}`);
      if (tc.notKey) {
        assert.notEqual(resolved.canonicalId, tc.notKey);
      }
    }
  }
  for (const entry of [...classArt.POE2_BASE_CLASSES, ...classArt.POE2_ASCENDANCIES]) {
    const r = classArt.resolveCharacterArt(entry.name);
    assert.equal(r.canonicalId, entry.id, `Self-resolution failed for ${entry.name}`);
  }

  // 2. Legacy sticky v1 global override is ignored & cleaned on migration (never hijacks current character!)
  memStorage.setItem("exilevault2.class_override.v1", "Mercenary");
  const pWitch = classArt.resolveCharacterPortrait({
    league: "Conquerors of Wraeclast",
    characterName: "MyWitch",
    observedClassName: "Witch",
  });
  assert.equal(pWitch.canonicalId, "witch", "Stale v1 override must NOT hijack Witch!");
  assert.equal(pWitch.mode, "auto");
  assert.equal(memStorage.getItem("exilevault2.class_override.v1"), null, "v1 key cleaned up");

  // 3. Scoped v2 manual override stays active for same character + same observed class,
  //    but auto-invalidates on character switch, ascendancy class change, or Auto reset!
  classArt.setScopedClassOverride("Blood Mage", {
    league: "Conquerors of Wraeclast",
    characterName: "MyWitch",
    observedClassName: "Witch",
  });
  const manualSame = classArt.resolveCharacterPortrait({
    league: "Conquerors of Wraeclast",
    characterName: "MyWitch",
    observedClassName: "Witch",
  });
  assert.equal(manualSame.mode, "manual");
  assert.equal(manualSame.canonicalId, "blood mage");

  // Ascendancy changes Witch -> Infernalist -> v2 override auto-invalidates and shows Infernalist!
  const ascended = classArt.resolveCharacterPortrait({
    league: "Conquerors of Wraeclast",
    characterName: "MyWitch",
    observedClassName: "Infernalist",
  });
  assert.equal(ascended.mode, "auto");
  assert.equal(ascended.canonicalId, "infernalist");

  // Re-save override for MyWitch, then switch character -> MyAlt (Monk) NEVER inherits MyWitch's override!
  classArt.setScopedClassOverride("Lich", {
    league: "Conquerors of Wraeclast",
    characterName: "MyWitch",
    observedClassName: "Infernalist",
  });
  const switched = classArt.resolveCharacterPortrait({
    league: "Conquerors of Wraeclast",
    characterName: "MyAlt",
    observedClassName: "Monk",
  });
  assert.equal(switched.mode, "auto");
  assert.equal(switched.canonicalId, "monk");

  // No profile -> neutral art, zero carryover
  const empty = classArt.resolveCharacterPortrait({
    league: "Conquerors of Wraeclast",
    characterName: null,
    observedClassName: null,
  });
  assert.equal(empty.isNeutral, true);
  assert.equal(empty.mode, "auto");

  // Denied localStorage never throws
  const origLS = globalThis.localStorage;
  globalThis.localStorage = {
    getItem() { throw new Error("SecurityError"); },
    setItem() { throw new Error("SecurityError"); },
    removeItem() { throw new Error("SecurityError"); },
  };
  globalThis.window.localStorage = globalThis.localStorage;
  try {
    const safe = classArt.resolveCharacterPortrait({
      league: "Conquerors of Wraeclast",
      characterName: "SafeChar",
      observedClassName: "Witch",
    });
    assert.equal(safe.canonicalId, "witch");
  } finally {
    globalThis.localStorage = origLS;
    globalThis.window.localStorage = origLS;
  }
});

test("v1.1.8 §2: mandatory positive ownership & class freshness in TS mappingIdentity", () => {
  for (const zk of ["town", "campaign", "hideout", "map"]) {
    const dec = mappingIdentity.decideActorOwnershipTs("Stranger", {
      actorKind: "levelUp",
      pinnedKey: null,
      pinConflict: false,
      establishedKey: null,
      awaitingIdentity: false,
      isKnownOther: false,
      isRemoved: false,
      isDisqualifiedReview: false,
      otherPlayersInArea: 0,
      zoneKind: zk,
      hasUnpausedEndgameRun: false,
      streamUncertain: false,
    });
    assert.equal(dec.decision, "rejectOfferUnverified");
  }
  assert.equal(
    mappingIdentity.shouldReplaceClassObservationTs("Witch", 1000, 3, "Blood Mage", 1050, 3),
    true,
  );
  assert.equal(
    mappingIdentity.shouldReplaceClassObservationTs("Blood Mage", 1050, 3, "Witch", 1000, 3),
    false,
  );
  assert.equal(
    mappingIdentity.shouldReplaceClassObservationTs("Blood Mage", 1050, 3, "", 2000, 3),
    false,
  );
});

// ===========================================================================
// §3 — Currency Layout v3.2.0 Verification (TS Side)
// ===========================================================================

test("v1.1.8 §3: Currency ref, 24 patches & 37 refined slots", () => {
  assert.equal(layoutsJson.version, "3.2.1");
  assert.equal(layoutsJson.tabs.length, 10);
  const cur = layoutsJson.tabs.find((t) => t.tabKey === "currency");
  assert.equal(cur.devRefFile, "v1_0_1_currency.jpg");
  assert.equal(cur.fingerprintPatches.length, 24);
  assert.equal(cur.subTabs[0].devRefFile, "v1_0_1_currency.jpg");
  assert.equal(cur.subTabs[0].fingerprintPatches.length, 0);
  assert.equal(cur.subTabs[0].slots.length, 37);
  const alch = cur.subTabs[0].slots.find((s) => s.slotId === "cur_alchemy");
  const chance = cur.subTabs[0].slots.find((s) => s.slotId === "cur_chance");
  assert.equal(alch.nx, 0.348306);
  assert.equal(chance.nx, 0.348306);
});

test("stash hover clears the whole overlapping badge and leaves distant prices visible", () => {
  const { activeStashHover, stashBadgeObscured } = loadTs("lib/stash", {
    "../../data/stash_tab_layouts.json": { default: layoutsJson },
    "@/lib/clipboardParser": clipboardParser,
    "@/lib/economy": {},
    "@/lib/tauri": { isTauriRuntime: () => false },
  });
  const currency = layoutsJson.tabs.find((tab) => tab.tabKey === "currency").subTabs[0];
  const slot = (name) => currency.slots.find((s) => s.itemName === name);
  const tab = { tabKey: "currency", activeSubTab: currency.subTabKey };
  const hover = {
    tabKey: tab.tabKey,
    subTabKey: tab.activeSubTab,
    slotId: slot("Exalted Orb").slotId,
    description: { left: 0, top: 0.06, width: 0.24, height: 0.29 },
  };
  assert.equal(activeStashHover(tab, hover, false), hover);
  assert.equal(stashBadgeObscured(slot("Exalted Orb"), hover), true);
  assert.equal(stashBadgeObscured(slot("Orb of Augmentation"), hover), true);
  assert.equal(stashBadgeObscured(slot("Perfect Regal Orb"), hover), true);
  assert.equal(stashBadgeObscured(slot("Divine Orb"), hover), false);
  assert.equal(stashBadgeObscured(slot("Chaos Orb"), hover), false);
  assert.equal(activeStashHover(tab, hover, true), null);
  assert.equal(activeStashHover(tab, null, false), null);
  assert.equal(activeStashHover({ ...tab, tabKey: "abyss" }, hover, false), null);
  assert.equal(activeStashHover({ ...tab, activeSubTab: "other" }, hover, false), null);
});

test("Idol overlay centres all five rows on the 2000×1125 stash pane", () => {
  const socketables = layoutsJson.tabs.find((t) => t.tabKey === "socketables");
  const { slots } = socketables.subTabs.find((s) => s.subTabKey === "idols");
  assert.deepEqual(slots.slice(8, 15).map((s) => s.itemName), [
    "Stag Idol", "Rabbit Idol", "Fox Idol", "Panther Idol", "Stoat Idol", "Hawk Idol", "Bat Idol",
  ]);
  const { normXByH, normYByH, normHByH } = layoutsJson.canonicalFrame;
  let index = 0;
  for (const [y, count] of [[261, 8], [346, 7], [466, 7], [586, 7], [705, 3]]) {
    for (let col = 0; col < count; col++) {
      const slot = slots[index++];
      const x = 347 + (col - (count - 1) / 2) * 70.25;
      const cx = (normXByH + (slot.nx + slot.nw / 2) * normHByH) * 1125;
      const cy = (normYByH + (slot.ny + slot.nh / 2) * normHByH) * 1125;
      assert.ok(Math.abs(cx - x) < 1 && Math.abs(cy - y) < 1, slot.itemName);
    }
  }
  assert.equal(slots.length, index);
});

// ===========================================================================
// §4 — Live 1.0.1 Appendix Sweep (All 164 Stats, All 68 Items, Discriminator, Routing)
// ===========================================================================

test("v1.1.8 §4: all 164 incoming/changed 1.0.1 stats, 68 items, discriminator & exchange routing", () => {
  const statsIndex = priceCheck.compileDevStatsIndex(statsAppendix);
  const resolver = buildResolverFromItemsAppendix();

  // 1. All 164 Appendix stats: 159 exact, 5 expected ambiguous, 0 wrong winners!
  const expectedAmbig = new Set([
    "explicit.stat_4265906483",
    "explicit.stat_2954116742|1155",
    "crafted.stat_2954116742|1155",
    "explicit.stat_2954116742|19183",
    "crafted.stat_2954116742|19183",
  ]);
  const appSet = new Set(statsAppendix.appendixIds);
  let exact = 0;
  let ambig = 0;
  const wrong = [];

  for (const grp of statsAppendix.result) {
    const gNorm = grp.id.toLowerCase() === "augment" ? "rune" : grp.id.toLowerCase();
    for (const entry of grp.entries) {
      if (!appSet.has(entry.id)) continue;
      let val = 71;
      const synth = entry.text.replace(/#/g, () => {
        const cur = val;
        val += 2;
        return String(cur);
      });
      const out = priceCheck.matchDevStatDetailed(statsIndex, synth, gNorm, "", false);
      if (out.kind === "matched") {
        if (out.match.statId === entry.id) exact += 1;
        else wrong.push(`${entry.id} -> ${out.match.statId}`);
      } else if (out.kind === "ambiguous") {
        ambig += 1;
        assert.ok(out.alternatives.some((a) => a.statId === entry.id));
        assert.ok(expectedAmbig.has(entry.id), `Unexpected ambiguity: ${entry.id}`);
      } else {
        wrong.push(`UNMATCHED ${entry.id}`);
      }
    }
  }
  assert.deepEqual(wrong, []);
  assert.equal(exact, 159);
  assert.equal(ambig, 5);

  // 2. Price filter option `exalted_chaos_divine` + type.discriminator lossless round-trip
  const tradeGrp = filtersV118.result.find((g) => g.id === "trade_filters");
  const priceField = tradeGrp.filters.find((f) => f.id === "price");
  assert.ok(priceField.option.options.some((o) => o.id === "exalted_chaos_divine"));

  const discDoc = {
    name: "Pragmatism",
    typeName: "Runemastered Explorer Armour",
    typeDiscriminator: "legacy",
    status: "any",
    sort: { price: "asc" },
    filters: {
      trade_filters: {
        disabled: false,
        filters: { price: { min: 2, max: null, option: "exalted_chaos_divine", input: null } },
      },
    },
    stats: [{ type: "and", min: null, max: null, disabled: false, filters: [] }],
  };
  const wire = complexQuery.serializeComplexQueryLocal(discDoc);
  assert.deepEqual(wire.query.type, {
    option: "Runemastered Explorer Armour",
    discriminator: "legacy",
  });
  assert.equal(wire.query.filters.trade_filters.filters.price.option, "exalted_chaos_divine");
  const back = complexQuery.parseTrade2RawJsonLocal(JSON.stringify(wire));
  assert.equal(back.typeName, "Runemastered Explorer Armour");
  assert.equal(back.typeDiscriminator, "legacy");

  // 3. All key 1.0.1 Appendix bases refine accurately
  assert.equal(priceCheck.refineCategory("armour", "Runemastered Deified Crest Shield"), "armour.shield");
  assert.equal(priceCheck.refineCategory("armour", "Runemastered Laminate Buckler"), "armour.buckler");
  assert.equal(priceCheck.refineCategory("weapon", "Construct Hammer"), "weapon.onemace");
  assert.equal(priceCheck.refineCategory("weapon", "Runeforged Glass Shank"), "weapon.dagger");
  assert.equal(priceCheck.refineCategory("weapon", "Runeforged Crone Knife"), "weapon.dagger");
  assert.equal(priceCheck.refineCategory("map", "Irradiated Tablet"), "map.tablet");
  assert.equal(priceCheck.refineCategory("currency", "Bat Idol"), "currency.idol");
  assert.equal(priceCheck.refineCategory("currency", "Lesser Charging Rune"), "currency.rune");

  // 4. All 17 routing cases match Rust in strict lockstep
  for (const tc of vectors.routingCases) {
    const parsed = clipboardParser.parseFullPoe2ClipboardText(tc.clipboard, resolver);
    assert.ok(parsed, `Failed to parse ${tc.name}`);
    assert.equal(parsed.tradeCategory, tc.expectedCategory, `Wrong tradeCategory for ${tc.name}`);
    const exSlug = priceCheck.inferDevExchangeCategory(parsed);
    if (tc.expectExchange) {
      assert.equal(priceCheck.isEquipmentItemTs(parsed), false);
      assert.equal(exSlug, tc.expectedExchangeSlug, `Wrong exchange slug for ${tc.name}`);
    } else {
      assert.equal(exSlug, null, `${tc.name} MUST NOT divert to exchange (${exSlug})`);
    }
  }
});

// ===========================================================================
// §5 — Version 1.2.1 Sync Parity
// ===========================================================================

test("v1.2.1 §5: strict 1.2.1 version sync across manifests, locks, and fallbacks", async () => {
  assert.equal(pkgJson.version, "1.2.1");
  assert.equal(pkgLockJson.version, "1.2.1");
  assert.equal(pkgLockJson.packages[""].version, "1.2.1");
  assert.equal(tauriConfJson.version, "1.2.1");
  assert.match(cargoTomlText, /^version\s*=\s*"1\.2\.1"/m);
  const upd = await updaterLib.checkForAppUpdates();
  assert.equal(upd.currentVersion, "1.2.1");
  assert.equal(upd.releaseName, "ExileVault II v1.2.1");
});
