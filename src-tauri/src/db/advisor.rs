use super::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};
use rusqlite::{params, OptionalExtension, TransactionBehavior};

impl Database {
    pub(crate) fn commit_build_index(
        &self,
        previous: Option<&str>,
        value: &str,
        marker: Option<bool>,
    ) -> AppResult<()> {
        let mut cache = self
            .settings_cache
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let mut db = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: Option<String> = tx
            .query_row(
                "SELECT value FROM app_settings WHERE key='build_advisor:index:v1'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if current.as_deref() != previous {
            return Err(AppError::Cancelled);
        }
        let sql = "INSERT INTO app_settings(key,value,updated_at) VALUES(?1,?2,?3)
                   ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at";
        tx.execute(
            sql,
            params!["build_advisor:index:v1", value, unix_timestamp()],
        )?;
        if let Some(enabled) = marker {
            if enabled {
                tx.execute(
                    sql,
                    params!["build_comparison_enabled", "1", unix_timestamp()],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM app_settings WHERE key='build_comparison_enabled'",
                    [],
                )?;
            }
        }
        tx.commit()?;
        *cache = None;
        Ok(())
    }
}
