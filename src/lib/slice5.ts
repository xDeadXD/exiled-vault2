import campaignSeed from "../../data/campaign_poe2.json";
import { copyTextToClipboard } from "@/lib/priceCheck";
import { isTauriRuntime } from "@/lib/tauri";
import type {
  CampaignGuideData,
  CampaignRouteMeta,
  CampaignStatePayload,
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

interface DevMappingStoreData {
  sessions: MappingSessionRecord[];
  runs: MapRunRecord[];
  leveling: LevelingSplitRow[];
  characterProfile: DetectedCharacterProfile | null;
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

function devReadMapping(): DevMappingStoreData {
  try {
    const raw = window.localStorage.getItem(DEV_MAPPING_KEY);
    if (raw) return JSON.parse(raw) as DevMappingStoreData;
  } catch {
    // ignore
  }
  return {
    sessions: [],
    runs: [],
    leveling: [],
    characterProfile: null,
    liveZoneName: null,
    liveZoneKind: "idle",
    liveAreaLevel: null,
    liveEnteredAt: null,
    nextId: 1,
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

  const levelingSorted = [...store.leveling].sort((a, b) => b.level - a.level);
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
    characterProfile: store.characterProfile,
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
  return {
    configuredPath: "",
    fileExists: false,
    fileSizeBytes: 0,
    watching: false,
    lastEventAt: m.liveEnteredAt,
    eventsProcessed: m.runs.length + m.leveling.length,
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

  const lines = rawText.split(/\r?\n/);
  let eventsParsed = 0;
  let mapRunsImported = 0;
  let campaignSplitsImported = 0;
  let levelingEventsImported = 0;
  let whispersImported = 0;

  let activeSession = mapStore.sessions.find((s) => s.league === league && s.active) ?? null;
  const ensureSession = (ts: number): MappingSessionRecord => {
    if (!activeSession) {
      activeSession = {
        id: mapStore.nextId++,
        league,
        characterName: mapStore.characterProfile?.characterName ?? "",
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

  let pendingArea: {
    areaLevel: number;
    areaCode: string;
    seed: string | null;
    zoneKind: string;
    ts: number;
  } | null = null;
  let activeRun: (MapRunRecord & { seed: string | null; lastResumedAt: number; pausedAt: number | null }) | null =
    null;

  const classifyCode = (code: string, lvl: number): string => {
    const l = code.toLowerCase();
    if (l.includes("hideout")) return "hideout";
    if (l.endsWith("_town") || l.includes("endgame_town") || l.includes("kingsmarch")) return "town";
    if (l.includes("uberboss") || l.includes("pinnacle") || l.includes("citadel") || l.includes("monolith"))
      return "pinnacle";
    if (l.startsWith("map") || l.startsWith("endgame")) return "map";
    if (/^(g[1-4]_|c_g|i[1-3]_)/.test(l)) return "campaign";
    return lvl >= 65 ? "map" : "campaign";
  };

  const classifyName = (name: string): string => {
    const l = name.toLowerCase();
    if (l.includes("hideout")) return "hideout";
    if (
      [
        "clearfell encampment",
        "the ardura caravan",
        "ziggurat encampment",
        "the ziggurat refuge",
        "kingsmarch",
        "the refuge",
        "the khari bazaar",
        "the glade",
      ].includes(l)
    )
      return "town";
    if (l.includes("citadel") || l.includes("monolith")) return "pinnacle";
    return "campaign";
  };

  const isIgnoredScene = (raw: string): boolean => {
    const t = raw.trim().toLowerCase();
    if (!t) return true;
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

  const closeActiveRun = (endTs: number) => {
    if (!activeRun) return;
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

    // 1. Generating level N area "Code" with seed S
    const genM = payload.match(/^Generating level (\d+) area "([^"]+)"(?:\s+with seed (\d+))?/);
    if (genM) {
      const areaLevel = Number.parseInt(genM[1], 10);
      const areaCode = genM[2];
      pendingArea = {
        areaLevel,
        areaCode,
        seed: genM[3] ?? null,
        zoneKind: classifyCode(areaCode, areaLevel),
        ts,
      };
      eventsParsed++;
      continue;
    }

    // 2. `[SCENE] Set Source [<Zone>]` or System `: You have entered <Zone>.`
    const sceneM = payload.match(/^\[SCENE\]\s+Set Source\s+\[([^\]]+)\]/);
    const enterM = payload.startsWith(": ")
      ? payload.slice(2).trim().match(/^You have entered (.+?)\.?$/)
      : null;
    const rawZoneName = enterM ? enterM[1].trim() : sceneM ? sceneM[1].trim() : null;
    if (rawZoneName !== null) {
      if (isIgnoredScene(rawZoneName)) continue;
      const fromSceneFallback = !enterM;
      eventsParsed++;
      const zoneName = rawZoneName;
      const freshArea = pendingArea && ts - pendingArea.ts <= 20 ? pendingArea : null;
      pendingArea = null;

      if (
        fromSceneFallback &&
        !freshArea &&
        mapStore.liveZoneName &&
        mapStore.liveZoneName.toLowerCase() === zoneName.toLowerCase()
      ) {
        continue;
      }

      // Safeguard 1: Portal re-entry & same-seed checkpoint respawn
      if (activeRun && (activeRun.zoneKind === "map" || activeRun.zoneKind === "pinnacle")) {
        const sameName = activeRun.mapName.toLowerCase() === zoneName.toLowerCase();
        const sameSeed = Boolean(freshArea?.seed && freshArea.seed === activeRun.seed && sameName);
        if (activeRun.pausedAt !== null) {
          if (
            sameSeed ||
            (!freshArea && sameName && ts - activeRun.pausedAt >= 0 && ts - activeRun.pausedAt <= 900)
          ) {
            activeRun.hideoutSecs += Math.max(0, ts - activeRun.pausedAt);
            activeRun.pausedAt = null;
            activeRun.lastResumedAt = ts;
            mapStore.liveZoneName = zoneName;
            mapStore.liveZoneKind = activeRun.zoneKind;
            mapStore.liveAreaLevel = activeRun.areaLevel;
            mapStore.liveEnteredAt = ts;
            continue;
          }
        } else if (sameSeed) {
          activeRun.durationSecs += Math.max(0, ts - activeRun.lastResumedAt);
          activeRun.lastResumedAt = ts;
          mapStore.liveEnteredAt = ts;
          continue;
        }
      }

      const nameKind = classifyName(zoneName);
      const zoneKind = freshArea
        ? nameKind === "hideout" || nameKind === "town"
          ? nameKind
          : freshArea.zoneKind
        : nameKind;

      // Campaign auto-advance match
      const normZone = zoneName.toLowerCase().replace(/^the\s+/, "");
      for (const act of BUILTIN_DATA.acts) {
        const matched = act.zones.find(
          (z) =>
            z.name.toLowerCase() === zoneName.toLowerCase() ||
            z.name.toLowerCase().replace(/^the\s+/, "") === normZone ||
            (z.zoneAliases ?? []).some(
              (al) =>
                al.toLowerCase() === zoneName.toLowerCase() ||
                al.toLowerCase().replace(/^the\s+/, "") === normZone,
            ),
        );
        if (matched) {
          campStore.selectedActId = act.id;
          campStore.selectedZoneId = matched.id;
          campStore.liveZoneId = matched.id;
          campStore.lastAutoAdvancedZone = matched.name;
          campStore.lastAutoAdvancedAt = ts;
          if (!campStore.visitedZoneIds.includes(matched.id)) {
            campStore.visitedZoneIds.push(matched.id);
          }
          break;
        }
      }

      if (zoneKind === "hideout" || zoneKind === "town") {
        if (activeRun) {
          if (activeRun.zoneKind === "map" || activeRun.zoneKind === "pinnacle") {
            if (activeRun.pausedAt === null) {
              activeRun.durationSecs += Math.max(0, ts - activeRun.lastResumedAt);
              activeRun.pausedAt = ts;
            }
          } else {
            closeActiveRun(ts);
          }
        }
        mapStore.liveZoneName = zoneName;
        mapStore.liveZoneKind = zoneKind;
        mapStore.liveAreaLevel = freshArea?.areaLevel ?? null;
        mapStore.liveEnteredAt = ts;
        continue;
      }

      closeActiveRun(ts);
      const sess = ensureSession(ts);
      const dup = mapStore.runs.find(
        (r) => r.league === league && r.mapName === zoneName && r.startedAt === ts,
      );
      if (!dup) {
        const rec: MapRunRecord = {
          id: mapStore.nextId++,
          sessionId: sess.id,
          league,
          characterName: mapStore.characterProfile?.characterName ?? "",
          mapName: zoneName,
          areaCode: freshArea?.areaCode ?? "",
          areaLevel: freshArea?.areaLevel ?? 0,
          zoneKind,
          startedAt: ts,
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
          seed: freshArea?.seed ?? null,
          lastResumedAt: ts,
          pausedAt: null,
        });
        if (zoneKind === "campaign") campaignSplitsImported++;
        else mapRunsImported++;
      }
      mapStore.liveZoneName = zoneName;
      mapStore.liveZoneKind = zoneKind;
      mapStore.liveAreaLevel = freshArea?.areaLevel ?? null;
      mapStore.liveEnteredAt = ts;
      continue;
    }

    // 2b. Remaining System `: ` lines
    if (payload.startsWith(": ")) {
      const sys = payload.slice(2).trim();

      const lvlM = sys.match(/^([^\s:]+)(?:\s+\(([^)]+)\))?\s+is now level\s+(\d+)\.?$/);
      if (lvlM) {
        eventsParsed++;
        const charName = lvlM[1];
        const cls = lvlM[2] ?? "";
        const lvl = Number.parseInt(lvlM[3], 10);
        mapStore.characterProfile = {
          characterName: charName,
          className: cls || mapStore.characterProfile?.className || null,
          level: lvl,
          lastZoneName: mapStore.liveZoneName,
          updatedAt: ts,
        };
        if (activeSession) activeSession.characterName = charName;
        if (!mapStore.leveling.some((e) => e.characterName === charName && e.level === lvl)) {
          const prev = [...mapStore.leveling]
            .filter((e) => e.characterName === charName && e.level < lvl)
            .sort((a, b) => b.level - a.level)[0];
          const firstTs =
            mapStore.leveling
              .filter((e) => e.characterName === charName)
              .reduce((m, e) => Math.min(m, e.recordedAt), ts) ?? ts;
          mapStore.leveling.push({
            id: mapStore.nextId++,
            characterName: charName,
            className: cls,
            level: lvl,
            zoneName: mapStore.liveZoneName ?? "",
            splitSecs: prev ? Math.max(0, ts - prev.recordedAt) : null,
            elapsedSecs: Math.max(0, ts - firstTs),
            recordedAt: ts,
          });
          levelingEventsImported++;
        }
        continue;
      }

      const deathM = sys.match(/^([^\s:]+)\s+has been slain\.$/);
      if (deathM) {
        eventsParsed++;
        if (activeRun) activeRun.deaths += 1;
        if (!mapStore.characterProfile) {
          mapStore.characterProfile = {
            characterName: deathM[1],
            className: null,
            level: null,
            lastZoneName: mapStore.liveZoneName,
            updatedAt: ts,
          };
        }
        continue;
      }

      const joinM = sys.match(/^(.+?)\s+has (joined|left) the area\.$/);
      if (joinM) {
        eventsParsed++;
        const who = joinM[1].trim().toLowerCase();
        const joined = joinM[2] === "joined";
        for (const w of whispers) {
          if (w.status === "active" && w.playerName.toLowerCase() === who) {
            w.inHideout = joined;
          }
        }
        continue;
      }
    }

    // 3. Trade-only whispers
    if (payload.startsWith("@From ") || payload.startsWith("@To ")) {
      const direction = payload.startsWith("@From ") ? "incoming" : "outgoing";
      const rest = payload.slice(direction === "incoming" ? 6 : 4);
      const colonIdx = rest.indexOf(": ");
      if (colonIdx < 1) continue;
      const senderPart = rest.slice(0, colonIdx).trim();
      const rawMsg = rest.slice(colonIdx + 2).trim();
      let guild = "";
      let playerName = senderPart;
      const gM = senderPart.match(/^<([^>]+)>\s+(.+)$/);
      if (gM) {
        guild = gM[1];
        playerName = gM[2];
      }

      let itemName = "";
      let priceAmount: number | null = null;
      let priceCurrency = "";
      let wLeague = "";
      let stashTab = "";
      let stashX: number | null = null;
      let stashY: number | null = null;

      const buyM = rawMsg.match(
        /^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(.+?)\s+listed\s+for\s+(\d+(?:[.,]\d+)?)\s+(.+?)\s+in\s+([^(]+?)(?:\s*\(stash\s+tab\s+"([^"]*)";\s*position:\s*left\s+(\d+),\s*top\s+(\d+)\))?\s*\.?$/i,
      );
      const bulkM = !buyM
        ? rawMsg.match(
            /^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(\d+(?:[.,]\d+)?\s+.+?)\s+for\s+my\s+(\d+(?:[.,]\d+)?)\s+(.+?)\s+in\s+([^(.]+?)\.?$/i,
          )
        : null;
      const unpricedM = !buyM && !bulkM
        ? rawMsg.match(
            /^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(.+?)\s+in\s+([^(]+?)(?:\s*\(stash\s+tab\s+"([^"]*)";\s*position:\s*left\s+(\d+),\s*top\s+(\d+)\))?\s*\.?$/i,
          )
        : null;

      const normCur = (c: string) => {
        const l = c.trim().toLowerCase();
        if (l.includes("div")) return "divine";
        if (l.includes("ex")) return "exalt";
        if (l.includes("chaos")) return "chaos";
        if (l.includes("annul")) return "annul";
        if (l.includes("mirror")) return "mirror";
        return l;
      };

      if (buyM) {
        itemName = buyM[1].trim();
        priceAmount = Number.parseFloat(buyM[2].replace(",", "."));
        priceCurrency = normCur(buyM[3]);
        wLeague = buyM[4].trim();
        stashTab = buyM[5]?.trim() ?? "";
        stashX = buyM[6] ? Number.parseInt(buyM[6], 10) : null;
        stashY = buyM[7] ? Number.parseInt(buyM[7], 10) : null;
      } else if (bulkM) {
        itemName = bulkM[1].trim();
        priceAmount = Number.parseFloat(bulkM[2].replace(",", "."));
        priceCurrency = normCur(bulkM[3]);
        wLeague = bulkM[4].trim();
      } else if (unpricedM) {
        itemName = unpricedM[1].trim();
        wLeague = unpricedM[2].trim();
        stashTab = unpricedM[3]?.trim() ?? "";
        stashX = unpricedM[4] ? Number.parseInt(unpricedM[4], 10) : null;
        stashY = unpricedM[5] ? Number.parseInt(unpricedM[5], 10) : null;
      } else {
        let matchedCustom = false;
        for (const re of customRegexes) {
          const m = rawMsg.match(re);
          if (m) {
            matchedCustom = true;
            itemName = m.groups?.item?.trim() || rawMsg.slice(0, 80);
            priceAmount = m.groups?.price
              ? Number.parseFloat(m.groups.price.replace(",", "."))
              : null;
            priceCurrency = m.groups?.currency ? normCur(m.groups.currency) : "";
            wLeague = m.groups?.league?.trim() ?? "";
            stashTab = m.groups?.tab?.trim() ?? "";
            stashX = m.groups?.left ? Number.parseInt(m.groups.left, 10) : null;
            stashY = m.groups?.top ? Number.parseInt(m.groups.top, 10) : null;
            break;
          }
        }
        if (!matchedCustom) continue;
      }

      eventsParsed++;
      const dupW = whispers.some(
        (w) =>
          w.direction === direction &&
          w.playerName === playerName &&
          w.rawMessage === rawMsg &&
          w.receivedAt === ts,
      );
      if (!dupW) {
        const isFresh = now - ts <= 600;
        whispers.unshift({
          id: mapStore.nextId++,
          direction,
          playerName,
          guild,
          itemName,
          priceAmount,
          priceCurrency,
          league: wLeague,
          stashTab,
          stashX,
          stashY,
          rawMessage: rawMsg,
          status: isFresh ? "active" : "done",
          inHideout: false,
          receivedAt: ts,
        });
        whispersImported++;
      }
    }
  }

  // Finalize open run if >15 min old
  if (activeRun && now - (mapStore.liveEnteredAt ?? now) > 900) {
    closeActiveRun(mapStore.liveEnteredAt ?? now);
  }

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
    detectedCharacter: mapStore.characterProfile?.characterName ?? null,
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
  const created: MappingSessionRecord = {
    id: store.nextId++,
    league,
    characterName: store.characterProfile?.characterName ?? "",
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
