import builtinCheatSheets from "../../data/cheatsheets_poe2.json";
import builtinWaystoneExamples from "../../data/waystone_examples_poe2.json";
import builtinWaystoneMods from "../../data/waystone_mods_poe2.json";
import { isTauriRuntime } from "@/lib/tauri";
import { createWaystoneTestWorker } from "@/lib/waystoneWorkerClient";
import {
  compileIntRangeRegex,
  compileWaystoneRegexLocal,
  createEmptyWaystoneSelection,
  effectiveMaxChars,
  evaluateRawStashQueryAgainstNormalizedTs,
  evaluateWaystoneTooltipLocal,
  groupIfTopLevelAlt,
  normalizeWaystoneSelection,
  normalizeWaystoneTooltipTs,
  parseWaystoneBoundInput,
  selectionToBoundDrafts,
  splitCustomFragmentsTs,
  tokenizeStashSearchQuery,
  validateSafeRegexFragmentTs,
} from "@/lib/waystoneRegex";
import type {
  CheatSheetsData,
  CheatSheetsPayload,
  CompiledWaystoneRegex,
  ObsRuntimeStatus,
  ObsTestResult,
  ParsedPoe2Item,
  UpsertWaystoneRegexPreset,
  WaystoneCatalog,
  WaystoneDangerReport,
  WaystoneExampleItem,
  WaystoneModDangerMatch,
  WaystoneModDefinition,
  WaystoneRegexPresetRecord,
  WaystoneRegexSelectionInput,
  WaystoneTestResult,
} from "@/types/app";

export {
  compileIntRangeRegex,
  compileWaystoneRegexLocal,
  createEmptyWaystoneSelection,
  effectiveMaxChars,
  evaluateRawStashQueryAgainstNormalizedTs,
  evaluateWaystoneTooltipLocal,
  groupIfTopLevelAlt,
  normalizeWaystoneSelection,
  normalizeWaystoneTooltipTs,
  parseWaystoneBoundInput,
  selectionToBoundDrafts,
  splitCustomFragmentsTs,
  tokenizeStashSearchQuery,
  validateSafeRegexFragmentTs,
};

const DEV_PRESETS_KEY = "exilevault2.waystone_presets.v1";
const DEV_OBS_PW_KEY = "exilevault2.obs_has_password.v1";
const BROWSER_WORKER_TIMEOUT_MS = 250;

export function getBuiltinWaystoneExamples(): WaystoneExampleItem[] {
  return builtinWaystoneExamples as WaystoneExampleItem[];
}

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

// ---------------------------------------------------------------------------
// Waystone Catalog, Compiler, Live Tester & Danger Detector (Tauri + Browser Parity)
// ---------------------------------------------------------------------------

export async function getWaystoneCatalog(): Promise<WaystoneCatalog> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneCatalog>("waystone_get_catalog");
  }
  const cat = builtinWaystoneMods as WaystoneCatalog;
  return { ...cat, maxChars: effectiveMaxChars(cat.maxChars) };
}

export async function compileWaystoneRegex(
  selection: WaystoneRegexSelectionInput,
  gameLanguage?: string | null,
): Promise<CompiledWaystoneRegex> {
  const normalized = normalizeWaystoneSelection(selection);
  if (isTauriRuntime()) {
    return tauriInvoke<CompiledWaystoneRegex>("waystone_compile_regex", {
      selection: normalized,
    });
  }
  return compileWaystoneRegexLocal(
    builtinWaystoneMods as WaystoneCatalog,
    normalized,
    gameLanguage,
  );
}

export interface BrowserWorkerFactory {
  (): Pick<Worker, "postMessage" | "terminate" | "onmessage" | "onerror">;
}

let testWorkerReqId = 1;

/**
 * Evaluates a Waystone selection against a pasted tooltip.
 * - In Tauri desktop: delegates to size-limited native Rust `waystone_test_regex`.
 * - In browser preview: runs inside a terminable Web Worker with a strict time budget
 *   so arbitrary custom patterns can NEVER freeze the UI thread.
 */
export async function testWaystoneRegex(
  selection: WaystoneRegexSelectionInput,
  tooltip: string,
  options?: {
    catalog?: WaystoneCatalog;
    gameLanguage?: string | null;
    timeoutMs?: number;
    workerFactory?: BrowserWorkerFactory;
  },
): Promise<WaystoneTestResult> {
  const normalized = normalizeWaystoneSelection(selection);
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneTestResult>("waystone_test_regex", {
      selection: normalized,
      tooltip,
    });
  }

  const catalog = options?.catalog ?? (builtinWaystoneMods as WaystoneCatalog);
  const timeoutMs = options?.timeoutMs ?? BROWSER_WORKER_TIMEOUT_MS;
  const canUseWorker =
    typeof options?.workerFactory === "function" || typeof Worker !== "undefined";

  if (!canUseWorker) {
    return evaluateWaystoneTooltipLocal(catalog, normalized, tooltip, options?.gameLanguage);
  }

  return new Promise<WaystoneTestResult>((resolve) => {
    let settled = false;
    let worker: Pick<Worker, "postMessage" | "terminate" | "onmessage" | "onerror">;
    try {
      worker = options?.workerFactory
        ? options.workerFactory()
        : createWaystoneTestWorker();
    } catch {
      resolve(evaluateWaystoneTooltipLocal(catalog, normalized, tooltip, options?.gameLanguage));
      return;
    }

    const reqId = testWorkerReqId++;
    const finish = (result: WaystoneTestResult) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try {
        worker.terminate();
      } catch {
        // ignore termination errors
      }
      resolve(result);
    };

    const timer = setTimeout(() => {
      finish({
        status: "invalid",
        query: "",
        summary: "Search test timed out — simplify complex custom patterns.",
        error: "Search test timed out — simplify complex custom patterns.",
        firstFailure: null,
        failures: [],
        clauses: [],
      });
    }, timeoutMs);

    worker.onmessage = (ev: MessageEvent<{ id: number; result: WaystoneTestResult }>) => {
      if (ev.data && ev.data.id === reqId && ev.data.result) {
        finish(ev.data.result);
      }
    };
    worker.onerror = () => {
      finish({
        status: "invalid",
        query: "",
        summary: "Search test worker encountered an error.",
        error: "Search test worker encountered an error.",
        firstFailure: null,
        failures: [],
        clauses: [],
      });
    };

    worker.postMessage({
      id: reqId,
      catalog,
      selection: normalized,
      tooltip,
      gameLanguage: options?.gameLanguage ?? null,
    });
  });
}

export function detectDangerousWaystoneModsLocal(
  item: ParsedPoe2Item,
  catalog: WaystoneCatalog = builtinWaystoneMods as WaystoneCatalog,
): WaystoneDangerReport | null {
  const isWaystone =
    item.tradeCategory === "map.waystone" ||
    item.itemClass.toLowerCase() === "waystones" ||
    (item.waystoneStats !== null && item.baseType.toLowerCase().includes("waystone"));
  if (!isWaystone) return null;

  const matches: WaystoneModDangerMatch[] = [];
  let deadlyCount = 0;
  let cautionCount = 0;
  let annoyingCount = 0;
  let bonusCount = 0;

  const isPositiveCooldownInverse = (
    d: WaystoneModDefinition,
    m: ParsedPoe2Item["mods"][number],
  ) => {
    if (d.id !== "less_cooldown_recovery") return false;
    const low = m.text.toLowerCase();
    if (low.includes("less ") || low.includes("reduced ")) return false;
    return !m.negated && m.primaryValue !== null && m.primaryValue > 0;
  };

  item.mods.forEach((m, idx) => {
    const low = m.text.toLowerCase();

    // Pass 1: Exact full stat ID across entire catalog
    let def: WaystoneModDefinition | undefined = m.statId
      ? catalog.mods.find(
          (d) => d.statIds.includes(m.statId!) && !isPositiveCooldownInverse(d, m),
        )
      : undefined;

    // Pass 2: Verified group-equivalence match (`stat_<hash>` suffix) across entire catalog
    if (!def && m.statId && m.statId.includes(".")) {
      const suffix = m.statId.slice(m.statId.indexOf(".") + 1);
      def = catalog.mods.find(
        (d) =>
          !isPositiveCooldownInverse(d, m) &&
          d.statIds.some((sid) => sid.includes(".") && sid.slice(sid.indexOf(".") + 1) === suffix),
      );
    }

    // Pass 3: Narrow pattern fallback
    if (!def) {
      def = catalog.mods.find(
        (d) =>
          !isPositiveCooldownInverse(d, m) &&
          d.matchPatterns.some((pat) => {
            if (pat.includes(".*")) {
              try {
                return new RegExp(pat, "i").test(low);
              } catch {
                return false;
              }
            }
            return low.includes(pat.toLowerCase());
          }),
      );
    }

    if (def) {
      if (def.severity === "Deadly") deadlyCount += 1;
      else if (def.severity === "Caution") cautionCount += 1;
      else if (def.severity === "Annoying") annoyingCount += 1;
      else if (def.severity === "Bonus") bonusCount += 1;
      matches.push({
        modIndex: idx,
        modId: def.id,
        label: def.label,
        severity: def.severity,
        category: def.category,
        description: def.description,
      });
    }
  });

  return {
    isWaystone: true,
    deadlyCount,
    cautionCount,
    annoyingCount,
    bonusCount,
    matches,
  };
}

// ---------------------------------------------------------------------------
// Saved Waystone Presets CRUD
// ---------------------------------------------------------------------------

function hydrateDevPresetRecord(
  raw: Record<string, unknown>,
  catalog: WaystoneCatalog,
  gameLanguage?: string | null,
): WaystoneRegexPresetRecord {
  const futureVersion =
    typeof raw.extraSchemaVersion === "number" && raw.extraSchemaVersion > 1;
  const normalizedSel = normalizeWaystoneSelection(raw);
  const compiled = compileWaystoneRegexLocal(catalog, normalizedSel, gameLanguage);
  const hasErrors = compiled.errors.length > 0;
  const needsReview = Boolean(raw.needsReview) || futureVersion || hasErrors;
  return {
    id: typeof raw.id === "number" ? raw.id : Date.now(),
    name: typeof raw.name === "string" ? raw.name : "Untitled Preset",
    ...normalizedSel,
    generatedRegex: needsReview ? "" : compiled.regex,
    charCount: needsReview ? 0 : compiled.charCount,
    createdAt: typeof raw.createdAt === "number" ? raw.createdAt : Math.floor(Date.now() / 1000),
    updatedAt: typeof raw.updatedAt === "number" ? raw.updatedAt : Math.floor(Date.now() / 1000),
    needsReview,
    sidecarWarning: futureVersion
      ? "Preset extra settings use a newer format version and need review before copying or overwriting."
      : typeof raw.sidecarWarning === "string"
        ? raw.sidecarWarning
        : hasErrors
          ? compiled.errors[0].message
          : null,
  };
}

export async function listWaystonePresets(
  gameLanguage?: string | null,
): Promise<WaystoneRegexPresetRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneRegexPresetRecord[]>("waystone_list_presets");
  }
  const catalog = builtinWaystoneMods as WaystoneCatalog;
  return loadDevPresetsRaw().map((raw) => hydrateDevPresetRecord(raw, catalog, gameLanguage));
}

export async function saveWaystonePreset(
  preset: UpsertWaystoneRegexPreset,
  gameLanguage?: string | null,
): Promise<WaystoneRegexPresetRecord> {
  const normalizedSel = normalizeWaystoneSelection(preset);
  const payload: UpsertWaystoneRegexPreset = {
    id: preset.id,
    name: preset.name.trim(),
    ...normalizedSel,
    generatedRegex: "",
    charCount: 0,
  };
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneRegexPresetRecord>("waystone_save_preset", { preset: payload });
  }
  if (!payload.name) throw new Error("Preset name cannot be empty.");

  const catalog = builtinWaystoneMods as WaystoneCatalog;
  const compiled = compileWaystoneRegexLocal(catalog, normalizedSel, gameLanguage);
  if (compiled.errors.length > 0) {
    throw new Error(compiled.errors[0].message);
  }
  if (compiled.exceedsLimit || compiled.exceedsUtf16Limit) {
    throw new Error(
      compiled.warning ?? `Search exceeds PoE 2's ${compiled.maxChars} character limit.`,
    );
  }

  const now = Math.floor(Date.now() / 1000);
  const existing = loadDevPresetsRaw();
  if (payload.id !== null) {
    const idx = existing.findIndex((p) => p.id === payload.id);
    if (idx >= 0) {
      if (existing[idx].needsReview) {
        throw new Error(
          "This preset needs review and cannot be silently overwritten. Save as a new preset instead.",
        );
      }
      const updated: WaystoneRegexPresetRecord = {
        ...payload,
        id: payload.id,
        generatedRegex: compiled.regex,
        charCount: compiled.charCount,
        createdAt: typeof existing[idx].createdAt === "number" ? (existing[idx].createdAt as number) : now,
        updatedAt: now,
        needsReview: false,
        sidecarWarning: null,
      };
      existing[idx] = updated as unknown as Record<string, unknown>;
      saveDevPresetsRaw(existing);
      return updated;
    }
  }
  const created: WaystoneRegexPresetRecord = {
    ...payload,
    id: Date.now() + Math.floor(Math.random() * 1000),
    generatedRegex: compiled.regex,
    charCount: compiled.charCount,
    createdAt: now,
    updatedAt: now,
    needsReview: false,
    sidecarWarning: null,
  };
  saveDevPresetsRaw([created as unknown as Record<string, unknown>, ...existing]);
  return created;
}

export async function renameWaystonePreset(
  id: number,
  newName: string,
  gameLanguage?: string | null,
): Promise<WaystoneRegexPresetRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneRegexPresetRecord>("waystone_rename_preset", { id, newName });
  }
  const trimmed = newName.trim();
  if (!trimmed) throw new Error("Preset name cannot be empty.");
  const list = loadDevPresetsRaw();
  const idx = list.findIndex((p) => p.id === id);
  if (idx < 0) throw new Error("Preset not found");
  list[idx] = { ...list[idx], name: trimmed, updatedAt: Math.floor(Date.now() / 1000) };
  saveDevPresetsRaw(list);
  return hydrateDevPresetRecord(list[idx], builtinWaystoneMods as WaystoneCatalog, gameLanguage);
}

export async function deleteWaystonePreset(id: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("waystone_delete_preset", { id });
    return;
  }
  saveDevPresetsRaw(loadDevPresetsRaw().filter((p) => p.id !== id));
}

function loadDevPresetsRaw(): Record<string, unknown>[] {
  try {
    const raw = window.localStorage.getItem(DEV_PRESETS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as Record<string, unknown>[]) : [];
  } catch {
    return [];
  }
}

function saveDevPresetsRaw(list: Record<string, unknown>[]) {
  try {
    window.localStorage.setItem(DEV_PRESETS_KEY, JSON.stringify(list));
  } catch {
    // ignore storage quota errors
  }
}

// ---------------------------------------------------------------------------
// PoE 2 Cheat Sheets
// ---------------------------------------------------------------------------

export async function fetchCheatSheetsData(): Promise<CheatSheetsPayload> {
  if (isTauriRuntime()) {
    return tauriInvoke<CheatSheetsPayload>("cheatsheets_get_data");
  }
  return {
    data: builtinCheatSheets as CheatSheetsData,
    usingUserOverride: false,
    overrideDir: "app_data_dir/data/cheatsheets_poe2.json",
  };
}

// ---------------------------------------------------------------------------
// OBS WebSocket v5 Death Replay
// ---------------------------------------------------------------------------

export async function getObsStatus(fallback?: {
  enabled: boolean;
  host: string;
  port: number;
  cooldownSecs: number;
}): Promise<ObsRuntimeStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<ObsRuntimeStatus>("obs_get_status");
  }
  const hasPassword = window.localStorage.getItem(DEV_OBS_PW_KEY) === "1";
  const enabled = fallback?.enabled ?? false;
  return {
    enabled,
    host: fallback?.host ?? "127.0.0.1",
    port: fallback?.port ?? 4455,
    cooldownSecs: fallback?.cooldownSecs ?? 20,
    hasPassword,
    state: enabled ? "ready" : "disabled",
    obsVersion: null,
    replayBufferActive: null,
    lastTriggerAt: null,
    lastMessage: null,
  };
}

export async function saveObsPassword(password: string): Promise<ObsRuntimeStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<ObsRuntimeStatus>("obs_save_password", { password });
  }
  window.localStorage.setItem(DEV_OBS_PW_KEY, password.trim() ? "1" : "0");
  return getObsStatus();
}

export async function clearObsPassword(): Promise<ObsRuntimeStatus> {
  if (isTauriRuntime()) {
    return tauriInvoke<ObsRuntimeStatus>("obs_clear_password");
  }
  window.localStorage.removeItem(DEV_OBS_PW_KEY);
  return getObsStatus();
}

export async function testObsConnection(params: {
  host?: string;
  port?: number;
  password?: string;
}): Promise<ObsTestResult> {
  if (isTauriRuntime()) {
    return tauriInvoke<ObsTestResult>("obs_test_connection", {
      host: params.host ?? null,
      port: params.port ?? null,
      password: params.password?.trim() ? params.password : null,
    });
  }
  return {
    ok: false,
    state: "offline",
    obsVersion: null,
    replayBufferActive: null,
    replaySaved: false,
    message:
      "OBS WebSocket v5 requires the native ExileVault II desktop build (running in Browser Preview mode).",
  };
}
