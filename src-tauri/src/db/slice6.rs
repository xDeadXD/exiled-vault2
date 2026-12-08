use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WaystoneRegexPresetRecord {
    pub id: i64,
    pub name: String,
    pub avoid_mod_ids: Vec<String>,
    pub want_mod_ids: Vec<String>,
    pub custom_include: String,
    pub custom_exclude: String,
    pub min_iir: Option<i32>,
    pub min_pack_size: Option<i32>,
    pub min_waystone_chance: Option<i32>,
    pub generated_regex: String,
    pub char_count: i32,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertWaystoneRegexPreset {
    pub id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub avoid_mod_ids: Vec<String>,
    #[serde(default)]
    pub want_mod_ids: Vec<String>,
    #[serde(default)]
    pub custom_include: String,
    #[serde(default)]
    pub custom_exclude: String,
    pub min_iir: Option<i32>,
    pub min_pack_size: Option<i32>,
    pub min_waystone_chance: Option<i32>,
    pub generated_regex: String,
    pub char_count: i32,
}

impl Database {
    pub fn list_waystone_regex_presets(&self) -> AppResult<Vec<WaystoneRegexPresetRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT id, name, avoid_mod_ids_json, want_mod_ids_json, custom_include,
                    custom_exclude, min_iir, min_pack_size, min_waystone_chance,
                    generated_regex, char_count, created_at, updated_at
             FROM waystone_regex_presets
             ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], map_waystone_preset_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn save_waystone_regex_preset(
        &self,
        input: &UpsertWaystoneRegexPreset,
    ) -> AppResult<WaystoneRegexPresetRecord> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "Preset name cannot be empty.".to_string(),
            ));
        }

        let avoid_json = serde_json::to_string(&input.avoid_mod_ids)?;
        let want_json = serde_json::to_string(&input.want_mod_ids)?;
        let custom_inc = input.custom_include.trim().to_string();
        let custom_exc = input.custom_exclude.trim().to_string();
        let now = unix_timestamp();

        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let target_id = if let Some(existing_id) = input.id {
            let updated = conn.execute(
                "UPDATE waystone_regex_presets
                 SET name = ?1,
                     avoid_mod_ids_json = ?2,
                     want_mod_ids_json = ?3,
                     custom_include = ?4,
                     custom_exclude = ?5,
                     min_iir = ?6,
                     min_pack_size = ?7,
                     min_waystone_chance = ?8,
                     generated_regex = ?9,
                     char_count = ?10,
                     updated_at = ?11
                 WHERE id = ?12",
                params![
                    name,
                    avoid_json,
                    want_json,
                    custom_inc,
                    custom_exc,
                    input.min_iir,
                    input.min_pack_size,
                    input.min_waystone_chance,
                    input.generated_regex,
                    input.char_count,
                    now,
                    existing_id,
                ],
            )?;
            if updated > 0 {
                existing_id
            } else {
                conn.execute(
                    "INSERT INTO waystone_regex_presets (
                        name, avoid_mod_ids_json, want_mod_ids_json, custom_include,
                        custom_exclude, min_iir, min_pack_size, min_waystone_chance,
                        generated_regex, char_count, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        name,
                        avoid_json,
                        want_json,
                        custom_inc,
                        custom_exc,
                        input.min_iir,
                        input.min_pack_size,
                        input.min_waystone_chance,
                        input.generated_regex,
                        input.char_count,
                        now,
                        now,
                    ],
                )?;
                conn.last_insert_rowid()
            }
        } else {
            conn.execute(
                "INSERT INTO waystone_regex_presets (
                    name, avoid_mod_ids_json, want_mod_ids_json, custom_include,
                    custom_exclude, min_iir, min_pack_size, min_waystone_chance,
                    generated_regex, char_count, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    name,
                    avoid_json,
                    want_json,
                    custom_inc,
                    custom_exc,
                    input.min_iir,
                    input.min_pack_size,
                    input.min_waystone_chance,
                    input.generated_regex,
                    input.char_count,
                    now,
                    now,
                ],
            )?;
            conn.last_insert_rowid()
        };

        let record = conn.query_row(
            "SELECT id, name, avoid_mod_ids_json, want_mod_ids_json, custom_include,
                    custom_exclude, min_iir, min_pack_size, min_waystone_chance,
                    generated_regex, char_count, created_at, updated_at
             FROM waystone_regex_presets
             WHERE id = ?1",
            params![target_id],
            map_waystone_preset_row,
        )?;
        Ok(record)
    }

    pub fn rename_waystone_regex_preset(
        &self,
        id: i64,
        new_name: &str,
    ) -> AppResult<WaystoneRegexPresetRecord> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "Preset name cannot be empty.".to_string(),
            ));
        }
        let now = unix_timestamp();
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let changed = conn.execute(
            "UPDATE waystone_regex_presets SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![trimmed, now, id],
        )?;
        if changed == 0 {
            return Err(AppError::InvalidInput(format!(
                "Waystone preset #{id} not found."
            )));
        }
        let rec = conn.query_row(
            "SELECT id, name, avoid_mod_ids_json, want_mod_ids_json, custom_include,
                    custom_exclude, min_iir, min_pack_size, min_waystone_chance,
                    generated_regex, char_count, created_at, updated_at
             FROM waystone_regex_presets
             WHERE id = ?1",
            params![id],
            map_waystone_preset_row,
        )?;
        Ok(rec)
    }

    pub fn delete_waystone_regex_preset(&self, id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "DELETE FROM waystone_regex_presets WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // OBS WebSocket v5 DPAPI-Encrypted Password Storage (NEVER plaintext!)
    // -----------------------------------------------------------------------

    pub fn has_obs_encrypted_password(&self) -> AppResult<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM obs_websocket_secret WHERE id = 1 AND LENGTH(encrypted_password_b64) > 0",
            [],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn save_obs_encrypted_password(&self, encrypted_b64: &str) -> AppResult<()> {
        let now = unix_timestamp();
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO obs_websocket_secret (id, encrypted_password_b64, updated_at)
             VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET
               encrypted_password_b64 = excluded.encrypted_password_b64,
               updated_at = excluded.updated_at",
            params![encrypted_b64, now],
        )?;
        Ok(())
    }

    pub fn load_obs_encrypted_password(&self) -> AppResult<Option<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let val: Option<String> = conn
            .query_row(
                "SELECT encrypted_password_b64 FROM obs_websocket_secret WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val.filter(|s| !s.trim().is_empty()))
    }

    pub fn clear_obs_encrypted_password(&self) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM obs_websocket_secret WHERE id = 1", [])?;
        Ok(())
    }
}

fn map_waystone_preset_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WaystoneRegexPresetRecord> {
    let avoid_json: String = row.get(2)?;
    let want_json: String = row.get(3)?;
    Ok(WaystoneRegexPresetRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        avoid_mod_ids: serde_json::from_str(&avoid_json).unwrap_or_default(),
        want_mod_ids: serde_json::from_str(&want_json).unwrap_or_default(),
        custom_include: row.get(4)?,
        custom_exclude: row.get(5)?,
        min_iir: row.get(6)?,
        min_pack_size: row.get(7)?,
        min_waystone_chance: row.get(8)?,
        generated_regex: row.get(9)?,
        char_count: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waystone_regex_presets_crud_and_obs_secret_roundtrip() {
        let db = Database::open_in_memory().expect("open in-memory db");

        let created = db
            .save_waystone_regex_preset(&UpsertWaystoneRegexPreset {
                id: None,
                name: "Safe Mapping".to_string(),
                avoid_mod_ids: vec![
                    "ele_pen".to_string(),
                    "minus_max_res".to_string(),
                    "less_recovery".to_string(),
                ],
                want_mod_ids: vec!["rare_monsters".to_string()],
                custom_include: String::new(),
                custom_exclude: String::new(),
                min_iir: Some(80),
                min_pack_size: Some(25),
                min_waystone_chance: Some(150),
                generated_regex: r#"!"penetrates|maximum player|less recovery" "rare monsters""#
                    .to_string(),
                char_count: 61,
            })
            .expect("insert preset");

        assert_eq!(created.name, "Safe Mapping");
        assert_eq!(created.avoid_mod_ids.len(), 3);
        assert_eq!(created.min_iir, Some(80));
        assert_eq!(created.min_pack_size, Some(25));
        assert_eq!(created.min_waystone_chance, Some(150));

        let renamed = db
            .rename_waystone_regex_preset(created.id, "T15 Safe All-Rounder")
            .expect("rename preset");
        assert_eq!(renamed.name, "T15 Safe All-Rounder");

        let updated = db
            .save_waystone_regex_preset(&UpsertWaystoneRegexPreset {
                id: Some(created.id),
                name: "T15 Safe All-Rounder".to_string(),
                avoid_mod_ids: vec!["ele_pen".to_string()],
                want_mod_ids: vec![],
                custom_include: "delirium".to_string(),
                custom_exclude: String::new(),
                min_iir: Some(100),
                min_pack_size: None,
                min_waystone_chance: None,
                generated_regex: r#"!penetrates delirium"#.to_string(),
                char_count: 20,
            })
            .expect("update preset");
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.avoid_mod_ids, vec!["ele_pen".to_string()]);
        assert_eq!(updated.min_iir, Some(100));

        let all = db.list_waystone_regex_presets().expect("list presets");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].custom_include, "delirium");

        db.delete_waystone_regex_preset(created.id)
            .expect("delete preset");
        assert!(db.list_waystone_regex_presets().unwrap().is_empty());

        // OBS encrypted secret storage
        assert!(!db.has_obs_encrypted_password().unwrap());
        db.save_obs_encrypted_password("ZHVtbXlfZHBhcGlfYmxvYg==")
            .expect("save obs secret");
        assert!(db.has_obs_encrypted_password().unwrap());
        assert_eq!(
            db.load_obs_encrypted_password().unwrap().as_deref(),
            Some("ZHVtbXlfZHBhcGlfYmxvYg==")
        );
        db.clear_obs_encrypted_password().expect("clear obs secret");
        assert!(!db.has_obs_encrypted_password().unwrap());
        assert!(db.load_obs_encrypted_password().unwrap().is_none());
    }
}
