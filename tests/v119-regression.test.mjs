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
const appraisal = load("lib/itemAppraisal", {
  "@/lib/clipboardParser": parser, "@/lib/modScorer": scorer,
  "../../data/build_advisor_rules.json": { default: json("data/build_advisor_rules.json") },
});
const pricing = load("lib/priceEstimate", {
  "@/lib/clipboardParser": parser, "@/lib/clipboardLocales": locales, "@/lib/itemAppraisal": appraisal,
});

const checkedAt = Date.parse("2026-06-01T00:00:00Z");
function pricedRing(life = 100) {
  return parser.parseFullPoe2ClipboardText("Item Class: Rings\nRarity: Rare\nStorm Band\nBreach Ring\n--------\nItem Level: 82\n--------\n+" + life + " to maximum Life");
}
function comparison(id, amount, life = 100, fields = {}) {
  return {
    id: String(id), accountName: "seller-" + id, priceAmount: amount, priceCurrency: "exalted",
    valueExalt: amount, valueDivine: null, indexedAt: new Date(checkedAt).toISOString(),
    baseType: "Breach Ring", rarity: "Rare", itemLevel: 82, corrupted: false, twiceCorrupted: false,
    isMerchant: true, itemJson: JSON.stringify({ explicitMods: ["+" + life + " to maximum [Life]"] }),
    ...fields,
  };
}
function market(listings, extra = {}) {
  return {
    filtersUsed: { mods: [{ enabled: true, sourceModIndex: 0 }] }, receivedAtMs: checkedAt,
    listings, fetchedCount: listings.length, totalMatches: listings.length,
    stats: { divineToExalt: 100, medianExalt: 999 }, ...extra,
  };
}
function estimate(item, listings, extra) {
  return pricing.estimatePrice(item, market(listings, extra), null, "en");
}

function appraise(item, baseOnly = false) {
  return appraisal.appraiseItem(item, scorer.scoreItemDev(item, null), baseOnly);
}

function salesFor(item, amount = 35) {
  return [1, 2, 3, 4, 5].map(i => ({
    tradedAt: checkedAt / 1000 - i * 3600, currency: "exalt", amount,
    itemJson: JSON.stringify({ ...item.richMeta, socketCount: item.sockets }),
  }));
}

function localValue(item, sales, quick = null, rate = 100, baseOnly = false) {
  const signal = scorer.scoreItemDev(item, quick);
  return pricing.estimateFromItem(item, appraisal.appraiseItem(item, signal, baseOnly), signal, "en", quick,
    { sales, rate, atMs: checkedAt });
}

test("gear appraisal works offline, uses real roll tiers and separates crafting bases from finished gear", () => {
  const ring = pricedRing();
  const ordinary = appraise(ring);
  assert.ok(ordinary.details.some(line => line.includes("Breach Ring")));
  assert.ok(ordinary.score > appraise({ ...ring, baseType: "Iron Ring" }).score);
  assert.ok(ordinary.score > appraise({ ...ring, itemLevel: 40 }).score);
  assert.ok(ordinary.score > appraise(pricedRing(10)).score);
  assert.ok(appraise({ ...ring, quality: 30 }).score > appraise({ ...ring, quality: 20 }).score);
  for (const flag of ["corrupted", "twiceCorrupted", "sanctified", "mirrored"]) {
    assert.ok(ordinary.score > appraise({ ...ring, [flag]: true }).score);
  }
  const rolled = { ...ring, mods: [{ ...ring.mods[0], tier: 1, rollPercentile: 98 }] };
  assert.ok(appraise(rolled).score > ordinary.score);
  assert.equal(appraise(rolled, true).score, appraise(pricedRing(10), true).score);
  assert.equal(localValue(ring, []), null);
  assert.equal(appraise({ ...ring, unidentified:true }), null);
  assert.equal(appraise({ ...ring, rarity:"Currency" }), null);
  const boots = parser.parseFullPoe2ClipboardText("Item Class: Boots\nRarity: Rare\nIron March\nIron Greaves\n--------\nItem Level: 80\n--------\n30% increased Movement Speed");
  const sockets = n => appraise({ ...boots, sockets:n }).score;
  assert.ok(sockets(2) - sockets(1) > sockets(1) - sockets(0));
  const advanced = appraise({ ...boots, sockets:2, quality:28, fractured:true });
  assert.match(advanced.details.join(" "), /extra socket.*28% quality/);
  assert.ok(advanced.score > sockets(2));
  const bow = name => appraise(parser.parseFullPoe2ClipboardText("Item Class: Bows\nRarity: Normal\n" + name + "\n--------\nItem Level: 82"));
  assert.ok(bow("Obliterator Bow").score > bow("Crude Bow").score);
  assert.match(bow("Obliterator Bow").details.join(" "), /base DPS/);
});

test("completed sales calibrate a currency estimate without a live page and adjust for the inspected gear", () => {
  const ring = pricedRing(90);
  const sales = salesFor(ring);
  const sold = localValue(ring, sales);
  assert.equal(sold.source, "sales");
  assert.equal(sold.sales, 5);
  assert.ok(Math.abs(sold.value - 35) < 0.001);
  assert.ok(localValue(pricedRing(100), sales).value > sold.value);
  assert.ok(localValue(pricedRing(80), sales).value < sold.value);
  assert.ok(localValue({ ...ring, quality: 30 }, sales).value > sold.value);
  assert.ok(localValue({ ...ring, corrupted: true }, sales).value < sold.value);
  assert.equal(localValue({ ...ring, baseType: "Gold Ring" }, sales), null);
  assert.equal(localValue(ring, sales, null, 100, true), null);
  assert.equal(localValue(ring, sales.slice(0, 2)), null);
  assert.equal(localValue(ring, sales.map(s => ({ ...s, tradedAt:s.tradedAt - 22*86400 }))), null);
  assert.equal(localValue(ring, sales.map(s => ({ ...s, currency:"chaos" }))), null);
  assert.equal(localValue(ring, sales.map(s => ({ ...s, itemJson:"{" }))), null);
  const divine = sales.map(s => ({ ...s, currency:"divine", amount:2 }));
  assert.equal(localValue(ring, divine, null, null).currency, "divine");
  assert.equal(localValue(ring, divine, null, 120).value, 240);
});

test("the unique price index adjusts for the actual copy and rejects stale or ambiguous prices", () => {
  const ring = { ...pricedRing(), rarity:"Unique" };
  const quick = { source:"market", unitExalt:40, fetchedAt:checkedAt/1000, isExchangeFastPath:false };
  const neutral = localValue(ring, [], quick);
  assert.equal(neutral.source, "unique");
  assert.equal(neutral.value, 40);
  assert.ok(localValue({ ...ring, quality:30 }, [], quick).value > neutral.value);
  const vaal = { ...ring, corrupted:true, mods:[{ ...ring.mods[0], rollPercentile:115 }] };
  assert.ok(localValue(vaal, [], quick).value > localValue({ ...ring, corrupted:true }, [], quick).value);
  assert.equal(localValue(ring, [], { ...quick, fetchedAt: quick.fetchedAt - 90000 }), null);
  assert.equal(localValue({ ...ring, disc:"variant" }, [], quick), null);
  assert.equal(localValue(pricedRing(), [], quick), null);
  const drawback = pct => ({ ...ring, corrupted:true, mods:[{ ...ring.mods[0],
    text:"20% increased Damage taken", primaryValue:20, rollPercentile:pct }] });
  assert.equal(localValue(drawback(120), [], quick).value, localValue(drawback(20), [], quick).value);
});

test("a low-impact line on both items does not discount an identical copy", () => {
  const ring = parser.parseFullPoe2ClipboardText(pricedRing().rawText + "\n15% reduced Attribute Requirements");
  assert.equal(appraise(ring).power[1], 0);
  const sold = localValue(ring, salesFor(ring, 40));
  assert.equal(sold.value, 40);
  assert.equal(sold.closeMatches, 5);
});

test("sale calibration learns an item premium only with two-sided evidence and lower prediction error", () => {
  const ring = pricedRing();
  const sales = [90,92,94,96,98,102,104,106,108,110].map(life =>
    salesFor(pricedRing(life), 50 * (life / 100) ** 2)[0]);
  const learned = localValue(ring, sales);
  assert.equal(learned.learnedFromSales, true);
  assert.ok(Math.abs(learned.value - 50) < 0.01);
  assert.equal(localValue(ring, sales.map(s => ({ ...s, amount:50 }))).learnedFromSales, false);
  assert.equal(localValue(pricedRing(110), sales).learnedFromSales, false);
});

test("other bases only contribute when the catalog verifies the slot and multiple affixes match", () => {
  const item = parser.parseFullPoe2ClipboardText(pricedRing().rawText + "\n+30 to Strength");
  const related = salesFor(item, 25).map(s => ({ ...s, related:true,
    itemJson:JSON.stringify({ ...item.richMeta, baseType:"Iron Ring" }) }));
  assert.equal(localValue(item, related).relatedSales, 5);
  assert.equal(localValue(item, [...related, ...salesFor(item, 60)]).relatedSales, 0);
  assert.equal(localValue(pricedRing(), related), null);
  assert.equal(localValue(item, related.map(s => ({ ...s, related:false }))), null);
});

test("identical listing prices give different valuations for quality, sockets and locked gear", () => {
  const boots = parser.parseFullPoe2ClipboardText("Item Class: Boots\nRarity: Rare\nIron March\nIron Greaves\n--------\nItem Level: 80\n--------\n30% increased Movement Speed");
  const rows = [1,2,3,4,5].map(i => comparison(i, 50, 100, { baseType:boots.baseType, socketCount:1,
    itemLevel:80, itemQuality:20, itemJson:JSON.stringify(boots.richMeta) }));
  const value = patch => {
    const item = { ...boots, sockets:1, quality:20, ...patch };
    return pricing.estimatePrice(item, market(rows), scorer.scoreItemDev(item, null), "en", appraise(item)).value;
  };
  assert.equal(value({}), 50);
  assert.ok(value({ sockets:2 }) > 50);
  assert.ok(value({ quality:30 }) > 50);
  assert.ok(value({ sanctified:true }) < 50);
  assert.ok(value({ fractured:true }) > 50);
});

test("the same market produces different estimates for the actual rolls, independently of the page median", () => {
  const rows = [
    ...[40, 44, 46, 50, 52].map((v, i) => comparison(i, v, 80)),
    ...[85, 90, 95, 100].map((v, i) => comparison(i + 5, v)),
  ];
  const strong = estimate(pricedRing(100), rows);
  const weak = estimate(pricedRing(80), rows);
  assert.equal(strong.kind, "estimate");
  assert.equal(weak.kind, "estimate");
  assert.ok(strong.value >= 85 && strong.value < 100);
  assert.ok(weak.value >= 40 && weak.value <= 52);
  assert.equal(strong.closeMatches, 4);
  assert.ok(!rows.some(r => r.valueExalt === strong.value));
  assert.deepEqual(estimate(pricedRing(), [...rows].reverse()), strong);
});

test("the estimate interpolates supported roll trends and declines noisy or one-sided fits", () => {
  const ring = pricedRing();
  price.annotateDevMods(ring, price.compileDevStatsIndex({ result:[{ id:"explicit", entries:[
    { id:"explicit.stat_1", text:"+# to maximum Life" },
  ] }] }), "en");
  const rolls = [91, 92, 93, 94, 95, 96, 101, 102];
  const trend = v => 100 * Math.exp((v - 100) * 0.04);
  const rows = rolls.map((v,i) => comparison(i, trend(v), v));
  const model = estimate(ring, rows);
  assert.equal(model.adjustedRoll, "+100 to maximum Life");
  assert.ok(Math.abs(model.value - 100) < 0.001);
  assert.ok(model.low <= model.value && model.high >= model.value);
  const noisy = rolls.map((v,i) => comparison(i, i % 2 ? 90 : 110, v));
  assert.equal(estimate(ring, noisy).adjustedRoll, null);
  const below = rolls.map((v,i) => comparison(i, trend(v-4), v-4));
  assert.equal(estimate(ring, below).adjustedRoll, null);
  const combined = { filtersUsed:{ mods:[], combinedMods:[{enabled:true, memberModIndices:[0]}] } };
  assert.equal(estimate(ring, rows, combined).adjustedRoll, null);
});

test("a relaxed Vaal search still values above-range comparables more than ordinary rolls", () => {
  const ring = parser.parseFullPoe2ClipboardText("Item Class: Rings\nRarity: Rare\nStorm Band\nBreach Ring\n--------\nItem Level: 82\n--------\n+101(90-100) to maximum Life\n--------\nCorrupted");
  price.annotateDevMods(ring, price.compileDevStatsIndex({ result:[{ id:"explicit", entries:[
    { id:"explicit.stat_1", text:"+# to maximum Life" },
  ] }] }), "en");
  const rows = [
    ...[40, 42, 43, 44, 45].map((v,i) => comparison(i, v, 100, {corrupted:true})),
    ...[78, 79, 80, 81, 82].map((v,i) => comparison(i+5, v, 101, {corrupted:true})),
  ];
  const result = estimate(ring, rows);
  assert.equal(result.closeMatches, 5);
  assert.ok(result.value >= 78);
  assert.equal(estimate(ring, rows.slice(0,5)).confidence, "Low");
});

test("localized decimals, socket counts and corruption distinguish similar trade tooltips", () => {
  const item = { ...pricedRing(), sockets:2, mods:[], displayProperties:[
    { kind:"attacks_per_second", text:"Angriffe pro Sekunde: 1,50 (erhöht)" },
  ] };
  const fields = {socketCount:2, itemJson: JSON.stringify({ properties:["Angriffe pro Sekunde: 1,50 (augmented)"] })};
  const rows = [90, 91, 92, 93, 94].map((v,i) => comparison(i, v, 100, fields));
  rows.push(comparison("slow", 1, 100, { itemJson: JSON.stringify({ properties:["Angriffe pro Sekunde: 0,75"] }) }));
  rows.push(comparison("socket", 55, 100, { ...fields, socketCount:1 }));
  rows.push(comparison("corrupted", 53, 100, { ...fields, corrupted:true }));
  const result = pricing.estimatePrice(item, market(rows), null, "de");
  assert.equal(result.kind, "estimate");
  assert.equal(result.sellers, 7);
  assert.equal(result.closeMatches, 5);
  assert.ok(result.value >= 90);
});

test("pricing rejects both tails and seller floods, and keeps every fetched listing intact", () => {
  const prices = [1, 47, 49, 50, 51, 52, 55, 10000];
  const rows = prices.map((ex, i) => comparison(i, ex));
  for (let i = 0; i < 8; i++) rows.push(comparison(20+i, 1, 100, { accountName: " SELLER-0 " }));
  rows.push(comparison(50, null), comparison(51, -3), comparison(52, Infinity),
    comparison(53, 500, 100, { accountName: "Unknown" }), comparison(54, 300, 100, { itemJson: "invalid" }));
  const before = structuredClone(rows);
  const result = estimate(pricedRing(), rows);
  assert.equal(result.kind, "estimate");
  assert.equal(result.outliers, 2);
  assert.equal(result.duplicates, 8);
  assert.equal(result.sellers, 6);
  assert.ok(result.value > 49 && result.value < 52);
  assert.deepEqual(rows, before);
  assert.equal(estimate(pricedRing(), rows.slice(8)).kind, "insufficient");
});

test("thin and split markets withhold prices, and old or truncated pages lower confidence", () => {
  const ring = pricedRing();
  const rows = Array.from({ length: 10 }, (_, i) => comparison(i, 1));
  assert.equal(estimate(ring, rows.slice(0, 2)).kind, "insufficient");
  assert.equal(estimate(ring, [1, 1, 1, 50, 50, 50].map((v, i) => comparison(i, v))).kind, "insufficient");
  const flat = estimate(ring, rows);
  assert.equal(flat.value, 1);
  assert.equal(flat.confidence, "High");
  assert.equal(estimate(ring, rows, { totalMatches: 500 }).confidence, "Moderate");
  const old = rows.map(r => ({...r, indexedAt:"2026-02-01T00:00:00Z"}));
  assert.equal(estimate(ring, old).confidence, "Low");
  const recent = [61, 63, 64, 66].map((v,i) => comparison(i+11, v));
  assert.ok(estimate(ring, [...old, ...recent]).value >= 61);
});

test("normalization uses valid rates only and never mixes unconvertible currencies", () => {
  const ring = pricedRing();
  const rows = [comparison(1, 100), comparison(2, 100), comparison(3, null, 100, { valueDivine:1 })];
  assert.equal(estimate(ring, rows).value, 100);
  const noRate = { stats: { divineToExalt:null } };
  assert.equal(estimate(ring, rows, noRate).kind, "insufficient");
  rows.push(comparison(4, null, 100, { valueDivine:1 }), comparison(5, null, 100, { valueDivine:1 }));
  const div = estimate(ring, rows, noRate);
  assert.equal(div.currency, "divine");
  assert.equal(div.value, 1);
  assert.equal(div.sellers, 3);
});

test("crafting bases ignore ordinary affixes, and unrelated rolls cannot price finished items", () => {
  const ring = pricedRing();
  const rows = [12, 13, 14, 15].map((v,i) => comparison(i,v,100,{
    itemJson: JSON.stringify({ implicitMods: ["+100 to maximum Life"] }),
  }));
  assert.equal(estimate(ring, rows).kind, "insufficient");
  const base = { craftingBase:true, filtersUsed:{ matchBaseType:true, mods:[] } };
  assert.equal(estimate(ring, rows, base).kind, "estimate");
  assert.equal(estimate(ring, rows.map(r => ({ ...r, baseType:"Ruby Ring" })), base).kind, "insufficient");
});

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
const filterLine = load("components/pricecheck/TooltipFilterLine.tsx", { ...uiDeps, "@/lib/priceCheckTooltip": view });
const body = load("components/pricecheck/PriceCheckTooltipBody.tsx", {
  ...uiDeps,
  "@/components/items/PoEItemSeparator": { PoEItemSeparator:() => React.createElement("hr") },
  "@/components/ui/FlatSelect": { FlatSelect:({ariaLabel}) => React.createElement("button", null, ariaLabel) },
  "@/lib/clipboardParser": parser, "@/lib/clipboardLocales": locales, "@/lib/priceCheckTooltip": view,
  "./InlineRollBox":load("components/pricecheck/InlineRollBox.tsx", { ...uiDeps, "@/lib/inlineRoll":roll }),
  "./TooltipFilterLine": filterLine,
});
function tooltip(item, filters, properties = [], showHidden = false) {
  return render(React.createElement(body.PriceCheckTooltipBody, {
    item, filters, properties, league:"Standard", showHidden, score:new Map(), danger:new Map(),
  }));
}

test("Total Attributes accepts a single roll, keeps individuals visible and searches the direct numeric total", () => {
  const ring = mods => parser.parseFullPoe2ClipboardText("Item Class: Rings\nRarity: Rare\nStorm Band\nBreach Ring\n--------\nItem Level: 82\n--------\n" + mods);
  const item = ring("+28 to Strength");
  item.mods[0].statId = "explicit.stat_4080418644";
  const get = (it, known) => scorer.scoreItemDev(it, null, 0.1, known).combinedMods.find(c => c.family === "attributes");
  const total = get(item);
  assert.equal(total.totalValue, 28);
  assert.equal(total.min, 25);
  assert.equal(total.pseudoStatId, "pseudo.pseudo_total_attributes");
  assert.deepEqual(total.statEntries.map(e => e.id), ["explicit.stat_4080418644"]);
  const filters = { ...price.buildDevSuggestedFilters(item), combinedMods:[total] };
  filters.mods[0].enabled = false;
  const html = tooltip(item, filters);
  assert.match(html, /to Strength/);
  assert.match(html, /Total Attributes/);
  assert.doesNotMatch(html, /to Dexterity|to Intelligence/);
  filters.mods[0].enabled = total.enabled = true;
  const stats = JSON.parse(price.buildPriceCheckTradeJson(item, filters)).query.stats;
  assert.deepEqual(stats, [{ type:"and", filters:[{ id:"pseudo.pseudo_total_attributes", value:{min:25}, disabled:false }] }]);
  const mixed = ring("+10 to all Attributes (implicit)\n--------\n+15 to Strength (rune)\n--------\n+30 to Dexterity\n+20 to Intelligence\nMinions gain +70 to Strength\n15% reduced Attribute Requirements");
  assert.equal(get(mixed).totalValue, 80);
  assert.equal(get(mixed).min, 72);
  assert.equal(get(mixed).enabled, true);
  const fallback = get(mixed, new Set());
  assert.equal(fallback.mode, "count");
  assert.equal(fallback.countMin, 3);
  assert.equal(fallback.perStatMin, 9);
  assert.deepEqual(fallback.statEntries.map(e => e.weight), [3,1,1]);
  assert.equal(get(ring("15% reduced Attribute Requirements")), undefined);
  assert.equal(get({ ...ring("+15 to all Attributes"), rarity:"Unique" }).totalValue, 45);
  item.mods[0].text = "+28 zu Stärke";
  assert.equal(get(item).totalValue, 28);
});

test("results show the source, guarded refresh, evidence and previous-price state without quoting a single listing", () => {
  const state = { ...ui, resultLocale: "en", rateLimitUntilMs: null, couldValue: null };
  const usePriceCheckStore = Object.assign(select => select(state), { getState: () => state });
  const { PriceCheckResults } = load("components/pricecheck/PriceCheckResults.tsx", {
    "@/store/usePriceCheckStore": { usePriceCheckStore }, "@/lib/priceCheck": price,
    "@/lib/priceEstimate": pricing, "@/lib/itemAppraisal": appraisal, "@/lib/clipboardLocales": locales, "@/lib/formatPrice": load("lib/formatPrice"),
    "@/components/items/PoEItemSeparator":{ PoEItemSeparator:() => null },
    "@/components/items/PoEItemTooltip":{ PoEItemTooltip:({ children }) => children },
    "@/components/ui/AssetImage":{}, "@/components/ui/FlatSelect":{ FlatSelect:() => null },
    "@/components/poe2":{ PoeButton: "button" },
    "@/components/ui/CurrencyPill":{ CurrencyGlyph:({ kind }) => React.createElement("i", null, kind) },
  });
  function page(prices) {
    state.result = market(prices.map((v,i) => comparison(i,v)), {totalMatches:43});
    return render(React.createElement(PriceCheckResults, {
      parsedItem:pricedRing(), filters:state.result.filtersUsed, currencyIconBySlug:new Map(), league:"Standard",
    }));
  }
  const single = page([123]);
  assert.match(single, /Need similar items from at least 3 sellers/);
  assert.doesNotMatch(single, /poe-estimate-price/);
  const full = page([110, 120, 130, 140, 150]);
  assert.match(full, /5 \/ 43/);
  assert.match(full, /pathofexile\.com\/trade2/);
  assert.match(full, /5 sellers · .*Moderate confidence/);
  assert.match(full, /poe-estimate-price.*<i>divine<\/i>/);
  assert.doesNotMatch(full, /aria-label="Refresh trade results"[^>]*disabled/);
  state.rateLimitUntilMs = checkedAt + 1000;
  const limited = page([90, 85, 80]);
  assert.match(limited, /Estimated value · Previous/);
  assert.match(limited, /aria-label="Refresh trade results"[^>]*disabled/);
  assert.match(limited, /poe-estimate-price.*<i>exalt<\/i>/);
  state.rateLimitUntilMs = null;
  state.appraisal = { league:"Standard", sales:salesFor(pricedRing(), 27), rate:100, atMs:checkedAt };
  state.couldValue = scorer.scoreItemDev(pricedRing(), null);
  state.result = null;
  const beforeSearch = render(React.createElement(PriceCheckResults, {
    parsedItem:pricedRing(), filters:{}, currencyIconBySlug:new Map(), league:"Standard",
  }));
  for (const output of [beforeSearch, page([]), page([110, 120, 130, 140, 150])]) {
    assert.match(output, /5 past sales/);
    assert.match(output, /poe-estimate-price.*27.*<i>exalt<\/i>/);
    assert.match(output, /Breach Ring · Item level 82 · Modifiable/);
    assert.doesNotMatch(output, /Completed sale prices are unavailable/);
  }
  state.appraisal.league = "Other";
  assert.doesNotMatch(page([]), /5 past sales/);
  assert.match(page([]), /Item appraisal/);
  const base = parser.parseFullPoe2ClipboardText("Item Class: Rings\nRarity: Normal\nBreach Ring\n--------\nItem Level: 82");
  state.couldValue = scorer.scoreItemDev(base, null);
  for (const preset of ["crafting_base", "broad_10", "exact_match"]) {
    state.activePreset = preset;
    state.result = market([15,16,17].map((v, i) =>
      comparison(i, v, 0, { rarity:"Normal", itemJson:JSON.stringify(base.richMeta) })),
      { craftingBase:preset === "crafting_base", filtersUsed:{ mods:[], matchBaseType:true } });
    const html = render(React.createElement(PriceCheckResults, {
      parsedItem:base, filters:state.result.filtersUsed, currencyIconBySlug:new Map(), league:"Standard",
    }));
    assert.match(html, /Base estimate/);
    assert.match(html, /3 sellers/);
  }
});

test("Modifiable summarizes all four exclusions and exports the individual Trade filters", () => {
  const item = parser.parseFullPoe2ClipboardText("Item Class: Helmets\nRarity: Normal\nBrigand Mask\n--------\nItem Level: 41");
  const filters = { ...price.buildDevSuggestedFilters(item), corrupted:"no", twiceCorrupted:"no", mirrored:"no", sanctified:"no" };
  const capabilities = { supportedMiscFilters:["corrupted","twice_corrupted","mirrored","sanctified"] };
  const summary = f => tooltip(item, f).match(/<summary>(.*?)<\/summary>/)[1];
  assert.match(summary(filters), / · Modifiable/);
  assert.doesNotMatch(summary(filters), /Corrupted|Mirrored|Sanctified/);
  for (const key of ["corrupted", "twiceCorrupted", "mirrored", "sanctified"]) {
    assert.doesNotMatch(summary({ ...filters, [key]:"any" }), /Modifiable/);
  }
  for (const exporting of [false, true]) {
    const payload = JSON.parse(price.buildPriceCheckTradeJson(item, filters, exporting, "en", capabilities));
    assert.deepEqual(payload.query.filters.misc_filters.filters, {
      corrupted:{ option:"false" }, twice_corrupted:{ option:"false" },
      mirrored:{ option:"false" }, sanctified:{ option:"false" },
    });
  }
});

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
  Object.assign(item.mods[1], { affixKind:"Prefix", tier:1, modLevel:75, rollPercentile:75 });
  Object.assign(item.mods[2], { affixKind:"Prefix", tier:3, modLevel:60, rollPercentile:40 });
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
  assert.match(affixes, /75%.*40%.*value="131".*P1.*Lv 75.*P3.*Lv 60/);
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

test("modifier hover pairs each tier with its own level and keeps unknown levels unchanged", () => {
  const prefix = { group:"explicit", text:"104% increased Armour", affixKind:"Prefix", tier:1, modLevel:75 };
  const second = { ...prefix, text:"89% increased Armour", tier:3, modLevel:60 };
  const combined = { mergedTierLabel:"P1 + P3" };
  let anchor;
  const line = modifiers => filterLine.TooltipFilterLine({
    label:"193% increased Armour", modifiers, hover:{ combined }, onHover:next => { anchor = next; },
  });
  const event = { currentTarget:{ querySelector:() => null, getBoundingClientRect:() => ({}) } };
  const both = line([prefix, second]);
  both.props.onMouseEnter(event);
  assert.equal(anchor.mergedLevels, "Lv 75 + Lv 60");
  both.props.onMouseLeave();
  assert.equal(anchor, null);
  assert.equal(combined.mergedTierLabel, "P1 + P3");
  for (const modLevel of [null, undefined, 0, NaN]) {
    const partial = line([prefix, { ...second, modLevel }]);
    partial.props.onMouseEnter(event);
    assert.equal(anchor.mergedLevels, "Lv 75 + P3");
    assert.equal((render(partial).match(/class="poe-affix-level"/g) ?? []).length, 1);
  }
});

test("Vaal and Sanctified roll quality survives matching and renders above 100% on the item and hover card", () => {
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
      const protectedRoll = item.corrupted || item.twiceCorrupted || item.vaalUnique;
      const suggested = price.buildDevSuggestedFilters(item, 0.2);
      const floor = protectedRoll ? mod.primaryValue : Math.floor(mod.primaryValue * 0.8);
      assert.equal(suggested.mods[0].min, floor, clipboard);
      const filters = scorer.applyCouldValueToFiltersTs(item, scorer.scoreItemDev(item, null, 0.2), suggested, 0.2);
      assert.equal(filters.mods[0].min, floor, clipboard);
      if (protectedRoll) assert.equal(filters.mods[0].enabled, true, clipboard);
      const html = tooltip(item, { mods:[] });
      assert.ok(html.includes('class="poe-roll-tag" style="color:#C17BE9">' + percent + '%</span>'));
      const anchor = { mod, rect:{ left:350, right:600, top:200 } };
      const card = render(React.createElement(ModHoverCard, { anchor }));
      if (clipboard.includes("(Level: 66)")) {
        assert.match(html, /class="poe-affix-tier">S2<.*class="poe-affix-level">Lv 66</);
        assert.match(card, />Mod Level 66</);
        assert.doesNotMatch(card, />Mod Level 82</);
      }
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

test("Broad searches an overrolled resistance directly and relaxes ordinary perfect rolls", () => {
  const item = parser.parseFullPoe2ClipboardText("Item Class: Rings\nRarity: Rare\nStorm Band\nBreach Ring\n--------\nItem Level: 82\n--------\n+42(35-40)% to Fire Resistance\n+40(35-40)% to Cold Resistance\n--------\nCorrupted");
  price.annotateDevMods(item, price.compileDevStatsIndex({ result:[{ id:"explicit", entries:[
    { id:"explicit.stat_3372524247", text:"+#% to Fire Resistance" },
    { id:"explicit.stat_4220027924", text:"+#% to Cold Resistance" },
  ] }] }), "en");
  const filters = scorer.applyCouldValueToFiltersTs(item, scorer.scoreItemDev(item, null), price.buildDevSuggestedFilters(item, 0.1), 0.1);
  assert.equal(filters.mods[0].enabled, true);
  assert.equal(filters.mods[1].enabled, true);
  assert.deepEqual(filters.mods.map(m => m.min), [42, 36]);
  assert.ok(filters.combinedMods.some(c => c.memberModIndices.includes(0)));
  assert.ok(!filters.combinedMods.some(c => c.enabled && c.memberModIndices.includes(0)));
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

test("v1.2.1 fallback counts, update surfaces, unchanged v11 schema and dedicated size keys", () => {
  for (const path of ["UpdateModal", "TopBar"]) assert.doesNotMatch(read("src/components/layout/"+path+".tsx"), /\b(?:Star|Sparkles)\b/);
  const settings = read("src/screens/SettingsScreen.tsx");
  assert.doesNotMatch(settings.slice(settings.indexOf("ExileVault II Updates") - 200), /<(?:Star|Sparkles)\b/);
  assert.match(settings, />v1\.2\.1</);
  assert.equal(read("src/lib/updater.ts").match(/1\.2\.1/g).length,3);
  assert.equal(read("vite.config.ts").match(/1\.2\.1/g).length,2);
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

test("tablet, relic, singular-article counts, polarity and tooltip selectability stay in TS/Rust parity", () => {
  const catalog = {
    result: [
      {
        id: "implicit",
        entries: [
          { id: "implicit.stat_3166002380", text: "Adds Ritual Altars to a Map\n# uses remaining" },
          { id: "implicit.stat_958696139", text: "Grants 1 additional Skill Slot" },
        ],
      },
      {
        id: "explicit",
        entries: [
          { id: "explicit.stat_2306002879", text: "#% increased Rarity of Items found in Map" },
          { id: "explicit.stat_231864447", text: "Area contains an additional Rare Chest" },
          { id: "explicit.stat_231864447", text: "Map contains an additional Rare Chest" },
          { id: "explicit.stat_120737942", text: "Ritual Altars in Area allow rerolling Favours an additional time" },
          { id: "explicit.stat_120737942", text: "Ritual Altars in Map allow rerolling Favours an additional time" },
          { id: "explicit.stat_2282052746", text: "Rerolling Favours at Ritual Altars in Map costs #% increased Tribute" },
          { id: "explicit.stat_1070816711", text: "Area contains an additional Abyss" },
          { id: "explicit.stat_3240183538", text: "Map contains # additional Strongboxes" },
          { id: "explicit.stat_4066941283", text: "Delirium Fog in Area dissipates #% faster" },
          { id: "explicit.stat_3868118796", text: "Attacks Chain an additional time" },
          { id: "explicit.stat_1967051901", text: "Loads an additional bolt" },
          { id: "explicit.stat_664024640", text: "You can Socket an additional copy of each Lineage Support Gem, in different Skills" },
          { id: "explicit.stat_280890192", text: "Grants a Frenzy Charge on use" },
          { id: "explicit.stat_3885405204", text: "Bow Attacks fire # additional Arrows" },
          { id: "explicit.stat_358129101", text: "Map contains # additional Azmeri Spirit" },
          { id: "explicit.stat_775597083", text: "Map contains an additional Azmeri Spirit" },
          { id: "explicit.stat_2250533757", text: "#% increased Movement Speed" },
          { id: "explicit.stat_1468737867", text: "Map contains an additional Shrine" },
          { id: "explicit.stat_3042527515", text: "Map contains an additional Shrine" },
          { id: "explicit.stat_2852112245", text: "Expeditions contain 1 Vaal Relic in Map" },
          { id: "explicit.stat_181823691", text: "Expeditions contain 1 buried Strongbox in Map" },
          { id: "explicit.stat_1109460697", text: "Expeditions contain 1 Additional Verisium Sentry in Map" },
          { id: "explicit.stat_1183698646", text: "Expeditions contain 1 Additional Boss encased in ice in Map" },
          { id: "explicit.stat_2323782229", text: "Slaying Rare Monsters in Area pauses the Delirium Mirror Timer for 1 second" },
          { id: "explicit.stat_3987691524", text: "Inherent Rage loss starts 1 second later" },
        ],
      },
      {
        id: "desecrated",
        entries: [
          { id: "desecrated.stat_3868118796", text: "Attacks Chain an additional time" },
          { id: "desecrated.stat_3987691524", text: "Inherent Rage loss starts 1 second later" },
        ],
      },
      {
        id: "sanctum",
        entries: [
          { id: "sanctum.stat_408585189", text: "Rare Monsters take #% increased Damage" },
          { id: "sanctum.stat_2492340460", text: "Restore # Honour on venerating a Maraketh Shrine" },
          { id: "sanctum.stat_1416455556", text: "#% increased Movement Speed" },
          { id: "sanctum.stat_386901949", text: "An additional Room is revealed on the Trial Map" },
          { id: "sanctum.stat_290775436", text: "The Merchant has an additional Choice" },
          { id: "sanctum.stat_2878762585", text: "#% chance to Avoid Resolve loss from Enemy Hits" },
          { id: "sanctum.stat_4191312223", text: "Maximum Honour is 1" },
        ],
      },
    ],
  };
  const idx = price.compileDevStatsIndex(catalog);
  const revIdx = price.compileDevStatsIndex({
    result: [...catalog.result].reverse().map(g => ({ ...g, entries: [...g.entries].reverse() })),
  });

  // 1. Exact Ritual Tablet + rendered tooltip toggles and inline roll inputs
  const ritualTablet = parser.parseFullPoe2ClipboardText([
    "Item Class: Tablet", "Rarity: Rare", "Planar Directive", "Ritual Tablet",
    "--------", "Item Level: 80",
    "--------", "{ Implicit Modifier }", "Adds Ritual Altars to a Map", "10 uses remaining",
    "--------",
    '{ Prefix Modifier "Collector\'s" (Tier: 1) }', "10(8-12)% increased Rarity of Items found in Map",
    '{ Prefix Modifier "Treasurer\'s" (Tier: 1) }', "Map contains 3(2-3) additional Rare Chests",
    '{ Suffix Modifier "of Prayers" (Tier: 1) }', "Ritual Altars in Map allow rerolling Favours 3(1-3) additional times",
    '{ Suffix Modifier "of the Dogma" (Tier: 1) }', "Rerolling Favours at Ritual Altars in Map costs 22(30-20)% reduced Tribute",
    "--------", "Can be used in a personal Map Device to add modifiers to a Map.",
    "--------", "Note: ~b/o 19 divine",
  ].join("\n"));
  price.annotateDevMods(ritualTablet, idx);
  assert.equal(ritualTablet.tradeCategory, "map.tablet");
  assert.equal(ritualTablet.mods.length, 5);
  assert.ok(ritualTablet.mods.every(m => m.statId && m.valueCapability === "numeric"));
  const chests = ritualTablet.mods.find(m => m.text === "Map contains 3 additional Rare Chests");
  const rerolls = ritualTablet.mods.find(m => m.text === "Ritual Altars in Map allow rerolling Favours 3 additional times");
  assert.equal(chests.statId, "explicit.stat_231864447");
  assert.equal(rerolls.statId, "explicit.stat_120737942");
  assert.deepEqual(rerolls.rollTarget, { kind: "single", firstToken: 0, lastToken: 0 });
  const tabletFilters = price.buildDevSuggestedFilters(ritualTablet, 0.1);
  tabletFilters.mods.forEach(f => { f.enabled = true; });
  const tabletHtml = tooltip(ritualTablet, tabletFilters);
  assert.equal((tabletHtml.match(/class="poe-filter-toggle"/g) ?? []).length, 5);
  assert.ok(tabletHtml.includes('aria-label="Ritual Altars in Map allow rerolling Favours 3 additional times"'));
  assert.ok(tabletHtml.includes('aria-label="Map contains 3 additional Rare Chests"'));
  assert.equal((tabletHtml.match(/<input /g) ?? []).length, 5);

  // 2. Exact Tapestry Relic + instruction separation + rendered tooltip toggles
  const relic = parser.parseFullPoe2ClipboardText([
    "Item Class: Relics", "Rarity: Magic", "Transgressor's Tapestry Relic of Refreshment",
    "--------", "Item Level: 22",
    "--------",
    '{ Prefix Modifier "Transgressor\'s" (Tier: 3) }', "Rare Monsters take 12(11-15)% increased Damage",
    '{ Suffix Modifier "of Refreshment" (Tier: 5) }', "Restore 29(25-35) Honour on venerating a Maraketh Shrine",
    "--------", "Place this item on the Relic Altar at the start of the Trial of the Sekhemas",
  ].join("\n"));
  price.annotateDevMods(relic, idx);
  assert.equal(relic.tradeCategory, "sanctum.relic");
  assert.equal(price.isEquipmentItemTs(relic), true);
  assert.deepEqual(relic.richMeta.tooltipState.instructions, [
    "Place this item on the Relic Altar at the start of the Trial of the Sekhemas",
  ]);
  assert.equal(relic.mods.length, 2);
  assert.equal(relic.mods[0].statId, "sanctum.stat_408585189");
  assert.equal(relic.mods[1].statId, "sanctum.stat_2492340460");
  assert.equal(relic.mods[1].primaryValue, 29);
  const relicFilters = price.buildDevSuggestedFilters(relic, 0.1);
  const relicHtml = tooltip(relic, relicFilters);
  assert.equal((relicHtml.match(/class="poe-filter-toggle"/g) ?? []).length, 2);
  assert.ok(relicHtml.includes('aria-label="Restore 29 Honour on venerating a Maraketh Shrine"'));

  // 3. Cross-item parity + order-independence matrix
  const matrix = [
    ["6% increased Movement Speed", "explicit", "sanctum.relic", "sanctum.stat_1416455556", 6, false, true],
    ["2 additional Rooms are revealed on the Trial Map", "explicit", "sanctum.relic", "sanctum.stat_386901949", 2, false, true],
    ["The Merchant has 2 additional Choices", "explicit", "sanctum.relic", "sanctum.stat_290775436", 2, false, true],
    ["8% chance to Avoid Honour loss from Enemy Hits", "explicit", "sanctum.relic", "sanctum.stat_2878762585", 8, false, true],
    ["Delirium Fog in Map dissipates 25% slower", "explicit", "map.tablet", "explicit.stat_4066941283", -25, true, true],
    ["Map contains 2 additional Abysses", "explicit", "map.tablet", "explicit.stat_1070816711", 2, false, true],
    ["Map contains an additional Strongbox", "explicit", "map.tablet", "explicit.stat_3240183538", 1, false, false],
    ["Map contains 2 additional Azmeri Spirits", "explicit", "map.tablet", "explicit.stat_358129101", 2, false, true],
    ["Bow Attacks fire an additional Arrow", "explicit", "weapon.bow", "explicit.stat_3885405204", 1, false, false],
    ["Loads 2 additional bolts", "explicit", "weapon.crossbow", "explicit.stat_1967051901", 2, false, true],
    ["You can Socket 2 additional copies of each Lineage Support Gem, in different Skills", "explicit", "armour.chest", "explicit.stat_664024640", 2, false, true],
    ["Grants 2 Frenzy Charges on use", "explicit", "flask.charm", "explicit.stat_280890192", 2, false, true],
    ["Expeditions contain 2 Vaal Relics in Map", "explicit", "map.tablet", "explicit.stat_2852112245", 2, false, true],
    ["Expeditions contain 2 buried Strongboxes in Map", "explicit", "map.tablet", "explicit.stat_181823691", 2, false, true],
    ["Expeditions contain 2 Additional Verisium Sentries in Map", "explicit", "map.tablet", "explicit.stat_1109460697", 2, false, true],
    ["Expeditions contain 2 Additional Bosses encased in ice in Map", "explicit", "map.tablet", "explicit.stat_1183698646", 2, false, true],
    ["Slaying Rare Monsters in Map pauses the Delirium Mirror Timer for 2 seconds", "explicit", "map.tablet", "explicit.stat_2323782229", 2, false, true],
    ["Inherent Rage loss starts 2 seconds later", "explicit", "weapon.axe", "explicit.stat_3987691524", 2, false, true],
    ["Grants 2 additional Skill Slots", "implicit", "accessory.ring", "implicit.stat_958696139", 2, false, true],
  ];
  for (const [text, grp, tc, expId, expVal, expNeg, hasRt] of matrix) {
    const fwd = price.matchDevStatDetailed(idx, text, grp, tc);
    const rev = price.matchDevStatDetailed(revIdx, text, grp, tc);
    assert.equal(fwd.kind, "matched", text);
    assert.equal(rev.kind, "matched", "rev " + text);
    assert.equal(fwd.match.statId, expId, text);
    assert.equal(rev.match.statId, expId, "rev " + text);
    assert.equal(fwd.match.valueCapability, "numeric", text);
    assert.equal(fwd.match.primaryValue, expVal, text);
    assert.equal(fwd.match.negated, expNeg, text);
    assert.equal(Boolean(fwd.match.rollTarget), hasRt, text);
  }

  const desec = price.matchDevStatDetailed(idx, "Attacks Chain 2 additional times", "desecrated", "weapon.bow");
  assert.equal(desec.kind, "matched");
  assert.equal(desec.match.statId, "desecrated.stat_3868118796");
  assert.equal(desec.match.explicitStatId, "explicit.stat_3868118796");
  assert.equal(desec.match.valueCapability, "numeric");

  const desecRage = price.matchDevStatDetailed(idx, "Inherent Rage loss starts 2 seconds later", "desecrated", "weapon.axe");
  assert.equal(desecRage.kind, "matched");
  assert.equal(desecRage.match.statId, "desecrated.stat_3987691524");
  assert.equal(desecRage.match.explicitStatId, "explicit.stat_3987691524");
  assert.equal(desecRage.match.valueCapability, "numeric");

  const nonCountable = price.matchDevStatDetailed(idx, "Maximum Honour is 2", "explicit", "sanctum.relic");
  assert.equal(nonCountable.kind, "unmatched");

  const ambig = price.matchDevStatDetailed(idx, "Map contains 2 additional Shrines", "explicit", "map.tablet");
  assert.equal(ambig.kind, "ambiguous");
  assert.equal(ambig.alternatives.length, 2);
  assert.ok(ambig.alternatives.every(a => a.valueCapability === "numeric" && a.rollTarget?.firstToken === 0));
});
