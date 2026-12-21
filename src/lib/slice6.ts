import builtinCheatSheets from "../../data/cheatsheets_poe2.json";
import builtinWaystoneMods from "../../data/waystone_mods_poe2.json";
import { isTauriRuntime } from "@/lib/tauri";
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
  WaystoneModDangerMatch,
  WaystoneModDefinition,
  WaystoneRegexPresetRecord,
  WaystoneRegexSelection,
} from "@/types/app";

const DEV_PRESETS_KEY = "exilevault2.waystone_presets.v1";
const DEV_OBS_PW_KEY = "exilevault2.obs_has_password.v1";

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

// ---------------------------------------------------------------------------
// Waystone Catalog, Compiler & Danger Detector (Tauri + Dev Preview Parity)
// ---------------------------------------------------------------------------

export async function getWaystoneCatalog(): Promise<WaystoneCatalog> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneCatalog>("waystone_get_catalog");
  }
  return builtinWaystoneMods as WaystoneCatalog;
}

export async function compileWaystoneRegex(
  selection: WaystoneRegexSelection,
): Promise<CompiledWaystoneRegex> {
  if (isTauriRuntime()) {
    return tauriInvoke<CompiledWaystoneRegex>("waystone_compile_regex", { selection });
  }
  return compileWaystoneRegexLocal(builtinWaystoneMods as WaystoneCatalog, selection);
}

export function compileWaystoneRegexLocal(
  catalog: WaystoneCatalog,
  selection: WaystoneRegexSelection,
  gameLanguage?: string | null,
): CompiledWaystoneRegex {
  const byId = new Map<string, WaystoneModDefinition>();
  for (const m of catalog.mods) byId.set(m.id, m);

  const avoid = compactTokensTs(selection.avoidModIds, byId, selection.customExclude);
  const want = compactTokensTs(selection.wantModIds, byId, selection.customInclude);

  const clauses: string[] = [];
  let avoidClause: string | null = null;
  if (avoid.tokens.length > 0) {
    const joined = avoid.tokens.join("|");
    avoidClause = /[ |()]/.test(joined) ? `!"${joined}"` : `!${joined}`;
    clauses.push(avoidClause);
  }

  let wantClause: string | null = null;
  if (want.tokens.length > 0) {
    const joined = want.tokens.join("|");
    wantClause = /[ |()]/.test(joined) ? `"${joined}"` : joined;
    clauses.push(wantClause);
  }

  const numericClauses: string[] = [];
  if (selection.minIir && selection.minIir > 0) {
    const c = `"item rarity: \\+${compileMinIntRegexTs(selection.minIir)}%"`;
    clauses.push(c);
    numericClauses.push(c);
  }
  if (selection.minPackSize && selection.minPackSize > 0) {
    const c = `"(?:^|\\n|ster )pack size: \\+${compileMinIntRegexTs(selection.minPackSize)}%"`;
    clauses.push(c);
    numericClauses.push(c);
  }
  if (selection.minWaystoneChance && selection.minWaystoneChance > 0) {
    const c = `"drop chance: \\+${compileMinIntRegexTs(selection.minWaystoneChance)}%"`;
    clauses.push(c);
    numericClauses.push(c);
  }

  const regex = clauses.join(" ");
  const charCount = regex.length;
  const maxChars = catalog.maxChars || 250;
  const exceedsLimit = charCount > maxChars;
  const overageChars = Math.max(0, charCount - maxChars);
  const lang = (gameLanguage ?? "").trim();
  const nonEnglish = Boolean(lang && lang.toLowerCase() !== "auto" && lang.toLowerCase() !== "en");

  return {
    regex,
    charCount,
    maxChars,
    exceedsLimit,
    overageChars,
    savedChars: avoid.saved + want.saved,
    avoidClause,
    wantClause,
    numericClauses,
    warning: exceedsLimit
      ? `Exceeds PoE 2's ${maxChars}-character stash search limit by ${overageChars} chars — remove a few mods or shorten custom tokens.`
      : nonEnglish && regex.length > 0
        ? `Stash regex tokens are currently in English and will not match localized tooltips when PoE 2 runs in '${lang}'.`
        : null,
  };
}

function compactTokensTs(
  ids: string[],
  byId: Map<string, WaystoneModDefinition>,
  customRaw: string,
): { tokens: string[]; saved: number } {
  const seenIds = new Set<string>();
  const ungrouped: string[] = [];
  const groups = new Map<
    string,
    { prefix: string; suffix: string; items: { part: string; raw: string }[] }
  >();

  for (const id of ids) {
    if (seenIds.has(id)) continue;
    seenIds.add(id);
    const def = byId.get(id);
    if (!def) continue;
    const raw = def.regexToken.replace(/["\r\n]/g, "").trim();
    if (!raw) continue;
    if (def.compactGroup && def.compactPart) {
      const bucket = groups.get(def.compactGroup) ?? {
        prefix: def.compactPrefix ?? "",
        suffix: def.compactSuffix ?? "",
        items: [],
      };
      bucket.items.push({ part: def.compactPart, raw });
      groups.set(def.compactGroup, bucket);
    } else {
      ungrouped.push(raw);
    }
  }

  for (const piece of customRaw.split(/[|,\n\r]/)) {
    const tok = piece.replace(/["\r\n]/g, "").trim();
    if (tok) ungrouped.push(tok);
  }

  let saved = 0;
  const tokens: string[] = [];
  for (const [, bucket] of [...groups.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
    if (bucket.items.length >= 2) {
      const rawLen =
        bucket.items.reduce((acc, it) => acc + it.raw.length, 0) + (bucket.items.length - 1);
      const compacted = `${bucket.prefix}(${bucket.items.map((it) => it.part).join("|")})${bucket.suffix}`;
      if (compacted.length < rawLen) {
        saved += rawLen - compacted.length;
        tokens.push(compacted);
      } else {
        for (const it of bucket.items) tokens.push(it.raw);
      }
    } else if (bucket.items[0]) {
      tokens.push(bucket.items[0].raw);
    }
  }

  tokens.push(...ungrouped);

  const deduped: string[] = [];
  const seen = new Set<string>();
  for (const t of tokens) {
    const k = t.toLowerCase();
    if (!seen.has(k)) {
      seen.add(k);
      deduped.push(t);
    }
  }

  const isRegexMeta = (s: string) => /[()|[\]\\.*+?]/.test(s);
  const plain = deduped.filter((t) => !isRegexMeta(t)).map((t) => t.toLowerCase());
  const out: string[] = [];
  for (const t of deduped) {
    const low = t.toLowerCase();
    const subsumed = !isRegexMeta(t) && plain.some((p) => p.length < low.length && low.includes(p));
    if (subsumed) {
      saved += t.length + 1;
    } else {
      out.push(t);
    }
  }
  return { tokens: out, saved };
}

function compileMinIntRegexTs(minVal: number): string {
  const n = Math.floor(minVal);
  if (n <= 1) return "[1-9]\\d*";
  const s = String(n);
  const len = s.length;
  const branches: string[] = [];
  let allTrailingZero = true;
  const digitRange = (lo: number, hi: number) =>
    lo === hi ? String(lo) : lo === 0 && hi === 9 ? "\\d" : `[${lo}-${hi}]`;
  const rep = (k: number) => (k === 0 ? "" : k === 1 ? "\\d" : k === 2 ? "\\d\\d" : `\\d{${k}}`);

  for (let i = len - 1; i >= 0; i--) {
    const d = Number(s[i]);
    const prefix = s.slice(0, i);
    const tail = len - 1 - i;
    if (i === len - 1) {
      if (d === 0) continue;
      allTrailingZero = false;
      branches.push(`${prefix}${digitRange(d, 9)}`);
    } else if (allTrailingZero) {
      if (d === 0) continue;
      allTrailingZero = false;
      branches.push(`${prefix}${digitRange(d, 9)}${rep(tail)}`);
    } else if (d < 9) {
      branches.push(`${prefix}${digitRange(d + 1, 9)}${rep(tail)}`);
    }
  }
  branches.push(`[1-9]\\d{${len},}`);
  return branches.length === 1 ? branches[0] : `(${branches.join("|")})`;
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

export async function listWaystonePresets(): Promise<WaystoneRegexPresetRecord[]> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneRegexPresetRecord[]>("waystone_list_presets");
  }
  return loadDevPresets();
}

export async function saveWaystonePreset(
  preset: UpsertWaystoneRegexPreset,
): Promise<WaystoneRegexPresetRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneRegexPresetRecord>("waystone_save_preset", { preset });
  }
  const compiled = compileWaystoneRegexLocal(builtinWaystoneMods as WaystoneCatalog, {
    avoidModIds: preset.avoidModIds,
    wantModIds: preset.wantModIds,
    customInclude: preset.customInclude,
    customExclude: preset.customExclude,
    minIir: preset.minIir,
    minPackSize: preset.minPackSize,
    minWaystoneChance: preset.minWaystoneChance,
  });
  const now = Math.floor(Date.now() / 1000);
  const existing = loadDevPresets();
  if (preset.id !== null) {
    const idx = existing.findIndex((p) => p.id === preset.id);
    if (idx >= 0) {
      const updated: WaystoneRegexPresetRecord = {
        ...existing[idx],
        ...preset,
        id: preset.id,
        generatedRegex: compiled.regex,
        charCount: compiled.charCount,
        updatedAt: now,
      };
      existing[idx] = updated;
      saveDevPresets(existing);
      return updated;
    }
  }
  const created: WaystoneRegexPresetRecord = {
    ...preset,
    id: Date.now(),
    generatedRegex: compiled.regex,
    charCount: compiled.charCount,
    createdAt: now,
    updatedAt: now,
  };
  saveDevPresets([created, ...existing]);
  return created;
}

export async function renameWaystonePreset(
  id: number,
  newName: string,
): Promise<WaystoneRegexPresetRecord> {
  if (isTauriRuntime()) {
    return tauriInvoke<WaystoneRegexPresetRecord>("waystone_rename_preset", { id, newName });
  }
  const list = loadDevPresets();
  const idx = list.findIndex((p) => p.id === id);
  if (idx < 0) throw new Error("Preset not found");
  list[idx] = { ...list[idx], name: newName.trim(), updatedAt: Math.floor(Date.now() / 1000) };
  saveDevPresets(list);
  return list[idx];
}

export async function deleteWaystonePreset(id: number): Promise<void> {
  if (isTauriRuntime()) {
    await tauriInvoke("waystone_delete_preset", { id });
    return;
  }
  saveDevPresets(loadDevPresets().filter((p) => p.id !== id));
}

function loadDevPresets(): WaystoneRegexPresetRecord[] {
  try {
    const raw = window.localStorage.getItem(DEV_PRESETS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as WaystoneRegexPresetRecord[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveDevPresets(list: WaystoneRegexPresetRecord[]) {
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
