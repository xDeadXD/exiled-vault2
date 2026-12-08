use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

/// Maximum number of retained live-search alerts in SQLite.
pub const MAX_LIVE_SEARCH_ALERTS_ROWS: i64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedQueryFolderRecord {
    pub id: i64,
    pub name: String,
    pub sort_order: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedQueryRecord {
    pub id: i64,
    pub folder_id: Option<i64>,
    pub name: String,
    pub league: String,
    pub description: String,
    pub query_json: String,
    pub auto_relax_pct: f64,
    pub live_enabled: bool,
    pub sound_enabled: bool,
    pub poll_fallback_enabled: bool,
    pub last_run_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveQueryInput {
    pub id: Option<i64>,
    pub folder_id: Option<i64>,
    pub name: String,
    pub league: String,
    #[serde(default)]
    pub description: String,
    pub query_json: String,
    #[serde(default = "default_auto_relax_pct")]
    pub auto_relax_pct: f64,
    #[serde(default)]
    pub live_enabled: bool,
    #[serde(default = "default_sound_enabled")]
    pub sound_enabled: bool,
    #[serde(default)]
    pub poll_fallback_enabled: bool,
}

fn default_auto_relax_pct() -> f64 {
    10.0
}

fn default_sound_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveSearchAlertRecord {
    pub id: i64,
    pub query_id: Option<i64>,
    pub query_name: String,
    pub league: String,
    pub item_id: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub icon_url: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub value_exalt: Option<f64>,
    pub value_divine: Option<f64>,
    pub account_name: String,
    pub whisper: Option<String>,
    pub is_securable: bool,
    pub weighted_score: Option<f64>,
    pub item_json: String,
    pub seen: bool,
    pub received_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewLiveSearchAlert {
    pub query_id: Option<i64>,
    pub query_name: String,
    pub league: String,
    pub item_id: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub icon_url: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub value_exalt: Option<f64>,
    pub value_divine: Option<f64>,
    pub account_name: String,
    pub whisper: Option<String>,
    pub is_securable: bool,
    pub weighted_score: Option<f64>,
    pub item_json: String,
    pub received_at: Option<i64>,
}

fn map_saved_query_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedQueryRecord> {
    Ok(SavedQueryRecord {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        name: row.get(2)?,
        league: row.get(3)?,
        description: row.get(4)?,
        query_json: row.get(5)?,
        auto_relax_pct: row.get(6)?,
        live_enabled: row.get::<_, i64>(7)? != 0,
        sound_enabled: row.get::<_, i64>(8)? != 0,
        poll_fallback_enabled: row.get::<_, i64>(9)? != 0,
        last_run_at: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn map_live_alert_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LiveSearchAlertRecord> {
    Ok(LiveSearchAlertRecord {
        id: row.get(0)?,
        query_id: row.get(1)?,
        query_name: row.get(2)?,
        league: row.get(3)?,
        item_id: row.get(4)?,
        item_name: row.get(5)?,
        base_type: row.get(6)?,
        rarity: row.get(7)?,
        icon_url: row.get(8)?,
        price_amount: row.get(9)?,
        price_currency: row.get(10)?,
        value_exalt: row.get(11)?,
        value_divine: row.get(12)?,
        account_name: row.get(13)?,
        whisper: row.get(14)?,
        is_securable: row.get::<_, i64>(15)? != 0,
        weighted_score: row.get(16)?,
        item_json: row.get(17)?,
        seen: row.get::<_, i64>(18)? != 0,
        received_at: row.get(19)?,
    })
}

impl Database {
    // -----------------------------------------------------------------------
    // Saved Query Folders
    // -----------------------------------------------------------------------

    pub fn list_saved_query_folders(&self) -> AppResult<Vec<SavedQueryFolderRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, name, sort_order, created_at
             FROM saved_query_folders
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(SavedQueryFolderRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                sort_order: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn create_saved_query_folder(&self, name: &str) -> AppResult<SavedQueryFolderRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "Folder name cannot be empty.".to_string(),
            ));
        }
        let now = unix_timestamp();
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let next_order: i64 = conn.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM saved_query_folders",
            [],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO saved_query_folders (name, sort_order, created_at)
             VALUES (?1, ?2, ?3)",
            params![trimmed, next_order, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(SavedQueryFolderRecord {
            id,
            name: trimmed.to_string(),
            sort_order: next_order,
            created_at: now,
        })
    }

    pub fn rename_saved_query_folder(
        &self,
        folder_id: i64,
        new_name: &str,
    ) -> AppResult<SavedQueryFolderRecord> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "Folder name cannot be empty.".to_string(),
            ));
        }
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let updated = conn.execute(
            "UPDATE saved_query_folders SET name = ?1 WHERE id = ?2",
            params![trimmed, folder_id],
        )?;
        if updated == 0 {
            return Err(AppError::InvalidInput(format!(
                "Query folder #{folder_id} not found."
            )));
        }
        let rec = conn.query_row(
            "SELECT id, name, sort_order, created_at FROM saved_query_folders WHERE id = ?1",
            params![folder_id],
            |row| {
                Ok(SavedQueryFolderRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    sort_order: row.get(2)?,
                    created_at: row.get(3)?,
                })
            },
        )?;
        Ok(rec)
    }

    pub fn delete_saved_query_folder(&self, folder_id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "DELETE FROM saved_query_folders WHERE id = ?1",
            params![folder_id],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Saved Queries
    // -----------------------------------------------------------------------

    pub fn list_saved_queries(&self, league: Option<&str>) -> AppResult<Vec<SavedQueryRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let league_clean = league.map(str::trim).filter(|s| !s.is_empty());

        let mut sql = String::from(
            "SELECT id, folder_id, name, league, description, query_json, auto_relax_pct,
                    live_enabled, sound_enabled, poll_fallback_enabled, last_run_at,
                    created_at, updated_at
             FROM saved_queries",
        );
        let mut dyn_params: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(lg) = league_clean {
            sql.push_str(" WHERE league = ?");
            dyn_params.push(rusqlite::types::Value::Text(lg.to_string()));
        }
        sql.push_str(" ORDER BY updated_at DESC, id DESC");

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(dyn_params), map_saved_query_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_saved_query(&self, id: i64) -> AppResult<Option<SavedQueryRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let rec = conn
            .query_row(
                "SELECT id, folder_id, name, league, description, query_json, auto_relax_pct,
                        live_enabled, sound_enabled, poll_fallback_enabled, last_run_at,
                        created_at, updated_at
                 FROM saved_queries
                 WHERE id = ?1",
                params![id],
                map_saved_query_row,
            )
            .optional()?;
        Ok(rec)
    }

    pub fn save_query(&self, input: &SaveQueryInput) -> AppResult<SavedQueryRecord> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "Query name cannot be empty.".to_string(),
            ));
        }
        let league = input.league.trim();
        if league.is_empty() {
            return Err(AppError::InvalidInput(
                "Query league cannot be empty.".to_string(),
            ));
        }
        let relax_pct = input.auto_relax_pct.clamp(1.0, 50.0);
        let now = unix_timestamp();

        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let target_id = if let Some(existing_id) = input.id {
            let changed = conn.execute(
                "UPDATE saved_queries
                 SET folder_id = ?1,
                     name = ?2,
                     league = ?3,
                     description = ?4,
                     query_json = ?5,
                     auto_relax_pct = ?6,
                     live_enabled = ?7,
                     sound_enabled = ?8,
                     poll_fallback_enabled = ?9,
                     updated_at = ?10
                 WHERE id = ?11",
                params![
                    input.folder_id,
                    name,
                    league,
                    input.description.trim(),
                    input.query_json,
                    relax_pct,
                    i64::from(input.live_enabled),
                    i64::from(input.sound_enabled),
                    i64::from(input.poll_fallback_enabled),
                    now,
                    existing_id,
                ],
            )?;
            if changed == 0 {
                return Err(AppError::InvalidInput(format!(
                    "Saved query #{existing_id} not found."
                )));
            }
            existing_id
        } else {
            conn.execute(
                "INSERT INTO saved_queries (
                    folder_id, name, league, description, query_json, auto_relax_pct,
                    live_enabled, sound_enabled, poll_fallback_enabled, last_run_at,
                    created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?10)",
                params![
                    input.folder_id,
                    name,
                    league,
                    input.description.trim(),
                    input.query_json,
                    relax_pct,
                    i64::from(input.live_enabled),
                    i64::from(input.sound_enabled),
                    i64::from(input.poll_fallback_enabled),
                    now,
                ],
            )?;
            conn.last_insert_rowid()
        };

        let rec = conn.query_row(
            "SELECT id, folder_id, name, league, description, query_json, auto_relax_pct,
                    live_enabled, sound_enabled, poll_fallback_enabled, last_run_at,
                    created_at, updated_at
             FROM saved_queries
             WHERE id = ?1",
            params![target_id],
            map_saved_query_row,
        )?;
        Ok(rec)
    }

    pub fn duplicate_saved_query(&self, id: i64) -> AppResult<SavedQueryRecord> {
        let orig = self.get_saved_query(id)?.ok_or_else(|| {
            AppError::InvalidInput(format!("Saved query #{id} not found."))
        })?;
        self.save_query(&SaveQueryInput {
            id: None,
            folder_id: orig.folder_id,
            name: format!("{} (Copy)", orig.name),
            league: orig.league,
            description: orig.description,
            query_json: orig.query_json,
            auto_relax_pct: orig.auto_relax_pct,
            live_enabled: false,
            sound_enabled: orig.sound_enabled,
            poll_fallback_enabled: orig.poll_fallback_enabled,
        })
    }

    pub fn delete_saved_query(&self, id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM saved_queries WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn update_saved_query_live_flags(
        &self,
        id: i64,
        live_enabled: Option<bool>,
        sound_enabled: Option<bool>,
        poll_fallback_enabled: Option<bool>,
    ) -> AppResult<SavedQueryRecord> {
        let existing = self.get_saved_query(id)?.ok_or_else(|| {
            AppError::InvalidInput(format!("Saved query #{id} not found."))
        })?;
        let next_live = live_enabled.unwrap_or(existing.live_enabled);
        let next_sound = sound_enabled.unwrap_or(existing.sound_enabled);
        let next_poll = poll_fallback_enabled.unwrap_or(existing.poll_fallback_enabled);
        let now = unix_timestamp();

        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE saved_queries
             SET live_enabled = ?1,
                 sound_enabled = ?2,
                 poll_fallback_enabled = ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![
                i64::from(next_live),
                i64::from(next_sound),
                i64::from(next_poll),
                now,
                id
            ],
        )?;
        let rec = conn.query_row(
            "SELECT id, folder_id, name, league, description, query_json, auto_relax_pct,
                    live_enabled, sound_enabled, poll_fallback_enabled, last_run_at,
                    created_at, updated_at
             FROM saved_queries
             WHERE id = ?1",
            params![id],
            map_saved_query_row,
        )?;
        Ok(rec)
    }

    pub fn touch_saved_query_last_run(&self, id: i64) -> AppResult<()> {
        let now = unix_timestamp();
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "UPDATE saved_queries SET last_run_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Live Search Alerts (deduplicated on (query_id, item_id), capped at 500)
    // -----------------------------------------------------------------------

    /// Inserts a live search alert, ignoring duplicates for the same `(query_id, item_id)`.
    /// Returns `Ok(Some(record))` if newly inserted, or `Ok(None)` if deduplicated.
    pub fn insert_live_search_alert(
        &self,
        entry: &NewLiveSearchAlert,
    ) -> AppResult<Option<LiveSearchAlertRecord>> {
        let received_at = entry.received_at.unwrap_or_else(unix_timestamp);
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;

        let inserted = tx.execute(
            "INSERT OR IGNORE INTO live_search_alerts (
                query_id, query_name, league, item_id, item_name, base_type, rarity,
                icon_url, price_amount, price_currency, value_exalt, value_divine,
                account_name, whisper, is_securable, weighted_score, item_json,
                seen, received_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16, ?17,
                0, ?18
             )",
            params![
                entry.query_id,
                entry.query_name,
                entry.league,
                entry.item_id,
                entry.item_name,
                entry.base_type,
                entry.rarity,
                entry.icon_url,
                entry.price_amount,
                entry.price_currency,
                entry.value_exalt,
                entry.value_divine,
                entry.account_name,
                entry.whisper,
                i64::from(entry.is_securable),
                entry.weighted_score,
                entry.item_json,
                received_at,
            ],
        )?;

        if inserted == 0 {
            tx.commit()?;
            return Ok(None);
        }

        let id = tx.last_insert_rowid();

        tx.execute(
            "DELETE FROM live_search_alerts
             WHERE id NOT IN (
                 SELECT id FROM live_search_alerts
                 ORDER BY received_at DESC, id DESC
                 LIMIT ?1
             )",
            params![MAX_LIVE_SEARCH_ALERTS_ROWS],
        )?;

        tx.commit()?;

        Ok(Some(LiveSearchAlertRecord {
            id,
            query_id: entry.query_id,
            query_name: entry.query_name.clone(),
            league: entry.league.clone(),
            item_id: entry.item_id.clone(),
            item_name: entry.item_name.clone(),
            base_type: entry.base_type.clone(),
            rarity: entry.rarity.clone(),
            icon_url: entry.icon_url.clone(),
            price_amount: entry.price_amount,
            price_currency: entry.price_currency.clone(),
            value_exalt: entry.value_exalt,
            value_divine: entry.value_divine,
            account_name: entry.account_name.clone(),
            whisper: entry.whisper.clone(),
            is_securable: entry.is_securable,
            weighted_score: entry.weighted_score,
            item_json: entry.item_json.clone(),
            seen: false,
            received_at,
        }))
    }

    pub fn list_live_search_alerts(
        &self,
        league: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<LiveSearchAlertRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let cap = limit.clamp(1, MAX_LIVE_SEARCH_ALERTS_ROWS as usize) as i64;
        let league_clean = league.map(str::trim).filter(|s| !s.is_empty());

        let mut sql = String::from(
            "SELECT id, query_id, query_name, league, item_id, item_name, base_type, rarity,
                    icon_url, price_amount, price_currency, value_exalt, value_divine,
                    account_name, whisper, is_securable, weighted_score, item_json,
                    seen, received_at
             FROM live_search_alerts",
        );
        let mut dyn_params: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(lg) = league_clean {
            sql.push_str(" WHERE league = ?");
            dyn_params.push(rusqlite::types::Value::Text(lg.to_string()));
        }
        sql.push_str(" ORDER BY received_at DESC, id DESC LIMIT ?");
        dyn_params.push(rusqlite::types::Value::Integer(cap));

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(dyn_params), map_live_alert_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn mark_live_alerts_seen(&self, alert_id: Option<i64>, league: Option<&str>) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if let Some(id) = alert_id {
            conn.execute(
                "UPDATE live_search_alerts SET seen = 1 WHERE id = ?1",
                params![id],
            )?;
        } else if let Some(lg) = league.map(str::trim).filter(|s| !s.is_empty()) {
            conn.execute(
                "UPDATE live_search_alerts SET seen = 1 WHERE league = ?1",
                params![lg],
            )?;
        } else {
            conn.execute("UPDATE live_search_alerts SET seen = 1", [])?;
        }
        Ok(())
    }

    pub fn delete_live_search_alert(&self, alert_id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "DELETE FROM live_search_alerts WHERE id = ?1",
            params![alert_id],
        )?;
        Ok(())
    }

    pub fn clear_live_search_alerts(&self, league: Option<&str>) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if let Some(lg) = league.map(str::trim).filter(|s| !s.is_empty()) {
            conn.execute(
                "DELETE FROM live_search_alerts WHERE league = ?1",
                params![lg],
            )?;
        } else {
            conn.execute("DELETE FROM live_search_alerts", [])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_v6_folders_queries_and_alert_dedup_cap() {
        let db = Database::open_in_memory().expect("open in-memory db");

        // Folder CRUD + ON DELETE SET NULL
        let f1 = db
            .create_saved_query_folder("Endgame Upgrades")
            .expect("create folder");
        let f1_renamed = db
            .rename_saved_query_folder(f1.id, "Bossing Gear")
            .expect("rename folder");
        assert_eq!(f1_renamed.name, "Bossing Gear");
        assert_eq!(db.list_saved_query_folders().unwrap().len(), 1);

        // Save, update, duplicate query
        let q1 = db
            .save_query(&SaveQueryInput {
                id: None,
                folder_id: Some(f1.id),
                name: "Triple Res Ring".to_string(),
                league: "Standard".to_string(),
                description: "Weighted res + life".to_string(),
                query_json: r#"{"query":{"status":{"option":"available"}},"sort":{"price":"asc"}}"#
                    .to_string(),
                auto_relax_pct: 10.0,
                live_enabled: true,
                sound_enabled: true,
                poll_fallback_enabled: false,
            })
            .expect("save query");
        assert_eq!(q1.folder_id, Some(f1.id));
        assert!(q1.live_enabled);

        let q_copy = db.duplicate_saved_query(q1.id).expect("duplicate query");
        assert_eq!(q_copy.name, "Triple Res Ring (Copy)");
        assert!(!q_copy.live_enabled);

        // Deleting folder preserves saved queries with folder_id = NULL
        db.delete_saved_query_folder(f1.id).expect("delete folder");
        let reloaded = db
            .get_saved_query(q1.id)
            .expect("get query")
            .expect("query still exists");
        assert_eq!(reloaded.folder_id, None);

        // Alert deduplication on (query_id, item_id) + 500-row retention cap
        let first = db
            .insert_live_search_alert(&NewLiveSearchAlert {
                query_id: Some(q1.id),
                query_name: q1.name.clone(),
                league: "Standard".to_string(),
                item_id: "item-dup-1".to_string(),
                item_name: "Grim Band".to_string(),
                base_type: "Amethyst Ring".to_string(),
                rarity: "Rare".to_string(),
                icon_url: String::new(),
                price_amount: 2.0,
                price_currency: "divine".to_string(),
                value_exalt: Some(400.0),
                value_divine: Some(2.0),
                account_name: "Exile#1234".to_string(),
                whisper: Some("@Exile Hi".to_string()),
                is_securable: false,
                weighted_score: Some(142.5),
                item_json: "{}".to_string(),
                received_at: Some(1_700_000_000),
            })
            .expect("insert alert 1");
        assert!(first.is_some());

        // Same (query_id, item_id) must be deduplicated cleanly
        let dup = db
            .insert_live_search_alert(&NewLiveSearchAlert {
                query_id: Some(q1.id),
                query_name: q1.name.clone(),
                league: "Standard".to_string(),
                item_id: "item-dup-1".to_string(),
                item_name: "Grim Band".to_string(),
                base_type: "Amethyst Ring".to_string(),
                rarity: "Rare".to_string(),
                icon_url: String::new(),
                price_amount: 2.0,
                price_currency: "divine".to_string(),
                value_exalt: Some(400.0),
                value_divine: Some(2.0),
                account_name: "Exile#1234".to_string(),
                whisper: None,
                is_securable: false,
                weighted_score: Some(142.5),
                item_json: "{}".to_string(),
                received_at: Some(1_700_000_005),
            })
            .expect("insert dup");
        assert!(dup.is_none());

        // Insert 505 distinct items -> cap strictly at 500 newest
        for i in 0..505i64 {
            db.insert_live_search_alert(&NewLiveSearchAlert {
                query_id: Some(q1.id),
                query_name: q1.name.clone(),
                league: "Standard".to_string(),
                item_id: format!("bulk-{i}"),
                item_name: format!("Ring #{i}"),
                base_type: "Amethyst Ring".to_string(),
                rarity: "Rare".to_string(),
                icon_url: String::new(),
                price_amount: 10.0,
                price_currency: "exalted".to_string(),
                value_exalt: Some(10.0),
                value_divine: Some(0.05),
                account_name: "Seller#0001".to_string(),
                whisper: None,
                is_securable: true,
                weighted_score: None,
                item_json: "{}".to_string(),
                received_at: Some(1_700_000_100 + i),
            })
            .expect("bulk insert");
        }

        let alerts = db
            .list_live_search_alerts(Some("Standard"), 600)
            .expect("list alerts");
        assert_eq!(alerts.len(), 500);
        assert_eq!(alerts[0].item_id, "bulk-504");
        assert!(!alerts[0].seen);

        db.mark_live_alerts_seen(None, Some("Standard"))
            .expect("mark all seen");
        let after_seen = db
            .list_live_search_alerts(Some("Standard"), 5)
            .expect("list seen");
        assert!(after_seen.iter().all(|a| a.seen));

        db.clear_live_search_alerts(Some("Standard"))
            .expect("clear alerts");
        assert!(db
            .list_live_search_alerts(Some("Standard"), 50)
            .unwrap()
            .is_empty());
    }
}
