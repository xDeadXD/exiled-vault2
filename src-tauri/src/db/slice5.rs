use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

/// Maximum number of retained trade whisper log rows in SQLite.
pub const MAX_TRADE_WHISPER_LOG_ROWS: i64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MappingSessionRecord {
    pub id: i64,
    pub league: String,
    pub character_name: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub active: bool,
    pub start_stash_snapshot_id: Option<i64>,
    pub latest_stash_snapshot_id: Option<i64>,
    pub notes: String,
    #[serde(default)]
    pub active_elapsed_secs: i64,
    #[serde(default)]
    pub last_active_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapRunRecord {
    pub id: i64,
    pub session_id: i64,
    pub league: String,
    pub character_name: String,
    pub map_name: String,
    pub area_code: String,
    pub area_level: u32,
    pub zone_kind: String, // "hideout" | "town" | "campaign" | "map" | "pinnacle"
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub duration_secs: i64,
    pub hideout_secs: i64,
    pub deaths: u32,
    pub net_currency_exalt: Option<f64>,
    pub net_currency_divine: Option<f64>,
    pub stash_start_snapshot_id: Option<i64>,
    pub stash_end_snapshot_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct NewMapRun {
    pub session_id: i64,
    pub league: String,
    pub character_name: String,
    pub map_name: String,
    pub area_code: String,
    pub area_level: u32,
    pub zone_kind: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub duration_secs: i64,
    pub hideout_secs: i64,
    pub deaths: u32,
    pub net_currency_exalt: Option<f64>,
    pub net_currency_divine: Option<f64>,
    pub stash_start_snapshot_id: Option<i64>,
    pub stash_end_snapshot_id: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct MapRunUpdate {
    pub ended_at: Option<i64>,
    pub duration_secs: i64,
    pub hideout_secs: i64,
    pub deaths: u32,
    pub net_currency_exalt: Option<f64>,
    pub net_currency_divine: Option<f64>,
    pub stash_end_snapshot_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LevelingEventRecord {
    pub id: i64,
    pub league: String,
    pub character_name: String,
    pub class_name: String,
    pub level: u32,
    pub zone_name: String,
    pub elapsed_secs: i64,
    pub recorded_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DetectedCharacterProfile {
    pub character_name: String,
    pub class_name: Option<String>,
    pub level: Option<u32>,
    pub last_zone_name: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TradeWhisperRecord {
    pub id: i64,
    pub direction: String, // "incoming" | "outgoing"
    pub player_name: String,
    pub guild: String,
    pub item_name: String,
    pub price_amount: Option<f64>,
    pub price_currency: String,
    pub league: String,
    pub stash_tab: String,
    pub stash_x: Option<u32>,
    pub stash_y: Option<u32>,
    pub raw_message: String,
    pub status: String, // "active" | "done" | "dismissed"
    pub in_hideout: bool,
    pub received_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewTradeWhisper {
    pub direction: String,
    pub player_name: String,
    pub guild: String,
    pub item_name: String,
    pub price_amount: Option<f64>,
    pub price_currency: String,
    pub league: String,
    pub stash_tab: String,
    pub stash_x: Option<u32>,
    pub stash_y: Option<u32>,
    pub raw_message: String,
    pub status: String,
    pub in_hideout: bool,
    pub received_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeWhisperFilter {
    pub direction: Option<String>, // "all" | "incoming" | "outgoing"
    pub status: Option<String>,    // "all" | "active" | "done" | "dismissed"
    pub search: Option<String>,
    pub limit: Option<usize>,
}

fn map_session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MappingSessionRecord> {
    Ok(MappingSessionRecord {
        id: row.get(0)?,
        league: row.get(1)?,
        character_name: row.get(2)?,
        started_at: row.get(3)?,
        ended_at: row.get(4)?,
        active: row.get::<_, i64>(5)? != 0,
        start_stash_snapshot_id: row.get(6)?,
        latest_stash_snapshot_id: row.get(7)?,
        notes: row.get(8)?,
        active_elapsed_secs: row.get::<_, i64>(9)?.max(0),
        last_active_at: row.get(10)?,
    })
}

fn map_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MapRunRecord> {
    Ok(MapRunRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        league: row.get(2)?,
        character_name: row.get(3)?,
        map_name: row.get(4)?,
        area_code: row.get(5)?,
        area_level: row.get::<_, i64>(6)?.max(0) as u32,
        zone_kind: row.get(7)?,
        started_at: row.get(8)?,
        ended_at: row.get(9)?,
        duration_secs: row.get(10)?,
        hideout_secs: row.get(11)?,
        deaths: row.get::<_, i64>(12)?.max(0) as u32,
        net_currency_exalt: row.get(13)?,
        net_currency_divine: row.get(14)?,
        stash_start_snapshot_id: row.get(15)?,
        stash_end_snapshot_id: row.get(16)?,
    })
}

fn map_leveling_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LevelingEventRecord> {
    Ok(LevelingEventRecord {
        id: row.get(0)?,
        league: row.get(1)?,
        character_name: row.get(2)?,
        class_name: row.get(3)?,
        level: row.get::<_, i64>(4)?.max(0) as u32,
        zone_name: row.get(5)?,
        elapsed_secs: row.get(6)?,
        recorded_at: row.get(7)?,
    })
}

fn map_whisper_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TradeWhisperRecord> {
    Ok(TradeWhisperRecord {
        id: row.get(0)?,
        direction: row.get(1)?,
        player_name: row.get(2)?,
        guild: row.get(3)?,
        item_name: row.get(4)?,
        price_amount: row.get(5)?,
        price_currency: row.get(6)?,
        league: row.get(7)?,
        stash_tab: row.get(8)?,
        stash_x: row.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u32),
        stash_y: row.get::<_, Option<i64>>(10)?.map(|v| v.max(0) as u32),
        raw_message: row.get(11)?,
        status: row.get(12)?,
        in_hideout: row.get::<_, i64>(13)? != 0,
        received_at: row.get(14)?,
    })
}

impl Database {
    // -----------------------------------------------------------------------
    // Mapping Sessions
    // -----------------------------------------------------------------------

    pub fn get_active_mapping_session(
        &self,
        league: &str,
    ) -> AppResult<Option<MappingSessionRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, league, character_name, started_at, ended_at, active,
                    start_stash_snapshot_id, latest_stash_snapshot_id, notes,
                    active_elapsed_secs, last_active_at
             FROM mapping_sessions
             WHERE league = ?1 AND active = 1
             ORDER BY started_at DESC, id DESC
             LIMIT 1",
        )?;
        Ok(stmt.query_row(params![league], map_session_row).optional()?)
    }

    pub fn get_mapping_session_by_id(
        &self,
        session_id: i64,
    ) -> AppResult<Option<MappingSessionRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, league, character_name, started_at, ended_at, active,
                    start_stash_snapshot_id, latest_stash_snapshot_id, notes,
                    active_elapsed_secs, last_active_at
             FROM mapping_sessions
             WHERE id = ?1",
        )?;
        Ok(stmt
            .query_row(params![session_id], map_session_row)
            .optional()?)
    }

    pub fn create_mapping_session(
        &self,
        league: &str,
        character_name: &str,
        started_at: i64,
        start_stash_snapshot_id: Option<i64>,
        notes: &str,
    ) -> AppResult<MappingSessionRecord> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE mapping_sessions
             SET active = 0, ended_at = COALESCE(ended_at, ?2)
             WHERE league = ?1 AND active = 1",
            params![league, started_at],
        )?;
        tx.execute(
            "INSERT INTO mapping_sessions (
                league, character_name, started_at, ended_at, active,
                start_stash_snapshot_id, latest_stash_snapshot_id, notes,
                active_elapsed_secs, last_active_at
             )
             VALUES (?1, ?2, ?3, NULL, 1, ?4, ?4, ?5, 0, ?3)",
            params![
                league,
                character_name.trim(),
                started_at,
                start_stash_snapshot_id,
                notes.trim(),
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        drop(conn);
        self.get_mapping_session_by_id(id)?
            .ok_or_else(|| AppError::Database(rusqlite::Error::QueryReturnedNoRows))
    }

    pub fn get_or_create_active_mapping_session(
        &self,
        league: &str,
        character_name: &str,
        started_at: i64,
        start_stash_snapshot_id: Option<i64>,
    ) -> AppResult<MappingSessionRecord> {
        if let Some(existing) = self.get_active_mapping_session(league)? {
            return Ok(existing);
        }
        self.create_mapping_session(
            league,
            character_name,
            started_at,
            start_stash_snapshot_id,
            "",
        )
    }

    pub fn list_mapping_sessions(
        &self,
        league: &str,
        limit: usize,
    ) -> AppResult<Vec<MappingSessionRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, league, character_name, started_at, ended_at, active,
                    start_stash_snapshot_id, latest_stash_snapshot_id, notes,
                    active_elapsed_secs, last_active_at
             FROM mapping_sessions
             WHERE league = ?1
             ORDER BY active DESC, started_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![league, limit.max(1) as i64], map_session_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn end_mapping_session(&self, session_id: i64, ended_at: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE mapping_sessions
             SET active = 0, ended_at = COALESCE(ended_at, ?2)
             WHERE id = ?1",
            params![session_id, ended_at],
        )?;
        Ok(())
    }

    pub fn update_mapping_session_snapshots(
        &self,
        session_id: i64,
        start_snapshot_id: Option<i64>,
        latest_snapshot_id: Option<i64>,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE mapping_sessions
             SET start_stash_snapshot_id = COALESCE(start_stash_snapshot_id, ?2),
                 latest_stash_snapshot_id = COALESCE(?3, latest_stash_snapshot_id)
             WHERE id = ?1",
            params![session_id, start_snapshot_id, latest_snapshot_id],
        )?;
        Ok(())
    }

    pub fn update_mapping_session_character(
        &self,
        session_id: i64,
        character_name: &str,
    ) -> AppResult<()> {
        let trimmed = character_name.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE mapping_sessions
             SET character_name = ?2
             WHERE id = ?1 AND (character_name = '' OR character_name != ?2)",
            params![session_id, trimmed],
        )?;
        Ok(())
    }

    pub fn update_mapping_session_started_at(
        &self,
        session_id: i64,
        started_at: i64,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE mapping_sessions
             SET started_at = MIN(started_at, ?2)
             WHERE id = ?1",
            params![session_id, started_at],
        )?;
        Ok(())
    }

    pub fn clear_runs_for_session(&self, session_id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM map_runs WHERE session_id = ?1", params![session_id])?;
        Ok(())
    }

    pub fn add_mapping_session_active_secs(
        &self,
        session_id: i64,
        delta_secs: i64,
        now_ts: i64,
    ) -> AppResult<i64> {
        let clamped = delta_secs.max(0);
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE mapping_sessions
             SET active_elapsed_secs = MAX(active_elapsed_secs, 0) + ?2,
                 last_active_at = ?3
             WHERE id = ?1",
            params![session_id, clamped, now_ts],
        )?;
        let total: i64 = conn
            .query_row(
                "SELECT active_elapsed_secs FROM mapping_sessions WHERE id = ?1",
                params![session_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        Ok(total.max(0))
    }

    pub fn ensure_mapping_session_active_floor(
        &self,
        session_id: i64,
        floor_secs: i64,
        last_active_at: i64,
    ) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE mapping_sessions
             SET active_elapsed_secs = MAX(active_elapsed_secs, ?2),
                 last_active_at = MAX(COALESCE(last_active_at, 0), ?3)
             WHERE id = ?1",
            params![session_id, floor_secs.max(0), last_active_at],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Map Runs (Endgame Maps, Pinnacles & Campaign Splits)
    // -----------------------------------------------------------------------

    pub fn insert_map_run(&self, input: &NewMapRun) -> AppResult<MapRunRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO map_runs (
                session_id, league, character_name, map_name, area_code, area_level,
                zone_kind, started_at, ended_at, duration_secs, hideout_secs, deaths,
                net_currency_exalt, net_currency_divine,
                stash_start_snapshot_id, stash_end_snapshot_id
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                input.session_id,
                input.league,
                input.character_name,
                input.map_name,
                input.area_code,
                i64::from(input.area_level),
                input.zone_kind,
                input.started_at,
                input.ended_at,
                input.duration_secs.max(0),
                input.hideout_secs.max(0),
                i64::from(input.deaths),
                input.net_currency_exalt,
                input.net_currency_divine,
                input.stash_start_snapshot_id,
                input.stash_end_snapshot_id,
            ],
        )?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_map_run_by_id(id)?
            .ok_or_else(|| AppError::Database(rusqlite::Error::QueryReturnedNoRows))
    }

    pub fn get_map_run_by_id(&self, run_id: i64) -> AppResult<Option<MapRunRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, league, character_name, map_name, area_code, area_level,
                    zone_kind, started_at, ended_at, duration_secs, hideout_secs, deaths,
                    net_currency_exalt, net_currency_divine,
                    stash_start_snapshot_id, stash_end_snapshot_id
             FROM map_runs
             WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![run_id], map_run_row).optional()?)
    }

    pub fn update_map_run(&self, run_id: i64, patch: &MapRunUpdate) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE map_runs
             SET ended_at = ?2,
                 duration_secs = ?3,
                 hideout_secs = ?4,
                 deaths = ?5,
                 net_currency_exalt = COALESCE(?6, net_currency_exalt),
                 net_currency_divine = COALESCE(?7, net_currency_divine),
                 stash_end_snapshot_id = COALESCE(?8, stash_end_snapshot_id)
             WHERE id = ?1",
            params![
                run_id,
                patch.ended_at,
                patch.duration_secs.max(0),
                patch.hideout_secs.max(0),
                i64::from(patch.deaths),
                patch.net_currency_exalt,
                patch.net_currency_divine,
                patch.stash_end_snapshot_id,
            ],
        )?;
        Ok(())
    }

    pub fn delete_map_run(&self, run_id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM map_runs WHERE id = ?1", params![run_id])?;
        Ok(())
    }

    pub fn update_map_run_name(&self, run_id: i64, map_name: &str) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE map_runs SET map_name = ?2 WHERE id = ?1",
            params![run_id, map_name],
        )?;
        Ok(())
    }

    pub fn find_duplicate_map_run(
        &self,
        league: &str,
        map_name: &str,
        started_at: i64,
    ) -> AppResult<Option<i64>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id FROM map_runs
             WHERE league = ?1 AND map_name = ?2 AND started_at = ?3
             LIMIT 1",
        )?;
        Ok(stmt
            .query_row(params![league, map_name, started_at], |row| row.get(0))
            .optional()?)
    }

    pub fn find_duplicate_map_run_by_code_or_name(
        &self,
        league: &str,
        area_code: &str,
        map_name: &str,
        started_at: i64,
    ) -> AppResult<Option<i64>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if !area_code.trim().is_empty() {
            let mut stmt = conn.prepare(
                "SELECT id FROM map_runs
                 WHERE league = ?1 AND area_code = ?2 AND started_at = ?3
                 LIMIT 1",
            )?;
            if let Some(id) = stmt
                .query_row(params![league, area_code, started_at], |row| row.get(0))
                .optional()?
            {
                return Ok(Some(id));
            }
        }
        let mut stmt = conn.prepare(
            "SELECT id FROM map_runs
             WHERE league = ?1 AND map_name = ?2 AND started_at = ?3
             LIMIT 1",
        )?;
        Ok(stmt
            .query_row(params![league, map_name, started_at], |row| row.get(0))
            .optional()?)
    }

    pub fn list_map_runs_for_session(
        &self,
        session_id: i64,
        limit: usize,
    ) -> AppResult<Vec<MapRunRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, league, character_name, map_name, area_code, area_level,
                    zone_kind, started_at, ended_at, duration_secs, hideout_secs, deaths,
                    net_currency_exalt, net_currency_divine,
                    stash_start_snapshot_id, stash_end_snapshot_id
             FROM map_runs
             WHERE session_id = ?1
             ORDER BY started_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![session_id, limit.max(1) as i64], map_run_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // -----------------------------------------------------------------------
    // Leveling Events
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_leveling_event(
        &self,
        league: &str,
        character_name: &str,
        class_name: &str,
        level: u32,
        zone_name: &str,
        elapsed_secs: i64,
        recorded_at: i64,
    ) -> AppResult<LevelingEventRecord> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO leveling_events (
                league, character_name, class_name, level, zone_name, elapsed_secs, recorded_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(league, character_name, level) DO UPDATE SET
                class_name = CASE WHEN excluded.class_name != '' THEN excluded.class_name ELSE leveling_events.class_name END,
                zone_name = CASE WHEN excluded.zone_name != '' THEN excluded.zone_name ELSE leveling_events.zone_name END,
                elapsed_secs = CASE WHEN excluded.elapsed_secs > 0 THEN excluded.elapsed_secs ELSE leveling_events.elapsed_secs END,
                recorded_at = MIN(leveling_events.recorded_at, excluded.recorded_at)",
            params![
                league,
                character_name.trim(),
                class_name.trim(),
                i64::from(level),
                zone_name.trim(),
                elapsed_secs.max(0),
                recorded_at,
            ],
        )?;
        let mut stmt = conn.prepare(
            "SELECT id, league, character_name, class_name, level, zone_name, elapsed_secs, recorded_at
             FROM leveling_events
             WHERE league = ?1 AND character_name = ?2 AND level = ?3",
        )?;
        Ok(stmt.query_row(
            params![league, character_name.trim(), i64::from(level)],
            map_leveling_row,
        )?)
    }

    pub fn list_leveling_events(
        &self,
        league: &str,
        character_name: Option<&str>,
    ) -> AppResult<Vec<LevelingEventRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut out = Vec::new();
        if let Some(ch) = character_name.filter(|s| !s.trim().is_empty()) {
            let mut stmt = conn.prepare(
                "SELECT id, league, character_name, class_name, level, zone_name, elapsed_secs, recorded_at
                 FROM leveling_events
                 WHERE league = ?1 AND character_name = ?2
                 ORDER BY level ASC, recorded_at ASC",
            )?;
            let rows = stmt.query_map(params![league, ch.trim()], map_leveling_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, league, character_name, class_name, level, zone_name, elapsed_secs, recorded_at
                 FROM leveling_events
                 WHERE league = ?1
                 ORDER BY recorded_at DESC, level DESC
                 LIMIT 200",
            )?;
            let rows = stmt.query_map(params![league], map_leveling_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn get_latest_detected_character(
        &self,
        league: &str,
    ) -> AppResult<Option<DetectedCharacterProfile>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let from_leveling: Option<DetectedCharacterProfile> = conn
            .query_row(
                "SELECT character_name, class_name, level, zone_name, recorded_at
                 FROM leveling_events
                 WHERE league = ?1
                 ORDER BY recorded_at DESC, level DESC
                 LIMIT 1",
                params![league],
                |row| {
                    let cls: String = row.get(1)?;
                    let zn: String = row.get(3)?;
                    Ok(DetectedCharacterProfile {
                        character_name: row.get(0)?,
                        class_name: if cls.is_empty() { None } else { Some(cls) },
                        level: Some(row.get::<_, i64>(2)?.max(0) as u32),
                        last_zone_name: if zn.is_empty() { None } else { Some(zn) },
                        updated_at: row.get(4)?,
                    })
                },
            )
            .optional()?;

        if from_leveling.is_some() {
            return Ok(from_leveling);
        }

        let from_session: Option<DetectedCharacterProfile> = conn
            .query_row(
                "SELECT character_name, started_at
                 FROM mapping_sessions
                 WHERE league = ?1 AND character_name != ''
                 ORDER BY started_at DESC, id DESC
                 LIMIT 1",
                params![league],
                |row| {
                    Ok(DetectedCharacterProfile {
                        character_name: row.get(0)?,
                        class_name: None,
                        level: None,
                        last_zone_name: None,
                        updated_at: row.get(1)?,
                    })
                },
            )
            .optional()?;

        Ok(from_session)
    }

    // -----------------------------------------------------------------------
    // Campaign Progress
    // -----------------------------------------------------------------------

    pub fn list_campaign_progress(&self, route_id: &str) -> AppResult<HashMap<String, bool>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT step_id, completed
             FROM campaign_progress
             WHERE route_id = ?1 AND completed = 1",
        )?;
        let rows = stmt.query_map(params![route_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (step_id, done) = row?;
            if done {
                map.insert(step_id, true);
            }
        }
        Ok(map)
    }

    pub fn set_campaign_step_completed(
        &self,
        route_id: &str,
        step_id: &str,
        completed: bool,
    ) -> AppResult<bool> {
        let now = unix_timestamp();
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO campaign_progress (route_id, step_id, completed, completed_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(route_id, step_id) DO UPDATE SET
               completed = excluded.completed,
               completed_at = excluded.completed_at",
            params![
                route_id,
                step_id,
                i64::from(completed),
                if completed { Some(now) } else { None },
            ],
        )?;
        Ok(completed)
    }

    pub fn reset_campaign_progress(&self, route_id: &str) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "DELETE FROM campaign_progress WHERE route_id = ?1",
            params![route_id],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Trade Whisper Log (Capped cleanly at 500 rows)
    // -----------------------------------------------------------------------

    /// Inserts a trade whisper if an identical `(direction, player_name, raw_message, received_at)`
    /// row does not already exist. Returns `(record, inserted_new)`.
    pub fn insert_trade_whisper(
        &self,
        input: &NewTradeWhisper,
    ) -> AppResult<(TradeWhisperRecord, bool)> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let existing: Option<TradeWhisperRecord> = conn
            .query_row(
                "SELECT id, direction, player_name, guild, item_name, price_amount, price_currency,
                        league, stash_tab, stash_x, stash_y, raw_message, status, in_hideout, received_at
                 FROM trade_whisper_log
                 WHERE direction = ?1 AND player_name = ?2 AND raw_message = ?3 AND received_at = ?4
                 LIMIT 1",
                params![
                    input.direction,
                    input.player_name,
                    input.raw_message,
                    input.received_at,
                ],
                map_whisper_row,
            )
            .optional()?;

        if let Some(rec) = existing {
            return Ok((rec, false));
        }

        let status = match input.status.as_str() {
            "done" | "dismissed" => input.status.as_str(),
            _ => "active",
        };
        let direction = if input.direction == "outgoing" {
            "outgoing"
        } else {
            "incoming"
        };

        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO trade_whisper_log (
                direction, player_name, guild, item_name, price_amount, price_currency,
                league, stash_tab, stash_x, stash_y, raw_message, status, in_hideout, received_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                direction,
                input.player_name.trim(),
                input.guild.trim(),
                input.item_name.trim(),
                input.price_amount,
                input.price_currency.trim(),
                input.league.trim(),
                input.stash_tab.trim(),
                input.stash_x.map(i64::from),
                input.stash_y.map(i64::from),
                input.raw_message,
                status,
                i64::from(input.in_hideout),
                input.received_at,
            ],
        )?;
        let id = tx.last_insert_rowid();

        // Enforce 500-row retention cap cleanly
        tx.execute(
            "DELETE FROM trade_whisper_log
             WHERE id NOT IN (
                 SELECT id FROM trade_whisper_log
                 ORDER BY received_at DESC, id DESC
                 LIMIT ?1
             )",
            params![MAX_TRADE_WHISPER_LOG_ROWS],
        )?;
        tx.commit()?;
        drop(conn);

        let rec = self
            .get_trade_whisper_by_id(id)?
            .ok_or_else(|| AppError::Database(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((rec, true))
    }

    pub fn get_trade_whisper_by_id(&self, id: i64) -> AppResult<Option<TradeWhisperRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, direction, player_name, guild, item_name, price_amount, price_currency,
                    league, stash_tab, stash_x, stash_y, raw_message, status, in_hideout, received_at
             FROM trade_whisper_log
             WHERE id = ?1",
        )?;
        Ok(stmt.query_row(params![id], map_whisper_row).optional()?)
    }

    pub fn list_trade_whispers(
        &self,
        filter: &TradeWhisperFilter,
    ) -> AppResult<Vec<TradeWhisperRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let limit = filter.limit.unwrap_or(200).clamp(1, 500) as i64;
        let dir_filter = filter
            .direction
            .as_deref()
            .filter(|d| *d == "incoming" || *d == "outgoing");
        let status_filter = filter
            .status
            .as_deref()
            .filter(|s| *s == "active" || *s == "done" || *s == "dismissed");
        let search_like = filter
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_ascii_lowercase()));

        let mut stmt = conn.prepare(
            "SELECT id, direction, player_name, guild, item_name, price_amount, price_currency,
                    league, stash_tab, stash_x, stash_y, raw_message, status, in_hideout, received_at
             FROM trade_whisper_log
             WHERE (?1 IS NULL OR direction = ?1)
               AND (?2 IS NULL OR status = ?2)
               AND (?3 IS NULL OR
                    LOWER(player_name) LIKE ?3 OR
                    LOWER(item_name) LIKE ?3 OR
                    LOWER(stash_tab) LIKE ?3 OR
                    LOWER(raw_message) LIKE ?3)
             ORDER BY received_at DESC, id DESC
             LIMIT ?4",
        )?;

        let rows = stmt.query_map(
            params![dir_filter, status_filter, search_like, limit],
            map_whisper_row,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn set_trade_whisper_status(&self, id: i64, status: &str) -> AppResult<()> {
        let normalized = match status.trim().to_ascii_lowercase().as_str() {
            "active" => "active",
            "done" => "done",
            "dismissed" => "dismissed",
            other => {
                return Err(AppError::InvalidInput(format!(
                    "Invalid whisper status '{other}' (expected active|done|dismissed)"
                )));
            }
        };
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE trade_whisper_log SET status = ?2 WHERE id = ?1",
            params![id, normalized],
        )?;
        Ok(())
    }

    pub fn update_active_whispers_hideout_presence(
        &self,
        player_name: &str,
        in_hideout: bool,
    ) -> AppResult<usize> {
        let target_lower = player_name.trim().to_lowercase();
        if target_lower.is_empty() {
            return Ok(0);
        }
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        // Unicode-aware counterparty identity match (SQLite LOWER() is ASCII-only)
        let matching_ids: Vec<i64> = {
            let mut stmt = conn.prepare(
                "SELECT id, player_name FROM trade_whisper_log WHERE status = 'active'",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut ids = Vec::new();
            for row in rows {
                let (id, existing) = row?;
                if existing.trim().to_lowercase() == target_lower {
                    ids.push(id);
                }
            }
            ids
        };
        let mut changed = 0usize;
        for id in matching_ids {
            changed += conn.execute(
                "UPDATE trade_whisper_log SET in_hideout = ?2 WHERE id = ?1",
                params![id, i64::from(in_hideout)],
            )?;
        }
        Ok(changed)
    }

    pub fn clear_trade_whispers(&self, status: Option<&str>) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if let Some(st) = status.filter(|s| *s == "active" || *s == "done" || *s == "dismissed") {
            conn.execute(
                "DELETE FROM trade_whisper_log WHERE status = ?1",
                params![st],
            )?;
        } else {
            conn.execute("DELETE FROM trade_whisper_log", [])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_v7_sessions_runs_leveling_campaign_and_whisper_cap() {
        let db = Database::open_in_memory().expect("open in-memory db");

        // 1. Mapping sessions & map runs
        let sess = db
            .create_mapping_session("Forbidden Rites", "xDeadGEM", 1_760_000_000, None, "Test")
            .expect("create session");
        assert!(sess.active);

        let run = db
            .insert_map_run(&NewMapRun {
                session_id: sess.id,
                league: "Forbidden Rites".to_string(),
                character_name: "xDeadGEM".to_string(),
                map_name: "Exhumed Ruins".to_string(),
                area_code: "MapExhumedRuins".to_string(),
                area_level: 81,
                zone_kind: "map".to_string(),
                started_at: 1_760_000_010,
                ended_at: Some(1_760_000_310),
                duration_secs: 270,
                hideout_secs: 30,
                deaths: 1,
                net_currency_exalt: Some(42.5),
                net_currency_divine: Some(0.11),
                stash_start_snapshot_id: None,
                stash_end_snapshot_id: None,
            })
            .expect("insert map run");
        assert_eq!(run.area_level, 81);
        assert_eq!(run.deaths, 1);

        let runs = db
            .list_map_runs_for_session(sess.id, 50)
            .expect("list runs");
        assert_eq!(runs.len(), 1);

        // 2. Leveling dedup on (league, character_name, level)
        db.upsert_leveling_event(
            "Forbidden Rites",
            "xDeadGEM",
            "Gemling Legionnaire",
            97,
            "Exhumed Ruins",
            12_000,
            1_760_000_100,
        )
        .expect("insert lv 97");
        db.upsert_leveling_event(
            "Forbidden Rites",
            "xDeadGEM",
            "Gemling Legionnaire",
            97,
            "Exhumed Ruins",
            12_000,
            1_760_000_200,
        )
        .expect("dedup lv 97");
        let lvls = db
            .list_leveling_events("Forbidden Rites", Some("xDeadGEM"))
            .expect("list levels");
        assert_eq!(lvls.len(), 1);
        assert_eq!(lvls[0].recorded_at, 1_760_000_100);

        // 3. Campaign progress upsert & reset
        db.set_campaign_step_completed("builtin:recommended", "a1-cf-1", true)
            .expect("mark done");
        let progress = db
            .list_campaign_progress("builtin:recommended")
            .expect("list campaign progress");
        assert_eq!(progress.get("a1-cf-1"), Some(&true));
        db.reset_campaign_progress("builtin:recommended")
            .expect("reset");
        assert!(db
            .list_campaign_progress("builtin:recommended")
            .expect("empty progress")
            .is_empty());

        // 4. Trade whisper log dedup, presence update, and 500-row retention cap
        for i in 0..512 {
            db.insert_trade_whisper(&NewTradeWhisper {
                direction: "incoming".to_string(),
                player_name: format!("Buyer{i}"),
                guild: String::new(),
                item_name: format!("Item {i}"),
                price_amount: Some(5.0),
                price_currency: "divine".to_string(),
                league: "Forbidden Rites".to_string(),
                stash_tab: "Sell".to_string(),
                stash_x: Some(1),
                stash_y: Some(2),
                raw_message: format!("Hi, I would like to buy your Item {i}"),
                status: "active".to_string(),
                in_hideout: false,
                received_at: 1_760_000_000 + i,
            })
            .expect("insert whisper");
        }
        let all_whispers = db
            .list_trade_whispers(&TradeWhisperFilter {
                limit: Some(500),
                ..Default::default()
            })
            .expect("list whispers");
        assert_eq!(all_whispers.len(), 500);
        assert_eq!(all_whispers[0].player_name, "Buyer511");

        // Duplicate identical whisper must NOT insert a second row
        let (_, is_new) = db
            .insert_trade_whisper(&NewTradeWhisper {
                direction: "incoming".to_string(),
                player_name: "Buyer511".to_string(),
                guild: String::new(),
                item_name: "Item 511".to_string(),
                price_amount: Some(5.0),
                price_currency: "divine".to_string(),
                league: "Forbidden Rites".to_string(),
                stash_tab: "Sell".to_string(),
                stash_x: Some(1),
                stash_y: Some(2),
                raw_message: "Hi, I would like to buy your Item 511".to_string(),
                status: "active".to_string(),
                in_hideout: false,
                received_at: 1_760_000_511,
            })
            .expect("dedup whisper");
        assert!(!is_new);

        // Hideout presence update
        let changed = db
            .update_active_whispers_hideout_presence("buyer511", true)
            .expect("presence update");
        assert_eq!(changed, 1);
        let refreshed = db
            .get_trade_whisper_by_id(all_whispers[0].id)
            .expect("get whisper")
            .expect("exists");
        assert!(refreshed.in_hideout);
    }
}
