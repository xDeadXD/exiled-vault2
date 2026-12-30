import {
  getLocaleProfile,
  globalTrade2SearchOriginForLocale,
  normalizeGameLanguageSetting,
  unsupportedSearchMessage,
  type ClientLocale,
} from "@/lib/clipboardLocales";
import { extractNumbers, relaxFilterMax, relaxFilterMin } from "@/lib/clipboardParser";
import {
  buildSafeTradeSiteUrlForLocale,
  extractDevScalarForStatId,
  getDevCachedStatsIndex,
  isDevStatSupportedForWeightedScore,
  isHeadhunterStealingEnchantId,
  isInternalDntStatText,
  normalizePoe2BracketMarkup,
  type DevStatsIndex,
} from "@/lib/priceCheck";
import { isTauriRuntime } from "@/lib/tauri";
import { loadSavedSaleMode } from "@/lib/tradePrefs";
import {
  analyzeWeightedGroup,
  isInclusiveExplicitDomain,
  normalizeDomainAlias,
  splitStatDomainAndSuffix,
} from "@/lib/tradeStatFamilies";
import { categoryCacheKey, useEconomyStore } from "@/store/useEconomyStore";
import type {
  AutoRelaxChange,
  AutoRelaxResult,
  ComplexFilterGroup,
  ComplexFilterValue,
  ComplexQueryDocument,
  ComplexQuerySearchRequest,
  ComplexQuerySearchResponse,
  ComplexStatGroup,
  CurrencyRates,
  ListingGroupScore,
  LiveSearchAlertRecord,
  LiveSearchSubscriptionState,
  PriceCheckStats,
  SavedQueryFolderRecord,
  SavedQueryRecord,
  SaveQueryInput,
  StatCombinatorType,
  TradeCatalogItem,
  TradeCatalogPayload,
  TradeCatalogStat,
  TradeFilterGroupSchema,
  TradeListingRow,
} from "@/types/app";

const DEV_FOLDERS_KEY = "exilevault2.query_folders.v1";
const DEV_QUERIES_KEY = "exilevault2.saved_queries.v1";
const DEV_ALERTS_KEY = "exilevault2.live_alerts.v1";

export const MAX_ACTIVE_LIVE_SEARCHES = 5;

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

export function createEmptyComplexQuery(): ComplexQueryDocument {
  return {
    status: loadSavedSaleMode(),
    name: null,
    typeName: null,
    typeDiscriminator: null,
    term: null,
    filters: {},
    stats: [
      {
        type: "and",
        min: null,
        max: null,
        disabled: false,
        filters: [],
      },
    ],
    sort: { price: "asc" },
    extraQueryFields: {},
  };
}

// ---------------------------------------------------------------------------
// Public API (Tauri Native + Standalone Vite Dev Preview Live Bridge)
// ---------------------------------------------------------------------------

export const LOCAL_QUERY_ENVELOPE_VERSION = 1;

export interface LocalQueryOriginMeta {
  sourceLocale: ClientLocale;
  market: string;
  realm: string;
  league?: string | null;
  origin?: string | null;
  catalogGeneration?: number;
  legacyUnscoped?: boolean;
}

export function wrapLocalQueryEnvelope(
  doc: ComplexQueryDocument,
  meta: LocalQueryOriginMeta,
): string {
  const payload = serializeComplexQueryLocal(doc);
  const origin =
    meta.origin ?? globalTrade2SearchOriginForLocale(meta.sourceLocale) ?? null;
  return JSON.stringify({
    __exilevaultEnvelope: LOCAL_QUERY_ENVELOPE_VERSION,
    sourceLocale: meta.sourceLocale,
    market: meta.market || getLocaleProfile(meta.sourceLocale).market,
    realm: meta.realm || "poe2",
    league: meta.league ?? null,
    origin,
    catalogGeneration: meta.catalogGeneration ?? 0,
    payload,
  });
}

export function unwrapLocalQueryEnvelope(raw: string): {
  doc: ComplexQueryDocument;
  meta: LocalQueryOriginMeta;
} {
  const trimmed = raw.trim();
  if (!trimmed) throw new Error("Trade JSON payload is empty.");
  let parsed: Record<string, unknown>;
  try {
    parsed = JSON.parse(trimmed) as Record<string, unknown>;
  } catch (err) {
    throw new Error(`Invalid JSON syntax: ${err instanceof Error ? err.message : String(err)}`);
  }
  if (
    parsed &&
    typeof parsed === "object" &&
    !Array.isArray(parsed) &&
    typeof parsed.__exilevaultEnvelope === "number" &&
    parsed.payload &&
    typeof parsed.payload === "object"
  ) {
    const rawLoc = normalizeGameLanguageSetting(
      typeof parsed.sourceLocale === "string" ? parsed.sourceLocale : "en",
    );
    const sourceLocale: ClientLocale = rawLoc === "auto" ? "en" : rawLoc;
    const doc = parseTrade2RawJsonInner(JSON.stringify(parsed.payload));
    return {
      doc,
      meta: {
        sourceLocale,
        market:
          typeof parsed.market === "string" && parsed.market.trim()
            ? parsed.market.trim()
            : getLocaleProfile(sourceLocale).market,
        realm:
          typeof parsed.realm === "string" && parsed.realm.trim()
            ? parsed.realm.trim()
            : "poe2",
        league: typeof parsed.league === "string" ? parsed.league : null,
        origin:
          typeof parsed.origin === "string"
            ? parsed.origin
            : globalTrade2SearchOriginForLocale(sourceLocale),
        catalogGeneration:
          typeof parsed.catalogGeneration === "number" && Number.isFinite(parsed.catalogGeneration)
            ? parsed.catalogGeneration
            : 0,
        legacyUnscoped: false,
      },
    };
  }
  return {
    doc: parseTrade2RawJsonInner(trimmed),
    meta: {
      sourceLocale: "en",
      market: "global",
      realm: "poe2",
      league: null,
      origin: "https://www.pathofexile.com",
      catalogGeneration: 0,
      legacyUnscoped: true,
    },
  };
}

export function validateComplexQueryDocumentLocal(
  doc: ComplexQueryDocument,
  statById?: Record<string, TradeCatalogStat>,
): void {
  for (let gIdx = 0; gIdx < (doc.stats ?? []).length; gIdx += 1) {
    const g = doc.stats[gIdx];
    if (g.disabled) continue;
    if (
      g.min !== null &&
      g.min !== undefined &&
      g.max !== null &&
      g.max !== undefined &&
      (!Number.isFinite(g.min) || !Number.isFinite(g.max) || g.min > g.max)
    ) {
      throw new Error(`Invalid range on stat group #${gIdx + 1}: min cannot exceed max.`);
    }
    const isWeight = g.type === "weight" || g.type === "weight2";
    const seenWeightIds = new Set<string>();
    for (const r of g.filters ?? []) {
      if (r.disabled) continue;
      const sid = r.id.trim();
      if (!sid) continue;
      if (isWeight) {
        if (seenWeightIds.has(sid)) {
          throw new Error(
            `Duplicate enabled modifier in weighted group #${gIdx + 1}. Disable or remove duplicate rows before searching.`,
          );
        }
        seenWeightIds.add(sid);
        if (r.weight !== null && r.weight !== undefined && !Number.isFinite(r.weight)) {
          throw new Error("Invalid modifier weight value.");
        }
      }
      if (r.min !== null && r.min !== undefined && !Number.isFinite(r.min)) {
        throw new Error("Invalid modifier minimum bound.");
      }
      if (r.max !== null && r.max !== undefined && !Number.isFinite(r.max)) {
        throw new Error("Invalid modifier maximum bound.");
      }
      if (
        r.min !== null &&
        r.min !== undefined &&
        r.max !== null &&
        r.max !== undefined &&
        r.min > r.max
      ) {
        throw new Error(`Invalid modifier range: min (${r.min}) cannot exceed max (${r.max}).`);
      }
      if (r.option !== null && r.option !== undefined) {
        const validScalar =
          (typeof r.option === "number" && Number.isFinite(r.option)) ||
          (typeof r.option === "string" && r.option.trim().length > 0);
        if (!validScalar) {
          throw new Error(
            "Unsupported opaque option value in query; remove or edit it before searching.",
          );
        }
      }
      const cat = statById?.[sid];
      if (isWeight) {
        if (
          isHeadhunterStealingEnchantId(sid) ||
          cat?.valueCapability === "presenceOnly" ||
          cat?.valueCapability === "optionOnly"
        ) {
          throw new Error(
            "Presence-only or non-scalar modifiers cannot be used in a Weighted Sum group.",
          );
        }
      }
    }
  }
}

export function buildComplexQueryTradeUrl(
  doc: ComplexQueryDocument,
  league: string,
  sourceLocale: ClientLocale = "en",
  matchingSearchResult?: ComplexQuerySearchResponse | null,
): string {
  const queryJson = JSON.stringify(serializeComplexQueryLocal(doc));
  const origin = (
    globalTrade2SearchOriginForLocale(sourceLocale) ?? "https://www.pathofexile.com"
  ).replace(/\/+$/, "");
  const canReuseQueryId = Boolean(
    matchingSearchResult &&
      matchingSearchResult.queryId &&
      matchingSearchResult.queryJson === queryJson &&
      matchingSearchResult.league === league &&
      (matchingSearchResult.sourceLocale ?? "en") === sourceLocale,
  );
  const matchingPublicUrl = canReuseQueryId
    ? `${origin}/trade2/search/poe2/${encodeURIComponent(league)}/${matchingSearchResult!.queryId}`
    : "";
  return buildSafeTradeSiteUrlForLocale(league, matchingPublicUrl, queryJson, sourceLocale);
}

export async function fetchTradeCatalog(
  force = false,
  locale: ClientLocale = "en",
): Promise<TradeCatalogPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeCatalogPayload>("trade_get_catalog", { force, locale });
  }
  return ensureDevCatalog(force, locale);
}

export async function executeComplexQuery(
  request: ComplexQuerySearchRequest,
): Promise<ComplexQuerySearchResponse> {
  if (isTauriRuntime()) {
    return tauriInvoke<ComplexQuerySearchResponse>("query_execute_complex", { request });
  }
  return devExecuteComplexQuery(request);
}

export async function previewAutoRelax(
  query: ComplexQueryDocument,
  relaxPct = 10,
): Promise<AutoRelaxResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<AutoRelaxResult>("query_auto_relax_preview", {
      query,
      relaxPct,
    });
  }
  return computeAutoRelaxLocal(query, relaxPct);
}

export async function importRawTradeJson(rawJson: string): Promise<ComplexQueryDocument> {
  if (isTauriRuntime()) {
    return tauriInvoke<ComplexQueryDocument>("query_import_raw_json", { rawJson });
  }
  return parseTrade2RawJsonLocal(rawJson);
}

export async function exportRawTradeJson(query: ComplexQueryDocument): Promise<string> {
  if (isTauriRuntime()) {
    return tauriInvoke<string>("query_export_raw_json", { query });
  }
  return JSON.stringify(serializeComplexQueryLocal(query), null, 2);
}

export async function openComplexQueryWithJson(
  queryJson: string,
  suggestedName?: string | null,
  sourceLocale?: ClientLocale | null,
  league?: string | null,
): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("open_complex_query_with_json", {
      queryJson,
      suggestedName: suggestedName ?? null,
      sourceLocale: sourceLocale ?? null,
      league: league ?? null,
    });
    return;
  }
  // In standalone Vite dev mode, caller updates store directly
}

// ---------------------------------------------------------------------------
// Folders & Saved Queries CRUD
// ---------------------------------------------------------------------------

export async function listQueryFolders(): Promise<SavedQueryFolderRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryFolderRecord[]>("query_list_folders");
  }
  return loadDevJson<SavedQueryFolderRecord[]>(DEV_FOLDERS_KEY, []);
}

export async function createQueryFolder(name: string): Promise<SavedQueryFolderRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryFolderRecord>("query_create_folder", { name });
  }
  const trimmed = name.trim();
  if (!trimmed) throw new Error("Folder name cannot be empty.");
  const list = loadDevJson<SavedQueryFolderRecord[]>(DEV_FOLDERS_KEY, []);
  const rec: SavedQueryFolderRecord = {
    id: Date.now() + Math.floor(Math.random() * 1000),
    name: trimmed,
    sortOrder: list.length,
    createdAt: Math.floor(Date.now() / 1000),
  };
  saveDevJson(DEV_FOLDERS_KEY, [...list, rec]);
  return rec;
}

export async function renameQueryFolder(
  folderId: number,
  name: string,
): Promise<SavedQueryFolderRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryFolderRecord>("query_rename_folder", { folderId, name });
  }
  const trimmed = name.trim();
  if (!trimmed) throw new Error("Folder name cannot be empty.");
  const list = loadDevJson<SavedQueryFolderRecord[]>(DEV_FOLDERS_KEY, []);
  let updated: SavedQueryFolderRecord | null = null;
  const next = list.map((f) => {
    if (f.id === folderId) {
      updated = { ...f, name: trimmed };
      return updated;
    }
    return f;
  });
  if (!updated) throw new Error(`Folder #${folderId} not found.`);
  saveDevJson(DEV_FOLDERS_KEY, next);
  return updated;
}

export async function deleteQueryFolder(folderId: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("query_delete_folder", { folderId });
    return;
  }
  const folders = loadDevJson<SavedQueryFolderRecord[]>(DEV_FOLDERS_KEY, []).filter(
    (f) => f.id !== folderId,
  );
  saveDevJson(DEV_FOLDERS_KEY, folders);
  const queries = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []).map((q) =>
    q.folderId === folderId ? { ...q, folderId: null } : q,
  );
  saveDevJson(DEV_QUERIES_KEY, queries);
}

export async function listSavedQueries(league?: string): Promise<SavedQueryRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryRecord[]>("query_list_saved", {
      league: league ?? null,
    });
  }
  const all = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []);
  return league ? all.filter((q) => q.league === league) : all;
}

export async function saveComplexQuery(input: SaveQueryInput): Promise<SavedQueryRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryRecord>("query_save", { input });
  }
  parseTrade2RawJsonLocal(input.queryJson);
  const now = Math.floor(Date.now() / 1000);
  const all = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []);
  if (input.id) {
    let found: SavedQueryRecord | null = null;
    const next = all.map((q) => {
      if (q.id === input.id) {
        found = {
          ...q,
          folderId: input.folderId ?? null,
          name: input.name.trim(),
          league: input.league.trim(),
          description: (input.description ?? "").trim(),
          queryJson: input.queryJson,
          autoRelaxPct: input.autoRelaxPct ?? 10,
          liveEnabled: input.liveEnabled ?? q.liveEnabled,
          soundEnabled: input.soundEnabled ?? true,
          pollFallbackEnabled: input.pollFallbackEnabled ?? false,
          updatedAt: now,
        };
        return found;
      }
      return q;
    });
    if (!found) throw new Error(`Saved query #${input.id} not found.`);
    saveDevJson(DEV_QUERIES_KEY, next);
    if (devPollTimers.has(input.id)) {
      void devStartLiveSubscription(input.id);
    }
    return found;
  }

  const created: SavedQueryRecord = {
    id: Date.now() + Math.floor(Math.random() * 1000),
    folderId: input.folderId ?? null,
    name: input.name.trim(),
    league: input.league.trim(),
    description: (input.description ?? "").trim(),
    queryJson: input.queryJson,
    autoRelaxPct: input.autoRelaxPct ?? 10,
    liveEnabled: input.liveEnabled ?? false,
    soundEnabled: input.soundEnabled ?? true,
    pollFallbackEnabled: input.pollFallbackEnabled ?? false,
    lastRunAt: null,
    createdAt: now,
    updatedAt: now,
  };
  saveDevJson(DEV_QUERIES_KEY, [created, ...all]);
  return created;
}

export async function duplicateSavedQuery(id: number): Promise<SavedQueryRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryRecord>("query_duplicate", { id });
  }
  const all = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []);
  const orig = all.find((q) => q.id === id);
  if (!orig) throw new Error(`Saved query #${id} not found.`);
  return saveComplexQuery({
    folderId: orig.folderId,
    name: `${orig.name} (Copy)`,
    league: orig.league,
    description: orig.description,
    queryJson: orig.queryJson,
    autoRelaxPct: orig.autoRelaxPct,
    liveEnabled: false,
    soundEnabled: orig.soundEnabled,
    pollFallbackEnabled: orig.pollFallbackEnabled,
  });
}

export async function deleteSavedQuery(id: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("query_delete", { id });
    return;
  }
  devStopLiveSubscription(id);
  const next = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []).filter((q) => q.id !== id);
  saveDevJson(DEV_QUERIES_KEY, next);
}

// ---------------------------------------------------------------------------
// Live Search & Alerts
// ---------------------------------------------------------------------------

type DevAlertListener = (alert: LiveSearchAlertRecord) => void;
type DevStatusListener = (status: LiveSearchSubscriptionState) => void;

const devAlertListeners = new Set<DevAlertListener>();
const devStatusListeners = new Set<DevStatusListener>();

export function subscribeDevLiveEvents(
  onStatus: DevStatusListener,
  onAlert: DevAlertListener,
): () => void {
  devStatusListeners.add(onStatus);
  devAlertListeners.add(onAlert);
  return () => {
    devStatusListeners.delete(onStatus);
    devAlertListeners.delete(onAlert);
  };
}

export async function startLiveSearch(queryId: number): Promise<LiveSearchSubscriptionState> {
  if (isTauriRuntime()) {
    return tauriInvoke<LiveSearchSubscriptionState>("live_search_start", { queryId });
  }
  return devStartLiveSubscription(queryId);
}

export async function stopLiveSearch(
  queryId: number,
): Promise<LiveSearchSubscriptionState | null> {
  if (isTauriRuntime()) {
    return tauriInvoke<LiveSearchSubscriptionState | null>("live_search_stop", { queryId });
  }
  return devStopLiveSubscription(queryId);
}

export async function stopAllLiveSearches(): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("live_search_stop_all");
    return;
  }
  for (const id of [...devPollTimers.keys()]) {
    devStopLiveSubscription(id);
  }
}

export async function getLiveSearchStatuses(): Promise<LiveSearchSubscriptionState[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<LiveSearchSubscriptionState[]>("live_search_get_statuses");
  }
  return [...devLiveStatuses.values()];
}

export async function setLivePollFallback(
  queryId: number,
  enabled: boolean,
  startNow = false,
): Promise<SavedQueryRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<SavedQueryRecord>("live_search_set_poll_fallback", {
      queryId,
      enabled,
      startNow,
    });
  }
  const all = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []);
  let updated: SavedQueryRecord | null = null;
  const next = all.map((q) => {
    if (q.id === queryId) {
      updated = {
        ...q,
        pollFallbackEnabled: enabled,
        liveEnabled: startNow ? true : q.liveEnabled,
        updatedAt: Math.floor(Date.now() / 1000),
      };
      return updated;
    }
    return q;
  });
  if (!updated) throw new Error(`Saved query #${queryId} not found.`);
  saveDevJson(DEV_QUERIES_KEY, next);
  if (startNow || devPollTimers.has(queryId)) {
    await devStartLiveSubscription(queryId);
  }
  return updated;
}

export async function resumeEnabledLiveSearches(
  league: string,
): Promise<LiveSearchSubscriptionState[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<LiveSearchSubscriptionState[]>("live_search_resume_enabled", { league });
  }
  const queries = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []).filter(
    (q) => q.league === league && q.liveEnabled,
  );
  const out: LiveSearchSubscriptionState[] = [];
  for (const q of queries.slice(0, MAX_ACTIVE_LIVE_SEARCHES)) {
    out.push(await devStartLiveSubscription(q.id));
  }
  return out;
}

export async function listLiveAlerts(
  league?: string,
  limit = 200,
): Promise<LiveSearchAlertRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<LiveSearchAlertRecord[]>("live_alerts_list", {
      league: league ?? null,
      limit,
    });
  }
  const all = loadDevJson<LiveSearchAlertRecord[]>(DEV_ALERTS_KEY, []);
  return (league ? all.filter((a) => a.league === league) : all).slice(0, limit);
}

export async function markLiveAlertsSeen(alertId?: number, league?: string): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("live_alerts_mark_seen", {
      alertId: alertId ?? null,
      league: league ?? null,
    });
    return;
  }
  const all = loadDevJson<LiveSearchAlertRecord[]>(DEV_ALERTS_KEY, []);
  const next = all.map((a) => {
    if (alertId !== undefined) {
      return a.id === alertId ? { ...a, seen: true } : a;
    }
    if (league) {
      return a.league === league ? { ...a, seen: true } : a;
    }
    return { ...a, seen: true };
  });
  saveDevJson(DEV_ALERTS_KEY, next);
}

export async function deleteLiveAlert(alertId: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("live_alerts_delete", { alertId });
    return;
  }
  const next = loadDevJson<LiveSearchAlertRecord[]>(DEV_ALERTS_KEY, []).filter(
    (a) => a.id !== alertId,
  );
  saveDevJson(DEV_ALERTS_KEY, next);
}

export async function clearLiveAlerts(league?: string): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("live_alerts_clear", { league: league ?? null });
    return;
  }
  if (!league) {
    saveDevJson(DEV_ALERTS_KEY, []);
  } else {
    const next = loadDevJson<LiveSearchAlertRecord[]>(DEV_ALERTS_KEY, []).filter(
      (a) => a.league !== league,
    );
    saveDevJson(DEV_ALERTS_KEY, next);
  }
}

// ---------------------------------------------------------------------------
// Pure Local Serializer / Parser / Auto-Relax (Mirrors Rust `query_builder.rs`)
// ---------------------------------------------------------------------------

function normalizeGroupType(raw: string): StatCombinatorType {
  const low = raw.trim().toLowerCase();
  if (low === "not" || low === "if" || low === "count" || low === "weight" || low === "weight2") {
    return low;
  }
  return "and";
}

export function serializeComplexQueryLocal(doc: ComplexQueryDocument): Record<string, unknown> {
  const query: Record<string, unknown> = { ...(doc.extraQueryFields ?? {}) };
  query.status = { option: doc.status || "available" };
  if (doc.name?.trim()) query.name = doc.name.trim();
  if (doc.typeName?.trim()) {
    const disc = doc.typeDiscriminator?.trim();
    query.type = disc ? { option: doc.typeName.trim(), discriminator: disc } : doc.typeName.trim();
  }
  if (doc.term?.trim()) query.term = doc.term.trim();

  const filters: Record<string, unknown> = {};
  for (const [groupId, grp] of Object.entries(doc.filters ?? {})) {
    if (groupId === "status_filters") continue;
    const inner: Record<string, unknown> = {};
    for (const [fieldId, fv] of Object.entries(grp.filters ?? {})) {
      const fObj: Record<string, unknown> = {};
      if (fv.min !== null && fv.min !== undefined && Number.isFinite(fv.min)) fObj.min = fv.min;
      if (fv.max !== null && fv.max !== undefined && Number.isFinite(fv.max)) fObj.max = fv.max;
      if (fv.option && fv.option.trim()) fObj.option = fv.option.trim();
      if (fv.input && fv.input.trim()) fObj.input = fv.input.trim();
      if (Object.keys(fObj).length > 0) inner[fieldId] = fObj;
    }
    if (Object.keys(inner).length > 0) {
      filters[groupId] = { disabled: Boolean(grp.disabled), filters: inner };
    }
  }
  if (Object.keys(filters).length > 0) query.filters = filters;

  const statsOut: Record<string, unknown>[] = [];
  for (const g of doc.stats ?? []) {
    const gtype = normalizeGroupType(g.type);
    const rows = g.filters
      .filter((r) => r.id.trim().length > 0)
      .map((r) => {
        const val: Record<string, unknown> = {};
        if (r.min !== null && r.min !== undefined && Number.isFinite(r.min)) val.min = r.min;
        if (r.max !== null && r.max !== undefined && Number.isFinite(r.max)) val.max = r.max;
        if (gtype === "weight" || gtype === "weight2") {
          val.weight =
            r.weight !== null && r.weight !== undefined && Number.isFinite(r.weight)
              ? r.weight
              : 1;
        }
        if (r.option !== null && r.option !== undefined) val.option = r.option;
        return {
          id: r.id.trim(),
          ...(Object.keys(val).length > 0 ? { value: val } : {}),
          disabled: Boolean(r.disabled),
        };
      });

    if (rows.length === 0 && statsOut.length > 0) continue;
    const grpObj: Record<string, unknown> = { type: gtype, filters: rows };
    if (gtype === "count" || gtype === "weight" || gtype === "weight2") {
      const gval: Record<string, number> = {};
      if (g.min !== null && g.min !== undefined && Number.isFinite(g.min)) gval.min = g.min;
      if (g.max !== null && g.max !== undefined && Number.isFinite(g.max)) gval.max = g.max;
      if (Object.keys(gval).length > 0) grpObj.value = gval;
    }
    if (g.disabled) grpObj.disabled = true;
    statsOut.push(grpObj);
  }
  if (statsOut.length === 0) {
    statsOut.push({ type: "and", filters: [] });
  }
  query.stats = statsOut;

  const sort = Object.keys(doc.sort ?? {}).length > 0 ? doc.sort : { price: "asc" };
  return { query, sort };
}

export function parseTrade2RawJsonLocal(raw: string): ComplexQueryDocument {
  return unwrapLocalQueryEnvelope(raw).doc;
}

function parseTrade2RawJsonInner(raw: string): ComplexQueryDocument {
  const trimmed = raw.trim();
  if (!trimmed) throw new Error("Trade JSON payload is empty.");
  let parsed: Record<string, unknown>;
  try {
    parsed = JSON.parse(trimmed) as Record<string, unknown>;
  } catch (err) {
    throw new Error(`Invalid JSON syntax: ${err instanceof Error ? err.message : String(err)}`);
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Trade JSON root must be an object.");
  }

  const queryObj =
    parsed.query && typeof parsed.query === "object" && !Array.isArray(parsed.query)
      ? (parsed.query as Record<string, unknown>)
      : parsed;

  const statusObj = queryObj.status as Record<string, unknown> | string | undefined;
  const status =
    typeof statusObj === "string"
      ? statusObj
      : typeof statusObj?.option === "string"
        ? statusObj.option
        : "available";

  const extractStr = (v: unknown): string | null => {
    if (typeof v === "string" && v.trim()) return v.trim();
    if (v && typeof v === "object" && typeof (v as Record<string, unknown>).option === "string") {
      const opt = ((v as Record<string, unknown>).option as string).trim();
      return opt || null;
    }
    return null;
  };

  const toNum = (v: unknown): number | null => {
    if (typeof v === "number" && Number.isFinite(v)) return v;
    if (typeof v === "string" && v.trim() !== "") {
      const n = Number(v);
      return Number.isFinite(n) ? n : null;
    }
    return null;
  };

  const filters: Record<string, ComplexFilterGroup> = {};
  const rawFilters = queryObj.filters as Record<string, Record<string, unknown>> | undefined;
  if (rawFilters && typeof rawFilters === "object") {
    for (const [gid, gval] of Object.entries(rawFilters)) {
      if (!gval || typeof gval !== "object") continue;
      const innerRaw = gval.filters as Record<string, Record<string, unknown>> | undefined;
      const inner: Record<string, ComplexFilterValue> = {};
      if (innerRaw && typeof innerRaw === "object") {
        for (const [fid, fval] of Object.entries(innerRaw)) {
          if (!fval || typeof fval !== "object") continue;
          const fv: ComplexFilterValue = {};
          const min = toNum(fval.min);
          const max = toNum(fval.max);
          if (min !== null) fv.min = min;
          if (max !== null) fv.max = max;
          if (fval.option !== undefined && fval.option !== null && String(fval.option).trim()) {
            fv.option = String(fval.option).trim();
          }
          if (typeof fval.input === "string" && fval.input.trim()) {
            fv.input = fval.input.trim();
          }
          if (Object.keys(fv).length > 0) inner[fid] = fv;
        }
      }
      if (Object.keys(inner).length > 0) {
        filters[gid] = { disabled: Boolean(gval.disabled), filters: inner };
      }
    }
  }

  const stats: ComplexStatGroup[] = [];
  if (Array.isArray(queryObj.stats)) {
    for (const g of queryObj.stats as Record<string, unknown>[]) {
      if (!g || typeof g !== "object") continue;
      const gtype = normalizeGroupType(typeof g.type === "string" ? g.type : "and");
      const gval = g.value as Record<string, unknown> | undefined;
      const rows = Array.isArray(g.filters)
        ? (g.filters as Record<string, unknown>[])
            .filter((r) => typeof r?.id === "string" && r.id.trim().length > 0)
            .map((r) => {
              const rv = r.value as Record<string, unknown> | undefined;
              const rawOpt = rv && "option" in rv ? rv.option : undefined;
              return {
                id: (r.id as string).trim(),
                min: toNum(rv?.min),
                max: toNum(rv?.max),
                weight: toNum(rv?.weight),
                option: rawOpt !== undefined && rawOpt !== null ? rawOpt : undefined,
                disabled: Boolean(r.disabled),
              };
            })
        : [];
      stats.push({
        type: gtype,
        min: toNum(gval?.min),
        max: toNum(gval?.max),
        disabled: Boolean(g.disabled),
        filters: rows,
      });
    }
  }
  if (stats.length === 0) {
    stats.push({ type: "and", min: null, max: null, disabled: false, filters: [] });
  }

  const sortRaw = parsed.sort as Record<string, unknown> | undefined;
  const sort: Record<string, string> = {};
  if (sortRaw && typeof sortRaw === "object") {
    for (const [k, v] of Object.entries(sortRaw)) {
      if (typeof v === "string") sort[k] = v.toLowerCase();
    }
  }
  if (Object.keys(sort).length === 0) sort.price = "asc";

  const extraQueryFields: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(queryObj)) {
    if (!["status", "name", "type", "term", "filters", "stats", "sort"].includes(k)) {
      extraQueryFields[k] = v;
    }
  }

  const extractTypeAndDisc = (v: unknown): { typeName: string | null; disc: string | null } => {
    if (typeof v === "string" && v.trim()) return { typeName: v.trim(), disc: null };
    if (v && typeof v === "object" && !Array.isArray(v)) {
      const o = v as Record<string, unknown>;
      const opt = typeof o.option === "string" && o.option.trim() ? o.option.trim() : null;
      const disc =
        typeof o.discriminator === "string" && o.discriminator.trim()
          ? o.discriminator.trim()
          : null;
      return { typeName: opt, disc };
    }
    return { typeName: null, disc: null };
  };
  const parsedType = extractTypeAndDisc(queryObj.type);

  return {
    status,
    name: extractStr(queryObj.name),
    typeName: parsedType.typeName,
    typeDiscriminator: parsedType.disc,
    term: extractStr(queryObj.term),
    filters,
    stats,
    sort,
    extraQueryFields,
  };
}

export function computeAutoRelaxLocal(
  doc: ComplexQueryDocument,
  relaxPct = 10,
): AutoRelaxResult {
  const clamped = Math.max(1, Math.min(50, relaxPct));
  const frac = clamped / 100;
  const relaxed: ComplexQueryDocument = JSON.parse(JSON.stringify(doc)) as ComplexQueryDocument;
  const changes: AutoRelaxChange[] = [];

  const relaxPosMin = (old: number) => {
    if (Number.isInteger(old)) {
      const floored = Math.max(0, Math.floor(old * (1 - frac)));
      return old >= 2 && floored === old ? old - 1 : floored;
    }
    return Math.max(0, relaxFilterMin(old, frac));
  };

  for (const [gid, grp] of Object.entries(relaxed.filters ?? {})) {
    if (grp.disabled || gid === "trade_filters" || gid === "req_filters" || gid === "status_filters") {
      continue;
    }
    for (const [fid, fv] of Object.entries(grp.filters ?? {})) {
      if (fv.min !== null && fv.min !== undefined && fv.min > 0) {
        const next = relaxPosMin(fv.min);
        if (next !== fv.min) {
          changes.push({
            path: `filters.${gid}.${fid}.min`,
            label: `${fid} (min)`,
            before: fv.min,
            after: next,
          });
          fv.min = next;
        }
      }
      if (fv.max !== null && fv.max !== undefined && fv.max > 0) {
        const next = relaxFilterMax(fv.max, frac);
        if (next !== fv.max) {
          changes.push({
            path: `filters.${gid}.${fid}.max`,
            label: `${fid} (max)`,
            before: fv.max,
            after: next,
          });
          fv.max = next;
        }
      }
    }
  }

  relaxed.stats.forEach((grp, gIdx) => {
    if (grp.disabled || grp.type === "not") return;
    let innerChanged = 0;
    grp.filters.forEach((row, rIdx) => {
      if (row.disabled || !row.id.trim()) return;
      if (row.min !== null && row.min !== undefined) {
        const next = row.min > 0 ? relaxPosMin(row.min) : row.min < 0 ? relaxFilterMin(row.min, frac) : 0;
        if (next !== row.min) {
          innerChanged += 1;
          changes.push({
            path: `stats.${gIdx}.filters.${rIdx}.min`,
            label: `Group #${gIdx + 1} · ${row.id} (min)`,
            before: row.min,
            after: next,
          });
          row.min = next;
        }
      }
      if (row.max !== null && row.max !== undefined) {
        const next = relaxFilterMax(row.max, frac);
        if (next !== row.max) {
          innerChanged += 1;
          changes.push({
            path: `stats.${gIdx}.filters.${rIdx}.max`,
            label: `Group #${gIdx + 1} · ${row.id} (max)`,
            before: row.max,
            after: next,
          });
          row.max = next;
        }
      }
    });
    if ((grp.type === "weight" || grp.type === "weight2") && grp.min && grp.min > 0) {
      const next = relaxPosMin(grp.min);
      if (next !== grp.min) {
        changes.push({
          path: `stats.${gIdx}.value.min`,
          label: `Weight Group #${gIdx + 1} Min Sum`,
          before: grp.min,
          after: next,
        });
        grp.min = next;
      }
    } else if (grp.type === "count" && innerChanged === 0 && grp.min && grp.min > 1) {
      const next = Math.max(1, Math.floor(grp.min - 1));
      if (next !== grp.min) {
        changes.push({
          path: `stats.${gIdx}.value.min`,
          label: `Count Group #${gIdx + 1} Min Match`,
          before: grp.min,
          after: next,
        });
        grp.min = next;
      }
    }
  });

  return { relaxPct: clamped, relaxedQuery: relaxed, changes };
}

// ---------------------------------------------------------------------------
// Dev Browser Preview Live Bridge (100% Real PoE 2 Schemas & Live Trade2 API)
// ---------------------------------------------------------------------------

const devCatalogPromises = new Map<ClientLocale, Promise<TradeCatalogPayload>>();

function ensureDevCatalog(force = false, locale: ClientLocale = "en"): Promise<TradeCatalogPayload> {
  if (!force) {
    const existing = devCatalogPromises.get(locale);
    if (existing) return existing;
  } else {
    devCatalogPromises.delete(locale);
  }
  const q = `?locale=${encodeURIComponent(locale)}${force ? "&force=1" : ""}`;
  const promise = (async () => {
    const [filtersRes, statsRes, itemsRes] = await Promise.all([
      fetch(`/ev-dev-trade-static/filters${q}`),
      fetch(`/ev-dev-trade-static/stats${q}`),
      fetch(`/ev-dev-trade-static/items${q}`),
    ]);
    if (!filtersRes.ok || !statsRes.ok || !itemsRes.ok) {
      throw new Error(`Incomplete trade catalog for '${locale}'.`);
    }

    const filters: TradeFilterGroupSchema[] = [];
    if (filtersRes.ok) {
      const fj = (await filtersRes.json()) as {
        result?: {
          id: string;
          title?: string;
          filters?: {
            id: string;
            text?: string;
            minMax?: boolean;
            fullSpan?: boolean;
            input?: { placeholder?: string };
            option?: { options?: { id?: unknown; text?: string }[] };
          }[];
        }[];
      };
      for (const grp of fj.result ?? []) {
        filters.push({
          id: grp.id,
          title: grp.title ?? "",
          filters: (grp.filters ?? []).map((f) => ({
            id: f.id,
            text: f.text ?? "",
            minMax: Boolean(f.minMax),
            fullSpan: Boolean(f.fullSpan),
            inputPlaceholder: f.input?.placeholder ?? null,
            options: (f.option?.options ?? []).map((o) => ({
              id: o.id === null || o.id === undefined ? null : String(o.id),
              text: o.text ?? "",
            })),
          })),
        });
      }
    }

    const stats: TradeCatalogStat[] = [];
    const statIndexById = new Map<string, number>();
    if (statsRes.ok) {
      const sj = (await statsRes.json()) as {
        result?: {
          id: string;
          entries?: {
            id: string;
            text: string;
            option?: { options?: { id: string | number; text: string }[] };
          }[];
        }[];
      };
      for (const grp of sj.result ?? []) {
        const g = grp.id.toLowerCase() === "augment" ? "rune" : grp.id.toLowerCase();
        for (const e of grp.entries ?? []) {
          const id = (e.id ?? "").trim();
          const text = (e.text ?? "").replace(/\r\n/g, "\n").trim();
          if (!id || !text) continue;
          const existingPos = statIndexById.get(id);
          if (existingPos !== undefined) {
            const cur = stats[existingPos];
            if (cur.text !== text && !(cur.aliases ?? []).includes(text)) {
              cur.aliases = [...(cur.aliases ?? []), text];
            }
            continue;
          }
          const options = (e.option?.options ?? [])
            .filter((o) => (typeof o.id === "string" || typeof o.id === "number") && typeof o.text === "string")
            .map((o) => ({ id: o.id, text: o.text }));
          const hashCount = (text.match(/#/g) ?? []).length;
          const isTextCapture = isHeadhunterStealingEnchantId(id) && hashCount === 1;
          const valueCapability = isTextCapture
            ? "presenceOnly"
            : options.length > 0
              ? hashCount > 1
                ? "numericAndOption"
                : "optionOnly"
              : hashCount > 0
                ? "numeric"
                : "presenceOnly";
          statIndexById.set(id, stats.length);
          stats.push({
            id,
            text,
            group: g,
            aliases: [],
            valueCapability,
            isInternalDnt: isInternalDntStatText(text),
            options,
          });
        }
      }
    }

    const items: TradeCatalogItem[] = [];
    const seen = new Set<string>();
    let baseCount = 0;
    let uniqueCount = 0;
    if (itemsRes.ok) {
      const ij = (await itemsRes.json()) as {
        result?: {
          id: string;
          label?: string;
          entries?: {
            type?: string;
            name?: string;
            disc?: string;
            flags?: { unique?: boolean };
          }[];
        }[];
      };
      for (const grp of ij.result ?? []) {
        for (const e of grp.entries ?? []) {
          const base = (e.type ?? "").trim();
          if (!base) continue;
          const isUnique = Boolean(e.flags?.unique && e.name);
          const disc = typeof e.disc === "string" && e.disc.trim() ? e.disc.trim() : null;
          const key = `${isUnique ? "u" : "b"}::${(e.name ?? "").toLowerCase()}::${base.toLowerCase()}::${(disc ?? "").toLowerCase()}`;
          if (seen.has(key)) continue;
          seen.add(key);
          if (isUnique) uniqueCount += 1;
          else baseCount += 1;
          items.push({
            baseType: base,
            name: isUnique ? e.name!.trim() : null,
            disc,
            tradeCategory: grp.id.toLowerCase(),
            groupLabel: grp.label || grp.id,
            isUnique,
          });
        }
      }
    }

    if (stats.length === 0 || filters.length === 0 || items.length === 0) {
      throw new Error(`Empty trade catalog for '${locale}'.`);
    }

    const now = Math.floor(Date.now() / 1000);
    return {
      status: {
        statsLoaded: stats.length > 0,
        itemsLoaded: items.length > 0,
        filtersLoaded: filters.length > 0,
        statCount: stats.length,
        baseTypeCount: baseCount,
        uniqueCount,
        filterGroupCount: filters.length,
        statsFetchedAt: stats.length > 0 ? now : null,
        itemsFetchedAt: items.length > 0 ? now : null,
        filtersFetchedAt: filters.length > 0 ? now : null,
      },
      filters,
      stats,
      items,
    };
  })().catch((err) => {
    if (devCatalogPromises.get(locale) === promise) {
      devCatalogPromises.delete(locale);
    }
    throw err;
  });
  devCatalogPromises.set(locale, promise);
  return promise;
}

function hasActiveWeight(doc: ComplexQueryDocument): boolean {
  return doc.stats.some(
    (g) =>
      !g.disabled &&
      (g.type === "weight" || g.type === "weight2") &&
      g.filters.some((f) => !f.disabled && f.id.trim().length > 0),
  );
}

export interface DevWeightedScoreEvaluation {
  primaryScore: number | null;
  primarySource: "server_sum" | "local_computed" | "unavailable" | null;
  groupScores: ListingGroupScore[];
}

function round2Ts(v: number): number {
  return Math.round(v * 100) / 100;
}

function stripSingleStatPrefixTs(raw: string): string {
  const t = raw.trim();
  return t.startsWith("stat.") ? t.slice(5) : t;
}

function parseSignedSumFromTextTs(raw: string, decimalComma: boolean): number | null {
  const stripped = normalizePoe2BracketMarkup(raw) ?? raw;
  const idx = stripped.toLowerCase().indexOf("sum:");
  if (idx < 0) return null;
  const after = stripped.slice(idx + 4).trimStart();
  let token = "";
  for (let i = 0; i < after.length; i += 1) {
    const ch = after[i];
    if (i === 0 && (ch === "-" || ch === "+")) {
      token += ch;
    } else if (ch >= "0" && ch <= "9") {
      token += ch;
    } else if (ch === "." || (decimalComma && ch === ",")) {
      token += ".";
    } else if (token.length > 0) {
      break;
    } else {
      return null;
    }
  }
  if (!token || token === "-" || token === "+") return null;
  const v = Number(token);
  return Number.isFinite(v) ? round2Ts(v) : null;
}

function parseOfficialSumsTs(
  item: Record<string, unknown>,
  decimalComma: boolean,
): { ordinal: number | null; value: number }[] {
  const out: { ordinal: number | null; value: number }[] = [];
  if (!Array.isArray(item.pseudoMods)) return out;
  for (const entry of item.pseudoMods) {
    if (typeof entry === "string") {
      const v = parseSignedSumFromTextTs(entry, decimalComma);
      if (v !== null) out.push({ ordinal: null, value: v });
    } else if (entry && typeof entry === "object" && !Array.isArray(entry)) {
      const o = entry as Record<string, unknown>;
      if (typeof o.domain === "string" && o.domain.trim().toLowerCase() !== "pseudo") continue;
      const hashRaw =
        typeof o.hash === "string" ? o.hash : typeof o.id === "string" ? o.id : "";
      const ordMatch = /^statgroup\.(\d+)$/.exec(hashRaw.trim());
      const ordinal = ordMatch ? Number(ordMatch[1]) : null;
      const txt =
        typeof o.description === "string"
          ? o.description
          : typeof o.text === "string"
            ? o.text
            : typeof o.line === "string"
              ? o.line
              : "";
      const v = parseSignedSumFromTextTs(txt, decimalComma);
      if (v !== null) out.push({ ordinal, value: v });
    }
  }
  return out;
}

function extractObjectFlagDomainTs(o: Record<string, unknown>): string | null {
  const flags =
    o.flags && typeof o.flags === "object" && !Array.isArray(o.flags)
      ? (o.flags as Record<string, unknown>)
      : null;
  const has = (k: string) => Boolean(flags?.[k] === true || o[k] === true);
  if (has("fractured")) return "fractured";
  if (has("desecrated")) return "desecrated";
  if (has("crafted")) return "crafted";
  if (has("rune") || has("augment")) return "rune";
  if (has("enchant")) return "enchant";
  if (has("implicit")) return "implicit";
  return null;
}

function extractScalarCheckedTs(
  statId: string,
  modText: string,
  statsIndex: DevStatsIndex | null | undefined,
  decimalComma: boolean,
): number | null {
  const unbracketed = normalizePoe2BracketMarkup(modText);
  if (unbracketed === null) return null;
  return statsIndex
    ? extractDevScalarForStatId(statsIndex, statId, unbracketed, decimalComma)
    : extractStrictUnindexedScalarTs(unbracketed, decimalComma);
}

export function computeDevWeightedScores(
  entry: Record<string, unknown>,
  doc: ComplexQueryDocument,
  statsIndex?: DevStatsIndex | null,
  decimalComma = false,
): DevWeightedScoreEvaluation {
  const activeGroups: { gIdx: number; grp: ComplexStatGroup }[] = [];
  (doc.stats ?? []).forEach((grp, gIdx) => {
    if (
      !grp.disabled &&
      (grp.type === "weight" || grp.type === "weight2") &&
      (grp.filters ?? []).some((r) => !r.disabled && r.id.trim().length > 0)
    ) {
      activeGroups.push({ gIdx, grp });
    }
  });
  if (activeGroups.length === 0) {
    return { primaryScore: null, primarySource: null, groupScores: [] };
  }

  const item = entry.item as Record<string, unknown> | undefined;
  if (!item || typeof item !== "object") {
    return {
      primaryScore: null,
      primarySource: "unavailable",
      groupScores: activeGroups.map(({ gIdx }, ord) => ({
        groupIndex: gIdx,
        activeWeightOrdinal: ord,
        score: null,
        source: "unavailable",
        serverSum: null,
        localItemTotal: null,
        hasStackedOverlap: false,
      })),
    };
  }

  const officialSums = parseOfficialSumsTs(item, decimalComma);
  let unambiguousSingleSum: number | null = null;
  if (activeGroups.length === 1) {
    const distinct: number[] = [];
    for (const s of officialSums) {
      if (!distinct.some((x) => Math.abs(x - s.value) < 1e-9)) distinct.push(s.value);
    }
    if (distinct.length === 1) unambiguousSingleSum = distinct[0];
  }

  const MOD_ARRAYS: [string, string][] = [
    ["explicit", "explicitMods"],
    ["implicit", "implicitMods"],
    ["enchant", "enchantMods"],
    ["rune", "runeMods"],
    ["rune", "augmentMods"],
    ["fractured", "fracturedMods"],
    ["desecrated", "desecratedMods"],
    ["crafted", "craftedMods"],
    ["sanctum", "sanctumMods"],
    ["skill", "skillMods"],
  ];

  let hasAnyModArray = false;
  let hasAnyObjectEntries = false;
  let objectConflict = false;
  const objectDomainsPresent = new Set<string>();
  const rawObjects: {
    dom: string;
    statId: string;
    desc: string;
    isWrappedInExplicit: boolean;
  }[] = [];
  const legacyStringsByDomain: Record<string, (string | null)[]> = {};

  for (const [normDom, key] of MOD_ARRAYS) {
    const arr = item[key];
    if (!Array.isArray(arr)) continue;
    hasAnyModArray = true;
    let sawObj = false;
    let sawStr = false;
    for (const elem of arr) {
      if (elem && typeof elem === "object" && !Array.isArray(elem)) {
        sawObj = true;
        hasAnyObjectEntries = true;
        const o = elem as Record<string, unknown>;
        const explicitDom =
          typeof o.domain === "string" && o.domain.trim()
            ? normalizeDomainAlias(o.domain)
            : null;
        const flagDom = extractObjectFlagDomainTs(o);
        const rawHash =
          typeof o.hash === "string"
            ? stripSingleStatPrefixTs(o.hash)
            : typeof o.id === "string"
              ? stripSingleStatPrefixTs(o.id)
              : "";
        const hashParts = rawHash ? splitStatDomainAndSuffix(rawHash) : null;
        const hashDom = hashParts ? normalizeDomainAlias(hashParts[0]) : null;
        const rawDesc =
          typeof o.description === "string"
            ? o.description
            : typeof o.text === "string"
              ? o.text
              : typeof o.line === "string"
                ? o.line
                : "";
        const normDesc = normalizePoe2BracketMarkup(rawDesc);
        if (normDesc === null) {
          objectConflict = true;
          continue;
        }
        if (explicitDom && hashDom && explicitDom !== hashDom) {
          objectConflict = true;
          continue;
        }
        if (flagDom && hashDom && flagDom !== hashDom) {
          objectConflict = true;
          continue;
        }
        const resolvedDom = explicitDom ?? flagDom ?? hashDom ?? normDom;
        if (normDom !== "explicit" && resolvedDom !== normDom) {
          objectConflict = true;
          continue;
        }
        objectDomainsPresent.add(resolvedDom);
        rawObjects.push({
          dom: resolvedDom,
          statId: rawHash,
          desc: normDesc,
          isWrappedInExplicit: key === "explicitMods" && resolvedDom !== "explicit",
        });
      } else if (typeof elem === "string") {
        sawStr = true;
      }
    }
    if (sawStr || (!sawObj && arr.length === 0)) {
      const indexed = extractIndexedDevModStrings(arr);
      if (!legacyStringsByDomain[normDom] || legacyStringsByDomain[normDom].length === 0) {
        legacyStringsByDomain[normDom] = indexed;
      }
    }
  }

  // Deduplicate mirrored subtype wrappers vs dedicated arrays, preserving genuine duplicate lines
  const dedicatedCounts = new Map<string, number>();
  for (const obj of rawObjects) {
    if (!obj.isWrappedInExplicit && obj.dom !== "explicit" && obj.statId) {
      const k = `${obj.dom}\0${obj.statId}\0${obj.desc}`;
      dedicatedCounts.set(k, (dedicatedCounts.get(k) ?? 0) + 1);
    }
  }
  const dedupedObjects: { dom: string; statId: string; desc: string }[] = [];
  for (const obj of rawObjects) {
    if (obj.isWrappedInExplicit && obj.statId) {
      const k = `${obj.dom}\0${obj.statId}\0${obj.desc}`;
      const rem = dedicatedCounts.get(k) ?? 0;
      if (rem > 0) {
        dedicatedCounts.set(k, rem - 1);
        continue;
      }
    }
    dedupedObjects.push({ dom: obj.dom, statId: obj.statId, desc: obj.desc });
  }

  const hashesObj = (item.extended as Record<string, unknown> | undefined)?.hashes as
    | Record<string, unknown>
    | undefined;
  const hasHashes = Boolean(hashesObj && typeof hashesObj === "object" && !Array.isArray(hashesObj));

  const groupScores: ListingGroupScore[] = [];

  for (let ord = 0; ord < activeGroups.length; ord += 1) {
    const { gIdx, grp } = activeGroups[ord];
    const analysis = analyzeWeightedGroup(grp);
    const hasStackedOverlap = analysis.overlaps.length > 0;
    const serverSum = activeGroups.length === 1 ? unambiguousSingleSum : null;

    const localEval = evaluateSingleWeightGroupLocallyTs(
      grp,
      analysis.duplicateEnabledIds,
      hasAnyModArray,
      hasAnyObjectEntries,
      objectConflict,
      dedupedObjects,
      objectDomainsPresent,
      legacyStringsByDomain,
      hasHashes ? hashesObj! : null,
      statsIndex,
      decimalComma,
    );

    let score: number | null;
    let source: "server_sum" | "local_computed" | "unavailable";
    let localItemTotal: number | null;
    if (serverSum !== null) {
      score = serverSum;
      source = "server_sum";
      localItemTotal = localEval ? localEval.unstacked : null;
    } else if (localEval !== null) {
      score = localEval.weighted;
      source = "local_computed";
      localItemTotal = localEval.unstacked;
    } else {
      score = null;
      source = "unavailable";
      localItemTotal = null;
    }

    groupScores.push({
      groupIndex: gIdx,
      activeWeightOrdinal: ord,
      score,
      source,
      serverSum,
      localItemTotal,
      hasStackedOverlap,
    });
  }

  let primaryScore: number | null = null;
  let primarySource: "server_sum" | "local_computed" | "unavailable" | null = "unavailable";
  if (groupScores.length === 1) {
    primaryScore = groupScores[0].score;
    primarySource = groupScores[0].source as "server_sum" | "local_computed" | "unavailable";
  } else {
    const sortKey = Object.keys(doc.sort ?? {}).find((k) => k.startsWith("statgroup."));
    const ord = sortKey ? Number(sortKey.slice("statgroup.".length)) : NaN;
    if (Number.isInteger(ord) && ord >= 0 && ord < groupScores.length) {
      primaryScore = groupScores[ord].score;
      primarySource = groupScores[ord].source as "server_sum" | "local_computed" | "unavailable";
    }
  }

  return { primaryScore, primarySource, groupScores };
}

function evaluateSingleWeightGroupLocallyTs(
  grp: ComplexStatGroup,
  duplicateEnabledIds: string[],
  hasAnyModArray: boolean,
  hasAnyObjectEntries: boolean,
  objectConflict: boolean,
  dedupedObjects: { dom: string; statId: string; desc: string }[],
  objectDomainsPresent: Set<string>,
  legacyStringsByDomain: Record<string, (string | null)[]>,
  hashesObj: Record<string, unknown> | null,
  statsIndex: DevStatsIndex | null | undefined,
  decimalComma: boolean,
): { weighted: number; unstacked: number } | null {
  if (duplicateEnabledIds.length > 0 || objectConflict) return null;
  if (!hasAnyModArray && !hashesObj) return null;

  const weights = new Map<string, number>();
  for (const r of grp.filters ?? []) {
    if (r.disabled) continue;
    const sid = r.id.trim();
    if (!sid) continue;
    if (
      (r.min !== null && r.min !== undefined) ||
      (r.max !== null && r.max !== undefined) ||
      (r.option !== null && r.option !== undefined)
    ) {
      return null;
    }
    const w = typeof r.weight === "number" && Number.isFinite(r.weight) ? r.weight : 1;
    if (isHeadhunterStealingEnchantId(sid) || sid.startsWith("pseudo.")) return null;
    if (statsIndex && !isDevStatSupportedForWeightedScore(statsIndex, sid)) return null;
    weights.set(sid, w);
  }
  if (weights.size === 0) return null;

  const statRelevant = (domain: string, statId: string): boolean => {
    if (weights.has(statId)) return true;
    if (isInclusiveExplicitDomain(domain)) {
      const parts = splitStatDomainAndSuffix(statId);
      if (parts && weights.has(`explicit.${parts[1]}`)) return true;
    }
    return false;
  };

  const resolvedMods: { domain: string; statId: string; scalar: number }[] = [];
  const objectResolvedStatIds = new Set<string>();

  for (const obj of dedupedObjects) {
    if (!obj.statId || !statRelevant(obj.dom, obj.statId)) continue;
    const val = extractScalarCheckedTs(obj.statId, obj.desc, statsIndex, decimalComma);
    if (val === null || !Number.isFinite(val)) return null;
    resolvedMods.push({ domain: obj.dom, statId: obj.statId, scalar: val });
    objectResolvedStatIds.add(`${obj.dom}\0${obj.statId}`);
  }

  if (hashesObj) {
    const seenLegacyRefs = new Set<string>();
    for (const [gk, pairsRaw] of Object.entries(hashesObj)) {
      if (!Array.isArray(pairsRaw)) continue;
      const normDom = normalizeDomainAlias(gk);
      if (hasAnyObjectEntries && objectDomainsPresent.has(normDom)) continue;
      for (const pair of pairsRaw) {
        if (!Array.isArray(pair) || pair.length < 2) return null;
        const rawSid = pair[0];
        if (typeof rawSid !== "string") continue;
        const sid = stripSingleStatPrefixTs(rawSid);
        if (!statRelevant(normDom, sid)) continue;
        if (objectResolvedStatIds.has(`${normDom}\0${sid}`)) continue;
        const mods = legacyStringsByDomain[normDom];
        const idxField = pair[1];
        if (idxField === null) {
          if (!mods) return null;
          const validated: number[] = [];
          for (const line of mods) {
            if (line === null) continue;
            const v = extractScalarCheckedTs(sid, line, statsIndex, decimalComma);
            if (v !== null && Number.isFinite(v)) validated.push(v);
          }
          if (validated.length !== 1) return null;
          resolvedMods.push({ domain: normDom, statId: sid, scalar: validated[0] });
          continue;
        }
        if (!Array.isArray(idxField) || !mods) return null;
        for (const iv of idxField) {
          if (typeof iv !== "number" || !Number.isInteger(iv) || iv < 0 || iv >= mods.length) {
            return null;
          }
          const refKey = `${normDom}\0${sid}\0${iv}`;
          if (seenLegacyRefs.has(refKey)) continue;
          seenLegacyRefs.add(refKey);
          const txt = mods[iv];
          if (txt === null) return null;
          const val = extractScalarCheckedTs(sid, txt, statsIndex, decimalComma);
          if (val === null || !Number.isFinite(val)) return null;
          resolvedMods.push({ domain: normDom, statId: sid, scalar: val });
        }
      }
    }
  }

  let weighted = 0;
  let unstacked = 0;
  for (const rm of resolvedMods) {
    const directW = weights.get(rm.statId) ?? 0;
    let inclusiveW = 0;
    if (isInclusiveExplicitDomain(rm.domain)) {
      const parts = splitStatDomainAndSuffix(rm.statId);
      if (parts) inclusiveW = weights.get(`explicit.${parts[1]}`) ?? 0;
    }
    const effW = directW + inclusiveW;
    weighted += rm.scalar * effW;
    if (effW !== 0 || directW !== 0 || inclusiveW !== 0) {
      unstacked += rm.scalar;
    }
  }

  return { weighted: round2Ts(weighted), unstacked: round2Ts(unstacked) };
}

export function computeDevWeightedScore(
  entry: Record<string, unknown>,
  doc: ComplexQueryDocument,
  statsIndex?: DevStatsIndex | null,
  decimalComma = false,
): number | null {
  return computeDevWeightedScores(entry, doc, statsIndex, decimalComma).primaryScore;
}

function extractStrictUnindexedScalarTs(txt: string, decimalComma: boolean): number | null {
  const nums = extractNumbers(txt, decimalComma);
  if (nums.length === 0) return null;
  if (nums.length === 1) return nums[0];
  if (nums.length === 2) {
    const low = txt.toLowerCase();
    const re = decimalComma
      ? /[+-]?\d+(?:[.,]\d+)?%?/g
      : /[+-]?\d+(?:\.\d+)?%?/g;
    const matches = [...low.matchAll(re)];
    if (matches.length === 2 && matches[0].index !== undefined && matches[1].index !== undefined) {
      const between = low
        .slice(matches[0].index + matches[0][0].length, matches[1].index)
        .trim();
      if (between === "to" || between === "-" || between === "–") {
        return (nums[0] + nums[1]) / 2;
      }
    }
  }
  return null;
}

async function devExecuteComplexQuery(
  req: ComplexQuerySearchRequest,
): Promise<ComplexQuerySearchResponse> {
  const sourceLocale = req.sourceLocale ?? "en";
  const origin = globalTrade2SearchOriginForLocale(sourceLocale);
  if (!origin) {
    throw new Error(
      unsupportedSearchMessage(sourceLocale) ??
        "Complex Query cannot search this game language on the global league.",
    );
  }
  validateComplexQueryDocumentLocal(req.query);

  const payload = serializeComplexQueryLocal(req.query);
  const queryJson = JSON.stringify(payload);
  const encLeague = encodeURIComponent(req.league);
  const localeParam = encodeURIComponent(sourceLocale);
  const weighted = hasActiveWeight(req.query);

  // Enforce consistent no-unauth-weight preflight in standalone browser preview (no GGG cookies).
  if (weighted) {
    const cleanOrigin = origin.replace(/\/+$/, "");
    const publicFallback = `${cleanOrigin}/trade2/search/poe2/${encLeague}`;
    return {
      league: req.league,
      queryId: "",
      tradeUrl: buildSafeTradeSiteUrlForLocale(req.league, publicFallback, queryJson, sourceLocale),
      totalMatches: 0,
      fetchedCount: 0,
      stats: computeDevStats([], null),
      listings: [],
      queryJson,
      hasWeightedGroups: weighted,
      requiresAuthHint: true,
      warning:
        "Connect your GGG account in Settings to run Weighted Sum queries, or switch to Count (Match at least N filters).",
      sourceLocale,
    };
  }

  const searchResp = await fetch(
    `/ev-proxy/poe2-trade/api/trade2/search/poe2/${encLeague}?locale=${localeParam}`,
    {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Accept: "application/json",
        "X-ExileVault-Locale": sourceLocale,
      },
      body: queryJson,
    },
  );

  if (!searchResp.ok) {
    const txt = await searchResp.text();
    let msg = `Trade2 search failed (HTTP ${searchResp.status})`;
    try {
      const errJson = JSON.parse(txt) as { error?: { message?: string } };
      if (errJson?.error?.message) msg = errJson.error.message;
    } catch {
      // ignore
    }
    const low = msg.toLowerCase();
    if (
      searchResp.status === 401 ||
      low.includes("logging in will increase this limit") ||
      low.includes("requires authentication") ||
      low.includes("authentication required") ||
      (low.includes("weighted") &&
        (low.includes("logged in") || low.includes("sign in") || low.includes("auth")))
    ) {
      return {
        league: req.league,
        queryId: "",
        tradeUrl: "",
        totalMatches: 0,
        fetchedCount: 0,
        stats: computeDevStats([], null),
        listings: [],
        queryJson,
        hasWeightedGroups: weighted,
        requiresAuthHint: true,
        warning:
          "Connect your GGG account in Settings to run Weighted Sum queries, or switch to Count (Match at least N filters).",
        sourceLocale,
      };
    }
    if (low.includes("too complex")) {
      return {
        league: req.league,
        queryId: "",
        tradeUrl: "",
        totalMatches: 0,
        fetchedCount: 0,
        stats: computeDevStats([], null),
        listings: [],
        queryJson,
        hasWeightedGroups: weighted,
        requiresAuthHint: false,
        warning:
          "Query is too complex for Path of Exile 2 Trade. Reduce active filters or stat groups and retry.",
        sourceLocale,
      };
    }
    throw new Error(msg);
  }

  const searchData = (await searchResp.json()) as {
    id: string;
    result?: string[];
    total?: number;
  };
  const cleanOrigin = origin.replace(/\/+$/, "");
  const publicFallback = `${cleanOrigin}/trade2/search/poe2/${encLeague}/${searchData.id}`;
  const tradeUrl = buildSafeTradeSiteUrlForLocale(
    req.league,
    publicFallback,
    queryJson,
    sourceLocale,
  );
  const ids = (searchData.result ?? []).slice(0, 20);

  const econ = useEconomyStore.getState();
  const cKey = categoryCacheKey(req.league, "currency");
  if (!econ.categories[cKey] && !econ.loadingCategories[cKey]) {
    await econ.loadCategory(req.league, "currency", false).catch(() => {});
  }
  const rates: CurrencyRates = useEconomyStore.getState().ratesByLeague[req.league] ?? {
    primary: "divine",
    secondary: "chaos",
    divineToExalt: null,
    divineToChaos: null,
    divineToAnnul: null,
  };

  const decComma = getLocaleProfile(sourceLocale).clipboard.decimalComma;
  const listings: TradeListingRow[] = [];
  for (let i = 0; i < ids.length; i += 10) {
    const chunk = ids.slice(i, i + 10).join(",");
    const fetchResp = await fetch(
      `/ev-proxy/poe2-trade/api/trade2/fetch/${chunk}?query=${encodeURIComponent(searchData.id)}&realm=poe2&locale=${localeParam}`,
      { headers: { "X-ExileVault-Locale": sourceLocale } },
    );
    if (!fetchResp.ok) break;
    const fetchJson = (await fetchResp.json()) as { result?: (Record<string, unknown> | null)[] };
    for (const entry of fetchJson.result ?? []) {
      if (!entry) continue;
      const row = parseDevListingEntry(entry, rates, req.query, sourceLocale, decComma);
      if (row) listings.push(row);
    }
  }

  const exPrices = listings
    .map((l) => l.valueExalt)
    .filter((v): v is number => v !== null && Number.isFinite(v) && v > 0);

  return {
    league: req.league,
    queryId: searchData.id,
    tradeUrl,
    totalMatches: searchData.total ?? 0,
    fetchedCount: listings.length,
    stats: computeDevStats(exPrices, rates.divineToExalt),
    listings,
    queryJson,
    hasWeightedGroups: weighted,
    requiresAuthHint: false,
    warning: null,
    sourceLocale,
  };
}

// Dev-mode live polling map (never mocks items — fetches real trade2 listings via Vite proxy)
const devLiveStatuses = new Map<number, LiveSearchSubscriptionState>();
const devPollTimers = new Map<number, ReturnType<typeof setInterval>>();

function emitDevStatus(st: LiveSearchSubscriptionState) {
  devLiveStatuses.set(st.queryId, st);
  for (const fn of devStatusListeners) fn(st);
}

function emitDevAlert(alert: LiveSearchAlertRecord) {
  const existing = loadDevJson<LiveSearchAlertRecord[]>(DEV_ALERTS_KEY, []);
  if (existing.some((a) => a.queryId === alert.queryId && a.itemId === alert.itemId)) return;
  saveDevJson(DEV_ALERTS_KEY, [alert, ...existing].slice(0, 500));
  for (const fn of devAlertListeners) fn(alert);
}

async function devStartLiveSubscription(queryId: number): Promise<LiveSearchSubscriptionState> {
  const all = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []);
  const q = all.find((r) => r.id === queryId);
  if (!q) throw new Error(`Saved query #${queryId} not found.`);
  const { doc: parsedLiveDoc, meta: liveMeta } = unwrapLocalQueryEnvelope(q.queryJson);
  if (liveMeta.sourceLocale !== "en") {
    throw new Error("Live Search is currently available for English global trade queries only.");
  }
  validateComplexQueryDocumentLocal(parsedLiveDoc);

  // Mark liveEnabled persisted
  saveDevJson(
    DEV_QUERIES_KEY,
    all.map((r) => (r.id === queryId ? { ...r, liveEnabled: true } : r)),
  );

  // Stop existing timer for this query
  const existingTimer = devPollTimers.get(queryId);
  if (existingTimer) {
    clearInterval(existingTimer);
    devPollTimers.delete(queryId);
  }

  if (devPollTimers.size >= MAX_ACTIVE_LIVE_SEARCHES) {
    throw new Error(
      `Maximum of ${MAX_ACTIVE_LIVE_SEARCHES} simultaneous live searches reached. Stop an active live search before starting another.`,
    );
  }

  const now = Math.floor(Date.now() / 1000);
  if (!q.pollFallbackEnabled || hasActiveWeight(parsedLiveDoc)) {
    const authSt: LiveSearchSubscriptionState = {
      queryId: q.id,
      queryName: q.name,
      league: q.league,
      mode: q.pollFallbackEnabled ? "polling" : "websocket",
      status: "auth_required",
      statusCodeLabel: "AUTH_REQUIRED",
      message: hasActiveWeight(parsedLiveDoc)
        ? "Connect your GGG account in Settings to run Weighted Sum live searches or polling."
        : "Live Search requires signing in to Path of Exile in Settings. You can also enable Polite Polling (45s) for public listings.",
      tradeQueryId: null,
      tradeUrl: null,
      alertsCount: 0,
      reconnectAttempt: 0,
      pollFallbackEnabled: false,
      soundEnabled: q.soundEnabled,
      updatedAt: now,
    };
    emitDevStatus(authSt);
    return authSt;
  }

  // Opt-in polite REST polling in browser dev mode (pulls 100% real live PoE 2 listings)
  const doc = parseTrade2RawJsonLocal(q.queryJson);
  const pollState: LiveSearchSubscriptionState = {
    queryId: q.id,
    queryName: q.name,
    league: q.league,
    mode: "polling",
    status: "polling",
    statusCodeLabel: "POLLING",
    message: "Auto-Check active (every 45s)",
    tradeQueryId: null,
    tradeUrl: null,
    alertsCount: 0,
    reconnectAttempt: 0,
    pollFallbackEnabled: true,
    soundEnabled: q.soundEnabled,
    updatedAt: now,
  };
  emitDevStatus(pollState);

  const runTick = async (initial: boolean) => {
    try {
      const resp = await devExecuteComplexQuery({
        league: q.league,
        query: { ...doc, sort: { indexed: "desc" } },
        savedQueryId: q.id,
      });
      if (resp.requiresAuthHint) {
        devStopLiveSubscription(q.id);
        emitDevStatus({
          ...pollState,
          status: "auth_required",
          statusCodeLabel: "AUTH_REQUIRED",
          message: resp.warning,
          updatedAt: Math.floor(Date.now() / 1000),
        });
        return;
      }
      const take = initial ? resp.listings.slice(0, 2) : resp.listings.slice(0, 5);
      let added = 0;
      for (const row of take) {
        const alert: LiveSearchAlertRecord = {
          id: Date.now() + Math.floor(Math.random() * 10000),
          queryId: q.id,
          queryName: q.name,
          league: q.league,
          itemId: row.id,
          itemName: row.itemName || row.baseType || "Listed Item",
          baseType: row.baseType || "",
          rarity: row.rarity || "Rare",
          iconUrl: row.iconUrl,
          priceAmount: row.priceAmount,
          priceCurrency: row.priceCurrency,
          valueExalt: row.valueExalt,
          valueDivine: row.valueDivine,
          accountName: row.accountName,
          whisper: row.whisper,
          isSecurable: row.isMerchant,
          weightedScore: row.weightedScore ?? null,
          itemJson: row.itemJson,
          seen: false,
          receivedAt: Math.floor(Date.now() / 1000),
        };
        emitDevAlert(alert);
        added += 1;
      }
      const cur = devLiveStatuses.get(q.id) ?? pollState;
      emitDevStatus({
        ...cur,
        tradeQueryId: resp.queryId,
        tradeUrl: resp.tradeUrl,
        alertsCount: cur.alertsCount + added,
        updatedAt: Math.floor(Date.now() / 1000),
      });
    } catch {
      // keep silent in background dev poll
    }
  };

  void runTick(true);
  const timer = setInterval(() => void runTick(false), 45_000);
  devPollTimers.set(q.id, timer);
  return pollState;
}

function devStopLiveSubscription(queryId: number): LiveSearchSubscriptionState | null {
  const timer = devPollTimers.get(queryId);
  if (timer) {
    clearInterval(timer);
    devPollTimers.delete(queryId);
  }
  const all = loadDevJson<SavedQueryRecord[]>(DEV_QUERIES_KEY, []);
  saveDevJson(
    DEV_QUERIES_KEY,
    all.map((r) => (r.id === queryId ? { ...r, liveEnabled: false } : r)),
  );
  const cur = devLiveStatuses.get(queryId);
  if (!cur) return null;
  const stopped: LiveSearchSubscriptionState = {
    ...cur,
    status: "stopped",
    statusCodeLabel: "STOPPED",
    message: null,
    updatedAt: Math.floor(Date.now() / 1000),
  };
  emitDevStatus(stopped);
  return stopped;
}

function cleanPoe2Markup(raw: string): string {
  let out = "";
  let i = 0;
  while (i < raw.length) {
    if (raw[i] === "[") {
      const end = raw.indexOf("]", i);
      if (end > i) {
        const inner = raw.slice(i + 1, end);
        const pipe = inner.lastIndexOf("|");
        out += pipe >= 0 ? inner.slice(pipe + 1) : inner;
        i = end + 1;
        continue;
      }
    }
    out += raw[i];
    i += 1;
  }
  return out;
}

export function extractIndexedDevModStrings(raw: unknown): (string | null)[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((el) => {
    if (typeof el === "string") {
      const cleaned = cleanPoe2Markup(el.trim()).trim();
      return cleaned ? cleaned : null;
    }
    if (el && typeof el === "object") {
      const desc =
        (el as Record<string, unknown>).description ?? (el as Record<string, unknown>).text;
      if (typeof desc === "string") {
        const cleaned = cleanPoe2Markup(desc.trim()).trim();
        return cleaned ? cleaned : null;
      }
    }
    return null;
  });
}

function extractDevModStrings(raw: unknown): string[] {
  return extractIndexedDevModStrings(raw).filter((s): s is string => s !== null);
}

function formatDevKvArray(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const out: string[] = [];
  for (const el of raw as Record<string, unknown>[]) {
    const name = cleanPoe2Markup(String(el?.name ?? "").trim());
    if (!name) continue;
    const vals = Array.isArray(el?.values)
      ? (el.values as unknown[][])
          .map((p) => (Array.isArray(p) && typeof p[0] === "string" ? p[0].trim() : ""))
          .filter(Boolean)
      : [];
    out.push(vals.length > 0 ? `${name}: ${vals.join(", ")}` : name);
  }
  return out;
}

function parseDevListingEntry(
  entry: Record<string, unknown>,
  rates: CurrencyRates,
  doc: ComplexQueryDocument,
  sourceLocale: ClientLocale = "en",
  decimalComma = false,
): TradeListingRow | null {
  const listing = entry.listing as Record<string, unknown> | undefined;
  const item = entry.item as Record<string, unknown> | undefined;
  const price = listing?.price as Record<string, unknown> | undefined;
  if (!listing || !item || !price) return null;

  const amount = Number(price.amount);
  if (!Number.isFinite(amount) || amount <= 0) return null;
  const currency = String(price.currency ?? "exalted").trim().toLowerCase();

  let valueExalt: number | null = null;
  let valueDivine: number | null = null;
  const d2e = rates.divineToExalt && rates.divineToExalt > 0 ? rates.divineToExalt : null;
  const d2c = rates.divineToChaos && rates.divineToChaos > 0 ? rates.divineToChaos : null;
  const d2a = rates.divineToAnnul && rates.divineToAnnul > 0 ? rates.divineToAnnul : null;
  if (currency === "exalted" || currency === "exalt") {
    valueExalt = amount;
    valueDivine = d2e ? amount / d2e : null;
  } else if (currency === "divine") {
    valueDivine = amount;
    valueExalt = d2e ? amount * d2e : null;
  } else if (currency === "chaos" && d2e && d2c) {
    valueDivine = amount / d2c;
    valueExalt = valueDivine * d2e;
  } else if (currency === "annul" && d2e && d2a) {
    valueDivine = amount / d2a;
    valueExalt = valueDivine * d2e;
  }

  const rawName = String(item.name ?? "").trim();
  const typeLine = String(item.typeLine ?? "").trim();
  const baseType = String(item.baseType ?? typeLine).trim();
  const itemName = rawName || typeLine || baseType;
  const ft = Number(item.frameType ?? 0);
  const rarity =
    ft === 1
      ? "Magic"
      : ft === 2
        ? "Rare"
        : ft === 3 || ft === 9
          ? "Unique"
          : ft === 4
            ? "Gem"
            : ft === 5
              ? "Currency"
              : "Normal";

  let itemQuality: number | null = null;
  if (Array.isArray(item.properties)) {
    for (const p of item.properties as Record<string, unknown>[]) {
      const pn = cleanPoe2Markup(String(p?.name ?? "")).toLowerCase();
      if (pn.startsWith("quality")) {
        const rawVal = String(((p?.values as unknown[][])?.[0]?.[0] as string) ?? "");
        const digits = rawVal.replace(/[^0-9]/g, "");
        if (digits) itemQuality = Number(digits);
      }
    }
  }

  const iconRaw = String(item.icon ?? "");
  const iconUrl = iconRaw.startsWith("http")
    ? iconRaw
    : iconRaw.startsWith("/")
      ? `https://web.poecdn.com${iconRaw}`
      : "";

  const richMeta = {
    itemClass: "",
    rarity,
    name: itemName,
    baseType,
    category: "Other",
    stackSize: Number(item.stackSize ?? 1),
    maxStackSize: item.maxStackSize ? Number(item.maxStackSize) : null,
    itemLevel: typeof item.ilvl === "number" ? item.ilvl : null,
    quality: itemQuality,
    corrupted: Boolean(item.corrupted || item.twiceCorrupted),
    properties: formatDevKvArray(item.properties),
    requirements: formatDevKvArray(item.requirements),
    enchantMods: extractDevModStrings(item.enchantMods),
    runeMods: extractDevModStrings(item.runeMods),
    implicitMods: extractDevModStrings(item.implicitMods),
    fracturedMods: extractDevModStrings(item.fracturedMods),
    explicitMods: extractDevModStrings(item.explicitMods),
    craftedMods: extractDevModStrings(item.craftedMods),
    desecratedMods: extractDevModStrings(item.desecratedMods),
    flavourText: extractDevModStrings(item.flavourText),
    note: typeof item.note === "string" ? item.note : null,
  };

  const account = listing.account as Record<string, unknown> | undefined;
  const goldFee = typeof listing.fee === "number" ? listing.fee : null;

  const weightEval = computeDevWeightedScores(
    entry,
    doc,
    getDevCachedStatsIndex(sourceLocale),
    decimalComma,
  );

  return {
    id: String(entry.id ?? ""),
    itemName,
    baseType,
    rarity,
    priceAmount: amount,
    priceCurrency: currency,
    valueExalt,
    valueDivine,
    indexedAt: String(listing.indexed ?? ""),
    accountName: String(account?.name ?? "Unknown"),
    onlineStatus: account?.online ? "online" : null,
    isMerchant: goldFee !== null,
    goldFee,
    whisper: typeof listing.whisper === "string" ? listing.whisper : null,
    itemLevel: typeof item.ilvl === "number" ? item.ilvl : null,
    itemQuality,
    corrupted: Boolean(item.corrupted || item.twiceCorrupted),
    twiceCorrupted: Boolean(item.twiceCorrupted),
    iconUrl,
    weightedScore: weightEval.primaryScore,
    weightedScoreSource: weightEval.primarySource,
    weightedGroupScores: weightEval.groupScores.length > 0 ? weightEval.groupScores : undefined,
    itemJson: JSON.stringify(richMeta),
  };
}

function computeDevStats(exPrices: number[], d2e: number | null): PriceCheckStats {
  const sorted = [...exPrices].filter((n) => Number.isFinite(n) && n > 0).sort((a, b) => a - b);
  const rate = d2e && d2e > 0 ? d2e : null;
  if (sorted.length === 0) {
    return {
      minExalt: null,
      p25Exalt: null,
      medianExalt: null,
      p75Exalt: null,
      maxExalt: null,
      meanExalt: null,
      minDivine: null,
      p25Divine: null,
      medianDivine: null,
      p75Divine: null,
      maxDivine: null,
      meanDivine: null,
      divineToExalt: rate,
      pricedCount: 0,
    };
  }
  const pct = (p: number) => {
    const pos = p * (sorted.length - 1);
    const lo = Math.floor(pos);
    const hi = Math.ceil(pos);
    return lo === hi ? sorted[lo] : sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo);
  };
  const minEx = sorted[0];
  const p25Ex = pct(0.25);
  const medEx = pct(0.5);
  const p75Ex = pct(0.75);
  const maxEx = sorted[sorted.length - 1];
  const meanEx = sorted.reduce((a, b) => a + b, 0) / sorted.length;
  const r2 = (n: number) => Math.round(n * 100) / 100;
  const toDiv = (n: number) => (rate ? Math.round((n / rate) * 1000) / 1000 : null);
  return {
    minExalt: r2(minEx),
    p25Exalt: r2(p25Ex),
    medianExalt: r2(medEx),
    p75Exalt: r2(p75Ex),
    maxExalt: r2(maxEx),
    meanExalt: r2(meanEx),
    minDivine: toDiv(minEx),
    p25Divine: toDiv(p25Ex),
    medianDivine: toDiv(medEx),
    p75Divine: toDiv(p75Ex),
    maxDivine: toDiv(maxEx),
    meanDivine: toDiv(meanEx),
    divineToExalt: rate,
    pricedCount: sorted.length,
  };
}

function loadDevJson<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function saveDevJson<T>(key: string, val: T): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(val));
  } catch {
    // ignore quota errors
  }
}
