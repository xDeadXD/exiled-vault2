import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import ts from "typescript";
import * as zustand from "zustand";

// Run the app's parser and Zustand stores in Node, supplying the desktop bridge at the boundary.
function load(path, imports = {}) {
  const source = readFileSync(new URL("../src/" + path + ".ts", import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  });
  const exports = {};
  const modules = {
    zustand,
    "@/lib/errors": { sanitizeUserError: (error) => error.message },
    ...imports,
  };
  new Function("exports", "require", outputText)(exports, (name) => {
    assert.ok(name in modules, "Missing dependency " + name);
    return modules[name];
  });
  return exports;
}

const parser = load("lib/clipboardParser");
const fixtures = JSON.parse(readFileSync(
  new URL("../src-tauri/tests/fixtures/poe2_v1_32_items.json", import.meta.url), "utf8",
));
function quick(id, extra = "") {
  const text = fixtures.find((fx) => fx.id === id).clipboard + extra;
  return {
    parsedItem: parser.parseFullPoe2ClipboardText(text),
    suggestedFilters: { mods: [], combinedMods: [] },
    couldValue: { modScores: [], selectedProperties: [], selectedModIndices: [], combinedMods: [] },
    canUseWeightedSum: false,
    shouldAutoSearch: true,
    quickValuation: null,
  };
}

function priceStore(parsePriceCheckItem, pendingSearch) {
  const searches = [];
  const { usePriceCheckStore } = load("store/usePriceCheckStore", {
    "@/lib/clipboardParser": parser,
    "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
    "@/lib/priceCheck": {
      parsePriceCheckItem,
      cancelPriceCheckSearch: async () => {},
      listPriceCheckHistory: async () => [],
      executePriceCheckSearch: async (req) => {
        searches.push(req);
        return pendingSearch ?? { listings: [] };
      },
    },
  });
  return { state: usePriceCheckStore.getState, searches };
}

test("Exact and Broad isolate support sockets and retain exceptional crafting bounds", async () => {
  const gem = quick("non_05_skill_gem_hi");
  const mask = quick("craft_03_exceptional_base", "\nSockets: S S");
  assert.equal(gem.parsedItem.sockets, null);
  assert.equal(gem.parsedItem.gemSockets, 4);
  assert.equal(mask.parsedItem.sockets, 2);
  assert.equal(mask.parsedItem.gemSockets, null);
  const bounds = { minQuality: 23, minItemLevel: 82, minSockets: 2, maxSockets: 2 };
  Object.assign(mask.suggestedFilters, bounds);
  const { state, searches } = priceStore((_, key) => key === "gem" ? gem : mask);
  for (const key of ["gem", "mask"]) {
    await state().parseAndCheck("A", key, false);
    for (const preset of ["exact_match", "broad_10"]) {
      await state().applyPreset("A", preset);
      const { filters } = searches.at(-1);
      if (key === "gem") {
        assert.equal(filters.minGemSockets, 4);
        assert.equal(filters.minSockets, null);
        assert.equal(filters.maxSockets, null);
      } else {
        assert.equal(filters.matchBaseType, true);
        for (const [name, value] of Object.entries(bounds)) assert.equal(filters[name], value);
      }
    }
  }
});

test("anonymous Count rows relax the visible bound and direct totals keep their ranges", async () => {
  const result = quick("acc_01_breach_ring");
  const row = {
    id: "attack", memberModIndices: [0, 1], statEntries: [{ id: "a" }, { id: "b" }],
    mode: "weight", enabled: true, countMin: 2, perStatMin: 10, totalValue: 60, min: 54, max: 70,
  };
  result.couldValue.combinedMods = [
    row, { ...row, id: "merge", isSameStatMerge: true },
    { ...row, id: "total", pseudoStatId: "pseudo.total" },
  ];
  result.autoSelectEnabled = true;
  const { state, searches } = priceStore(() => result);
  await state().parseAndCheck("A", "");
  const [attack, merge, total] = searches[0].filters.combinedMods;
  assert.equal(attack.mode, "count");
  assert.equal(merge.mode, "count");
  assert.equal(attack.min, null);
  assert.equal(attack.max, null);
  assert.equal(total.mode, "weight");
  assert.equal(total.max, 70);
  state().updateCombinedMod("attack", { perStatMin: 20, countMin: 1 }, null);
  state().relaxAllFilters(0.1, null);
  assert.equal(state().filters.combinedMods[0].perStatMin, 18);
  assert.equal(state().filters.combinedMods[0].countMin, 1);
  await state().applyPreset("A", "broad_10");
  assert.equal(searches.at(-1).filters.combinedMods[0].perStatMin, 9);
  result.canUseWeightedSum = true;
  await state().parseAndCheck("A", "");
  assert.equal(searches.at(-1).filters.combinedMods[0].mode, "weight");
});

test("dismissal invalidates pending parse and suppresses its automatic search", async () => {
  const pending = Promise.withResolvers();
  const { state, searches } = priceStore(() => pending.promise);
  const parse = state().parseAndCheck("A", "");
  state().resetSession();
  pending.resolve(quick("acc_01_breach_ring"));
  await parse;
  assert.equal(state().parsedItem, null);
  assert.equal(searches.length, 0);
});

test("dismissal ignores a late search result", async () => {
  const pending = Promise.withResolvers();
  const { state, searches } = priceStore(() => quick("acc_01_breach_ring"), pending.promise);
  const parse = state().parseAndCheck("A", "");
  await Promise.resolve();
  assert.equal(searches.length, 1);
  state().resetSession();
  pending.resolve({ listings: [{}] });
  await parse;
  assert.equal(state().result, null);
  assert.equal(state().searching, false);
});

test("a failed parse cannot leave the previous Exchange card covering the error", async () => {
  const { state } = priceStore((_, key) => {
    if (key === "bad") throw new Error("Invalid item");
    return { ...quick("acc_01_breach_ring"), quickValuation: { isExchangeFastPath: true } };
  });
  await state().parseAndCheck("A", "first", false);
  assert.ok(state().quickValuation);
  await state().parseAndCheck("A", "bad");
  assert.equal(state().error, "Invalid item");
  for (const key of ["parsedItem", "quickValuation", "result", "filters", "initialSuggestedFilters"]) {
    assert.equal(state()[key], null);
  }
});

test("jump and warm refresh cached rows only for the matching league and ignore late results", async () => {
  const requests = [];
  const { useEconomyStore: store } = load("store/useEconomyStore", {
    "@/lib/assets": {},
    "@/lib/economy": {
      fetchEconomyCategory: (...args) => {
        const pending = Promise.withResolvers();
        requests.push({ args, ...pending });
        return pending.promise;
      },
    },
  });
  const old = { fetchedAt: 1, rates: {} };
  const fresh = { fetchedAt: 2, rates: {} };
  store.setState({ categories: { "A::runes": old, "B::runes": old } });
  store.getState().jumpToItem("A", "runes", "Rune");
  store.getState().refreshWarmedLeague("A");
  assert.deepEqual(requests.map((r) => r.args), [["A", "runes", false], ["A", "runes", false]]);
  requests[1].resolve(fresh);
  await Promise.resolve();
  requests[0].resolve(old);
  await Promise.resolve();
  assert.equal(store.getState().categories["A::runes"], fresh);
  assert.equal(store.getState().categories["B::runes"], old);
});
