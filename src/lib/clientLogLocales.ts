import localesRaw from "../../data/poe2_client_locales.json";
import type { ClientLocale } from "@/types/app";

interface RawClientLogPack {
  whisperFromPrefixes?: string[];
  whisperToPrefixes?: string[];
  levelUpSuffix?: string;
  levelUpTrailing?: string;
  levelUpSpaceAfterClass?: boolean;
  zoneEnteredPrefixes?: string[];
  zoneEnteredSuffixes?: string[];
  playerSlainSuffixes?: string[];
  playerSuicideSuffixes?: string[];
  playerJoinedSuffixes?: string[];
  playerLeftSuffixes?: string[];
  uiSceneSentinels?: string[];
  currencyAliases?: Record<string, string[]>;
}

interface RawLocaleEntry {
  code: ClientLocale;
  clientLog?: RawClientLogPack;
}

export type WhisperDirection = "incoming" | "outgoing";

export interface DirectionPrefixMatch {
  direction: WhisperDirection;
  localeHints: ClientLocale[];
  rest: string;
}

export interface WhisperEnvelope {
  guild: string;
  playerName: string;
  rawMessage: string;
}

export interface ParsedTradeWhisper {
  direction: WhisperDirection;
  guild: string;
  playerName: string;
  itemName: string;
  priceAmount: number | null;
  priceCurrency: string;
  league: string;
  stashTab: string;
  stashX: number | null;
  stashY: number | null;
  rawMessage: string;
}

export type ParsedSystemLogEvent =
  | { kind: "zoneEntered"; zoneName: string }
  | { kind: "levelUp"; characterName: string; className: string; level: number }
  | { kind: "playerDeath"; characterName: string }
  | { kind: "playerAreaPresence"; playerName: string; joined: boolean };

const MAX_VALID_PRICE = 1_000_000_000;
const MAX_STASH_COORD = 500;

function escapeRegex(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function containsControlChars(s: string): boolean {
  for (let i = 0; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return true;
  }
  return false;
}

export function truncateUnicodeChars(raw: string, maxChars: number): string {
  return Array.from(raw).slice(0, maxChars).join("");
}

function normalizeCurrencyLookupToken(raw: string): string {
  return raw
    .trim()
    .replace(/[.。,，!！]+$/u, "")
    .replace(/[\u2018\u2019\u02BC`]/g, "'")
    .replace(/\s+/g, " ")
    .toLowerCase();
}

interface CompiledClientLogRegistry {
  directionPrefixes: {
    prefix: string;
    direction: WhisperDirection;
    locales: ClientLocale[];
  }[];
  zonePrefixes: { locale: ClientLocale; prefix: string }[];
  zoneSuffixes: { locale: ClientLocale; suffix: string }[];
  slainSuffixes: string[];
  suicideSuffixes: string[];
  joinedSuffixes: string[];
  leftSuffixes: string[];
  levelUpPatterns: RegExp[];
  uiSceneSentinelsLower: Set<string>;
  currencyAliasMap: Map<string, string>;
}

let cachedRegistry: CompiledClientLogRegistry | null = null;

function getRegistry(): CompiledClientLogRegistry {
  if (cachedRegistry) return cachedRegistry;
  const dirMap = new Map<
    string,
    { prefix: string; direction: WhisperDirection; locales: ClientLocale[] }
  >();
  const zonePrefixes: { locale: ClientLocale; prefix: string }[] = [];
  const zoneSuffixes: { locale: ClientLocale; suffix: string }[] = [];
  const slainSet = new Set<string>();
  const suicideSet = new Set<string>();
  const joinedSet = new Set<string>();
  const leftSet = new Set<string>();
  const levelUpPatterns: RegExp[] = [];
  const uiSceneSentinelsLower = new Set<string>();
  const currencyAliasMap = new Map<string, string>();

  const locales = ((localesRaw as { locales?: RawLocaleEntry[] }).locales ?? []);
  for (const loc of locales) {
    const cl = loc.clientLog;
    if (!cl) continue;
    for (const p of cl.whisperFromPrefixes ?? []) {
      const trimmed = p.trim();
      if (!trimmed) continue;
      const key = `in::${trimmed}`;
      const existing = dirMap.get(key);
      if (existing) existing.locales.push(loc.code);
      else dirMap.set(key, { prefix: trimmed, direction: "incoming", locales: [loc.code] });
    }
    for (const p of cl.whisperToPrefixes ?? []) {
      const trimmed = p.trim();
      if (!trimmed) continue;
      const key = `out::${trimmed}`;
      const existing = dirMap.get(key);
      if (existing) existing.locales.push(loc.code);
      else dirMap.set(key, { prefix: trimmed, direction: "outgoing", locales: [loc.code] });
    }
    for (const zp of cl.zoneEnteredPrefixes ?? []) {
      if (zp) zonePrefixes.push({ locale: loc.code, prefix: zp });
    }
    for (const zs of cl.zoneEnteredSuffixes ?? []) {
      if (zs) zoneSuffixes.push({ locale: loc.code, suffix: zs });
    }
    for (const s of cl.playerSlainSuffixes ?? []) if (s) slainSet.add(s);
    for (const s of cl.playerSuicideSuffixes ?? []) if (s) suicideSet.add(s);
    for (const s of cl.playerJoinedSuffixes ?? []) if (s) joinedSet.add(s);
    for (const s of cl.playerLeftSuffixes ?? []) if (s) leftSet.add(s);

    if (cl.levelUpSuffix) {
      const suf = escapeRegex(cl.levelUpSuffix);
      const trl = escapeRegex(cl.levelUpTrailing ?? "");
      const pat =
        cl.levelUpSpaceAfterClass !== false
          ? `^([^\\s:：<>@#$%&]+)(?:\\s+\\(([^)]+)\\))?${suf}(\\d+)${trl}$`
          : `^([^\\s:：<>@#$%&]+)(?:\\s*\\(([^)]+)\\))?${suf}(\\d+)${trl}$`;
      levelUpPatterns.push(new RegExp(pat, "u"));
    }

    for (const sentinel of cl.uiSceneSentinels ?? []) {
      const low = sentinel.trim().toLowerCase();
      if (low) uiSceneSentinelsLower.add(low);
    }

    for (const [canon, aliases] of Object.entries(cl.currencyAliases ?? {})) {
      const canonLow = canon.trim().toLowerCase();
      if (!canonLow) continue;
      for (const a of aliases ?? []) {
        const key = normalizeCurrencyLookupToken(a);
        if (key) currencyAliasMap.set(key, canonLow);
      }
    }
  }

  const directionPrefixes = [...dirMap.values()].sort(
    (a, b) => b.prefix.length - a.prefix.length || a.prefix.localeCompare(b.prefix),
  );
  zonePrefixes.sort((a, b) => b.prefix.length - a.prefix.length);
  zoneSuffixes.sort((a, b) => b.suffix.length - a.suffix.length);
  const sortDesc = (s: Set<string>) => [...s].sort((a, b) => b.length - a.length);

  cachedRegistry = {
    directionPrefixes,
    zonePrefixes,
    zoneSuffixes,
    slainSuffixes: sortDesc(slainSet),
    suicideSuffixes: sortDesc(suicideSet),
    joinedSuffixes: sortDesc(joinedSet),
    leftSuffixes: sortDesc(leftSet),
    levelUpPatterns,
    uiSceneSentinelsLower,
    currencyAliasMap,
  };
  return cachedRegistry;
}

export function isLocalizedUiSceneSentinel(raw: string): boolean {
  const low = raw.trim().toLowerCase();
  if (!low) return false;
  return getRegistry().uiSceneSentinelsLower.has(low);
}

export function normalizeWhisperCurrency(raw: string): string {
  const trimmed = raw
    .trim()
    .replace(/[.。,，!！]+$/u, "")
    .trim();
  if (!trimmed) return "";
  const key = normalizeCurrencyLookupToken(trimmed);
  return getRegistry().currencyAliasMap.get(key) ?? trimmed;
}

export function matchWhisperDirectionPrefix(payload: string): DirectionPrefixMatch | null {
  if (!payload.startsWith("@") || containsControlChars(payload)) return null;
  for (const entry of getRegistry().directionPrefixes) {
    if (payload.startsWith(entry.prefix)) {
      const after = payload.slice(entry.prefix.length);
      if (!after) continue;
      const ch = after[0];
      if (ch === " " || ch === "\u00A0" || ch === "\u3000") {
        const rest = after.replace(/^[ \u00A0\u3000]+/, "");
        if (rest) {
          return {
            direction: entry.direction,
            localeHints: entry.locales,
            rest,
          };
        }
      }
    }
  }
  return null;
}

function isValidActorName(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed || Array.from(trimmed).length > 64) return false;
  if (containsControlChars(trimmed)) return false;
  return !/[\s:：<>@#$%&"]/u.test(trimmed);
}

function cleanZoneLabel(raw: string, locale: ClientLocale): string {
  let s = raw.trim();
  if (locale === "de") {
    s = s.replace(/\s+betreten\.?$/u, "");
  }
  s = s.replace(/[.。!]+$/u, "").trim();
  if (
    (s.startsWith("'") && s.endsWith("'")) ||
    (s.startsWith('"') && s.endsWith('"')) ||
    (s.startsWith("«") && s.endsWith("»")) ||
    (s.startsWith("「") && s.endsWith("」"))
  ) {
    s = s.slice(1, -1).trim();
  }
  return s;
}

export function parseLocalizedSystemEvent(
  sysMsg: string,
  isIgnoredScene: (name: string) => boolean,
): ParsedSystemLogEvent | null {
  if (containsControlChars(sysMsg)) return null;
  const trimmed = sysMsg.trim();
  if (!trimmed) return null;
  const reg = getRegistry();

  // 1. ZoneEntered (prefix forms)
  for (const { locale, prefix } of reg.zonePrefixes) {
    if (trimmed.startsWith(prefix)) {
      const zone = cleanZoneLabel(trimmed.slice(prefix.length), locale);
      if (zone && !zone.includes(":") && !zone.includes("：") && !isIgnoredScene(zone)) {
        return { kind: "zoneEntered", zoneName: zone };
      }
      return null;
    }
  }

  // 1b. ZoneEntered (suffix forms: ja, ko)
  for (const { locale, suffix } of reg.zoneSuffixes) {
    if (locale === "de") continue;
    if (trimmed.endsWith(suffix)) {
      const zone = cleanZoneLabel(trimmed.slice(0, trimmed.length - suffix.length), locale);
      if (zone && !zone.includes(":") && !zone.includes("：") && !isIgnoredScene(zone)) {
        return { kind: "zoneEntered", zoneName: zone };
      }
      return null;
    }
  }

  // 2. PlayerAreaPresence
  for (const suf of reg.joinedSuffixes) {
    if (trimmed.endsWith(suf)) {
      const player = trimmed.slice(0, trimmed.length - suf.length).trim();
      if (isValidActorName(player)) {
        return { kind: "playerAreaPresence", playerName: player, joined: true };
      }
      return null;
    }
  }
  for (const suf of reg.leftSuffixes) {
    if (trimmed.endsWith(suf)) {
      const player = trimmed.slice(0, trimmed.length - suf.length).trim();
      if (isValidActorName(player)) {
        return { kind: "playerAreaPresence", playerName: player, joined: false };
      }
      return null;
    }
  }

  // 3. PlayerDeath
  for (const suf of [...reg.slainSuffixes, ...reg.suicideSuffixes]) {
    if (trimmed.endsWith(suf)) {
      const ch = trimmed.slice(0, trimmed.length - suf.length).trim();
      if (isValidActorName(ch)) {
        return { kind: "playerDeath", characterName: ch };
      }
      return null;
    }
  }

  // 4. LevelUp
  for (const re of reg.levelUpPatterns) {
    const m = trimmed.match(re);
    if (m) {
      const characterName = m[1].trim();
      if (!isValidActorName(characterName)) return null;
      const className = (m[2] ?? "").trim();
      const level = Number.parseInt(m[3], 10);
      if (!Number.isFinite(level) || level <= 0 || level > 100) return null;
      return { kind: "levelUp", characterName, className, level };
    }
  }

  return null;
}

export function parseWhisperEnvelope(rest: string): WhisperEnvelope | null {
  if (!rest || containsControlChars(rest)) return null;
  const asciiPos = rest.indexOf(": ");
  const fwPos = rest.indexOf("：");
  let delimIdx = -1;
  let delimLen = 0;

  if (asciiPos >= 0 && (fwPos < 0 || asciiPos < fwPos)) {
    delimIdx = asciiPos;
    delimLen = 2;
  } else if (fwPos >= 0) {
    delimIdx = fwPos;
    const next = rest[fwPos + 1];
    delimLen = next === " " || next === "\u3000" ? 2 : 1;
  } else {
    return null;
  }

  const senderPart = rest.slice(0, delimIdx).trim();
  const rawMessage = rest.slice(delimIdx + delimLen).trim();
  if (!senderPart || !rawMessage) return null;

  let guild = "";
  let playerName = senderPart;
  if (senderPart.startsWith("<")) {
    const closeIdx = senderPart.indexOf(">");
    if (closeIdx < 1) return null;
    const after = senderPart.slice(closeIdx + 1);
    if (!after || (after[0] !== " " && after[0] !== "\u00A0" && after[0] !== "\u3000")) {
      return null;
    }
    guild = senderPart.slice(1, closeIdx).trim();
    playerName = after.slice(1).trim();
  }

  if (
    !playerName ||
    Array.from(playerName).length > 64 ||
    /[:：<>@\r\n]/u.test(playerName) ||
    containsControlChars(playerName)
  ) {
    return null;
  }

  return { guild, playerName, rawMessage };
}

function isValidThousandsGrouped(s: string, sep: string): boolean {
  const parts = s.split(sep);
  if (parts.length < 2) return false;
  if (!/^\d{1,3}$/.test(parts[0])) return false;
  for (let i = 1; i < parts.length; i++) {
    if (!/^\d{3}$/.test(parts[i])) return false;
  }
  return true;
}

export function parseWhisperPriceAmount(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 32) return null;

  // Validate space / NBSP / NNBSP thousands grouping BEFORE collapsing whitespace!
  const hasWsGroup = /[ \u00A0\u202F]/.test(trimmed);
  let s: string;
  if (hasWsGroup) {
    const wsParts = trimmed.split(/[ \u00A0\u202F]/);
    if (wsParts.length < 2 || wsParts.some((p) => !p)) return null;
    if (!/^\d{1,3}$/.test(wsParts[0])) return null;
    for (let i = 1; i < wsParts.length - 1; i++) {
      if (!/^\d{3}$/.test(wsParts[i])) return null;
    }
    const last = wsParts[wsParts.length - 1];
    const sepIdx = last.includes(".") ? last.indexOf(".") : last.indexOf(",");
    if (sepIdx >= 0) {
      const intPart = last.slice(0, sepIdx);
      const fracPart = last.slice(sepIdx + 1);
      if (!/^\d{3}$/.test(intPart) || !/^\d+$/.test(fracPart)) return null;
    } else if (!/^\d{3}$/.test(last)) {
      return null;
    }
    s = wsParts.join("");
  } else {
    s = trimmed;
  }

  if (!s || s.length > 24 || !/^[0-9.,]+$/.test(s)) return null;
  const dotCount = (s.match(/\./g) ?? []).length;
  const commaCount = (s.match(/,/g) ?? []).length;
  let normalized = "";

  if (dotCount === 0 && commaCount === 0) {
    normalized = s;
  } else if (dotCount === 1 && commaCount === 0) {
    const [a, b] = s.split(".");
    if (!a || !b) return null;
    normalized = s;
  } else if (dotCount === 0 && commaCount === 1) {
    const [a, b] = s.split(",");
    if (!a || !b) return null;
    normalized =
      !hasWsGroup && b.length === 3 && a.length <= 3 && !a.startsWith("0") ? `${a}${b}` : `${a}.${b}`;
  } else if (dotCount === 1 && commaCount >= 1) {
    const lastDot = s.lastIndexOf(".");
    const lastComma = s.lastIndexOf(",");
    if (lastDot > lastComma) {
      const [intP, fracP] = s.split(".");
      if (!fracP || !isValidThousandsGrouped(intP, ",")) return null;
      normalized = `${intP.replace(/,/g, "")}.${fracP}`;
    } else if (commaCount === 1) {
      const [intP, fracP] = s.split(",");
      if (!fracP || !isValidThousandsGrouped(intP, ".")) return null;
      normalized = `${intP.replace(/\./g, "")}.${fracP}`;
    } else {
      return null;
    }
  } else if (dotCount > 1 && commaCount === 1) {
    const lastDot = s.lastIndexOf(".");
    const lastComma = s.lastIndexOf(",");
    if (lastComma <= lastDot) return null;
    const [intP, fracP] = s.split(",");
    if (!fracP || !isValidThousandsGrouped(intP, ".")) return null;
    normalized = `${intP.replace(/\./g, "")}.${fracP}`;
  } else if (dotCount === 0 && commaCount > 1) {
    if (!isValidThousandsGrouped(s, ",")) return null;
    normalized = s.replace(/,/g, "");
  } else if (dotCount > 1 && commaCount === 0) {
    if (!isValidThousandsGrouped(s, ".")) return null;
    normalized = s.replace(/\./g, "");
  } else {
    return null;
  }

  const val = Number(normalized);
  if (!Number.isFinite(val) || val <= 0 || val > MAX_VALID_PRICE) return null;
  return val;
}

function parseStashCoords(leftStr: string, topStr: string): [number, number] | null {
  if (!/^\d{1,4}$/.test(leftStr.trim()) || !/^\d{1,4}$/.test(topStr.trim())) return null;
  const x = Number.parseInt(leftStr, 10);
  const y = Number.parseInt(topStr, 10);
  if (x >= 1 && x <= MAX_STASH_COORD && y >= 1 && y <= MAX_STASH_COORD) return [x, y];
  return null;
}

const STASH_SUFFIX_PATTERNS: RegExp[] = [
  /\s*[(（]\s*stash\s+tab\s+"([^"]{0,80})"\s*;\s*position\s*:\s*left\s+(\d{1,4})\s*,\s*top\s+(\d{1,4})\s*[)）]\s*[.。]?$/iu,
  /\s*[(（]\s*Truhenfach\s+"([^"]{0,80})"\s*;\s*Position\s*:\s*(\d{1,4})\.?\s+von\s+links\s*,\s*(\d{1,4})\.?\s+von\s+oben\s*[)）]\s*[.。]?$/iu,
  /\s*[(（]\s*onglet\s+de\s+r[ée]serve\s+"([^"]{0,80})"\s*;\s*(\d{1,4})(?:er?|ème)?\s+en\s+partant\s+de\s+la\s+gauche\s*,\s*(\d{1,4})(?:er?|ème)?\s+en\s+partant\s+du\s+haut\s*[)）]\s*[.。]?$/iu,
  /\s*[(（]\s*pesta[ñn]a\s+de\s+alijo\s+"([^"]{0,80})"\s*;\s*posici[óo]n\s*:\s*izquierda\s+(\d{1,4})\s*,\s*arriba\s+(\d{1,4})\s*[)）]\s*[.。]?$/iu,
  /\s*[(（]\s*aba\s+do\s+ba[úu]\s*:?\s*"([^"]{0,80})"\s*;\s*posi[çc][ãa]o\s*:\s*esquerda\s+(\d{1,4})\s*,\s*topo\s+(\d{1,4})\s*[)）]\s*[.。]?$/iu,
  /\s*[(（]\s*секция\s+"([^"]{0,80})"\s*;\s*позиция\s*:\s*(\d{1,4})\s+столбец\s*,\s*(\d{1,4})\s+ряд\s*[)）]\s*[.。]?$/iu,
  /\s*[(（]\s*スタッシュタブ\s*["「]([^"」]{0,80})["」]\s*[;；]\s*位置\s*[:：]\s*左(?:から)?\s*(\d{1,4})\s*[,，]\s*上(?:から)?\s*(\d{1,4})\s*[)）]\s*[.。]?$/u,
  /\s*[(（]\s*แท็บคลัง\s+"([^"]{0,80})"\s*;\s*ตำแหน่ง\s*:\s*ซ้าย\s+(\d{1,4})\s*,\s*บน\s+(\d{1,4})\s*[)）]\s*[.。]?$/u,
  /\s*[(（]\s*보관함\s*탭\s+"([^"]{0,80})"\s*[,;]\s*위치\s*[:：]\s*왼쪽\s+(\d{1,4})\s*,\s*(?:상단|위)\s+(\d{1,4})\s*[)）]\s*[.。]?$/u,
  /\s*[(（]\s*(?:倉庫頁|仓库页)\s*["「]([^"」]{0,80})["」]\s*[;；,，]\s*位置\s*[:：]\s*左\s*(\d{1,4})\s*[,，]\s*上\s*(\d{1,4})\s*[)）]\s*[.。]?$/u,
];

function parseAndStripStashSuffix(
  tail: string,
): { ok: true; before: string; stash: { tab: string; x: number; y: number } | null } | { ok: false } {
  const trimmed = tail.trim();
  if (!trimmed.includes("(") && !trimmed.includes("（")) {
    return { ok: true, before: trimmed.replace(/[.。]+$/u, "").trim(), stash: null };
  }

  for (const re of STASH_SUFFIX_PATTERNS) {
    const m = trimmed.match(re);
    if (m && m.index !== undefined) {
      const coords = parseStashCoords(m[2], m[3]);
      if (!coords) return { ok: false };
      return {
        ok: true,
        before: trimmed.slice(0, m.index).trim(),
        stash: { tab: m[1].trim(), x: coords[0], y: coords[1] },
      };
    }
  }

  const low = trimmed.toLowerCase();
  const looksLikeStash =
    low.includes("stash") ||
    low.includes("position:") ||
    low.includes("truhenfach") ||
    low.includes("onglet de r") ||
    low.includes("pesta") ||
    low.includes("aba do ba") ||
    low.includes("секция") ||
    low.includes("позиция") ||
    low.includes("スタッシュタブ") ||
    low.includes("แท็บคลัง") ||
    low.includes("보관함") ||
    low.includes("倉庫頁") ||
    low.includes("仓库页") ||
    !/[)）.。]$/u.test(trimmed);

  if (looksLikeStash) return { ok: false };
  return { ok: true, before: trimmed.replace(/[.。]+$/u, "").trim(), stash: null };
}

function cleanLeagueField(raw: string): string | null {
  const s = raw
    .trim()
    .replace(/[.。,，]+$/u, "")
    .trim()
    .replace(/^['"「]+|['"」]+$/gu, "")
    .trim();
  if (!s || Array.from(s).length > 80 || s.includes("(") || s.includes("（")) return null;
  return s;
}

function cleanItemField(raw: string): string | null {
  const s = raw
    .trim()
    .replace(/^['"「]+|['"」]+$/gu, "")
    .trim();
  if (!s || Array.from(s).length > 160) return null;
  return s;
}

type GrammarKind = "priced" | "bulk" | "unpriced";

interface WhisperGrammarDef {
  locale: ClientLocale;
  kind: GrammarKind;
  regex: RegExp;
  isBulkQtyItem: boolean;
  hasInlineStash: boolean;
}

const WHISPER_GRAMMARS: WhisperGrammarDef[] = [
  // EN
  {
    locale: "en",
    kind: "priced",
    regex:
      /^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(?<item>.+?)\s+listed\s+for\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "en",
    kind: "bulk",
    regex:
      /^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+for\s+my\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?<tail>[^(（.]+?)\.?$/iu,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "en",
    kind: "unpriced",
    regex:
      /^(?:hi,\s*)?i(?:\s+would|'d)\s+like\s+to\s+buy\s+your\s+(?<item>.+?)\s+in\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // DE
  {
    locale: "de",
    kind: "priced",
    regex:
      /^(?:hi|hallo),?\s+ich\s+m[öo]chte\s+(?:dein(?:e|en|es)?\s+)?['"]?(?<item>.+?)['"]?\s+zum\s+angebotenen\s+Preis\s+von\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?:der\s+)?(?<league>[^(（]+?)(?:-Liga)?\s+kaufen(?<stash_tail>\s*[(（].*)?\.?$/iu,
    isBulkQtyItem: false,
    hasInlineStash: true,
  },
  {
    locale: "de",
    kind: "bulk",
    regex:
      /^(?:hi|hallo),?\s+ich\s+m[öo]chte\s+(?:dein(?:e|en|es)?\s+)?(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+f[üu]r\s+(?:mein(?:e|en|es)?\s+)?(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+in\s+(?:der\s+)?(?<tail>[^(（]+?)(?:-Liga)?\s+kaufen\.?$/iu,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "de",
    kind: "unpriced",
    regex:
      /^(?:hi|hallo),?\s+ich\s+m[öo]chte\s+(?:dein(?:e|en|es)?\s+)?['"]?(?<item>.+?)['"]?\s+in\s+(?:der\s+)?(?<league>[^(（]+?)(?:-Liga)?\s+kaufen(?<stash_tail>\s*[(（].*)?\.?$/iu,
    isBulkQtyItem: false,
    hasInlineStash: true,
  },
  // FR
  {
    locale: "fr",
    kind: "priced",
    regex:
      /^(?:bonjour|salut),?\s+je\s+(?:souhaiterais|voudrais)\s+t'acheter\s+(?<item>.+?)\s+pour\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+dans\s+la\s+ligue\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "fr",
    kind: "bulk",
    regex:
      /^(?:bonjour|salut),?\s+je\s+(?:souhaiterais|voudrais)\s+t'acheter\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+contre\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+dans\s+la\s+ligue\s+(?<tail>[^(（.]+?)\.?$/iu,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "fr",
    kind: "unpriced",
    regex:
      /^(?:bonjour|salut),?\s+je\s+(?:souhaiterais|voudrais)\s+t'acheter\s+(?<item>.+?)\s+dans\s+la\s+ligue\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // ES
  {
    locale: "es",
    kind: "priced",
    regex:
      /^hola,?\s+(?:quisiera|me\s+gustar[íi]a)\s+comprar\s+tu\s+(?<item>.+?)\s+listado\s+por\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+en\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "es",
    kind: "bulk",
    regex:
      /^hola,?\s+(?:quisiera|me\s+gustar[íi]a)\s+comprar\s+tu(?:s|\(s\))?\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+por\s+mi(?:s|\(s\))?\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+en\s+(?<tail>[^(（.]+?)\.?$/iu,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "es",
    kind: "unpriced",
    regex:
      /^hola,?\s+(?:quisiera|me\s+gustar[íi]a)\s+comprar\s+tu\s+(?<item>.+?)\s+en\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // PT-BR
  {
    locale: "pt-BR",
    kind: "priced",
    regex:
      /^ol[áa],?\s+(?:eu\s+)?gostaria\s+de\s+comprar\s+(?:o\s+seu\s+item\s+|seu\s+)(?<item>.+?)\s+listado\s+por\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+(?:na|no|em)\s+(?:liga\s+)?(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "pt-BR",
    kind: "bulk",
    regex:
      /^ol[áa],?\s+(?:eu\s+)?gostaria\s+de\s+comprar\s+seu(?:s|\(s\))?\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+(?:pelo(?:s|\(s\))?|por)\s+meu(?:s|\(s\))?\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+(?:na|no|em)\s+(?:liga\s+)?(?<tail>[^(（.]+?)\.?$/iu,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "pt-BR",
    kind: "unpriced",
    regex:
      /^ol[áa],?\s+(?:eu\s+)?gostaria\s+de\s+comprar\s+(?:o\s+seu\s+item\s+|seu\s+)(?<item>.+?)\s+(?:na|no|em)\s+(?:liga\s+)?(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // RU
  {
    locale: "ru",
    kind: "priced",
    regex:
      /^здравствуйте,?\s+хочу\s+купить\s+у\s+вас\s+(?<item>.+?)\s+за\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,60}?)\s+в\s+лиге\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "ru",
    kind: "bulk",
    regex:
      /^здравствуйте,?\s+хочу\s+купить\s+у\s+вас\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+за\s+мои\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,60}?)\s+в\s+лиге\s+(?<tail>[^(（.]+?)\.?$/iu,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "ru",
    kind: "unpriced",
    regex:
      /^здравствуйте,?\s+хочу\s+купить\s+у\s+вас\s+(?<item>.+?)\s+в\s+лиге\s+(?<tail>.+)$/iu,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // KO
  {
    locale: "ko",
    kind: "priced",
    regex:
      /^안녕하세요[,，]?\s*(?<league>[^(（]+?)(?<stash_tail>\s*[(（][^\)）]*[\)）])?\s*(?:리그)?에\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)(?:\(으\)로|으로|로)\s+올려놓은\s+(?<item>.+?)(?:\(을\)를|을|를)\s+구매하고\s+싶습니다\.?$/u,
    isBulkQtyItem: false,
    hasInlineStash: true,
  },
  {
    locale: "ko",
    kind: "bulk",
    regex:
      /^안녕하세요[,，]?\s*(?<tail>[^(（]+?)\s+리그에서\s+내\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)(?:\(으\)로|으로|로)\s+당신의\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s*(?<item>[^\d\s].+?)(?:\(을\)를|을|를)\s+구매하고\s+싶습니다\.?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "ko",
    kind: "bulk",
    regex:
      /^안녕하세요[,，]?\s*(?<tail>[^(（]+?)\s+리그에서\s+당신의\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s*(?<item>[^\d\s].+?)(?:\(을\)를|을|를)\s+(?:내\s+)?(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)(?:\(으\)로|으로|로)\s+구매하고\s+싶습니다\.?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "ko",
    kind: "unpriced",
    regex:
      /^안녕하세요[,，]?\s*(?<league>[^(（]+?)(?<stash_tail>\s*[(（][^\)）]*[\)）])?\s*(?:리그)?에\s+올려놓은\s+(?<item>.+?)(?:\(을\)를|을|를)\s+구매하고\s+싶습니다\.?$/u,
    isBulkQtyItem: false,
    hasInlineStash: true,
  },
  // JA
  {
    locale: "ja",
    kind: "priced",
    regex:
      /^こんにちは[、,]\s*(?<league>[^(（]+?)\s*リーグ(?:で|にて)\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*で出品されている(?:あなたの)?\s*(?<item>.+?)\s*を購入したいです(?<stash_tail>\s*[(（].*)?。?$/u,
    isBulkQtyItem: false,
    hasInlineStash: true,
  },
  {
    locale: "ja",
    kind: "bulk",
    regex:
      /^こんにちは[、,]\s*(?<tail>[^(（]+?)\s*リーグ(?:で|にて)\s*(?:あなたの)?\s*(?<qty>\d[\d.,\u00A0\u202F ]*?)\s*(?<item>[^\d\s].+?)\s*を(?:私の)?\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*で購入したいです。?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "ja",
    kind: "unpriced",
    regex:
      /^こんにちは[、,]\s*(?<league>[^(（]+?)\s*リーグ(?:で|にて)\s*出品されている(?:あなたの)?\s*(?<item>.+?)\s*を購入したいです(?<stash_tail>\s*[(（].*)?。?$/u,
    isBulkQtyItem: false,
    hasInlineStash: true,
  },
  // TH
  {
    locale: "th",
    kind: "priced",
    regex:
      /^สวัสดี,?\s+ฉันต้องการ(?:จะ)?ซื้อ\s+(?<item>.+?)\s+ที่ตั้งราคาไว้\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+ใน(?:ลีก)?\s*(?<tail>.+)$/u,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "th",
    kind: "bulk",
    regex:
      /^สวัสดี,?\s+ฉันต้องการ(?:จะ)?ซื้อ\s+(?<qty>\d[\d.,\u00A0\u202F ]*?)\s+(?<item>[^\d\s].+?)\s+ของคุณด้วย\s+(?<price>\d[\d.,\u00A0\u202F ]*?)\s+(?<currency>[^\d\s][^\n]{0,48}?)\s+ของฉันใน(?:ลีก)?\s*(?<tail>[^(（.]+?)\.?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "th",
    kind: "unpriced",
    regex:
      /^สวัสดี,?\s+ฉันต้องการ(?:จะ)?ซื้อ\s+(?<item>.+?)\s+ใน(?:ลีก)?\s*(?<tail>.+)$/u,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // ZH-TW
  {
    locale: "zh-TW",
    kind: "priced",
    regex:
      /^你好[，,]\s*我想購買\s*(?<item>.+?)\s*標價\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*在\s*(?<tail>.+)$/u,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "zh-TW",
    kind: "bulk",
    regex:
      /^你好[，,]\s*我想用\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*購買你的\s*(?<qty>\d[\d.,\u00A0\u202F ]*?)\s*(?<item>[^\d\s].+?)\s*在\s*(?<tail>[^(（。.]+?)[。.]?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "zh-TW",
    kind: "bulk",
    regex:
      /^你好[，,]\s*我想在\s*(?<tail>[^(（]+?)\s*用\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*購買你的\s*(?<qty>\d[\d.,\u00A0\u202F ]*?)\s*(?<item>[^\d\s].+?)[。.]?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "zh-TW",
    kind: "unpriced",
    regex: /^你好[，,]\s*我想購買\s*(?<item>.+?)\s*在\s*(?<tail>.+)$/u,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  // ZH-CN (body grammar when received inside a verified envelope)
  {
    locale: "zh-CN",
    kind: "priced",
    regex:
      /^你好[，,]\s*我想购买\s*(?<item>.+?)\s*标价\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*在\s*(?<tail>.+)$/u,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
  {
    locale: "zh-CN",
    kind: "bulk",
    regex:
      /^你好[，,]\s*我想用\s*(?<price>\d[\d.,\u00A0\u202F ]*?)\s*(?<currency>[^\d\s][^\n]{0,48}?)\s*购买你的\s*(?<qty>\d[\d.,\u00A0\u202F ]*?)\s*(?<item>[^\d\s].+?)\s*在\s*(?<tail>[^(（。.]+?)[。.]?$/u,
    isBulkQtyItem: true,
    hasInlineStash: false,
  },
  {
    locale: "zh-CN",
    kind: "unpriced",
    regex: /^你好[，,]\s*我想购买\s*(?<item>.+?)\s*在\s*(?<tail>.+)$/u,
    isBulkQtyItem: false,
    hasInlineStash: false,
  },
];

function bodyContainsPricedOrBulkMarker(raw: string): boolean {
  const low = raw.toLowerCase();
  return (
    low.includes("listed for") ||
    low.includes("for my ") ||
    low.includes("zum angebotenen preis") ||
    low.includes(" pour ") ||
    low.includes(" contre ") ||
    low.includes("listado por") ||
    low.includes("por mi") ||
    low.includes("pelo meu") ||
    low.includes("pelos meus") ||
    low.includes(" за ") ||
    (low.includes("올려놓은") && (low.includes("으로 ") || low.includes("로 "))) ||
    low.includes("で出品されている") ||
    low.includes("ที่ตั้งราคาไว้") ||
    low.includes("ของคุณด้วย") ||
    low.includes("標價") ||
    low.includes("标价") ||
    low.includes("我想用")
  );
}

interface ParsedBodyInternal {
  itemName: string;
  priceAmount: number | null;
  priceCurrency: string;
  league: string;
  stashTab: string;
  stashX: number | null;
  stashY: number | null;
}

const CASUAL_NON_LEAGUES = new Set([
  "chat",
  "global",
  "trade",
  "game",
  "town",
  "hideout",
  "party",
  "guild",
  "discord",
  "dm",
  "pm",
  "whisper",
  "here",
  "now",
  "a minute",
  "a second",
  "a sec",
  "minutes",
  "seconds",
]);

const CASUAL_NON_ITEMS = new Set([
  "advice",
  "help",
  "service",
  "carry",
  "time",
  "account",
  "info",
]);

const KNOWN_LEAGUE_MARKERS = [
  "standard",
  "hardcore",
  "ssf",
  "ruthless",
  "conquerors",
  "wraeclast",
  "dawn of the hunt",
  "rise of the abyssal",
  "fate of the vaal",
  "abyssal",
  "vaal",
  "league",
  "liga",
  "ligue",
  "лиг",
  "리그",
  "リーグ",
  "ลีก",
  "賽季",
  "赛季",
  "標準",
  "标准",
  "專家",
  "专家",
  "스탠다드",
  "하드코어",
  "スタンダード",
  "ハードコア",
  "стандарт",
  "одна жизнь",
  "eroberer",
  "conquérants",
  "conquerants",
  "conquistadores",
  "завоеватели",
  "рэкласт",
  "레이클라스트",
  "정복자",
  "レイクラスト",
  "征服者",
  "瓦爾克拉斯",
  "瓦尔克拉斯",
];

function unpricedWithoutStashHasLeagueEvidence(itemName: string, league: string): boolean {
  const lgLow = league.trim().toLowerCase();
  const itemLow = itemName.trim().toLowerCase();
  if (!lgLow || !itemLow) return false;
  if (CASUAL_NON_LEAGUES.has(lgLow) || CASUAL_NON_ITEMS.has(itemLow)) return false;
  return KNOWN_LEAGUE_MARKERS.some((m) => lgLow.includes(m));
}

function evaluateGrammar(
  g: WhisperGrammarDef,
  rawMessage: string,
): { matched: false } | { matched: true; ok: true; body: ParsedBodyInternal } | { matched: true; ok: false } {
  const m = rawMessage.match(g.regex);
  if (!m || !m.groups) return { matched: false };

  let itemName: string | null;
  if (g.isBulkQtyItem) {
    const qty = m.groups.qty ?? "";
    if (parseWhisperPriceAmount(qty) === null) return { matched: true, ok: false };
    const cleaned = cleanItemField(m.groups.item ?? "");
    if (!cleaned) return { matched: true, ok: false };
    itemName = `${qty.trim()} ${cleaned}`;
  } else {
    itemName = cleanItemField(m.groups.item ?? "");
  }
  if (!itemName) return { matched: true, ok: false };

  let priceAmount: number | null = null;
  let priceCurrency = "";
  if (g.kind === "priced" || g.kind === "bulk") {
    priceAmount = parseWhisperPriceAmount(m.groups.price ?? "");
    priceCurrency = normalizeWhisperCurrency(m.groups.currency ?? "");
    if (priceAmount === null || !priceCurrency) return { matched: true, ok: false };
  } else if (bodyContainsPricedOrBulkMarker(rawMessage)) {
    return { matched: true, ok: false };
  }

  let leagueRaw = "";
  let stash: { tab: string; x: number; y: number } | null = null;
  if (g.hasInlineStash) {
    leagueRaw = m.groups.league ?? "";
    const stashSlice = m.groups.stash_tail ?? "";
    if (stashSlice.trim()) {
      const res = parseAndStripStashSuffix(stashSlice);
      if (!res.ok || res.before.trim()) return { matched: true, ok: false };
      stash = res.stash;
    }
  } else {
    const res = parseAndStripStashSuffix(m.groups.tail ?? "");
    if (!res.ok) return { matched: true, ok: false };
    leagueRaw = res.before;
    stash = res.stash;
  }

  const league = cleanLeagueField(leagueRaw);
  if (!league) return { matched: true, ok: false };
  if (g.kind === "unpriced" && !stash && !unpricedWithoutStashHasLeagueEvidence(itemName, league)) {
    return { matched: true, ok: false };
  }

  return {
    matched: true,
    ok: true,
    body: {
      itemName,
      priceAmount,
      priceCurrency,
      league,
      stashTab: stash?.tab ?? "",
      stashX: stash?.x ?? null,
      stashY: stash?.y ?? null,
    },
  };
}

function bodiesConflict(a: ParsedBodyInternal, b: ParsedBodyInternal): boolean {
  if (
    a.itemName !== b.itemName ||
    a.priceCurrency !== b.priceCurrency ||
    a.league !== b.league ||
    a.stashTab !== b.stashTab ||
    a.stashX !== b.stashX ||
    a.stashY !== b.stashY
  ) {
    return true;
  }
  if (a.priceAmount === null && b.priceAmount === null) return false;
  if (a.priceAmount === null || b.priceAmount === null) return true;
  return Math.abs(a.priceAmount - b.priceAmount) > 1e-6;
}

export function parseLocalizedTradeWhisper(
  direction: WhisperDirection,
  rest: string,
  localeHints: readonly ClientLocale[] = [],
  customRegexes: readonly RegExp[] = [],
): ParsedTradeWhisper | null {
  const env = parseWhisperEnvelope(rest);
  if (!env) return null;
  const rawMessage = env.rawMessage;

  let hadHardRejection = false;
  for (const kind of ["priced", "bulk", "unpriced"] as const) {
    const hinted = WHISPER_GRAMMARS.filter((g) => g.kind === kind && localeHints.includes(g.locale));
    const others = WHISPER_GRAMMARS.filter((g) => g.kind === kind && !localeHints.includes(g.locale));
    let matched: ParsedBodyInternal | null = null;
    for (const g of [...hinted, ...others]) {
      const res = evaluateGrammar(g, rawMessage);
      if (!res.matched) continue;
      if (!res.ok) {
        hadHardRejection = true;
        continue;
      }
      if (matched && bodiesConflict(matched, res.body)) {
        return null;
      }
      if (!matched) matched = res.body;
    }
    if (matched) {
      return {
        direction,
        guild: env.guild,
        playerName: env.playerName,
        itemName: matched.itemName,
        priceAmount: matched.priceAmount,
        priceCurrency: matched.priceCurrency,
        league: matched.league,
        stashTab: matched.stashTab,
        stashX: matched.stashX,
        stashY: matched.stashY,
        rawMessage,
      };
    }
    if (hadHardRejection) return null;
  }

  // Opt-in user custom regexes strictly after built-in validation
  for (const re of customRegexes) {
    const m = rawMessage.match(re);
    if (!m) continue;
    const g = m.groups ?? {};
    const itemName = g.item?.trim() || truncateUnicodeChars(rawMessage, 80);
    let priceAmount: number | null = null;
    if (g.price) {
      priceAmount = parseWhisperPriceAmount(g.price);
      if (priceAmount === null) continue;
    }
    const priceCurrency = g.currency ? normalizeWhisperCurrency(g.currency) : "";
    const league = g.league?.trim() ?? "";
    const stashTab = g.tab?.trim() ?? "";
    let stashX: number | null = null;
    let stashY: number | null = null;
    if (g.left || g.top) {
      if (!g.left || !g.top) continue;
      const coords = parseStashCoords(g.left, g.top);
      if (!coords) continue;
      stashX = coords[0];
      stashY = coords[1];
    }
    return {
      direction,
      guild: env.guild,
      playerName: env.playerName,
      itemName,
      priceAmount,
      priceCurrency,
      league,
      stashTab,
      stashX,
      stashY,
      rawMessage,
    };
  }

  return null;
}
