use serde::{Deserialize, Serialize};

use crate::db::{LevelingEventRecord, MapRunRecord, MappingSessionRecord};
use crate::mapping::identity::normalize_character_key;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MappingSummaryMetrics {
    pub maps_completed: usize,
    pub active_map_count: usize,
    pub maps_per_hour: f64,
    pub avg_map_secs: f64,
    pub total_map_secs: i64,
    pub total_hideout_secs: i64,
    pub session_elapsed_secs: i64,
    pub total_deaths: u32,
    pub hideout_pct: f64,
    pub net_currency_exalt: Option<f64>,
    pub net_currency_divine: Option<f64>,
    pub currency_exalt_per_hour: Option<f64>,
    pub currency_divine_per_hour: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CampaignSplitsSummary {
    pub zones_visited: usize,
    pub total_campaign_secs: i64,
    pub avg_zone_secs: f64,
    pub total_deaths: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LevelingSplitRow {
    pub id: i64,
    pub character_name: String,
    pub class_name: String,
    pub level: u32,
    pub zone_name: String,
    pub split_secs: Option<i64>,
    pub elapsed_secs: i64,
    pub recorded_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LevelingSummaryMetrics {
    pub levels_logged: usize,
    pub highest_level: Option<u32>,
    pub avg_secs_per_level: Option<f64>,
    pub fastest_split_secs: Option<i64>,
    pub total_elapsed_secs: i64,
}

/// Computes verifiable mapping KPIs strictly from real `map_runs` rows and optional real
/// `stash_snapshots` delta (`session_stash_delta = Some((delta_ex, delta_div))`).
/// Never fabricates XP or Gold values.
pub fn compute_mapping_summary(
    session: Option<&MappingSessionRecord>,
    runs: &[MapRunRecord],
    now_ts: i64,
    session_stash_delta: Option<(f64, f64)>,
) -> MappingSummaryMetrics {
    let map_runs: Vec<&MapRunRecord> = runs
        .iter()
        .filter(|r| r.zone_kind == "map" || r.zone_kind == "pinnacle")
        .collect();

    let mut maps_completed = 0usize;
    let mut active_map_count = 0usize;
    let mut completed_map_secs = 0i64;
    let mut total_map_secs = 0i64;
    let mut total_hideout_secs = 0i64;
    let mut total_deaths = 0u32;
    let mut run_delta_ex_sum = 0.0f64;
    let mut run_delta_div_sum = 0.0f64;
    let mut has_any_run_delta = false;

    for run in &map_runs {
        let dur = if run.ended_at.is_some() {
            maps_completed += 1;
            completed_map_secs += run.duration_secs.max(0);
            run.duration_secs.max(0)
        } else {
            active_map_count += 1;
            run.duration_secs.max(0)
        };
        total_map_secs += dur;
        total_hideout_secs += run.hideout_secs.max(0);
        total_deaths = total_deaths.saturating_add(run.deaths);

        if let Some(ex) = run.net_currency_exalt {
            has_any_run_delta = true;
            run_delta_ex_sum += ex;
            run_delta_div_sum += run.net_currency_divine.unwrap_or(0.0);
        }
    }

    let active_play_secs = total_map_secs + total_hideout_secs;
    let session_elapsed_secs = match session {
        Some(s) => {
            if s.active_elapsed_secs > 0 {
                s.active_elapsed_secs.max(active_play_secs)
            } else if active_play_secs > 0 {
                active_play_secs
            } else if !s.active {
                let end = s.ended_at.unwrap_or(now_ts).max(s.started_at);
                (end - s.started_at).max(0)
            } else {
                0
            }
        }
        None => active_play_secs,
    };

    let rate_denom_secs = if session_elapsed_secs >= 60 {
        session_elapsed_secs.max(active_play_secs)
    } else if active_play_secs >= 60 {
        active_play_secs
    } else {
        session_elapsed_secs
    };

    let maps_per_hour = if maps_completed > 0 && rate_denom_secs >= 60 {
        maps_completed as f64 / (rate_denom_secs as f64 / 3600.0)
    } else {
        0.0
    };

    let avg_map_secs = if maps_completed > 0 {
        completed_map_secs as f64 / maps_completed as f64
    } else {
        0.0
    };

    let hideout_pct = if active_play_secs > 0 {
        ((total_hideout_secs as f64 / active_play_secs as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let (net_currency_exalt, net_currency_divine) = match session_stash_delta {
        Some((ex, div)) => (Some(ex), Some(div)),
        None if has_any_run_delta => (Some(run_delta_ex_sum), Some(run_delta_div_sum)),
        None => (None, None),
    };

    let (currency_exalt_per_hour, currency_divine_per_hour) =
        match (net_currency_exalt, net_currency_divine) {
            (Some(ex), Some(div)) if rate_denom_secs >= 60 => {
                let hours = rate_denom_secs as f64 / 3600.0;
                (Some(ex / hours), Some(div / hours))
            }
            _ => (None, None),
        };

    MappingSummaryMetrics {
        maps_completed,
        active_map_count,
        maps_per_hour,
        avg_map_secs,
        total_map_secs,
        total_hideout_secs,
        session_elapsed_secs,
        total_deaths,
        hideout_pct,
        net_currency_exalt,
        net_currency_divine,
        currency_exalt_per_hour,
        currency_divine_per_hour,
    }
}

pub fn compute_campaign_summary(runs: &[MapRunRecord]) -> CampaignSplitsSummary {
    let camp: Vec<&MapRunRecord> = runs.iter().filter(|r| r.zone_kind == "campaign").collect();
    if camp.is_empty() {
        return CampaignSplitsSummary::default();
    }
    let total_secs: i64 = camp.iter().map(|r| r.duration_secs.max(0)).sum();
    let total_deaths: u32 = camp.iter().map(|r| r.deaths).sum();
    let avg_zone_secs = total_secs as f64 / camp.len() as f64;
    CampaignSplitsSummary {
        zones_visited: camp.len(),
        total_campaign_secs: total_secs,
        avg_zone_secs,
        total_deaths,
    }
}

pub fn compute_leveling_splits(
    events: &[LevelingEventRecord],
) -> (LevelingSummaryMetrics, Vec<LevelingSplitRow>) {
    if events.is_empty() {
        return (LevelingSummaryMetrics::default(), Vec::new());
    }

    let mut sorted = events.to_vec();
    sorted.sort_by_key(|e| (e.level, e.recorded_at));

    let mut rows = Vec::with_capacity(sorted.len());
    let mut split_durations: Vec<i64> = Vec::new();
    let first_ts = sorted[0].recorded_at;

    for (idx, ev) in sorted.iter().enumerate() {
        let split_secs = if idx > 0 {
            let prev = &sorted[idx - 1];
            let same_char = match (
                normalize_character_key(&prev.character_name),
                normalize_character_key(&ev.character_name),
            ) {
                (Some(a), Some(b)) => a == b,
                _ => prev.character_name.eq_ignore_ascii_case(&ev.character_name),
            };
            if same_char && ev.recorded_at >= prev.recorded_at {
                let delta = ev.recorded_at - prev.recorded_at;
                if delta > 0 {
                    split_durations.push(delta);
                }
                Some(delta)
            } else {
                None
            }
        } else {
            None
        };

        let elapsed_secs = if ev.elapsed_secs > 0 {
            ev.elapsed_secs
        } else {
            (ev.recorded_at - first_ts).max(0)
        };

        rows.push(LevelingSplitRow {
            id: ev.id,
            character_name: ev.character_name.clone(),
            class_name: ev.class_name.clone(),
            level: ev.level,
            zone_name: ev.zone_name.clone(),
            split_secs,
            elapsed_secs,
            recorded_at: ev.recorded_at,
        });
    }

    let highest_level = rows.iter().map(|r| r.level).max();
    let avg_secs_per_level = if !split_durations.is_empty() {
        Some(split_durations.iter().sum::<i64>() as f64 / split_durations.len() as f64)
    } else {
        None
    };
    let fastest_split_secs = split_durations.iter().copied().min();
    let total_elapsed_secs = rows.last().map(|r| r.elapsed_secs).unwrap_or(0);

    // Return newest/highest level first for ergonomic table display
    rows.reverse();

    (
        LevelingSummaryMetrics {
            levels_logged: rows.len(),
            highest_level,
            avg_secs_per_level,
            fastest_split_secs,
            total_elapsed_secs,
        },
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_run(
        id: i64,
        dur: i64,
        hideout: i64,
        deaths: u32,
        zone_kind: &str,
        net_ex: Option<f64>,
    ) -> MapRunRecord {
        MapRunRecord {
            id,
            session_id: 1,
            league: "Forbidden Rites".to_string(),
            character_name: "xDeadGEM".to_string(),
            map_name: format!("Map {id}"),
            area_code: format!("MapCode{id}"),
            area_level: 80,
            zone_kind: zone_kind.to_string(),
            started_at: 1_760_000_000 + id * 400,
            ended_at: Some(1_760_000_000 + id * 400 + dur),
            duration_secs: dur,
            hideout_secs: hideout,
            deaths,
            net_currency_exalt: net_ex,
            net_currency_divine: net_ex.map(|e| e / 390.0),
            stash_start_snapshot_id: None,
            stash_end_snapshot_id: None,
        }
    }

    #[test]
    fn computes_maps_per_hr_avg_time_hideout_pct_and_honest_stash_delta() {
        let session = MappingSessionRecord {
            id: 1,
            league: "Forbidden Rites".to_string(),
            character_name: "xDeadGEM".to_string(),
            started_at: 1_760_000_000,
            ended_at: Some(1_760_001_800),
            active: false,
            start_stash_snapshot_id: None,
            latest_stash_snapshot_id: None,
            notes: String::new(),
            active_elapsed_secs: 1800,
            last_active_at: Some(1_760_001_800),
        };

        // 4 maps: 300s each = 1200s map time + 150s each = 600s hideout time = 1800s (0.5h) total
        // => 8.0 maps/hr, avg 300s (05:00), hideout 33.33%, 2 total deaths
        let runs = vec![
            sample_run(1, 300, 150, 0, "map", None),
            sample_run(2, 300, 150, 1, "map", None),
            sample_run(3, 300, 150, 0, "pinnacle", None),
            sample_run(4, 300, 150, 1, "map", None),
            // Campaign split must NOT pollute endgame map count
            sample_run(5, 120, 0, 0, "campaign", None),
        ];

        // Without stash delta: currency fields MUST remain None (Zero-Slop Honesty!)
        let summary_no_stash = compute_mapping_summary(Some(&session), &runs, 1_760_001_800, None);
        assert_eq!(summary_no_stash.maps_completed, 4);
        assert!((summary_no_stash.maps_per_hour - 8.0).abs() < 0.01);
        assert!((summary_no_stash.avg_map_secs - 300.0).abs() < 0.01);
        assert!((summary_no_stash.hideout_pct - 33.333).abs() < 0.1);
        assert_eq!(summary_no_stash.total_deaths, 2);
        assert_eq!(summary_no_stash.net_currency_exalt, None);
        assert_eq!(summary_no_stash.currency_exalt_per_hour, None);

        // With real stash delta (+195 Ex / +0.5 Div over 0.5h => +390 Ex/hr, +1.0 Div/hr)
        let summary_with_stash =
            compute_mapping_summary(Some(&session), &runs, 1_760_001_800, Some((195.0, 0.5)));
        assert_eq!(summary_with_stash.net_currency_exalt, Some(195.0));
        assert!((summary_with_stash.currency_exalt_per_hour.unwrap() - 390.0).abs() < 0.01);
        assert!((summary_with_stash.currency_divine_per_hour.unwrap() - 1.0).abs() < 0.01);
    }

    #[test]
    fn offline_wall_clock_gap_never_inflates_session_duration_or_distorts_rates() {
        // Session started 42 hours ago, but only 1800s (30m) of active in-game time accumulated
        let started_at = 1_760_000_000;
        let now_42h_later = started_at + 42 * 3600;
        let session = MappingSessionRecord {
            id: 2,
            league: "Conquerors of Wraeclast".to_string(),
            character_name: "xDead".to_string(),
            started_at,
            ended_at: None,
            active: true,
            start_stash_snapshot_id: None,
            latest_stash_snapshot_id: None,
            notes: String::new(),
            active_elapsed_secs: 1800,
            last_active_at: Some(started_at + 1800),
        };
        let runs = vec![
            sample_run(1, 300, 150, 0, "map", None),
            sample_run(2, 300, 150, 0, "map", None),
            sample_run(3, 300, 150, 0, "map", None),
            sample_run(4, 300, 150, 0, "map", None),
        ];

        let summary = compute_mapping_summary(
            Some(&session),
            &runs,
            now_42h_later,
            Some((200.0, 2.0)),
        );
        assert_eq!(summary.session_elapsed_secs, 1800);
        assert!((summary.maps_per_hour - 8.0).abs() < 0.01);
        assert!((summary.currency_exalt_per_hour.unwrap() - 400.0).abs() < 0.01);
        assert!((summary.currency_divine_per_hour.unwrap() - 4.0).abs() < 0.01);
    }
}
