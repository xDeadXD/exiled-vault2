use rusqlite::Connection;

use crate::error::AppResult;

struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "init_settings_and_hud_layouts",
        sql: r#"
            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS hud_layouts (
                widget_id TEXT PRIMARY KEY NOT NULL,
                x REAL NOT NULL,
                y REAL NOT NULL,
                width REAL,
                height REAL,
                visible INTEGER NOT NULL DEFAULT 1,
                collapsed INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
        "#,
    },
    Migration {
        version: 2,
        name: "add_economy_and_asset_tables",
        sql: r#"
            CREATE TABLE IF NOT EXISTS economy_snapshots (
                league TEXT NOT NULL,
                category TEXT NOT NULL,
                fetched_at INTEGER NOT NULL,
                primary_currency TEXT NOT NULL,
                secondary_currency TEXT NOT NULL,
                divine_to_exalt REAL,
                divine_to_chaos REAL,
                divine_to_annul REAL,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (league, category)
            );

            CREATE INDEX IF NOT EXISTS idx_economy_snapshots_league
                ON economy_snapshots (league, fetched_at DESC);

            CREATE TABLE IF NOT EXISTS economy_favorites (
                item_id TEXT NOT NULL,
                category TEXT NOT NULL,
                item_name TEXT NOT NULL,
                icon_url TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (item_id, category)
            );

            CREATE TABLE IF NOT EXISTS static_trade_icons (
                id TEXT PRIMARY KEY NOT NULL,
                category TEXT NOT NULL,
                label TEXT NOT NULL,
                image_path TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
        "#,
    },
    Migration {
        version: 3,
        name: "add_auth_merchant_stash_tables",
        sql: r#"
            CREATE TABLE IF NOT EXISTS ggg_auth_session (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                account_name TEXT NOT NULL,
                account_name_override TEXT NOT NULL DEFAULT '',
                realm TEXT NOT NULL DEFAULT 'poe2',
                encrypted_cookies_b64 TEXT NOT NULL,
                has_cf_clearance INTEGER NOT NULL DEFAULT 0,
                connected_at INTEGER NOT NULL,
                last_verified_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS merchant_trades (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_name TEXT NOT NULL,
                league TEXT NOT NULL,
                trade_id TEXT NOT NULL,
                direction TEXT NOT NULL CHECK (direction IN ('sell', 'buy')),
                traded_at INTEGER NOT NULL,
                item_name TEXT NOT NULL,
                item_base_type TEXT NOT NULL,
                item_category TEXT NOT NULL,
                rarity TEXT NOT NULL,
                icon_url TEXT NOT NULL DEFAULT '',
                stack_size INTEGER NOT NULL DEFAULT 1,
                price_amount REAL NOT NULL,
                price_currency TEXT NOT NULL,
                value_exalt REAL,
                value_divine REAL,
                counterparty TEXT NOT NULL DEFAULT '',
                item_json TEXT NOT NULL DEFAULT '{}',
                reviewed INTEGER NOT NULL DEFAULT 0,
                source TEXT NOT NULL DEFAULT 'ggg_history',
                notes TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                UNIQUE (account_name, league, trade_id)
            );

            CREATE INDEX IF NOT EXISTS idx_merchant_trades_league_time
                ON merchant_trades (league, traded_at DESC);

            CREATE INDEX IF NOT EXISTS idx_merchant_trades_direction
                ON merchant_trades (league, direction, traded_at DESC);

            CREATE TABLE IF NOT EXISTS merchant_rate_budget (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_name TEXT NOT NULL,
                league TEXT NOT NULL,
                requested_at INTEGER NOT NULL,
                http_status INTEGER NOT NULL,
                lockout_until INTEGER
            );

            CREATE INDEX IF NOT EXISTS idx_merchant_rate_budget_acct_time
                ON merchant_rate_budget (account_name, requested_at DESC);

            CREATE TABLE IF NOT EXISTS stash_setup_config (
                league TEXT PRIMARY KEY NOT NULL,
                preset_name TEXT NOT NULL DEFAULT 'Recommended',
                sentinel_filter_mode TEXT NOT NULL DEFAULT 'all_public',
                sentinel_note_pattern TEXT NOT NULL DEFAULT '~b/o 99 waystone',
                included_tabs_json TEXT NOT NULL DEFAULT '[]',
                tab_grid_types_json TEXT NOT NULL DEFAULT '{}',
                auto_refresh_on_zone INTEGER NOT NULL DEFAULT 1,
                use_poe2scout_uniques INTEGER NOT NULL DEFAULT 1,
                use_listed_price_fallback INTEGER NOT NULL DEFAULT 0,
                setup_completed INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS stash_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_name TEXT NOT NULL,
                league TEXT NOT NULL,
                preset_name TEXT NOT NULL,
                captured_at INTEGER NOT NULL,
                total_value_exalt REAL NOT NULL,
                total_value_divine REAL NOT NULL,
                divine_to_exalt REAL NOT NULL,
                item_count INTEGER NOT NULL,
                tab_count INTEGER NOT NULL,
                fetched_count INTEGER NOT NULL DEFAULT 0,
                total_matches INTEGER NOT NULL DEFAULT 0,
                provider_summary TEXT NOT NULL DEFAULT '',
                is_session_baseline INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_stash_snapshots_league_time
                ON stash_snapshots (league, captured_at DESC);

            CREATE TABLE IF NOT EXISTS stash_snapshot_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                snapshot_id INTEGER NOT NULL REFERENCES stash_snapshots(id) ON DELETE CASCADE,
                item_fingerprint TEXT NOT NULL,
                tab_name TEXT NOT NULL,
                x INTEGER NOT NULL,
                y INTEGER NOT NULL,
                w INTEGER NOT NULL DEFAULT 1,
                h INTEGER NOT NULL DEFAULT 1,
                name TEXT NOT NULL,
                base_type TEXT NOT NULL,
                rarity TEXT NOT NULL,
                category TEXT NOT NULL,
                icon_url TEXT NOT NULL DEFAULT '',
                stack_size INTEGER NOT NULL DEFAULT 1,
                unit_value_exalt REAL NOT NULL,
                unit_value_divine REAL NOT NULL,
                total_value_exalt REAL NOT NULL,
                total_value_divine REAL NOT NULL,
                price_source TEXT NOT NULL,
                listed_price_text TEXT NOT NULL DEFAULT '',
                item_json TEXT NOT NULL DEFAULT '{}'
            );

            CREATE INDEX IF NOT EXISTS idx_stash_snapshot_items_snap_tab
                ON stash_snapshot_items (snapshot_id, tab_name);

            CREATE TABLE IF NOT EXISTS stash_clipboard_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                league TEXT NOT NULL,
                tab_name TEXT NOT NULL DEFAULT 'Clipboard Scan',
                name TEXT NOT NULL,
                base_type TEXT NOT NULL,
                rarity TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT 'Other',
                stack_size INTEGER NOT NULL DEFAULT 1,
                icon_url TEXT NOT NULL DEFAULT '',
                item_json TEXT NOT NULL DEFAULT '{}',
                captured_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_stash_clipboard_items_league
                ON stash_clipboard_items (league, captured_at DESC);

            CREATE TABLE IF NOT EXISTS poe2scout_unique_cache (
                league TEXT PRIMARY KEY NOT NULL,
                fetched_at INTEGER NOT NULL,
                payload_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS stash_overlay_calibrations (
                resolution_key TEXT PRIMARY KEY NOT NULL,
                norm_x REAL NOT NULL,
                norm_y REAL NOT NULL,
                norm_width REAL NOT NULL,
                norm_height REAL NOT NULL,
                default_grid_size INTEGER NOT NULL DEFAULT 12,
                updated_at INTEGER NOT NULL
            );
        "#,
    },
    Migration {
        version: 4,
        name: "add_per_tab_stash_config_kinds_and_auto_detect",
        sql: r#"
            CREATE TABLE IF NOT EXISTS stash_tab_configs (
                league TEXT NOT NULL,
                tab_key TEXT NOT NULL,
                display_name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                skipped INTEGER NOT NULL DEFAULT 0,
                sentinel_tag TEXT NOT NULL,
                tracking_mode TEXT NOT NULL DEFAULT 'quantities'
                    CHECK (tracking_mode IN ('quantities', 'unit_prices_only')),
                sort_order INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (league, tab_key)
            );

            CREATE TABLE IF NOT EXISTS stash_layout_overrides (
                tab_key TEXT NOT NULL,
                sub_tab TEXT NOT NULL DEFAULT 'default',
                slot_id TEXT NOT NULL,
                nx REAL NOT NULL,
                ny REAL NOT NULL,
                nw REAL NOT NULL,
                nh REAL NOT NULL,
                item_name TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (tab_key, sub_tab, slot_id)
            );

            ALTER TABLE stash_setup_config
                ADD COLUMN tracking_mode TEXT NOT NULL DEFAULT 'quantities';
            ALTER TABLE stash_setup_config
                ADD COLUMN excluded_tabs_json TEXT NOT NULL DEFAULT '[]';
            ALTER TABLE stash_setup_config
                ADD COLUMN overlay_currency_mode TEXT NOT NULL DEFAULT 'auto';
            ALTER TABLE stash_setup_config
                ADD COLUMN overlay_price_basis TEXT NOT NULL DEFAULT 'unit';
            ALTER TABLE stash_setup_config
                ADD COLUMN stash_auto_detect INTEGER NOT NULL DEFAULT 1;

            ALTER TABLE stash_snapshot_items
                ADD COLUMN stash_kind TEXT NOT NULL DEFAULT 'player';
            ALTER TABLE stash_snapshot_items
                ADD COLUMN specialty_tab_key TEXT NOT NULL DEFAULT '';

            UPDATE stash_setup_config
            SET preset_name = 'Player Stash'
            WHERE preset_name IN ('Recommended', 'Currency & Fragments', 'Trade Tabs Only');

            CREATE INDEX IF NOT EXISTS idx_stash_snapshot_items_kind
                ON stash_snapshot_items (snapshot_id, stash_kind, tab_name);
        "#,
    },
    Migration {
        version: 5,
        name: "add_trade_static_cache_and_price_check_history",
        sql: r#"
            CREATE TABLE IF NOT EXISTS trade_static_cache (
                endpoint_key TEXT PRIMARY KEY NOT NULL,
                league TEXT NOT NULL DEFAULT '',
                fetched_at INTEGER NOT NULL,
                payload_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS price_check_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                league TEXT NOT NULL,
                item_name TEXT NOT NULL,
                base_type TEXT NOT NULL,
                rarity TEXT NOT NULL,
                icon_url TEXT NOT NULL DEFAULT '',
                item_level INTEGER,
                min_exalt REAL,
                median_exalt REAL,
                mean_exalt REAL,
                median_divine REAL,
                listing_count INTEGER NOT NULL DEFAULT 0,
                trade_url TEXT NOT NULL DEFAULT '',
                parsed_item_json TEXT NOT NULL DEFAULT '{}',
                query_json TEXT NOT NULL DEFAULT '{}',
                checked_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_price_check_history_league_time
                ON price_check_history (league, checked_at DESC, id DESC);
        "#,
    },
    Migration {
        version: 6,
        name: "add_complex_queries_and_live_search_alerts",
        sql: r#"
            CREATE TABLE IF NOT EXISTS saved_query_folders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS saved_queries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                folder_id INTEGER REFERENCES saved_query_folders(id) ON DELETE SET NULL,
                name TEXT NOT NULL,
                league TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                query_json TEXT NOT NULL,
                auto_relax_pct REAL NOT NULL DEFAULT 10.0,
                live_enabled INTEGER NOT NULL DEFAULT 0,
                sound_enabled INTEGER NOT NULL DEFAULT 1,
                poll_fallback_enabled INTEGER NOT NULL DEFAULT 0,
                last_run_at INTEGER,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_saved_queries_folder_updated
                ON saved_queries (folder_id, updated_at DESC);

            CREATE TABLE IF NOT EXISTS live_search_alerts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                query_id INTEGER REFERENCES saved_queries(id) ON DELETE SET NULL,
                query_name TEXT NOT NULL,
                league TEXT NOT NULL,
                item_id TEXT NOT NULL,
                item_name TEXT NOT NULL,
                base_type TEXT NOT NULL,
                rarity TEXT NOT NULL,
                icon_url TEXT NOT NULL DEFAULT '',
                price_amount REAL NOT NULL,
                price_currency TEXT NOT NULL,
                value_exalt REAL,
                value_divine REAL,
                account_name TEXT NOT NULL DEFAULT '',
                whisper TEXT,
                is_securable INTEGER NOT NULL DEFAULT 0,
                weighted_score REAL,
                item_json TEXT NOT NULL DEFAULT '{}',
                seen INTEGER NOT NULL DEFAULT 0,
                received_at INTEGER NOT NULL,
                UNIQUE (query_id, item_id)
            );

            CREATE INDEX IF NOT EXISTS idx_live_search_alerts_league_time
                ON live_search_alerts (league, received_at DESC, id DESC);

            CREATE INDEX IF NOT EXISTS idx_live_search_alerts_seen
                ON live_search_alerts (seen, received_at DESC);
        "#,
    },
    Migration {
        version: 7,
        name: "add_client_log_mapping_campaign_and_whispers",
        sql: r#"
            CREATE TABLE IF NOT EXISTS mapping_sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                league TEXT NOT NULL,
                character_name TEXT NOT NULL DEFAULT '',
                started_at INTEGER NOT NULL,
                ended_at INTEGER,
                active INTEGER NOT NULL DEFAULT 1,
                start_stash_snapshot_id INTEGER REFERENCES stash_snapshots(id) ON DELETE SET NULL,
                latest_stash_snapshot_id INTEGER REFERENCES stash_snapshots(id) ON DELETE SET NULL,
                notes TEXT NOT NULL DEFAULT ''
            );

            CREATE INDEX IF NOT EXISTS idx_mapping_sessions_league_active
                ON mapping_sessions (league, active DESC, started_at DESC, id DESC);

            CREATE TABLE IF NOT EXISTS map_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id INTEGER NOT NULL REFERENCES mapping_sessions(id) ON DELETE CASCADE,
                league TEXT NOT NULL,
                character_name TEXT NOT NULL DEFAULT '',
                map_name TEXT NOT NULL,
                area_code TEXT NOT NULL DEFAULT '',
                area_level INTEGER NOT NULL DEFAULT 0,
                zone_kind TEXT NOT NULL DEFAULT 'map'
                    CHECK (zone_kind IN ('hideout', 'town', 'campaign', 'map', 'pinnacle')),
                started_at INTEGER NOT NULL,
                ended_at INTEGER,
                duration_secs INTEGER NOT NULL DEFAULT 0,
                hideout_secs INTEGER NOT NULL DEFAULT 0,
                deaths INTEGER NOT NULL DEFAULT 0,
                net_currency_exalt REAL,
                net_currency_divine REAL,
                stash_start_snapshot_id INTEGER REFERENCES stash_snapshots(id) ON DELETE SET NULL,
                stash_end_snapshot_id INTEGER REFERENCES stash_snapshots(id) ON DELETE SET NULL
            );

            CREATE INDEX IF NOT EXISTS idx_map_runs_session_started
                ON map_runs (session_id, started_at DESC, id DESC);

            CREATE INDEX IF NOT EXISTS idx_map_runs_league_kind
                ON map_runs (league, zone_kind, started_at DESC);

            CREATE TABLE IF NOT EXISTS leveling_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                league TEXT NOT NULL,
                character_name TEXT NOT NULL,
                class_name TEXT NOT NULL DEFAULT '',
                level INTEGER NOT NULL,
                zone_name TEXT NOT NULL DEFAULT '',
                elapsed_secs INTEGER NOT NULL DEFAULT 0,
                recorded_at INTEGER NOT NULL,
                UNIQUE (league, character_name, level)
            );

            CREATE INDEX IF NOT EXISTS idx_leveling_events_league_char
                ON leveling_events (league, character_name, level ASC);

            CREATE TABLE IF NOT EXISTS campaign_progress (
                route_id TEXT NOT NULL,
                step_id TEXT NOT NULL,
                completed INTEGER NOT NULL DEFAULT 0,
                completed_at INTEGER,
                PRIMARY KEY (route_id, step_id)
            );

            CREATE TABLE IF NOT EXISTS trade_whisper_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                direction TEXT NOT NULL CHECK (direction IN ('incoming', 'outgoing')),
                player_name TEXT NOT NULL,
                guild TEXT NOT NULL DEFAULT '',
                item_name TEXT NOT NULL,
                price_amount REAL,
                price_currency TEXT NOT NULL DEFAULT '',
                league TEXT NOT NULL DEFAULT '',
                stash_tab TEXT NOT NULL DEFAULT '',
                stash_x INTEGER,
                stash_y INTEGER,
                raw_message TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active', 'done', 'dismissed')),
                in_hideout INTEGER NOT NULL DEFAULT 0,
                received_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_trade_whisper_log_received
                ON trade_whisper_log (received_at DESC, id DESC);

            CREATE INDEX IF NOT EXISTS idx_trade_whisper_log_status
                ON trade_whisper_log (status, received_at DESC);
        "#,
    },
    Migration {
        version: 8,
        name: "add_stash_tab_fingerprints",
        sql: r#"
            CREATE TABLE IF NOT EXISTS stash_tab_fingerprints (
                resolution_key TEXT NOT NULL,
                tab_key TEXT NOT NULL,
                patches_json TEXT NOT NULL,
                mean_luma REAL NOT NULL DEFAULT 0.0,
                captured_at INTEGER NOT NULL,
                PRIMARY KEY (resolution_key, tab_key)
            );

            CREATE INDEX IF NOT EXISTS idx_stash_tab_fingerprints_tab
                ON stash_tab_fingerprints (tab_key, captured_at DESC);
        "#,
    },
    Migration {
        version: 9,
        name: "add_canonical_stash_calibration_hidden_slots_and_negative_fps",
        sql: r#"
            ALTER TABLE stash_layout_overrides
                ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;

            CREATE TABLE IF NOT EXISTS stash_tab_micro_offsets (
                resolution_key TEXT NOT NULL,
                tab_key TEXT NOT NULL,
                dx REAL NOT NULL DEFAULT 0.0,
                dy REAL NOT NULL DEFAULT 0.0,
                dw REAL NOT NULL DEFAULT 0.0,
                dh REAL NOT NULL DEFAULT 0.0,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (resolution_key, tab_key)
            );

            CREATE TABLE IF NOT EXISTS stash_negative_fingerprints (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                resolution_key TEXT NOT NULL,
                label TEXT NOT NULL,
                patches_json TEXT NOT NULL,
                mean_luma REAL NOT NULL DEFAULT 0.0,
                captured_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_stash_negative_fingerprints_res
                ON stash_negative_fingerprints (resolution_key, captured_at DESC);

            DELETE FROM stash_tab_fingerprints;
            DELETE FROM stash_overlay_calibrations;
        "#,
    },
    Migration {
        version: 10,
        name: "add_waystone_presets_and_obs_secrets",
        sql: r#"
            CREATE TABLE IF NOT EXISTS waystone_regex_presets (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                avoid_mod_ids_json TEXT NOT NULL DEFAULT '[]',
                want_mod_ids_json TEXT NOT NULL DEFAULT '[]',
                custom_include TEXT NOT NULL DEFAULT '',
                custom_exclude TEXT NOT NULL DEFAULT '',
                min_iir INTEGER,
                min_pack_size INTEGER,
                min_waystone_chance INTEGER,
                generated_regex TEXT NOT NULL DEFAULT '',
                char_count INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_waystone_regex_presets_updated
                ON waystone_regex_presets (updated_at DESC, id DESC);

            CREATE TABLE IF NOT EXISTS obs_websocket_secret (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                encrypted_password_b64 TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
        "#,
    },
    Migration {
        version: 11,
        name: "mapping_active_timer_and_ghost_run_cleanup",
        sql: r#"
            DELETE FROM map_runs
            WHERE LOWER(TRIM(map_name)) IN (
                '(null)', 'null', '(unknown)', 'unknown', 'none', '(none)',
                'empty', '(empty)', 'atlas', 'worldmap', 'world map', 'cruel', ''
            )
            OR LOWER(TRIM(map_name)) GLOB 'act [0-9]'
            OR LOWER(TRIM(map_name)) GLOB 'act [0-9][0-9]'
            OR LOWER(TRIM(map_name)) GLOB 'interlude [0-9]'
            OR (ended_at IS NOT NULL AND duration_secs < 2 AND hideout_secs = 0 AND deaths = 0);

            ALTER TABLE mapping_sessions
                ADD COLUMN active_elapsed_secs INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE mapping_sessions
                ADD COLUMN last_active_at INTEGER;

            UPDATE mapping_sessions
            SET active_elapsed_secs = COALESCE((
                SELECT SUM(MAX(duration_secs, 0) + MAX(hideout_secs, 0))
                FROM map_runs
                WHERE map_runs.session_id = mapping_sessions.id
                  AND map_runs.zone_kind IN ('map', 'pinnacle')
            ), 0),
                last_active_at = COALESCE((
                SELECT MAX(COALESCE(ended_at, started_at))
                FROM map_runs
                WHERE map_runs.session_id = mapping_sessions.id
            ), ended_at, started_at);
        "#,
    },
];

pub fn run_migrations(conn: &mut Connection) -> AppResult<i64> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );
        "#,
    )?;

    let current_version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    let mut latest = current_version;

    for migration in MIGRATIONS {
        if migration.version > current_version {
            let tx = conn.transaction()?;
            tx.execute_batch(migration.sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, strftime('%s','now'))",
                rusqlite::params![migration.version, migration.name],
            )?;
            tx.commit()?;
            latest = migration.version;
        }
    }

    Ok(latest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_v9_clears_legacy_v8_fingerprints_and_calibrations() {
        let mut conn = Connection::open_in_memory().expect("open memory sqlite");
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY NOT NULL, name TEXT NOT NULL, applied_at INTEGER NOT NULL);",
        )
        .unwrap();
        // Apply migrations 1..=8
        for m in MIGRATIONS.iter().filter(|m| m.version <= 8) {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(m.sql).unwrap();
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, 100)",
                rusqlite::params![m.version, m.name],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        // Seed legacy pre-v2.0 uneven-snip calibration & fingerprint
        conn.execute(
            "INSERT INTO stash_overlay_calibrations (resolution_key, norm_x, norm_y, norm_width, norm_height, default_grid_size, updated_at) VALUES ('3840x2160@150', 0.01, 0.14, 0.33, 0.58, 12, 100)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO stash_tab_fingerprints (resolution_key, tab_key, patches_json, mean_luma, captured_at) VALUES ('3840x2160@150', 'currency', '[]', 20.0, 100)",
            [],
        )
        .unwrap();

        let latest = run_migrations(&mut conn).expect("upgrade v8 -> v11");
        assert_eq!(latest, 11);

        let cal_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM stash_overlay_calibrations", [], |r| r.get(0))
            .unwrap();
        let fp_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM stash_tab_fingerprints", [], |r| r.get(0))
            .unwrap();
        let preset_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM waystone_regex_presets", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cal_count, 0, "migration v9 must clear stale pre-v2.0 calibrations");
        assert_eq!(fp_count, 0, "migration v9 must clear stale pre-v2.0 fingerprints");
        assert_eq!(preset_count, 0, "migration v10 waystone_regex_presets table must exist");
    }

    #[test]
    fn migration_v11_cleans_ghost_runs_and_backfills_active_elapsed_secs() {
        let mut conn = Connection::open_in_memory().expect("open memory sqlite");
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY NOT NULL, name TEXT NOT NULL, applied_at INTEGER NOT NULL);",
        )
        .unwrap();
        for m in MIGRATIONS.iter().filter(|m| m.version <= 10) {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(m.sql).unwrap();
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, 100)",
                rusqlite::params![m.version, m.name],
            )
            .unwrap();
            tx.commit().unwrap();
        }

        // Seed a session started 42 hours ago with ghost (null)/Atlas/Act 5 rows + 1 real Cenotes run
        conn.execute(
            "INSERT INTO mapping_sessions (id, league, character_name, started_at, ended_at, active) VALUES (1, 'Conquerors of Wraeclast', 'xDead', 1000, NULL, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO map_runs (session_id, league, character_name, map_name, area_code, area_level, zone_kind, started_at, ended_at, duration_secs, hideout_secs, deaths) VALUES
             (1, 'Conquerors of Wraeclast', 'xDead', '(null)', 'MapCenotes', 79, 'map', 1100, 1100, 0, 0, 0),
             (1, 'Conquerors of Wraeclast', 'xDead', 'Atlas', '', 0, 'campaign', 1110, 1120, 10, 0, 0),
             (1, 'Conquerors of Wraeclast', 'xDead', 'Act 5', '', 0, 'campaign', 1125, 1130, 5, 0, 0),
             (1, 'Conquerors of Wraeclast', 'xDead', 'Sanctuary', 'MapSanctuary', 79, 'map', 1200, 1500, 300, 60, 0)",
            [],
        )
        .unwrap();

        let latest = run_migrations(&mut conn).expect("upgrade v10 -> v11");
        assert_eq!(latest, 11);

        let remaining: Vec<String> = conn
            .prepare("SELECT map_name FROM map_runs")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(remaining, vec!["Sanctuary".to_string()]);

        let (active_secs, last_active): (i64, Option<i64>) = conn
            .query_row(
                "SELECT active_elapsed_secs, last_active_at FROM mapping_sessions WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(active_secs, 360);
        assert_eq!(last_active, Some(1500));
    }
}
