import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as React from "react";
import { createRoot } from "react-dom/client";
import ts from "typescript";
import * as zustand from "zustand";

// Run the app's parser and Zustand stores in Node, supplying the desktop bridge at the boundary.
function load(path, imports = {}) {
  const fileName = path.endsWith(".tsx") ? path : path + ".ts";
  const source = readFileSync(new URL("../src/" + fileName, import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(source, {
    fileName,
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
      jsx: ts.JsxEmit.ReactJSX,
    },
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

const localesJson = JSON.parse(readFileSync(
  new URL("../data/poe2_client_locales.json", import.meta.url), "utf8",
));
const clipboardLocales = load("lib/clipboardLocales", {
  "../../data/poe2_client_locales.json": { default: localesJson },
});
const parser = load("lib/clipboardParser", {
  "@/lib/clipboardLocales": clipboardLocales,
});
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
    "@/lib/clipboardLocales": clipboardLocales,
    "@/lib/clipboardParser": parser,
    "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
    "@/lib/priceCheck": {
      parsePriceCheckItem,
      cancelPriceCheckSearch: async () => {},
      listPriceCheckHistory: async () => [],
      executePriceCheckSearch: async (req) => {
        searches.push(req);
        return pendingSearch ?? { listings: [], fetchedCount: 0, totalMatches: 0 };
      },
    },
  });
  return { state: usePriceCheckStore.getState, searches, usePriceCheckStore };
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
  await state().parseAndCheck("A", "fixture");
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
  await state().parseAndCheck("A", "fixture");
  assert.equal(searches.at(-1).filters.combinedMods[0].mode, "weight");
});

// Use the real popup and store, with the visual components stubbed out for Node.
function loadPriceCheckPopup(usePriceCheckStore, renderElement) {
  return load("components/pricecheck/PriceCheckPopup.tsx", {
    react: React,
    "react/jsx-runtime": { jsx: renderElement, jsxs: renderElement },
    "lucide-react": {},
    "@/components/poe2": {},
    "@/components/poe2/pricecheck.css": {},
    "@/components/economy/CurrencyConverterWidget": {},
    "@/components/items/PoEItemNameplate": {},
    "@/components/items/PoEItemTooltip": { rarityTextClass: () => "" },
    "@/components/pricecheck/CurrencyExchangeCard": {},
    "@/components/pricecheck/ModHoverCard": {},
    "@/components/ui/AssetImage": {},
    "@/components/ui/CurrencyPill": {},
    "@/components/ui/FlatSelect": {},
    "@/lib/clipboardLocales": clipboardLocales,
    "@/lib/complexQuery": {},
    "@/lib/formatPrice": {},
    "@/lib/priceCheck": {},
    "@/lib/tauri": { isTauriRuntime: () => true },
    "@/store/useAppStore": { useAppStore: (select) => select({ settings: { developerMode: false } }) },
    "@/store/useComplexQueryStore": {},
    "@/store/useEconomyStore": {
      categoryCacheKey: () => "currency",
      useEconomyStore: (select) => select({ categories: {}, loadCategory: () => {} }),
    },
    "@/store/usePriceCheckStore": { usePriceCheckStore },
  }).PriceCheckPopup;
}

function mountPriceCheckPopup(t, usePriceCheckStore) {
  let pasteVisible = false;
  const PriceCheckPopup = loadPriceCheckPopup(usePriceCheckStore, (type) => {
    if (type === "textarea") pasteVisible = true;
    return null;
  });

  const doc = new EventTarget();
  globalThis.window = {
    document: doc,
    HTMLIFrameElement: class {},
    innerWidth: 1280,
    innerHeight: 800,
    setInterval,
    clearInterval,
  };
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  const root = createRoot(Object.assign(new EventTarget(), {
    nodeType: 1, tagName: "DIV", ownerDocument: doc,
  }));
  t.after(async () => {
    await React.act(() => root.unmount());
    delete globalThis.IS_REACT_ACT_ENVIRONMENT;
    delete globalThis.window;
  });

  const lifecycle = [];
  function PopupHost({ initialRawText, triggerNonce }) {
    React.useEffect(() => {
      lifecycle.push("mount");
      return () => lifecycle.push("cleanup");
    }, []);
    return React.createElement(PriceCheckPopup, {
      league: "A", initialRawText, triggerNonce, x: 0, y: 0, hotkeyLabel: "Ctrl+D",
    });
  }
  const render = (initialRawText, triggerNonce = 1) => React.act(async () => {
    pasteVisible = false;
    const popup = React.createElement(PopupHost, { initialRawText, triggerNonce });
    root.render(React.createElement(React.StrictMode, null, popup));
  });
  const dismiss = () => React.act(async () => root.render(null));
  return { render, dismiss, lifecycle, sawPasteDrawer: () => pasteVisible };
}

test("StrictMode replays the Price Check mount without losing the initial item", async (t) => {
  const item = quick("acc_01_breach_ring");
  const text = item.parsedItem.rawText.trim();
  const pending = Promise.withResolvers();
  const calls = [];
  const { state, searches, usePriceCheckStore } = priceStore((league, rawText) => {
    calls.push([league, rawText]);
    return pending.promise;
  });
  const { render, lifecycle } = mountPriceCheckPopup(t, usePriceCheckStore);
  await render(text);
  assert.deepEqual(lifecycle, ["mount", "cleanup", "mount"]);
  assert.deepEqual(calls, [["A", text]]);
  assert.equal(state().parsing, true);
  await React.act(async () => pending.resolve(item));
  assert.equal(state().parsing, false);
  assert.equal(state().parsedItem?.rawText, text);
  assert.equal(searches.length, 1);

  // A new physical press on the same item must still be accepted.
  await render(text, 2);
  assert.equal(calls.length, 2);
  assert.equal(searches.length, 2);
});

test("a language change reuses pending item text and discards the previous parse", async () => {
  const item = quick("acc_01_breach_ring");
  const text = item.parsedItem.rawText.trim();
  const first = Promise.withResolvers();
  const second = Promise.withResolvers();
  const calls = [];
  const { state, searches } = priceStore((league, rawText) => {
    calls.push([league, rawText]);
    return calls.length === 1 ? first.promise : second.promise;
  });
  const original = state().parseAndCheck("A", "  " + text + "\r\n");
  assert.equal(state().parsing, true);
  assert.equal(state().rawText, text);
  state().onGameLanguageChanged("A");
  assert.deepEqual(calls, [["A", text], ["A", text]]);
  assert.equal(state().rawText, text);
  assert.equal(state().parsing, true);

  second.resolve({ ...item, requestId: "current", sourceLocale: "de" });
  await second.promise;
  assert.equal(state().parsing, false);
  assert.equal(state().parsedItem, item.parsedItem);
  first.resolve({ ...item, requestId: "stale", sourceLocale: "en" });
  await original;
  assert.equal(state().requestId, "current");
  assert.equal(state().sourceLocale, "de");
  assert.equal(state().error, null);
  assert.equal(searches.length, 0);
});

test("dismissing the mounted popup prevents a pending parse from reviving the item", async (t) => {
  const item = quick("acc_01_breach_ring");
  const pending = Promise.withResolvers();
  const { state, searches, usePriceCheckStore } = priceStore(() => pending.promise);
  const { render, dismiss } = mountPriceCheckPopup(t, usePriceCheckStore);
  await render(item.parsedItem.rawText);
  assert.equal(state().parsing, true);
  await dismiss();
  assert.equal(state().parsing, false);
  assert.equal(state().rawText, "");
  await React.act(async () => pending.resolve(item));
  assert.equal(state().parsing, false);
  assert.equal(state().rawText, "");
  assert.equal(state().parsedItem, null);
  assert.equal(state().filters, null);
  assert.equal(state().error, null);
  assert.equal(searches.length, 0);
});

test("an empty hotkey trigger opens Paste without another clipboard read or parse", async (t) => {
  const item = quick("acc_01_breach_ring");
  const calls = [];
  const { state, searches, usePriceCheckStore } = priceStore((_, rawText) => {
    calls.push(rawText);
    return item;
  });
  const { render, sawPasteDrawer } = mountPriceCheckPopup(t, usePriceCheckStore);
  const readText = t.mock.fn(async () => item.parsedItem.rawText);
  const previous = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  window.navigator = { clipboard: { readText } };
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: window.navigator });
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, "navigator", previous);
    else delete globalThis.navigator;
  });
  await render(item.parsedItem.rawText);
  assert.ok(state().parsedItem);
  assert.equal(sawPasteDrawer(), false);
  await render(null, 2);
  assert.equal(sawPasteDrawer(), true);
  assert.equal(state().parsedItem, null);
  assert.equal(state().rawText, "");
  await render(" \r\n ", 3);
  assert.equal(sawPasteDrawer(), true);
  assert.equal(readText.mock.callCount(), 0);
  assert.deepEqual(calls, [item.parsedItem.rawText.trim()]);
  assert.equal(searches.length, 1);
});

test("empty or null input never triggers a hidden clipboard read", async () => {
  let parseCalls = 0;
  const { state, searches } = priceStore(() => {
    parseCalls += 1;
    return quick("acc_01_breach_ring");
  });
  await state().parseAndCheck("A", "");
  await state().parseAndCheck("A", "   ");
  await state().parseAndCheck("A", null);
  assert.equal(parseCalls, 0);
  assert.equal(searches.length, 0);
});

test("dismissal invalidates pending parse and suppresses its automatic search", async () => {
  const pending = Promise.withResolvers();
  const { state, searches } = priceStore(() => pending.promise);
  const parse = state().parseAndCheck("A", "fixture");
  state().resetSession();
  pending.resolve(quick("acc_01_breach_ring"));
  await parse;
  assert.equal(state().parsedItem, null);
  assert.equal(searches.length, 0);
});

test("dismissal ignores a late search result", async () => {
  const pending = Promise.withResolvers();
  const { state, searches } = priceStore(() => quick("acc_01_breach_ring"), pending.promise);
  const parse = state().parseAndCheck("A", "fixture");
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
