import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import * as React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import { renderToStaticMarkup as render } from "react-dom/server";
import ts from "typescript";

const read = path => readFileSync(new URL("../" + path, import.meta.url), "utf8");
const json = path => JSON.parse(read(path));
const data = json("src-tauri/tests/fixtures/v119/vectors.json");
function load(path, deps = {}) {
  const fileName = path.endsWith(".tsx") ? path : path + ".ts";
  const { outputText } = ts.transpileModule(read("src/" + fileName), {
    fileName, compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  });
  const modules = { react: React, "react/jsx-runtime": jsx, "lucide-react": icons, ...deps };
  const exports = {};
  new Function("exports", "require", outputText.replaceAll("import.meta.env", "({DEV:false})"))(exports, name => {
    assert.ok(name in modules, "Missing dependency " + name);
    return modules[name];
  });
  return exports;
}

const locales = load("lib/clipboardLocales", {
  "../../data/poe2_client_locales.json": { default: json("data/poe2_client_locales.json") },
});
const parser = load("lib/clipboardParser", { "@/lib/clipboardLocales": locales });
const roll = load("lib/inlineRoll");
const view = load("lib/priceCheckTooltip");
let desktop = true;
const tauri = { isTauriRuntime: () => desktop };
const assets = load("lib/assets", {
  "@/lib/campaignIcons": { CAMPAIGN_REWARD_ICON_URLS: [] },
  "@/lib/classArt": { POE2_ACT_MAP_BACKGROUNDS: {} },
  "@/lib/tauri": tauri,
});
const families = load("lib/tradeStatFamilies", {
  "../../data/trade_stat_families.json": { default: json("data/trade_stat_families.json") },
});
const scorer = load("lib/modScorer", { "@/lib/clipboardParser": parser, "@/lib/tradeStatFamilies": families });
const price = load("lib/priceCheck", {
  "../../data/unique_icon_urls_poe2.json": { default: json("data/unique_icon_urls_poe2.json") },
  "@/lib/assets": assets, "@/lib/clipboardLocales": locales, "@/lib/clipboardParser": parser,
  "@/lib/modScorer": scorer, "@/lib/slice6": {}, "@/lib/tauri": tauri,
  "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
  "@/lib/tradeStatFamilies": families, "@/store/useAppStore": {}, "@/store/useEconomyStore": {},
});
const frames = load("components/items/PoEItemNameplate.tsx", { "@/lib/assets": assets });

test("inline grammar round trips including inverse, mixed sign, exact zero and localized decimal rolls", () => {
  const signed = { domain: "signed" }, inverse = { domain: "negated" }, positive = { domain: "nonnegative" };
  for (const [input, policy, min, max, display = input] of [
    ["38", signed, 38, null], ["38", inverse, null, -38], ["30-45", inverse, 30, 45],
    ["45-45", signed, 45, 45], ["0-0", positive, 0, 0], ["0", positive, 0, null],
    ["--45", signed, null, 45], ["--45", inverse, null, 45], ["--45", positive, null, 45],
    ["-- -50", signed, null, -50], ["---50", signed, null, -50, "-- -50"],
    ["---50", inverse, null, -50, "50"], ["-60 -- -50", signed, -60, -50],
    ["-60---50", inverse, -60, -50, "-60 -- -50"], ["-16 -- 40", signed, -16, 40],
    ["-16--40", signed, -16, 40, "-16 -- 40"], ["-50", positive, null, 50, "--50"],
    ["-50", signed, -50, null], ["-50", inverse, null, -50, "50"],
    ["  −0 ", signed, 0, null, "0"], ["1.25-1.5", signed, 1.25, 1.5],
    ["1,25-1,5", { ...signed, decimalComma: true }, 1.25, 1.5],
    ["0.00000001", signed, 1e-8, null], [" 030 - 045 ", signed, 30, 45, "30-45"],
  ]) {
    const result = roll.parseInlineRoll(input, policy);
    assert.deepEqual(result, { kind: "valid", bounds: { min, max } }, input);
    assert.equal(roll.formatInlineRoll(result.bounds, policy), display, input);
    assert.deepEqual(roll.parseInlineRoll(display, policy), result);
  }
  for (const text of ["50-30", "-5 -- -9", "1---4", "abc", "3%", "1e4", "3 5", "-60-40", "1,5", "3\n",
    "9007199254740992", "0.99999999999999999"]) assert.equal(roll.parseInlineRoll(text, signed).kind, "invalid", text);
  for (const text of ["", "-", "--", "4.", "38-", "1 --"]) assert.equal(roll.parseInlineRoll(text, signed).kind, "incomplete");
  for (const text of ["---50", "1.5", "0", "41"]) {
    assert.equal(roll.parseInlineRoll(text, { ...positive, integer: true, floor: 1, ceiling: 40 }).kind, "invalid");
  }
});

test("clipboard flags, rich metadata, forged armour, plain weapons, relics and Vaal symbols", () => {
  const frame = (item, state = item) => frames.resolveItemFrame({ ...item, state });
  for (const { clipboard, expected } of data.cases) {
    const item = parser.parseFullPoe2ClipboardText(clipboard);
    assert.ok(item, clipboard);
    parser.rebuildRichMeta(item);
    for (const [key, val] of Object.entries(expected)) assert.deepEqual(item[key], val, clipboard + " / " + key);
    assert.equal(item.richMeta.tooltipState.foil, item.foil);
    if (clipboard.startsWith("Gegenstandsklasse")) assert.equal(item.weaponStats.attacksPerSecond,1.25);
    if (item.qualityType) assert.equal(item.displayProperties[0].kind,"quality");
    const art = frame(item);
    assert.ok(art.textures.left && art.divider);
    if (item.isVerisium) assert.equal(art.key.startsWith("Runic"), item.itemClass !== "Daggers");
    if (item.foil) assert.match(art.key, /Foil/);
    if (item.itemClass === "Sanctum Relics") assert.equal(art.key, "ItemsHeaderWhite");
    if (item.grantedSkills.length) {
      const html = tooltip(item, {mods:[]});
      assert.equal((html.match(/Grants Skill:/g) ?? []).length, 1, "one visible grant on an unfiltered line");
    }
    if (item.name === "Atziri's Acuity") {
      assert.equal(item.mods[0].group, "implicit");
      assert.ok(item.mods[1].mutated && item.mods[1].sanctified);
      assert.ok(art.marks.includes(assets.POE2_MARKS.vaal));
      const ordered = view.orderedModifiers(item.mods);
      assert.equal(ordered[0].section, "implicit");
      assert.equal(ordered[0].color, "#AD3340");
      assert.equal(ordered[1].color, "#AD3340");
    }
    if (item.name === "Soul Tether") {
      assert.ok(item.cultivated && item.mutated && item.vaalUnique);
      assert.ok(item.mods[1].cultivated && item.mods[1].mutated);
      assert.ok(art.marks.includes(assets.POE2_MARKS.vaal));
      const ordered = view.orderedModifiers(item.mods);
      assert.equal(ordered[1].color, "#AD3340");
    }
    if (item.name === "The Covenant") {
      assert.equal(item.cultivated, false);
      assert.equal(item.vaalUnique, true);
      assert.ok(art.marks.includes(assets.POE2_MARKS.vaal));
    }
    if (item.name === "Golem Edge") {
      assert.equal(item.mods[0].group, "fractured");
      assert.equal(item.mods[1].group, "fractured");
      assert.equal(item.mods[2].group, "crafted");
      const ordered = view.orderedModifiers(item.mods);
      assert.equal(ordered[0].color, "#A29162");
      assert.equal(ordered[1].color, "#A29162");
      assert.equal(ordered[2].color, "#B8DAF1");
    }
    if (item.unrevealed) assert.deepEqual(item.veiledLines, ["Desecrated Prefix"]);
    if (clipboard.includes("Divine Orb")) {
      assert.equal(item.mods.length, 0);
      assert.equal(item.instructions.length, 1);
      assert.equal(item.descriptions.length, 1);
    }
  }
  assert.equal(frame({ name:"Ring", rarity:"Rare" }).key, "ItemsHeaderRareSingleLine");
  assert.equal(frame({ name:"A", baseType:"Ring", rarity:"Unique" }).key, "ItemsHeaderUnique");
  assert.equal(parser.parseRichItemJson('{"itemClass":"Ring"}').tooltipState, undefined);
});

test("catalog target ordinals retain fixed numbers, midpoint damage and non-editable text", () => {
  for (const v of data.rolls) {
    const index = price.compileDevStatsIndex({ result: [{ id: "explicit", entries: [{ id:"explicit.stat_1", text:v.template }] }] });
    const outcome = price.matchDevStatDetailed(index, v.text, "explicit", "weapon");
    assert.equal(outcome.kind, "matched", v.text);
    assert.equal(outcome.match.primaryValue, v.value);
    assert.deepEqual(outcome.match.rollTarget, v.target);
    const span = view.rollSpan(v.text, outcome.match.rollTarget);
    if (!v.target) assert.equal(span, null);
    if (v.value === 2) assert.equal(span.before, "Gain 1 Rage every ");
    if (v.value === 23.5) assert.deepEqual(span, { before:"Adds ", plus:false, after:" Fire Damage", average:true });
  }
  const sources = ["crafted","implicit","explicit","fractured","rune","desecrated","enchant","mutated"];
  const sorted = view.orderedModifiers(sources.map(group => ({ group, text:group })));
  assert.deepEqual(sorted.map(s => s.index), [6,4,1,3,2,5,0,7]);
  assert.deepEqual(sorted.map(s => s.tag), ["En","R","Im","F","","D","C","M"]);
  assert.equal(sorted.find(s => s.tag === "F").color, "#A29162");
  assert.equal(sorted.find(s => s.tag === "C").color, "#B8DAF1");
  assert.equal(sorted.find(s => s.tag === "M").color, "#AD3340");
  const bonded = view.orderedModifiers([{ group: "rune", text: "Bonded: +6% to all Elemental Resistances", isBonded: true }]);
  assert.equal(bonded[0].tag, "B");
  assert.equal(bonded[0].color, "#C7C0A5");
});

test("white base searches include ordinary augment sockets, level and quality, and all gear filters its own rarity", () => {
  const queryFor = text => {
    const item = parser.parseFullPoe2ClipboardText(text);
    const filters = price.buildDevSuggestedFilters(item);
    return JSON.parse(price.buildPriceCheckTradeJson(item, filters)).query;
  };
  for (const sockets of ["Sockets: S", "Augment Sockets: 1", "Rune Sockets: 1"]) {
    const query = queryFor(`Item Class: Helmets\nRarity: Normal\nSuperior Brigand Mask\n--------\nQuality: +12%\n--------\n${sockets}\n--------\nItem Level: 64`);
    assert.equal(query.type, "Brigand Mask");
    assert.equal(query.name, undefined);
    assert.deepEqual(query.filters.type_filters.filters, {
      rarity:{ option:"normal" }, ilvl:{ min:64 }, quality:{ min:12 },
    });
    assert.deepEqual(query.filters.equipment_filters.filters, { rune_sockets:{ min:1 } });
  }
  const plain = queryFor("Item Class: Helmets\nRarity: Normal\nBrigand Mask\n--------\nItem Level: 41");
  assert.deepEqual(plain.filters.type_filters.filters, { rarity:{ option:"normal" }, ilvl:{ min:41 } });
  assert.equal(plain.filters.equipment_filters, undefined);
  const magic = queryFor("Item Class: Helmets\nRarity: Magic\nBrigand Mask of the Bear\n--------\nItem Level: 64");
  assert.equal(magic.filters.type_filters.filters.rarity.option, "magic");
  for (const [name, rarity] of [["Gale Flight","rare"], ["Soul Tether","unique"]]) {
    const query = queryFor(data.cases.find(c => c.clipboard.includes(name)).clipboard);
    assert.equal(query.filters.type_filters.filters.rarity.option, rarity);
  }
});

test("zero, max-only, status schema, disabled export and typed options survive payload construction", () => {
  const item = parser.parseFullPoe2ClipboardText(data.cases.find(c => c.clipboard.includes("Fireball")).clipboard);
  const f = { ...price.buildDevSuggestedFilters(item), minGemLevel:null, maxGemLevel:19, minGemSockets:0, maxGemSockets:0,
    minQuality:0, maxQuality:0, sanctified:"yes", mirrored:"no" };
  const capabilities = { supportedMiscFilters:Object.keys(data.misc) };
  const request = { league:"Standard", parsedItem:item, filters:f };
  for (const locale of ["en","de","ja","ko"]) {
    const query = price.buildPriceCheckTradeJson(item, f, false, locale, capabilities);
    const payload = JSON.parse(query);
    assert.deepEqual(price.buildDevSearchPayload(request, false, undefined, false, new Set(Object.keys(data.misc))), payload);
    const url = price.buildSafeTradeSiteUrlForLocale("Standard", "", query, locale);
    assert.deepEqual(JSON.parse(new URL(url).searchParams.get("q")), payload);
    const filters = payload.query.filters;
    assert.deepEqual(filters.type_filters.filters.quality, { min:0, max:0 });
    for (const [key, val] of Object.entries(data.misc)) assert.deepEqual(filters.misc_filters.filters[key], val);
    assert.equal(filters.equipment_filters?.filters.rune_sockets, undefined);
  }
  assert.throws(() => price.buildPriceCheckTradeJson(item, f), /unavailable/);
  for (const patch of [{ minGemLevel:20 }, { maxGemSockets:0.5 }, { minQuality:-1 }, { maxItemLevel:2**31 }]) {
    assert.throws(() => price.validatePriceCheckFiltersTs({ ...f, ...patch }));
  }
  for (const option of [0,"0"]) {
    const row = { valueCapability:"numericAndOption", option, min:null, max:0, statId:"explicit.stat_1" };
    assert.deepEqual(price.buildPriceCheckStatFilterRowTs(row, true, false).value, { option, max:0 });
    assert.equal(price.buildPriceCheckStatFilterRowTs(row, false, false), null);
    assert.equal(price.buildPriceCheckStatFilterRowTs(row, false, true).disabled, true);
  }
  assert.deepEqual(view.statusPatch({}, "twiceCorrupted","yes"), { twiceCorrupted:"yes", corrupted:"yes" });
  assert.deepEqual(view.statusPatch({twiceCorrupted:"yes"},"corrupted","no"), { corrupted:"no", twiceCorrupted:"any" });
});

test("all art families have complete triples, approved origins, fallback and core Rust prefetch parity", t => {
  const manifest = Object.values(assets.POE2_NAMEPLATE_TEXTURES);
  assert.equal(manifest.length, 18);
  assert.equal(Object.keys(assets.POE2_SEPARATORS).length, 7);
  const urls = [...manifest.flatMap(Object.values), ...Object.values(assets.POE2_SEPARATORS), ...Object.values(assets.POE2_MARKS)];
  assert.equal(new Set(urls).size, 65);
  const rust = read("src-tauri/src/assets/mod.rs");
  const original = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  t.after(() => {
    if (original) Object.defineProperty(globalThis, "navigator", original);
    else delete globalThis.navigator;
    desktop = true;
  });
  for (const ua of ["Windows NT 10.0", "Linux"]) {
    Object.defineProperty(globalThis, "navigator", { configurable:true, value:{ userAgent:ua } });
    for (const url of urls) {
      assert.match(url, /^https:\/\/cdn\.poe2db\.tw\/image\/.+\.webp$/);
      const local = assets.resolveTooltipArt(url);
      assert.ok(local.startsWith(ua === "Linux" ? "evasset://localhost/" : "http://evasset.localhost/"));
      assert.equal(new URL(local).searchParams.get("url"), url);
      assert.equal(rust.includes(url), assets.PREFETCH_CORE_ASSET_URLS.includes(url));
    }
  }
  assert.equal(assets.resolveTooltipArt("http://cdn.poe2db.tw/item.webp"), null);
  desktop = false;
  assert.equal(assets.resolveTooltipArt(urls[0]), null);
  const fallback = render(React.createElement(frames.PoEItemNameplate, { name:"Wrath Call", rarity:"Rare", baseType:"Bow" }));
  assert.match(fallback, /Wrath Call/);
  assert.doesNotMatch(fallback, /cdn\.poe2db\.tw/);
  assert.deepEqual([0,460,492,520,736].map(w => view.clampPopupWidth(w,1280)), [460,460,492,520,520]);
  assert.equal(view.clampPopupWidth(960,400), 376);
});

const ui = {
  draftEpoch:1, pendingDrafts:new Set(), capabilities:{supportedMiscFilters:["sanctified","mirrored"]},
  sourceLocale:"en", canUseWeightedSum:true, setDraftPending:()=>{},
};
const store = Object.assign(fn => fn(ui), { getState: () => ui });
const uiDeps = { "@/store/usePriceCheckStore": { usePriceCheckStore:store }, "@/lib/assets": assets };
const body = load("components/pricecheck/PriceCheckTooltipBody.tsx", {
  ...uiDeps,
  "@/components/items/PoEItemSeparator": { PoEItemSeparator:() => React.createElement("hr") },
  "@/components/ui/FlatSelect": { FlatSelect:({ariaLabel}) => React.createElement("button", null, ariaLabel) },
  "@/lib/clipboardParser": parser, "@/lib/clipboardLocales": locales, "@/lib/priceCheckTooltip": view,
  "./InlineRollBox":load("components/pricecheck/InlineRollBox.tsx", { ...uiDeps, "@/lib/inlineRoll":roll }),
  "./TooltipFilterLine":load("components/pricecheck/TooltipFilterLine.tsx", { ...uiDeps, "@/lib/priceCheckTooltip": view }),
});
function tooltip(item, filters, properties = [], showHidden = false) {
  return render(React.createElement(body.PriceCheckTooltipBody, {
    item, filters, properties, league:"Standard", showHidden, score:new Map(), danger:new Map(),
  }));
}

test("price check keeps affix tiers and original roll percentages visible independently of filters", () => {
  const parse = name => parser.parseFullPoe2ClipboardText(data.cases.find(c => c.clipboard.includes(name)).clipboard);
  const bow = parse("Gale Flight");
  const prefix = bow.mods.find(m => m.affixKind === "Prefix");
  const sourceModIndex = bow.mods.indexOf(prefix);
  const filter = { sourceModIndex, statId:"explicit.stat_1", enabled:false, min:10, max:null };
  const label = /<span class="poe-roll-tag" style="color:#C17BE9">58%<\/span><span class="poe-line-text">Adds 18 to 29 Fire Damage<\/span><span class="poe-line-end"><span class="poe-tier-tag" style="color:#E8787C">P2<\/span>/;
  const unfiltered = tooltip(bow, { mods:[] });
  assert.match(unfiltered, label);
  assert.match(unfiltered, /data-modifier="rune" style="color:#B4B4FF"/);
  assert.match(unfiltered, /data-modifier="rune" style="color:#B8DAF1"/);
  assert.match(tooltip(bow, { mods:[filter] }), label);
  assert.match(tooltip(bow, { mods:[{ ...filter, enabled:true }] }), label);

  const spear = tooltip(parse("Golem Edge"), { mods:[] });
  assert.equal((spear.match(/<span class="poe-tier-tag" style="color:#7CAFF4">S1<\/span>/g) ?? []).length, 3);
  assert.doesNotMatch(spear, /#C17BE9/);
  const belt = tooltip(parse("Soul Tether"), { mods:[] });
  assert.match(belt, /<span class="poe-roll-tag" style="color:#C17BE9">90%<\/span>/);
  assert.doesNotMatch(belt, /#E8787C|#7CAFF4/);
});

test("merged armour lines stay with explicit modifiers while elemental resistance stays below More Filters", () => {
  const item = parser.parseFullPoe2ClipboardText([
    "Item Class: Body Armours", "Rarity: Rare", "Doom Carapace", "Iron Cuirass", "--------",
    "Item Level: 82", "--------", "+16% of Armour also applies to Elemental Damage (rune)", "--------",
    "81% increased Armour", "50% increased Armour", "+50% of Armour also applies to Elemental Damage",
    "+249 to Armour", "+100 to Armour", "+31 to Strength", "+35% to Fire Resistance", "--------", "Corrupted",
  ].join("\n"));
  const ids = [1,2,2,1,3,3,4,5];
  item.mods.forEach((m,i) => Object.assign(m, {
    statId:m.group + ".stat_" + ids[i], valueCapability:"numeric",
    rollTarget:{ kind:"single", firstToken:0, lastToken:0 },
  }));
  Object.assign(item.mods[1], { affixKind:"Prefix", tier:1, rollPercentile:75 });
  Object.assign(item.mods[2], { affixKind:"Prefix", tier:3, rollPercentile:40 });
  const { combinedMods } = scorer.scoreItemDev(item, null);
  const filters = { mods:[], combinedMods };
  for (const row of combinedMods) {
    row.enabled = row.totalValue !== 66;
    row.min = row.totalValue;
  }
  const html = tooltip(item, filters);
  const blocks = html.split("<hr/>");
  const affixes = blocks.find(b => b.includes("+31 to Strength"));
  assert.ok(affixes);
  for (const label of ["131% increased Armour", "+66% of Armour also applies to Elemental Damage", "+349 to Armour"]) {
    assert.ok(affixes.includes('aria-label="' + label + '"'), label);
  }
  assert.match(affixes, /data-modifier="explicit" style="color:#8888FF"/);
  assert.match(affixes, /75%.*40%.*value="131".*P1.*P3/);
  assert.match(affixes, />Sum<\/button>/);
  assert.match(affixes, /value="349"/);
  assert.equal((affixes.match(/<input /g) ?? []).length, 2);
  assert.ok(html.indexOf(affixes) < html.indexOf("Corrupted"));
  const summary = html.split("</details>")[1];
  assert.doesNotMatch(summary, /Armour/);
  assert.match(summary, /Total Elemental Resistance/);
  assert.match(summary, /Show 7 Hidden Mods/);
  const expanded = tooltip(item, filters, [], true);
  assert.match(expanded, /81% increased Armour/);
  assert.doesNotMatch(expanded.split("</details>")[1], /Armour/);
});

test("Sanctified roll quality survives matching and renders above 100% on the item and hover card", () => {
  const { ModHoverCard } = load("components/pricecheck/ModHoverCard.tsx", {
    "@/components/poe2": { PoePlate: "span" }, "@/lib/priceCheckTooltip": view,
    "react-dom": { createPortal: child => child },
  });
  const previous = { window:globalThis.window, document:globalThis.document };
  try {
    globalThis.window = { innerWidth:1200, innerHeight:800 };
    globalThis.document = { body:{} };
    for (const { clipboard, template, percent } of data.rollQuality) {
      const item = parser.parseFullPoe2ClipboardText(clipboard);
      assert.equal(item.mods[0].rollPercentile, percent, clipboard);
      const stats = price.compileDevStatsIndex({ result:[{ id:"explicit", entries:[{ id:"explicit.stat_1", text:template }] }] });
      price.annotateDevMods(item, stats, "en");
      const mod = item.mods[0];
      assert.ok(mod.statId);
      assert.equal(mod.rollPercentile, percent);
      assert.ok(tooltip(item, { mods:[] }).includes('class="poe-roll-tag" style="color:#C17BE9">' + percent + '%</span>'));
      const anchor = { mod, rect:{ left:350, right:600, top:200 } };
      const card = render(React.createElement(ModHoverCard, { anchor }));
      assert.match(card, /Roll Quality/);
      assert.ok(card.includes(">" + percent + "%</span>"));
      assert.match(card, /style="width:100%"/);
    }
  } finally {
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete globalThis[key];
      else globalThis[key] = value;
    }
  }
});

test("roll labels preserve real zero and perfect rolls and omit fixed or unknown ones", () => {
  const mod = { group:"explicit", text:"+3 to Level of all Melee Skills", affixKind:"Suffix", tier:2 };
  const range = [{ min:1, max:3 }];
  for (const [rollPercentile, expected] of [[0,0], [99.8,100], [100,100], [null,null], [NaN,null], [Infinity,null], [-1,null]]) {
    const row = view.modifierAppearance({ ...mod, rollRanges:range, rollPercentile });
    assert.equal(row.tag, "S2");
    assert.equal(row.rollPercent, expected);
  }
  const fixed = view.modifierAppearance({ ...mod, rollRanges:[{ min:3, max:3 }], rollPercentile:100 });
  assert.equal(fixed.rollPercent, null);
  assert.equal(fixed.tag, "S2");
});

test("one editable value per selected source row and none on literals, hidden rows or inactive lines", () => {
  const item = parser.parseFullPoe2ClipboardText(data.cases[0].clipboard);
  item.mods = data.rolls.map((v,i) => ({
    group:"explicit", text:v.text, key:String(i), statId:"explicit.stat_"+i, primaryValue:v.value,
    rollTarget:v.target, valueCapability:v.target ? "numeric" : "presenceOnly",
  }));
  const filters = { mods:item.mods.map((m, i) => ({ statId:m.statId, sourceModIndex:i, enabled:true,
    min:m.primaryValue, max:null, valueCapability:m.valueCapability })) };
  const html = tooltip(item, filters);
  assert.equal((html.match(/<input /g) ?? []).length, 3);
  assert.doesNotMatch(html, /<button[^>]*>[^<]*<input/);
  assert.match(html, /aria-pressed="true"/);
  assert.match(html, /value="23.5"/);
  assert.match(html, / avg/);
  assert.match(html, /Gain 1 Rage every /);
  assert.match(html, /20 seconds/);
  filters.mods.forEach(m => m.enabled = false);
  assert.doesNotMatch(tooltip(item, filters), /<input /);
  const total = { id:"total", label:"Total Elemental Resistance", mode:"weight", memberModIndices:[0,1],
    min:0, max:0, enabled:true, totalValue:38, countMin:1, perStatMin:0, statEntries:[{id:"a"},{id:"b"}] };
  filters.combinedMods = [total];
  const sum = tooltip(item, filters);
  assert.match(sum, /Show 2 Hidden Mods/);
  assert.match(sum, /value="0-0"/);
  assert.equal((sum.match(/<input /g) ?? []).length, 1);
  total.mode = "count";
  const count = tooltip(item, filters, [], true);
  assert.match(count, /Match at least/);
  assert.equal((count.match(/<input /g) ?? []).length, 1);
  assert.match(count, /value="0"/);
  total.enabled = false;
  filters.maxRequiresLevel = 72;
  filters.minQuality = 0;
  const props = tooltip(item, filters, [
    {key:"reqlvl",label:"Requires Level",displayValue:"72",defaultMax:72,minKey:"minRequiresLevel",maxKey:"maxRequiresLevel"},
    {key:"quality",label:"Quality",displayValue:"+0%",minKey:"minQuality",maxKey:"maxQuality"},
  ]);
  assert.match(props, /value="--72"/);
  assert.equal((props.match(/<input /g) ?? []).length, 2);
});

test("Regex renders seven independent property pairs including 0, with the dedicated route before Trade", () => {
  const regex = load("lib/waystoneRegex");
  const selection = { ...regex.createEmptyWaystoneSelection(), minRevives:0, maxRevives:0 };
  const panelState = { selection, draftErrors:{}, presets:[], boundDrafts:regex.selectionToBoundDrafts(selection) };
  const app = { settings:{ gameLanguage:"en", developerMode:false }, activeRoute:"waystone" };
  const deps = {
    "@/components/poe2": { PoeInputWell:"input", PoeButton: "button", PoePanel:"div", PoePlate:"span" },
    "@/components/ui/WaystoneTier15Icon": load("components/ui/WaystoneTier15Icon.tsx"),
    "@/lib/errors":{}, "@/lib/priceCheck":{}, "@/lib/slice6":{getBuiltinWaystoneExamples:()=>[]},
    "@/store/useAppStore":{useAppStore:fn=>fn(app)}, "@/store/useSlice6Store":{useSlice6Store:fn=>fn(panelState)},
    "@/components/poe2/navigation.css":{},
  };
  const panel = load("components/cheatsheets/WaystoneRegexPanel.tsx", deps);
  const controls = render(React.createElement(panel.WaystoneRegexPanel));
  assert.equal((controls.match(/placeholder="(?:Min|Max)"/g) ?? []).length, 14);
  assert.equal((controls.match(/value="0"/g) ?? []).length, 2);
  assert.match(controls, /Clear Revives Available/);
  assert.match(controls, /Clear Properties/);
  assert.match(controls, /Live Waystone Tester/);
  assert.doesNotMatch(read("src/components/cheatsheets/WaystoneRegexPanel.tsx"), /\b(?:Star|Sparkles)\b/);
  const rail = load("components/layout/LeftRail.tsx", deps);
  const nav = render(React.createElement(rail.LeftRail));
  assert.match(nav, /aria-label="Waystone Regex" aria-current="page".*?<\/button><button[^>]*aria-label="Trade &amp; Price Check Hub"/s);
  const icon = nav.match(/aria-label="Waystone Regex".*?<\/button>/s)[0];
  assert.match(icon, /<svg [^>]*width="20" height="20"[^>]*stroke="currentColor"/);
  const carving = icon.match(/<g [^>]*>.*?<\/g>/s)?.[0];
  assert.ok(carving && controls.includes(carving), "The rail and Regex panel share the Waystone design");
  for (const [svg] of nav.replace(icon, "").matchAll(/<svg [^>]*>/g)) {
    assert.match(svg, /width="18" height="18"/);
  }
  assert.doesNotMatch(icon, /<img|<filter|<polygon/);
  assert.doesNotMatch(nav, /◆|divider/i);
  assert.match(read("src/App.tsx"), /case "waystone":[\s\S]*?<WaystoneRegexPanel/);
  assert.match(read("src/screens/TradeHubScreen.tsx"), /<CheatSheetsPanel onOpenWaystoneBuilder=\{\(\) => setActiveRoute\("waystone"\)/);
});

test("v1.2.0 fallback counts, update surfaces, unchanged v11 schema and dedicated size keys", () => {
  for (const path of ["UpdateModal", "TopBar"]) assert.doesNotMatch(read("src/components/layout/"+path+".tsx"), /\b(?:Star|Sparkles)\b/);
  const settings = read("src/screens/SettingsScreen.tsx");
  assert.doesNotMatch(settings.slice(settings.indexOf("ExileVault II Updates") - 200), /<(?:Star|Sparkles)\b/);
  assert.match(settings, />v1\.2\.0</);
  assert.equal(read("src/lib/updater.ts").match(/1\.2\.0/g).length,3);
  assert.equal(read("vite.config.ts").match(/1\.2\.0/g).length,2);
  assert.equal([...read("src-tauri/src/db/migrations.rs").matchAll(/version: (\d+),/g)].at(-1)[1], "11");
  const popup = read("src/components/pricecheck/PriceCheckPopup.tsx");
  const hoverCard = read("src/components/pricecheck/ModHoverCard.tsx");
  const css = read("src/components/poe2/pricecheck.css");
  assert.doesNotMatch(popup, /<PoePanel\b|<PoeDivider\b|startResize|pc_size\.|cursor-nwse-resize|cursor-ew-resize/);
  assert.doesNotMatch(hoverCard, /\bPoeDivider\b/);
  assert.match(popup, /fixedWidth/);
  assert.match(popup, /ariaLabel="Broad tolerance percentage"/);
  assert.doesNotMatch(popup, /InlineRangeInputs|gridColsClass|<select\b/);
  assert.match(css, /\.poe-evaluate\s+\.poe-tooltip-body\s*\{[^}]*overflow:\s*visible;[^}]*max-height:\s*none;/s);
  assert.match(css, /\.poe-listings\s*\{[^}]*overflow-y:\s*auto;/s);
  assert.match(css, /\.poe-evaluate\s+\.poe-extra,\s*\.poe-disclosure,\s*\.poe-scope\s*\{[^}]*Fontin SmallCaps/s);
  assert.doesNotMatch(css, /market-section\.webp|market-tab\.webp|hud-frame-9slice\.webp/);
});

test("More Filters uses Fontin capitalization, mod origin scopes use Fontin, and tablet usage ignores broad", () => {
  const item = parser.parseFullPoe2ClipboardText(data.cases.find(c => c.clipboard.includes("Golem Edge")).clipboard);
  item.mods[0].statId = "fractured.stat_1";
  item.mods[0].explicitStatId = "explicit.stat_1";
  item.mods[2].statId = "crafted.stat_2";
  item.mods[2].explicitStatId = "explicit.stat_2";
  const html = tooltip(item, {
    rarityFilter: "rare",
    corrupted: "no",
    mods: [
      { statId: "fractured.stat_1", explicitStatId: "explicit.stat_1", sourceModIndex: 0, enabled: false, min: null, max: null, useExplicitStat: true },
      { statId: "crafted.stat_2", explicitStatId: "explicit.stat_2", sourceModIndex: 2, enabled: false, min: null, max: null, useExplicitStat: false },
    ],
  });
  assert.match(html, /class="poe-extra font-poe"/);
  assert.match(html, /<summary>More Filters · Rare · Corrupted No<\/summary>/);
  assert.match(html, /class="poe-scope font-poe"[^>]*>Any<\/button>/);
  assert.match(html, /class="poe-scope font-poe"[^>]*>Crafted<\/button>/);

  // Crafted / Fractured / Desecrated mods default to Any (`useExplicitStat: true`) in TS buildDevSuggestedFilters
  const defaultScopeItem = parser.parseFullPoe2ClipboardText(
    "Item Class: Body Armours\nRarity: Rare\nViper Shell\nVaal Regalia\n--------\nItem Level: 82\n--------\n+80 to maximum Life (fractured)\n+30% to Fire Resistance (desecrated)\n+40 to maximum Mana (crafted)",
  );
  defaultScopeItem.mods[0].statId = "fractured.stat_1";
  defaultScopeItem.mods[0].explicitStatId = "explicit.stat_1";
  defaultScopeItem.mods[1].statId = "desecrated.stat_2";
  defaultScopeItem.mods[1].explicitStatId = "explicit.stat_2";
  defaultScopeItem.mods[2].statId = "crafted.stat_3";
  defaultScopeItem.mods[2].explicitStatId = "explicit.stat_3";
  const defaultScopeFilters = price.buildDevSuggestedFilters(defaultScopeItem, 0.05);
  assert.deepEqual(
    defaultScopeFilters.mods.map(m => m.useExplicitStat),
    [true, true, true],
  );

  // Tablet usage detection & immunity in TS parser + buildDevSuggestedFilters
  const tabletClip = "Item Class: Tablets\nRarity: Magic\nExpedition Tablet of Twins\n--------\nItem Level: 81\n--------\nAdds a Kalguuran Expedition to a Map \n10 uses remaining (implicit)\n--------\nExpeditions have +34% Surpassing chance to Duplicate Runic Monsters in Map";
  const tablet = parser.parseFullPoe2ClipboardText(tabletClip);
  const usageMod = tablet.mods.find(m => /uses remaining/i.test(m.text));
  const explicitMod = tablet.mods.find(m => /duplicate runic monsters/i.test(m.text));
  assert.ok(usageMod && explicitMod);
  usageMod.statId = "implicit.stat_1714888636";
  usageMod.valueCapability = "numeric";
  explicitMod.statId = "explicit.stat_779964546";
  explicitMod.valueCapability = "numeric";
  assert.equal(parser.isTabletUsageMod(tablet, usageMod), true);
  assert.equal(parser.isTabletUsageMod(tablet, explicitMod), false);
  const f20 = price.buildDevSuggestedFilters(tablet, 0.2);
  const usageFilter = f20.mods.find(m => m.statId === "implicit.stat_1714888636");
  const explicitFilter = f20.mods.find(m => m.statId === "explicit.stat_779964546");
  assert.equal(usageFilter.min, 10, "tablet usage must not be lowered by -20% broad");
  assert.equal(explicitFilter.min, 27, "explicit tablet mod relaxes by -20%");
});
