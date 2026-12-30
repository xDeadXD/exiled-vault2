//! Pure party-play character ownership & isolation reducer shared uniformly across
//! startup hydration, live `Client.txt` ingestion, and historical `"Import Today's Log"` replay.
//!
//! Guarantees:
//! - Unicode-aware case-insensitive character keying (`trimmed.to_lowercase()`) validated with
//!   the same `is_valid_actor_name` contract as `client_log/locales.rs`.
//! - Recency-capped `known_other_players` (500) + bounded `active_area_others` (128 with safe
//!   overflow flag) fed by `PlayerAreaPresence` (both join and unmatched leave) and verified
//!   trade whispers (`player_name` only; whispers never alter area occupancy).
//! - Deterministic 5-priority identity resolution that blocks party `LevelUp` and `PlayerDeath`
//!   (and OBS `"player-died"`) before any profile, leveling split, run death, or session write.

use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::client_log::locales::is_valid_actor_name;
use crate::client_log::parser::ZoneKind;

pub const MAX_KNOWN_OTHER_PLAYERS: usize = 500;
pub const MAX_ACTIVE_AREA_OTHER_PLAYERS: usize = 128;
pub const MAX_UNVERIFIED_CANDIDATES: usize = 20;

/// Normalizes an actor name into its canonical Unicode-aware lowercase identity key.
/// Returns `None` for empty, oversized, or spoofed actor names.
pub fn normalize_character_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !is_valid_actor_name(trimmed) {
        return None;
    }
    Some(trimmed.to_lowercase())
}

/// Bounded recency-ordered unique set (refreshes duplicate to newest; evicts oldest past `cap`).
#[derive(Debug, Clone)]
pub struct RecencyNameSet {
    cap: usize,
    order: VecDeque<String>,
    lookup: HashSet<String>,
}

impl RecencyNameSet {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            order: VecDeque::new(),
            lookup: HashSet::new(),
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.lookup.contains(key)
    }

    pub fn len(&self) -> usize {
        self.lookup.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lookup.is_empty()
    }

    pub fn clear(&mut self) {
        self.order.clear();
        self.lookup.clear();
    }

    /// Inserts `key` as the most recently seen name, refreshing recency if already present.
    pub fn record(&mut self, key: String) {
        if self.lookup.contains(&key) {
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.order.len() >= self.cap {
            if let Some(evicted) = self.order.pop_front() {
                self.lookup.remove(&evicted);
            }
        }
        self.lookup.insert(key.clone());
        self.order.push_back(key);
    }

    /// Inserts an older/historical name WITHOUT evicting any newer live entry when at capacity.
    pub fn insert_historical_if_room(&mut self, key: String) {
        if self.lookup.contains(&key) || self.order.len() >= self.cap {
            return;
        }
        self.lookup.insert(key.clone());
        self.order.push_front(key);
    }

    pub fn iter_oldest_to_newest(&self) -> impl Iterator<Item = &String> {
        self.order.iter()
    }

    pub fn iter_newest_to_oldest(&self) -> impl Iterator<Item = &String> {
        self.order.iter().rev()
    }
}

/// Tracks confirmed non-local players (`known_others` across the stream + `active_area_others`
/// inside the current physical area). Kept strictly in memory.
#[derive(Debug, Clone)]
pub struct OtherPlayerTracker {
    known_others: RecencyNameSet,
    active_area_others: HashSet<String>,
    active_area_overflowed: bool,
}

impl Default for OtherPlayerTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl OtherPlayerTracker {
    pub fn new() -> Self {
        Self {
            known_others: RecencyNameSet::new(MAX_KNOWN_OTHER_PLAYERS),
            active_area_others: HashSet::new(),
            active_area_overflowed: false,
        }
    }

    pub fn reset_all(&mut self) {
        self.known_others.clear();
        self.active_area_others.clear();
        self.active_area_overflowed = false;
    }

    /// Clears current-area occupancy on every accepted new physical area (including portal return)
    /// while retaining recent `known_others` across areas.
    pub fn on_new_physical_area(&mut self) {
        self.active_area_others.clear();
        self.active_area_overflowed = false;
    }

    /// Records a `PlayerAreaPresence` event (`joined` or `left`, including unmatched leaves).
    pub fn on_presence(&mut self, player_name: &str, joined: bool) -> Option<String> {
        let key = normalize_character_key(player_name)?;
        self.known_others.record(key.clone());
        if joined {
            if self.active_area_others.contains(&key)
                || self.active_area_others.len() < MAX_ACTIVE_AREA_OTHER_PLAYERS
            {
                self.active_area_others.insert(key.clone());
            } else {
                self.active_area_overflowed = true;
            }
        } else {
            self.active_area_others.remove(&key);
        }
        Some(key)
    }

    /// Records a verified trade whisper counterparty (both directions) into `known_others` ONLY.
    /// Trade whispers NEVER alter `active_area_others` occupancy.
    pub fn on_trade_counterparty(&mut self, player_name: &str) -> Option<String> {
        let key = normalize_character_key(player_name)?;
        self.known_others.record(key.clone());
        Some(key)
    }

    /// Records a normalized key directly into `known_others` (used during bounded prepass).
    pub fn record_known_key(&mut self, key: String) {
        self.known_others.record(key);
    }

    /// Checks BOTH `known_others` and `active_area_others` so an active area member remains
    /// disqualified even if LRU churn evicted them from the 500-name recent set.
    pub fn is_known_other(&self, key: &str) -> bool {
        self.known_others.contains(key) || self.active_area_others.contains(key)
    }

    pub fn other_players_in_current_area(&self) -> usize {
        if self.active_area_overflowed {
            self.active_area_others.len().max(1)
        } else {
            self.active_area_others.len()
        }
    }

    pub fn known_count(&self) -> usize {
        self.known_others.len()
    }

    /// Merges newly learned historical counterparties into live `known_others` WITHOUT replacing
    /// live occupancy or evicting newer live evidence when already at capacity.
    pub fn merge_historical_known_without_evicting_live(&mut self, historical: &OtherPlayerTracker) {
        for key in historical.known_others.iter_newest_to_oldest() {
            self.known_others.insert_historical_if_room(key.clone());
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UnverifiedCandidate {
    pub key: String,
    pub character_name: String,
    pub class_name: Option<String>,
    pub level: Option<u32>,
    pub last_seen_at: i64,
}

/// Bounded (20) in-memory pool of unverified actor observations seen in protected/occupied areas
/// when no character identity is established yet. Never includes disqualified names.
#[derive(Debug, Clone, Default)]
pub struct UnverifiedCandidateTracker {
    items: VecDeque<UnverifiedCandidate>,
}

impl UnverifiedCandidateTracker {
    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn remove_key(&mut self, key: &str) {
        self.items.retain(|c| c.key != key);
    }

    pub fn record(
        &mut self,
        character_name: &str,
        class_name: Option<&str>,
        level: Option<u32>,
        timestamp: i64,
    ) {
        let Some(key) = normalize_character_key(character_name) else {
            return;
        };
        let existing_pos = self.items.iter().position(|c| c.key == key);
        let merged = if let Some(pos) = existing_pos {
            let mut prev = self.items.remove(pos).expect("valid index");
            if timestamp >= prev.last_seen_at {
                prev.character_name = character_name.trim().to_string();
            }
            if let Some(cls) = class_name.filter(|s| !s.trim().is_empty()) {
                if prev.class_name.is_none() || timestamp >= prev.last_seen_at {
                    prev.class_name = Some(cls.trim().to_string());
                }
            }
            if let Some(lvl) = level {
                prev.level = Some(prev.level.map_or(lvl, |p| p.max(lvl)));
            }
            prev.last_seen_at = prev.last_seen_at.max(timestamp);
            prev
        } else {
            UnverifiedCandidate {
                key,
                character_name: character_name.trim().to_string(),
                class_name: class_name
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string),
                level,
                last_seen_at: timestamp,
            }
        };
        while self.items.len() >= MAX_UNVERIFIED_CANDIDATES {
            self.items.pop_front();
        }
        self.items.push_back(merged);
    }

    pub fn list_newest_first(&self) -> Vec<UnverifiedCandidate> {
        self.items.iter().rev().cloned().collect()
    }

    pub fn find_by_key(&self, key: &str) -> Option<&UnverifiedCandidate> {
        self.items.iter().find(|c| c.key == key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorEventKind {
    LevelUp,
    PlayerDeath,
}

#[derive(Debug, Clone, Copy)]
pub struct IdentityDecisionContext<'a> {
    pub actor_kind: ActorEventKind,
    pub pinned_key: Option<&'a str>,
    pub pin_conflict: bool,
    pub established_key: Option<&'a str>,
    pub awaiting_identity: bool,
    pub is_known_other: bool,
    pub is_removed: bool,
    pub is_disqualified_review: bool,
    pub other_players_in_area: usize,
    pub zone_kind: Option<ZoneKind>,
    pub has_unpaused_endgame_run: bool,
    pub stream_uncertain: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityDecision {
    /// Accepted as the current/pinned character (updates metadata/splits or counts local death).
    AcceptCurrent,
    /// Accepted as a verified solo alt switch (clears prior class/level/timing before recording).
    AcceptSoloSwitch,
    /// Rejected because the actor is invalid, known other, removed, or disqualified.
    RejectDisqualified,
    /// Rejected because the actor does not match the active pin or established character.
    RejectMismatch,
    /// Rejected in cold-start Auto mode inside a protected/occupied area; safe to offer as an
    /// unverified one-click picker candidate without mutating stats, splits, deaths, or OBS.
    RejectOfferUnverified,
}

/// Deterministic source-rank tie-breaker when two trusted class observations share the exact
/// same timestamp (`LiveEvent > CandidateOrHydration > ReplayOrDb`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClassObservationRank {
    #[default]
    None = 0,
    ReplayOrDb = 1,
    CandidateOrHydration = 2,
    LiveEvent = 3,
}

impl ClassObservationRank {
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            3 => Self::LiveEvent,
            2 => Self::CandidateOrHydration,
            1 => Self::ReplayOrDb,
            _ => Self::None,
        }
    }
}

/// Single authoritative class-freshness rule shared across live events, hydration, replay, and DB:
/// - A blank candidate class NEVER overwrites a non-blank class.
/// - Any non-blank candidate replaces a missing class.
/// - A strictly newer timestamp ALWAYS wins (including ascendancy/respec at equal level).
/// - On equal timestamps, higher-or-equal deterministic `ClassObservationRank` wins.
/// - An older timestamp NEVER overwrites a newer trusted class.
pub fn should_replace_class_observation(
    current_class: Option<&str>,
    current_observed_at: Option<i64>,
    current_rank: ClassObservationRank,
    candidate_class: Option<&str>,
    candidate_observed_at: i64,
    candidate_rank: ClassObservationRank,
) -> bool {
    let Some(cand) = candidate_class.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let _ = cand;
    let has_current = current_class.is_some_and(|s| !s.trim().is_empty());
    if !has_current {
        return true;
    }
    match current_observed_at {
        None => true,
        Some(cur_ts) => {
            candidate_observed_at > cur_ts
                || (candidate_observed_at == cur_ts && candidate_rank >= current_rank)
        }
    }
}

/// Pure positive-ownership identity decision function (v1.1.8 §2.1).
///
/// Order:
/// 1. Disqualifications (`known_other`, `removed`, `disqualified_review`, invalid) ALWAYS reject.
/// 2. Valid non-conflicting explicit pin accepts ONLY the matching key; any other non-disqualified
///    `LevelUp` is offered strictly as an unverified candidate (never switches the pin).
/// 3. Independently confirmed Auto identity (`established_key`) accepts ONLY the matching key;
///    any other non-disqualified `LevelUp` is offered strictly as an unverified candidate,
///    regardless of zone, occupancy, apparent progression, or silence.
/// 4. With neither a pin nor a confirmed Auto identity, `LevelUp` is ALWAYS an unverified
///    candidate and `PlayerDeath` is ALWAYS rejected (never establishes ownership).
pub fn decide_actor_ownership(
    actor_name: &str,
    ctx: &IdentityDecisionContext<'_>,
) -> (Option<String>, IdentityDecision) {
    let Some(key) = normalize_character_key(actor_name) else {
        return (None, IdentityDecision::RejectDisqualified);
    };

    // Priority 1: Invalid, known other, active other, explicitly removed, or under disqualification review
    if ctx.is_known_other || ctx.is_removed || ctx.is_disqualified_review {
        return (Some(key), IdentityDecision::RejectDisqualified);
    }

    // Priority 2: Explicit pin (if conflicted, fail closed without silently switching!)
    if let Some(pin) = ctx.pinned_key {
        if ctx.pin_conflict {
            return (Some(key), IdentityDecision::RejectDisqualified);
        }
        if key == pin {
            return (Some(key), IdentityDecision::AcceptCurrent);
        }
        return match ctx.actor_kind {
            ActorEventKind::LevelUp => (Some(key), IdentityDecision::RejectOfferUnverified),
            ActorEventKind::PlayerDeath => (Some(key), IdentityDecision::RejectMismatch),
        };
    }

    // Priority 3: Independently confirmed Auto identity (persisted per-league confirmation only)
    if let Some(confirmed) = ctx.established_key {
        if key == confirmed {
            return (Some(key), IdentityDecision::AcceptCurrent);
        }
        return match ctx.actor_kind {
            ActorEventKind::LevelUp => (Some(key), IdentityDecision::RejectOfferUnverified),
            ActorEventKind::PlayerDeath => (Some(key), IdentityDecision::RejectMismatch),
        };
    }

    // Priority 4: No pin and no confirmed Auto identity -> positive confirmation required!
    match ctx.actor_kind {
        ActorEventKind::LevelUp => (Some(key), IdentityDecision::RejectOfferUnverified),
        ActorEventKind::PlayerDeath => (Some(key), IdentityDecision::RejectMismatch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recency_set_evicts_oldest_and_refreshes_duplicates() {
        let mut set = RecencyNameSet::new(3);
        set.record("a".into());
        set.record("b".into());
        set.record("c".into());
        // Refresh "a" so "b" becomes oldest
        set.record("a".into());
        set.record("d".into());
        assert!(set.contains("a"));
        assert!(!set.contains("b"));
        assert!(set.contains("c"));
        assert!(set.contains("d"));
        assert_eq!(set.len(), 3);
    }

    #[test]
    fn tracker_handles_presence_occupancy_whispers_and_area_reset() {
        let mut tr = OtherPlayerTracker::new();
        tr.on_presence("Alice", true);
        assert_eq!(tr.other_players_in_current_area(), 1);
        tr.on_presence("Alice", true);
        assert_eq!(tr.other_players_in_current_area(), 1);
        tr.on_presence("Bob", true);
        assert_eq!(tr.other_players_in_current_area(), 2);
        tr.on_presence("Alice", false);
        assert_eq!(tr.other_players_in_current_area(), 1);
        tr.on_presence("Alice", false);
        assert_eq!(tr.other_players_in_current_area(), 1);
        // Unmatched leave still marks known_other without underflowing
        tr.on_presence("Charlie", false);
        assert_eq!(tr.other_players_in_current_area(), 1);
        assert!(tr.is_known_other("alice"));
        assert!(tr.is_known_other("bob"));
        assert!(tr.is_known_other("charlie"));
        // Trade whisper marks known_other without increasing occupancy
        tr.on_trade_counterparty("BuyerOne");
        assert!(tr.is_known_other("buyerone"));
        assert_eq!(tr.other_players_in_current_area(), 1);
        // New physical area clears occupancy but keeps known_others
        tr.on_new_physical_area();
        assert_eq!(tr.other_players_in_current_area(), 0);
        assert!(tr.is_known_other("alice"));
        assert!(tr.is_known_other("buyerone"));
    }

    #[test]
    fn priority_rules_enforce_pin_party_map_and_solo_alt_switch() {
        // Priority 1: known other rejected even if pinned
        let (_, dec) = decide_actor_ownership(
            "PartyMate",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::LevelUp,
                pinned_key: Some("partymate"),
                pin_conflict: false,
                established_key: Some("partymate"),
                awaiting_identity: false,
                is_known_other: true,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 0,
                zone_kind: Some(ZoneKind::Town),
                has_unpaused_endgame_run: false,
                stream_uncertain: false,
            },
        );
        assert_eq!(dec, IdentityDecision::RejectDisqualified);

        // Priority 3: in already-open Map with 0 presence lines, different level-up is candidate only (never accepted!)
        let (_, dec) = decide_actor_ownership(
            "PartyHost",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::LevelUp,
                pinned_key: None,
                pin_conflict: false,
                established_key: Some("xdeadonuyom"),
                awaiting_identity: false,
                is_known_other: false,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 0,
                zone_kind: Some(ZoneKind::Map),
                has_unpaused_endgame_run: true,
                stream_uncertain: false,
            },
        );
        assert_eq!(dec, IdentityDecision::RejectOfferUnverified);

        // Priority 3B (v1.1.8 mandatory positive ownership): even in quiet unoccupied Town,
        // an unconfirmed alt/stranger is NEVER auto-counted — offered as unverified candidate only!
        let (_, dec) = decide_actor_ownership(
            "MyAlt",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::LevelUp,
                pinned_key: None,
                pin_conflict: false,
                established_key: Some("xdeadonuyom"),
                awaiting_identity: false,
                is_known_other: false,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 0,
                zone_kind: Some(ZoneKind::Town),
                has_unpaused_endgame_run: false,
                stream_uncertain: false,
            },
        );
        assert_eq!(dec, IdentityDecision::RejectOfferUnverified);

        // Priority 3C: confirmed Auto self still counts even inside an occupied party map
        let (_, dec) = decide_actor_ownership(
            "xDeadonuyom",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::LevelUp,
                pinned_key: None,
                pin_conflict: false,
                established_key: Some("xdeadonuyom"),
                awaiting_identity: false,
                is_known_other: false,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 3,
                zone_kind: Some(ZoneKind::Map),
                has_unpaused_endgame_run: true,
                stream_uncertain: true,
            },
        );
        assert_eq!(dec, IdentityDecision::AcceptCurrent);

        // Priority 4: cold-start unknown in Map or Town offers unverified candidate only; death rejects
        let (_, dec) = decide_actor_ownership(
            "UnknownMapper",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::LevelUp,
                pinned_key: None,
                pin_conflict: false,
                established_key: None,
                awaiting_identity: false,
                is_known_other: false,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 0,
                zone_kind: Some(ZoneKind::Map),
                has_unpaused_endgame_run: false,
                stream_uncertain: false,
            },
        );
        assert_eq!(dec, IdentityDecision::RejectOfferUnverified);
    }
}
