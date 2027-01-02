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
  new Function("exports", "require", outputText.replaceAll("import.meta.env", "({DEV:false})"))(exports, (name) => {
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

function priceStore(parsePriceCheckItem, pendingSearch, initialBroadPercent = 10) {
  const searches = [];
  let savedBroadPercent = initialBroadPercent;
  const { usePriceCheckStore } = load("store/usePriceCheckStore", {
    "@/lib/clipboardLocales": clipboardLocales,
    "@/lib/clipboardParser": parser,
    "@/lib/tradePrefs": {
      loadSavedSaleMode: () => "available",
      loadSavedBroadPercent: () => savedBroadPercent,
      normalizeBroadPercent: (v, fb = 5) => {
        const n = Number(v);
        return Number.isFinite(n) ? Math.min(50, Math.max(1, Math.round(n))) : fb;
      },
      saveBroadPercent: (v) => {
        savedBroadPercent = Math.min(50, Math.max(1, Math.round(Number(v))));
      },
    },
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
  return {
    state: usePriceCheckStore.getState,
    searches,
    usePriceCheckStore,
    getSavedBroadPercent: () => savedBroadPercent,
  };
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

const modifiableStatuses = ["corrupted", "twice_corrupted", "mirrored", "sanctified"];

function assertModifiable(filters) {
  for (const key of ["corrupted", "twiceCorrupted", "mirrored", "sanctified"]) {
    assert.equal(filters[key], "no", key);
  }
}

test("white equipment uses Crafting Base for the first search, including ordinary quality, sockets and level", async () => {
  const result = quick("craft_03_exceptional_base");
  result.supportedMiscFilters = modifiableStatuses;
  result.parsedItem = parser.parseFullPoe2ClipboardText(
    "Item Class: Helmets\nRarity: Normal\nSuperior Brigand Mask\n--------\nQuality: +12%\n--------\nSockets: S\n--------\nItem Level: 64",
  );
  Object.assign(result.suggestedFilters, {
    minEvasion: 200, minEnergyShield: 62, rarityFilter: "nonunique", listedAge: "1day",
  });
  const { state, searches } = priceStore(() => result);
  for (const autoSelectEnabled of [true, false]) {
    result.autoSelectEnabled = autoSelectEnabled;
    const count = searches.length;
    await state().parseAndCheck("A", result.parsedItem.rawText);
    assert.equal(searches.length, count + 1);
    assert.equal(state().activePreset, "crafting_base");
    const { filters } = searches.at(-1);
    assertModifiable(filters);
    assert.equal(filters.matchBaseType, true);
    assert.equal(filters.rarityFilter, "normal");
    assert.equal(filters.minItemLevel, 64);
    assert.equal(filters.minQuality, 12);
    assert.equal(filters.minSockets, 1);
    assert.equal(filters.minEvasion, null);
    assert.equal(filters.minEnergyShield, null);
    assert.equal(filters.fractured, "any");
    await state().applyPreset("A", "crafting_base");
    assert.deepEqual(searches.at(-1).filters, filters);
  }
});

test("Crafting Base matches actual rarity, original fractured rolls and available base properties", async () => {
  const result = quick("craft_01_fractured");
  const idx = result.parsedItem.mods.findIndex(m => m.group === "fractured");
  const row = { sourceModIndex:idx, statId:"fractured.stat_3278136794", explicitStatId:"explicit.stat_3278136794",
    useExplicitStat:true, enabled:false, valueCapability:"numeric", min:49, max:null };
  result.suggestedFilters.mods = [row, { sourceModIndex:idx + 1, statId:"explicit.stat_2", enabled:true }];
  result.suggestedFilters.combinedMods = [{ id:"merge", statEntries:[{ id:"a" }], enabled:true,
    memberModIndices:[idx,idx + 1], mode:"weight", isSameStatMerge:true, singleStatId:"explicit.stat_1" }];
  result.suggestedFilters.minDps = 150;
  result.autoSelectEnabled = true;
  result.supportedMiscFilters = ["fractured_item"];
  const { state, searches } = priceStore(() => result);
  await state().parseAndCheck("A", "staff", false);
  assert.equal(state().activePreset, "broad_10");
  await state().applyPreset("A", "crafting_base");
  const { filters } = searches.at(-1);
  assert.equal(filters.rarityFilter, "rare");
  assert.equal(filters.minItemLevel, 80);
  assert.equal(filters.minSockets, 2);
  assert.equal(filters.minQuality, null);
  assert.equal(filters.minDps, null);
  assert.equal(filters.fractured, "yes");
  assert.equal(filters.mirrored, "any");
  assert.equal(filters.sanctified, "any");
  assert.deepEqual(filters.mods.filter(m => m.enabled), [{ ...row, useExplicitStat:false, enabled:true, min:58 }]);
  assert.equal(filters.combinedMods[0].enabled, false);
  assert.equal(state().initialSuggestedFilters.mods[0].useExplicitStat, true);

  result.supportedMiscFilters = [];
  result.parsedItem.mods[idx].negated = true;
  result.parsedItem.mods[idx].primaryValue = -12;
  await state().parseAndCheck("A", "staff", false);
  await state().applyPreset("A", "crafting_base");
  assert.equal(state().filters.fractured, "any");
  assert.equal(state().filters.mods[0].max, -12);
  assert.equal(state().filters.mods[0].min, null);

  for (const rarity of ["Magic", "Unique"]) {
    const item = quick("uniq_01_ingenuity");
    Object.assign(item.parsedItem, { rarity, quality:15, itemLevel:null, sockets:null });
    const store = priceStore(() => item);
    await store.state().parseAndCheck("A", rarity, false);
    await store.state().applyPreset("A", "crafting_base");
    assert.equal(store.state().filters.rarityFilter, rarity.toLowerCase());
    assert.equal(store.state().filters.minQuality, 15);
    assert.equal(store.state().filters.minItemLevel, null);
    assert.equal(store.state().filters.minSockets, null);
  }
});

test("unsigned weighted rows preserve intent & bounds without destructive coercion; opt-in Count relaxes cleanly", async () => {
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
  // v1.1.8 §1.6: unsigned non-pseudo weighted rows are unchecked on auto-select while preserving
  // authored `mode: "weight"` and bounds (never destructively coerced to `count` or wiped!).
  assert.equal(attack.mode, "weight");
  assert.equal(attack.enabled, false);
  assert.equal(attack.min, 54);
  assert.equal(attack.max, 70);
  assert.equal(merge.mode, "weight");
  assert.equal(merge.enabled, false);
  assert.equal(merge.min, 54);
  assert.equal(merge.max, 70);
  assert.equal(total.mode, "weight");
  assert.equal(total.enabled, true);
  assert.equal(total.max, 70);

  // Explicit opt-in conversion to "Match at least N filters" (count) relaxes perStatMin cleanly
  state().updateCombinedMod("attack", { mode: "count", enabled: true, perStatMin: 20, countMin: 1 }, null);
  state().relaxAllFilters(0.1, null);
  assert.equal(state().filters.combinedMods[0].mode, "count");
  assert.equal(state().filters.combinedMods[0].perStatMin, 18);
  assert.equal(state().filters.combinedMods[0].countMin, 1);
  await state().applyPreset("A", "broad_10");
  assert.equal(searches.at(-1).filters.combinedMods[0].perStatMin, 9);

  // Signed-in mode enables weighted rows directly with full bounds preserved
  result.canUseWeightedSum = true;
  await state().parseAndCheck("A", "fixture");
  assert.equal(searches.at(-1).filters.combinedMods[0].mode, "weight");
  assert.equal(searches.at(-1).filters.combinedMods[0].enabled, true);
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
    "@/components/pricecheck/PriceCheckTooltipBody": {},
    "@/components/pricecheck/PriceCheckResults": {},
    "@/lib/priceCheckTooltip": load("lib/priceCheckTooltip"),
    "@/components/items/PoEItemTooltip": { rarityTextClass: () => "" },
    "@/components/pricecheck/CurrencyExchangeCard": {},
    "@/components/pricecheck/ModHoverCard": {},
    "@/components/ui/AssetImage": {},
    "@/components/ui/CurrencyPill": {},
    "@/components/ui/FlatSelect": {},
    "@/lib/clipboardLocales": clipboardLocales,
    "@/lib/clipboardParser": parser,
    "@/lib/complexQuery": {},
    "@/lib/formatPrice": {},
    "@/lib/priceCheck": {},
    "@/lib/tauri": { isTauriRuntime: () => true },
    "@/lib/tradePrefs": {
      BROAD_PERCENT_OPTIONS: [1, 2, 3, 5, 8, 10, 15, 20, 25, 30],
      normalizeBroadPercent: (v, fb = 5) => {
        const n = Number(v);
        return Number.isFinite(n) ? Math.min(50, Math.max(1, Math.round(n))) : fb;
      },
    },
    "@/store/useAppStore": {
      useAppStore: (select) =>
        select({ settings: { developerMode: false }, updateSettings: async () => {} }),
    },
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
  const tabs = new Map();
  let advisorMounts = 0;
  let toggleScope;
  const PriceCheckPopup = loadPriceCheckPopup(usePriceCheckStore, (type, props) => {
    if (props?.className === "poe-match-mode") toggleScope = props.onClick;
    if (props?.role === "tab") tabs.set(props.children, props);
    if (type?.$typeof === Symbol.for("react.lazy")) advisorMounts++;
    if (type === "textarea") pasteVisible = true;
    return null;
  });

  const doc = new EventTarget();
  globalThis.window = {
    document: doc,
    addEventListener: doc.addEventListener.bind(doc),
    removeEventListener: doc.removeEventListener.bind(doc),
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
  return { render, dismiss, lifecycle, advisorMounts: () => advisorMounts, sawPasteDrawer: () => pasteVisible,
    tabs,
    toggleScope: () => React.act(async () => toggleScope()) };
}

test("switching from Class to Base in the popup uses the same filters as the Crafting Base tab", async t => {
  const item = quick("wep_02_spear_runed_q20");
  assert.equal(item.parsedItem.corrupted, true);
  item.supportedMiscFilters = modifiableStatuses;
  Object.assign(item.suggestedFilters, { matchBaseType: false, minDps: 300 });
  const { state, searches, usePriceCheckStore } = priceStore(() => item);
  const popup = mountPriceCheckPopup(t, usePriceCheckStore);
  await popup.render(item.parsedItem.rawText);
  await popup.toggleScope();
  assert.equal(state().activePreset, "crafting_base");
  assert.equal(searches.length, 2);
  const { filters } = searches.at(-1);
  assert.equal(filters.matchBaseType, true);
  assert.equal(filters.minDps, null);
  assert.equal(filters.rarityFilter, "rare");
  assert.equal(filters.minQuality, 20);
  assert.equal(filters.minItemLevel, 78);
  assert.equal(filters.minSockets, 2);
  assertModifiable(filters);
});

test("Crafting Base excludes locked copies without changing Exact or Broad", async () => {
  const item = quick("wep_02_spear_runed_q20");
  item.supportedMiscFilters = modifiableStatuses;
  Object.assign(item.parsedItem, { twiceCorrupted:true, mirrored:true, sanctified:true });
  Object.assign(item.suggestedFilters, { corrupted:"yes", twiceCorrupted:"yes" });
  const { state, searches } = priceStore(() => item);
  await state().parseAndCheck("A", "spear", false);
  for (const preset of ["exact_match", "broad_10"]) {
    await state().applyPreset("A", "crafting_base");
    assertModifiable(searches.at(-1).filters);
    assert.equal(state().initialSuggestedFilters.twiceCorrupted, "yes");
    await state().applyPreset("A", preset);
    const { filters } = searches.at(-1);
    assert.equal(filters.twiceCorrupted, "yes");
    assert.equal(filters.sanctified, "any");
    assert.equal(filters.mirrored, "any");
  }
});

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

test("useMappingStore ignores reversed async completions and stale revisions while preserving historical session", async () => {
  const fetches = [];
  const pins = [];
  const { useMappingStore } = load("store/useMappingStore", {
    "@/lib/slice5": {
      fetchMappingDashboard: (...args) => {
        const p = Promise.withResolvers();
        fetches.push({ args, ...p });
        return p.promise;
      },
      setPinnedCharacter: (...args) => {
        const p = Promise.withResolvers();
        pins.push({ args, ...p });
        return p.promise;
      },
      startMappingSession: async () => ({}),
      endMappingSession: async () => ({}),
      removeCharacterHistory: async () => ({}),
      allowCharacterDetection: async () => ({}),
      importTodayClientLog: async () => ({}),
      clearMappingHistory: async () => ({}),
      deleteMappingSession: async () => ({}),
    },
    "@/store/useAuthStore": { extractErrorMessage: (e, f) => (e instanceof Error ? e.message : f) },
  });

  const makeDash = (rev, charName, className, sessId, runName) => ({
    league: "Conquerors of Wraeclast",
    identityRevision: rev,
    pinnedCharacterName: charName,
    pinConflict: false,
    characterProfile: charName ? { characterName: charName, className, level: 92, lastZoneName: null, updatedAt: rev } : null,
    characterChoices: [],
    removedCharacterNames: [],
    sessions: [{ id: sessId, league: "Conquerors of Wraeclast", characterName: charName ?? "", active: sessId === 100 }],
    selectedSession: { id: sessId, league: "Conquerors of Wraeclast", characterName: charName ?? "", active: sessId === 100 },
    mapRuns: [{ id: sessId, mapName: runName }],
    campaignRuns: [],
    levelingSplits: [],
    mappingSummary: {},
    liveState: {},
  });

  // Viewing historical session #50 at rev 2
  useMappingStore.setState({
    activeLeague: "Conquerors of Wraeclast",
    selectedSessionId: 50,
    dashboard: makeDash(2, "MyWitch", "Witch", 50, "Historical Map"),
  });

  // Start slow hydrate (A) and faster setPinnedCharacter (B)
  const loadA = useMappingStore.getState().hydrate("Conquerors of Wraeclast", 50);
  const pinB = useMappingStore.getState().setPinnedCharacter("Conquerors of Wraeclast", "MyWitch");

  // Live push arrives at rev 5 with ascended class Blood Mage while historical session #50 is open
  useMappingStore.getState().setDashboardDirect(
    makeDash(5, "MyWitch", "Blood Mage", 100, "Live Map"),
    "Conquerors of Wraeclast",
  );
  assert.equal(useMappingStore.getState().dashboard.characterProfile.className, "Blood Mage");
  assert.equal(useMappingStore.getState().dashboard.mapRuns[0].mapName, "Historical Map");

  // Stale pin (rev 4) and stale fetch (rev 3) resolve OUT OF ORDER -> BOTH ignored!
  pins[0].resolve(makeDash(4, "MyWitch", "Witch", 50, "Historical Map"));
  await pinB;
  fetches[0].resolve(makeDash(3, "MyWitch", "Witch", 50, "Historical Map"));
  await loadA;

  assert.equal(useMappingStore.getState().dashboard.identityRevision, 5);
  assert.equal(useMappingStore.getState().dashboard.characterProfile.className, "Blood Mage");
  assert.equal(useMappingStore.getState().dashboard.mapRuns[0].mapName, "Historical Map");
});

test("usePriceCheckStore opt-in Match either stays locked to Count >= 1 and never enters Weighted Sum", async () => {
  const result = quick("acc_01_breach_ring");
  result.parsedItem.mods = [
    {
      key: "m0",
      text: "12% chance to inflict Exposure on Hit",
      rawText: "12% chance to inflict Exposure on Hit",
      group: "explicit",
      isBonded: false,
      affixKind: "Suffix",
      tier: 1,
      rollRanges: [],
      rollPercentile: null,
      values: [12],
      primaryValue: 12,
      statId: null,
      explicitStatId: null,
      statText: null,
      negated: false,
      ambiguousMatches: [
        { statId: "explicit.stat_4265906483", statText: "#% chance to inflict Exposure on Hit", group: "explicit", valueCapability: "numeric" },
        { statId: "explicit.stat_3602667353", statText: "#% chance to inflict Exposure on Hit", group: "explicit", valueCapability: "numeric" },
      ],
    },
  ];
  const { state } = priceStore(() => result);
  await state().parseAndCheck("A", "fixture", false);
  assert.equal((state().filters.combinedMods ?? []).length, 0, "Unresolved ambiguity stays disabled by default");

  state().toggleAmbiguousMatchEither(0, result.parsedItem.mods[0].ambiguousMatches);
  const either = state().filters.combinedMods.find((c) => c.id === "ambiguous_either_0");
  assert.ok(either);
  assert.equal(either.mode, "count");
  assert.equal(either.countMin, 1);
  assert.equal(either.enabled, true);
  assert.equal(either.perStatMin, 10);
  assert.deepEqual(
    either.statEntries.map((e) => e.id),
    ["explicit.stat_4265906483", "explicit.stat_3602667353"],
  );

  // Attempting to flip to weighted sum keeps it strictly locked to count
  state().updateCombinedMod("ambiguous_either_0", { mode: "weight" }, null);
  assert.equal(state().filters.combinedMods[0].mode, "count");
});

test("inline drafts block searches, commit one pair on Enter or blur, and ignore stale edits", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { state, searches, usePriceCheckStore } = priceStore(() => quick("acc_01_breach_ring"));
  await state().parseAndCheck("A", "first", false);
  const doc = new EventTarget();
  globalThis.window = { document:doc, HTMLIFrameElement:class {} };
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  const root = createRoot(Object.assign(new EventTarget(), { nodeType:1, tagName:"DIV", ownerDocument:doc }));
  t.after(async () => {
    await React.act(() => root.unmount());
    delete globalThis.window;
    delete globalThis.IS_REACT_ACT_ENVIRONMENT;
  });
  let input, commits = 0;
  const jsx = (type, props, key) => {
    if (type === "input") input = props;
    if (typeof type !== "function") return null;
    return React.createElement(type, { ...props, key });
  };
  const { InlineRollBox } = load("components/pricecheck/InlineRollBox.tsx", {
    react:React, "react/jsx-runtime": {jsx, jsxs:jsx},
    "@/lib/inlineRoll":load("lib/inlineRoll"),
    "@/store/usePriceCheckStore":{ usePriceCheckStore, RANGE_AUTO_SEARCH_DEBOUNCE_MS:750 },
  });
  function Row() {
    const f = usePriceCheckStore(s => s.filters);
    if (!f) return null;
    return React.createElement(InlineRollBox, {
      id:"roll", label:"Quality", league:"A", policy:{domain:"nonnegative", integer:true},
      bounds:{ min:f.minQuality ?? 20, max:f.maxQuality ?? null },
      commit:({min,max}, delay) => {
        commits++;
        state().updateFilters({ minQuality:min, maxQuality:max },delay);
      },
    });
  }
  const type = value => React.act(async () => input.onChange({currentTarget:{value}}));
  const key = (key, composing = false) => React.act(async () => input.onKeyDown({
    key, nativeEvent:{isComposing:composing}, preventDefault(){}, stopPropagation(){},
  }));
  const tick = ms => React.act(async () => t.mock.timers.tick(ms));
  await React.act(async () => root.render(React.createElement(Row)));
  await React.act(async () => state().updateFilters({ minQuality:20 }));
  await tick(549);
  assert.equal(searches.length,0);
  await tick(1);
  assert.equal(searches.length,1);
  await type("50-30");
  await key("Enter");
  await React.act(async () => input.onBlur());
  assert.equal(input["aria-invalid"],true);
  await state().runSearch("A");
  await tick(1000);
  assert.equal(searches.length,1);
  await key("Escape");
  assert.equal(input.value,"20");
  assert.equal(state().pendingDrafts.size,0);
  await type("0-0");
  await key("Enter",true);
  assert.equal(commits,0);
  const blur = input.onBlur;
  await key("Enter");
  await React.act(async () => blur());
  await tick(800);
  assert.equal(commits,1);
  assert.equal(searches.length,2);
  assert.equal(searches[1].filters.minQuality,0);
  assert.equal(searches[1].filters.maxQuality,0);
  await type("--45");
  await React.act(async () => input.onBlur());
  await tick(749);
  assert.equal(searches.length,2);
  await tick(1);
  assert.equal(searches.length,3);
  assert.equal(searches[2].filters.minQuality,null);
  assert.equal(searches[2].filters.maxQuality,45);
  await type("12");
  const epoch = state().draftEpoch;
  state().setDraftPending("second",true,epoch);
  await key("Enter");
  assert.equal(state().filters.maxQuality,null);
  assert.equal(searches.length,3);
  state().setDraftPending("second",false,epoch);
  await tick(550);
  assert.equal(searches.length,4);
  await type("18");
  const stale = input.onBlur;
  await React.act(async () => state().parseAndCheck("A","second",false));
  await React.act(async () => stale());
  await tick(1000);
  assert.equal(commits,3);
  assert.equal(searches.length,4);
  assert.equal(state().pendingDrafts.size,0);
});

test("a rate limit preserves the last page and blocks an early retry", async () => {
  const prior = { queryId:"old", listings:[] };
  const { state, searches, usePriceCheckStore } = priceStore(() => quick("acc_01_breach_ring"),
    { rateLimited:true, retryAfterSecs:10, listings:[] });
  await state().parseAndCheck("A","fixture",false);
  usePriceCheckStore.setState({ result:prior });
  await state().runSearch("A");
  assert.equal(state().result,prior);
  assert.equal(state().dirtyFilters,true);
  await state().runSearch("A");
  assert.equal(searches.length,1);
  state().resetSession();
});

test("the active preset follows the click and only a repeat Broad press relaxes Vaal overrolls", async t => {
  const item = quick("acc_01_breach_ring");
  item.parsedItem.corrupted = true;
  item.autoSelectEnabled = true;
  item.parsedItem.mods = [42, -55, 30].map((primaryValue, i) => ({
    ...item.parsedItem.mods[0], primaryValue, negated: primaryValue < 0, group: "explicit",
    valueCapability: "numeric", statId: "explicit.stat_" + i, rollPercentile: i === 2 ? 100 : 125,
  }));
  item.suggestedFilters.mods = item.parsedItem.mods.map((m, i) => ({
    statId: m.statId, sourceModIndex: i, enabled: true, min: [42, null, 27][i], max: i === 1 ? -55 : null,
  }));
  item.couldValue.selectedModIndices = [0, 1, 2];
  item.couldValue.modScores = item.parsedItem.mods.map((_, i) => ({ modIndex: i, filterIndex: i, autoSelected: true }));
  const { state, searches, usePriceCheckStore } = priceStore(() => item);
  const popup = mountPriceCheckPopup(t, usePriceCheckStore);
  await popup.render("vaal");
  const click = label => React.act(async () => popup.tabs.get(label).onClick());
  const check = (tab, expected) => {
    assert.deepEqual([...popup.tabs].filter(([, p]) => p["aria-selected"]).map(([label]) => label), [tab]);
    assert.deepEqual(searches.at(-1).filters.mods.filter(m => m.enabled).map(m => m.min ?? m.max), expected);
  };
  check("Broad", [42, -55, 27]);
  await click("Broad");
  check("Broad", [37, -49, 27]);
  await click("Broad");
  check("Broad", [37, -49, 27]);
  await click("Exact Match");
  check("Exact Match", [42, -55, 30]);
  await click("Broad");
  check("Broad", [42, -55, 27]);
  await React.act(async () => state().setBroadPercent("A", 20));
  check("Broad", [42, -55, 24]);
  await click("Broad");
  check("Broad", [33, -44, 24]);
  await popup.render("next", 2);
  check("Broad", [42, -55, 27]);
  assert.equal(searches.length, 8);
});

test("configurable broadPercent persists across sessions and never lowers tablet usage", async () => {
  const tablet = quick("non_04_precursor_tablet");
  const usageIdx = tablet.parsedItem.mods.findIndex((m) => /uses remaining/i.test(m.text));
  const explicitIdx = tablet.parsedItem.mods.findIndex((m) => /duplicate runic monsters/i.test(m.text));
  assert.ok(usageIdx >= 0 && explicitIdx >= 0);
  tablet.parsedItem.mods[usageIdx].statId = "implicit.stat_1714888636";
  tablet.parsedItem.mods[usageIdx].valueCapability = "numeric";
  tablet.parsedItem.mods[explicitIdx].statId = "explicit.stat_779964546";
  tablet.parsedItem.mods[explicitIdx].valueCapability = "numeric";
  tablet.suggestedFilters = {
    matchBaseType: true,
    saleMode: "available",
    mods: [
      { statId: "implicit.stat_1714888636", sourceModIndex: usageIdx, enabled: true, min: 10, max: null, valueCapability: "numeric" },
      { statId: "explicit.stat_779964546", sourceModIndex: explicitIdx, enabled: true, min: 32, max: null, valueCapability: "numeric" },
    ],
    combinedMods: [],
  };
  tablet.couldValue = {
    modScores: [
      { modIndex: usageIdx, filterIndex: 0, autoSelected: false, discreteExactMin: true },
      { modIndex: explicitIdx, filterIndex: 1, autoSelected: true, discreteExactMin: false },
    ],
    selectedProperties: [],
    selectedModIndices: [explicitIdx],
    combinedMods: [],
  };
  tablet.autoSelectEnabled = true;

  const { state, searches, getSavedBroadPercent } = priceStore(() => tablet, undefined, 5);
  assert.equal(state().broadPercent, 5);
  await state().parseAndCheck("A", "tablet", false);

  // Switch Broad % to 20%: persists, relaxes explicit mod (34 -> 27), keeps tablet usage exact (10) & enabled!
  await state().setBroadPercent("A", 20);
  assert.equal(state().broadPercent, 20);
  assert.equal(getSavedBroadPercent(), 20);
  const fAfter20 = searches.at(-1).filters;
  assert.equal(fAfter20.mods[0].enabled, true);
  assert.equal(fAfter20.mods[0].min, 10, "tablet usage stays exact at -20% broad");
  assert.equal(fAfter20.mods[1].min, 27, "explicit tablet mod relaxes at -20% broad");

  // Switch Broad % to 5%: explicit mod tightens (34 -> 32), tablet usage still exact (10)
  await state().setBroadPercent("A", 5);
  assert.equal(state().broadPercent, 5);
  assert.equal(getSavedBroadPercent(), 5);
  const fAfter5 = searches.at(-1).filters;
  assert.equal(fAfter5.mods[0].min, 10);
  assert.equal(fAfter5.mods[1].min, 32);

  // Direct relaxAllFilters(0.25) also leaves tablet usage untouched at 10
  state().relaxAllFilters(0.25, null);
  assert.equal(state().filters.mods[0].min, 10);
  assert.equal(state().filters.mods[1].min, 24);
});

test("disabled Price Check never mounts the lazy comparison, including StrictMode replay", async (t) => {
  const item = quick("acc_01_breach_ring");
  const { usePriceCheckStore } = priceStore(async () => ({ ...item, shouldAutoSearch: false }));
  const host = mountPriceCheckPopup(t, usePriceCheckStore);
  await host.render(item.parsedItem.rawText);
  await host.render(item.parsedItem.rawText, 2);
  assert.equal(host.advisorMounts(), 0);
});

test("advisor batches visible rows, cancels detached consumers and drops stale responses", async () => {
  const calls = [];
  const pending = Promise.withResolvers();
  const ipc = load("lib/buildAdvisor/ipc", {
    "@tauri-apps/api/core": {
      invoke: (command, args) => {
        calls.push([command, args]);
        return calls.length === 1 ? pending.promise : Promise.resolve(args.candidates.map(c => [c.text]));
      },
    },
    "@/lib/tauri": {},
  });
  const context = { token: "first" };
  const received = [];
  const ask = text => ipc.requestComparison(context, { source: "clipboard", text }, false, rows => received.push(rows));
  await Promise.resolve();
  assert.equal(calls.length, 0);
  ask("discard")();
  ask("duplicate");
  ask("duplicate");
  await Promise.resolve();
  assert.equal(calls[0][0], "build_compare_batch");
  assert.equal(calls[0][1].candidates.length, 1);
  ipc.invalidate();
  pending.resolve([["stale"]]);
  ask("duplicate");
  for (let i = 0; i < 17; i++) ask("item" + i);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls.map(([, args]) => args.candidates.length), [1, 16, 2]);
  assert.equal(received.length, 18);
  assert.deepEqual(received[0], ["duplicate"]);
  ask("duplicate");
  assert.equal(received.length, 19);
  assert.equal(calls.length, 3);
  ipc.invalidate();
});

test("advisor shares a single context and releases its listener on final unmount", async () => {
  let listens = 0, stops = 0, requests = 0, changed;
  const ipc = load("lib/buildAdvisor/ipc", {
    "@tauri-apps/api/core": { invoke: async () => ({ token: String(++requests) }) },
    "@/lib/tauri": { listenTauriEvent: async (_, cb) => {
      changed = cb;
      listens++;
      return () => stops++;
    } },
  });
  const tokens = [];
  const refresh = () => void ipc.activeContext().then(c => tokens.push(c.token));
  const a = ipc.watchContext(refresh);
  const b = ipc.watchContext(() => refresh());
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(tokens, ["1", "1"]);
  a();
  changed();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(tokens, ["1", "1", "2"]);
  assert.equal(stops, 0);
  b();
  await Promise.resolve();
  changed();
  assert.deepEqual([listens, stops, requests], [1, 1, 2]);
});
