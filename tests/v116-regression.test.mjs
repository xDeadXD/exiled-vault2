import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import ts from "typescript";
import * as zustand from "zustand";

// Shared JSON fixtures (identical source of truth as Rust `src-tauri/tests/v116_regression.rs`)
const readJson = (rel) =>
  JSON.parse(readFileSync(new URL(rel, import.meta.url), "utf8"));

const localesManifest = readJson("../data/poe2_client_locales.json");
const uniqueIconManifest = readJson("../data/unique_icon_urls_poe2.json");
const waystoneCatalog = readJson("../data/waystone_mods_poe2.json");
const waystoneExamples = readJson("../data/waystone_examples_poe2.json");
const campaignData = readJson("../data/campaign_poe2.json");
const tradeStatFamiliesManifest = readJson("../data/trade_stat_families.json");

const v116Stats = readJson("../src-tauri/tests/fixtures/v116/stats.json");
const v116Items = readJson("../src-tauri/tests/fixtures/v116/items.json");
const v116Filters = readJson("../src-tauri/tests/fixtures/v116/filters.json");
const v116Clipboard = readJson("../src-tauri/tests/fixtures/v116/clipboard.json");
const v116Icons = readJson("../src-tauri/tests/fixtures/v116/icons.json");
const v116ClientLog = readJson("../src-tauri/tests/fixtures/v116/client_log.json");
const v116Locales = readJson("../src-tauri/tests/fixtures/v116/locales.json");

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

// In-memory localStorage mock for slice5 browser log import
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

const clipboardLocales = loadTs("lib/clipboardLocales", {
  "../../data/poe2_client_locales.json": { default: localesManifest },
});
const clientLogLocales = loadTs("lib/clientLogLocales", {
  "../../data/poe2_client_locales.json": { default: localesManifest },
});
const clipboardParser = loadTs("lib/clipboardParser", {
  "@/lib/clipboardLocales": clipboardLocales,
});
const waystoneRegex = loadTs("lib/waystoneRegex");
const slice6 = loadTs("lib/slice6", {
  "../../data/waystone_mods_poe2.json": { default: waystoneCatalog },
  "../../data/waystone_examples_poe2.json": { default: waystoneExamples },
  "../../data/cheatsheets_poe2.json": { default: { categories: [] } },
  "@/lib/waystoneRegex": waystoneRegex,
  "@/lib/waystoneWorkerClient": {
    createWaystoneTestWorker: () => {
      throw new Error("Worker unavailable in Node test");
    },
  },
  "@/lib/tauri": { isTauriRuntime: () => false },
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

const appSettingsState = {
  settings: {
    league: "Conquerors of Wraeclast",
    gameLanguage: "auto",
    developerMode: false,
  },
};

const priceCheck = loadTs("lib/priceCheck", {
  "../../data/unique_icon_urls_poe2.json": { default: uniqueIconManifest },
  "@/lib/assets": assetsLib,
  "@/lib/clipboardLocales": clipboardLocales,
  "@/lib/clipboardParser": clipboardParser,
  "@/lib/modScorer": modScorer,
  "@/lib/slice6": slice6,
  "@/lib/tauri": { isTauriRuntime: () => false },
  "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
  "@/lib/tradeStatFamilies": tradeStatFamilies,
  "@/store/useAppStore": { useAppStore: { getState: () => appSettingsState } },
  "@/store/useEconomyStore": {
    categoryCacheKey: (l, c) => `${l}::${c}`,
    useEconomyStore: { getState: () => ({ categories: {}, loadCategory: async () => {} }) },
  },
});

const mappingIdentity = loadTs("lib/mappingIdentity");
const slice5 = loadTs("lib/slice5", {
  "../../data/campaign_poe2.json": { default: campaignData },
  "@/lib/clientLogLocales": clientLogLocales,
  "@/lib/mappingIdentity": mappingIdentity,
  "@/lib/priceCheck": priceCheck,
  "@/lib/tauri": { isTauriRuntime: () => false },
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

// Helper: install mocked fetch for dev static cache (returns v116 fixtures cleanly with 0 network!)
async function withMockedStaticFetch(fn) {
  const origFetch = globalThis.fetch;
  globalThis.fetch = async (url) => {
    const u = String(url);
    if (u.includes("/stats")) {
      return new Response(JSON.stringify(v116Stats), { status: 200 });
    }
    if (u.includes("/items")) {
      return new Response(JSON.stringify(v116Items), { status: 200 });
    }
    if (u.includes("/filters")) {
      if (u.includes("locale=de")) {
        return new Response(
          JSON.stringify(v116Filters).replace("Monster Effectiveness", "Monster-Schlagkraft"),
          { status: 200 },
        );
      }
      return new Response(JSON.stringify(v116Filters), { status: 200 });
    }
    throw new Error(`Unexpected network fetch during offline test: ${u}`);
  };
  try {
    return await fn();
  } finally {
    globalThis.fetch = origFetch;
  }
}

function assertApprox(actual, expected, msg) {
  if (expected === null || expected === undefined) {
    assert.equal(actual ?? null, null, msg);
  } else {
    assert.ok(
      typeof actual === "number" && Math.abs(actual - expected) < 1e-4,
      `${msg}: expected ${expected}, got ${actual}`,
    );
  }
}

// ===========================================================================
// P1 · Waystones (TS parity with Rust)
// ===========================================================================

test("P1 waystones_ten_domains_and_properties (TS replay 56/56 + 7-property vectors)", async () => {
  await withMockedStaticFetch(async () => {
    await priceCheck.syncTradeStaticData(true, "en");
    let totalInstances = 0;

    for (const ws of v116Clipboard.waystones) {
      for (const mode of ["plain", "advanced"]) {
        const res = await priceCheck.parsePriceCheckItem("Conquerors of Wraeclast", ws[mode]);
        const item = res.parsedItem;
        assert.equal(item.tradeCategory, "map.waystone", `${ws.id}/${mode}: category`);
        assert.equal(item.corrupted, ws.corrupted, `${ws.id}/${mode}: corrupted`);
        assert.ok(item.waystoneStats, `${ws.id}/${mode}: waystoneStats must be non-null`);
        assert.equal(item.waystoneStats.tier, ws.tier, `${ws.id}/${mode}: tier`);
        assert.equal(item.waystoneStats.monsterLevel, ws.properties.monsterLevel, `${ws.id}/${mode}: monsterLevel`);
        assert.equal(item.waystoneStats.revives, ws.properties.revives, `${ws.id}/${mode}: revives`);
        assertApprox(item.waystoneStats.itemRarity, ws.properties.itemRarity, `${ws.id}/${mode}: IIR`);
        assertApprox(item.waystoneStats.packSize, ws.properties.packSize, `${ws.id}/${mode}: packSize`);
        assertApprox(item.waystoneStats.monsterRarity, ws.properties.monsterRarity, `${ws.id}/${mode}: monsterRarity`);
        assertApprox(
          item.waystoneStats.monsterEffectiveness,
          ws.properties.monsterEffectiveness,
          `${ws.id}/${mode}: monsterEffectiveness`,
        );
        assertApprox(
          item.waystoneStats.waystoneDropChance,
          ws.properties.waystoneDropChance,
          `${ws.id}/${mode}: dropChance`,
        );

        assert.equal(
          item.mods.length,
          ws.expectedMods.length,
          `${ws.id}/${mode}: expected ${ws.expectedMods.length} mods, got ${item.mods.length}`,
        );
        ws.expectedMods.forEach((exp, i) => {
          const m = item.mods[i];
          assert.equal(m.statId, exp.statId, `${ws.id}/${mode}[${i}] (${m.text})`);
          assertApprox(m.primaryValue, exp.value, `${ws.id}/${mode}[${i}] value`);
          if (exp.negated !== undefined) {
            assert.equal(m.negated, exp.negated, `${ws.id}/${mode}[${i}] negated`);
          }
          if (mode === "plain") totalInstances++;
        });
      }
    }
    assert.equal(totalInstances, 56);
  });
});

test("P1 map_filter_snapshot_round_trip & trade_url_and_regex_parity (TS exact 7-field JSON)", async () => {
  await withMockedStaticFetch(async () => {
    const stained = v116Clipboard.waystones.find((w) => w.id === "14fff1ce");
    const quick = await priceCheck.parsePriceCheckItem("Conquerors of Wraeclast", stained.plain);

    const exactFilters = {
      ...quick.suggestedFilters,
      minWaystoneTier: 16,
      maxWaystoneTier: 16,
      minWaystoneRevives: 0,
      maxWaystoneRevives: 0,
      minWaystoneIir: 13,
      maxWaystoneIir: 13,
      minWaystonePackSize: 21,
      maxWaystonePackSize: 21,
      minWaystoneMonsterRarity: 23,
      maxWaystoneMonsterRarity: 23,
      minWaystoneMonsterEffectiveness: 16,
      maxWaystoneMonsterEffectiveness: 16,
      minWaystoneDropChance: 90,
      maxWaystoneDropChance: 90,
    };

    const tradeJson = priceCheck.buildPriceCheckTradeJson(quick.parsedItem, exactFilters);
    const parsedJson = JSON.parse(tradeJson);
    assert.deepEqual(parsedJson.query.filters.map_filters.filters, {
      map_tier: { min: 16, max: 16 },
      map_revives: { min: 0, max: 0 },
      map_iir: { min: 13, max: 13 },
      map_packsize: { min: 21, max: 21 },
      map_rare_monsters: { min: 23, max: 23 },
      map_magic_monsters: { min: 16, max: 16 },
      map_bonus: { min: 90, max: 90 },
    });
    assert.equal(parsedJson.query.name, undefined);

    // Safe trade site URL embeds full ?q= and enforces locale origin
    const url = priceCheck.buildSafeTradeSiteUrlForLocale(
      "Conquerors of Wraeclast",
      "https://www.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast",
      tradeJson,
      "en",
    );
    const qParam = new URL(url).searchParams.get("q");
    assert.deepEqual(JSON.parse(qParam), parsedJson);

    // TS Waystone stash regex disambiguates Item Rarity vs Monster Rarity & Pack Size vs Magic Pack Size
    const compiled = slice6.compileWaystoneRegexLocal(
      waystoneCatalog,
      {
        avoidModIds: ["monster_evasive", "monster_armoured", "less_cooldown_recovery"],
        wantModIds: [],
        minIir: 30,
        minPackSize: 15,
        minWaystoneChance: 80,
        customExclude: "",
        customInclude: "",
      },
      "en",
    );
    assert.equal(compiled.exceedsLimit, false);
    assert.ok(compiled.charCount <= 250);
    const iirClause = compiled.numericClauses.find((c) => c.includes("item rarity"));
    const iirRe = new RegExp(iirClause.replace(/^"|"$/g, ""), "i");
    assert.equal(iirRe.test("Item Rarity: +35%"), true);
    assert.equal(iirRe.test("Monster Rarity: +99%"), false);

    // Warning emitted for non-English game language
    const deCompiled = slice6.compileWaystoneRegexLocal(
      waystoneCatalog,
      {
        avoidModIds: ["monster_evasive"],
        wantModIds: [],
        minIir: null,
        minPackSize: null,
        minWaystoneChance: null,
        customExclude: "",
        customInclude: "",
      },
      "de",
    );
    assert.ok(deCompiled.warning, "Non-English locale should warn on English stash regex");
  });
});

// ===========================================================================
// P2 · Unique Corpus & Reminder Safety (TS 62/62 + 39 lore lines)
// ===========================================================================

test("P2 unique_listing_truth & template_slots_and_options (TS 62/62 + 39 lore lines)", async () => {
  await withMockedStaticFetch(async () => {
    await priceCheck.syncTradeStaticData(false, "en");
    let matchedMods = 0;
    let totalLore = 0;

    for (const u of v116Clipboard.uniques) {
      const res = await priceCheck.parsePriceCheckItem("Conquerors of Wraeclast", u.clipboard);
      const item = res.parsedItem;
      assert.equal(item.rarity, "Unique", u.name);
      assert.equal(item.corrupted, u.corrupted, u.name);
      assert.deepEqual(item.flavourText, u.flavourLines, `${u.name} flavourText`);
      totalLore += item.flavourText.length;

      const domainMods = item.mods.filter((m) => m.statId !== "skill.purity_of_fire");
      assert.equal(
        domainMods.length,
        u.expectedMods.length,
        `${u.name}: expected ${u.expectedMods.length} mods, got ${domainMods.length}`,
      );
      u.expectedMods.forEach((exp, i) => {
        const m = domainMods[i];
        assert.equal(m.statId, exp.statId, `${u.name}[${i}] (${m.text})`);
        assert.equal(m.group, exp.group, `${u.name}[${i}] group`);
        assertApprox(m.primaryValue, exp.value, `${u.name}[${i}] value`);
        if (exp.negated !== undefined) {
          assert.equal(m.negated, exp.negated, `${u.name}[${i}] negated`);
        }
        matchedMods++;
      });

      if (u.grantedSkillId) {
        const sm = item.mods.find((m) => m.statId === u.grantedSkillId);
        assert.ok(sm, `${u.name} missing ${u.grantedSkillId}`);
        assertApprox(sm.primaryValue, u.grantedSkillLevel, `${u.name} skill level`);
      }
      if (u.grantedSkillUnlevelled) {
        assert.ok(item.grantedSkills.some((s) => s.includes(u.grantedSkillUnlevelled)));
        assert.ok(!item.mods.some((m) => m.text.includes(u.grantedSkillUnlevelled)));
      }
    }

    assert.equal(matchedMods, 62);
    assert.equal(totalLore, 39);

    // Sidekick Megalomaniac `{ Enhancement }` + empty `()` + Unscalable Value
    const megaRes = await priceCheck.parsePriceCheckItem(
      "Conquerors of Wraeclast",
      "Item Class: Jewels\nRarity: Unique\nMegalomaniac\nDiamond\n--------\n{ Enhancement }\nAllocates Incendiary () — Unscalable Value\n{ Enhancement }\nAllocates Exposed to the Storm () — Unscalable Value",
    );
    assert.equal(megaRes.parsedItem.mods.length, 2);
    assert.equal(megaRes.parsedItem.mods[0].statId, "enchant.stat_2954116742|62310");
    assert.equal(megaRes.parsedItem.mods[1].statId, "enchant.stat_2954116742|40990");

    // Arbitrary trailing `()` WITHOUT `Unscalable Value` marker must NOT be blindly stripped
    const noMarkerRes = await priceCheck.parsePriceCheckItem(
      "Conquerors of Wraeclast",
      "Item Class: Jewels\nRarity: Unique\nMegalomaniac\nDiamond\n--------\n{ Enhancement }\nAllocates Exposed to the Storm ()",
    );
    assert.equal(noMarkerRes.parsedItem.mods[0].statId, null);
  });
});

// ===========================================================================
// P3 · Unique Icon Manifest, Grand Spectrum Pinning & Progressive Store Update
// ===========================================================================

test("P3 candidate_census_no_wrong_art & warm_is_progressive_and_lossless (TS)", () => {
  // Grand Spectrum color pins override bad upstream Scout Emerald-on-Ruby URL
  const badUrl = v116Icons.inconsistentUpstreamScoutRow.iconUrl;
  assert.equal(priceCheck.isInconsistentUpstreamIcon("grand spectrum", "ruby", badUrl), true);

  for (const [color, expectedUrl] of Object.entries(v116Icons.grandSpectrumPins)) {
    const pinned = priceCheck.pinnedVariantIconUrls("grand spectrum", color.toLowerCase());
    assert.deepEqual(pinned, [expectedUrl]);
  }

  // Every manifest URL must pass the strict HTTPS allowlist
  for (const entry of uniqueIconManifest.entries) {
    assert.ok(entry.urls.length > 0, `${entry.name} has URLs`);
    for (const u of entry.urls) {
      assert.equal(assetsLib.isAllowedAssetUrl(u), true, `Manifest URL must pass allowlist: ${u}`);
    }
  }
  assert.equal(assetsLib.isAllowedAssetUrl("http://web.poecdn.com/a.png"), false);
  assert.equal(assetsLib.isAllowedAssetUrl("https://evil.example/a.png"), false);

  // Store `applyCandidatesUpdate` merges icons without resetting selection, order, or applying stale revisions
  const { usePriceCheckStore } = loadTs("store/usePriceCheckStore", {
    "@/lib/clipboardLocales": clipboardLocales,
    "@/lib/clipboardParser": clipboardParser,
    "@/lib/tradePrefs": { loadSavedSaleMode: () => "available" },
    "@/lib/priceCheck": {
      parsePriceCheckItem: async () => ({
        requestId: "req-42",
        league: "Conquerors of Wraeclast",
        sourceLocale: "en",
        parsedItem: clipboardParser.parseFullPoe2ClipboardText(
          "Item Class: Jewels\nRarity: Unique\nDiamond\n--------\nUnidentified",
        ),
        suggestedFilters: { mods: [], combinedMods: [] },
        couldValue: { modScores: [], selectedProperties: [], selectedModIndices: [], combinedMods: [] },
        canUseWeightedSum: false,
        shouldAutoSearch: false,
        quickValuation: null,
        unidentifiedUniqueCandidates: [
          { name: "From Nothing", baseType: "Diamond", tradeCategory: "jewel", iconUrl: "", iconUrls: [] },
          { name: "Megalomaniac", baseType: "Diamond", tradeCategory: "jewel", iconUrl: "", iconUrls: [] },
        ],
      }),
      cancelPriceCheckSearch: async () => {},
      listPriceCheckHistory: async () => [],
      executePriceCheckSearch: async () => ({ listings: [] }),
    },
  });

  const store = usePriceCheckStore;
  return store
    .getState()
    .parseAndCheck("Conquerors of Wraeclast", "raw", false)
    .then(() => {
      // Wrong requestId ignored
      store.getState().applyCandidatesUpdate({
        requestId: "stale-req",
        league: "Conquerors of Wraeclast",
        sourceLocale: "en",
        revision: 1,
        candidates: [
          {
            name: "From Nothing",
            baseType: "Diamond",
            tradeCategory: "jewel",
            iconUrl: "https://web.poecdn.com/gen/image/wrong.png",
          },
        ],
      });
      assert.equal(store.getState().unidentifiedCandidates[0].iconUrl, "");

      // Matching requestId updates iconUrls in place preserving row order
      store.getState().applyCandidatesUpdate({
        requestId: "req-42",
        league: "Conquerors of Wraeclast",
        sourceLocale: "en",
        revision: 1,
        candidates: [
          {
            name: "Megalomaniac",
            baseType: "Diamond",
            tradeCategory: "jewel",
            iconUrl: "https://web.poecdn.com/gen/image/mega.png",
            iconUrls: ["https://web.poecdn.com/gen/image/mega.png"],
          },
          {
            name: "From Nothing",
            baseType: "Diamond",
            tradeCategory: "jewel",
            iconUrl: "https://web.poecdn.com/gen/image/fromnothing.png",
            iconUrls: ["https://web.poecdn.com/gen/image/fromnothing.png"],
          },
        ],
      });
      const updated = store.getState().unidentifiedCandidates;
      assert.equal(updated[0].name, "From Nothing", "Row order must stay strictly preserved");
      assert.equal(updated[0].iconUrl, "https://web.poecdn.com/gen/image/fromnothing.png");
      assert.equal(updated[1].iconUrl, "https://web.poecdn.com/gen/image/mega.png");
    });
});

// ===========================================================================
// P4 · Multi-Language Trade Whispers & Casual Chat Silence (TS Parity)
// ===========================================================================

test("P4 trade_locale_grid & casual_chat_stays_silent (TS parity with Rust)", () => {
  const parseLine = (line) => {
    const hdr = line
      .replace(/^\uFEFF/, "")
      .match(/^\d{4}\/\d{2}\/\d{2}\s+\d{2}:\d{2}:\d{2}\s+\d+\s+[0-9a-fA-F]+\s+\[(?:INFO|DEBUG|WARN|CRIT)\s+Client\s+\d+\]\s+(.*)$/);
    if (!hdr) return null;
    const dir = clientLogLocales.matchWhisperDirectionPrefix(hdr[1]);
    if (!dir) return null;
    return clientLogLocales.parseLocalizedTradeWhisper(dir.direction, dir.rest, dir.localeHints, []);
  };

  for (const locEntry of v116ClientLog.whisperGrid) {
    if (locEntry.status === "unavailable_evidence_deficit") continue;
    for (const c of locEntry.cases) {
      const parsed = parseLine(c.line);
      assert.ok(parsed, `${locEntry.locale}/${c.kind} failed to parse in TS`);
      assert.equal(parsed.direction, c.expected.direction);
      assert.equal(parsed.guild, c.expected.guild);
      assert.equal(parsed.playerName, c.expected.playerName);
      assert.equal(parsed.itemName, c.expected.itemName);
      assertApprox(parsed.priceAmount, c.expected.priceAmount, `${locEntry.locale}/${c.kind}`);
      assert.equal(parsed.priceCurrency, c.expected.priceCurrency);
      assert.equal(parsed.league, c.expected.league);
      assert.equal(parsed.stashTab, c.expected.stashTab);
      assert.equal(parsed.stashX, c.expected.stashX);
      assert.equal(parsed.stashY, c.expected.stashY);
    }
  }

  for (const c of v116ClientLog.crossLocaleWhispers) {
    const parsed = parseLine(c.line);
    assert.ok(parsed, `Cross-locale ${c.id} failed in TS`);
    assert.equal(parsed.direction, c.expected.direction);
    assert.equal(parsed.playerName, c.expected.playerName);
    assert.equal(parsed.itemName, c.expected.itemName);
    assertApprox(parsed.priceAmount, c.expected.priceAmount, c.id);
    assert.equal(parsed.priceCurrency, c.expected.priceCurrency);
  }

  for (const bad of v116ClientLog.casualChatRejections) {
    assert.equal(parseLine(bad), null, `Casual/malformed line must stay silent in TS: ${bad}`);
  }

  // Exact currency normalization never uses substring "ex"
  assert.equal(clientLogLocales.normalizeWhisperCurrency("Mystery Hex Token"), "Mystery Hex Token");
});

// ===========================================================================
// P5 · Shared Transition Reducer, Locale Detection & Unsupported Short-Circuit
// ===========================================================================

test("P5 generation_without_display & auto_headers_and_override (TS parity)", async () => {
  // 1. Feed identical sharedTransitionTrace to TS browser importer
  globalThis.localStorage.clear();
  const traceText = v116ClientLog.sharedTransitionTrace.join("\n");
  const summary = slice5.importClientLogTextInBrowser(traceText, "Conquerors of Wraeclast", []);
  // Same-seed MapRiverside return resumes cleanly -> 3 endgame map/pinnacle runs (77777, 88888, Boss)
  assert.equal(summary.mapRunsImported, 3, "TS importer must resume same-seed portal re-entry");
  const campState = await slice5.fetchCampaignState();
  assert.ok(
    campState.visitedZoneIds.includes("the-dreadnought"),
    "TS importer must code-first match G2_12 -> the-dreadnought even when [SCENE] is (null)",
  );

  // 2. All 12 clipboard header samples (full + rarityOnly) + unsupported short-circuit
  for (const sample of v116Locales.clipboardHeaderSamples) {
    for (const mode of ["full", "rarityOnly"]) {
      const det = clipboardLocales.detectClipboardLocale(sample[mode], "auto");
      assert.equal(det.kind, "resolved", `${sample.locale}/${mode}`);
      assert.equal(det.locale, sample.locale, `${sample.locale}/${mode}`);
    }
    const origin = clipboardLocales.globalTrade2SearchOriginForLocale(sample.locale);
    assert.equal(origin !== null, sample.searchSupported, `${sample.locale} searchSupported`);
  }

  // Unsupported Turkish item must short-circuit with zero network fetches and actionable message
  let fetchCalled = false;
  const origFetch = globalThis.fetch;
  globalThis.fetch = async () => {
    fetchCalled = true;
    throw new Error("Should never make network call for Turkish item");
  };
  try {
    const trSample = v116Locales.clipboardHeaderSamples.find((s) => s.locale === "tr").full;
    const res = await priceCheck.parsePriceCheckItem("Conquerors of Wraeclast", trSample);
    assert.equal(fetchCalled, false, "Unsupported locale must make 0 network calls");
    assert.equal(res.shouldAutoSearch, false);
    assert.equal(res.sourceLocale, "tr");
    assert.ok(res.localeWarning && res.localeWarning.includes("Turkish"));
  } finally {
    globalThis.fetch = origFetch;
  }
});

// ===========================================================================
// Step 3 · Headhunter Enchants, 15 Parser Losses, Ambiguity, 5-Line Join & Weighted Scoring
// ===========================================================================

test("Step 3 Headhunter stealing enchants, 15 parser losses, ambiguity, 5-line join & weighted scoring (TS parity)", () => {
  const synthStats = {
    result: [
      {
        id: "enchant",
        entries: [
          { id: "enchant.stat_1030618737", text: "When stealing #, instead gain a random Rare Monster Modifier for 20 seconds" },
          { id: "enchant.stat_507999380", text: "When stealing #, instead gain a random Runic Modifier for 20 seconds" },
          { id: "enchant.stat_4029996157", text: "When stealing #, instead become possessed by a random Azmerian Spirit for 20 seconds" },
          { id: "enchant.stat_1263439668", text: "When stealing #, instead gain a random Shrine buff for 20 seconds" },
          { id: "enchant.stat_3139889462", text: "When stealing #, instead gain a random Abyss Modifier for 20 seconds" },
          { id: "enchant.stat_2954116742|19183", text: "Allocates Strike True" },
          { id: "enchant.stat_2954116742|45177", text: "Allocates Strike True" },
        ],
      },
      {
        id: "explicit",
        entries: [
          { id: "explicit.stat_3299347043", text: "+# to maximum Life" },
          { id: "explicit.stat_4226189338", text: "When you Kill a Rare monster, you gain its Modifiers for 60 seconds" },
          { id: "explicit.stat_2437476305", text: "Left ring slot: Projectiles from Attacks have +1 Chain" },
          { id: "explicit.stat_3647242059", text: "Right ring slot: Projectiles from Attacks Fork" },
          { id: "explicit.stat_1555918911", text: "Left ring slot: Cannot be Ignited" },
          { id: "explicit.stat_2933024469", text: "Right ring slot: Cannot be Frozen" },
          { id: "explicit.stat_3108160764", text: "Consumes all charges when used to grant Bloodwell for # seconds" },
          { id: "explicit.stat_1350284505", text: "Hit Skills remove #% of Enemy's Life to deal #% more Damage" },
          { id: "explicit.stat_566086661", text: "#% to #% increased Critical Damage Bonus" },
          { id: "explicit.stat_2163764037", text: "#% - #% to Lightning Resistance" },
          { id: "explicit.stat_3076483222|64921", text: "Has 10 Vaal Orbs" },
          { id: "explicit.stat_five_line", text: "Line One +#\nLine Two\nLine Three\nLine Four\nLine Five" },
        ],
      },
      {
        id: "fractured",
        entries: [
          { id: "fractured.stat_3215540405", text: "Grants Skill: Level # Firebolt" },
          { id: "fractured.stat_309313137", text: "Grants Skill: Level # Malice" },
        ],
      },
      {
        id: "pseudo",
        entries: [{ id: "pseudo.pseudo_total_life", text: "+# total maximum Life" }],
      },
    ],
  };
  const revStats = {
    result: synthStats.result.map((g) => ({ ...g, entries: [...g.entries].reverse() })),
  };
  const idx = priceCheck.compileDevStatsIndex(synthStats);
  const revIdx = priceCheck.compileDevStatsIndex(revStats);

  // 1. All 5 Headhunter enchants + bracket normalization + presence-only payload
  const hhLine =
    "When stealing [MonsterColdResistance1|Cold Resistant], instead gain a random [Rarity|Rare] [MonsterModifiers|Monster Modifier] for 20 seconds (enchant)";
  const hhClip = `Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\n{ Corruption Enhancement }\n${hhLine}\n--------\nWhen you Kill a Rare monster, you gain its Modifiers for 60 seconds\n--------\nCorrupted`;
  const hhItem = clipboardParser.parseFullPoe2ClipboardText(hhClip, null, "en");
  priceCheck.annotateDevMods(hhItem, idx, "en");
  const hhMod = hhItem.mods.find((m) => m.statId === "enchant.stat_1030618737");
  assert.ok(hhMod, "Headhunter enchant must match in TS");
  assert.equal(hhMod.explicitStatId, null);
  assert.deepEqual(hhMod.values, []);
  assert.equal(hhMod.primaryValue, null);
  assert.equal(hhMod.valueCapability, "presenceOnly");
  assert.equal(hhMod.capturedText, "Cold Resistant");

  const filters = priceCheck.buildDevSuggestedFilters(hhItem);
  const hhFilter = filters.mods.find((f) => f.statId === "enchant.stat_1030618737");
  assert.equal(hhFilter.enabled, true);
  assert.equal(hhFilter.min, null);
  assert.equal(hhFilter.max, null);

  // Reject wrong duration / numeric / unbalanced bracket
  assert.equal(
    priceCheck.matchDevStatDetailed(idx, "When stealing 71, instead gain a random Shrine buff for 20 seconds", "enchant", "accessory.belt", false).kind,
    "unmatched",
  );
  assert.equal(
    priceCheck.matchDevStatDetailed(idx, "When stealing [Broken, instead gain a random Shrine buff for 20 seconds", "enchant", "accessory.belt", false).kind,
    "unmatched",
  );

  // 2. Parser losses: ring-slot clauses, Bloodwell, fractured Grants Skill
  const ringClip =
    "Item Class: Rings\nRarity: Unique\nThief's Torment\nGold Ring\n--------\nItem Level: 80\n--------\nLeft ring slot: Projectiles from Attacks have +1 Chain\nRight ring slot: Projectiles from Attacks Fork\nLeft ring slot: Cannot be Ignited\nRight ring slot: Cannot be Frozen";
  const ring = clipboardParser.parseFullPoe2ClipboardText(ringClip, null, "en");
  priceCheck.annotateDevMods(ring, idx, "en");
  assert.deepEqual(
    ring.mods.map((m) => m.statId),
    ["explicit.stat_2437476305", "explicit.stat_3647242059", "explicit.stat_1555918911", "explicit.stat_2933024469"],
  );

  const bloodwellClip =
    "Item Class: Life Flasks\nRarity: Unique\nBloodflask\nUltimate Life Flask\n--------\nConsumes 15 of 75 Charges on use\n--------\nItem Level: 80\n--------\nConsumes all charges when used to grant Bloodwell for 10 seconds";
  const flask = clipboardParser.parseFullPoe2ClipboardText(bloodwellClip, null, "en");
  priceCheck.annotateDevMods(flask, idx, "en");
  assert.ok(flask.mods.some((m) => m.statId === "explicit.stat_3108160764" && m.primaryValue === 10));

  const fracClip =
    "Item Class: Wands\nRarity: Rare\nTest Wand\nAttuned Wand\n--------\nItem Level: 82\n--------\nGrants Skill: Level 18 Firebolt (fractured)\nGrants Skill: Level 18 Malice (fractured)";
  const wand = clipboardParser.parseFullPoe2ClipboardText(fracClip, null, "en");
  priceCheck.annotateDevMods(wand, idx, "en");
  assert.deepEqual(
    wand.mods.map((m) => m.statId),
    ["fractured.stat_3215540405", "fractured.stat_309313137"],
  );

  // 3. Order-independent ambiguity + non-range "to deal" + 5-line join
  const a1 = priceCheck.matchDevStatDetailed(idx, "Allocates Strike True", "enchant", "", false);
  const a2 = priceCheck.matchDevStatDetailed(revIdx, "Allocates Strike True", "enchant", "", false);
  assert.equal(a1.kind, "ambiguous");
  assert.deepEqual(a1, a2);

  const nonRange = priceCheck.matchDevStatDetailed(idx, "Hit Skills remove 71% of Enemy's Life to deal 73% more Damage", "explicit", "", false);
  assert.equal(nonRange.kind, "matched");
  assert.equal(nonRange.match.primaryValue, null);

  const fiveClip =
    "Item Class: Belts\nRarity: Rare\nFive Line\nHeavy Belt\n--------\nItem Level: 80\n--------\nLine One +12\nLine Two\nLine Three\nLine Four\nLine Five\n+80 to maximum Life";
  const five = clipboardParser.parseFullPoe2ClipboardText(fiveClip, null, "en");
  priceCheck.annotateDevMods(five, idx, "en");
  assert.deepEqual(
    five.mods.map((m) => [m.statId, m.primaryValue]),
    [
      ["explicit.stat_five_line", 12],
      ["explicit.stat_3299347043", 80],
    ],
  );

  // 4. Weighted scoring: hole preservation + no 20/60 prose scraping
  const docLife = {
    status: "available",
    filters: {},
    stats: [{ type: "weight", disabled: false, filters: [{ id: "explicit.stat_3299347043", weight: 2, disabled: false }] }],
    sort: { price: "asc" },
  };
  const holeListing = {
    item: {
      explicitMods: ["", "+50 to maximum Life"],
      extended: { hashes: { explicit: [["explicit.stat_3299347043", [1]]] } },
    },
  };
  assert.equal(complexQuery.computeDevWeightedScore(holeListing, docLife, idx, false), 100);

  const docHh = {
    status: "available",
    filters: {},
    stats: [{ type: "weight", disabled: false, filters: [{ id: "enchant.stat_1030618737", weight: 1, disabled: false }] }],
    sort: { price: "asc" },
  };
  const hhListing = {
    item: {
      enchantMods: ["When stealing Cold Resistant, instead gain a random Rare Monster Modifier for 20 seconds"],
      extended: { hashes: { enchant: [["enchant.stat_1030618737", [0]]] } },
    },
  };
  assert.equal(complexQuery.computeDevWeightedScore(hhListing, docHh, idx, false), null);
});

// ===========================================================================
// Step 4 · Unified Stat Rows, Option Scalar Types, Local Envelope, Fractured Parity & URLs
// ===========================================================================

test("Step 4 unified stat rows, options, envelope, fractured parity & 1900-char URL rules (TS parity)", () => {
  // 1. Unified stat-row builder (presence-only omits value; numeric/string option 0 preserved)
  const presenceRow = {
    statId: "enchant.stat_1030618737",
    explicitStatId: null,
    useExplicitStat: false,
    enabled: true,
    min: 20,
    max: 60,
    valueCapability: "presenceOnly",
  };
  const builtPresence = priceCheck.buildPriceCheckStatFilterRowTs(presenceRow, true, false);
  assert.deepEqual(builtPresence, { id: "enchant.stat_1030618737", disabled: false });

  const optNumZero = {
    statId: "explicit.stat_opt_num",
    explicitStatId: null,
    useExplicitStat: false,
    enabled: true,
    min: null,
    max: null,
    option: 0,
    valueCapability: "optionOnly",
    statOptions: [{ id: 0, text: "Zero" }],
  };
  const builtOptNum = priceCheck.buildPriceCheckStatFilterRowTs(optNumZero, true, false);
  assert.deepEqual(builtOptNum, { id: "explicit.stat_opt_num", value: { option: 0 }, disabled: false });
  assert.equal(typeof builtOptNum.value.option, "number");

  const optStrZero = {
    statId: "explicit.stat_opt_str",
    explicitStatId: null,
    useExplicitStat: false,
    enabled: true,
    min: 0,
    max: 10,
    option: "0",
    valueCapability: "numericAndOption",
    statOptions: [{ id: "0", text: "Zero Str" }],
  };
  const builtOptStr = priceCheck.buildPriceCheckStatFilterRowTs(optStrZero, true, false);
  assert.deepEqual(builtOptStr, {
    id: "explicit.stat_opt_str",
    value: { min: 0, max: 10, option: "0" },
    disabled: false,
  });
  assert.equal(typeof builtOptStr.value.option, "string");

  // Validation blocks blank ambiguous enabled row, missing option, reversed bounds, unsupported map key
  assert.throws(() =>
    priceCheck.validatePriceCheckFiltersTs({
      ...priceCheck.buildDevSuggestedFilters(
        clipboardParser.parseFullPoe2ClipboardText("Rarity: Rare\nTest\nHeavy Belt", null, "en"),
      ),
      mods: [{ ...presenceRow, statId: "", enabled: true }],
    }),
  );
  assert.throws(() =>
    priceCheck.validatePriceCheckFiltersTs({
      ...priceCheck.buildDevSuggestedFilters(
        clipboardParser.parseFullPoe2ClipboardText("Rarity: Rare\nTest\nHeavy Belt", null, "en"),
      ),
      mods: [{ ...optNumZero, option: null, enabled: true }],
    }),
  );
  assert.throws(() =>
    priceCheck.validatePriceCheckFiltersTs(
      {
        ...priceCheck.buildDevSuggestedFilters(
          clipboardParser.parseFullPoe2ClipboardText("Rarity: Rare\nTest\nHeavy Belt", null, "en"),
        ),
        minWaystoneRevives: 0,
      },
      new Set(["map_tier"]),
    ),
  );

  // 2. Fractured misc_filters parity + POST == ?q= URL deep equality per supported locale
  const parsedRare = clipboardParser.parseFullPoe2ClipboardText(
    "Item Class: Belts\nRarity: Rare\nTest\nHeavy Belt\n--------\nItem Level: 82",
    null,
    "en",
  );
  const filters = {
    ...priceCheck.buildDevSuggestedFilters(parsedRare),
    fractured: "yes",
    minWaystoneRevives: 0,
    mods: [presenceRow],
  };
  const postPayload = priceCheck.buildDevSearchPayload(
    { league: "Conquerors of Wraeclast", parsedItem: parsedRare, filters, saveHistory: false },
    false,
  );
  assert.deepEqual(postPayload.query.filters.misc_filters.filters.fractured_item, { option: "true" });
  assert.deepEqual(postPayload.query.filters.map_filters.filters.map_revives, { min: 0 });
  const qJson = priceCheck.buildPriceCheckTradeJson(parsedRare, filters, false, "de");
  assert.deepEqual(JSON.parse(qJson), postPayload);

  for (const [loc, expectedOrigin] of [
    ["en", "https://www.pathofexile.com"],
    ["de", "https://de.pathofexile.com"],
    ["ja", "https://jp.pathofexile.com"],
    ["ko", "https://poe.kakaogames.com"],
  ]) {
    const url = priceCheck.buildSafeTradeSiteUrlForLocale(
      "Conquerors of Wraeclast",
      "",
      qJson,
      loc,
    );
    assert.ok(url.startsWith(expectedOrigin), `${loc} must use ${expectedOrigin}, got ${url}`);
    const decoded = decodeURIComponent(url.split("?q=")[1]);
    assert.deepEqual(JSON.parse(decoded), postPayload, `POST vs ?q= parity failed for ${loc}`);
  }

  // 3. 1,900-char boundary & Complex Query stale-ID rejection + local envelope roundtrip
  const doc = {
    status: "available",
    filters: {},
    stats: [
      {
        type: "and",
        min: null,
        max: null,
        disabled: false,
        filters: [{ id: "enchant.stat_2954116742|40985", option: 0, disabled: false }],
      },
    ],
    sort: { price: "asc" },
  };
  const wrapped = complexQuery.wrapLocalQueryEnvelope(doc, {
    sourceLocale: "de",
    market: "global",
    realm: "poe2",
    league: "Standard",
    catalogGeneration: 3,
  });
  assert.ok(wrapped.includes("__exilevaultEnvelope"));
  const wireStr = JSON.stringify(complexQuery.serializeComplexQueryLocal(doc));
  assert.ok(!wireStr.includes("__exilevaultEnvelope"));
  const unwrapped = complexQuery.unwrapLocalQueryEnvelope(wrapped);
  assert.equal(unwrapped.meta.sourceLocale, "de");
  assert.equal(unwrapped.meta.catalogGeneration, 3);
  assert.equal(unwrapped.doc.stats[0].filters[0].option, 0);

  // Huge query >1900 chars: matching result uses queryId, edited doc (mismatch) keeps full ?q=
  const hugeDoc = { ...doc, term: "x".repeat(2100) };
  const hugeJson = JSON.stringify(complexQuery.serializeComplexQueryLocal(hugeDoc));
  const matchingResp = {
    league: "Standard",
    queryId: "qMatch1",
    queryJson: hugeJson,
    sourceLocale: "de",
  };
  assert.equal(
    complexQuery.buildComplexQueryTradeUrl(hugeDoc, "Standard", "de", matchingResp),
    "https://de.pathofexile.com/trade2/search/poe2/Standard/qMatch1",
  );
  const editedHugeDoc = { ...hugeDoc, term: "y".repeat(2100) };
  const editedUrl = complexQuery.buildComplexQueryTradeUrl(
    editedHugeDoc,
    "Standard",
    "de",
    matchingResp,
  );
  assert.ok(editedUrl.includes("?q="), "Edited query must NOT reuse stale queryId");
  assert.ok(!editedUrl.includes("qMatch1"));
});

// ===========================================================================
// Step 5 · Select Item Identity/Legacy/Pricing & Companion Whispers/Transitions
// ===========================================================================

test("Step 5 legacy gating, discriminator query.type, whispers & Riverside echo dedupe (TS parity)", async () => {
  // 1. Exact permanent-league legacy gating (seasonal Hardcore MUST exclude legacy!)
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("Standard"), true);
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("Hardcore"), true);
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("SSF Standard"), true);
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("SSF Hardcore"), true);
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("Conquerors of Wraeclast"), false);
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("Hardcore Conquerors of Wraeclast"), false);
  assert.equal(priceCheck.leagueAllowsLegacyVariantsTs("SSF Hardcore Conquerors of Wraeclast"), false);

  // 2. Discriminator preserved in Trade2 query.type = { option, discriminator }
  const discItem = {
    ...clipboardParser.parseFullPoe2ClipboardText(
      "Item Class: Jewels\nRarity: Unique\nGrand Spectrum\nSapphire\n--------\nItem Level: 80",
      null,
      "en",
    ),
    disc: "searing",
  };
  const discPayload = priceCheck.buildDevSearchPayload(
    {
      league: "Standard",
      parsedItem: discItem,
      filters: priceCheck.buildDevSuggestedFilters(discItem),
      saveHistory: false,
    },
    false,
  );
  assert.deepEqual(discPayload.query.type, { option: "Sapphire", discriminator: "searing" });

  // 3. Companion whispers: NNBSP/NBSP/space whole-number grouping + malformed & casual rejections
  assert.equal(clientLogLocales.parseWhisperPriceAmount("1\u202F500"), 1500);
  assert.equal(clientLogLocales.parseWhisperPriceAmount("1\u00A0500"), 1500);
  assert.equal(clientLogLocales.parseWhisperPriceAmount("1 500"), 1500);
  assert.equal(clientLogLocales.parseWhisperPriceAmount("1 500,5"), 1500.5);
  assert.equal(clientLogLocales.parseWhisperPriceAmount("1.234,5,6"), null);
  assert.equal(clientLogLocales.parseWhisperPriceAmount("1 23"), null);

  const okNnbsp = clientLogLocales.parseLocalizedTradeWhisper(
    "incoming",
    "BuyerFR: Hi, I would like to buy your Headhunter Heavy Belt listed for 1\u202F500 divine in Conquerors of Wraeclast",
    ["en"],
  );
  assert.ok(okNnbsp);
  assert.equal(okNnbsp.priceAmount, 1500);
  assert.equal(okNnbsp.priceCurrency, "divine");

  const okUnpriced = clientLogLocales.parseLocalizedTradeWhisper(
    "incoming",
    "BuyerTwo: Hi, I would like to buy your Headhunter in Conquerors of Wraeclast",
    ["en"],
  );
  assert.ok(okUnpriced);
  assert.equal(okUnpriced.priceAmount, null);

  for (const bad of [
    "BadNum: Hi, I would like to buy your Headhunter listed for 1.234,5,6 divine in Conquerors of Wraeclast",
    "BadSpace: Hi, I would like to buy your Headhunter listed for 1 23 divine in Conquerors of Wraeclast",
    "CasualChat: Hi, I would like to buy your advice in chat",
    "IncompletePrice: Hi, I would like to buy your Headhunter listed for in Conquerors of Wraeclast",
  ]) {
    assert.equal(
      clientLogLocales.parseLocalizedTradeWhisper("incoming", bad, ["en"]),
      null,
      `Rejected whisper must return null: ${bad}`,
    );
  }

  // 4. Actual browser importer (`slice5.importClientLogTextInBrowser`):
  //    - Casual/malformed lines persist 0 whispers
  //    - NNBSP 1 500 divine persists cleanly
  //    - client_log.json:278-279 + duplicate `: You have entered Riverside.` at 10:07:03 produces 1 map run & 0 phantom campaign splits!
  globalThis.localStorage.clear();
  const browserLog = [
    "2026/12/20 10:06:00 300007 aaa [DEBUG Client 100] Generating level 65 area \"HideoutSummit\" with seed 55555",
    "2026/12/20 10:07:00 300009 aaa [DEBUG Client 100] Generating level 79 area \"MapRiverside\" with seed 77777",
    "2026/12/20 10:07:02 300010 aaa [INFO Client 100] : You have entered Riverside.",
    "2026/12/20 10:07:03 300011 aaa [INFO Client 100] : You have entered Riverside.",
    "2026/12/20 10:07:04 300012 aaa [INFO Client 100] [SCENE] Set Source [Riverside]",
    "2026/12/20 10:08:30 300013 aaa [DEBUG Client 100] Generating level 65 area \"HideoutSummit\" with seed 55555",
    "2026/12/20 10:08:31 300014 aaa [INFO Client 100] @From CasualChat: Hi, I would like to buy your advice in chat",
    "2026/12/20 10:08:32 300015 aaa [INFO Client 100] @From BadNum: Hi, I would like to buy your Headhunter listed for 1.234,5,6 divine in Conquerors of Wraeclast",
    "2026/12/20 10:08:33 300016 aaa [INFO Client 100] @From BuyerFR: Hi, I would like to buy your Headhunter Heavy Belt listed for 1\u202F500 divine in Conquerors of Wraeclast",
  ].join("\n");
  const imported = slice5.importClientLogTextInBrowser(browserLog, "Conquerors of Wraeclast");
  assert.equal(imported.whispersImported, 1, "Only valid NNBSP whisper should import");
  assert.equal(imported.mapRunsImported, 1, "Duplicate Riverside echo must produce exactly 1 map run");
  const whispers = await slice5.listTradeWhispers();
  assert.equal(whispers.length, 1);
  assert.equal(whispers[0].priceAmount, 1500);
});
