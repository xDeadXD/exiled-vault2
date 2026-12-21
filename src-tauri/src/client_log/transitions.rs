//! Shared language-independent zone-transition reducer for `Client.txt`.
//!
//! Used uniformly by:
//! - Live `ClientLogService` watcher (`client_log/mod.rs`)
//! - Silent startup tail hydration (`client_log/parser.rs::hydrate_state_from_tail_bytes`)
//! - Bounded `"Import Today's Log"` historical replay (`client_log/mod.rs`)
//!
//! Guarantees:
//! - `Generating level <N> area "<Code>"` immediately produces ONE logical `ZoneTransition`
//!   with a stable `TransitionIdentity` (`stream_epoch`, `sequence`), proven `zone_kind`,
//!   `area_code`, `area_level`, `seed`, and a humanized provisional `display_label`.
//! - Subsequent `[SCENE]` or `: You have entered ...` lines within `-2..=+20s` enrich that
//!   SAME transition identity (`is_enrichment = true`) following strict label precedence
//!   (`System > Scene > CodeFallback`) without opening/closing another run, duplicating
//!   compatibility events, double-advancing campaign routes, or double-refreshing stash.
//! - A later localized display string NEVER undoes a proven `zone_kind` from `area_code`.
//! - Unpaired scene/system-first entries wait in a bounded `0..=2s` provisional slot so an
//!   immediately following `AreaGenerated` merges into ONE transition instead of two; if none
//!   arrives within 2s (or on `flush_all*()` / non-zone event), the provisional entry commits
//!   as an unpaired fallback transition.
//! - `PlayerAreaPresence` arriving while a provisional entry is held is buffered against that
//!   provisional entry (bounded at 64 events) and delivered immediately AFTER the resulting
//!   `ZoneTransition`, BEFORE any subsequent `LevelUp` or `PlayerDeath`.
//! - File changes or log truncations call `reset_stream()` to bump `stream_epoch` and drop
//!   stale pairing and buffered presence state.

use serde::{Deserialize, Serialize};

use crate::client_log::parser::{
    classify_zone_name, humanize_area_code, is_ignored_scene_name, ClientLogEvent, ZoneKind,
};

/// Lower bound (`label_ts - gen_ts >= -2s`) of the unified generation-to-label pairing window.
pub const PAIRING_WINDOW_BEFORE_SECS: i64 = -2;
/// Upper bound (`label_ts - gen_ts <= +20s`) of the unified generation-to-label pairing window.
pub const PAIRING_WINDOW_AFTER_SECS: i64 = 20;
/// Maximum hold window (seconds) for a scene/system-first provisional transition awaiting `AreaGenerated`.
pub const PROVISIONAL_EXPIRY_SECS: i64 = 2;
/// Hard bound on presence events buffered behind an uncommitted provisional zone transition.
pub const MAX_BUFFERED_PRESENCE: usize = 64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TransitionSource {
    AreaGenerated,
    SystemZoneEntered,
    SceneFallback,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum DisplayLabelSource {
    CodeFallback = 0,
    Scene = 1,
    System = 2,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct TransitionIdentity {
    pub stream_epoch: u64,
    pub sequence: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoneTransition {
    pub identity: TransitionIdentity,
    pub source: TransitionSource,
    pub label_source: DisplayLabelSource,
    /// `false` on the initial logical entry for `identity`; `true` when a higher-precedence
    /// display label enriches that same transition identity.
    pub is_enrichment: bool,
    pub area_code: Option<String>,
    pub area_level: Option<u32>,
    pub seed: Option<u64>,
    pub zone_kind: ZoneKind,
    pub display_label: String,
    pub timestamp: i64,
}

#[derive(Debug, Clone)]
struct PendingGeneration {
    identity: TransitionIdentity,
    area_code: String,
    area_level: u32,
    seed: Option<u64>,
    zone_kind: ZoneKind,
    label_source: DisplayLabelSource,
    display_label: String,
    timestamp: i64,
}

#[derive(Debug, Clone)]
struct ProvisionalEntry {
    zone_name: String,
    from_scene_fallback: bool,
    timestamp: i64,
}

#[derive(Debug, Clone)]
pub struct ZoneTransitionReducer {
    stream_epoch: u64,
    next_sequence: u64,
    pending_gen: Option<PendingGeneration>,
    provisional: Option<ProvisionalEntry>,
    buffered_presence: Vec<ClientLogEvent>,
    last_committed_unpaired: Option<(String, DisplayLabelSource, i64)>,
}

impl Default for ZoneTransitionReducer {
    fn default() -> Self {
        Self {
            stream_epoch: 1,
            next_sequence: 1,
            pending_gen: None,
            provisional: None,
            buffered_presence: Vec::new(),
            last_committed_unpaired: None,
        }
    }
}

impl ZoneTransitionReducer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets pairing and buffered presence state on file path change, rotation, or truncation.
    pub fn reset_stream(&mut self) {
        self.stream_epoch = self.stream_epoch.saturating_add(1);
        self.next_sequence = 1;
        self.pending_gen = None;
        self.provisional = None;
        self.buffered_presence.clear();
        self.last_committed_unpaired = None;
    }

    fn alloc_identity(&mut self) -> TransitionIdentity {
        let id = TransitionIdentity {
            stream_epoch: self.stream_epoch,
            sequence: self.next_sequence,
        };
        self.next_sequence = self.next_sequence.saturating_add(1);
        id
    }

    fn commit_provisional(&mut self, prov: ProvisionalEntry) -> ZoneTransition {
        let identity = self.alloc_identity();
        let source = if prov.from_scene_fallback {
            TransitionSource::SceneFallback
        } else {
            TransitionSource::SystemZoneEntered
        };
        let label_source = if prov.from_scene_fallback {
            DisplayLabelSource::Scene
        } else {
            DisplayLabelSource::System
        };
        let zone_kind = classify_zone_name(&prov.zone_name, None);
        self.last_committed_unpaired =
            Some((prov.zone_name.clone(), label_source, prov.timestamp));
        ZoneTransition {
            identity,
            source,
            label_source,
            is_enrichment: false,
            area_code: None,
            area_level: None,
            seed: None,
            zone_kind,
            display_label: prov.zone_name,
            timestamp: prov.timestamp,
        }
    }

    fn drain_buffered_presence_into(&mut self, out: &mut Vec<ClientLogEvent>) {
        if !self.buffered_presence.is_empty() {
            out.append(&mut self.buffered_presence);
        }
    }

    /// Commits a held provisional scene/system entry once `now_ts - prov.timestamp > 2s`,
    /// returning the transition followed immediately by any presence events buffered behind it.
    pub fn flush_expired_events(&mut self, now_ts: i64) -> Vec<ClientLogEvent> {
        let expired = self
            .provisional
            .as_ref()
            .is_some_and(|p| now_ts - p.timestamp > PROVISIONAL_EXPIRY_SECS);
        if expired {
            if let Some(prov) = self.provisional.take() {
                let mut out = vec![ClientLogEvent::ZoneTransition(self.commit_provisional(prov))];
                self.drain_buffered_presence_into(&mut out);
                return out;
            }
        }
        Vec::new()
    }

    /// Forces any held provisional entry to commit, returning the transition followed immediately
    /// by any buffered presence events (used at EOF, LevelUp, PlayerDeath, or overflow).
    pub fn flush_all_events(&mut self) -> Vec<ClientLogEvent> {
        let mut out = Vec::new();
        if let Some(prov) = self.provisional.take() {
            out.push(ClientLogEvent::ZoneTransition(self.commit_provisional(prov)));
        }
        self.drain_buffered_presence_into(&mut out);
        out
    }

    /// Legacy zone-only wrapper: commits expired provisional zone transitions.
    pub fn flush_expired(&mut self, now_ts: i64) -> Vec<ZoneTransition> {
        self.flush_expired_events(now_ts)
            .into_iter()
            .filter_map(|ev| match ev {
                ClientLogEvent::ZoneTransition(tr) => Some(tr),
                _ => None,
            })
            .collect()
    }

    /// Legacy zone-only wrapper: forces any held provisional zone transition to commit.
    pub fn flush_all(&mut self) -> Vec<ZoneTransition> {
        self.flush_all_events()
            .into_iter()
            .filter_map(|ev| match ev {
                ClientLogEvent::ZoneTransition(tr) => Some(tr),
                _ => None,
            })
            .collect()
    }

    /// Reduces an `AreaGenerated` log line into canonical ordered events (zone transition(s) plus
    /// any presence events that were buffered behind a merged or flushed provisional entry).
    pub fn push_area_generated_events(
        &mut self,
        area_level: u32,
        area_code: String,
        seed: Option<u64>,
        zone_kind: ZoneKind,
        timestamp: i64,
    ) -> Vec<ClientLogEvent> {
        let mut out: Vec<ClientLogEvent> = Vec::new();
        let mut merged_label: Option<(String, DisplayLabelSource)> = None;
        let mut presence_after_merged = false;

        if let Some(prov) = self.provisional.take() {
            let dt_gen_after_prov = timestamp - prov.timestamp;
            let compatible = !(zone_kind != ZoneKind::Hideout
                && classify_zone_name(&prov.zone_name, None) == ZoneKind::Hideout);
            if compatible && (0..=PROVISIONAL_EXPIRY_SECS).contains(&dt_gen_after_prov) {
                let lbl_src = if prov.from_scene_fallback {
                    DisplayLabelSource::Scene
                } else {
                    DisplayLabelSource::System
                };
                merged_label = Some((prov.zone_name, lbl_src));
                presence_after_merged = true;
            } else {
                out.push(ClientLogEvent::ZoneTransition(self.commit_provisional(prov)));
                self.drain_buffered_presence_into(&mut out);
            }
        }

        let identity = self.alloc_identity();
        let (display_label, label_source) = match merged_label {
            Some((lbl, src)) => (lbl, src),
            None => {
                let humanized = humanize_area_code(&area_code);
                let fallback = if humanized.is_empty() {
                    area_code.clone()
                } else {
                    humanized
                };
                (fallback, DisplayLabelSource::CodeFallback)
            }
        };

        self.pending_gen = Some(PendingGeneration {
            identity,
            area_code: area_code.clone(),
            area_level,
            seed,
            zone_kind,
            label_source,
            display_label: display_label.clone(),
            timestamp,
        });

        out.push(ClientLogEvent::ZoneTransition(ZoneTransition {
            identity,
            source: TransitionSource::AreaGenerated,
            label_source,
            is_enrichment: false,
            area_code: Some(area_code),
            area_level: Some(area_level),
            seed,
            zone_kind,
            display_label,
            timestamp,
        }));

        if presence_after_merged {
            self.drain_buffered_presence_into(&mut out);
        }

        out
    }

    /// Legacy zone-only helper for `AreaGenerated`.
    pub fn push_area_generated(
        &mut self,
        area_level: u32,
        area_code: String,
        seed: Option<u64>,
        zone_kind: ZoneKind,
        timestamp: i64,
    ) -> Vec<ZoneTransition> {
        self.push_area_generated_events(area_level, area_code, seed, zone_kind, timestamp)
            .into_iter()
            .filter_map(|ev| match ev {
                ClientLogEvent::ZoneTransition(tr) => Some(tr),
                _ => None,
            })
            .collect()
    }

    /// Reduces a `ZoneEntered` (`System` or `[SCENE]`) line into ordered events, draining any
    /// buffered presence behind an expired or replaced provisional zone transition.
    pub fn push_zone_entered_events(
        &mut self,
        zone_name: String,
        from_scene_fallback: bool,
        timestamp: i64,
    ) -> Vec<ClientLogEvent> {
        let trimmed = zone_name.trim().to_string();
        if is_ignored_scene_name(&trimmed) {
            return Vec::new();
        }

        let mut out = self.flush_expired_events(timestamp);

        let incoming_label_src = if from_scene_fallback {
            DisplayLabelSource::Scene
        } else {
            DisplayLabelSource::System
        };

        if let Some(gen) = self.pending_gen.as_mut() {
            let dt = timestamp - gen.timestamp;
            if (PAIRING_WINDOW_BEFORE_SECS..=PAIRING_WINDOW_AFTER_SECS).contains(&dt) {
                match gen.label_source {
                    DisplayLabelSource::System => {
                        if gen.display_label.eq_ignore_ascii_case(&trimmed) {
                            return out;
                        }
                        self.pending_gen = None;
                    }
                    DisplayLabelSource::Scene => {
                        if from_scene_fallback {
                            if gen.display_label.eq_ignore_ascii_case(&trimmed) {
                                return out;
                            }
                            self.pending_gen = None;
                        } else {
                            let contradicts_kind = gen.zone_kind != ZoneKind::Hideout
                                && classify_zone_name(&trimmed, None) == ZoneKind::Hideout;
                            if contradicts_kind {
                                self.pending_gen = None;
                            } else {
                                gen.label_source = DisplayLabelSource::System;
                                gen.display_label = trimmed.clone();
                                out.push(ClientLogEvent::ZoneTransition(ZoneTransition {
                                    identity: gen.identity,
                                    source: TransitionSource::SystemZoneEntered,
                                    label_source: DisplayLabelSource::System,
                                    is_enrichment: true,
                                    area_code: Some(gen.area_code.clone()),
                                    area_level: Some(gen.area_level),
                                    seed: gen.seed,
                                    zone_kind: gen.zone_kind,
                                    display_label: trimmed,
                                    timestamp: gen.timestamp,
                                }));
                                return out;
                            }
                        }
                    }
                    DisplayLabelSource::CodeFallback => {
                        let contradicts_kind = gen.zone_kind != ZoneKind::Hideout
                            && classify_zone_name(&trimmed, None) == ZoneKind::Hideout;
                        if contradicts_kind {
                            self.pending_gen = None;
                        } else {
                            gen.label_source = incoming_label_src;
                            gen.display_label = trimmed.clone();
                            out.push(ClientLogEvent::ZoneTransition(ZoneTransition {
                                identity: gen.identity,
                                source: if from_scene_fallback {
                                    TransitionSource::SceneFallback
                                } else {
                                    TransitionSource::SystemZoneEntered
                                },
                                label_source: incoming_label_src,
                                is_enrichment: true,
                                area_code: Some(gen.area_code.clone()),
                                area_level: Some(gen.area_level),
                                seed: gen.seed,
                                zone_kind: gen.zone_kind,
                                display_label: trimmed,
                                timestamp: gen.timestamp,
                            }));
                            return out;
                        }
                    }
                }
            } else {
                self.pending_gen = None;
            }
        }

        if let Some((ref prev_name, _, prev_ts)) = self.last_committed_unpaired {
            if prev_name.eq_ignore_ascii_case(&trimmed)
                && (timestamp - prev_ts).abs() <= PROVISIONAL_EXPIRY_SECS
            {
                return out;
            }
        }

        if let Some(ref mut prov) = self.provisional {
            if prov.zone_name.eq_ignore_ascii_case(&trimmed)
                && (timestamp - prov.timestamp).abs() <= PROVISIONAL_EXPIRY_SECS
            {
                if !from_scene_fallback && prov.from_scene_fallback {
                    prov.from_scene_fallback = false;
                    prov.zone_name = trimmed;
                }
                return out;
            }
            let prev = self.provisional.take().expect("checked Some");
            out.push(ClientLogEvent::ZoneTransition(self.commit_provisional(prev)));
            self.drain_buffered_presence_into(&mut out);
        }

        self.provisional = Some(ProvisionalEntry {
            zone_name: trimmed,
            from_scene_fallback,
            timestamp,
        });

        out
    }

    /// Legacy zone-only helper for `ZoneEntered`.
    pub fn push_zone_entered(
        &mut self,
        zone_name: String,
        from_scene_fallback: bool,
        timestamp: i64,
    ) -> Vec<ZoneTransition> {
        self.push_zone_entered_events(zone_name, from_scene_fallback, timestamp)
            .into_iter()
            .filter_map(|ev| match ev {
                ClientLogEvent::ZoneTransition(tr) => Some(tr),
                _ => None,
            })
            .collect()
    }

    /// Feeds any parsed `ClientLogEvent` through the reducer, turning raw `AreaGenerated` and
    /// `ZoneEntered` events into canonical `ClientLogEvent::ZoneTransition` events while keeping
    /// exact chronological ordering for `PlayerAreaPresence`, `LevelUp`, and `PlayerDeath`.
    pub fn push_event(&mut self, event: ClientLogEvent) -> Vec<ClientLogEvent> {
        match event {
            ClientLogEvent::AreaGenerated {
                area_level,
                area_code,
                seed,
                zone_kind,
                timestamp,
            } => self.push_area_generated_events(area_level, area_code, seed, zone_kind, timestamp),
            ClientLogEvent::ZoneEntered {
                zone_name,
                from_scene_fallback,
                timestamp,
            } => self.push_zone_entered_events(zone_name, from_scene_fallback, timestamp),
            ClientLogEvent::PlayerAreaPresence {
                player_name,
                joined,
                timestamp,
            } => {
                let mut out = self.flush_expired_events(timestamp);
                let ev = ClientLogEvent::PlayerAreaPresence {
                    player_name,
                    joined,
                    timestamp,
                };
                if self.provisional.is_some() {
                    if self.buffered_presence.len() >= MAX_BUFFERED_PRESENCE {
                        // Overflow guard: safely flush provisional + queued presence, then deliver this one
                        out.extend(self.flush_all_events());
                        out.push(ev);
                    } else {
                        self.buffered_presence.push(ev);
                    }
                } else {
                    out.push(ev);
                }
                out
            }
            other => {
                let mut out: Vec<ClientLogEvent> = match &other {
                    ClientLogEvent::PlayerDeath { .. } | ClientLogEvent::LevelUp { .. } => {
                        self.flush_all_events()
                    }
                    ClientLogEvent::TradeWhisper { timestamp, .. } => {
                        self.flush_expired_events(*timestamp)
                    }
                    _ => Vec::new(),
                };
                out.push(other);
                out
            }
        }
    }
}
