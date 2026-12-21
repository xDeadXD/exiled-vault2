use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::debug;

use crate::client_log::parser::ClientLogEvent;
use crate::clipboard::{write_clipboard_text, ClipboardOwner};
use crate::db::{Database, NewTradeWhisper, TradeWhisperFilter, TradeWhisperRecord};
use crate::error::{AppError, AppResult};

/// Safeguard 2: Whispers older than 10 minutes during "Import Today's Log" are marked `"done"`
/// so the HUD Whisper Stack only surfaces fresh, actionable trades.
pub const HISTORICAL_WHISPER_ACTIVE_WINDOW_SECS: i64 = 10 * 60;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TradeWhisperAction {
    Invite,
    Trade,
    Busy,
    Thanks,
    Kick,
    Item,
    ReWhisper,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeActionCopyResult {
    pub copied_text: String,
    pub action_label: String,
}

#[derive(Default)]
pub struct TradeCompanionService;

impl TradeCompanionService {
    pub fn spawn_subscriber(app: AppHandle, mut rx: broadcast::Receiver<ClientLogEvent>) {
        tauri::async_runtime::spawn(async move {
            loop {
                let event = match rx.recv().await {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        debug!("TradeCompanionService subscriber lagged by {n} events");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };

                let Some(db) = app.try_state::<Database>() else {
                    continue;
                };

                match event {
                    ClientLogEvent::TradeWhisper {
                        direction,
                        guild,
                        player_name,
                        item_name,
                        price_amount,
                        price_currency,
                        league,
                        stash_tab,
                        stash_x,
                        stash_y,
                        raw_message,
                        timestamp,
                    } => {
                        let new_whisper = NewTradeWhisper {
                            direction: direction.as_str().to_string(),
                            player_name,
                            guild: guild.unwrap_or_default(),
                            item_name,
                            price_amount,
                            price_currency: price_currency.unwrap_or_default(),
                            league: league.unwrap_or_default(),
                            stash_tab: stash_tab.unwrap_or_default(),
                            stash_x,
                            stash_y,
                            raw_message,
                            status: "active".to_string(),
                            in_hideout: false,
                            received_at: timestamp,
                        };
                        if let Ok((rec, inserted_new)) = db.insert_trade_whisper(&new_whisper) {
                            if inserted_new {
                                // Live receive event allows frontend to trigger optional muted-by-default chime
                                let _ = app.emit("trade-whisper-received", &rec);
                            }
                            if let Ok(all) = db.list_trade_whispers(&TradeWhisperFilter {
                                limit: Some(200),
                                ..Default::default()
                            }) {
                                let _ = app.emit("trade-whisper-updated", &all);
                            }
                        }
                    }

                    ClientLogEvent::PlayerAreaPresence {
                        player_name,
                        joined,
                        ..
                    } => {
                        if let Ok(changed) =
                            db.update_active_whispers_hideout_presence(&player_name, joined)
                        {
                            if changed > 0 {
                                if let Ok(all) = db.list_trade_whispers(&TradeWhisperFilter {
                                    limit: Some(200),
                                    ..Default::default()
                                }) {
                                    let _ = app.emit("trade-whisper-updated", &all);
                                }
                            }
                        }
                    }

                    _ => {}
                }
            }
        });
    }

    /// Safeguard 2: Silent historical replay for "Import Today's Log".
    /// Never emits `"trade-whisper-received"` (no chime spam) and marks whispers older than
    /// 10 minutes as `status = "done"` so the HUD Whisper Stack only displays fresh active trades.
    pub fn replay_historical_events(
        &self,
        db: &Database,
        events: &[ClientLogEvent],
        now_ts: i64,
    ) -> AppResult<usize> {
        let mut imported = 0usize;
        for ev in events {
            match ev {
                ClientLogEvent::TradeWhisper {
                    direction,
                    guild,
                    player_name,
                    item_name,
                    price_amount,
                    price_currency,
                    league,
                    stash_tab,
                    stash_x,
                    stash_y,
                    raw_message,
                    timestamp,
                } => {
                    let is_fresh = now_ts.saturating_sub(*timestamp)
                        <= HISTORICAL_WHISPER_ACTIVE_WINDOW_SECS;
                    let status = if is_fresh { "active" } else { "done" };
                    let (_, inserted_new) = db.insert_trade_whisper(&NewTradeWhisper {
                        direction: direction.as_str().to_string(),
                        player_name: player_name.clone(),
                        guild: guild.clone().unwrap_or_default(),
                        item_name: item_name.clone(),
                        price_amount: *price_amount,
                        price_currency: price_currency.clone().unwrap_or_default(),
                        league: league.clone().unwrap_or_default(),
                        stash_tab: stash_tab.clone().unwrap_or_default(),
                        stash_x: *stash_x,
                        stash_y: *stash_y,
                        raw_message: raw_message.clone(),
                        status: status.to_string(),
                        in_hideout: false,
                        received_at: *timestamp,
                    })?;
                    if inserted_new {
                        imported += 1;
                    }
                }
                ClientLogEvent::PlayerAreaPresence {
                    player_name,
                    joined,
                    ..
                } => {
                    let _ = db.update_active_whispers_hideout_presence(player_name, *joined);
                }
                _ => {}
            }
        }
        Ok(imported)
    }

    pub fn copy_single_action(
        &self,
        db: &Database,
        owner: ClipboardOwner,
        whisper_id: i64,
        action: TradeWhisperAction,
    ) -> AppResult<TradeActionCopyResult> {
        let whisper = db
            .get_trade_whisper_by_id(whisper_id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Trade whisper #{whisper_id} not found")))?;
        let (copied_text, action_label) = format_single_action_command(&whisper, action)?;
        write_clipboard_text(owner, &copied_text)?;
        Ok(TradeActionCopyResult {
            copied_text,
            action_label: action_label.to_string(),
        })
    }
}

/// Strictly ToS-compliant single-action command formatter (max 1 manual clipboard write per click;
/// sanitizes CR/LF newlines so multi-command injection is impossible).
pub fn format_single_action_command(
    whisper: &TradeWhisperRecord,
    action: TradeWhisperAction,
) -> AppResult<(String, &'static str)> {
    let player = sanitize_single_line(&whisper.player_name);
    if player.is_empty() && action != TradeWhisperAction::Item {
        return Err(AppError::InvalidInput(
            "Whisper has no valid player name.".to_string(),
        ));
    }

    match action {
        TradeWhisperAction::Invite => Ok((format!("/invite {player}"), "Copied Invite")),
        TradeWhisperAction::Trade => Ok((format!("/tradewith {player}"), "Copied Trade")),
        TradeWhisperAction::Busy => Ok((format!("@{player} 1 min, in map"), "Copied Busy")),
        TradeWhisperAction::Thanks => Ok((format!("@{player} Thanks, gl!"), "Copied Thanks")),
        TradeWhisperAction::Kick => Ok((format!("/kick {player}"), "Copied Kick")),
        TradeWhisperAction::Item => {
            let item = sanitize_single_line(&whisper.item_name);
            if item.is_empty() {
                return Err(AppError::InvalidInput(
                    "Whisper has no item name to copy.".to_string(),
                ));
            }
            Ok((item, "Copied Item Name"))
        }
        TradeWhisperAction::ReWhisper => {
            let msg = sanitize_single_line(&whisper.raw_message);
            if msg.is_empty() {
                return Err(AppError::InvalidInput(
                    "Whisper has no raw message to re-send.".to_string(),
                ));
            }
            Ok((format!("@{player} {msg}"), "Copied Re-Whisper"))
        }
    }
}

fn sanitize_single_line(raw: &str) -> String {
    raw.replace(['\r', '\n', '\0'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_log::parser::WhisperDirection;

    fn sample_whisper() -> TradeWhisperRecord {
        TradeWhisperRecord {
            id: 1,
            direction: "incoming".to_string(),
            player_name: "FastBuyer".to_string(),
            guild: "Exiles".to_string(),
            item_name: "Headhunter Heavy Belt".to_string(),
            price_amount: Some(45.0),
            price_currency: "divine".to_string(),
            league: "Forbidden Rites".to_string(),
            stash_tab: "Sell".to_string(),
            stash_x: Some(3),
            stash_y: Some(7),
            raw_message: "Hi, I would like to buy your Headhunter Heavy Belt listed for 45 divine in Forbidden Rites".to_string(),
            status: "active".to_string(),
            in_hideout: false,
            received_at: 1_760_000_000,
        }
    }

    #[test]
    fn formats_single_tos_safe_commands_and_strips_newlines() {
        let mut w = sample_whisper();
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::Invite)
                .unwrap()
                .0,
            "/invite FastBuyer"
        );
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::Trade)
                .unwrap()
                .0,
            "/tradewith FastBuyer"
        );
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::Busy)
                .unwrap()
                .0,
            "@FastBuyer 1 min, in map"
        );
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::Thanks)
                .unwrap()
                .0,
            "@FastBuyer Thanks, gl!"
        );
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::Kick)
                .unwrap()
                .0,
            "/kick FastBuyer"
        );
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::Item)
                .unwrap()
                .0,
            "Headhunter Heavy Belt"
        );
        assert_eq!(
            format_single_action_command(&w, TradeWhisperAction::ReWhisper)
                .unwrap()
                .0,
            "@FastBuyer Hi, I would like to buy your Headhunter Heavy Belt listed for 45 divine in Forbidden Rites"
        );

        // Newline injection attempt must be flattened to a single line
        w.player_name = "Bad\r\n/kick Everyone".to_string();
        let cmd = format_single_action_command(&w, TradeWhisperAction::Invite)
            .unwrap()
            .0;
        assert!(!cmd.contains('\n') && !cmd.contains('\r'));
    }

    #[test]
    fn historical_replay_marks_old_whispers_done_and_keeps_fresh_active() {
        let db = Database::open_in_memory().expect("open db");
        let svc = TradeCompanionService;
        let now_ts = 1_760_002_000;

        let events = vec![
            ClientLogEvent::TradeWhisper {
                direction: WhisperDirection::Incoming,
                guild: None,
                player_name: "OldBuyer".to_string(),
                item_name: "Old Ring".to_string(),
                price_amount: Some(10.0),
                price_currency: Some("exalt".to_string()),
                league: Some("Forbidden Rites".to_string()),
                stash_tab: None,
                stash_x: None,
                stash_y: None,
                raw_message: "Hi, I would like to buy your Old Ring listed for 10 exalted in Forbidden Rites".to_string(),
                timestamp: now_ts - 900, // 15 min old => MUST be marked "done"
            },
            ClientLogEvent::TradeWhisper {
                direction: WhisperDirection::Incoming,
                guild: None,
                player_name: "FreshBuyer".to_string(),
                item_name: "Fresh Ring".to_string(),
                price_amount: Some(25.0),
                price_currency: Some("exalt".to_string()),
                league: Some("Forbidden Rites".to_string()),
                stash_tab: None,
                stash_x: None,
                stash_y: None,
                raw_message: "Hi, I would like to buy your Fresh Ring listed for 25 exalted in Forbidden Rites".to_string(),
                timestamp: now_ts - 120, // 2 min old => stays "active"
            },
            ClientLogEvent::PlayerAreaPresence {
                player_name: "FreshBuyer".to_string(),
                joined: true,
                timestamp: now_ts - 60,
            },
        ];

        let count = svc
            .replay_historical_events(&db, &events, now_ts)
            .expect("replay whispers");
        assert_eq!(count, 2);

        let all = db
            .list_trade_whispers(&TradeWhisperFilter::default())
            .expect("list");
        let old = all.iter().find(|w| w.player_name == "OldBuyer").unwrap();
        let fresh = all.iter().find(|w| w.player_name == "FreshBuyer").unwrap();
        assert_eq!(old.status, "done");
        assert_eq!(fresh.status, "active");
        assert!(fresh.in_hideout);
    }
}
