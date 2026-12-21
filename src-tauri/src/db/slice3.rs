use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{unix_timestamp, Database};
use crate::error::{AppError, AppResult};

/// Maximum number of retained price-check history rows in SQLite.
pub const MAX_PRICE_CHECK_HISTORY_ROWS: i64 = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TradeStaticCacheRecord {
    pub endpoint_key: String,
    pub league: String,
    pub fetched_at: i64,
    pub payload_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PriceCheckHistoryRecord {
    pub id: i64,
    pub league: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub icon_url: String,
    pub item_level: Option<i32>,
    pub min_exalt: Option<f64>,
    pub median_exalt: Option<f64>,
    pub mean_exalt: Option<f64>,
    pub median_divine: Option<f64>,
    pub listing_count: i64,
    pub trade_url: String,
    pub parsed_item_json: String,
    pub query_json: String,
    pub checked_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewPriceCheckHistory {
    pub league: String,
    pub item_name: String,
    pub base_type: String,
    pub rarity: String,
    pub icon_url: String,
    pub item_level: Option<i32>,
    pub min_exalt: Option<f64>,
    pub median_exalt: Option<f64>,
    pub mean_exalt: Option<f64>,
    pub median_divine: Option<f64>,
    pub listing_count: i64,
    pub trade_url: String,
    pub parsed_item_json: String,
    pub query_json: String,
    pub checked_at: Option<i64>,
}

impl Database {
    // -----------------------------------------------------------------------
    // Trade Static Cache (`trade2/data/stats`, `trade2/data/items`)
    // -----------------------------------------------------------------------

    pub fn get_trade_static_cache(
        &self,
        endpoint_key: &str,
    ) -> AppResult<Option<TradeStaticCacheRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let rec = conn
            .query_row(
                "SELECT endpoint_key, league, fetched_at, payload_json
                 FROM trade_static_cache
                 WHERE endpoint_key = ?1",
                params![endpoint_key],
                |row| {
                    Ok(TradeStaticCacheRecord {
                        endpoint_key: row.get(0)?,
                        league: row.get(1)?,
                        fetched_at: row.get(2)?,
                        payload_json: row.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(rec)
    }

    pub fn upsert_trade_static_cache(&self, rec: &TradeStaticCacheRecord) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute(
            "INSERT INTO trade_static_cache (endpoint_key, league, fetched_at, payload_json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(endpoint_key) DO UPDATE SET
               league = excluded.league,
               fetched_at = excluded.fetched_at,
               payload_json = excluded.payload_json",
            params![
                rec.endpoint_key,
                rec.league,
                rec.fetched_at,
                rec.payload_json
            ],
        )?;
        Ok(())
    }

    /// Atomically persists a validated `(stats, items, filters)` static catalog triple for one
    /// concrete locale inside a single SQLite transaction so a partial failure never corrupts the
    /// previous complete generation.
    pub fn upsert_trade_static_triple(
        &self,
        stats: &TradeStaticCacheRecord,
        items: &TradeStaticCacheRecord,
        filters: &TradeStaticCacheRecord,
    ) -> AppResult<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;
        for rec in [stats, items, filters] {
            tx.execute(
                "INSERT INTO trade_static_cache (endpoint_key, league, fetched_at, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(endpoint_key) DO UPDATE SET
                   league = excluded.league,
                   fetched_at = excluded.fetched_at,
                   payload_json = excluded.payload_json",
                params![
                    rec.endpoint_key,
                    rec.league,
                    rec.fetched_at,
                    rec.payload_json
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Price Check History (latest 200 entries)
    // -----------------------------------------------------------------------

    pub fn insert_price_check_history(
        &self,
        entry: &NewPriceCheckHistory,
    ) -> AppResult<PriceCheckHistoryRecord> {
        let checked_at = entry.checked_at.unwrap_or_else(unix_timestamp);
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        let tx = conn.transaction()?;

        tx.execute(
            "INSERT INTO price_check_history (
                league, item_name, base_type, rarity, icon_url, item_level,
                min_exalt, median_exalt, mean_exalt, median_divine,
                listing_count, trade_url, parsed_item_json, query_json, checked_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                entry.league,
                entry.item_name,
                entry.base_type,
                entry.rarity,
                entry.icon_url,
                entry.item_level,
                entry.min_exalt,
                entry.median_exalt,
                entry.mean_exalt,
                entry.median_divine,
                entry.listing_count,
                entry.trade_url,
                entry.parsed_item_json,
                entry.query_json,
                checked_at,
            ],
        )?;

        let id = tx.last_insert_rowid();

        // Keep strictly the latest 200 price checks
        tx.execute(
            "DELETE FROM price_check_history
             WHERE id NOT IN (
                 SELECT id FROM price_check_history
                 ORDER BY checked_at DESC, id DESC
                 LIMIT ?1
             )",
            params![MAX_PRICE_CHECK_HISTORY_ROWS],
        )?;

        tx.commit()?;

        Ok(PriceCheckHistoryRecord {
            id,
            league: entry.league.clone(),
            item_name: entry.item_name.clone(),
            base_type: entry.base_type.clone(),
            rarity: entry.rarity.clone(),
            icon_url: entry.icon_url.clone(),
            item_level: entry.item_level,
            min_exalt: entry.min_exalt,
            median_exalt: entry.median_exalt,
            mean_exalt: entry.mean_exalt,
            median_divine: entry.median_divine,
            listing_count: entry.listing_count,
            trade_url: entry.trade_url.clone(),
            parsed_item_json: entry.parsed_item_json.clone(),
            query_json: entry.query_json.clone(),
            checked_at,
        })
    }

    pub fn list_price_check_history(
        &self,
        league: Option<&str>,
        search: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<PriceCheckHistoryRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;

        let cap = limit.clamp(1, MAX_PRICE_CHECK_HISTORY_ROWS as usize) as i64;
        let league_clean = league.map(str::trim).filter(|s| !s.is_empty());
        let search_like = search
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_ascii_lowercase()));

        let mut sql = String::from(
            "SELECT id, league, item_name, base_type, rarity, icon_url, item_level,
                    min_exalt, median_exalt, mean_exalt, median_divine,
                    listing_count, trade_url, parsed_item_json, query_json, checked_at
             FROM price_check_history
             WHERE 1 = 1",
        );

        let mut dyn_params: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(lg) = league_clean {
            sql.push_str(" AND league = ?");
            dyn_params.push(rusqlite::types::Value::Text(lg.to_string()));
        }
        if let Some(pat) = search_like {
            sql.push_str(" AND (LOWER(item_name) LIKE ? OR LOWER(base_type) LIKE ? OR LOWER(rarity) LIKE ?)");
            dyn_params.push(rusqlite::types::Value::Text(pat.clone()));
            dyn_params.push(rusqlite::types::Value::Text(pat.clone()));
            dyn_params.push(rusqlite::types::Value::Text(pat));
        }
        sql.push_str(" ORDER BY checked_at DESC, id DESC LIMIT ?");
        dyn_params.push(rusqlite::types::Value::Integer(cap));

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(dyn_params), |row| {
            Ok(PriceCheckHistoryRecord {
                id: row.get(0)?,
                league: row.get(1)?,
                item_name: row.get(2)?,
                base_type: row.get(3)?,
                rarity: row.get(4)?,
                icon_url: row.get(5)?,
                item_level: row.get(6)?,
                min_exalt: row.get(7)?,
                median_exalt: row.get(8)?,
                mean_exalt: row.get(9)?,
                median_divine: row.get(10)?,
                listing_count: row.get(11)?,
                trade_url: row.get(12)?,
                parsed_item_json: row.get(13)?,
                query_json: row.get(14)?,
                checked_at: row.get(15)?,
            })
        })?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_price_check_history(&self, id: i64) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        conn.execute("DELETE FROM price_check_history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_price_check_history(&self, league: Option<&str>) -> AppResult<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::StateLock(e.to_string()))?;
        if let Some(lg) = league.map(str::trim).filter(|s| !s.is_empty()) {
            conn.execute(
                "DELETE FROM price_check_history WHERE league = ?1",
                params![lg],
            )?;
        } else {
            conn.execute("DELETE FROM price_check_history", [])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_v5_static_cache_and_200_history_cap() {
        let db = Database::open_in_memory().expect("open in-memory db");

        // Trade static cache roundtrip
        let rec = TradeStaticCacheRecord {
            endpoint_key: "stats".to_string(),
            league: String::new(),
            fetched_at: 1_700_000_000,
            payload_json: r#"{"result":[]}"#.to_string(),
        };
        db.upsert_trade_static_cache(&rec).expect("upsert stats");
        let loaded = db
            .get_trade_static_cache("stats")
            .expect("get stats")
            .expect("present");
        assert_eq!(loaded, rec);

        // Insert 205 rows and confirm table stays capped at 200 newest entries
        for i in 0..205i64 {
            db.insert_price_check_history(&NewPriceCheckHistory {
                league: "Standard".to_string(),
                item_name: format!("Item #{i}"),
                base_type: "Soaring Spear".to_string(),
                rarity: "Rare".to_string(),
                icon_url: String::new(),
                item_level: Some(81),
                min_exalt: Some(10.0 + i as f64),
                median_exalt: Some(25.0 + i as f64),
                mean_exalt: Some(30.0 + i as f64),
                median_divine: Some(0.1),
                listing_count: 14,
                trade_url: "https://www.pathofexile.com/trade2/search/poe2/Standard/abc".to_string(),
                parsed_item_json: "{}".to_string(),
                query_json: "{}".to_string(),
                checked_at: Some(1_700_000_000 + i),
            })
            .expect("insert history");
        }

        let all = db
            .list_price_check_history(Some("Standard"), None, 250)
            .expect("list history");
        assert_eq!(all.len(), 200);
        assert_eq!(all[0].item_name, "Item #204");
        assert_eq!(all[199].item_name, "Item #5");

        let filtered = db
            .list_price_check_history(Some("Standard"), Some("Item #204"), 50)
            .expect("filter history");
        assert_eq!(filtered.len(), 1);

        db.delete_price_check_history(filtered[0].id)
            .expect("delete single");
        assert_eq!(
            db.list_price_check_history(Some("Standard"), None, 250)
                .unwrap()
                .len(),
            199
        );

        db.clear_price_check_history(Some("Standard"))
            .expect("clear");
        assert!(db
            .list_price_check_history(Some("Standard"), None, 50)
            .unwrap()
            .is_empty());
    }
}
