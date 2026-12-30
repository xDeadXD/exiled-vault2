import campaignSeed from "../../data/campaign_poe2.json";
import {
  isLocalizedUiSceneSentinel,
  matchWhisperDirectionPrefix,
  parseLocalizedSystemEvent,
  parseLocalizedTradeWhisper,
} from "@/lib/clientLogLocales";
import {
  CLASS_RANK_CANDIDATE_OR_HYDRATION,
  CLASS_RANK_NONE,
  CLASS_RANK_REPLAY_OR_DB,
  MAX_UNVERIFIED_CANDIDATES,
  OtherPlayerTrackerTs,
  decideActorOwnershipTs,
  normalizeCharacterKey,
  shouldReplaceClassObservationTs,
  type ClassObservationRankTs,
} from "@/lib/mappingIdentity";
import { copyTextToClipboard } from "@/lib/priceCheck";
import { isTauriRuntime } from "@/lib/tauri";
import type {
  CampaignGuideData,
  CampaignRouteMeta,
  CampaignStatePayload,
  CharacterChoiceSummary,
  ClientLogStatus,
  DetectedCharacterProfile,
  ImportTodayResult,
  LevelingSplitRow,
  MappingDashboardPayload,
  MappingSessionRecord,
  MapRunRecord,
  RegexTestResult,
  TradeActionCopyResult,
  TradeWhisperAction,
  TradeWhisperFilter,
  TradeWhisperRecord,
} from "@/types/app";

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

// ---------------------------------------------------------------------------
// Dev Browser Preview Storage (Zero pre-seeded mock data — persists real imports/actions)
// ---------------------------------------------------------------------------

const DEV_MAPPING_KEY = "exilevault2.slice5.mapping.v1";
const DEV_CAMPAIGN_KEY = "exilevault2.slice5.campaign.v1";
const DEV_WHISPERS_KEY = "exilevault2.slice5.whispers.v1";

interface DevUnverifiedCandidate {
  displayName: string;
  className: string | null;
  level: number | null;
  lastSeenAt: number;
}

interface DevClassObservation {
  className: string;
  observedAt: number;
  sourceRank: ClassObservationRankTs;
}

interface DevLeagueIdentityData {
  leveling: LevelingSplitRow[];
  characterProfile: DetectedCharacterProfile | null;
  pinnedCharacterName: string | null;
  confirmedAutoCharacterName?: string | null;
  classFreshnessByKey?: Record<string, DevClassObservation>;
  removedCharacterNames: string[];
  pinConflict: boolean;
  identityRevision: number;
  unverifiedCandidates: DevUnverifiedCandidate[];
}

interface DevMappingStoreData {
  sessions: MappingSessionRecord[];
  runs: MapRunRecord[];
  /** Legacy unscoped fields kept only for safe unambiguous migration. */
  leveling?: LevelingSplitRow[];
  characterProfile?: DetectedCharacterProfile | null;
  byLeague?: Record<string, DevLeagueIdentityData>;
  liveZoneName: string | null;
  liveZoneKind: string;
  liveAreaLevel: number | null;
  liveEnteredAt: number | null;
  nextId: number;
}

interface DevCampaignStoreData {
  routeId: string;
  selectedActId: string;
  selectedZoneId: string;
  liveZoneId: string | null;
  lastAutoAdvancedZone: string | null;
  lastAutoAdvancedAt: number | null;
  visitedZoneIds: string[];
  progressByRoute: Record<string, Record<string, boolean>>;
  customRoutes: Record<string, CampaignGuideData>;
}

const BUILTIN_DATA = campaignSeed as CampaignGuideData;
const PERMANENT_CATS = new Set([
  "passive",
  "spirit",
  "resistance",
  "life",
  "stat",
  "charm",
  "ascendancy",
  "bench",
]);

function emptyDevLeagueIdentity(): DevLeagueIdentityData {
  return {
    leveling: [],
    characterProfile: null,
    pinnedCharacterName: null,
    confirmedAutoCharacterName: null,
    classFreshnessByKey: {},
    removedCharacterNames: [],
    pinConflict: false,
    identityRevision: 0,
    unverifiedCandidates: [],
  };
}

function devReadMapping(): DevMappingStoreData {
  try {
    const raw = window.localStorage.getItem(DEV_MAPPING_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as DevMappingStoreData;
      if (!parsed.byLeague) parsed.byLeague = {};
      return parsed;
    }
  } catch {
    // ignore
  }
  return {
    sessions: [],
    runs: [],
    byLeague: {},
    liveZoneName: null,
    liveZoneKind: "idle",
    liveAreaLevel: null,
    liveEnteredAt: null,
    nextId: 1,
  };
}

/**
 * Resolves per-league dev identity storage. Migrates legacy unscoped `leveling`/`characterProfile`
 * ONLY when there is a single unambiguous session league; ambiguous legacy records stay untouched
 * and are never spread across unrelated leagues.
 */
function ensureDevLeagueData(
  store: DevMappingStoreData,
  league: string,
): DevLeagueIdentityData {
  if (!store.byLeague) store.byLeague = {};

  const hasLegacy =
    (Array.isArray(store.leveling) && store.leveling.length > 0) ||
    Boolean(store.characterProfile);
  if (hasLegacy) {
    const sessionLeagues = Array.from(
      new Set(store.sessions.map((s) => s.league.trim()).filter(Boolean)),
    );
    if (sessionLeagues.length === 1) {
      const targetLeague = sessionLeagues[0];
      const existing = store.byLeague[targetLeague] ?? emptyDevLeagueIdentity();
      if (existing.leveling.length === 0 && Array.isArray(store.leveling)) {
        existing.leveling = [...store.leveling];
      }
      if (!existing.characterProfile && store.characterProfile) {
        existing.characterProfile = { ...store.characterProfile };
      }
      store.byLeague[targetLeague] = existing;
      delete store.leveling;
      delete store.characterProfile;
    }
  }

  if (!store.byLeague[league]) {
    store.byLeague[league] = emptyDevLeagueIdentity();
  }
  const ld = store.byLeague[league];
  if (!Array.isArray(ld.leveling)) ld.leveling = [];
  if (!Array.isArray(ld.removedCharacterNames)) ld.removedCharacterNames = [];
  if (!Array.isArray(ld.unverifiedCandidates)) ld.unverifiedCandidates = [];
  if (typeof ld.identityRevision !== "number") ld.identityRevision = 0;
  if (typeof ld.pinConflict !== "boolean") ld.pinConflict = false;
  if (ld.confirmedAutoCharacterName === undefined) ld.confirmedAutoCharacterName = null;
  if (!ld.classFreshnessByKey || typeof ld.classFreshnessByKey !== "object") {
    ld.classFreshnessByKey = {};
  }
  return ld;
}

interface DevResolvedIdentity {
  characterProfile: DetectedCharacterProfile | null;
  resolvedKey: string | null;
  pinnedCharacterName: string | null;
  pinConflict: boolean;
  characterChoices: CharacterChoiceSummary[];
  removedCharacterNames: string[];
  levelingSplits: LevelingSplitRow[];
  identityRevision: number;
}

function resolveDevLeagueIdentity(
  store: DevMappingStoreData,
  league: string,
): DevResolvedIdentity {
  const ld = ensureDevLeagueData(store, league);
  const removedKeySet = new Set<string>();
  for (const name of ld.removedCharacterNames) {
    const k = normalizeCharacterKey(name);
    if (k) removedKeySet.add(k);
  }

  interface GroupSummary {
    key: string;
    displayName: string;
    className: string | null;
    level: number | null;
    rowCount: number;
    lastSeenAt: number;
    lastZoneName: string | null;
    latestLevelId: number;
    latestLevelTs: number;
  }

  const groups = new Map<string, GroupSummary>();
  // Sort rows newest-first (recordedAt DESC, level DESC, id DESC)
  const orderedRows = [...ld.leveling].sort(
    (a, b) => b.recordedAt - a.recordedAt || b.level - a.level || b.id - a.id,
  );
  for (const row of orderedRows) {
    const key = normalizeCharacterKey(row.characterName);
    if (!key) continue;
    const existing = groups.get(key);
    if (!existing) {
      groups.set(key, {
        key,
        displayName: row.characterName.trim(),
        className: row.className.trim() || null,
        level: row.level,
        rowCount: 1,
        lastSeenAt: row.recordedAt,
        lastZoneName: row.zoneName.trim() || null,
        latestLevelId: row.id,
        latestLevelTs: row.recordedAt,
      });
    } else {
      existing.rowCount += 1;
      if (!existing.className && row.className.trim()) {
        existing.className = row.className.trim();
      }
      if (!existing.lastZoneName && row.zoneName.trim()) {
        existing.lastZoneName = row.zoneName.trim();
      }
    }
  }

  // Include eligible named session-only entries for the league
  const leagueSessions = store.sessions
    .filter((s) => s.league === league && s.characterName.trim().length > 0)
    .sort((a, b) => b.startedAt - a.startedAt || b.id - a.id);
  for (const sess of leagueSessions) {
    const key = normalizeCharacterKey(sess.characterName);
    if (!key || groups.has(key) || removedKeySet.has(key)) continue;
    groups.set(key, {
      key,
      displayName: sess.characterName.trim(),
      className: null,
      level: null,
      rowCount: 0,
      lastSeenAt: sess.startedAt,
      lastZoneName: null,
      latestLevelId: 0,
      latestLevelTs: 0,
    });
  }

  // Include current in-memory profile if eligible and not already in groups
  if (ld.characterProfile) {
    const k = normalizeCharacterKey(ld.characterProfile.characterName);
    if (k && !groups.has(k) && !removedKeySet.has(k)) {
      groups.set(k, {
        key: k,
        displayName: ld.characterProfile.characterName.trim(),
        className: ld.characterProfile.className,
        level: ld.characterProfile.level,
        rowCount: 0,
        lastSeenAt: ld.characterProfile.updatedAt,
        lastZoneName: ld.characterProfile.lastZoneName,
        latestLevelId: 0,
        latestLevelTs: 0,
      });
    }
  }

  const pinnedName = ld.pinnedCharacterName?.trim() || null;
  const pinnedKey = pinnedName ? normalizeCharacterKey(pinnedName) : null;
  const effectiveConflict = Boolean(
    pinnedKey && (ld.pinConflict || removedKeySet.has(pinnedKey)),
  );
  const confirmedAutoName = ld.confirmedAutoCharacterName?.trim() || null;
  const confirmedAutoKey =
    confirmedAutoName && !removedKeySet.has(normalizeCharacterKey(confirmedAutoName) ?? "")
      ? normalizeCharacterKey(confirmedAutoName)
      : null;

  const resolveClassForKey = (key: string, grp: GroupSummary | undefined, sameProf: DetectedCharacterProfile | null): string | null => {
    let bestClass: string | null = grp?.className ?? null;
    let bestTs: number | null = bestClass ? (grp?.latestLevelTs ?? grp?.lastSeenAt ?? 0) : null;
    let bestRank: ClassObservationRankTs = bestClass ? CLASS_RANK_REPLAY_OR_DB : CLASS_RANK_NONE;
    const storedFresh = ld.classFreshnessByKey?.[key];
    if (
      storedFresh &&
      shouldReplaceClassObservationTs(
        bestClass,
        bestTs,
        bestRank,
        storedFresh.className,
        storedFresh.observedAt,
        storedFresh.sourceRank,
      )
    ) {
      bestClass = storedFresh.className;
      bestTs = storedFresh.observedAt;
      bestRank = storedFresh.sourceRank;
    }
    if (
      sameProf?.className &&
      shouldReplaceClassObservationTs(
        bestClass,
        bestTs,
        bestRank,
        sameProf.className,
        sameProf.updatedAt,
        CLASS_RANK_CANDIDATE_OR_HYDRATION,
      )
    ) {
      bestClass = sameProf.className;
    }
    return bestClass;
  };

  let resolvedKey: string | null = null;
  let characterProfile: DetectedCharacterProfile | null = null;

  if (pinnedKey) {
    if (!effectiveConflict) {
      resolvedKey = pinnedKey;
      const grp = groups.get(pinnedKey);
      const profKey = ld.characterProfile
        ? normalizeCharacterKey(ld.characterProfile.characterName)
        : null;
      const sameProf = profKey === pinnedKey ? ld.characterProfile : null;
      characterProfile = {
        characterName: grp?.displayName ?? sameProf?.characterName ?? pinnedName!,
        className: resolveClassForKey(pinnedKey, grp, sameProf),
        level: Math.max(grp?.level ?? 0, sameProf?.level ?? 0) || null,
        lastZoneName: grp?.lastZoneName ?? sameProf?.lastZoneName ?? null,
        updatedAt: Math.max(grp?.lastSeenAt ?? 0, sameProf?.updatedAt ?? 0),
      };
    }
  } else if (confirmedAutoKey) {
    // Positive ownership required: Auto ONLY resolves an independently confirmed Auto
    // character — NEVER auto-promoting arbitrary historical DB records!
    resolvedKey = confirmedAutoKey;
    const grp = groups.get(confirmedAutoKey);
    const profKey = ld.characterProfile
      ? normalizeCharacterKey(ld.characterProfile.characterName)
      : null;
    const sameProf = profKey === confirmedAutoKey ? ld.characterProfile : null;
    characterProfile = {
      characterName: grp?.displayName ?? sameProf?.characterName ?? confirmedAutoName!,
      className: resolveClassForKey(confirmedAutoKey, grp, sameProf),
      level: Math.max(grp?.level ?? 0, sameProf?.level ?? 0) || null,
      lastZoneName: grp?.lastZoneName ?? sameProf?.lastZoneName ?? null,
      updatedAt: Math.max(grp?.lastSeenAt ?? 0, sameProf?.updatedAt ?? 0),
    };
  }

  // Compute leveling splits ONLY for resolvedKey (empty when characterProfile === null)
  let levelingSplits: LevelingSplitRow[] = [];
  if (resolvedKey) {
    const byLevel = new Map<number, LevelingSplitRow>();
    for (const row of ld.leveling) {
      const k = normalizeCharacterKey(row.characterName);
      if (k !== resolvedKey) continue;
      const existing = byLevel.get(row.level);
      if (!existing || row.recordedAt < existing.recordedAt) {
        byLevel.set(row.level, {
          ...row,
          className: row.className.trim() || existing?.className || "",
        });
      } else if (!existing.className && row.className.trim()) {
        existing.className = row.className.trim();
      }
    }
    const asc = Array.from(byLevel.values()).sort((a, b) => a.level - b.level);
    const firstTs = asc[0]?.recordedAt ?? 0;
    let prevTs: number | null = null;
    const computed = asc.map((row) => {
      const splitSecs = prevTs !== null ? Math.max(0, row.recordedAt - prevTs) : null;
      const elapsedSecs = Math.max(0, row.recordedAt - firstTs);
      prevTs = row.recordedAt;
      return { ...row, splitSecs, elapsedSecs };
    });
    levelingSplits = computed.reverse();
  }

  // Build picker & cleanup choices
  const choices: CharacterChoiceSummary[] = [];
  for (const grp of groups.values()) {
    const isRemoved = removedKeySet.has(grp.key);
    choices.push({
      characterName: grp.displayName,
      className: grp.className,
      level: grp.level,
      levelRowCount: grp.rowCount,
      lastSeenAt: grp.lastSeenAt,
      canPin: !isRemoved,
      canRemove: grp.rowCount > 0 && grp.key !== pinnedKey,
      unverified: false,
      isDisqualified: isRemoved,
    });
  }
  for (const cand of ld.unverifiedCandidates) {
    const k = normalizeCharacterKey(cand.displayName);
    if (!k || groups.has(k) || removedKeySet.has(k)) continue;
    choices.push({
      characterName: cand.displayName,
      className: cand.className,
      level: cand.level,
      levelRowCount: 0,
      lastSeenAt: cand.lastSeenAt,
      canPin: true,
      canRemove: false,
      unverified: true,
      isDisqualified: false,
    });
  }
  choices.sort((a, b) => {
    const ak = normalizeCharacterKey(a.characterName);
    const bk = normalizeCharacterKey(b.characterName);
    const aPin = ak === pinnedKey ? 1 : 0;
    const bPin = bk === pinnedKey ? 1 : 0;
    if (aPin !== bPin) return bPin - aPin;
    const aCur = ak === resolvedKey ? 1 : 0;
    const bCur = bk === resolvedKey ? 1 : 0;
    if (aCur !== bCur) return bCur - aCur;
    if (a.unverified !== b.unverified) return Number(a.unverified) - Number(b.unverified);
    return b.lastSeenAt - a.lastSeenAt || a.characterName.localeCompare(b.characterName);
  });

  return {
    characterProfile,
    resolvedKey,
    pinnedCharacterName: pinnedName,
    pinConflict: effectiveConflict,
    characterChoices: choices,
    removedCharacterNames: [...ld.removedCharacterNames],
    levelingSplits,
    identityRevision: ld.identityRevision,
  };
}

function devWriteMapping(data: DevMappingStoreData): void {
  try {
    window.localStorage.setItem(DEV_MAPPING_KEY, JSON.stringify(data));
  } catch {
    // ignore
  }
}

function devReadCampaign(): DevCampaignStoreData {
  try {
    const raw = window.localStorage.getItem(DEV_CAMPAIGN_KEY);
    if (raw) return JSON.parse(raw) as DevCampaignStoreData;
  } catch {
    // ignore
  }
  const firstAct = BUILTIN_DATA.acts[0];
  const grelwood = firstAct?.zones.find((z) => z.id === "the-grelwood") ?? firstAct?.zones[0];
  return {
    routeId: "builtin:recommended",
    selectedActId: firstAct?.id ?? "act-1",
    selectedZoneId: grelwood?.id ?? "",
    liveZoneId: null,
    lastAutoAdvancedZone: null,
    lastAutoAdvancedAt: null,
    visitedZoneIds: [],
    progressByRoute: {},
    customRoutes: {},
  };
}

function devWriteCampaign(data: DevCampaignStoreData): void {
  try {
    window.localStorage.setItem(DEV_CAMPAIGN_KEY, JSON.stringify(data));
  } catch {
    // ignore
  }
}

function devReadWhispers(): TradeWhisperRecord[] {
  try {
    const raw = window.localStorage.getItem(DEV_WHISPERS_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as TradeWhisperRecord[];
      if (Array.isArray(parsed)) return parsed;
    }
  } catch {
    // ignore
  }
  return [];
}

function devWriteWhispers(list: TradeWhisperRecord[]): void {
  try {
    window.localStorage.setItem(DEV_WHISPERS_KEY, JSON.stringify(list.slice(0, 500)));
  } catch {
    // ignore
  }
}

function buildDevCampaignState(store: DevCampaignStoreData, autoAdvanceEnabled = true): CampaignStatePayload {
  const routes: CampaignRouteMeta[] = [
    {
      id: "builtin:recommended",
      name: "Recommended",
      isBuiltin: true,
      actCount: BUILTIN_DATA.acts.length,
      zoneCount: BUILTIN_DATA.acts.reduce((acc, a) => acc + a.zones.length, 0),
    },
    {
      id: "builtin:speedrun",
      name: "Speedrun (Required + Upgrades)",
      isBuiltin: true,
      actCount: BUILTIN_DATA.acts.length,
      zoneCount: BUILTIN_DATA.acts.reduce((acc, a) => acc + a.zones.length, 0),
    },
    {
      id: "builtin:full_clear",
      name: "Full Clear (All Bosses)",
      isBuiltin: true,
      actCount: BUILTIN_DATA.acts.length,
      zoneCount: BUILTIN_DATA.acts.reduce((acc, a) => acc + a.zones.length, 0),
    },
    ...Object.entries(store.customRoutes).map(([id, data]) => ({
      id,
      name: data.presetName || id,
      isBuiltin: false,
      actCount: data.acts.length,
      zoneCount: data.acts.reduce((acc, a) => acc + a.zones.length, 0),
    })),
  ];

  let data: CampaignGuideData = BUILTIN_DATA;
  if (store.routeId.startsWith("custom:") && store.customRoutes[store.routeId]) {
    data = store.customRoutes[store.routeId];
  } else if (store.routeId === "builtin:speedrun") {
    data = {
      ...BUILTIN_DATA,
      presetName: "Speedrun (Required + Upgrades)",
      acts: BUILTIN_DATA.acts.map((act) => ({
        ...act,
        zones: act.zones.map((z) => ({
          ...z,
          steps: z.steps.filter(
            (st) =>
              !st.optional ||
              Boolean(st.permanent) ||
              (st.rewardCategory && PERMANENT_CATS.has(st.rewardCategory)),
          ),
        })),
      })),
    };
  } else if (store.routeId === "builtin:full_clear") {
    data = { ...BUILTIN_DATA, presetName: "Full Clear (All Bosses)" };
  }

  const validAct = data.acts.find((a) => a.id === store.selectedActId) ?? data.acts[0];
  const validZone =
    validAct?.zones.find((z) => z.id === store.selectedZoneId) ?? validAct?.zones[0];

  return {
    routeId: store.routeId,
    routes,
    data,
    selectedActId: validAct?.id ?? "",
    selectedZoneId: validZone?.id ?? "",
    liveZoneId: store.liveZoneId,
    stickyActId: null,
    stickyZoneId: store.liveZoneId,
    inTownZoneId: null,
    inTownZoneName: null,
    lastAutoAdvancedZone: store.lastAutoAdvancedZone,
    lastAutoAdvancedAt: store.lastAutoAdvancedAt,
    visitedZoneIds: store.visitedZoneIds,
    completedStepIds: store.progressByRoute[store.routeId] ?? {},
    autoAdvanceEnabled,
  };
}

function buildDevMappingDashboard(
  league: string,
  sessionId?: number | null,
): MappingDashboardPayload {
  const store = devReadMapping();
  const leagueSessions = store.sessions
    .filter((s) => s.league === league)
    .sort((a, b) => Number(b.active) - Number(a.active) || b.startedAt - a.startedAt || b.id - a.id);
  const selectedSession = sessionId
    ? leagueSessions.find((s) => s.id === sessionId) ?? leagueSessions[0] ?? null
    : leagueSessions.find((s) => s.active) ?? leagueSessions[0] ?? null;

  const sessionRuns = selectedSession
    ? store.runs
        .filter((r) => r.sessionId === selectedSession.id)
        .sort((a, b) => b.startedAt - a.startedAt || b.id - a.id)
    : [];

  const mapRuns = sessionRuns.filter((r) => r.zoneKind === "map" || r.zoneKind === "pinnacle");
  const campaignRuns = sessionRuns.filter((r) => r.zoneKind === "campaign");
  const now = Math.floor(Date.now() / 1000);

  let mapsCompleted = 0;
  let activeMapCount = 0;
  let completedMapSecs = 0;
  let totalMapSecs = 0;
  let totalHideoutSecs = 0;
  let totalDeaths = 0;
  let runExSum = 0;
  let runDivSum = 0;
  let hasRunDelta = false;
  for (const r of mapRuns) {
    if (r.endedAt !== null) {
      mapsCompleted += 1;
      completedMapSecs += Math.max(0, r.durationSecs);
    } else {
      activeMapCount += 1;
    }
    totalMapSecs += Math.max(0, r.durationSecs);
    totalHideoutSecs += Math.max(0, r.hideoutSecs);
    totalDeaths += r.deaths;
    if (r.netCurrencyExalt !== null) {
      hasRunDelta = true;
      runExSum += r.netCurrencyExalt;
      runDivSum += r.netCurrencyDivine ?? 0;
    }
  }

  const activePlaySecs = totalMapSecs + totalHideoutSecs;
  const sessionElapsedSecs = selectedSession
    ? Math.max(selectedSession.activeElapsedSecs ?? 0, activePlaySecs)
    : activePlaySecs;
  const denom = sessionElapsedSecs >= 60 ? sessionElapsedSecs : activePlaySecs;
  const mapsPerHour = mapsCompleted > 0 && denom >= 60 ? mapsCompleted / (denom / 3600) : 0;
  const avgMapSecs = mapsCompleted > 0 ? completedMapSecs / mapsCompleted : 0;
  const hideoutPct = activePlaySecs > 0 ? (totalHideoutSecs / activePlaySecs) * 100 : 0;

  const activeRun = mapRuns.find((r) => r.endedAt === null) ?? null;

  const campTotalSecs = campaignRuns.reduce((acc, r) => acc + Math.max(0, r.durationSecs), 0);
  const campDeaths = campaignRuns.reduce((acc, r) => acc + r.deaths, 0);

  const identity = resolveDevLeagueIdentity(store, league);
  const levelingSorted = identity.levelingSplits;
  const validSplits = levelingSorted
    .map((l) => l.splitSecs)
    .filter((v): v is number => v !== null && v > 0);

  return {
    league,
    liveState: {
      locationKind: store.liveZoneKind,
      currentZoneName: store.liveZoneName,
      currentAreaCode: null,
      currentAreaLevel: store.liveAreaLevel,
      zoneEnteredAt: store.liveEnteredAt,
      activeRunId: activeRun?.id ?? null,
      activeRunMapName: activeRun?.mapName ?? null,
      activeRunStartedAt: activeRun?.startedAt ?? null,
      activeRunElapsedSecs: activeRun ? activeRun.durationSecs : 0,
      activeRunHideoutSecs: activeRun ? activeRun.hideoutSecs : 0,
      activeRunDeaths: activeRun?.deaths ?? 0,
      activeRunInHideout: store.liveZoneKind === "hideout" && activeRun !== null,
      activeSessionId: leagueSessions.find((s) => s.active)?.id ?? null,
      isPoE2Running: false,
      sessionPaused: true,
      sessionPauseReason: "offline",
      activeSessionElapsedSecs: sessionElapsedSecs,
      snapshotGeneratedAt: now,
    },
    characterProfile: identity.characterProfile,
    pinnedCharacterName: identity.pinnedCharacterName,
    characterChoices: identity.characterChoices,
    removedCharacterNames: identity.removedCharacterNames,
    pinConflict: identity.pinConflict,
    identityRevision: identity.identityRevision,
    sessions: leagueSessions,
    selectedSession,
    mappingSummary: {
      mapsCompleted,
      activeMapCount,
      mapsPerHour,
      avgMapSecs,
      totalMapSecs,
      totalHideoutSecs,
      sessionElapsedSecs,
      totalDeaths,
      hideoutPct,
      netCurrencyExalt: hasRunDelta ? runExSum : null,
      netCurrencyDivine: hasRunDelta ? runDivSum : null,
      currencyExaltPerHour: hasRunDelta && denom >= 60 ? runExSum / (denom / 3600) : null,
      currencyDivinePerHour: hasRunDelta && denom >= 60 ? runDivSum / (denom / 3600) : null,
    },
    mapRuns,
    campaignSummary: {
      zonesVisited: campaignRuns.length,
      totalCampaignSecs: campTotalSecs,
      avgZoneSecs: campaignRuns.length > 0 ? campTotalSecs / campaignRuns.length : 0,
      totalDeaths: campDeaths,
    },
    campaignRuns,
    levelingSummary: {
      levelsLogged: levelingSorted.length,
      highestLevel: levelingSorted[0]?.level ?? null,
      avgSecsPerLevel:
        validSplits.length > 0
          ? validSplits.reduce((a, b) => a + b, 0) / validSplits.length
          : null,
      fastestSplitSecs: validSplits.length > 0 ? Math.min(...validSplits) : null,
      totalElapsedSecs: levelingSorted[0]?.elapsedSecs ?? 0,
    },
    levelingSplits: levelingSorted,
  };
}

// ---------------------------------------------------------------------------
// Unified Client.txt Commands
// ---------------------------------------------------------------------------

export async function fetchClientLogStatus(): Promise<ClientLogStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<ClientLogStatus>("client_log_get_status");
  }
  const m = devReadMapping();
  const totalLeveling = Object.values(m.byLeague ?? {}).reduce(
    (acc, ld) => acc + (ld.leveling?.length ?? 0),
    m.leveling?.length ?? 0,
  );
  return {
    configuredPath: "",
    fileExists: false,
    fileSizeBytes: 0,
    watching: false,
    lastEventAt: m.liveEnteredAt,
    eventsProcessed: m.runs.length + totalLeveling,
    lastZoneName: m.liveZoneName,
  };
}

export async function importTodayClientLog(league?: string): Promise<ImportTodayResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<ImportTodayResult>("client_log_import_today", {
      league: league ?? null,
    });
  }
  throw new Error(
    "Automatic Client.txt disk reading requires the desktop Tauri runtime (`npm run tauri dev`). In Browser Preview, use 'Import Log File' to parse a local PoE 2 Client.txt excerpt.",
  );
}

/** Translates Rust `regex` inline flags (`(?i)`, `(?m)`, `(?s)`) and `(?P<name>...)` to JS `RegExp`. */
function compileRustRegexInJs(pattern: string): RegExp {
  let body = pattern.trim();
  let flags = "";
  const leadingFlags = body.match(/^\(\?([imsux-]+)\)/);
  if (leadingFlags) {
    const rawFlags = leadingFlags[1].split("-")[0];
    if (rawFlags.includes("i")) flags += "i";
    if (rawFlags.includes("m")) flags += "m";
    if (rawFlags.includes("s")) flags += "s";
    body = body.slice(leadingFlags[0].length);
  }
  const jsCompatible = body.replace(/\(\?P<([a-zA-Z0-9_]+)>/g, "(?<$1>");
  return new RegExp(jsCompatible, flags);
}

export async function testCustomWhisperRegex(
  pattern: string,
  sample?: string,
): Promise<RegexTestResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<RegexTestResult>("client_log_test_custom_regex", {
      pattern,
      sample: sample ?? null,
    });
  }
  const trimmed = pattern.trim();
  if (!trimmed) {
    return { valid: false, matched: false, error: "Pattern cannot be empty." };
  }
  try {
    const re = compileRustRegexInJs(trimmed);
    const matched = sample?.trim() ? re.test(sample.trim()) : true;
    return { valid: true, matched, error: null };
  } catch (err) {
    return {
      valid: false,
      matched: false,
      error: err instanceof Error ? err.message : "Invalid regular expression.",
    };
  }
}

/**
 * Browser-preview-only parser for user-selected/pasted real PoE 2 `Client.txt` log lines.
 * Strictly mirrors Rust parser semantics (no fake data generated on startup).
 */
export function importClientLogTextInBrowser(
  rawText: string,
  league: string,
  customPatterns: string[] = [],
): ImportTodayResult {
  const mapStore = devReadMapping();
  const ld = ensureDevLeagueData(mapStore, league);
  const campStore = devReadCampaign();
  const whispers = devReadWhispers();
  const now = Math.floor(Date.now() / 1000);
  const todayDate = new Date().toISOString().slice(0, 10).replace(/-/g, "/");

  const customRegexes: RegExp[] = [];
  for (const p of customPatterns) {
    try {
      if (p.trim()) customRegexes.push(compileRustRegexInJs(p));
    } catch {
      // skip invalid
    }
  }

  const resolvedBefore = resolveDevLeagueIdentity(mapStore, league);
  const removedKeySet = new Set<string>();
  for (const name of ld.removedCharacterNames) {
    const k = normalizeCharacterKey(name);
    if (k) removedKeySet.add(k);
  }
  const pinnedKey = ld.pinnedCharacterName ? normalizeCharacterKey(ld.pinnedCharacterName) : null;

  const lines = rawText.split(/\r?\n/);
  let eventsParsed = 0;
  let mapRunsImported = 0;
  let campaignSplitsImported = 0;
  let levelingEventsImported = 0;
  let whispersImported = 0;
  let identityChanged = false;

  const confirmedAutoKeyBefore =
    ld.confirmedAutoCharacterName && !removedKeySet.has(normalizeCharacterKey(ld.confirmedAutoCharacterName) ?? "")
      ? normalizeCharacterKey(ld.confirmedAutoCharacterName)
      : null;
  let replayEstablishedKey: string | null = confirmedAutoKeyBefore;
  let replayEstablishedLevel: number | null = resolvedBefore.characterProfile?.level ?? null;
  let replayAwaitingIdentity = false;
  let replayZoneKind: string | null = null;
  let replayZoneName: string | null = null;
  let replayLastTs = 0;

  let activeSession = mapStore.sessions.find((s) => s.league === league && s.active) ?? null;
  const ensureSession = (ts: number): MappingSessionRecord => {
    if (!activeSession) {
      activeSession = {
        id: mapStore.nextId++,
        league,
        characterName:
          resolveDevLeagueIdentity(mapStore, league).characterProfile?.characterName ?? "",
        startedAt: ts,
        endedAt: null,
        active: true,
        startStashSnapshotId: null,
        latestStashSnapshotId: null,
        notes: "Imported log",
      };
      mapStore.sessions.unshift(activeSession);
    } else if (ts < activeSession.startedAt) {
      activeSession.startedAt = ts;
    }
    return activeSession;
  };

  let activeRun:
    | (MapRunRecord & {
        seed: string | null;
        lastResumedAt: number;
        pausedAt: number | null;
        transitionId?: number;
        readOnlyDuplicate?: boolean;
      })
    | null = null;

  const classifyCode = (code: string, lvl: number): string => {
    const l = code.trim().toLowerCase();
    if (l.includes("hideout")) return "hideout";
    if (
      l.endsWith("_town") ||
      l.includes("endgame_town") ||
      l.includes("kingsmarch") ||
      l === "g1_town" ||
      l === "g2_town" ||
      l === "g3_town" ||
      l === "g4_town" ||
      l === "g_endgame_town" ||
      l.includes("zigguratrefuge") ||
      l.includes("ziggurat_refuge")
    ) {
      return "town";
    }
    if (
      l.includes("uberboss") ||
      l.includes("pinnacle") ||
      l.includes("citadel") ||
      l.includes("monolith") ||
      l.includes("arbiter") ||
      l.includes("simulacrum") ||
      l.includes("xesht") ||
      l.includes("olroth") ||
      l.includes("kinginthemists") ||
      l.includes("trialmaster") ||
      l.includes("breachboss") ||
      l.includes("deliriumboss") ||
      l.includes("expeditionboss") ||
      l.includes("ritualboss") ||
      l.includes("boss_pin") ||
      l.startsWith("conquerors_castle_")
    ) {
      return "pinnacle";
    }
    if (
      l.startsWith("map") ||
      l.startsWith("endgame") ||
      l.startsWith("atlas_") ||
      l.endsWith("_endgame") ||
      l.startsWith("expeditionlogbook") ||
      l.startsWith("expedition_logbook") ||
      l.startsWith("incursionhubendgame") ||
      (l.startsWith("incursiontemple") && lvl >= 65) ||
      (l.startsWith("conquerors_") && lvl >= 65) ||
      (l.includes("endgame") && !l.includes("town"))
    ) {
      return "map";
    }
    if (/^(g[1-6]_|c_g|i[1-3]_|p[1-3]_)/.test(l)) return "campaign";
    return lvl >= 65 ? "map" : "campaign";
  };

  const humanizeAreaCode = (areaCode: string): string => {
    const trimmed = areaCode.trim();
    if (!trimmed) return "";
    const stripped = trimmed
      .replace(
        /^(?:MapUberBoss_|MapBoss_|Map|Conquerors_Castle_|Conquerors_|ExpeditionLogBook_|Endgame_|Atlas_)/,
        "",
      )
      .replace(/_Endgame$/, "");
    let out = "";
    let prevLower = false;
    for (const ch of stripped) {
      if (ch === "_" || ch === "-") {
        if (out && !out.endsWith(" ")) out += " ";
        prevLower = false;
      } else if (/[A-Z]/.test(ch) && prevLower) {
        out += " " + ch;
        prevLower = false;
      } else {
        out += ch;
        prevLower = /[a-z]/.test(ch);
      }
    }
    return out.replace(/\s+/g, " ").trim() || trimmed;
  };

  const classifyName = (name: string): string => {
    const l = name.trim().toLowerCase();
    if (l.includes("hideout")) return "hideout";
    if (
      [
        "clearfell encampment",
        "the ardura caravan",
        "ardura caravan",
        "ziggurat encampment",
        "the ziggurat encampment",
        "the ziggurat refuge",
        "ziggurat refuge",
        "kingsmarch",
        "the hideaway",
        "hideaway",
        "all that remains",
        "the refuge",
        "the khari bazaar",
        "khari bazaar",
        "the glade",
      ].includes(l)
    ) {
      return "town";
    }
    if (
      [
        "the burning monolith",
        "the iron citadel",
        "iron citadel",
        "the copper citadel",
        "copper citadel",
        "the stone citadel",
        "stone citadel",
        "twisted domain",
        "crux of nothingness",
        "simulacrum",
        "the arbiter of ash",
      ].includes(l) ||
      l.includes("citadel") ||
      l.includes("monolith")
    ) {
      return "pinnacle";
    }
    return "campaign";
  };

  const isIgnoredScene = (raw: string): boolean => {
    const t = raw.trim().toLowerCase();
    if (!t) return true;
    if (isLocalizedUiSceneSentinel(raw)) return true;
    if (
      [
        "(null)",
        "null",
        "(unknown)",
        "unknown",
        "(none)",
        "none",
        "(empty)",
        "empty",
        "atlas",
        "worldmap",
        "world map",
        "login",
        "character_select",
        "characterselect",
        "selectcharacter",
        "loading",
        "title",
        "cruel",
        "endgame",
      ].includes(t)
    ) {
      return true;
    }
    if (t.startsWith("menu")) return true;
    return /^(?:act|interlude)\s+\d+$/.test(t);
  };

  // Pass 1: parse all lines chronologically and harvest batch-wide other-player evidence
  // (including joins/leaves/whispers that appear AFTER an actor's earlier level-up).
  type ParsedLineEvent =
    | {
        kind: "areaGenerated";
        ts: number;
        areaLevel: number;
        areaCode: string;
        seed: string | null;
        zoneKind: string;
      }
    | { kind: "zoneLabel"; ts: number; zoneName: string; fromSceneFallback: boolean }
    | { kind: "levelUp"; ts: number; characterName: string; className: string; level: number }
    | { kind: "playerDeath"; ts: number; characterName: string }
    | { kind: "playerAreaPresence"; ts: number; playerName: string; joined: boolean }
    | {
        kind: "tradeWhisper";
        ts: number;
        whisper: NonNullable<ReturnType<typeof parseLocalizedTradeWhisper>>;
      };

  const parsedEvents: ParsedLineEvent[] = [];
  const prepassKnownOthers = new Set<string>();

  for (const rawLine of lines) {
    const cleaned = rawLine.replace(/^\uFEFF/, "").trim();
    if (!cleaned) continue;
    const hdr = cleaned.match(
      /^(\d{4}\/\d{2}\/\d{2})\s+(\d{2}:\d{2}:\d{2})\s+\d+\s+[0-9a-fA-F]+\s+\[(?:INFO|DEBUG|WARN|CRIT)\s+Client\s+\d+\]\s+(.*)$/,
    );
    if (!hdr) continue;

    const tsMs = Date.parse(`${hdr[1].replace(/\//g, "-")}T${hdr[2]}`);
    const ts = Number.isFinite(tsMs) ? Math.floor(tsMs / 1000) : now;
    const payload = hdr[3];

    const genM = payload.match(/^Generating level (\d+) area "([^"]+)"(?:\s+with seed (\d+))?/);
    if (genM) {
      const areaLevel = Number.parseInt(genM[1], 10);
      const areaCode = genM[2];
      const seed = genM[3] ?? null;
      parsedEvents.push({
        kind: "areaGenerated",
        ts,
        areaLevel,
        areaCode,
        seed,
        zoneKind: classifyCode(areaCode, areaLevel),
      });
      continue;
    }

    const sceneM = payload.match(/^\[SCENE\]\s+Set Source\s+\[([^\]]+)\]/);
    const sysEvent = payload.startsWith(": ")
      ? parseLocalizedSystemEvent(payload.slice(2), isIgnoredScene)
      : payload.startsWith("You have entered ")
        ? parseLocalizedSystemEvent(payload, isIgnoredScene)
        : null;
    const rawZoneName =
      sysEvent?.kind === "zoneEntered"
        ? sysEvent.zoneName
        : sceneM
          ? sceneM[1].trim()
          : null;
    if (rawZoneName !== null) {
      if (isIgnoredScene(rawZoneName)) continue;
      parsedEvents.push({
        kind: "zoneLabel",
        ts,
        zoneName: rawZoneName,
        fromSceneFallback: sysEvent?.kind !== "zoneEntered",
      });
      continue;
    }

    if (sysEvent && sysEvent.kind !== "zoneEntered") {
      if (sysEvent.kind === "levelUp") {
        parsedEvents.push({
          kind: "levelUp",
          ts,
          characterName: sysEvent.characterName,
          className: sysEvent.className,
          level: sysEvent.level,
        });
        continue;
      }
      if (sysEvent.kind === "playerDeath") {
        parsedEvents.push({
          kind: "playerDeath",
          ts,
          characterName: sysEvent.characterName,
        });
        continue;
      }
      if (sysEvent.kind === "playerAreaPresence") {
        const k = normalizeCharacterKey(sysEvent.playerName);
        if (k) prepassKnownOthers.add(k);
        parsedEvents.push({
          kind: "playerAreaPresence",
          ts,
          playerName: sysEvent.playerName,
          joined: sysEvent.joined,
        });
        continue;
      }
    }

    const dirMatch = matchWhisperDirectionPrefix(payload);
    if (dirMatch) {
      const parsedWhisper = parseLocalizedTradeWhisper(
        dirMatch.direction,
        dirMatch.rest,
        dirMatch.localeHints,
        customRegexes,
      );
      if (parsedWhisper) {
        const k = normalizeCharacterKey(parsedWhisper.playerName);
        if (k) prepassKnownOthers.add(k);
        parsedEvents.push({ kind: "tradeWhisper", ts, whisper: parsedWhisper });
      }
    }
  }

  // Pass 2: isolated chronological replay with buffered presence & strict identity rules
  const tracker = new OtherPlayerTrackerTs();
  let bufferedPresence: Array<{ playerName: string; joined: boolean }> = [];
  const MAX_BUFFERED_PRESENCE = 64;

  interface ReducedZoneTransition {
    identity: number;
    source: "areaGenerated" | "systemZoneEntered" | "sceneFallback";
    labelSource: "codeFallback" | "scene" | "system";
    isEnrichment: boolean;
    areaCode: string | null;
    areaLevel: number | null;
    seed: string | null;
    zoneKind: string;
    displayLabel: string;
    timestamp: number;
  }

  let nextTransitionId = 1;
  let pendingGen: {
    identity: number;
    areaCode: string;
    areaLevel: number;
    seed: string | null;
    zoneKind: string;
    labelSource: "codeFallback" | "scene" | "system";
    displayLabel: string;
    timestamp: number;
  } | null = null;
  let provisional: { zoneName: string; fromSceneFallback: boolean; timestamp: number } | null = null;
  let lastCommittedUnpaired: { zoneName: string; timestamp: number } | null = null;
  const getLastCommittedUnpaired = () => lastCommittedUnpaired;
  const getActiveRun = () => activeRun;
  let lastTransitionIdentity: number | null = null;
  let lastCampaignTransitionId: number | null = null;

  const deliverPresence = (p: { playerName: string; joined: boolean }) => {
    const key = tracker.onPresence(p.playerName, p.joined);
    if (key && pinnedKey && key === pinnedKey) {
      ld.pinConflict = true;
      identityChanged = true;
    }
    const who = p.playerName.trim().toLowerCase();
    for (const w of whispers) {
      if (w.status === "active" && w.playerName.trim().toLowerCase() === who) {
        w.inHideout = p.joined;
      }
    }
  };

  const drainBufferedPresence = () => {
    if (bufferedPresence.length === 0) return;
    const items = bufferedPresence;
    bufferedPresence = [];
    for (const item of items) {
      deliverPresence(item);
    }
  };

  const commitProvisional = (p: {
    zoneName: string;
    fromSceneFallback: boolean;
    timestamp: number;
  }): ReducedZoneTransition => {
    const identity = nextTransitionId++;
    lastCommittedUnpaired = { zoneName: p.zoneName, timestamp: p.timestamp };
    return {
      identity,
      source: p.fromSceneFallback ? "sceneFallback" : "systemZoneEntered",
      labelSource: p.fromSceneFallback ? "scene" : "system",
      isEnrichment: false,
      areaCode: null,
      areaLevel: null,
      seed: null,
      zoneKind: classifyName(p.zoneName),
      displayLabel: p.zoneName,
      timestamp: p.timestamp,
    };
  };

  const flushExpiredProvisionalAndPresence = (nowTs: number) => {
    if (provisional && nowTs - provisional.timestamp > 2) {
      const p = provisional;
      provisional = null;
      applyZoneTransition(commitProvisional(p));
      drainBufferedPresence();
    }
  };

  const flushAllProvisionalAndPresence = () => {
    if (!provisional) {
      drainBufferedPresence();
      return;
    }
    const p = provisional;
    provisional = null;
    applyZoneTransition(commitProvisional(p));
    drainBufferedPresence();
  };

  const closeActiveRun = (endTs: number) => {
    if (!activeRun) return;
    if (activeRun.readOnlyDuplicate) {
      activeRun = null;
      return;
    }
    if (activeRun.pausedAt !== null) {
      activeRun.hideoutSecs += Math.min(1800, Math.max(0, endTs - activeRun.pausedAt));
    } else {
      activeRun.durationSecs += Math.max(0, endTs - activeRun.lastResumedAt);
    }
    if (activeRun.durationSecs < 2 && activeRun.hideoutSecs === 0 && activeRun.deaths === 0) {
      const dropId = activeRun.id;
      mapStore.runs = mapStore.runs.filter((r) => r.id !== dropId);
      activeRun = null;
      return;
    }
    activeRun.endedAt = Math.max(activeRun.startedAt, endTs);
    if (activeSession && (activeRun.zoneKind === "map" || activeRun.zoneKind === "pinnacle")) {
      activeSession.activeElapsedSecs =
        (activeSession.activeElapsedSecs ?? 0) + activeRun.durationSecs + activeRun.hideoutSecs;
      activeSession.lastActiveAt = endTs;
    }
    activeRun = null;
  };

  const applyCampaignTransition = (tr: ReducedZoneTransition) => {
    if (tr.isEnrichment && lastCampaignTransitionId === tr.identity) return;
    const codeLower = tr.areaCode?.trim().toLowerCase() ?? "";
    const zoneLower = tr.displayLabel.trim().toLowerCase();
    const normZone = zoneLower.replace(/^the\s+/, "");
    let matchedActId: string | null = null;
    let matchedZone: { id: string; name: string } | null = null;

    if (codeLower) {
      for (const act of BUILTIN_DATA.acts) {
        const hit = act.zones.find((z) =>
          (z.areaCodes ?? []).some((c) => c.trim().toLowerCase() === codeLower),
        );
        if (hit) {
          matchedActId = act.id;
          matchedZone = hit;
          break;
        }
      }
    }
    if (!matchedZone) {
      for (const act of BUILTIN_DATA.acts) {
        const hit = act.zones.find(
          (z) =>
            z.name.toLowerCase() === zoneLower ||
            z.name.toLowerCase().replace(/^the\s+/, "") === normZone ||
            (z.zoneAliases ?? []).some(
              (al) =>
                al.toLowerCase() === zoneLower ||
                al.toLowerCase().replace(/^the\s+/, "") === normZone,
            ),
        );
        if (hit) {
          matchedActId = act.id;
          matchedZone = hit;
          break;
        }
      }
    }
    if (matchedActId && matchedZone) {
      campStore.selectedActId = matchedActId;
      campStore.selectedZoneId = matchedZone.id;
      campStore.liveZoneId = matchedZone.id;
      campStore.lastAutoAdvancedZone = matchedZone.name;
      campStore.lastAutoAdvancedAt = tr.timestamp;
      if (!campStore.visitedZoneIds.includes(matchedZone.id)) {
        campStore.visitedZoneIds.push(matchedZone.id);
      }
      lastCampaignTransitionId = tr.identity;
    }
  };

  const applyZoneTransition = (tr: ReducedZoneTransition) => {
    applyCampaignTransition(tr);

    if (tr.isEnrichment) {
      if (lastTransitionIdentity !== tr.identity) return;
      replayZoneName = tr.displayLabel;
      mapStore.liveZoneName = tr.displayLabel;
      if (activeRun && !activeRun.readOnlyDuplicate && activeRun.transitionId === tr.identity) {
        activeRun.mapName = tr.displayLabel;
      }
      return;
    }

    if (
      tr.source === "sceneFallback" &&
      !tr.areaCode &&
      replayZoneName &&
      replayZoneName.toLowerCase() === tr.displayLabel.toLowerCase()
    ) {
      return;
    }

    // Safeguard 1: Portal re-entry & same-seed checkpoint respawn
    if (activeRun && (activeRun.zoneKind === "map" || activeRun.zoneKind === "pinnacle")) {
      const sameName = activeRun.mapName.toLowerCase() === tr.displayLabel.toLowerCase();
      const sameCode = Boolean(
        tr.areaCode &&
          activeRun.areaCode &&
          activeRun.areaCode.toLowerCase() === tr.areaCode.toLowerCase(),
      );
      const sameSeed = Boolean(tr.seed && tr.seed === activeRun.seed && (sameName || sameCode));
      if (activeRun.pausedAt !== null) {
        if (
          sameSeed ||
          (!tr.areaCode &&
            sameName &&
            tr.timestamp - activeRun.pausedAt >= 0 &&
            tr.timestamp - activeRun.pausedAt <= 900)
        ) {
          tracker.onNewPhysicalArea();
          if (!activeRun.readOnlyDuplicate) {
            activeRun.hideoutSecs += Math.min(1800, Math.max(0, tr.timestamp - activeRun.pausedAt));
          }
          activeRun.pausedAt = null;
          activeRun.lastResumedAt = tr.timestamp;
          activeRun.transitionId = tr.identity;
          lastTransitionIdentity = tr.identity;
          replayZoneName = activeRun.mapName;
          replayZoneKind = activeRun.zoneKind;
          mapStore.liveZoneName = activeRun.mapName;
          mapStore.liveZoneKind = activeRun.zoneKind;
          mapStore.liveAreaLevel = activeRun.areaLevel;
          mapStore.liveEnteredAt = tr.timestamp;
          return;
        }
      } else if (sameSeed) {
        // Same-instance checkpoint respawn: preserve occupancy!
        if (!activeRun.readOnlyDuplicate) {
          activeRun.durationSecs += Math.max(0, tr.timestamp - activeRun.lastResumedAt);
        }
        activeRun.lastResumedAt = tr.timestamp;
        activeRun.transitionId = tr.identity;
        lastTransitionIdentity = tr.identity;
        mapStore.liveEnteredAt = tr.timestamp;
        return;
      }
    }

    // Unknown unpaired scene cannot create a campaign run
    if (tr.source === "sceneFallback" && !tr.areaCode && tr.zoneKind === "campaign") {
      return;
    }

    const zoneKind = tr.areaCode ? tr.zoneKind : classifyName(tr.displayLabel);
    lastTransitionIdentity = tr.identity;
    // Clear occupancy once per accepted new physical area before any early return!
    tracker.onNewPhysicalArea();

    // Solo G1_2 campaign reroll guard (preserve pin!)
    if (
      !pinnedKey &&
      tr.areaCode?.toLowerCase() === "g1_2" &&
      (tr.areaLevel ?? 99) <= 5 &&
      (replayEstablishedLevel ?? 0) >= 60
    ) {
      replayAwaitingIdentity = true;
      replayEstablishedKey = null;
      replayEstablishedLevel = null;
    }

    replayZoneName = tr.displayLabel;
    replayZoneKind = zoneKind;

    if (zoneKind === "hideout" || zoneKind === "town") {
      if (activeRun) {
        if (activeRun.zoneKind === "map" || activeRun.zoneKind === "pinnacle") {
          if (activeRun.pausedAt === null) {
            if (!activeRun.readOnlyDuplicate) {
              activeRun.durationSecs += Math.max(0, tr.timestamp - activeRun.lastResumedAt);
            }
            activeRun.pausedAt = tr.timestamp;
          }
        } else {
          closeActiveRun(tr.timestamp);
        }
      }
      mapStore.liveZoneName = tr.displayLabel;
      mapStore.liveZoneKind = zoneKind;
      mapStore.liveAreaLevel = tr.areaLevel ?? null;
      mapStore.liveEnteredAt = tr.timestamp;
      return;
    }

    closeActiveRun(tr.timestamp);
    const sess = ensureSession(tr.timestamp);
    const dup = mapStore.runs.find(
      (r) =>
        r.league === league &&
        r.startedAt === tr.timestamp &&
        ((tr.areaCode && r.areaCode === tr.areaCode) || r.mapName === tr.displayLabel),
    );
    if (dup) {
      activeRun = Object.assign({ ...dup }, {
        seed: tr.seed,
        lastResumedAt: tr.timestamp,
        pausedAt: null,
        transitionId: tr.identity,
        readOnlyDuplicate: true,
      });
    } else {
      const currentCharName =
        resolveDevLeagueIdentity(mapStore, league).characterProfile?.characterName ?? "";
      const rec: MapRunRecord = {
        id: mapStore.nextId++,
        sessionId: sess.id,
        league,
        characterName: replayAwaitingIdentity ? "" : currentCharName,
        mapName: tr.displayLabel,
        areaCode: tr.areaCode ?? "",
        areaLevel: tr.areaLevel ?? 0,
        zoneKind,
        startedAt: tr.timestamp,
        endedAt: null,
        durationSecs: 0,
        hideoutSecs: 0,
        deaths: 0,
        netCurrencyExalt: null,
        netCurrencyDivine: null,
        stashStartSnapshotId: null,
        stashEndSnapshotId: null,
      };
      mapStore.runs.unshift(rec);
      activeRun = Object.assign(rec, {
        seed: tr.seed,
        lastResumedAt: tr.timestamp,
        pausedAt: null,
        transitionId: tr.identity,
        readOnlyDuplicate: false,
      });
      if (zoneKind === "campaign") campaignSplitsImported++;
      else mapRunsImported++;
    }
    mapStore.liveZoneName = tr.displayLabel;
    mapStore.liveZoneKind = zoneKind;
    mapStore.liveAreaLevel = tr.areaLevel ?? null;
    mapStore.liveEnteredAt = tr.timestamp;
  };

  const recordUnverifiedCandidate = (
    displayName: string,
    className: string | null,
    level: number | null,
    ts: number,
  ) => {
    const key = normalizeCharacterKey(displayName);
    if (!key || prepassKnownOthers.has(key) || tracker.isKnownOther(key) || removedKeySet.has(key)) {
      return;
    }
    const existingIdx = ld.unverifiedCandidates.findIndex(
      (c) => normalizeCharacterKey(c.displayName) === key,
    );
    if (existingIdx >= 0) {
      const prev = ld.unverifiedCandidates[existingIdx];
      ld.unverifiedCandidates.splice(existingIdx, 1);
      ld.unverifiedCandidates.push({
        displayName: displayName.trim(),
        className: className || prev.className,
        level: level ?? prev.level,
        lastSeenAt: Math.max(ts, prev.lastSeenAt),
      });
    } else {
      while (ld.unverifiedCandidates.length >= MAX_UNVERIFIED_CANDIDATES) {
        ld.unverifiedCandidates.shift();
      }
      ld.unverifiedCandidates.push({
        displayName: displayName.trim(),
        className,
        level,
        lastSeenAt: ts,
      });
    }
    identityChanged = true;
  };

  for (const ev of parsedEvents) {
    replayLastTs = Math.max(replayLastTs, ev.ts);

    if (ev.kind === "areaGenerated") {
      eventsParsed++;
      let mergedLabel: { label: string; src: "scene" | "system" } | null = null;
      let deferredPresenceToDrain = false;
      if (provisional) {
        const dt = ev.ts - provisional.timestamp;
        const compat = !(ev.zoneKind !== "hideout" && classifyName(provisional.zoneName) === "hideout");
        if (compat && dt >= 0 && dt <= 2) {
          mergedLabel = {
            label: provisional.zoneName,
            src: provisional.fromSceneFallback ? "scene" : "system",
          };
          provisional = null;
          deferredPresenceToDrain = true;
        } else {
          const p = provisional;
          provisional = null;
          applyZoneTransition(commitProvisional(p));
          drainBufferedPresence();
        }
      }

      const identity = nextTransitionId++;
      const displayLabel = mergedLabel ? mergedLabel.label : humanizeAreaCode(ev.areaCode);
      const labelSource = mergedLabel ? mergedLabel.src : "codeFallback";
      pendingGen = {
        identity,
        areaCode: ev.areaCode,
        areaLevel: ev.areaLevel,
        seed: ev.seed,
        zoneKind: ev.zoneKind,
        labelSource,
        displayLabel,
        timestamp: ev.ts,
      };
      applyZoneTransition({
        identity,
        source: "areaGenerated",
        labelSource,
        isEnrichment: false,
        areaCode: ev.areaCode,
        areaLevel: ev.areaLevel,
        seed: ev.seed,
        zoneKind: ev.zoneKind,
        displayLabel,
        timestamp: ev.ts,
      });
      if (deferredPresenceToDrain) drainBufferedPresence();
      continue;
    }

    if (ev.kind === "zoneLabel") {
      eventsParsed++;
      flushExpiredProvisionalAndPresence(ev.ts);

      let handledByGen = false;
      if (pendingGen) {
        const dt = ev.ts - pendingGen.timestamp;
        if (dt >= -2 && dt <= 20) {
          if (pendingGen.labelSource === "system") {
            if (pendingGen.displayLabel.toLowerCase() === ev.zoneName.toLowerCase()) {
              handledByGen = true;
            } else {
              pendingGen = null;
            }
          } else if (pendingGen.labelSource === "scene") {
            if (ev.fromSceneFallback) {
              if (pendingGen.displayLabel.toLowerCase() === ev.zoneName.toLowerCase()) {
                handledByGen = true;
              } else {
                pendingGen = null;
              }
            } else if (
              pendingGen.zoneKind !== "hideout" &&
              classifyName(ev.zoneName) === "hideout"
            ) {
              pendingGen = null;
            } else {
              pendingGen.labelSource = "system";
              pendingGen.displayLabel = ev.zoneName;
              applyZoneTransition({
                identity: pendingGen.identity,
                source: "systemZoneEntered",
                labelSource: "system",
                isEnrichment: true,
                areaCode: pendingGen.areaCode,
                areaLevel: pendingGen.areaLevel,
                seed: pendingGen.seed,
                zoneKind: pendingGen.zoneKind,
                displayLabel: ev.zoneName,
                timestamp: pendingGen.timestamp,
              });
              handledByGen = true;
            }
          } else {
            if (pendingGen.zoneKind !== "hideout" && classifyName(ev.zoneName) === "hideout") {
              pendingGen = null;
            } else {
              pendingGen.labelSource = ev.fromSceneFallback ? "scene" : "system";
              pendingGen.displayLabel = ev.zoneName;
              applyZoneTransition({
                identity: pendingGen.identity,
                source: ev.fromSceneFallback ? "sceneFallback" : "systemZoneEntered",
                labelSource: pendingGen.labelSource,
                isEnrichment: true,
                areaCode: pendingGen.areaCode,
                areaLevel: pendingGen.areaLevel,
                seed: pendingGen.seed,
                zoneKind: pendingGen.zoneKind,
                displayLabel: ev.zoneName,
                timestamp: pendingGen.timestamp,
              });
              handledByGen = true;
            }
          }
        } else {
          pendingGen = null;
        }
      }

      if (handledByGen) continue;

      const lastUnpaired = getLastCommittedUnpaired();
      if (
        ev.fromSceneFallback &&
        lastUnpaired &&
        lastUnpaired.zoneName.toLowerCase() === ev.zoneName.toLowerCase() &&
        Math.abs(ev.ts - lastUnpaired.timestamp) <= 2
      ) {
        continue;
      }

      if (provisional) {
        if (
          provisional.zoneName.toLowerCase() === ev.zoneName.toLowerCase() &&
          Math.abs(ev.ts - provisional.timestamp) <= 2
        ) {
          if (!ev.fromSceneFallback && provisional.fromSceneFallback) {
            provisional.fromSceneFallback = false;
            provisional.zoneName = ev.zoneName;
          }
          continue;
        }
        const prev = provisional;
        provisional = null;
        applyZoneTransition(commitProvisional(prev));
        drainBufferedPresence();
      }

      provisional = {
        zoneName: ev.zoneName,
        fromSceneFallback: ev.fromSceneFallback,
        timestamp: ev.ts,
      };
      continue;
    }

    if (ev.kind === "playerAreaPresence") {
      eventsParsed++;
      if (provisional) {
        if (bufferedPresence.length >= MAX_BUFFERED_PRESENCE) {
          flushAllProvisionalAndPresence();
          deliverPresence(ev);
        } else {
          bufferedPresence.push({ playerName: ev.playerName, joined: ev.joined });
        }
      } else {
        deliverPresence(ev);
      }
      continue;
    }

    if (ev.kind === "tradeWhisper") {
      eventsParsed++;
      const w = ev.whisper;
      const wKey = tracker.onTradeCounterparty(w.playerName);
      if (wKey && pinnedKey && wKey === pinnedKey) {
        ld.pinConflict = true;
        identityChanged = true;
      }
      const dupW = whispers.some(
        (existing) =>
          existing.direction === w.direction &&
          existing.playerName === w.playerName &&
          existing.rawMessage === w.rawMessage &&
          existing.receivedAt === ev.ts,
      );
      if (!dupW) {
        const isFresh = now - ev.ts <= 600;
        whispers.unshift({
          id: mapStore.nextId++,
          direction: w.direction,
          playerName: w.playerName,
          guild: w.guild,
          itemName: w.itemName,
          priceAmount: w.priceAmount,
          priceCurrency: w.priceCurrency,
          league: w.league,
          stashTab: w.stashTab,
          stashX: w.stashX,
          stashY: w.stashY,
          rawMessage: w.rawMessage,
          status: isFresh ? "active" : "done",
          inHideout: false,
          receivedAt: ev.ts,
        });
        whispersImported++;
      }
      continue;
    }

    // Flush held provisional zone + buffered presence BEFORE LevelUp/PlayerDeath
    flushAllProvisionalAndPresence();

    if (ev.kind === "levelUp") {
      eventsParsed++;
      const key = normalizeCharacterKey(ev.characterName);
      if (!key) continue;
      const isKnownOther = tracker.isKnownOther(key) || prepassKnownOthers.has(key);
      if (pinnedKey && key === pinnedKey && isKnownOther) {
        ld.pinConflict = true;
        identityChanged = true;
      }
      if (
        ld.confirmedAutoCharacterName &&
        normalizeCharacterKey(ld.confirmedAutoCharacterName) === key &&
        isKnownOther
      ) {
        ld.confirmedAutoCharacterName = null;
        replayEstablishedKey = null;
        identityChanged = true;
      }
      const curRun = getActiveRun();
      const hasUnpausedEndgameRun = Boolean(
        curRun &&
          curRun.pausedAt === null &&
          (curRun.zoneKind === "map" || curRun.zoneKind === "pinnacle"),
      );
      const { decision } = decideActorOwnershipTs(ev.characterName, {
        actorKind: "levelUp",
        pinnedKey,
        pinConflict: ld.pinConflict,
        establishedKey: replayEstablishedKey,
        awaitingIdentity: replayAwaitingIdentity,
        isKnownOther,
        isRemoved: removedKeySet.has(key),
        isDisqualifiedReview: false,
        otherPlayersInArea: tracker.otherPlayersInCurrentArea(),
        zoneKind: replayZoneKind,
        hasUnpausedEndgameRun,
        streamUncertain: false,
      });

      if (decision === "rejectOfferUnverified") {
        recordUnverifiedCandidate(ev.characterName, ev.className || null, ev.level, ev.ts);
        continue;
      }
      if (decision !== "acceptCurrent" && decision !== "acceptSoloSwitch") {
        continue;
      }

      const canonicalName =
        ld.leveling.find((r) => normalizeCharacterKey(r.characterName) === key)?.characterName ??
        ev.characterName.trim();
      const switchedKey = replayEstablishedKey !== key;
      replayEstablishedKey = key;
      replayEstablishedLevel = switchedKey
        ? ev.level
        : Math.max(replayEstablishedLevel ?? 0, ev.level);
      replayAwaitingIdentity = false;

      if (ev.className.trim()) {
        const curObs = ld.classFreshnessByKey?.[key];
        if (
          shouldReplaceClassObservationTs(
            curObs?.className,
            curObs?.observedAt,
            curObs?.sourceRank ?? CLASS_RANK_NONE,
            ev.className,
            ev.ts,
            CLASS_RANK_REPLAY_OR_DB,
          )
        ) {
          ld.classFreshnessByKey = ld.classFreshnessByKey ?? {};
          ld.classFreshnessByKey[key] = {
            className: ev.className.trim(),
            observedAt: ev.ts,
            sourceRank: CLASS_RANK_REPLAY_OR_DB,
          };
          identityChanged = true;
        }
      }

      const existingRow = ld.leveling.find(
        (e) => normalizeCharacterKey(e.characterName) === key && e.level === ev.level,
      );
      if (!existingRow) {
        const sameCharRows = ld.leveling.filter(
          (e) => normalizeCharacterKey(e.characterName) === key,
        );
        const prev = [...sameCharRows]
          .filter((e) => e.level < ev.level)
          .sort((a, b) => b.level - a.level)[0];
        const firstTs = sameCharRows.reduce((m, e) => Math.min(m, e.recordedAt), ev.ts);
        ld.leveling.push({
          id: mapStore.nextId++,
          characterName: canonicalName,
          className: ev.className,
          level: ev.level,
          zoneName: replayZoneName ?? "",
          splitSecs: prev ? Math.max(0, ev.ts - prev.recordedAt) : null,
          elapsedSecs: Math.max(0, ev.ts - firstTs),
          recordedAt: ev.ts,
        });
        levelingEventsImported++;
        identityChanged = true;
      } else {
        if (ev.className.trim() && (!existingRow.className.trim() || ev.ts >= existingRow.recordedAt)) {
          existingRow.className = ev.className.trim();
          identityChanged = true;
        }
        if (ev.ts < existingRow.recordedAt) {
          existingRow.recordedAt = ev.ts;
          identityChanged = true;
        }
      }

      // Apply single class freshness rule & monotonic level (INCLUDING when pinned!)
      const prevProfKey = ld.characterProfile
        ? normalizeCharacterKey(ld.characterProfile.characterName)
        : null;
      const freshObs = ld.classFreshnessByKey?.[key];
      if (!ld.characterProfile || prevProfKey !== key) {
        ld.characterProfile = {
          characterName: canonicalName,
          className: freshObs?.className ?? (ev.className.trim() || null),
          level: ev.level,
          lastZoneName: replayZoneName ?? null,
          updatedAt: ev.ts,
        };
        identityChanged = true;
      } else {
        const nextClass = freshObs?.className ?? ld.characterProfile.className;
        const nextLevel = Math.max(ld.characterProfile.level ?? 0, ev.level);
        if (
          nextClass !== ld.characterProfile.className ||
          nextLevel !== ld.characterProfile.level ||
          ev.ts > ld.characterProfile.updatedAt
        ) {
          ld.characterProfile = {
            characterName: canonicalName,
            className: nextClass,
            level: nextLevel,
            lastZoneName:
              ev.ts >= ld.characterProfile.updatedAt
                ? (replayZoneName ?? ld.characterProfile.lastZoneName)
                : ld.characterProfile.lastZoneName,
            updatedAt: Math.max(ld.characterProfile.updatedAt, ev.ts),
          };
          identityChanged = true;
        }
      }
      if (activeSession && (!activeSession.characterName || decision === "acceptSoloSwitch")) {
        activeSession.characterName = canonicalName;
      }
      continue;
    }

    if (ev.kind === "playerDeath") {
      eventsParsed++;
      const key = normalizeCharacterKey(ev.characterName);
      if (!key) continue;
      const isKnownOther = tracker.isKnownOther(key) || prepassKnownOthers.has(key);
      if (pinnedKey && key === pinnedKey && isKnownOther) {
        ld.pinConflict = true;
        identityChanged = true;
      }
      if (
        ld.confirmedAutoCharacterName &&
        normalizeCharacterKey(ld.confirmedAutoCharacterName) === key &&
        isKnownOther
      ) {
        ld.confirmedAutoCharacterName = null;
        replayEstablishedKey = null;
        identityChanged = true;
      }
      const curRun = getActiveRun();
      const hasUnpausedEndgameRun = Boolean(
        curRun &&
          curRun.pausedAt === null &&
          (curRun.zoneKind === "map" || curRun.zoneKind === "pinnacle"),
      );
      const { decision } = decideActorOwnershipTs(ev.characterName, {
        actorKind: "playerDeath",
        pinnedKey,
        pinConflict: ld.pinConflict,
        establishedKey: replayEstablishedKey,
        awaitingIdentity: replayAwaitingIdentity,
        isKnownOther,
        isRemoved: removedKeySet.has(key),
        isDisqualifiedReview: false,
        otherPlayersInArea: tracker.otherPlayersInCurrentArea(),
        zoneKind: replayZoneKind,
        hasUnpausedEndgameRun,
        streamUncertain: false,
      });

      if (decision === "rejectOfferUnverified") {
        recordUnverifiedCandidate(ev.characterName, null, null, ev.ts);
        continue;
      }
      if (decision !== "acceptCurrent") {
        continue;
      }

      const currentRun = getActiveRun();
      if (
        currentRun &&
        !currentRun.readOnlyDuplicate &&
        currentRun.pausedAt === null &&
        replayZoneKind === currentRun.zoneKind
      ) {
        currentRun.deaths += 1;
      }
      continue;
    }
  }

  // Flush any trailing provisional zone + buffered presence at EOF
  flushAllProvisionalAndPresence();

  // Finalize replay-only open run at last observed historical timestamp (never leave orphan open run)
  if (getActiveRun()) {
    closeActiveRun(replayLastTs || mapStore.liveEnteredAt || now);
  }

  if (identityChanged) {
    ld.identityRevision += 1;
  }

  const resolvedAfter = resolveDevLeagueIdentity(mapStore, league);
  devWriteMapping(mapStore);
  devWriteCampaign(campStore);
  devWriteWhispers(whispers);

  return {
    todayDate,
    linesScanned: lines.filter((l) => l.trim().length > 0).length,
    eventsParsed,
    mapRunsImported,
    campaignSplitsImported,
    levelingEventsImported,
    whispersImported,
    detectedCharacter: resolvedAfter.characterProfile?.characterName ?? null,
    truncatedByCap: false,
  };
}

// ---------------------------------------------------------------------------
// Mapping & Character Analytics Commands
// ---------------------------------------------------------------------------

export async function fetchMappingDashboard(
  league: string,
  sessionId?: number | null,
): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_get_dashboard", {
      league,
      sessionId: sessionId ?? null,
    });
  }
  return buildDevMappingDashboard(league, sessionId);
}

export async function startMappingSession(
  league: string,
  notes?: string,
): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_start_session", {
      league,
      notes: notes ?? null,
    });
  }
  const store = devReadMapping();
  const now = Math.floor(Date.now() / 1000);
  for (const s of store.sessions) {
    if (s.league === league && s.active) {
      s.active = false;
      s.endedAt = s.endedAt ?? now;
    }
  }
  const resolved = resolveDevLeagueIdentity(store, league);
  const created: MappingSessionRecord = {
    id: store.nextId++,
    league,
    characterName: resolved.characterProfile?.characterName ?? "",
    startedAt: now,
    endedAt: null,
    active: true,
    startStashSnapshotId: null,
    latestStashSnapshotId: null,
    notes: notes ?? "",
  };
  store.sessions.unshift(created);
  devWriteMapping(store);
  return buildDevMappingDashboard(league, created.id);
}

export async function resetMappingSession(league: string): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_reset_session", { league });
  }
  const store = devReadMapping();
  const active = store.sessions.find((s) => s.league === league && s.active);
  if (active) {
    store.runs = store.runs.filter((r) => r.sessionId !== active.id);
    active.active = false;
    active.endedAt = Math.floor(Date.now() / 1000);
  }
  devWriteMapping(store);
  return startMappingSession(league, "Reset session");
}

export async function deleteMapRun(
  league: string,
  runId: number,
  sessionId?: number | null,
): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_delete_run", {
      league,
      runId,
      sessionId: sessionId ?? null,
    });
  }
  const store = devReadMapping();
  store.runs = store.runs.filter((r) => r.id !== runId);
  devWriteMapping(store);
  return buildDevMappingDashboard(league, sessionId);
}

export async function setPinnedCharacter(
  league: string,
  characterName: string | null,
  sessionId: number | null,
  identityRevision: number,
): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_set_pinned_character", {
      league,
      characterName,
      sessionId,
      identityRevision,
    });
  }
  const store = devReadMapping();
  const ld = ensureDevLeagueData(store, league);
  if (identityRevision !== ld.identityRevision) {
    throw new Error("Character list changed. Please retry your selection.");
  }
  if (sessionId !== null) {
    const owns = store.sessions.some((s) => s.id === sessionId && s.league === league);
    if (!owns) throw new Error("Selected session does not belong to this league.");
  }
  if (characterName === null || characterName.trim() === "") {
    ld.pinnedCharacterName = null;
    ld.pinConflict = false;
  } else {
    const key = normalizeCharacterKey(characterName);
    if (!key) throw new Error("Invalid character name.");
    const removedSet = new Set(
      ld.removedCharacterNames.map(normalizeCharacterKey).filter(Boolean),
    );
    if (removedSet.has(key)) {
      throw new Error("Allow future detection for this name before pinning it.");
    }
    const resolved = resolveDevLeagueIdentity(store, league);
    const matchingChoice = resolved.characterChoices.find(
      (c) => normalizeCharacterKey(c.characterName) === key && c.canPin,
    );
    if (!matchingChoice) {
      throw new Error("Character is not available to pin in this league.");
    }
    ld.pinnedCharacterName = matchingChoice.characterName;
    // Explicit confirmation seeds this league's confirmed Auto identity; unpinning retains it.
    ld.confirmedAutoCharacterName = matchingChoice.characterName;
    ld.pinConflict = false;
    const candMatch = ld.unverifiedCandidates.find(
      (c) => normalizeCharacterKey(c.displayName) === key,
    );
    if (candMatch) {
      if (candMatch.className?.trim()) {
        ld.classFreshnessByKey = ld.classFreshnessByKey ?? {};
        const curObs = ld.classFreshnessByKey[key];
        if (
          shouldReplaceClassObservationTs(
            curObs?.className,
            curObs?.observedAt,
            curObs?.sourceRank ?? CLASS_RANK_NONE,
            candMatch.className,
            candMatch.lastSeenAt,
            CLASS_RANK_CANDIDATE_OR_HYDRATION,
          )
        ) {
          ld.classFreshnessByKey[key] = {
            className: candMatch.className.trim(),
            observedAt: candMatch.lastSeenAt,
            sourceRank: CLASS_RANK_CANDIDATE_OR_HYDRATION,
          };
        }
      }
      ld.characterProfile = {
        characterName: matchingChoice.characterName,
        className:
          ld.classFreshnessByKey?.[key]?.className ??
          candMatch.className ??
          matchingChoice.className,
        level: candMatch.level ?? matchingChoice.level,
        lastZoneName: null,
        updatedAt: candMatch.lastSeenAt,
      };
    } else {
      ld.characterProfile = null;
    }
    ld.unverifiedCandidates = ld.unverifiedCandidates.filter(
      (c) => normalizeCharacterKey(c.displayName) !== key,
    );
  }
  ld.identityRevision += 1;
  devWriteMapping(store);
  return buildDevMappingDashboard(league, sessionId);
}

export async function removeCharacterHistory(
  league: string,
  characterName: string,
  expectedRowCount: number,
  sessionId: number | null,
  identityRevision: number,
): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_remove_character_history", {
      league,
      characterName,
      expectedRowCount,
      sessionId,
      identityRevision,
    });
  }
  const store = devReadMapping();
  const ld = ensureDevLeagueData(store, league);
  if (identityRevision !== ld.identityRevision) {
    throw new Error("Character list changed. Please reopen history and retry.");
  }
  const key = normalizeCharacterKey(characterName);
  if (!key) throw new Error("Invalid character name.");
  const pinnedKey = ld.pinnedCharacterName ? normalizeCharacterKey(ld.pinnedCharacterName) : null;
  if (pinnedKey && pinnedKey === key) {
    throw new Error("Switch to Auto or pin another character before removing this entry.");
  }
  const matchingCount = ld.leveling.filter(
    (r) => normalizeCharacterKey(r.characterName) === key,
  ).length;
  if (matchingCount !== expectedRowCount || matchingCount === 0) {
    throw new Error("Character record count changed. Please refresh and retry.");
  }

  ld.leveling = ld.leveling.filter((r) => normalizeCharacterKey(r.characterName) !== key);
  if (ld.characterProfile && normalizeCharacterKey(ld.characterProfile.characterName) === key) {
    ld.characterProfile = null;
  }
  if (
    ld.confirmedAutoCharacterName &&
    normalizeCharacterKey(ld.confirmedAutoCharacterName) === key
  ) {
    ld.confirmedAutoCharacterName = null;
  }
  if (ld.classFreshnessByKey) {
    delete ld.classFreshnessByKey[key];
  }
  ld.unverifiedCandidates = ld.unverifiedCandidates.filter(
    (c) => normalizeCharacterKey(c.displayName) !== key,
  );
  if (!ld.removedCharacterNames.some((n) => normalizeCharacterKey(n) === key)) {
    ld.removedCharacterNames.push(characterName.trim());
  }

  // Repair active session label only if it named the removed key
  const activeSess = store.sessions.find((s) => s.league === league && s.active);
  if (activeSess && normalizeCharacterKey(activeSess.characterName) === key) {
    const nextResolved = resolveDevLeagueIdentity(store, league);
    activeSess.characterName = nextResolved.characterProfile?.characterName ?? "";
  }

  ld.identityRevision += 1;
  devWriteMapping(store);
  return buildDevMappingDashboard(league, sessionId);
}

export async function allowCharacterDetection(
  league: string,
  characterName: string,
  sessionId: number | null,
  identityRevision: number,
): Promise<MappingDashboardPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<MappingDashboardPayload>("mapping_allow_character_detection", {
      league,
      characterName,
      sessionId,
      identityRevision,
    });
  }
  const store = devReadMapping();
  const ld = ensureDevLeagueData(store, league);
  if (identityRevision !== ld.identityRevision) {
    throw new Error("Character list changed. Please retry.");
  }
  const key = normalizeCharacterKey(characterName);
  if (!key) throw new Error("Invalid character name.");
  ld.removedCharacterNames = ld.removedCharacterNames.filter(
    (n) => normalizeCharacterKey(n) !== key,
  );
  ld.identityRevision += 1;
  devWriteMapping(store);
  return buildDevMappingDashboard(league, sessionId);
}

// ---------------------------------------------------------------------------
// Auto-Advancing Campaign Guide Commands
// ---------------------------------------------------------------------------

export async function fetchCampaignState(autoAdvanceEnabled = true): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_get_state");
  }
  return buildDevCampaignState(devReadCampaign(), autoAdvanceEnabled);
}

export async function selectCampaignRoute(routeId: string): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_select_route", { routeId });
  }
  const store = devReadCampaign();
  store.routeId = routeId;
  devWriteCampaign(store);
  return buildDevCampaignState(store);
}

export async function selectCampaignZone(
  actId?: string | null,
  zoneId?: string | null,
): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_select_zone", {
      actId: actId ?? null,
      zoneId: zoneId ?? null,
    });
  }
  const store = devReadCampaign();
  const state = buildDevCampaignState(store);
  if (zoneId) {
    for (const act of state.data.acts) {
      if (act.zones.some((z) => z.id === zoneId)) {
        store.selectedActId = act.id;
        store.selectedZoneId = zoneId;
        break;
      }
    }
  } else if (actId) {
    const act = state.data.acts.find((a) => a.id === actId);
    if (act) {
      store.selectedActId = act.id;
      store.selectedZoneId = act.zones[0]?.id ?? "";
    }
  }
  devWriteCampaign(store);
  return buildDevCampaignState(store);
}

export async function toggleCampaignStep(
  stepId: string,
  completed: boolean,
): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_toggle_step", { stepId, completed });
  }
  const store = devReadCampaign();
  const map = { ...(store.progressByRoute[store.routeId] ?? {}) };
  if (completed) map[stepId] = true;
  else delete map[stepId];
  store.progressByRoute[store.routeId] = map;
  devWriteCampaign(store);
  return buildDevCampaignState(store);
}

export async function resetCampaignProgress(): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_reset_progress");
  }
  const store = devReadCampaign();
  store.progressByRoute[store.routeId] = {};
  store.visitedZoneIds = [];
  devWriteCampaign(store);
  return buildDevCampaignState(store);
}

export async function importCampaignRouteJson(
  rawJson: string,
  routeName?: string,
): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_import_route", {
      rawJson,
      routeName: routeName ?? null,
    });
  }
  const parsed = JSON.parse(rawJson) as CampaignGuideData;
  if (!parsed || !Array.isArray(parsed.acts) || parsed.acts.length === 0) {
    throw new Error("Campaign route must include a non-empty 'acts' array.");
  }
  for (const act of parsed.acts) {
    if (!act.id || !act.name || !Array.isArray(act.zones) || act.zones.length === 0) {
      throw new Error(`Invalid act definition '${act?.name || act?.id || "unknown"}'.`);
    }
  }
  const name = routeName?.trim() || parsed.presetName?.trim() || "Custom Route";
  parsed.presetName = name;
  const slug = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40) || "custom-route";
  const routeId = `custom:${slug}`;
  const store = devReadCampaign();
  store.customRoutes[routeId] = parsed;
  store.routeId = routeId;
  store.selectedActId = parsed.acts[0].id;
  store.selectedZoneId = parsed.acts[0].zones[0].id;
  devWriteCampaign(store);
  return buildDevCampaignState(store);
}

export async function deleteCustomCampaignRoute(routeId: string): Promise<CampaignStatePayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CampaignStatePayload>("campaign_delete_route", { routeId });
  }
  const store = devReadCampaign();
  delete store.customRoutes[routeId];
  delete store.progressByRoute[routeId];
  if (store.routeId === routeId) store.routeId = "builtin:recommended";
  devWriteCampaign(store);
  return buildDevCampaignState(store);
}

// ---------------------------------------------------------------------------
// ToS-Safe Trade Companion Commands
// ---------------------------------------------------------------------------

export async function listTradeWhispers(
  filter: TradeWhisperFilter = {},
): Promise<TradeWhisperRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeWhisperRecord[]>("trade_companion_list_whispers", { filter });
  }
  return devReadWhispers()
    .filter((w) => {
      if (filter.direction && filter.direction !== "all" && w.direction !== filter.direction) {
        return false;
      }
      if (filter.status && filter.status !== "all" && w.status !== filter.status) {
        return false;
      }
      if (filter.search?.trim()) {
        const q = filter.search.trim().toLowerCase();
        const hay = `${w.playerName} ${w.guild} ${w.itemName} ${w.stashTab} ${w.rawMessage}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    })
    .slice(0, filter.limit ?? 200);
}

export async function copyTradeWhisperAction(
  whisper: TradeWhisperRecord,
  action: TradeWhisperAction,
): Promise<TradeActionCopyResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeActionCopyResult>("trade_companion_copy_action", {
      whisperId: whisper.id,
      action,
    });
  }
  const player = whisper.playerName.replace(/[\r\n\0]+/g, " ").trim();
  const msg = whisper.rawMessage.replace(/[\r\n\0]+/g, " ").trim();
  const item = whisper.itemName.replace(/[\r\n\0]+/g, " ").trim();
  let copiedText = "";
  let actionLabel = "Copied";
  switch (action) {
    case "invite":
      copiedText = `/invite ${player}`;
      actionLabel = "Copied Invite";
      break;
    case "trade":
      copiedText = `/tradewith ${player}`;
      actionLabel = "Copied Trade";
      break;
    case "busy":
      copiedText = `@${player} 1 min, in map`;
      actionLabel = "Copied Busy";
      break;
    case "thanks":
      copiedText = `@${player} Thanks, gl!`;
      actionLabel = "Copied Thanks";
      break;
    case "kick":
      copiedText = `/kick ${player}`;
      actionLabel = "Copied Kick";
      break;
    case "item":
      copiedText = item;
      actionLabel = "Copied Item Name";
      break;
    case "re_whisper":
      copiedText = `@${player} ${msg}`;
      actionLabel = "Copied Re-Whisper";
      break;
  }
  await copyTextToClipboard(copiedText);
  return { copiedText, actionLabel };
}

export async function setTradeWhisperStatus(
  id: number,
  status: "active" | "done" | "dismissed",
): Promise<TradeWhisperRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeWhisperRecord[]>("trade_companion_set_status", { id, status });
  }
  const next = devReadWhispers().map((w) => (w.id === id ? { ...w, status } : w));
  devWriteWhispers(next);
  return next;
}

export async function clearTradeWhispers(
  status?: "active" | "done" | "dismissed",
): Promise<TradeWhisperRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<TradeWhisperRecord[]>("trade_companion_clear", {
      status: status ?? null,
    });
  }
  const next = status ? devReadWhispers().filter((w) => w.status !== status) : [];
  devWriteWhispers(next);
  return next;
}

export function buildPurchaseDraftFromWhisper(w: TradeWhisperRecord) {
  const tabLower = (w.stashTab ?? "").toLowerCase();
  const itemLower = w.itemName.toLowerCase();
  const isUnique = tabLower.includes("unique");
  const isCurrency =
    itemLower.includes(" orb") ||
    tabLower.includes("currency") ||
    /^\d+\s+/.test(w.itemName);
  const rarity = isUnique ? "Unique" : isCurrency ? "Currency" : "Rare";
  const itemCategory = isUnique
    ? "Uniques"
    : isCurrency
      ? "Currency"
      : itemLower.includes("ring") || itemLower.includes("amulet") || itemLower.includes("belt")
        ? "Accessories"
        : "Other";

  return {
    itemName: w.itemName,
    itemBaseType: w.itemName,
    itemCategory,
    rarity,
    priceAmount: w.priceAmount,
    priceCurrency: w.priceCurrency || "exalt",
    counterparty: w.playerName,
    notes: w.stashTab ? `Bought via whisper (${w.stashTab})` : "Bought via trade whisper",
  };
}
