use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};
use crate::waystone::{WaystoneExtra, WaystoneRegexSelection};

pub const WAYSTONE_EXTRA_KEY_PREFIX: &str = "waystone_regex_preset_extra:";
pub const WAYSTONE_EXTRA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredWaystoneExtra {
    v: u32,
    #[serde(flatten, default)]
    extra: WaystoneExtra,
}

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
    #[serde(flatten, default)]
    pub extra: WaystoneExtra,
    pub generated_regex: String,
    pub char_count: i32,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub needs_review: bool,
    #[serde(default)]
    pub sidecar_warning: Option<String>,
}

impl WaystoneRegexPresetRecord {
    pub fn to_selection(&self) -> WaystoneRegexSelection {
        WaystoneRegexSelection {
            avoid_mod_ids: self.avoid_mod_ids.clone(),
            want_mod_ids: self.want_mod_ids.clone(),
            custom_include: self.custom_include.clone(),
            custom_exclude: self.custom_exclude.clone(),
            min_iir: self.min_iir,
            min_pack_size: self.min_pack_size,
            min_waystone_chance: self.min_waystone_chance,
            extra: self.extra.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpsertWaystoneRegexPreset {
    pub id: Option<i64>,
    pub name: String,
    pub avoid_mod_ids: Vec<String>,
    pub want_mod_ids: Vec<String>,
    pub custom_include: String,
    pub custom_exclude: String,
    pub min_iir: Option<i32>,
    pub min_pack_size: Option<i32>,
    pub min_waystone_chance: Option<i32>,
    #[serde(flatten)]
    pub extra: WaystoneExtra,
    pub generated_regex: String,
    pub char_count: i32,
}

impl UpsertWaystoneRegexPreset {
    pub fn to_selection(&self) -> WaystoneRegexSelection {
        WaystoneRegexSelection {
            avoid_mod_ids: self.avoid_mod_ids.clone(),
            want_mod_ids: self.want_mod_ids.clone(),
            custom_include: self.custom_include.clone(),
            custom_exclude: self.custom_exclude.clone(),
            min_iir: self.min_iir,
            min_pack_size: self.min_pack_size,
            min_waystone_chance: self.min_waystone_chance,
            extra: self.extra.clone(),
        }
    }
}

const SELECT_PRESET_WITH_EXTRA_SQL: &str = "
    SELECT p.id, p.name, p.avoid_mod_ids_json, p.want_mod_ids_json, p.custom_include,
           p.custom_exclude, p.min_iir, p.min_pack_size, p.min_waystone_chance,
           p.generated_regex, p.char_count, p.created_at, p.updated_at, s.value
    FROM waystone_regex_presets p
    LEFT JOIN app_settings s
      ON s.key = 'waystone_regex_preset_extra:' || CAST(p.id AS TEXT)";

pub fn waystone_extra_setting_key(preset_id: i64) -> String {
    format!("{WAYSTONE_EXTRA_KEY_PREFIX}{preset_id}")
}

fn decode_waystone_extra(raw: Option<String>) -> (WaystoneExtra, bool, Option<String>) {
    let Some(json_str) = raw else {
        return (WaystoneExtra::default(), false, None);
    };
    let trimmed = json_str.trim();
    if trimmed.is_empty() {
        return (
            WaystoneExtra::default(),
            true,
            Some("Saved preset filter data is empty and needs review before copying or overwriting.".to_string()),
        );
    }
    match serde_json::from_str::<StoredWaystoneExtra>(trimmed) {
        Ok(parsed) if parsed.v == WAYSTONE_EXTRA_VERSION => (parsed.extra, false, None),
        Ok(parsed) => (
            WaystoneExtra::default(),
            true,
            Some(format!(
                "This preset uses a newer saved format (v{}). Review or save as a new preset instead of overwriting.",
                parsed.v
            )),
        ),
        Err(_) => (
            WaystoneExtra::default(),
            true,
            Some(
                "Saved preset filter data could not be read. Review or save as a new preset instead of overwriting."
                    .to_string(),
            ),
        ),
    }
}

impl Database {
    pub fn list_waystone_regex_presets(&self) -> AppResult<Vec<WaystoneRegexPresetRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let sql = format!("{SELECT_PRESET_WITH_EXTRA_SQL} ORDER BY p.updated_at DESC, p.id DESC");
        let mut stmt = conn.prepare(&sql)?;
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
        let extra_json = serde_json::to_string(&StoredWaystoneExtra {
            v: WAYSTONE_EXTRA_VERSION,
            extra: input.extra.clone(),
        })?;
        let now = unix_timestamp();

        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;

        let target_id = if let Some(existing_id) = input.id {
            let existing_extra: Option<String> = tx
                .query_row(
                    "SELECT value FROM app_settings WHERE key = ?1",
                    params![waystone_extra_setting_key(existing_id)],
                    |row| row.get(0),
                )
                .optional()?;
            let (_, needs_review, warning) = decode_waystone_extra(existing_extra);
            if needs_review {
                return Err(AppError::InvalidInput(warning.unwrap_or_else(|| {
                    "This preset needs review and cannot be silently overwritten.".to_string()
                })));
            }

            let updated = tx.execute(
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
                tx.execute(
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
                tx.last_insert_rowid()
            }
        } else {
            tx.execute(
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
            tx.last_insert_rowid()
        };

        // Atomically overwrite the sidecar under the ACTUAL target_id in the same transaction
        tx.execute(
            "INSERT INTO app_settings (key, value, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
               value = excluded.value,
               updated_at = excluded.updated_at",
            params![waystone_extra_setting_key(target_id), extra_json, now],
        )?;

        let sql = format!("{SELECT_PRESET_WITH_EXTRA_SQL} WHERE p.id = ?1");
        let record = tx.query_row(&sql, params![target_id], map_waystone_preset_row)?;
        tx.commit()?;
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
        let sql = format!("{SELECT_PRESET_WITH_EXTRA_SQL} WHERE p.id = ?1");
        let rec = conn.query_row(&sql, params![id], map_waystone_preset_row)?;
        Ok(rec)
    }

    pub fn delete_waystone_regex_preset(&self, id: i64) -> AppResult<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM waystone_regex_presets WHERE id = ?1",
            params![id],
        )?;
        tx.execute(
            "DELETE FROM app_settings WHERE key = ?1",
            params![waystone_extra_setting_key(id)],
        )?;
        tx.commit()?;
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
    let raw_extra: Option<String> = row.get(13)?;
    let (extra, needs_review, sidecar_warning) = decode_waystone_extra(raw_extra);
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
        extra,
        generated_regex: row.get(9)?,
        char_count: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
        needs_review,
        sidecar_warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waystone::{WaystoneRarityFilter, WaystoneTriState, WaystoneWantMode};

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
                extra: WaystoneExtra {
                    min_revives: Some(0),
                    max_revives: Some(0),
                    corrupted: WaystoneTriState::Only,
                    rarity: WaystoneRarityFilter::Rare,
                    want_mode: WaystoneWantMode::All,
                    ..Default::default()
                },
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
        assert_eq!(created.extra.min_revives, Some(0));
        assert_eq!(created.extra.max_revives, Some(0));
        assert_eq!(created.extra.corrupted, WaystoneTriState::Only);
        assert_eq!(created.extra.rarity, WaystoneRarityFilter::Rare);
        assert_eq!(created.extra.want_mode, WaystoneWantMode::All);
        assert!(!created.needs_review);

        let renamed = db
            .rename_waystone_regex_preset(created.id, "T15 Safe All-Rounder")
            .expect("rename preset");
        assert_eq!(renamed.name, "T15 Safe All-Rounder");
        assert_eq!(renamed.extra.min_revives, Some(0));
        assert_eq!(renamed.extra.want_mode, WaystoneWantMode::All);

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
                extra: WaystoneExtra::default(),
                generated_regex: r#"!penetrates delirium"#.to_string(),
                char_count: 20,
            })
            .expect("update preset");
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.avoid_mod_ids, vec!["ele_pen".to_string()]);
        assert_eq!(updated.min_iir, Some(100));
        assert_eq!(updated.extra.min_revives, None);
        assert_eq!(updated.extra.want_mode, WaystoneWantMode::Any);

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
