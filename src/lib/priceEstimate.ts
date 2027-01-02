import { getLocaleProfile, normalizeNumericToken, type ClientLocale } from "@/lib/clipboardLocales";
import { isVaalOverroll, parseRichItemJson } from "@/lib/clipboardParser";
import { gearAdjustment, higherRollHelps, type ItemAppraisal } from "@/lib/itemAppraisal";
import type {
  AppraisalSale, CouldValueSignal, ParsedPoe2Item, PriceCheckFilterState, PriceCheckSearchResponse, QuickValuation,
  RichItemMetadata, TradeListingRow,
} from "@/types/app";

/** Snapshot captured when a search completes, shared by desktop and development. */
export interface PricedSearch extends PriceCheckSearchResponse {
  filtersUsed: PriceCheckFilterState;
  craftingBase: boolean;
  receivedAtMs: number;
}

export type PriceEstimate =
  | { kind: "insufficient"; reason: string }
  | {
      kind: "estimate";
      source: "sales" | "unique" | "listings";
      currency: "exalt" | "divine";
      value: number;
      low: number;
      high: number;
      confidence: "High" | "Moderate" | "Low";
      sellers: number;
      sales: number;
      relatedSales: number;
      duplicates: number;
      outliers: number;
      closeMatches: number;
      adjustedRoll: string | null;
      learnedFromSales?: boolean;
    };

interface Feature {
  key: string;
  values: number[];
  weight: number;
  rollLabel?: string;
  vaalCeiling?: number;
  influence?: number;
}

interface Comparable {
  price: number;
  trendPrice: number;
  fit: number;
  freshness: number;
  weight: number;
  rollDelta: number | null;
  related?: boolean;
}

const identity = (s: string) => s.trim().replace(/\s+/g, " ").toLowerCase();
const positive = (n: number | null | undefined): n is number => n != null && Number.isFinite(n) && n > 0;

// Match the actual localized text on both sides. Keep implicit, enchant and rune
// stats separate, but allow a crafted or fractured affix to match its explicit twin.
function featureReader(locale: ClientLocale) {
  const pack = getLocaleProfile(locale).clipboard;
  return (group: string, line: string, weight = 1): Feature => {
    const domain = ["implicit", "rune", "enchant", "property"].includes(group) ? group : "explicit";
    let text = normalizeNumericToken(line, pack.decimalComma)
      .replace(/\[(?:[^\]|]+\|)?([^\]]+)\]/g, "$1").replace(/：/g, ":").toLowerCase();
    if (domain === "property") {
      for (const suffix of ["(augmented)", ...pack.augmentedTokens]) {
        if (suffix) text = text.replace(suffix.toLowerCase(), "");
      }
    }
    const values: number[] = [];
    const pattern = text.replace(/(?<!\d)[+-]?\d+(?:\.\d+)?/g, token => {
      values.push(Number(token));
      return "#";
    });
    return { key: domain + "/" + identity(pattern), values, weight };
  };
}

type ReadFeature = ReturnType<typeof featureReader>;

function targetFeatures(
  item: ParsedPoe2Item, result: PricedSearch | null, signal: CouldValueSignal | null,
  read: ReadFeature, appraisal: ItemAppraisal | null,
) {
  const selected = new Set<number>();
  for (const m of result?.filtersUsed.mods ?? []) {
    if (m.enabled && m.sourceModIndex != null) selected.add(m.sourceModIndex);
  }
  const individual = new Set(selected);
  for (const group of result?.filtersUsed.combinedMods ?? []) {
    if (group.enabled) for (const index of group.memberModIndices) selected.add(index);
  }
  const features: Feature[] = [];
  const ignored = new Set<string>();
  const scores = new Map(signal?.modScores.map(d => [d.modIndex, d]));
  item.mods.forEach((mod, index) => {
    const active = selected.has(index);
    if (appraisal && !appraisal.power[index]) {
      ignored.add(read(mod.group, mod.text).key);
      return;
    }
    if (!appraisal && result?.craftingBase && !active) return;
    const score = scores.get(index);
    if (!active && (mod.group === "rune" || mod.group === "skill" || score?.isDeadMod || score?.isRedundantWithAggregate)) return;
    // Other useful affixes still distinguish two items that both pass the search.
    const overroll = isVaalOverroll(item, mod);
    const weight = overroll ? 5 : appraisal ? 0.5 + 4 * appraisal.power[index] ** 2
      : active ? 4 : 0.5 + (score?.weight ?? 40) / 100;
    const feature = read(mod.group, mod.text, weight);
    if (appraisal && higherRollHelps(mod)) {
      feature.influence = appraisal.power[index];
    }
    if (overroll && mod.rollRanges.length === 1 && feature.values.length === 1) {
      const { min, max } = mod.rollRanges[0];
      if (Math.min(min, max) >= 0) feature.vaalCeiling = Math.max(min, max);
    }
    if (!result?.craftingBase && individual.has(index) && mod.rollTarget?.kind === "single" &&
        !score?.discreteExactMin && feature.values.length === 1) {
      feature.rollLabel = mod.text;
    }
    features.push(feature);
  });
  if (!(appraisal?.baseOnly ?? result?.craftingBase)) {
    for (const p of item.displayProperties ?? []) {
      if (/^(?:physical_damage|elemental_damage|fire_damage|cold_damage|lightning_damage|chaos_damage|attacks_per_second|crit_chance|armour|evasion|energy_shield|ward|block|spirit|level|waystone_.*)$/.test(p.kind)) {
        const feature = read("property", p.text, 2);
        if (appraisal) feature.influence = 0.8;
        features.push(feature);
      }
    }
  }
  return { features: features.sort((a, b) => b.weight - a.weight), ignored };
}

function listingFeatures(meta: RichItemMetadata, read: ReadFeature) {
  const mods = meta.tooltipState?.displayMods;
  const features = mods?.length
    ? mods.map(m => read(m.group, m.text))
    : [
        ...meta.implicitMods.map(t => read("implicit", t)),
        ...meta.enchantMods.map(t => read("enchant", t)),
        ...meta.runeMods.map(t => read("rune", t)),
        ...[...meta.explicitMods, ...meta.fracturedMods, ...meta.craftedMods, ...meta.desecratedMods]
          .map(t => read("explicit", t)),
      ];
  return features.concat(meta.properties.map(t => read("property", t)));
}

function rollSimilarity(target: Feature, candidate: Feature) {
  if (target.key !== candidate.key || target.values.length !== candidate.values.length) return 0;
  if (!target.values.length) return 1;
  // Compare both ends of damage ranges. A 15% relative gap halves a roll's influence.
  let squaredError = 0;
  for (const [index, value] of target.values.entries()) {
    const other = candidate.values[index];
    const delta = (value - other) / Math.max(1, Math.abs(value), Math.abs(other));
    squaredError += delta * delta;
  }
  return 1 / (1 + squaredError / (target.values.length * 0.15 ** 2));
}

type ReferenceItem = Pick<TradeListingRow, "baseType" | "itemName" | "rarity" | "itemLevel" |
  "itemQuality" | "socketCount" | "corrupted" | "twiceCorrupted">;

function itemFit(
  item: ParsedPoe2Item, row: ReferenceItem, meta: RichItemMetadata | null, result: PricedSearch | null,
  target: ReturnType<typeof targetFeatures>, read: ReadFeature, appraisal: ItemAppraisal | null, anchor?: Feature,
) {
  if (meta?.identified === false && !item.unidentified) return null;
  const craftingBase = appraisal?.baseOnly ?? result?.craftingBase;
  const base = row.baseType || meta?.baseType;
  const name = row.itemName || meta?.name;
  const rarity = row.rarity || meta?.rarity;
  const sameBase = !!base && identity(base) === identity(item.baseType);
  const waystone = item.tradeCategory === "map.waystone";
  if (!waystone && rarity && rarity !== item.rarity) return null;
  if (!waystone && !sameBase && (result?.filtersUsed.matchBaseType || ["Unique", "Currency", "Gem"].includes(item.rarity))) return null;
  if (item.rarity === "Unique" && !item.unidentified && (!name || identity(name) !== identity(item.name))) return null;

  let fit = sameBase || waystone ? 1 : 0.78;
  let rollDelta: number | null = null;
  let adjustment = 0;
  let anchorAdjustment = 0;
  let matchedAffixes = 0;
  if (target.features.length) {
    if (!meta) return null;
    const candidates = listingFeatures(meta, read);
    let similarity = 0;
    let total = 0;
    let missingOverroll = false;
    for (const feature of target.features) {
      let best = 0;
      let match = -1;
      for (const [index, other] of candidates.entries()) {
        const score = rollSimilarity(feature, other);
        if (score > best) { best = score; match = index; }
      }
      if (feature === anchor && sameBase && match >= 0 &&
          candidates.filter(c => c.key === feature.key).length === 1) {
        rollDelta = candidates[match].values[0] - feature.values[0];
      }
      if (best >= 0.5 && feature.key.startsWith("explicit/")) matchedAffixes++;
      // After a second Broad press, ordinary rolls may be just one point
      // below an overroll. Matching the rest of the item cannot erase that gap.
      if (feature.vaalCeiling != null &&
          (match < 0 || Math.abs(candidates[match].values[0]) <= feature.vaalCeiling)) {
        missingOverroll = true;
      }
      // Translate each comparison to the copied item's rolls. Directional
      // changes require a known benefit and comparable positive numeric rolls.
      if (feature.influence && match >= 0 && feature.values.length) {
        const ref = candidates[match];
        const deltas = feature.values.flatMap((v, i) =>
          v > 0 && ref.values[i] > 0 ? [Math.log(v / ref.values[i])] : []);
        if (deltas.length) {
          const delta = deltas.reduce((a, b) => a + b, 0) / deltas.length;
          const shift = Math.max(-0.35, Math.min(0.35, delta)) * feature.influence;
          adjustment += shift;
          if (feature === anchor) anchorAdjustment = shift;
        }
      } else if (match < 0 && feature.influence && feature.influence >= 0.65 &&
          !feature.key.startsWith("property/") && item.rarity !== "Unique") {
        adjustment += 0.18 * feature.influence;
      }
      // A listed roll can explain at most one source line.
      if (match >= 0) candidates.splice(match, 1);
      similarity += best * feature.weight;
      total += feature.weight;
    }
    fit *= similarity / total;
    if (missingOverroll) fit *= 0.6;
    if (appraisal && !craftingBase && item.rarity !== "Unique") {
      // Low-impact lines and mods already counted through DPS or defences
      // may still be present on the other item. They are not extra affixes.
      const extras = candidates.filter(c => c.key.startsWith("explicit/") && !target.ignored.has(c.key)).length;
      fit *= 0.92 ** Math.min(3, extras);
    }
  } else if (!craftingBase && !item.unidentified && ["Rare", "Magic"].includes(item.rarity)) {
    // Matching a base alone is insufficient evidence for a rolled rare.
    return null;
  }

  const sanctified = !!(meta?.tooltipState?.sanctified || meta?.sanctified);
  const mirrored = !!(meta?.mirrored || meta?.properties.includes("Mirrored"));
  const fractured = !!(meta?.tooltipState?.fractured || meta?.fracturedMods.length);
  if (!craftingBase) {
    if (row.corrupted !== item.corrupted || row.twiceCorrupted !== item.twiceCorrupted) fit *= 0.65;
    if (sanctified !== !!item.sanctified || mirrored !== !!item.mirrored) fit *= 0.8;
    if (fractured !== !!item.fractured) fit *= 0.8;
  }
  const sockets = item.rarity === "Gem" ? item.gemSockets : item.sockets;
  if (sockets != null && row.socketCount != null) fit *= 0.75 ** Math.abs(sockets - row.socketCount);
  if (item.itemLevel != null && row.itemLevel != null) {
    const gap = Math.abs(item.itemLevel - row.itemLevel);
    fit *= craftingBase ? 1 / (1 + gap / 12) : Math.max(0.8, 1 - gap / 100);
  }
  if (item.quality != null && row.itemQuality != null) {
    fit *= 1 / (1 + Math.abs(item.quality - row.itemQuality) / (craftingBase ? 15 : 50));
  }
  if (appraisal) {
    adjustment += gearAdjustment(item, appraisal, {
      baseType: base || item.baseType, itemLevel: row.itemLevel, sockets: row.socketCount ?? null,
      locked: row.corrupted || row.twiceCorrupted || sanctified || mirrored, fractured, quality: row.itemQuality,
    });
  }
  const factor = (log: number) => Math.exp(Math.max(-0.7, Math.min(0.7, log)));
  return { fit, rollDelta, matchedAffixes, factor: factor(adjustment), trendFactor: factor(adjustment - anchorAdjustment) };
}

function quantile(rows: Comparable[], measure: (r: Comparable) => number, q: number) {
  const sorted = rows.map(r => ({ value: measure(r), weight: r.weight })).sort((a, b) => a.value - b.value);
  const threshold = q * sorted.reduce((sum, r) => sum + r.weight, 0);
  let seen = 0;
  for (const [i, r] of sorted.entries()) {
    seen += r.weight;
    if (Math.abs(seen - threshold) < 1e-10 && sorted[i + 1]) return (r.value + sorted[i + 1].value) / 2;
    if (seen > threshold) return r.value;
  }
  return sorted[sorted.length - 1].value;
}

// Sales can calibrate how strongly the combined item differences affect price.
// On a live page only fit a single, unambiguous selected roll. Zero is always
// the inspected item, which must lie inside the supported range.
function priceAtTarget(rows: Comparable[], sales: boolean): number | null {
  const points = rows.flatMap(r => r.rollDelta == null ? [] :
    [{ x: r.rollDelta, y: Math.log(r.trendPrice), w: r.weight }]);
  if (points.length !== rows.length || points.length < 7 ||
      new Set(points.map(p => p.x)).size < 4 ||
      points.filter(p => p.x < 0).length < 2 || points.filter(p => p.x > 0).length < 2) return null;

  function fit(sample: typeof points) {
    const sum = (fn: (p: typeof points[number]) => number) =>
      sample.reduce((acc, p) => acc + p.w * fn(p), 0);
    const weight = sum(() => 1);
    const x = sum(p => p.x) / weight;
    const y = sum(p => p.y) / weight;
    const slope = sum(p => (p.x - x) * (p.y - y)) / sum(p => (p.x - x) ** 2);
    return { predict: (delta: number) => y + slope * (delta - x), baseline: y, x, slope };
  }

  // Hold each observation out in turn. A learned calibration must improve
  // both the constant-price baseline and the default adjustment (slope 1).
  let trendError = 0;
  let baselineError = 0;
  let defaultError = 0;
  for (const p of points) {
    const model = fit(points.filter(other => other !== p));
    if (sales && (!(model.slope > 0) || model.slope > 4)) return null;
    trendError += p.w * Math.abs(p.y - model.predict(p.x));
    baselineError += p.w * Math.abs(p.y - model.baseline);
    defaultError += p.w * Math.abs(p.y - model.baseline - p.x + model.x);
  }
  if (!(trendError < baselineError * 0.75) || (sales && trendError >= defaultError * 0.85)) return null;
  return Math.exp(fit(points).predict(0));
}

/** Estimate the copied rolls from comparable asks only when local evidence is unavailable. */
export function estimatePrice(
  item: ParsedPoe2Item, result: PricedSearch, signal: CouldValueSignal | null, locale: ClientLocale,
  appraisal: ItemAppraisal | null = null,
): PriceEstimate {
  if (item.rarity === "Unique" && item.unidentified && !item.name.trim()) {
    return { kind: "insufficient", reason: "Select a unique to compare the same item" };
  }
  const read = featureReader(locale);
  const target = targetFeatures(item, result, signal, read, appraisal);
  const anchor = target.features.find(f => f.rollLabel && target.features.filter(other => other.key === f.key).length === 1);
  const sellers = { exalt: new Map<string, Comparable>(), divine: new Map<string, Comparable>() };
  const duplicates = { exalt: 0, divine: 0 };
  const ids = new Set<string>();
  const rate = result.stats.divineToExalt;
  for (const row of result.listings) {
    const seller = identity(row.accountName);
    if (!seller || seller === "unknown" || (row.id && ids.has(row.id))) continue;
    if (row.id) ids.add(row.id);
    const ex = positive(row.valueExalt) ? row.valueExalt :
      positive(row.valueDivine) && positive(rate) ? row.valueDivine * rate : null;
    const currency = positive(ex) ? "exalt" : "divine";
    const price = ex ?? row.valueDivine;
    if (!positive(price)) continue;
    const match = itemFit(item, row, parseRichItemJson(row.itemJson), result, target, read, appraisal, anchor);
    if (!match || !(match.fit >= 0.3)) continue;
    const days = (result.receivedAtMs - Date.parse(row.indexedAt)) / 86_400_000;
    const freshness = Number.isFinite(days) && days >= -0.01 ? 1 / (1 + Math.max(0, days) / 3) : 0.5;
    const availability = row.isMerchant ? 1 : row.onlineStatus ? 0.9 : 0.65;
    const weight = match.fit ** 3 * freshness * availability;
    const projected = price * match.factor;
    if (!positive(projected)) continue;
    const prior = sellers[currency].get(seller);
    if (prior) {
      duplicates[currency]++;
      if (prior.weight > weight || (prior.weight === weight && prior.price <= projected)) continue;
    }
    sellers[currency].set(seller, { price: projected, trendPrice: price * match.trendFactor, weight, ...match, freshness });
  }

  // With no exchange rate, keep currencies separate and use the better-supported one.
  const currency = sellers.divine.size > sellers.exalt.size ? "divine" : "exalt";
  const sample = [...sellers[currency].values()].sort((a, b) => a.price - b.price || b.weight - a.weight);
  const incomplete = result.totalMatches > result.fetchedCount || !!result.warning || !!result.rateLimited;
  return summarize(sample, currency, "listings", incomplete, duplicates[currency], anchor);
}

function summarize(
  sample: Comparable[], currency: "exalt" | "divine", source: "sales" | "listings",
  incomplete: boolean, duplicates: number, anchor?: Feature,
): PriceEstimate {
  const sparse = { kind: "insufficient", reason: source === "sales" ? "Too few comparable sales"
    : "Need similar items from at least 3 sellers" } as const;
  if (sample.length < 3) return sparse;

  // Price differences are multiplicative. Use the weighted median absolute
  // deviation in log space so both low bait and unusually high asks are resisted.
  const logPrice = (r: Comparable) => Math.log(r.price);
  const median = quantile(sample, logPrice, 0.5);
  const distance = (r: Comparable) => Math.abs(logPrice(r) - median);
  const deviation = quantile(sample, distance, 0.5);
  const cutoff = Math.max(Math.log(2.5), 3.5 * 1.4826 * deviation);
  const kept = sample.filter(r => distance(r) <= cutoff);
  if (kept.length < 3) return sparse;
  const weight = kept.reduce((sum, r) => sum + r.weight, 0);
  const effectiveCount = weight ** 2 / kept.reduce((sum, r) => sum + r.weight ** 2, 0);
  const mean = (fn: (r: Comparable) => number) => kept.reduce((sum, r) => sum + fn(r) * r.weight, 0) / weight;
  const fit = mean(r => r.fit);
  const freshness = mean(r => r.freshness);
  if (effectiveCount < 2.5) return sparse;
  if (fit < 0.45) return { kind: "insufficient", reason: "The listed items differ too much from yours" };
  const low = quantile(kept, r => r.price, 0.25);
  const high = quantile(kept, r => r.price, 0.75);
  const spread = high / low;
  if (spread > 3) return { kind: "insufficient", reason: "Comparable prices are too far apart" };
  const adjusted = (anchor || source === "sales") && effectiveCount >= 5 && fit >= 0.65
    ? priceAtTarget(kept, source === "sales") : null;
  const value = Math.max(low, Math.min(high, adjusted ?? Math.exp(mean(logPrice))));
  const confidence = !incomplete && effectiveCount >= 8 && fit >= 0.8 && spread <= 1.35 && freshness >= 0.65
    ? "High" : effectiveCount >= 4.5 && fit >= 0.6 && spread <= 1.85 && freshness >= 0.35
      ? "Moderate" : "Low";
  return {
    kind: "estimate", source, currency, value, low, high, confidence,
    adjustedRoll: adjusted != null ? anchor?.rollLabel ?? null : null,
    learnedFromSales: source === "sales" && adjusted != null,
    sellers: source === "listings" ? kept.length : 0, sales: source === "sales" ? kept.length : 0,
    relatedSales: kept.filter(r => r.related).length,
    closeMatches: kept.filter(r => r.fit >= 0.8).length,
    duplicates, outliers: sample.length - kept.length,
  };
}

/** Independent of live search, including all filter and sort choices. */
export function estimateFromItem(
  item: ParsedPoe2Item, appraisal: ItemAppraisal, signal: CouldValueSignal | null,
  locale: ClientLocale, quick: QuickValuation | null,
  context: { sales: AppraisalSale[]; rate: number | null; atMs: number },
): PriceEstimate | null {
  if (item.unidentified || item.disc || (appraisal.baseOnly && item.rarity !== "Normal")) return null;
  const { sales, rate, atMs } = context;
  const read = featureReader(locale);
  const target = targetFeatures(item, null, signal, read, appraisal);
  const sample: Record<"exalt" | "divine", Comparable[]> = { exalt: [], divine: [] };
  for (const sale of sales) {
    const days = (atMs - sale.tradedAt * 1000) / 86_400_000;
    if (!(days >= 0 && days <= 21) || !positive(sale.amount) ||
        (sale.currency !== "exalt" && sale.currency !== "divine")) continue;
    const meta = parseRichItemJson(sale.itemJson);
    if (!meta || meta.stackSize !== 1 || meta.disc || meta.rarity !== item.rarity || !meta.baseType) continue;
    const related = identity(meta.baseType) !== identity(item.baseType);
    if (related && (!sale.related || item.rarity !== "Rare" || appraisal.baseOnly)) continue;
    const match = itemFit(item, {
      baseType: meta.baseType, itemName: meta.name, rarity: meta.rarity, itemLevel: meta.itemLevel,
      socketCount: meta.socketCount, itemQuality: meta.quality, corrupted: meta.corrupted,
      twiceCorrupted: !!meta.twiceCorrupted,
    }, meta, null, target, read, appraisal);
    if (!match || match.fit < 0.5 || (related && match.matchedAffixes < 2)) continue;
    const convert = sale.currency === "divine" && positive(rate);
    const paid = sale.amount * (convert ? rate : 1);
    const price = paid * match.factor;
    if (!positive(price)) continue;
    const freshness = 1 / (1 + days / 7);
    sample[convert ? "exalt" : sale.currency].push({
      price, trendPrice: paid, fit: match.fit, freshness, weight: match.fit ** 3 * freshness,
      rollDelta: -Math.log(match.factor), related,
    });
  }
  for (const allowRelated of [false, true]) {
    const choose = (rows: Comparable[]) => allowRelated ? rows : rows.filter(r => !r.related);
    const ex = choose(sample.exalt);
    const div = choose(sample.divine);
    const currencies = div.length > ex.length ? ["divine", "exalt"] as const : ["exalt", "divine"] as const;
    for (const currency of currencies) {
      const rows = currency === "exalt" ? ex : div;
      if (rows.length < 3 || (allowRelated && !rows.some(r => r.related))) continue;
      const sold = summarize(rows, currency, "sales", allowRelated, 0);
      if (sold.kind === "estimate") return sold;
    }
  }

  // Native quick valuation checks both unique name and base. Reject stale,
  // exchange-only and ambiguous quotes. Never give one quote a confidence band.
  const age = atMs - (quick?.fetchedAt ?? 0) * 1000;
  if (item.rarity !== "Unique" || !item.name.trim() || quick?.source !== "market" ||
      quick.isExchangeFastPath || !positive(quick.unitExalt) || !(age >= 0 && age < 86_400_000)) return null;
  const value = quick.unitExalt * appraisal.uniqueFactor;
  if (!positive(value)) return null;
  return {
    kind: "estimate", source: "unique", currency: "exalt", value, low: value, high: value,
    confidence: "Low", sellers: 0, sales: 0, relatedSales: 0, closeMatches: 0, duplicates: 0, outliers: 0, adjustedRoll: null,
  };
}
