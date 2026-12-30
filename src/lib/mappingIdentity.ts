export const MAX_KNOWN_OTHER_PLAYERS = 500;
export const MAX_ACTIVE_AREA_OTHER_PLAYERS = 128;
export const MAX_UNVERIFIED_CANDIDATES = 20;

export function isValidActorNameTs(raw: string): boolean {
  const trimmed = raw.trim();
  const chars = Array.from(trimmed);
  if (chars.length === 0 || chars.length > 64) return false;
  for (const ch of chars) {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp < 0x20 || cp === 0x7f) return false;
    if (/\s/.test(ch)) return false;
    if (":：<>@#$%&\"".includes(ch)) return false;
  }
  return true;
}

/**
 * Mirrors Rust `normalize_character_key` (trimmed, validated, Unicode-aware per-code-point lowercase).
 */
export function normalizeCharacterKey(raw: string): string | null {
  const trimmed = raw.trim();
  if (!isValidActorNameTs(trimmed)) return null;
  let out = "";
  for (const ch of trimmed) {
    out += ch.toLowerCase();
  }
  return out;
}

export class OtherPlayerTrackerTs {
  private knownOrder: string[] = [];
  private knownLookup = new Set<string>();
  private activeArea = new Set<string>();
  private activeOverflowed = false;

  resetAll(): void {
    this.knownOrder = [];
    this.knownLookup.clear();
    this.activeArea.clear();
    this.activeOverflowed = false;
  }

  onNewPhysicalArea(): void {
    this.activeArea.clear();
    this.activeOverflowed = false;
  }

  recordKnownKey(key: string): void {
    if (this.knownLookup.has(key)) {
      const idx = this.knownOrder.indexOf(key);
      if (idx >= 0) this.knownOrder.splice(idx, 1);
      this.knownOrder.push(key);
      return;
    }
    while (this.knownOrder.length >= MAX_KNOWN_OTHER_PLAYERS) {
      const evicted = this.knownOrder.shift();
      if (evicted) this.knownLookup.delete(evicted);
    }
    this.knownLookup.add(key);
    this.knownOrder.push(key);
  }

  onPresence(playerName: string, joined: boolean): string | null {
    const key = normalizeCharacterKey(playerName);
    if (!key) return null;
    this.recordKnownKey(key);
    if (joined) {
      if (this.activeArea.has(key) || this.activeArea.size < MAX_ACTIVE_AREA_OTHER_PLAYERS) {
        this.activeArea.add(key);
      } else {
        this.activeOverflowed = true;
      }
    } else {
      this.activeArea.delete(key);
    }
    return key;
  }

  onTradeCounterparty(playerName: string): string | null {
    const key = normalizeCharacterKey(playerName);
    if (!key) return null;
    this.recordKnownKey(key);
    return key;
  }

  isKnownOther(key: string): boolean {
    return this.knownLookup.has(key) || this.activeArea.has(key);
  }

  otherPlayersInCurrentArea(): number {
    return this.activeOverflowed ? Math.max(1, this.activeArea.size) : this.activeArea.size;
  }
}

export type ActorEventKindTs = "levelUp" | "playerDeath";

export type IdentityDecisionTs =
  | "acceptCurrent"
  | "acceptSoloSwitch"
  | "rejectDisqualified"
  | "rejectMismatch"
  | "rejectOfferUnverified";

export interface IdentityDecisionContextTs {
  actorKind: ActorEventKindTs;
  pinnedKey: string | null;
  pinConflict: boolean;
  establishedKey: string | null;
  awaitingIdentity: boolean;
  isKnownOther: boolean;
  isRemoved: boolean;
  isDisqualifiedReview: boolean;
  otherPlayersInArea: number;
  zoneKind: string | null;
  hasUnpausedEndgameRun: boolean;
  streamUncertain: boolean;
}

export type ClassObservationRankTs = 0 | 1 | 2 | 3;

export const CLASS_RANK_NONE: ClassObservationRankTs = 0;
export const CLASS_RANK_REPLAY_OR_DB: ClassObservationRankTs = 1;
export const CLASS_RANK_CANDIDATE_OR_HYDRATION: ClassObservationRankTs = 2;
export const CLASS_RANK_LIVE_EVENT: ClassObservationRankTs = 3;

export function shouldReplaceClassObservationTs(
  currentClass: string | null | undefined,
  currentObservedAt: number | null | undefined,
  currentRank: ClassObservationRankTs,
  candidateClass: string | null | undefined,
  candidateObservedAt: number,
  candidateRank: ClassObservationRankTs,
): boolean {
  const cand = (candidateClass ?? "").trim();
  if (!cand) return false;
  const hasCurrent = Boolean((currentClass ?? "").trim());
  if (!hasCurrent) return true;
  if (currentObservedAt === null || currentObservedAt === undefined) return true;
  return (
    candidateObservedAt > currentObservedAt ||
    (candidateObservedAt === currentObservedAt && candidateRank >= currentRank)
  );
}

/**
 * Positive-ownership identity decision function (v1.1.8 §2.1, mirrors Rust `decide_actor_ownership`).
 * 1. Disqualifications (`knownOther`, `removed`, `disqualifiedReview`, invalid) reject immediately.
 * 2. Valid non-conflicting pin accepts ONLY matching key; other non-disqualified LevelUps become unverified candidates only.
 * 3. Independently confirmed Auto (`establishedKey`) accepts ONLY matching key; other non-disqualified LevelUps become unverified candidates only.
 * 4. Without pin or confirmed Auto, LevelUps are ALWAYS unverified candidates and Deaths reject.
 */
export function decideActorOwnershipTs(
  actorName: string,
  ctx: IdentityDecisionContextTs,
): { key: string | null; decision: IdentityDecisionTs } {
  const key = normalizeCharacterKey(actorName);
  if (!key) return { key: null, decision: "rejectDisqualified" };

  // Priority 1: disqualified
  if (ctx.isKnownOther || ctx.isRemoved || ctx.isDisqualifiedReview) {
    return { key, decision: "rejectDisqualified" };
  }

  // Priority 2: explicit pin
  if (ctx.pinnedKey !== null) {
    if (ctx.pinConflict) return { key, decision: "rejectDisqualified" };
    if (key === ctx.pinnedKey) return { key, decision: "acceptCurrent" };
    return {
      key,
      decision: ctx.actorKind === "levelUp" ? "rejectOfferUnverified" : "rejectMismatch",
    };
  }

  // Priority 3: independently confirmed Auto identity
  if (ctx.establishedKey !== null) {
    if (key === ctx.establishedKey) return { key, decision: "acceptCurrent" };
    return {
      key,
      decision: ctx.actorKind === "levelUp" ? "rejectOfferUnverified" : "rejectMismatch",
    };
  }

  // Priority 4: no pin and no confirmed Auto -> positive confirmation required
  return {
    key,
    decision: ctx.actorKind === "levelUp" ? "rejectOfferUnverified" : "rejectMismatch",
  };
}
