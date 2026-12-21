//! ExileVault II v1.1.6 Comprehensive End-to-End Regression Suite (P1–P5).
//!
//! Shares minimal, sanitized JSON fixtures under `src-tauri/tests/fixtures/v116/`
//! with `tests/v116-regression.test.mjs`. Zero live network, zero private logs,
//! zero local game artwork.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use exile_vault_2_lib::assets::{
    normalize_and_validate_asset_url, validate_asset_redirect_hop, validate_image_payload,
};
use exile_vault_2_lib::campaign::{match_zone_by_area_code, validate_campaign_route_json};
use exile_vault_2_lib::client_log::locales::normalize_whisper_currency_exact;
use exile_vault_2_lib::client_log::parser::{
    classify_area_code, hydrate_state_from_tail_bytes, is_ui_overlay_scene_name,
    parse_client_log_line, ClientLogEvent, ZoneKind,
};
use exile_vault_2_lib::client_log::transitions::{
    DisplayLabelSource, TransitionSource, ZoneTransitionReducer,
};
use exile_vault_2_lib::clipboard::locales::{
    detect_clipboard_locale, global_trade2_search_origin_for_locale,
    normalize_game_language_setting, trade2_static_origin_for_locale, unsupported_search_message,
    ClientLocale, GameLanguageSetting, LocaleDetectionResult,
};
use exile_vault_2_lib::clipboard::parser::parse_full_poe2_item_with_locale;
use exile_vault_2_lib::clipboard::parse_full_poe2_item;
use exile_vault_2_lib::db::{Database, TradeStaticCacheRecord};
use exile_vault_2_lib::mapping::{classify_game_phase, GamePhase, MappingService};
use exile_vault_2_lib::trade::search::{
    build_trade2_query_url_for_origin, build_trade2_search_payload_with_schema,
    validate_waystone_map_filters, MiscFilterSchemaKeys, PriceCheckFilterState,
    PriceCheckSearchRequest,
};
use exile_vault_2_lib::trade::stat_matcher::{StatMatcher, TradeStatsResponse};
use exile_vault_2_lib::trade::static_data::{
    compile_and_validate_static_triple, is_legacy_discriminator, is_provider_sentinel_unique,
    load_compiled_from_db_only_for_locale, static_endpoint_key, TradeItemsIndex,
    TradeItemsResponse, TRADE_STATIC_CACHE_VERSION,
};
use exile_vault_2_lib::trade::unique_icons::{
    extract_identified_unique_icon_from_trade_entry, is_inconsistent_upstream_icon,
    load_all_persisted_icons, lookup_manifest_icon_urls, normalize_unique_lookup_key,
    persist_unique_icon_observations, pinned_variant_icon_urls, resolve_ordered_unique_icon_urls,
    reviewed_base_art_alias, HarvestedUniqueIcon,
};
use exile_vault_2_lib::trade::validate_trade2_browser_url;
use exile_vault_2_lib::waystone::{
    compile_waystone_regex_for_locale, detect_dangerous_waystone_mods, WaystoneRegexSelection,
    WaystoneService,
};
use exile_vault_2_lib::win32::{
    is_foreground_identity_same_game, poe2_window_match_priority, select_best_poe2_window,
    should_accept_poe2_window_match, CandidateWindowIdentity,
};
use serde_json::{json, Value};

const STATS_JSON: &str = include_str!("fixtures/v116/stats.json");
const ITEMS_JSON: &str = include_str!("fixtures/v116/items.json");
const FILTERS_JSON: &str = include_str!("fixtures/v116/filters.json");
const CLIPBOARD_JSON: &str = include_str!("fixtures/v116/clipboard.json");
const ICONS_JSON: &str = include_str!("fixtures/v116/icons.json");
const CLIENT_LOG_JSON: &str = include_str!("fixtures/v116/client_log.json");
const LOCALES_JSON: &str = include_str!("fixtures/v116/locales.json");

fn load_matcher() -> StatMatcher {
    let resp: TradeStatsResponse = serde_json::from_str(STATS_JSON).expect("v116 stats fixture");
    StatMatcher::from_response(resp)
}

fn load_items_index() -> TradeItemsIndex {
    let resp: TradeItemsResponse = serde_json::from_str(ITEMS_JSON).expect("v116 items fixture");
    TradeItemsIndex::from_response(resp)
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "exilevault2_v116_{}_{}_{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn parse_en(raw: &str) -> exile_vault_2_lib::clipboard::ParsedPoe2Item {
    parse_full_poe2_item(raw, None).expect("parse English clipboard item")
}

fn assert_approx(actual: Option<f64>, expected: Option<f64>, ctx: &str) {
    match (actual, expected) {
        (None, None) => {}
        (Some(a), Some(e)) => assert!(
            (a - e).abs() < 1e-4,
            "{ctx}: expected {e}, got {a}"
        ),
        (a, e) => panic!("{ctx}: expected {e:?}, got {a:?}"),
    }
}

// ===========================================================================
// P1 · Waystones (6 required test suites)
// ===========================================================================

#[test]
fn waystones_ten_domains_and_properties() {
    let matcher = load_matcher();
    let fx: Value = serde_json::from_str(CLIPBOARD_JSON).expect("clipboard fixture");
    let waystones = fx["waystones"].as_array().expect("10 waystones");
    assert_eq!(waystones.len(), 10);

    let mut total_expected_instances = 0usize;
    let mut total_matched_instances = 0usize;

    for ws in waystones {
        let id = ws["id"].as_str().unwrap();
        let expected_tier = ws["tier"].as_u64().map(|v| v as u32);
        let expected_corrupted = ws["corrupted"].as_bool().unwrap();
        let props = &ws["properties"];
        let expected_mods = ws["expectedMods"].as_array().unwrap();

        for mode in ["plain", "advanced"] {
            let text = ws[mode].as_str().unwrap();
            let mut parsed = parse_en(text);
            matcher.annotate_item(&mut parsed);

            assert_eq!(
                parsed.trade_category.as_deref(),
                Some("map.waystone"),
                "{id}/{mode}: trade_category"
            );
            assert_eq!(parsed.corrupted, expected_corrupted, "{id}/{mode}: corrupted");

            let stats = parsed
                .waystone_stats
                .as_ref()
                .unwrap_or_else(|| panic!("{id}/{mode}: missing waystone_stats"));

            assert_eq!(stats.tier, expected_tier, "{id}/{mode}: tier");
            assert_eq!(
                stats.monster_level,
                props["monsterLevel"].as_u64().map(|v| v as u32),
                "{id}/{mode}: monster_level"
            );
            assert_eq!(
                stats.revives,
                props["revives"].as_u64().map(|v| v as u32),
                "{id}/{mode}: revives"
            );
            assert_approx(
                stats.item_rarity,
                props["itemRarity"].as_f64(),
                &format!("{id}/{mode}: item_rarity"),
            );
            assert_approx(
                stats.pack_size,
                props["packSize"].as_f64(),
                &format!("{id}/{mode}: pack_size"),
            );
            assert_approx(
                stats.monster_rarity,
                props["monsterRarity"].as_f64(),
                &format!("{id}/{mode}: monster_rarity"),
            );
            assert_approx(
                stats.monster_effectiveness,
                props["monsterEffectiveness"].as_f64(),
                &format!("{id}/{mode}: monster_effectiveness"),
            );
            assert_approx(
                stats.waystone_drop_chance,
                props["waystoneDropChance"].as_f64(),
                &format!("{id}/{mode}: waystone_drop_chance"),
            );

            // Zero spurious property or instruction lines leaked into mods
            assert_eq!(
                parsed.mods.len(),
                expected_mods.len(),
                "{id}/{mode}: expected {} mods, got {} ({:?})",
                expected_mods.len(),
                parsed.mods.len(),
                parsed.mods.iter().map(|m| &m.text).collect::<Vec<_>>()
            );

            for (i, exp) in expected_mods.iter().enumerate() {
                let m = &parsed.mods[i];
                let exp_id = exp["statId"].as_str().unwrap();
                assert_eq!(
                    m.stat_id.as_deref(),
                    Some(exp_id),
                    "{id}/{mode}[{i}]: text='{}'",
                    m.text
                );
                assert_approx(
                    m.primary_value,
                    exp["value"].as_f64(),
                    &format!("{id}/{mode}[{i}] ({exp_id})"),
                );
                if let Some(neg) = exp["negated"].as_bool() {
                    assert_eq!(m.negated, neg, "{id}/{mode}[{i}] negated");
                }
                if mode == "plain" {
                    total_expected_instances += 1;
                    if m.stat_id.as_deref() == Some(exp_id) {
                        total_matched_instances += 1;
                    }
                }
            }
        }
    }

    assert_eq!(total_expected_instances, 56, "10 waystones must total 56 explicit instances");
    assert_eq!(total_matched_instances, 56, "56/56 waystone instances must match exactly");

    // Verify checked-in non_03_waystone_t15 has zero spurious unmatched property lines
    let existing32: Value =
        serde_json::from_str(include_str!("fixtures/poe2_v1_32_items.json")).unwrap();
    let non03 = existing32
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "non_03_waystone_t15")
        .unwrap();
    let mut parsed_non03 = parse_en(non03["clipboard"].as_str().unwrap());
    let old_matcher = StatMatcher::from_response(
        serde_json::from_str(include_str!("fixtures/poe2_v1_stats_slice.json")).unwrap(),
    );
    old_matcher.annotate_item(&mut parsed_non03);
    assert!(parsed_non03.waystone_stats.is_some());
    assert_eq!(parsed_non03.mods.len(), 4);
    assert!(
        parsed_non03.mods.iter().all(|m| m.stat_id.is_some()),
        "non_03_waystone_t15 must have 0 unmatched lines"
    );
}

#[test]
fn advanced_rare_public_regressions() {
    let matcher = load_matcher();
    let fx: Value = serde_json::from_str(CLIPBOARD_JSON).unwrap();
    let pub_reg = &fx["waystonePublicRegressions"];

    // Barren Resolve T15: revives 0, missing level, tier via base, IIR 26, pack 22, effectiveness 42, drop 100
    let mut br = parse_en(pub_reg["barrenResolveT15"].as_str().unwrap());
    matcher.annotate_item(&mut br);
    let ws = br.waystone_stats.as_ref().unwrap();
    assert_eq!(ws.tier, Some(15));
    assert_eq!(ws.monster_level, None);
    assert_eq!(ws.revives, Some(0));
    assert_eq!(ws.item_rarity, Some(26.0));
    assert_eq!(ws.pack_size, Some(22.0));
    assert_eq!(ws.monster_effectiveness, Some(42.0));
    assert_eq!(ws.waystone_drop_chance, Some(100.0));
    assert_eq!(br.mods.len(), 2);

    // Barren Frontier T15: revives 0, IIR 40, rarity 103, drop 120
    let mut bf = parse_en(pub_reg["barrenFrontierT15"].as_str().unwrap());
    matcher.annotate_item(&mut bf);
    let ws = bf.waystone_stats.as_ref().unwrap();
    assert_eq!(ws.tier, Some(15));
    assert_eq!(ws.revives, Some(0));
    assert_eq!(ws.item_rarity, Some(40.0));
    assert_eq!(ws.monster_rarity, Some(103.0));
    assert_eq!(ws.waystone_drop_chance, Some(120.0));
    assert_eq!(bf.mods.len(), 1);

    // Map8Mod Destructive: descending 29(30-25) roll + two separate stats under one header
    let mut m8 = parse_en(pub_reg["map8ModDestructive"].as_str().unwrap());
    matcher.annotate_item(&mut m8);
    assert_eq!(m8.mods.len(), 2);
    assert_eq!(m8.mods[0].stat_id.as_deref(), Some("explicit.stat_2753083623"));
    assert_eq!(m8.mods[0].primary_value, Some(29.0));
    assert_eq!(m8.mods[1].stat_id.as_deref(), Some("explicit.stat_57326096"));
    assert_eq!(m8.mods[1].primary_value, Some(22.0));

    // Legacy T1 Forsaken Bearings
    let legacy = parse_en(pub_reg["legacyT1ForsakenBearings"].as_str().unwrap());
    let lws = legacy.waystone_stats.as_ref().unwrap();
    assert_eq!(lws.tier, Some(1));
    assert_eq!(lws.pack_size, Some(12.0));
    assert_eq!(lws.magic_monsters, Some(30.0));
    assert_eq!(lws.rare_monsters, Some(28.0));

    // Tier precedence & level inference boundaries
    let level79 = parse_en(
        "Item Class: Waystones\nRarity: Normal\nWaystone\n--------\nMonster Level: 79\n--------\nItem Level: 82",
    );
    assert_eq!(level79.waystone_stats.as_ref().unwrap().tier, Some(15));

    let level80 = parse_en(
        "Item Class: Waystones\nRarity: Normal\nWaystone\n--------\nMonster Level: 80\n--------\nItem Level: 82",
    );
    assert_eq!(level80.waystone_stats.as_ref().unwrap().tier, Some(16));

    // Explicit tier beats Monster Level
    let explicit_wins = parse_en(
        "Item Class: Waystones\nRarity: Normal\nWaystone (Tier 14)\n--------\nWaystone Tier: 12\nMonster Level: 80",
    );
    assert_eq!(explicit_wins.waystone_stats.as_ref().unwrap().tier, Some(12));

    // Out-of-range Monster Level (85) does NOT clamp to a guessed tier; ilvl NEVER derives tier
    let out_of_range = parse_en(
        "Item Class: Waystones\nRarity: Normal\nWaystone\n--------\nMonster Level: 85\n--------\nItem Level: 79",
    );
    assert_eq!(out_of_range.waystone_stats.as_ref().unwrap().tier, None);

    let ilvl_only = parse_en(
        "Item Class: Waystones\nRarity: Normal\nWaystone\n--------\nItem Level: 79",
    );
    assert_eq!(
        ilvl_only.waystone_stats.as_ref().and_then(|w| w.tier),
        None,
        "never derive tier from Item Level"
    );

    // Abyss Tablet must NEVER be promoted into a Waystone
    let mut tab = parse_en(pub_reg["abyssTabletNegative"].as_str().unwrap());
    matcher.annotate_item(&mut tab);
    assert_ne!(tab.trade_category.as_deref(), Some("map.waystone"));
    assert_eq!(tab.waystone_stats.as_ref().and_then(|w| w.remaining_uses), Some(8));
    assert_eq!(tab.waystone_stats.as_ref().and_then(|w| w.tier), None);
}

#[test]
fn waystone_labels_are_disjoint() {
    // Disjoint single-field tests for every 3C row, mixed LF/CRLF, coalesced duplicates,
    // conflicting duplicate suppression, and unknown property staying out of mods.
    let all_fields = parse_en(
        "Item Class: Waystones\r\nRarity: Rare\r\nTest Stone\r\nWaystone (Tier 15)\r\n--------\r\n\
         Waystone Tier: 15\r\n\
         Monster Level: 79\r\n\
         Revives Available: 0\r\n\
         Item Rarity: +31% (augmented)\r\n\
         Pack Size: +18% (augmented)\r\n\
         Monster Rarity: +44% (augmented)\r\n\
         Monster Effectiveness: +19% (augmented)\r\n\
         Waystone Drop Chance: +95% (augmented)\r\n\
         Magic Monsters: +25% (augmented)\r\n\
         Rare Monsters: +35% (augmented)\r\n\
         Monster Magic Pack Size: +14% (augmented)\r\n\
         Delirious: 40%\r\n\
         Unknown Future Property: +12%\r\n\
         --------\r\nItem Level: 79",
    );
    let ws = all_fields.waystone_stats.as_ref().unwrap();
    assert_eq!(ws.tier, Some(15));
    assert_eq!(ws.monster_level, Some(79));
    assert_eq!(ws.revives, Some(0));
    assert_eq!(ws.item_rarity, Some(31.0));
    assert_eq!(ws.pack_size, Some(18.0));
    assert_eq!(ws.monster_rarity, Some(44.0));
    assert_eq!(ws.monster_effectiveness, Some(19.0));
    assert_eq!(ws.waystone_drop_chance, Some(95.0));
    assert_eq!(ws.magic_monsters, Some(25.0));
    assert_eq!(ws.rare_monsters, Some(35.0));
    assert_eq!(ws.monster_magic_pack_size, Some(14.0));
    assert_eq!(ws.delirious, Some(40.0));
    assert!(
        all_fields.mods.is_empty(),
        "Unknown property-shaped line must stay out of mods, got {:?}",
        all_fields.mods
    );

    // Identical repeat coalesces cleanly without ambiguity
    let repeat_same = parse_en(
        "Item Class: Waystones\nRarity: Rare\nSame Stone\nWaystone (Tier 15)\n--------\nItem Rarity: +20%\nItem Rarity: +20% (augmented)\nPack Size: +15%",
    );
    let ws_same = repeat_same.waystone_stats.as_ref().unwrap();
    assert_eq!(ws_same.item_rarity, Some(20.0));
    assert!(ws_same.ambiguous_fields.is_empty());

    // Conflicting repeat suppresses ONLY that field and flags it in ambiguous_fields
    let conflict = parse_en(
        "Item Class: Waystones\nRarity: Rare\nConflict Stone\nWaystone (Tier 15)\n--------\nItem Rarity: +20%\nItem Rarity: +35%\nPack Size: +15%",
    );
    let ws_conf = conflict.waystone_stats.as_ref().unwrap();
    assert_eq!(ws_conf.item_rarity, None);
    assert_eq!(ws_conf.pack_size, Some(15.0));
    assert!(ws_conf.ambiguous_fields.iter().any(|f| f == "itemRarity"));
}

#[test]
fn waystone_special_domain_matrix() {
    let matcher = load_matcher();
    let special_clip = "Item Class: Waystones\nRarity: Rare\nAbyssal Delirium Stone\nWaystone (Tier 15)\n--------\nMonster Level: 79\nRevives Available: 0\nWaystone Drop Chance: +80% (augmented)\n--------\nItem Level: 79\n--------\nPlayers in Area are 40% Delirious (enchant)\n--------\n22% increased Monster Damage (implicit)\n--------\nMap is overrun by the Abyssal (desecrated)\nDelirium Fog in Map applies 35% increased Deliriousness to Players\nDelirious Monsters Killed in Map provide 25% increased Reward Progress\nPlayers are Marked for Death for 10 seconds\nafter killing a Rare or Unique monster\nPlayers and their Minions deal no damage for 3 out of every 10 seconds\nRare Monsters have 2 additional Modifiers\nMonsters inflict 3 Grasping Vines on Hit\nNatural Rare Monsters in Area have 2 extra Abyssal Modifiers\nPlayers are haunted by an experimental future mechanic\n--------\nCorrupted";

    let mut item = parse_en(special_clip);
    matcher.annotate_item(&mut item);

    let ids: Vec<Option<&str>> = item.mods.iter().map(|m| m.stat_id.as_deref()).collect();
    assert!(ids.contains(&Some("enchant.stat_1715784068")), "Delirious enchant: {ids:?}");
    assert!(ids.contains(&Some("implicit.stat_1890519597")), "Implicit Monster Damage: {ids:?}");
    assert!(ids.contains(&Some("desecrated.stat_2741291867")), "Desecrated Overrun: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_1769611692")), "Fog effect: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_3428124128")), "Reward progress: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_436406826")), "Joined 2-line Marked for Death: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_2408625104")), "Fixed 3/10 seconds: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_2550456553")), "Plural Modifiers: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_1751584857")), "Plural Grasping Vines: {ids:?}");
    assert!(ids.contains(&Some("explicit.stat_1168851547")), "Plural Abyssal Modifiers: {ids:?}");

    // Real unsupported stat must remain genuinely unmatched (None)
    let unknown = item
        .mods
        .iter()
        .find(|m| m.text.contains("experimental future mechanic"))
        .expect("unknown mechanic preserved");
    assert_eq!(unknown.stat_id, None);

    // Explicit Overrun domain stays explicit (not desecrated)
    let mut exp_overrun = parse_en(
        "Item Class: Waystones\nRarity: Rare\nExplicit Overrun\nWaystone (Tier 15)\n--------\nMap is overrun by the Abyssal",
    );
    matcher.annotate_item(&mut exp_overrun);
    assert_eq!(
        exp_overrun.mods[0].stat_id.as_deref(),
        Some("explicit.stat_2741291867")
    );

    // Verify all 4 newly added danger IDs + positive cooldown inverse rejection
    let svc = WaystoneService::new(temp_test_dir("ws_danger")).unwrap();
    let catalog = svc.load_catalog();
    let mut danger_ws = parse_en(
        "Item Class: Waystones\nRarity: Rare\nDanger Check\nWaystone (Tier 15)\n--------\n\
         Monsters are Evasive\n\
         Monsters are Armoured\n\
         Monster have 107% increased Elemental Ailment Application\n\
         Players have 25% less Cooldown Recovery Rate",
    );
    matcher.annotate_item(&mut danger_ws);
    let report = detect_dangerous_waystone_mods(&danger_ws, &catalog);
    let matched_ids: HashSet<&str> = report.matches.iter().map(|m| m.mod_id.as_str()).collect();
    for required in [
        "monster_evasive",
        "monster_armoured",
        "elemental_ailment_application",
        "less_cooldown_recovery",
    ] {
        assert!(
            matched_ids.contains(required),
            "Missing danger def {required}; got {matched_ids:?}"
        );
    }

    // Positive cooldown recovery inverse must NOT trigger less_cooldown_recovery danger
    let mut positive_cd = parse_en(
        "Item Class: Waystones\nRarity: Rare\nSafe Cooldown\nWaystone (Tier 15)\n--------\n\
         Players have 20% more Cooldown Recovery Rate",
    );
    matcher.annotate_item(&mut positive_cd);
    let pos_report = detect_dangerous_waystone_mods(&positive_cd, &catalog);
    assert!(
        !pos_report
            .matches
            .iter()
            .any(|m| m.mod_id == "less_cooldown_recovery"),
        "Positive cooldown recovery must never warn as less_cooldown_recovery"
    );
}

#[test]
fn map_filter_snapshot_round_trip() {
    let matcher = load_matcher();
    let fx: Value = serde_json::from_str(CLIPBOARD_JSON).unwrap();
    let stained = fx["waystones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == "14fff1ce")
        .unwrap();
    let mut parsed = parse_en(stained["plain"].as_str().unwrap());
    matcher.annotate_item(&mut parsed);

    let filters = PriceCheckFilterState {
        min_waystone_tier: Some(16),
        max_waystone_tier: Some(16),
        min_waystone_revives: Some(0),
        max_waystone_revives: Some(0),
        min_waystone_iir: Some(13.0),
        max_waystone_iir: Some(13.0),
        min_waystone_pack_size: Some(21.0),
        max_waystone_pack_size: Some(21.0),
        min_waystone_monster_rarity: Some(23.0),
        max_waystone_monster_rarity: Some(23.0),
        min_waystone_monster_effectiveness: Some(16.0),
        max_waystone_monster_effectiveness: Some(16.0),
        min_waystone_drop_chance: Some(90.0),
        max_waystone_drop_chance: Some(90.0),
        ..Default::default()
    };
    validate_waystone_map_filters(&filters).expect("valid exact 7-field filters");

    let req = PriceCheckSearchRequest {
        league: "Conquerors of Wraeclast".into(),
        parsed_item: parsed.clone(),
        filters: filters.clone(),
        save_history: false,
        source_locale: ClientLocale::En,
    };
    let payload = build_trade2_search_payload_with_schema(
        &req,
        false,
        MiscFilterSchemaKeys::default(),
    );

    let expected_map_filters = json!({
        "map_tier": { "min": 16, "max": 16 },
        "map_revives": { "min": 0, "max": 0 },
        "map_iir": { "min": 13, "max": 13 },
        "map_packsize": { "min": 21, "max": 21 },
        "map_rare_monsters": { "min": 23, "max": 23 },
        "map_magic_monsters": { "min": 16, "max": 16 },
        "map_bonus": { "min": 90, "max": 90 }
    });
    assert_eq!(
        payload["query"]["filters"]["map_filters"]["filters"],
        expected_map_filters,
        "Canonical 7-field exact map_filters mismatch"
    );
    assert!(
        payload["query"].get("name").is_none(),
        "Rare Waystone must never emit query.name"
    );
    assert!(
        payload["query"]["filters"]["map_filters"]["filters"]
            .get("ultimatum_hint")
            .is_none()
    );

    // Inverted bounds & NaN / negative rejected before dispatch
    let inverted = PriceCheckFilterState {
        min_waystone_iir: Some(40.0),
        max_waystone_iir: Some(10.0),
        ..Default::default()
    };
    assert!(validate_waystone_map_filters(&inverted).is_err());

    let neg = PriceCheckFilterState {
        min_waystone_pack_size: Some(-5.0),
        ..Default::default()
    };
    assert!(validate_waystone_map_filters(&neg).is_err());

    let nan_f = PriceCheckFilterState {
        min_waystone_drop_chance: Some(f64::NAN),
        ..Default::default()
    };
    assert!(validate_waystone_map_filters(&nan_f).is_err());

    // Empty map_filters omitted cleanly when all Waystone bounds disabled
    let empty_req = PriceCheckSearchRequest {
        league: "Conquerors of Wraeclast".into(),
        parsed_item: parsed,
        filters: PriceCheckFilterState::default(),
        save_history: false,
        source_locale: ClientLocale::En,
    };
    let empty_payload = build_trade2_search_payload_with_schema(
        &empty_req,
        false,
        MiscFilterSchemaKeys::default(),
    );
    assert!(empty_payload["query"]["filters"].get("map_filters").is_none());
}

#[test]
fn trade_url_and_regex_parity() {
    let payload = json!({
        "query": {
            "status": { "option": "available" },
            "stats": [{ "type": "and", "filters": [{ "id": "enchant.stat_2954116742|40985" }] }],
            "filters": {
                "map_filters": { "filters": { "map_revives": { "min": 0, "max": 0 } } }
            }
        },
        "sort": { "price": "asc" }
    });
    let raw_json = serde_json::to_string(&payload).unwrap();
    let url = build_trade2_query_url_for_origin(
        "https://de.pathofexile.com",
        "Conquerors of Wraeclast",
        &raw_json,
    );
    assert!(url.starts_with("https://de.pathofexile.com/trade2/search/poe2/Conquerors%20of%20Wraeclast?q="));
    validate_trade2_browser_url(&url).expect("approved localized origin URL passes");
    assert!(
        url.contains("40985"),
        "pipe option ID must survive query encoding"
    );

    // Reject unapproved host, port, credentials, HTTP, traversal
    assert!(validate_trade2_browser_url("http://www.pathofexile.com/trade2/search/poe2/Test").is_err());
    assert!(validate_trade2_browser_url("https://www.pathofexile.com:8443/trade2/search/poe2/Test").is_err());
    assert!(validate_trade2_browser_url("https://evil.example/trade2/search/poe2/Test").is_err());
    assert!(validate_trade2_browser_url("https://www.pathofexile.com/trade2/../login").is_err());

    // Waystone stash regex disambiguates Item Rarity vs Monster Rarity, Pack Size vs Magic Pack Size,
    // enforces 250-char budget, and warns for non-English game language
    let svc = WaystoneService::new(temp_test_dir("ws_regex")).unwrap();
    let catalog = svc.load_catalog();
    let compiled = compile_waystone_regex_for_locale(
        &catalog,
        &WaystoneRegexSelection {
            avoid_mod_ids: vec!["monster_evasive".into(), "monster_armoured".into()],
            want_mod_ids: vec![],
            min_iir: Some(30),
            min_pack_size: Some(15),
            min_waystone_chance: Some(80),
            custom_exclude: String::new(),
            custom_include: String::new(),
            ..Default::default()
        },
        None,
    );
    assert!(!compiled.exceeds_limit);
    assert!(compiled.char_count <= 250);
    let iir_clause = compiled
        .numeric_clauses
        .iter()
        .find(|c| c.contains("item rarity"))
        .expect("item rarity clause");
    let iir_re = regex::Regex::new(&format!("(?i){}", iir_clause.trim_matches('"'))).unwrap();
    assert!(iir_re.is_match("Item Rarity: +35%"));
    assert!(!iir_re.is_match("Monster Rarity: +95%"));

    let pack_clause = compiled
        .numeric_clauses
        .iter()
        .find(|c| c.contains("pack size"))
        .expect("pack size clause");
    let pack_re = regex::Regex::new(&format!("(?i){}", pack_clause.trim_matches('"'))).unwrap();
    assert!(pack_re.is_match("Pack Size: +20%"));
    assert!(pack_re.is_match("Monster Pack Size: +20%"));
    assert!(!pack_re.is_match("Monster Magic Pack Size: +20%"));

    let de_warn = compile_waystone_regex_for_locale(
        &catalog,
        &WaystoneRegexSelection {
            avoid_mod_ids: vec!["monster_evasive".into()],
            ..Default::default()
        },
        Some("de"),
    );
    assert!(de_warn.warning.is_some(), "Non-English locale must warn on English stash regex");
}

// ===========================================================================
// P2 · Unique Corpus & Reminder Safety (3 required test suites)
// ===========================================================================

#[test]
fn unique_listing_truth() {
    let matcher = load_matcher();
    let fx: Value = serde_json::from_str(CLIPBOARD_JSON).unwrap();
    let uniques = fx["uniques"].as_array().unwrap();
    assert_eq!(uniques.len(), 17);

    let mut total_expected_mods = 0usize;
    let mut total_matched_mods = 0usize;
    let mut total_lore_lines = 0usize;

    for u in uniques {
        let name = u["name"].as_str().unwrap();
        let clip = u["clipboard"].as_str().unwrap();
        let expected_mods = u["expectedMods"].as_array().unwrap();
        let expected_flavour: Vec<&str> = u["flavourLines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();

        let mut parsed = parse_en(clip);
        matcher.annotate_item(&mut parsed);

        assert_eq!(parsed.rarity, "Unique", "{name}: rarity");
        assert_eq!(
            parsed.corrupted,
            u["corrupted"].as_bool().unwrap(),
            "{name}: corrupted"
        );
        assert_eq!(
            parsed.flavour_text.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            expected_flavour,
            "{name}: ordered flavourText mismatch"
        );
        total_lore_lines += parsed.flavour_text.len();

        // Sacred Flame also grants levelled skill `skill.purity_of_fire` (separate from 62 domain mods)
        let domain_mods: Vec<_> = parsed
            .mods
            .iter()
            .filter(|m| m.stat_id.as_deref() != Some("skill.purity_of_fire"))
            .collect();

        assert_eq!(
            domain_mods.len(),
            expected_mods.len(),
            "{name}: expected {} domain mods, got {} ({:?})",
            expected_mods.len(),
            domain_mods.len(),
            domain_mods.iter().map(|m| (&m.group, &m.text, &m.stat_id)).collect::<Vec<_>>()
        );

        for (i, exp) in expected_mods.iter().enumerate() {
            let m = domain_mods[i];
            let exp_id = exp["statId"].as_str().unwrap();
            let exp_grp = exp["group"].as_str().unwrap();
            total_expected_mods += 1;
            assert_eq!(m.stat_id.as_deref(), Some(exp_id), "{name}[{i}]: text='{}'", m.text);
            assert_eq!(m.group, exp_grp, "{name}[{i}]: group");
            assert_approx(m.primary_value, exp["value"].as_f64(), &format!("{name}[{i}]"));
            if let Some(neg) = exp["negated"].as_bool() {
                assert_eq!(m.negated, neg, "{name}[{i}] negated");
            }
            if m.stat_id.as_deref() == Some(exp_id) {
                total_matched_mods += 1;
            }
        }

        if let Some(skill_id) = u["grantedSkillId"].as_str() {
            let sm = parsed
                .mods
                .iter()
                .find(|m| m.stat_id.as_deref() == Some(skill_id))
                .unwrap_or_else(|| panic!("{name}: missing {skill_id}"));
            assert_approx(sm.primary_value, u["grantedSkillLevel"].as_f64(), name);
        }
        if let Some(unlevelled) = u["grantedSkillUnlevelled"].as_str() {
            assert!(
                parsed.granted_skills.iter().any(|s| s.contains(unlevelled)),
                "{name}: expected tooltip granted skill '{unlevelled}'"
            );
            assert!(
                !parsed.mods.iter().any(|m| m.text.contains(unlevelled)),
                "{name}: unlevelled grant '{unlevelled}' must not leak as unmatched affix"
            );
        }
    }

    assert_eq!(total_expected_mods, 62, "17 uniques must cover all 62 domain instances");
    assert_eq!(total_matched_mods, 62, "62/62 = 100% unique mod match accuracy");
    assert_eq!(total_lore_lines, 39, "All 39 ordered lore lines must match");

    // Headhunter 20s negative control must NOT match explicit.stat_2913235441 (60s literal)
    let mut hh_20s = parse_en(
        "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nWhen you kill a Rare monster, you gain its Modifiers for 20 seconds",
    );
    matcher.annotate_item(&mut hh_20s);
    assert_ne!(
        hh_20s.mods[0].stat_id.as_deref(),
        Some("explicit.stat_2913235441"),
        "Synthetic 20s Headhunter line must not match 60s literal stat"
    );
}

#[test]
fn paired_plain_and_advanced_semantics() {
    let matcher = load_matcher();

    // Paired plain vs advanced Headhunter WITH short reminder, multi-line nested reminder,
    // fullwidth reminder, blank lines, attribution without dash, and Note/Twice Corrupted footers
    let plain = "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\nHas 1 Charm Slot (implicit)\n21% increased Stun Threshold (implicit)\n--------\n+53 to maximum Life\n+17 to Strength\n+10 to Dexterity\nWhen you kill a Rare monster, you gain its Modifiers for 60 seconds\n--------\n\"A man's soul rules from a myriad of small kingdoms.\"\nLavianga, Advisor to Kaom\n--------\nTwice Corrupted\n--------\nNote: ~price 45 divine";

    let advanced = "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\n{ Implicit Modifier }\nHas 1 Charm Slot (implicit)\n{ Implicit Modifier }\n21(15-25)% increased Stun Threshold (implicit)\n(Stun Threshold determines how hard it is to stun you)\n--------\n{ Unique Modifier }\n+53(40-60) to maximum Life\n{ Unique Modifier }\n+17(15-25) to Strength\n{ Unique Modifier }\n+10(10-20) to Dexterity\n{ Unique Modifier }\nWhen you kill a Rare monster, you gain its Modifiers for 60 seconds\n(Short note)\n(Nested (reminder) spanning\ntwo lines with 60 numbers)\n（全角リマインダー）\n--------\n\"A man's soul rules from a myriad of small kingdoms.\"\nLavianga, Advisor to Kaom\n--------\nTwice Corrupted\n--------\nNote: ~price 45 divine";

    let mut p = parse_en(plain);
    let mut a = parse_en(advanced);
    matcher.annotate_item(&mut p);
    matcher.annotate_item(&mut a);

    assert_eq!(p.mods.len(), a.mods.len());
    for (pm, am) in p.mods.iter().zip(a.mods.iter()) {
        assert_eq!(pm.stat_id, am.stat_id);
        assert_eq!(pm.primary_value, am.primary_value);
        assert_eq!(pm.group, am.group);
    }
    assert_eq!(p.flavour_text, a.flavour_text);
    assert!(p.corrupted && p.twice_corrupted);
    assert!(a.corrupted && a.twice_corrupted);
    assert_eq!(p.note.as_deref(), Some("~price 45 divine"));
    assert_eq!(a.note.as_deref(), Some("~price 45 divine"));

    // Unclosed / malformed parenthesis MUST NOT swallow subsequent valid roll
    let mut malformed = parse_en(
        "Item Class: Rings\nRarity: Unique\nDream Fragments\nSapphire Ring\n--------\n(Unclosed reminder line\n+26% to Cold Resistance (implicit)\n13% increased maximum Mana",
    );
    matcher.annotate_item(&mut malformed);
    assert!(
        malformed
            .mods
            .iter()
            .any(|m| m.stat_id.as_deref() == Some("implicit.stat_4220027924")),
        "Unclosed reminder must roll back at barrier and never swallow valid mod"
    );

    // Novel unsupported mechanic in terminal section must NOT be silently hidden as lore
    let mut novel = parse_en(
        "Item Class: Rings\nRarity: Unique\nFuture Ring\nRing\n--------\n+15% to Fire Resistance\n--------\nTriggers +25% Resonance Pulse on Critical Hit",
    );
    matcher.annotate_item(&mut novel);
    assert!(
        novel
            .mods
            .iter()
            .any(|m| m.text.contains("Resonance Pulse") && m.stat_id.is_none()),
        "Real unsupported signed mechanic must stay visible as unmatched"
    );

    // Status footers: Mirrored, Sanctified, Foil
    let footer_item = parse_en(
        "Item Class: Rings\nRarity: Unique\nKalandra's Touch\nRing\n--------\nReflects opposite Ring\n--------\nMirrored\nSanctified\nFoil Unique",
    );
    assert!(footer_item.mirrored);
    assert!(footer_item.properties.iter().any(|p| p == "Sanctified"));
    assert_eq!(footer_item.mods.len(), 1);
}

#[test]
fn template_slots_and_options() {
    let matcher = load_matcher();

    // Sidekick Megalomaniac `{ Enhancement }` + empty `()` + `— Unscalable Value` -> enchant group wins over explicit
    let mut mega = parse_en(
        "Item Class: Jewels\nRarity: Unique\nMegalomaniac\nDiamond\n--------\nItem Level: 82\n--------\n{ Enhancement }\nAllocates Incendiary () — Unscalable Value\n{ Enhancement }\nAllocates Exposed to the Storm () — Unscalable Value\n--------\nAmbition knows no ceiling.\n--------\nCorrupted",
    );
    matcher.annotate_item(&mut mega);
    assert_eq!(mega.mods.len(), 2, "Megalomaniac mods: {:?}", mega.mods);
    assert_eq!(mega.mods[0].group, "enchant");
    assert_eq!(mega.mods[0].stat_id.as_deref(), Some("enchant.stat_2954116742|62310"));
    assert_eq!(mega.mods[1].group, "enchant");
    assert_eq!(mega.mods[1].stat_id.as_deref(), Some("enchant.stat_2954116742|40990"));

    // Arbitrary trailing `()` WITHOUT `Unscalable Value` marker must NOT be blindly stripped
    let mut no_unscalable_marker = parse_en(
        "Item Class: Jewels\nRarity: Unique\nMegalomaniac\nDiamond\n--------\n{ Enhancement }\nAllocates Exposed to the Storm ()",
    );
    matcher.annotate_item(&mut no_unscalable_marker);
    assert_eq!(no_unscalable_marker.mods[0].stat_id, None);

    // Plural 3 Charm Slots matches singular catalog template
    let mut charms = parse_en(
        "Item Class: Belts\nRarity: Unique\nTest Belt\nUtility Belt\n--------\nHas 3 Charm Slots (implicit)",
    );
    matcher.annotate_item(&mut charms);
    assert_eq!(charms.mods[0].stat_id.as_deref(), Some("implicit.stat_1416292992"));
    assert_eq!(charms.mods[0].primary_value, Some(3.0));

    // Pillar wrong denominator (per 20 Strength) MUST NOT match per 10 Strength
    let mut wrong_pillar = parse_en(
        "Item Class: Quarterstaves\nRarity: Unique\nFake Pillar\nLong Quarterstaff\n--------\n10% increased Weapon Damage per 20 Strength",
    );
    matcher.annotate_item(&mut wrong_pillar);
    assert_ne!(
        wrong_pillar.mods[0].stat_id.as_deref(),
        Some("explicit.stat_1791136590")
    );

    // Unlevelled explicit Purity of Fire stays distinct from levelled skill.purity_of_fire
    let mut unlevelled_pof = parse_en(
        "Item Class: Sceptres\nRarity: Unique\nSacred Flame\nShrine Sceptre\n--------\nGrants Skill: Purity of Fire",
    );
    matcher.annotate_item(&mut unlevelled_pof);
    assert!(
        unlevelled_pof
            .mods
            .iter()
            .any(|m| m.stat_id.as_deref() == Some("explicit.stat_1523029617")),
        "Expected explicit.stat_1523029617, got {:?}",
        unlevelled_pof.mods
    );

    // 3-line controls (258955603 & 1811098987) and 4-line control (1580426064)
    let mut multi = parse_en(
        "Item Class: Body Armours\nRarity: Unique\nMultiline Control\nGrand Regalia\n--------\n\
         Alternating every 5 seconds:\n\
         Take 12% more Damage from Hits\n\
         Take 18% more Damage over time\n\
         Engage applies Parried on Hit while in Off-hand\n\
         Hits do not remove the Parried Debuff while in your Main Hand\n\
         All Hits count as Consuming the Parried Debuff while in your Main Hand\n\
         Cannot use Life Flasks\n\
         Non-Unique Life Flasks apply their Effects constantly\n\
         Recovery from Life Flasks cannot be Instant\n\
         Recovery from your Life Flasks cannot be applied to anything other than you",
    );
    matcher.annotate_item(&mut multi);
    assert_eq!(multi.mods.len(), 3, "3 multi-line templates should merge cleanly: {:?}", multi.mods);
    assert_eq!(multi.mods[0].stat_id.as_deref(), Some("explicit.stat_258955603"));
    assert_eq!(multi.mods[1].stat_id.as_deref(), Some("explicit.stat_1811098987"));
    assert_eq!(multi.mods[2].stat_id.as_deref(), Some("explicit.stat_1580426064"));

    // Veiled Desecrated Prefix/Suffix placeholders are treated as state, never bogus rolls
    let mut veiled = parse_en(
        "Item Class: Jewels\nRarity: Unique\nHeart of the Well\nDiamond\n--------\nDesecrated Prefix\nDesecrated Suffix",
    );
    matcher.annotate_item(&mut veiled);
    assert!(veiled.mods.is_empty(), "Veiled placeholders must not become unmatched rolls");
}

// ===========================================================================
// P3 · Icon Coverage, Provider & Cache (3 required test suites)
// ===========================================================================

#[test]
fn candidate_census_no_wrong_art() {
    let idx = load_items_index();
    let fx: Value = serde_json::from_str(ICONS_JSON).unwrap();

    // Sentinel & legacy classification
    assert!(is_provider_sentinel_unique("INCOMPLETE"));
    assert!(!is_provider_sentinel_unique("Headhunter"));
    assert!(is_legacy_discriminator(Some("legacy")));
    assert!(!is_legacy_discriminator(None));

    // Current-league eligible multi-base census: exact 68 bases / 178 pairs
    let eligible = idx.multi_candidate_bases(false);
    let total_pairs: usize = eligible.values().map(|v| v.len()).sum();
    assert_eq!(eligible.len(), fx["census"]["eligibleCurrentLeagueBases"].as_u64().unwrap() as usize);
    assert_eq!(total_pairs, fx["census"]["eligibleCurrentLeaguePairs"].as_u64().unwrap() as usize);

    // Assert every per-base count from §1
    for (base, count_val) in fx["perBaseEligibleCounts"].as_object().unwrap() {
        let cands = idx.uniques_for_base_type_in_league(base, "Conquerors of Wraeclast");
        assert_eq!(
            cands.len(),
            count_val.as_u64().unwrap() as usize,
            "Base '{base}' candidate count mismatch"
        );
        // Every single one of the 178 eligible pairs must have an allowlist-approved remote source!
        for c in &cands {
            let urls = resolve_ordered_unique_icon_urls(
                &c.name,
                &c.base_type,
                c.disc.as_deref(),
                &HashMap::new(),
                &HashMap::new(),
                &HashMap::new(),
                &HashMap::new(),
                &HashMap::new(),
            );
            assert!(
                !urls.is_empty(),
                "Eligible pair ('{}', '{}') missing manifest/pinned remote icon URL!",
                c.name,
                c.base_type
            );
        }
    }

    // Singletons & empty bases must NOT manufacture multi-base choices
    assert_eq!(idx.uniques_for_base_type_in_league("Emerald", "Conquerors of Wraeclast").len(), 1);
    assert_eq!(idx.uniques_for_base_type_in_league("Leather Belt", "Conquerors of Wraeclast").len(), 0);
    assert_eq!(idx.uniques_for_base_type_in_league("Onyx Amulet", "Conquerors of Wraeclast").len(), 0);

    // Sentinel-inflated sword/spear/dagger bases must not be multi-base
    for base in fx["sentinelExcludedBases"].as_array().unwrap() {
        let b = base.as_str().unwrap();
        assert!(
            idx.uniques_for_base_type_in_league(b, "Conquerors of Wraeclast").len() <= 1,
            "INCOMPLETE sentinel leaked into base '{b}'"
        );
    }

    // Grand Spectrum color pins override inconsistent Scout Emerald-on-Ruby row!
    let bad_url = fx["inconsistentUpstreamScoutRow"]["iconUrl"].as_str().unwrap();
    assert!(is_inconsistent_upstream_icon("grand spectrum", "ruby", bad_url));
    let mut bad_scout = HashMap::new();
    bad_scout.insert(("grand spectrum".into(), "ruby".into()), bad_url.to_string());
    for (color, exp_url) in fx["grandSpectrumPins"].as_object().unwrap() {
        let urls = resolve_ordered_unique_icon_urls(
            "Grand Spectrum",
            color,
            None,
            &HashMap::new(),
            &bad_scout,
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert_eq!(urls[0], exp_url.as_str().unwrap());
        assert!(!urls.iter().any(|u| u == bad_url));
        assert!(pinned_variant_icon_urls("grand spectrum", &color.to_lowercase()).is_some());
    }

    // Missing-from-Scout verified CDN fallbacks
    for row in fx["missingFromScoutFallbackNames"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let base = row["baseType"].as_str().unwrap();
        let exp = row["expectedUrl"].as_str().unwrap();
        let urls = lookup_manifest_icon_urls(name, base, None);
        assert_eq!(urls.first().map(String::as_str), Some(exp), "{name} ({base})");
    }

    // NFC, curly apostrophes, dash variants & art-only base aliases
    assert_eq!(
        normalize_unique_lookup_key("  Xoph\u{2019}s\u{00A0}Blood "),
        "xoph's blood"
    );
    for a in fx["artAliasCases"].as_array().unwrap() {
        let inp = a["input"].as_str().unwrap().to_lowercase();
        let exp = a["expectedAlias"].as_str().unwrap();
        assert_eq!(reviewed_base_art_alias(&inp).as_deref(), Some(exp));
    }
}

#[test]
fn warm_is_progressive_and_lossless() {
    let dir = temp_test_dir("icons_db");
    let db_path = dir.join("exilevault2.db");
    let db = Database::open(&db_path).expect("open v11 db");

    // Harvest an unpriced identified Unique listing directly from raw Trade2 JSON (`frameType: 3`)
    let identified_entry = json!({
        "item": {
            "identified": true,
            "frameType": 3,
            "name": "Palm of the Dreamer",
            "baseType": "Shrine Sceptre",
            "icon": "https://web.poecdn.com/gen/image/WzI1LDE0LHsiZiI6IjJESXRlbXMvV2VhcG9ucy9PbmVIYW5kV2VhcG9ucy9TY2VwdGVycy9VbmlxdWVzL09wZW5QYWxtT2ZUaGVEcmVhbWVyIn1d/abc123/OpenPalm.png"
        }
    });
    let harvested =
        extract_identified_unique_icon_from_trade_entry(&identified_entry)
            .expect("must harvest identified unique icon even with no price");
    assert_eq!(harvested.name, "Palm of the Dreamer");

    // Unidentified listing MUST be rejected by harvester
    let unid_entry = json!({
        "item": {
            "identified": false,
            "frameType": 3,
            "name": "",
            "baseType": "Diamond",
            "icon": "https://web.poecdn.com/gen/image/test/Unid.png"
        }
    });
    assert!(extract_identified_unique_icon_from_trade_entry(&unid_entry).is_none());

    persist_unique_icon_observations(
        &db,
        "poe2",
        ClientLocale::En,
        std::slice::from_ref(&harvested),
        "trade2_harvest",
    );
    drop(db);

    // Reopen fresh DB handle and verify icon survives restart independently of price_check_history
    let db2 = Database::open(&db_path).expect("reopen db");
    let persisted = load_all_persisted_icons(&db2, "poe2", ClientLocale::En);
    let urls = resolve_ordered_unique_icon_urls(
        "Palm of the Dreamer",
        "Shrine Sceptre",
        None,
        &persisted,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(urls.contains(&harvested.icon_url));

    // Also verify unrelated catalog writes never wipe unique-icons shards
    let dummy_triple = TradeStaticCacheRecord {
        endpoint_key: static_endpoint_key(ClientLocale::En, "stats"),
        league: TRADE_STATIC_CACHE_VERSION.to_string(),
        fetched_at: 1_700_000_000,
        payload_json: STATS_JSON.to_string(),
    };
    db2.upsert_trade_static_cache(&dummy_triple).unwrap();
    let persisted_after = load_all_persisted_icons(&db2, "poe2", ClientLocale::En);
    assert_eq!(persisted_after.len(), persisted.len());

    // Zero-price valid HarvestedUniqueIcon persists cleanly
    persist_unique_icon_observations(
        &db2,
        "poe2",
        ClientLocale::En,
        &[HarvestedUniqueIcon {
            name: "Forbidden Gaze".into(),
            base_type: "Chain Tiara".into(),
            disc: None,
            shard: "armour".into(),
            icon_url: "https://cdn.poe2db.tw/image/Art/2DItems/Armours/Helmets/Uniques/ForbiddenGaze.webp".into(),
        }],
        "scout",
    );
    assert!(load_all_persisted_icons(&db2, "poe2", ClientLocale::En).len() >= 2);
}

#[test]
fn asset_failure_chain() {
    // Allowlist & protocol hardening
    assert!(normalize_and_validate_asset_url("https://web.poecdn.com/gen/image/test.png").is_ok());
    assert!(normalize_and_validate_asset_url("https://cdn.poe2db.tw/image/test.webp").is_ok());
    assert!(normalize_and_validate_asset_url("http://web.poecdn.com/gen/image/test.png").is_err());
    assert!(normalize_and_validate_asset_url("https://evil.example/img.png").is_err());
    assert!(normalize_and_validate_asset_url("https://user:pass@web.poecdn.com/img.png").is_err());

    // Redirect hop cap (max 3 hops) + unapproved redirect + HTTPS->HTTP downgrade rejection
    assert!(validate_asset_redirect_hop(0, "https://cdn.poe2db.tw/ok.webp").is_ok());
    assert!(validate_asset_redirect_hop(2, "https://web.poecdn.com/ok.png").is_ok());
    assert!(validate_asset_redirect_hop(3, "https://web.poecdn.com/too_many.png").is_err());
    assert!(validate_asset_redirect_hop(0, "http://web.poecdn.com/downgrade.png").is_err());
    assert!(validate_asset_redirect_hop(0, "https://evil.example/bounce.png").is_err());

    // Payload signature verification: accept full valid PNG/WebP, reject truncated 12-byte stubs, HTML 200, SVG, empty
    let valid_png = include_bytes!("../icons/32x32.png");
    assert_eq!(validate_image_payload(valid_png, None).unwrap().1, "image/png");
    let valid_webp = include_bytes!("../../src/assets/poe2-ui/app-logo.webp");
    assert_eq!(validate_image_payload(valid_webp, None).unwrap().1, "image/webp");
    // Truncated 12-byte stubs MUST be rejected!
    let truncated_png = [0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    assert!(validate_image_payload(&truncated_png, Some("image/png")).is_err());
    let truncated_webp = [b'R', b'I', b'F', b'F', 12, 0, 0, 0, b'W', b'E', b'B', b'P'];
    assert!(validate_image_payload(&truncated_webp, Some("image/webp")).is_err());
    assert!(validate_image_payload(b"<!DOCTYPE html><html>blocked</html>", Some("text/html")).is_err());
    assert!(validate_image_payload(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>", Some("image/svg+xml")).is_err());
    assert!(validate_image_payload(&[], None).is_err());
}

// ===========================================================================
// P4 · Whisper Language, Direction & False Positives (2 required test suites)
// ===========================================================================

#[test]
fn trade_locale_grid() {
    let fx: Value = serde_json::from_str(CLIENT_LOG_JSON).unwrap();
    let grid = fx["whisperGrid"].as_array().unwrap();
    assert_eq!(grid.len(), 12, "Must record all 12 requested locales");

    let mut supported_locales = 0usize;
    let mut deficit_locales = 0usize;

    for loc_entry in grid {
        let loc = loc_entry["locale"].as_str().unwrap();
        let status = loc_entry["status"].as_str().unwrap();
        if status == "unavailable_evidence_deficit" {
            deficit_locales += 1;
            assert!(loc == "tr" || loc == "zh-CN");
            continue;
        }
        supported_locales += 1;
        for case in loc_entry["cases"].as_array().unwrap() {
            let line = case["line"].as_str().unwrap();
            let exp = &case["expected"];
            let ev = parse_client_log_line(line, &[])
                .unwrap_or_else(|| panic!("{loc}/{} failed to parse: {line}", case["kind"]));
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
                    ..
                } => {
                    assert_eq!(direction.as_str(), exp["direction"].as_str().unwrap(), "{loc}");
                    assert_eq!(guild.as_deref().unwrap_or(""), exp["guild"].as_str().unwrap(), "{loc}");
                    assert_eq!(player_name, exp["playerName"].as_str().unwrap(), "{loc}");
                    assert_eq!(item_name, exp["itemName"].as_str().unwrap(), "{loc}");
                    assert_approx(price_amount, exp["priceAmount"].as_f64(), loc);
                    assert_eq!(price_currency.as_deref().unwrap_or(""), exp["priceCurrency"].as_str().unwrap(), "{loc}");
                    assert_eq!(league.as_deref().unwrap_or(""), exp["league"].as_str().unwrap(), "{loc}");
                    assert_eq!(stash_tab.as_deref().unwrap_or(""), exp["stashTab"].as_str().unwrap(), "{loc}");
                    assert_eq!(stash_x, exp["stashX"].as_u64().map(|v| v as u32), "{loc}");
                    assert_eq!(stash_y, exp["stashY"].as_u64().map(|v| v as u32), "{loc}");
                }
                other => panic!("{loc}: expected TradeWhisper, got {other:?}"),
            }
        }
    }
    assert_eq!(supported_locales, 10);
    assert_eq!(deficit_locales, 2);

    // Cross-locale envelope x body (de/ko/ja envelope + English body; English envelope + de/ru/zh-CN body)
    for case in fx["crossLocaleWhispers"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let line = case["line"].as_str().unwrap();
        let exp = &case["expected"];
        let ev = parse_client_log_line(line, &[])
            .unwrap_or_else(|| panic!("cross-locale {id} failed: {line}"));
        match ev {
            ClientLogEvent::TradeWhisper {
                direction,
                player_name,
                item_name,
                price_amount,
                price_currency,
                league,
                stash_tab,
                stash_x,
                stash_y,
                ..
            } => {
                assert_eq!(direction.as_str(), exp["direction"].as_str().unwrap(), "{id}");
                assert_eq!(player_name, exp["playerName"].as_str().unwrap(), "{id}");
                assert_eq!(item_name, exp["itemName"].as_str().unwrap(), "{id}");
                assert_approx(price_amount, exp["priceAmount"].as_f64(), id);
                assert_eq!(price_currency.as_deref().unwrap_or(""), exp["priceCurrency"].as_str().unwrap(), "{id}");
                assert_eq!(league.as_deref().unwrap_or(""), exp["league"].as_str().unwrap(), "{id}");
                assert_eq!(stash_tab.as_deref().unwrap_or(""), exp["stashTab"].as_str().unwrap(), "{id}");
                assert_eq!(stash_x, exp["stashX"].as_u64().map(|v| v as u32), "{id}");
                assert_eq!(stash_y, exp["stashY"].as_u64().map(|v| v as u32), "{id}");
            }
            other => panic!("{id}: expected TradeWhisper, got {other:?}"),
        }
    }

    // Unknown currency preserved verbatim (no substring "ex" guessing!)
    assert_eq!(normalize_whisper_currency_exact("Mystery Hex Token"), "Mystery Hex Token");
}

#[test]
fn casual_chat_stays_silent() {
    let fx: Value = serde_json::from_str(CLIENT_LOG_JSON).unwrap();
    for line_val in fx["casualChatRejections"].as_array().unwrap() {
        let line = line_val.as_str().unwrap();
        assert!(
            parse_client_log_line(line, &[]).is_none(),
            "Casual/malformed/spoofed line must stay silent: {line}"
        );
    }

    // UTF-8 multibyte safe line splitting at EVERY byte boundary (BOM, CRLF, Turkish dotted İ, Thai, CJK, emoji)
    let tricky = "\u{FEFF}2026/12/20 14:25:00 100200 aaa [INFO Client 100] @От кого <İstanbul> 玩家🔥: Здравствуйте, хочу купить у вас 2 Божественная сфера за мои 240 Сфера возвышения в лиге Conquerors of Wraeclast.\r\n";
    let bytes = tricky.as_bytes();
    for split_at in 0..=bytes.len() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&bytes[..split_at]);
        buf.extend_from_slice(&bytes[split_at..]);
        let decoded = String::from_utf8(buf).expect("reassembled valid UTF-8");
        let ev = parse_client_log_line(decoded.trim_end_matches(['\r', '\n']), &[]);
        assert!(
            matches!(ev, Some(ClientLogEvent::TradeWhisper { .. })),
            "Split at byte {split_at} must preserve TradeWhisper"
        );
    }
}

// ===========================================================================
// P5 · Foreground, Events, Settings, Locale & Marketplace (4 required suites)
// ===========================================================================

#[test]
fn foreground_identity_matrix() {
    // Accept POEWindowClass regardless of localized or blank title when exe is confirmed pathofexile*.exe
    for title in [
        "Path of Exile 2",
        "패스 오브 엑자일 2",
        "流亡黯道 2",
        "流放之路：降临",
        "パス・オブ・エグザイル 2",
        "",
    ] {
        let prio = poe2_window_match_priority(title, "POEWindowClass");
        assert!(should_accept_poe2_window_match(prio, Some("PathOfExileSteam.exe")));
        assert!(should_accept_poe2_window_match(prio, Some("C:\\Games\\PathOfExile_x64.exe")));
        assert!(!should_accept_poe2_window_match(prio, None));
        assert!(!should_accept_poe2_window_match(prio, Some("cs2.exe")));
        assert!(!should_accept_poe2_window_match(prio, Some("chrome.exe")));
    }

    // Wrong class (browser with matching title) rejected even with Path of Exile 2 title
    assert!(!should_accept_poe2_window_match(
        poe2_window_match_priority("Path of Exile 2 - Trade", "Chrome_WidgetWin_1"),
        Some("chrome.exe")
    ));

    // Multiple game instances: prefer active non-minimized foreground PoE instance; ignore self
    let candidates = [
        CandidateWindowIdentity {
            hwnd_id: 1,
            visible: true,
            pid: 999,
            self_pid: 999,
            title: "ExileVault II",
            class_name: "POEWindowClass",
            exe_path_or_name: Some("PathOfExile.exe"),
            minimized: false,
            is_foreground_hwnd: true,
        },
        CandidateWindowIdentity {
            hwnd_id: 2,
            visible: true,
            pid: 2001,
            self_pid: 999,
            title: "Path of Exile 2",
            class_name: "POEWindowClass",
            exe_path_or_name: Some("PathOfExileSteam.exe"),
            minimized: true,
            is_foreground_hwnd: false,
        },
        CandidateWindowIdentity {
            hwnd_id: 3,
            visible: true,
            pid: 2002,
            self_pid: 999,
            title: "패스 오브 엑자일 2",
            class_name: "POEWindowClass",
            exe_path_or_name: Some("PathOfExile_KG.exe"),
            minimized: false,
            is_foreground_hwnd: true,
        },
    ];
    assert_eq!(select_best_poe2_window(&candidates, 2002, Some("PathOfExile_KG.exe")), Some(2));

    // Fail-closed PID & exe verification (owner relationship with different PID MUST fail)
    assert!(is_foreground_identity_same_game(
        3, 2002, Some("PathOfExile_KG.exe"), 3, 2002, Some("PathOfExile_KG.exe"), false, 999
    ));
    assert!(!is_foreground_identity_same_game(
        4, 3000, Some("cs2.exe"), 3, 2002, Some("PathOfExile_KG.exe"), true, 999
    ));
    assert!(!is_foreground_identity_same_game(
        3, 2002, None, 3, 2002, Some("PathOfExile_KG.exe"), true, 999
    ));
    assert!(!is_foreground_identity_same_game(
        1, 999, Some("PathOfExile.exe"), 1, 999, Some("PathOfExile.exe"), false, 999
    ));
}

#[test]
fn generation_without_display_and_transition_once() {
    let fx: Value = serde_json::from_str(CLIENT_LOG_JSON).unwrap();
    let trace_lines: Vec<&str> = fx["sharedTransitionTrace"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();

    // 1. Live reducer trace
    let mut reducer = ZoneTransitionReducer::new();
    let mut transitions = Vec::new();
    for line in &trace_lines {
        if let Some(ev) = parse_client_log_line(line, &[]) {
            for out in reducer.push_event(ev) {
                if let ClientLogEvent::ZoneTransition(tr) = out {
                    transitions.push(tr);
                }
            }
        }
    }
    for tr in reducer.flush_all() {
        transitions.push(tr);
    }

    // Verify logical transitions vs enrichments:
    // G1_2 (initial + scene enrich), G2_12 (initial only - (null) ignored), G5_1, G_Endgame_Town,
    // HideoutSummit (Atlas ignored), MapRiverside seed 77777 (initial + system enrich),
    // HideoutSummit, MapRiverside seed 77777, MapRiverside seed 88888, Conquerors_Castle_Boss
    let initials: Vec<_> = transitions.iter().filter(|t| !t.is_enrichment).collect();
    assert_eq!(initials.len(), 10, "Expected 10 distinct logical entries, got {}", initials.len());
    assert_eq!(initials[0].area_code.as_deref(), Some("G1_2"));
    assert_eq!(initials[1].area_code.as_deref(), Some("G2_12"));
    assert_eq!(initials[2].area_code.as_deref(), Some("G5_1"));
    assert_eq!(initials[3].zone_kind, ZoneKind::Town);
    assert_eq!(initials[4].zone_kind, ZoneKind::Hideout);
    assert_eq!(initials[5].area_code.as_deref(), Some("MapRiverside"));
    assert_eq!(initials[9].zone_kind, ZoneKind::Pinnacle);

    // Enrichments preserve exact TransitionIdentity and never change proven ZoneKind
    let river_enrich = transitions
        .iter()
        .find(|t| t.is_enrichment && t.area_code.as_deref() == Some("MapRiverside"))
        .expect("MapRiverside enrichment");
    assert_eq!(river_enrich.identity, initials[5].identity);
    assert_eq!(river_enrich.label_source, DisplayLabelSource::System);
    assert_eq!(river_enrich.display_label, "Riverside");

    // 2. Startup tail hydration on exact same bytes resolves final Pinnacle state silently
    let full_bytes = trace_lines.join("\n").into_bytes();
    let hydrated = hydrate_state_from_tail_bytes(&full_bytes, false);
    assert_eq!(hydrated.current_area_code.as_deref(), Some("Conquerors_Castle_Boss"));
    assert_eq!(hydrated.zone_kind, Some(ZoneKind::Pinnacle));

    // 3. Campaign code-first lookup resolves G2_12 -> The Dreadnought without English display text
    let route = validate_campaign_route_json(include_str!("../../data/campaign_poe2.json")).unwrap();
    let dread = match_zone_by_area_code(&route, "G2_12").expect("G2_12 must match The Dreadnought");
    assert_eq!(dread.1, "the-dreadnought");

    // 4. Mapping replay verifies deaths, same-seed resume vs two distinct seeds, and silent replay
    let map_dir = temp_test_dir("map_replay");
    let db = Database::open(&map_dir.join("exilevault2.db")).unwrap();
    let mapping = MappingService::default();
    let mut replay_reducer = ZoneTransitionReducer::new();
    let mut replay_events = Vec::new();
    for line in &trace_lines {
        if let Some(ev) = parse_client_log_line(line, &[]) {
            replay_events.extend(replay_reducer.push_event(ev));
        }
    }
    for tr in replay_reducer.flush_all() {
        replay_events.push(ClientLogEvent::ZoneTransition(tr));
    }
    let stats = mapping
        .replay_historical_events(&db, "Conquerors of Wraeclast", &replay_events, 1_797_768_000)
        .unwrap();
    // MapRiverside seed 77777 (resumed after hideout!) + MapRiverside seed 88888 + Conquerors_Castle_Boss = 3 endgame runs
    assert_eq!(stats.map_runs_imported, 3, "Same-seed portal return must resume instead of double-counting");

    // GamePhase sticky Endgame on Hideout + true reroll on G1_2 lv 2
    assert_eq!(
        classify_game_phase(GamePhase::Endgame, Some(ZoneKind::Hideout), Some(65), Some("Hideout"), Some("HideoutSummit"), Some(90)),
        GamePhase::Endgame
    );
    assert_eq!(
        classify_game_phase(GamePhase::Endgame, Some(ZoneKind::Campaign), Some(2), Some("Clearfell"), Some("G1_2"), Some(90)),
        GamePhase::Campaign
    );
    assert_eq!(classify_area_code("Conquerors_ForestCamp", 79), ZoneKind::Map);
    assert_eq!(classify_area_code("Conquerors_ForestCamp", 50), ZoneKind::Campaign);
    assert!(is_ui_overlay_scene_name("Atlas"));

    // Stream reset bumps epoch cleanly
    let before_epoch = initials[0].identity.stream_epoch;
    reducer.reset_stream();
    let after = reducer.push_area_generated(79, "MapRiverside".into(), Some(1), ZoneKind::Map, 100);
    assert_eq!(after[0].identity.stream_epoch, before_epoch + 1);
    assert_eq!(after[0].source, TransitionSource::AreaGenerated);
}

#[test]
fn auto_headers_and_override() {
    let fx: Value = serde_json::from_str(LOCALES_JSON).unwrap();

    for sample in fx["clipboardHeaderSamples"].as_array().unwrap() {
        let code = sample["locale"].as_str().unwrap();
        let expected_loc = GameLanguageSetting::from_setting_str(code)
            .concrete()
            .unwrap();
        let search_supported = sample["searchSupported"].as_bool().unwrap();

        for variant in ["full", "rarityOnly"] {
            let text = sample[variant].as_str().unwrap();
            let det = detect_clipboard_locale(text, GameLanguageSetting::Auto);
            match det {
                LocaleDetectionResult::Resolved { locale, .. } => {
                    assert_eq!(locale, expected_loc, "{code}/{variant}");
                }
                other => panic!("{code}/{variant}: expected Resolved({expected_loc:?}), got {other:?}"),
            }
        }

        assert_eq!(
            global_trade2_search_origin_for_locale(expected_loc).is_some(),
            search_supported,
            "{code}: searchSupported mismatch"
        );
        if !search_supported {
            assert!(
                unsupported_search_message(expected_loc).is_some(),
                "{code}: must return actionable player message"
            );
        }
    }

    // German decimal comma normalized strictly on numeric tokens
    let de_full = fx["clipboardHeaderSamples"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["locale"] == "de")
        .unwrap()["full"]
        .as_str()
        .unwrap();
    let de_item = parse_full_poe2_item_with_locale(de_full, None, ClientLocale::De).unwrap();
    assert_eq!(de_item.rarity, "Unique");
    assert_eq!(de_item.item_level, Some(75));
    assert_approx(de_item.mods[0].primary_value, Some(4.24), "German decimal comma");

    // Override mismatch & mixed headers fail closed
    let en_text = fx["clipboardHeaderSamples"][0]["full"].as_str().unwrap();
    assert!(matches!(
        detect_clipboard_locale(en_text, GameLanguageSetting::De),
        LocaleDetectionResult::OverrideMismatch { .. }
    ));
    let mixed = "Gegenstandsklasse: Rings\nRarity: Unique\nAndvarius\nGold Ring";
    assert!(matches!(
        detect_clipboard_locale(mixed, GameLanguageSetting::Auto),
        LocaleDetectionResult::AmbiguousOrMixed { .. }
    ));
    assert!(matches!(
        detect_clipboard_locale("just casual text", GameLanguageSetting::Auto),
        LocaleDetectionResult::NotAnItem
    ));

    // Settings persistence & unknown language fallback to "auto"
    assert_eq!(normalize_game_language_setting("invalid-xx"), "auto");
    assert_eq!(normalize_game_language_setting("cmn-Hant"), "zh-TW");
    assert_eq!(normalize_game_language_setting("pt"), "pt-BR");

    let dir = temp_test_dir("settings_lang");
    let db_path = dir.join("exilevault2.db");
    let db = Database::open(&db_path).unwrap();
    let mut s = db.get_settings().unwrap();
    assert_eq!(s.game_language, "auto");
    s.game_language = "de".into();
    db.save_settings(&s).unwrap();
    drop(db);
    let db2 = Database::open(&db_path).unwrap();
    assert_eq!(db2.get_settings().unwrap().game_language, "de");
}

#[test]
fn catalog_isolation_and_query_origin() {
    let fx: Value = serde_json::from_str(LOCALES_JSON).unwrap();

    // Verify all 11 positive static origins & Turkish null origin
    for row in fx["positiveStaticOrigins"].as_array().unwrap() {
        let code = row["locale"].as_str().unwrap();
        let loc = GameLanguageSetting::from_setting_str(code).concrete().unwrap();
        assert_eq!(
            trade2_static_origin_for_locale(loc),
            Some(row["origin"].as_str().unwrap()),
            "{code} static origin"
        );
        assert_eq!(
            global_trade2_search_origin_for_locale(loc).is_some(),
            row["globalSearch"].as_bool().unwrap(),
            "{code} global search gate"
        );
    }
    assert_eq!(trade2_static_origin_for_locale(ClientLocale::Tr), None);

    // Valid English triple succeeds; HTML 200, empty body, and wrong-language sentinel fail!
    let ok_en = compile_and_validate_static_triple(
        ClientLocale::En,
        STATS_JSON,
        ITEMS_JSON,
        FILTERS_JSON,
        TRADE_STATIC_CACHE_VERSION.to_string(),
        1000,
        1000,
        Some(1000),
    );
    assert!(ok_en.is_ok());

    // HTML error page rejected
    assert!(compile_and_validate_static_triple(
        ClientLocale::Ko,
        "<!DOCTYPE html><html>Kakao maintenance</html>",
        ITEMS_JSON,
        FILTERS_JSON,
        TRADE_STATIC_CACHE_VERSION.to_string(),
        1000,
        1000,
        Some(1000),
    )
    .is_err());

    // English redirect / English sentinel rejected for German & Korean!
    assert!(compile_and_validate_static_triple(
        ClientLocale::De,
        STATS_JSON,
        ITEMS_JSON,
        FILTERS_JSON, // Contains English "Monster Effectiveness", NOT "Monster-Schlagkraft"
        TRADE_STATIC_CACHE_VERSION.to_string(),
        1000,
        1000,
        Some(1000),
    )
    .is_err());

    // English stats + English items paired with a single translated filter sentinel MUST BE REJECTED!
    let de_filters = FILTERS_JSON.replace("Monster Effectiveness", "Monster-Schlagkraft");
    assert!(
        compile_and_validate_static_triple(
            ClientLocale::De,
            STATS_JSON,
            ITEMS_JSON,
            &de_filters,
            TRADE_STATIC_CACHE_VERSION.to_string(),
            2000,
            2000,
            Some(2000),
        )
        .is_err(),
        "English stats/items with a single translated filter label must NEVER pass German validation"
    );

    // Genuine German triple (localized stats + localized items + localized filters) succeeds!
    let de_stats = r#"{
      "result": [
        { "id": "explicit", "label": "Explizit", "entries": [
          { "id": "explicit.stat_3299347043", "text": "+# zu maximalem Leben" },
          { "id": "explicit.stat_3372524247", "text": "+#% zu Feuerwiderstand" }
        ]},
        { "id": "implicit", "label": "Implizit", "entries": [
          { "id": "implicit.stat_3299347043", "text": "+# zu maximalem Leben" }
        ]},
        { "id": "enchant", "label": "Verzauberung", "entries": [
          { "id": "enchant.stat_1030618737", "text": "Beim Stehlen von # stattdessen 20 Sekunden lang einen zufälligen Modifikator seltener Monster erhalten" }
        ]}
      ]
    }"#;
    let de_items = r#"{
      "result": [
        { "id": "map", "label": "Karten", "entries": [
          { "type": "Wegstein (Stufe 15)" }
        ]},
        { "id": "accessory", "label": "Schmuck", "entries": [
          { "type": "Schwerer Gürtel" },
          { "type": "Schwerer Gürtel", "name": "Kopfjäger", "flags": { "unique": true } }
        ]}
      ]
    }"#;
    let ok_de = compile_and_validate_static_triple(
        ClientLocale::De,
        de_stats,
        de_items,
        &de_filters,
        TRADE_STATIC_CACHE_VERSION.to_string(),
        2000,
        2000,
        Some(2000),
    );
    assert!(ok_de.is_ok(), "genuine German triple should validate: {:?}", ok_de.err());

    // Per-locale DB isolation + atomic triple upsert
    let dir = temp_test_dir("catalog_iso");
    let db = Database::open(&dir.join("exilevault2.db")).unwrap();
    db.upsert_trade_static_triple(
        &TradeStaticCacheRecord {
            endpoint_key: static_endpoint_key(ClientLocale::En, "stats"),
            league: TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at: 1000,
            payload_json: STATS_JSON.to_string(),
        },
        &TradeStaticCacheRecord {
            endpoint_key: static_endpoint_key(ClientLocale::En, "items"),
            league: TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at: 1000,
            payload_json: ITEMS_JSON.to_string(),
        },
        &TradeStaticCacheRecord {
            endpoint_key: static_endpoint_key(ClientLocale::En, "filters"),
            league: TRADE_STATIC_CACHE_VERSION.to_string(),
            fetched_at: 1000,
            payload_json: FILTERS_JSON.to_string(),
        },
    )
    .unwrap();

    // Loading German must NEVER silently substitute the cached English catalog!
    assert!(
        load_compiled_from_db_only_for_locale(&db, ClientLocale::De)
            .unwrap()
            .is_none(),
        "English cache must never satisfy German locale load"
    );
    assert!(
        load_compiled_from_db_only_for_locale(&db, ClientLocale::En)
            .unwrap()
            .is_some()
    );

    // Mixed version stamps across triple must be rejected cleanly (returns None, never mixed generation)
    db.upsert_trade_static_cache(&TradeStaticCacheRecord {
        endpoint_key: static_endpoint_key(ClientLocale::En, "filters"),
        league: "stale-v0".to_string(),
        fetched_at: 1000,
        payload_json: FILTERS_JSON.to_string(),
    })
    .unwrap();
    assert!(
        load_compiled_from_db_only_for_locale(&db, ClientLocale::En)
            .unwrap()
            .is_none(),
        "Mixed version stamp across stats/items/filters must reject corrupt DB load"
    );
}

#[test]
fn step2_invalid_headers_and_german_waystone_promotion_never_promote_tablets() {
    use exile_vault_2_lib::clipboard::{
        detect_clipboard_locale, parse_full_poe2_item, parse_full_poe2_item_with_locale,
        ClientLocale, GameLanguageSetting, ItemBaseResolver, LocaleDetectionResult,
        ResolvedBaseInfo,
    };

    // Invalid rarity `Rarity: Banana` MUST fail cleanly (never parse as English Normal / never panic)
    let bad_rarity = "Rarity: Banana\nHeavy Belt";
    assert!(matches!(
        detect_clipboard_locale(bad_rarity, GameLanguageSetting::Auto),
        LocaleDetectionResult::AmbiguousOrMixed { .. }
    ));
    assert!(parse_full_poe2_item(bad_rarity, None).is_err());
    assert!(parse_full_poe2_item_with_locale(bad_rarity, None, ClientLocale::En).is_err());

    // Duplicate conflicting Rarity headers fail closed in both detector and parser
    let dup_rarity = "Item Class: Belts\nRarity: Unique\nRarity: Rare\nHeavy Belt";
    assert!(matches!(
        detect_clipboard_locale(dup_rarity, GameLanguageSetting::Auto),
        LocaleDetectionResult::AmbiguousOrMixed { .. }
    ));
    assert!(parse_full_poe2_item(dup_rarity, None).is_err());

    // Coarse `map` resolver: German Wegstein promotes to `map.waystone`, while Tablet stays `map.tablet`
    struct CoarseMapResolver;
    impl ItemBaseResolver for CoarseMapResolver {
        fn resolve_base(&self, base_type: &str) -> Option<ResolvedBaseInfo> {
            Some(ResolvedBaseInfo {
                base_type: base_type.to_string(),
                item_class: String::new(),
                trade_category: "map".to_string(),
                ui_category: "Maps".to_string(),
            })
        }
        fn extract_magic_base(&self, _full_name: &str) -> Option<ResolvedBaseInfo> {
            None
        }
    }

    let de_waystone = "\
Gegenstandsklasse: Wegsteine
Seltenheit: Selten
Sturmstein
Wegstein (Stufe 15)
--------
Gegenstandsstufe: 79";
    let parsed_ws = parse_full_poe2_item_with_locale(
        de_waystone,
        Some(&CoarseMapResolver),
        ClientLocale::De,
    )
    .expect("parse German waystone");
    assert_eq!(parsed_ws.trade_category.as_deref(), Some("map.waystone"));
    assert_eq!(
        parsed_ws.waystone_stats.as_ref().and_then(|w| w.tier),
        Some(15)
    );

    let de_tablet = "\
Gegenstandsklasse: Tafeln
Seltenheit: Magisch
Vorläufer-Tafel des Bruchs
--------
Noch 5 Nutzungen übrig";
    let parsed_tab = parse_full_poe2_item_with_locale(
        de_tablet,
        Some(&CoarseMapResolver),
        ClientLocale::De,
    )
    .expect("parse German tablet");
    assert_eq!(parsed_tab.trade_category.as_deref(), Some("map.tablet"));
}

/// Offline full-catalog native replay driver driven by `EXILEVAULT_LIVE_STATS_PATH`.
/// Run before and after Step 3 changes via:
/// `$env:EXILEVAULT_LIVE_STATS_PATH="..."; cargo test --manifest-path src-tauri/Cargo.toml --test v116_regression full_catalog_native_replay -- --ignored --nocapture`
#[test]
#[ignore = "offline full-catalog replay driven by EXILEVAULT_LIVE_STATS_PATH"]
fn full_catalog_native_replay() {
    use exile_vault_2_lib::clipboard::{parse_full_poe2_item_with_locale, ClientLocale};
    use exile_vault_2_lib::trade::build_suggested_filters;
    use exile_vault_2_lib::trade::query_builder::{
        ComplexQueryDocument, ComplexStatFilterRow, ComplexStatGroup,
    };
    use exile_vault_2_lib::trade::search::{
        build_trade2_search_payload_with_schema, MiscFilterSchemaKeys, PriceCheckSearchRequest,
    };
    use exile_vault_2_lib::trade::stat_matcher::{StatMatcher, TradeStatsResponse};
    use sha2::{Digest, Sha256};

    let stats_path = std::env::var("EXILEVAULT_LIVE_STATS_PATH")
        .expect("set EXILEVAULT_LIVE_STATS_PATH to offline stats.json");
    let raw_bytes = std::fs::read(&stats_path).expect("read stats file");
    let sha_hex = format!("{:x}", Sha256::digest(&raw_bytes));
    let raw_str = String::from_utf8(raw_bytes).expect("utf8 stats");

    let parsed: TradeStatsResponse = serde_json::from_str(&raw_str).expect("parse stats json");
    let matcher = StatMatcher::from_json(&raw_str).expect("compile StatMatcher::from_json");

    // Also compile reversed-order matcher to verify order-independence
    let mut rev_parsed: TradeStatsResponse =
        serde_json::from_str(&raw_str).expect("parse rev stats");
    for grp in &mut rev_parsed.result {
        grp.entries.reverse();
    }
    let rev_matcher = StatMatcher::from_response(rev_parsed);

    let categories: &[&str] = &[
        "",
        "weapon.bow",
        "weapon.wand",
        "weapon.sceptre",
        "armour.gloves",
        "armour.quiver",
        "accessory.belt",
        "jewel",
        "flask",
        "flask.charm",
        "map.tablet",
        "map.waystone",
        "sanctum.relic",
    ];
    let sentinels = ["71", "73", "75", "77"];
    let known_scopes = [
        "(Local)",
        "(Global)",
        "(Jewel)",
        "(Tablets)",
        "(Flask)",
        "(Charm)",
        "(Weapons)",
        "(Armour)",
        "(Jewellery)",
        "(Gold Piles)",
    ];

    let mut total_rows = 0usize;
    let mut exact_neutral = 0usize;
    let mut recovered = 0usize;
    let mut surfaced_ambiguous = 0usize;
    let mut pseudo_by_id_exact = 0usize;
    let mut other_or_miss = 0usize;
    let mut rev_diff = 0usize;
    let mut e2e_emitted_exact = 0usize;
    let mut e2e_parser_dropped = 0usize;
    let mut e2e_differed = 0usize;
    let mut cq_exact = 0usize;
    let mut group_stats: std::collections::BTreeMap<String, (usize, usize, usize, usize)> =
        std::collections::BTreeMap::new();
    let mut parser_dropped_ids: Vec<(usize, String, String)> = Vec::new();
    let mut other_ids: Vec<(usize, String, String, Option<String>)> = Vec::new();

    for grp in &parsed.result {
        let g = if grp.id.eq_ignore_ascii_case("augment") {
            "rune".to_string()
        } else {
            grp.id.to_ascii_lowercase()
        };
        for entry in &grp.entries {
            let row_idx = total_rows;
            total_rows += 1;
            let gs = group_stats.entry(g.clone()).or_insert((0, 0, 0, 0));
            gs.0 += 1;

            if g == "pseudo" && matcher.resolve_pseudo_by_id(&entry.id).is_some() {
                pseudo_by_id_exact += 1;
            }

            // Strip recognized terminal scope and substitute successive `#` with 71, 73, 75, 77
            let mut body = entry.text.replace("\r\n", "\n").replace('\r', "\n");
            let trimmed = body.trim().to_string();
            let mut clean = trimmed.as_str();
            for sc in &known_scopes {
                if let Some(stripped) = clean.strip_suffix(sc) {
                    clean = stripped.trim_end();
                    break;
                }
            }
            let mut synth = String::with_capacity(clean.len() + 16);
            let mut slot_i = 0usize;
            for ch in clean.chars() {
                if ch == '#' {
                    synth.push_str(sentinels[slot_i.min(sentinels.len() - 1)]);
                    slot_i += 1;
                } else {
                    synth.push(ch);
                }
            }
            body = synth;

            let m_neutral = matcher.match_mod_text_locale(&body, &g, "", false);
            let m_rev = rev_matcher.match_mod_text_locale(&body, &g, "", false);
            if m_neutral.as_ref().map(|m| m.stat_id.as_str())
                != m_rev.as_ref().map(|m| m.stat_id.as_str())
            {
                rev_diff += 1;
            }

            if m_neutral.as_ref().map(|m| m.stat_id.as_str()) == Some(entry.id.as_str()) {
                exact_neutral += 1;
                gs.1 += 1;
            } else {
                let mut found = false;
                for &cat in &categories[1..] {
                    if let Some(mc) = matcher.match_mod_text_locale(&body, &g, cat, false) {
                        if mc.stat_id == entry.id {
                            found = true;
                            break;
                        }
                    }
                }
                if found {
                    recovered += 1;
                    gs.2 += 1;
                } else {
                    if let exile_vault_2_lib::trade::stat_matcher::StatMatchOutcome::Ambiguous(alts) =
                        matcher.match_mod_text_detailed(&body, &g, "", false)
                    {
                        if alts.iter().any(|a| a.stat_id == entry.id) {
                            surfaced_ambiguous += 1;
                        }
                    }
                    other_or_miss += 1;
                    gs.3 += 1;
                    other_ids.push((
                        row_idx,
                        g.clone(),
                        entry.id.clone(),
                        m_neutral.as_ref().map(|m| m.stat_id.clone()),
                    ));
                }
            }

            // Complex Query singleton AND builder check
            let cq = ComplexQueryDocument {
                stats: vec![ComplexStatGroup {
                    group_type: "and".to_string(),
                    min: None,
                    max: None,
                    disabled: false,
                    filters: vec![ComplexStatFilterRow {
                        id: entry.id.clone(),
                        min: if slot_i > 0 { Some(71.0) } else { None },
                        max: None,
                        weight: None,
                        option: None,
                        disabled: false,
                    }],
                }],
                ..ComplexQueryDocument::default()
            };
            let cq_json = cq.to_trade2_payload();
            if cq_json["query"]["stats"][0]["filters"][0]["id"].as_str() == Some(entry.id.as_str())
            {
                cq_exact += 1;
            }

            // End-to-end clipboard projection (same Headhunter belt harness as §2)
            let tag = match g.as_str() {
                "explicit" | "skill" | "sanctum" | "pseudo" => "",
                other => other,
            };
            let tagged_mod: String = body
                .lines()
                .map(|l| {
                    if tag.is_empty() {
                        l.to_string()
                    } else {
                        format!("{l} ({tag})")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let clip = format!(
                "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\n{tagged_mod}\n--------\nCorrupted"
            );
            if let Ok(mut parsed_item) =
                parse_full_poe2_item_with_locale(&clip, None, ClientLocale::En)
            {
                parsed_item.trade_category = if g == "sanctum" {
                    Some("sanctum.relic".to_string())
                } else {
                    None
                };
                if parsed_item.mods.is_empty() {
                    e2e_parser_dropped += 1;
                    parser_dropped_ids.push((row_idx, g.clone(), entry.id.clone()));
                } else {
                    matcher.annotate_item_with_locale(&mut parsed_item, ClientLocale::En);
                    let mut filters = build_suggested_filters(&parsed_item);
                    for m in &mut filters.mods {
                        m.enabled = true;
                        m.use_explicit_stat = false;
                    }
                    let req = PriceCheckSearchRequest {
                        league: "Standard".to_string(),
                        parsed_item,
                        filters,
                        save_history: false,
                        source_locale: ClientLocale::En,
                    };
                    let payload = build_trade2_search_payload_with_schema(
                        &req,
                        false,
                        MiscFilterSchemaKeys::default(),
                    );
                    let emitted = payload["query"]["stats"][0]["filters"]
                        .as_array()
                        .and_then(|arr| arr.first())
                        .and_then(|f| f["id"].as_str());
                    if emitted == Some(entry.id.as_str()) {
                        e2e_emitted_exact += 1;
                    } else {
                        e2e_differed += 1;
                    }
                }
            } else {
                e2e_parser_dropped += 1;
                parser_dropped_ids.push((row_idx, g.clone(), entry.id.clone()));
            }
        }
    }

    // Also test all 5 live Headhunter stealing corruption enchants with real bracket markup
    let hh_samples = [
        (
            "enchant.stat_1030618737",
            "When stealing [MonsterColdResistance1|Cold Resistant], instead gain a random [Rarity|Rare] [MonsterModifiers|Monster Modifier] for 20 seconds (enchant)",
        ),
        (
            "enchant.stat_507999380",
            "When stealing Periodic Lightning Explosions, instead gain a random Runic Modifier for 20 seconds (enchant)",
        ),
        (
            "enchant.stat_4029996157",
            "When stealing Extra Crits, instead become possessed by a random Azmerian Spirit for 20 seconds (enchant)",
        ),
        (
            "enchant.stat_1263439668",
            "When stealing Extra Cold Damage, instead gain a random Shrine buff for 20 seconds (enchant)",
        ),
        (
            "enchant.stat_3139889462",
            "When stealing Shroud Walker, instead gain a random Abyss Modifier for 20 seconds (enchant)",
        ),
    ];
    let mut hh_matched = 0usize;
    let mut hh_weighted_none = 0usize;
    for (expected_id, line) in hh_samples {
        let clip = format!(
            "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\n{line}\n--------\nCorrupted"
        );
        if let Ok(mut parsed_item) =
            parse_full_poe2_item_with_locale(&clip, None, ClientLocale::En)
        {
            matcher.annotate_item_with_locale(&mut parsed_item, ClientLocale::En);
            if parsed_item
                .mods
                .iter()
                .any(|m| m.stat_id.as_deref() == Some(expected_id) && m.primary_value.is_none() && m.values.is_empty())
            {
                hh_matched += 1;
            }
        }
        let doc = ComplexQueryDocument {
            stats: vec![ComplexStatGroup {
                group_type: "weight".to_string(),
                min: None,
                max: None,
                disabled: false,
                filters: vec![ComplexStatFilterRow {
                    id: expected_id.to_string(),
                    min: None,
                    max: None,
                    weight: Some(1.0),
                    option: None,
                    disabled: false,
                }],
            }],
            ..ComplexQueryDocument::default()
        };
        let entry = serde_json::json!({
            "item": {
                "enchantMods": [line.trim_end_matches(" (enchant)")],
                "extended": { "hashes": { "enchant": [[expected_id, [0]]] } }
            }
        });
        if exile_vault_2_lib::trade::query_builder::compute_listing_weighted_score(
            &entry,
            &doc,
            Some(&matcher),
            false,
        )
        .is_none()
        {
            hh_weighted_none += 1;
        }
    }

    println!("=== NATIVE FULL-CATALOG REPLAY REPORT ===");
    println!("sha256: {sha_hex}");
    println!("total_rows: {total_rows}");
    println!("exact_neutral: {exact_neutral}");
    println!("recovered_by_category: {recovered}");
    println!("surfaced_ambiguous_with_expected: {surfaced_ambiguous}");
    println!("pseudo_by_id_exact: {pseudo_by_id_exact}/36");
    println!("other_or_miss: {other_or_miss}");
    println!("order_flip_diffs: {rev_diff}");
    println!("cq_singleton_exact: {cq_exact}/{total_rows}");
    println!("e2e_emitted_exact: {e2e_emitted_exact}");
    println!("e2e_parser_dropped: {e2e_parser_dropped}");
    println!("e2e_differed: {e2e_differed}");
    println!("headhunter_5_enchants_matched: {hh_matched}/5");
    println!("headhunter_5_weighted_none: {hh_weighted_none}/5");
    for (g, (tot, ex, rec, oth)) in &group_stats {
        println!("  group={g}: total={tot} exact={ex} recovered={rec} other_or_miss={oth}");
    }
    assert_eq!(rev_diff, 0, "Reversing catalog order must never silently pick a different ID");
    assert_eq!(e2e_parser_dropped, 0, "Zero catalog stats may be dropped by parser");
    assert_eq!(hh_matched, 5, "All 5 Headhunter stealing enchants must match");
    assert_eq!(hh_weighted_none, 5, "Headhunter stealing enchants must never scrape 20 as weighted score");
    assert_eq!(pseudo_by_id_exact, 36, "All 36 pseudo stats must resolve by exact ID");
}

#[test]
fn step3_headhunter_parser_losses_ambiguity_multiline_and_weighted_score() {
    use exile_vault_2_lib::clipboard::{
        parse_full_poe2_item_with_locale, ClientLocale, StatValueCapability,
    };
    use exile_vault_2_lib::trade::build_suggested_filters;
    use exile_vault_2_lib::trade::mod_scorer::score_and_select_item;
    use exile_vault_2_lib::trade::query_builder::{
        compute_listing_weighted_score, ComplexQueryDocument, ComplexStatFilterRow,
        ComplexStatGroup,
    };
    use exile_vault_2_lib::trade::search::{
        build_trade2_search_payload_with_schema, MiscFilterSchemaKeys, PriceCheckSearchRequest,
    };
    use exile_vault_2_lib::trade::stat_matcher::{
        is_internal_dnt_stat_text, StatMatchOutcome, StatMatcher, TradeStatsResponse,
    };

    let synth_stats_json = serde_json::json!({
        "result": [
            {
                "id": "enchant",
                "label": "Enchant",
                "entries": [
                    { "id": "enchant.stat_1030618737", "text": "When stealing #, instead gain a random Rare Monster Modifier for 20 seconds" },
                    { "id": "enchant.stat_507999380", "text": "When stealing #, instead gain a random Runic Modifier for 20 seconds" },
                    { "id": "enchant.stat_4029996157", "text": "When stealing #, instead become possessed by a random Azmerian Spirit for 20 seconds" },
                    { "id": "enchant.stat_1263439668", "text": "When stealing #, instead gain a random Shrine buff for 20 seconds" },
                    { "id": "enchant.stat_3139889462", "text": "When stealing #, instead gain a random Abyss Modifier for 20 seconds" },
                    { "id": "enchant.stat_2954116742|19183", "text": "Allocates Strike True" },
                    { "id": "enchant.stat_2954116742|45177", "text": "Allocates Strike True" },
                    { "id": "enchant.stat_2954116742|1155", "text": "Allocates Devastation" },
                    { "id": "enchant.stat_2954116742|48006", "text": "Allocates Devastation" }
                ]
            },
            {
                "id": "explicit",
                "label": "Explicit",
                "entries": [
                    { "id": "explicit.stat_3299347043", "text": "+# to maximum Life" },
                    { "id": "explicit.stat_4226189338", "text": "When you Kill a Rare monster, you gain its Modifiers for 60 seconds" },
                    { "id": "explicit.stat_2437476305", "text": "Left ring slot: Projectiles from Attacks have +1 Chain" },
                    { "id": "explicit.stat_3647242059", "text": "Right ring slot: Projectiles from Attacks Fork" },
                    { "id": "explicit.stat_1555918911", "text": "Left ring slot: Cannot be Ignited" },
                    { "id": "explicit.stat_2933024469", "text": "Right ring slot: Cannot be Frozen" },
                    { "id": "explicit.stat_3108160764", "text": "Consumes all charges when used to grant Bloodwell for # seconds" },
                    { "id": "explicit.stat_1350284505", "text": "Hit Skills remove #% of Enemy's Life to deal #% more Damage" },
                    { "id": "explicit.stat_555644318", "text": "#% increased Effect of Auras from your Skills per # Spirit up to #%" },
                    { "id": "explicit.stat_1955786041", "text": "Adds # to # Fire and # to # Cold Damage" },
                    { "id": "explicit.stat_566086661", "text": "#% to #% increased Critical Damage Bonus" },
                    { "id": "explicit.stat_2163764037", "text": "#% - #% to Lightning Resistance" },
                    { "id": "explicit.stat_3076483222|64921", "text": "Has 10 Vaal Orbs" },
                    { "id": "explicit.stat_3614871769", "text": "DNT-UNUSED Legacy Test Mod" },
                    { "id": "explicit.stat_448592698|160", "text": "+# to Level of Skeletal Sniper" },
                    { "id": "explicit.stat_448592698|161", "text": "+# to Level of Skeletal Sniper" },
                    { "id": "explicit.stat_3226351972", "text": "Delirium Fog in Area lasts # additional seconds before dissipating" },
                    { "id": "explicit.stat_1174954559", "text": "Delirium Fog in Area lasts # additional seconds before dissipating" },
                    { "id": "explicit.stat_five_line", "text": "Line One +#\nLine Two\nLine Three\nLine Four\nLine Five" }
                ]
            },
            {
                "id": "fractured",
                "label": "Fractured",
                "entries": [
                    { "id": "fractured.stat_3215540405", "text": "Grants Skill: Level # Firebolt" },
                    { "id": "fractured.stat_4154227677", "text": "Grants Skill: Level # Freezing Shards" },
                    { "id": "fractured.stat_3945050822", "text": "Grants Skill: Level # Lightning Bolt" },
                    { "id": "fractured.stat_1523029617", "text": "Grants Skill: Level # Chaos Bolt" },
                    { "id": "fractured.stat_969061981", "text": "Grants Skill: Level # Bone Blast" },
                    { "id": "fractured.stat_2759282717", "text": "Grants Skill: Level # Discipline" },
                    { "id": "fractured.stat_3201613524", "text": "Grants Skill: Level # Purity of Fire" },
                    { "id": "fractured.stat_1927418181", "text": "Grants Skill: Level # Purity of Ice" },
                    { "id": "fractured.stat_1610325947", "text": "Grants Skill: Level # Purity of Lightning" },
                    { "id": "fractured.stat_309313137", "text": "Grants Skill: Level # Malice" }
                ]
            },
            {
                "id": "skill",
                "label": "Skill",
                "entries": [
                    { "id": "skill.blink", "text": "Grants Skill: Level # Blink" },
                    { "id": "skill.blink_reservation", "text": "Grants Skill: Level # Blink" },
                    { "id": "skill.poison_coating", "text": "Grants Skill: Level # DNT Poison Coating" }
                ]
            },
            {
                "id": "pseudo",
                "label": "Pseudo",
                "entries": [
                    { "id": "pseudo.pseudo_total_life", "text": "+# total maximum Life" }
                ]
            }
        ]
    })
    .to_string();

    let matcher = StatMatcher::from_json(&synth_stats_json).unwrap();
    let mut rev_resp: TradeStatsResponse = serde_json::from_str(&synth_stats_json).unwrap();
    for g in &mut rev_resp.result {
        g.entries.reverse();
    }
    let rev_matcher = StatMatcher::from_response(rev_resp);

    // 1. All 5 Headhunter outcomes × multiple monster-mod sources (plain, advanced, bracketed)
    let hh_cases = [
        ("enchant.stat_1030618737", "When stealing [MonsterColdResistance1|Cold Resistant], instead gain a random [Rarity|Rare] [MonsterModifiers|Monster Modifier] for 20 seconds (enchant)", "Cold Resistant"),
        ("enchant.stat_1030618737", "When stealing [MonsterColdResistance2|Cold Resistant], instead gain a random Rare Monster Modifier for 20 seconds (enchant)", "Cold Resistant"),
        ("enchant.stat_507999380", "When stealing Periodic Lightning Explosions, instead gain a random Runic Modifier for 20 seconds (enchant)", "Periodic Lightning Explosions"),
        ("enchant.stat_4029996157", "When stealing Extra Crits, instead become possessed by a random Azmerian Spirit for 20 seconds (enchant)", "Extra Crits"),
        ("enchant.stat_1263439668", "When stealing Extra Cold Damage, instead gain a random Shrine buff for 20 seconds (enchant)", "Extra Cold Damage"),
        ("enchant.stat_3139889462", "When stealing Shroud Walker, instead gain a random Abyss Modifier for 20 seconds (enchant)", "Shroud Walker"),
    ];
    for (exp_id, line, exp_cap) in hh_cases {
        let clip = format!(
            "Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\n{{ Corruption Enhancement }}\n{line}\n--------\nWhen you Kill a Rare monster, you gain its Modifiers for 60 seconds\n--------\nCorrupted"
        );
        let mut item = parse_full_poe2_item_with_locale(&clip, None, ClientLocale::En).unwrap();
        matcher.annotate_item_with_locale(&mut item, ClientLocale::En);
        let hh = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some(exp_id))
            .unwrap_or_else(|| panic!("Headhunter enchant {exp_id} did not match"));
        assert_eq!(hh.explicit_stat_id, None);
        assert!(hh.values.is_empty());
        assert_eq!(hh.primary_value, None);
        assert_eq!(hh.value_capability, StatValueCapability::PresenceOnly);
        assert_eq!(hh.captured_text.as_deref(), Some(exp_cap));

        // 60s explicit must stay presence-only with zero numeric roll (never 60!)
        let exp60 = item
            .mods
            .iter()
            .find(|m| m.stat_id.as_deref() == Some("explicit.stat_4226189338"))
            .expect("60s explicit matched");
        assert!(exp60.values.is_empty());
        assert_eq!(exp60.primary_value, None);
        assert_eq!(exp60.value_capability, StatValueCapability::PresenceOnly);

        // Auto-select enables Headhunter stealing enchant with NO value/min/max/option on wire!
        let filters = build_suggested_filters(&item);
        let hh_filter = filters
            .mods
            .iter()
            .find(|f| f.stat_id == exp_id)
            .expect("hh filter");
        assert!(hh_filter.enabled);
        assert_eq!(hh_filter.min, None);
        assert_eq!(hh_filter.max, None);
        let score = score_and_select_item(&item, None);
        assert!(score.mod_scores.iter().any(|ms| ms.auto_selected && ms.weight >= 90.0));

        let payload = build_trade2_search_payload_with_schema(
            &PriceCheckSearchRequest {
                league: "Conquerors of Wraeclast".into(),
                parsed_item: item,
                filters,
                save_history: false,
                source_locale: ClientLocale::En,
            },
            false,
            MiscFilterSchemaKeys::default(),
        );
        let sf = payload["query"]["stats"][0]["filters"].as_array().unwrap();
        assert_eq!(sf.len(), 1);
        assert_eq!(sf[0]["id"], exp_id);
        assert!(sf[0].get("value").is_none(), "Presence-only enchant must omit value entirely");
    }

    // Headhunter negative controls: empty, numeric-only, wrong duration (60s), unbalanced brackets, >160 chars
    let overlong = format!("When stealing {}, instead gain a random Shrine buff for 20 seconds", "A".repeat(161));
    for bad in [
        "When stealing , instead gain a random Shrine buff for 20 seconds",
        "When stealing 71, instead gain a random Shrine buff for 20 seconds",
        "When stealing Extra Cold Damage, instead gain a random Shrine buff for 60 seconds",
        "When stealing [Broken|Unclosed, instead gain a random Shrine buff for 20 seconds",
        overlong.as_str(),
    ] {
        assert_eq!(
            matcher.match_mod_text_detailed(bad, "enchant", "accessory.belt", false),
            StatMatchOutcome::Unmatched,
            "Bad Headhunter input must not match: {bad}"
        );
    }

    // 2. All 15 parser losses: 4 ring-slot clauses (Belt + Ring), Bloodwell, 10 fractured Grants Skill
    let ring_clip = "Item Class: Rings\nRarity: Unique\nThief's Torment\nGold Ring\n--------\nItem Level: 80\n--------\nLeft ring slot: Projectiles from Attacks have +1 Chain\nRight ring slot: Projectiles from Attacks Fork\nLeft ring slot: Cannot be Ignited\nRight ring slot: Cannot be Frozen";
    let mut ring = parse_full_poe2_item_with_locale(ring_clip, None, ClientLocale::En).unwrap();
    matcher.annotate_item_with_locale(&mut ring, ClientLocale::En);
    assert_eq!(ring.mods.len(), 4, "All 4 ring-slot clauses must survive parser");
    assert_eq!(ring.mods[0].stat_id.as_deref(), Some("explicit.stat_2437476305"));
    assert_eq!(ring.mods[1].stat_id.as_deref(), Some("explicit.stat_3647242059"));
    assert_eq!(ring.mods[2].stat_id.as_deref(), Some("explicit.stat_1555918911"));
    assert_eq!(ring.mods[3].stat_id.as_deref(), Some("explicit.stat_2933024469"));

    let flask_clip = "Item Class: Life Flasks\nRarity: Unique\nBloodflask\nUltimate Life Flask\n--------\nRecovers 920 Life over 3.00 Seconds\nConsumes 15 of 75 Charges on use\nCurrently has 75 Charges\n--------\nItem Level: 80\n--------\nConsumes all charges when used to grant Bloodwell for 10 seconds";
    let mut flask = parse_full_poe2_item_with_locale(flask_clip, None, ClientLocale::En).unwrap();
    matcher.annotate_item_with_locale(&mut flask, ClientLocale::En);
    assert!(flask.properties.iter().any(|p| p.contains("Consumes 15 of 75 Charges")), "Real flask charge property preserved");
    assert!(flask.mods.iter().any(|m| m.stat_id.as_deref() == Some("explicit.stat_3108160764") && m.primary_value == Some(10.0)));

    let frac_skills = [
        ("fractured.stat_3215540405", "Grants Skill: Level 18 Firebolt (fractured)"),
        ("fractured.stat_4154227677", "Grants Skill: Level 18 Freezing Shards (fractured)"),
        ("fractured.stat_3945050822", "Grants Skill: Level 18 Lightning Bolt (fractured)"),
        ("fractured.stat_1523029617", "Grants Skill: Level 18 Chaos Bolt (fractured)"),
        ("fractured.stat_969061981", "Grants Skill: Level 18 Bone Blast (fractured)"),
        ("fractured.stat_2759282717", "Grants Skill: Level 18 Discipline (fractured)"),
        ("fractured.stat_3201613524", "Grants Skill: Level 18 Purity of Fire (fractured)"),
        ("fractured.stat_1927418181", "Grants Skill: Level 18 Purity of Ice (fractured)"),
        ("fractured.stat_1610325947", "Grants Skill: Level 18 Purity of Lightning (fractured)"),
        ("fractured.stat_309313137", "Grants Skill: Level 18 Malice (fractured)"),
    ];
    for (exp_id, line) in frac_skills {
        let clip = format!("Item Class: Wands\nRarity: Rare\nTest Wand\nAttuned Wand\n--------\nItem Level: 82\n--------\n{line}");
        let mut w = parse_full_poe2_item_with_locale(&clip, None, ClientLocale::En).unwrap();
        matcher.annotate_item_with_locale(&mut w, ClientLocale::En);
        assert!(
            w.mods.iter().any(|m| m.stat_id.as_deref() == Some(exp_id) && m.group == "fractured"),
            "Fractured skill {exp_id} lost!"
        );
    }

    // 3. Multi-slot non-range vs proven range + fixed digits
    let m_nonrange = matcher.match_mod_text_locale("Hit Skills remove 71% of Enemy's Life to deal 73% more Damage", "explicit", "", false).unwrap();
    assert_eq!(m_nonrange.stat_id, "explicit.stat_1350284505");
    assert_eq!(m_nonrange.values, vec![71.0, 73.0]);
    assert_eq!(m_nonrange.primary_value, None, "Non-adjacent 'to deal' must NOT be averaged to 72!");

    let m_3slot = matcher.match_mod_text_locale("10% increased Effect of Auras from your Skills per 50 Spirit up to 40%", "explicit", "", false).unwrap();
    assert_eq!(m_3slot.values, vec![10.0, 50.0, 40.0]);
    assert_eq!(m_3slot.primary_value, None);

    let m_4slot = matcher.match_mod_text_locale("Adds 10 to 20 Fire and 30 to 40 Cold Damage", "explicit", "", false).unwrap();
    assert_eq!(m_4slot.values, vec![10.0, 20.0, 30.0, 40.0]);
    assert_eq!(m_4slot.primary_value, None);

    let m_pct_to = matcher.match_mod_text_locale("10% to 20% increased Critical Damage Bonus", "explicit", "", false).unwrap();
    assert_eq!(m_pct_to.primary_value, Some(15.0));
    let m_pct_dash = matcher.match_mod_text_locale("10% - 20% to Lightning Resistance", "explicit", "", false).unwrap();
    assert_eq!(m_pct_dash.primary_value, Some(15.0));

    let m_fixed = matcher.match_mod_text_locale("Has 10 Vaal Orbs", "explicit", "", false).unwrap();
    assert_eq!(m_fixed.stat_id, "explicit.stat_3076483222|64921");
    assert!(m_fixed.values.is_empty());
    assert_eq!(m_fixed.primary_value, None);
    assert!(matcher.match_mod_text_locale("Has 9 Vaal Orbs", "explicit", "", false).is_none());

    // 4. Order-independent ambiguity surfacing
    for (text, grp, id_a, id_b) in [
        ("Allocates Strike True", "enchant", "enchant.stat_2954116742|19183", "enchant.stat_2954116742|45177"),
        ("Allocates Devastation", "enchant", "enchant.stat_2954116742|1155", "enchant.stat_2954116742|48006"),
        ("+2 to Level of Skeletal Sniper", "explicit", "explicit.stat_448592698|160", "explicit.stat_448592698|161"),
        ("Delirium Fog in Area lasts 5 additional seconds before dissipating", "explicit", "explicit.stat_1174954559", "explicit.stat_3226351972"),
        ("Grants Skill: Level 10 Blink", "skill", "skill.blink", "skill.blink_reservation"),
    ] {
        let f_out = matcher.match_mod_text_detailed(text, grp, "", false);
        let r_out = rev_matcher.match_mod_text_detailed(text, grp, "", false);
        assert_eq!(f_out, r_out, "Reversed catalog order must yield identical ambiguity result for {text}");
        match f_out {
            StatMatchOutcome::Ambiguous(alts) => {
                let ids: Vec<&str> = alts.iter().map(|a| a.stat_id.as_str()).collect();
                assert!(ids.contains(&id_a) && ids.contains(&id_b), "Missing pair in {ids:?}");
            }
            other => panic!("Expected Ambiguous for {text}, got {other:?}"),
        }
    }

    // 5. Catalog-derived 5-line join (beyond legacy 4-line cap) + boundary preservation
    assert_eq!(matcher.max_line_span(), 5);
    let five_clip = "Item Class: Belts\nRarity: Rare\nFive Line Belt\nHeavy Belt\n--------\nItem Level: 80\n--------\nLine One +12\nLine Two\nLine Three\nLine Four\nLine Five\n+80 to maximum Life";
    let mut five = parse_full_poe2_item_with_locale(five_clip, None, ClientLocale::En).unwrap();
    matcher.annotate_item_with_locale(&mut five, ClientLocale::En);
    assert_eq!(five.mods.len(), 2);
    assert_eq!(five.mods[0].stat_id.as_deref(), Some("explicit.stat_five_line"));
    assert_eq!(five.mods[0].primary_value, Some(12.0));
    assert_eq!(five.mods[1].stat_id.as_deref(), Some("explicit.stat_3299347043"));
    assert_eq!(five.mods[1].primary_value, Some(80.0));

    // 6. DNT detection & pseudo direct-ID-only resolution
    assert!(is_internal_dnt_stat_text("DNT-UNUSED Legacy Test Mod"));
    assert!(is_internal_dnt_stat_text("Grants Skill: Level # DNT Poison Coating"));
    assert_eq!(matcher.resolve_pseudo_by_id("pseudo.pseudo_total_life"), Some("+# total maximum Life"));
    assert_eq!(matcher.match_mod_text_detailed("+50 total maximum Life", "pseudo", "", false), StatMatchOutcome::Unmatched);

    // 7. Weighted score: hole-preserving array, server sum preferred, no prose 20/60 scraping
    let hole_doc = ComplexQueryDocument {
        stats: vec![ComplexStatGroup {
            group_type: "weight".into(),
            min: None,
            max: None,
            disabled: false,
            filters: vec![ComplexStatFilterRow {
                id: "explicit.stat_3299347043".into(),
                min: None,
                max: None,
                weight: Some(2.0),
                option: None,
                disabled: false,
            }],
        }],
        ..Default::default()
    };
    let hole_entry = serde_json::json!({
        "item": {
            "explicitMods": ["", "+50 to maximum Life"],
            "extended": { "hashes": { "explicit": [["explicit.stat_3299347043", [1]]] } }
        }
    });
    assert_eq!(compute_listing_weighted_score(&hole_entry, &hole_doc, Some(&matcher), false), Some(100.0));

    let hh_weight_doc = ComplexQueryDocument {
        stats: vec![ComplexStatGroup {
            group_type: "weight".into(),
            min: None,
            max: None,
            disabled: false,
            filters: vec![ComplexStatFilterRow {
                id: "explicit.stat_4226189338".into(),
                min: None,
                max: None,
                weight: Some(1.0),
                option: None,
                disabled: false,
            }],
        }],
        ..Default::default()
    };
    let hh_60_entry = serde_json::json!({
        "item": {
            "explicitMods": ["When you Kill a Rare monster, you gain its Modifiers for 60 seconds"],
            "extended": { "hashes": { "explicit": [["explicit.stat_4226189338", [0]]] } }
        }
    });
    assert_eq!(
        compute_listing_weighted_score(&hh_60_entry, &hh_weight_doc, Some(&matcher), false),
        None,
        "60s presence-only explicit must NEVER score 60 locally"
    );
}

#[test]
fn step4_unified_stat_rows_options_envelope_and_url_parity() {
    use exile_vault_2_lib::clipboard::{
        ClientLocale, ParsedPoe2Item, StatOptionEntry, StatValueCapability,
    };
    use exile_vault_2_lib::trade::query_builder::{
        unwrap_local_query_envelope, validate_complex_query_document, wrap_local_query_envelope,
        ComplexQueryDocument, ComplexStatFilterRow, ComplexStatGroup, LocalQueryOriginMeta,
    };
    use exile_vault_2_lib::trade::search::{
        build_price_check_stat_filter_row, build_safe_trade2_url_for_origin,
        build_trade2_search_payload_with_options, validate_price_check_filters, MiscFilterSchemaKeys,
        PriceCheckFilterState, PriceCheckModFilter, PriceCheckSearchRequest,
    };

    // 1. Unified stat-row builder: presence-only, numeric 0, numeric option 0, string option "0"
    let presence_row = PriceCheckModFilter {
        stat_id: "enchant.stat_1030618737".into(),
        enabled: true,
        min: Some(20.0), // MUST be ignored for PresenceOnly!
        max: Some(60.0),
        value_capability: StatValueCapability::PresenceOnly,
        ..Default::default()
    };
    let built_presence =
        build_price_check_stat_filter_row(&presence_row, true, false).expect("presence row");
    assert_eq!(built_presence["id"], "enchant.stat_1030618737");
    assert!(built_presence.get("value").is_none());
    assert_eq!(built_presence["disabled"], false);

    let num_opt_zero = PriceCheckModFilter {
        stat_id: "explicit.stat_synth_opt_num".into(),
        enabled: true,
        option: Some(serde_json::json!(0)),
        value_capability: StatValueCapability::OptionOnly,
        stat_options: vec![
            StatOptionEntry { id: serde_json::json!(0), text: "Zero Choice".into() },
            StatOptionEntry { id: serde_json::json!(1), text: "One Choice".into() },
        ],
        ..Default::default()
    };
    let built_num_zero =
        build_price_check_stat_filter_row(&num_opt_zero, true, false).expect("num option 0");
    assert_eq!(built_num_zero["value"]["option"], serde_json::json!(0));
    assert!(built_num_zero["value"]["option"].is_number());

    let str_opt_zero = PriceCheckModFilter {
        stat_id: "explicit.stat_synth_opt_str".into(),
        enabled: true,
        min: Some(0.0),
        max: Some(15.0),
        option: Some(serde_json::json!("0")),
        value_capability: StatValueCapability::NumericAndOption,
        stat_options: vec![StatOptionEntry { id: serde_json::json!("0"), text: "Zero Str".into() }],
        ..Default::default()
    };
    let built_str_zero =
        build_price_check_stat_filter_row(&str_opt_zero, true, false).expect("str option 0");
    assert_eq!(built_str_zero["value"]["option"], serde_json::json!("0"));
    assert!(built_str_zero["value"]["option"].is_string());
    assert_eq!(built_str_zero["value"]["min"], serde_json::json!(0.0));

    // Include-disabled keeps disabled draft rows as disabled: true
    let disabled_row =
        build_price_check_stat_filter_row(&num_opt_zero, false, true).expect("disabled row");
    assert_eq!(disabled_row["disabled"], true);
    assert!(build_price_check_stat_filter_row(&num_opt_zero, false, false).is_none());

    // Validation blocks missing option, blank ambiguous enabled row, reversed min>max, unsupported map key
    let mut bad_missing_opt = PriceCheckFilterState::default();
    bad_missing_opt.mods.push(PriceCheckModFilter {
        stat_id: "explicit.stat_opt".into(),
        enabled: true,
        option: None,
        value_capability: StatValueCapability::OptionOnly,
        ..Default::default()
    });
    assert!(validate_price_check_filters(&bad_missing_opt, None).is_err());

    let mut bad_ambig = PriceCheckFilterState::default();
    bad_ambig.mods.push(PriceCheckModFilter {
        stat_id: String::new(),
        enabled: true,
        ..Default::default()
    });
    assert!(validate_price_check_filters(&bad_ambig, None).is_err());

    let mut bad_rev = PriceCheckFilterState::default();
    bad_rev.mods.push(PriceCheckModFilter {
        stat_id: "explicit.stat_3299347043".into(),
        enabled: true,
        min: Some(100.0),
        max: Some(50.0),
        value_capability: StatValueCapability::Numeric,
        ..Default::default()
    });
    assert!(validate_price_check_filters(&bad_rev, None).is_err());

    let unsupported_map = PriceCheckFilterState {
        min_waystone_revives: Some(0),
        ..Default::default()
    };
    let partial_schema: std::collections::HashSet<String> =
        ["map_tier".to_string()].into_iter().collect();
    assert!(validate_price_check_filters(&unsupported_map, Some(&partial_schema)).is_err());

    // 2. Versioned local envelope roundtrip (NEVER transmitted in to_trade2_payload)
    let doc = ComplexQueryDocument {
        stats: vec![ComplexStatGroup {
            group_type: "and".into(),
            min: None,
            max: None,
            disabled: false,
            filters: vec![ComplexStatFilterRow {
                id: "enchant.stat_2954116742|40985".into(),
                min: None,
                max: None,
                weight: None,
                option: Some(serde_json::json!(0)),
                disabled: false,
            }],
        }],
        ..Default::default()
    };
    let meta = LocalQueryOriginMeta {
        source_locale: ClientLocale::De,
        market: "global".into(),
        realm: "poe2".into(),
        league: Some("Eroberer von Wraeclast".into()),
        origin: Some("https://de.pathofexile.com".into()),
        catalog_generation: 7,
        legacy_unscoped: false,
    };
    let wrapped = wrap_local_query_envelope(&doc, &meta).unwrap();
    assert!(wrapped.contains("__exilevaultEnvelope"));
    let wire_json = serde_json::to_string(&doc.to_trade2_payload()).unwrap();
    assert!(!wire_json.contains("__exilevaultEnvelope"));
    let (unwrapped_doc, unwrapped_meta) = unwrap_local_query_envelope(&wrapped).unwrap();
    assert_eq!(unwrapped_doc, doc);
    assert_eq!(unwrapped_meta.source_locale, ClientLocale::De);
    assert_eq!(unwrapped_meta.catalog_generation, 7);
    assert!(!unwrapped_meta.legacy_unscoped);

    // Legacy plain Trade2 JSON still decodes cleanly without altering query
    let (legacy_doc, legacy_meta) = unwrap_local_query_envelope(&wire_json).unwrap();
    assert_eq!(legacy_doc, doc);
    assert!(legacy_meta.legacy_unscoped);

    // Unsupported opaque array option & weighted presence-only rejected before network
    let bad_opaque = ComplexQueryDocument {
        stats: vec![ComplexStatGroup {
            group_type: "and".into(),
            min: None,
            max: None,
            disabled: false,
            filters: vec![ComplexStatFilterRow {
                id: "explicit.stat_1".into(),
                min: None,
                max: None,
                weight: None,
                option: Some(serde_json::json!([1, 2])),
                disabled: false,
            }],
        }],
        ..Default::default()
    };
    assert!(validate_complex_query_document(&bad_opaque, None).is_err());

    let bad_weight_hh = ComplexQueryDocument {
        stats: vec![ComplexStatGroup {
            group_type: "weight".into(),
            min: Some(1.0),
            max: None,
            disabled: false,
            filters: vec![ComplexStatFilterRow {
                id: "enchant.stat_1030618737".into(),
                min: None,
                max: None,
                weight: Some(1.0),
                option: None,
                disabled: false,
            }],
        }],
        ..Default::default()
    };
    assert!(validate_complex_query_document(&bad_weight_hh, None).is_err());

    // 3. URL 1,900-char boundary, no-ID 429 preservation & per-locale POST == URL ?q= parity
    for loc in [ClientLocale::En, ClientLocale::De, ClientLocale::Ja, ClientLocale::Ko] {
        let origin = global_trade2_search_origin_for_locale(loc).unwrap();
        let req = PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".into(),
            parsed_item: ParsedPoe2Item {
                rarity: "Rare".into(),
                base_type: "Heavy Belt".into(),
                trade_category: Some("accessory.belt".into()),
                ..Default::default()
            },
            filters: PriceCheckFilterState {
                fractured: "yes".into(),
                min_waystone_revives: Some(0),
                mods: vec![presence_row.clone()],
                ..Default::default()
            },
            save_history: false,
            source_locale: loc,
        };
        let post_payload = build_trade2_search_payload_with_options(
            &req,
            false,
            MiscFilterSchemaKeys::default(),
            false,
        );
        let q_json = serde_json::to_string(&post_payload).unwrap();
        let url = build_safe_trade2_url_for_origin(origin, &req.league, Some("abc123"), &q_json);
        assert!(url.starts_with(origin), "URL must preserve locale origin {origin}: {url}");
        let encoded_q = url.split("?q=").nth(1).expect("short URL must carry ?q=");
        let decoded_q: String = url::form_urlencoded::parse(format!("q={encoded_q}").as_bytes())
            .find(|(k, _)| k == "q")
            .map(|(_, v)| v.into_owned())
            .unwrap();
        let url_payload: Value = serde_json::from_str(&decoded_q).unwrap();
        assert_eq!(url_payload, post_payload, "POST and ?q= must be deep-equal for {loc:?}");
    }

    // Over 1,900 chars: matching queryId uses short URL, missing ID (429 / edited) keeps full ?q=
    let huge_q = format!(r#"{{"query":{{"term":"{}"}},"sort":{{"price":"asc"}}}}"#, "x".repeat(2100));
    let long_with_id = build_safe_trade2_url_for_origin(
        "https://de.pathofexile.com",
        "Standard",
        Some("qid999"),
        &huge_q,
    );
    assert_eq!(long_with_id, "https://de.pathofexile.com/trade2/search/poe2/Standard/qid999");
    let long_no_id_429 = build_safe_trade2_url_for_origin(
        "https://de.pathofexile.com",
        "Standard",
        None,
        &huge_q,
    );
    assert!(long_no_id_429.contains("?q="), "429 without queryId must preserve full ?q=");
    assert!(long_no_id_429.len() > 1900);
}

// ===========================================================================
// Step 5 · Select Item Identity/Art/Pricing & Companion Whispers/Transitions
// ===========================================================================

#[test]
fn step5_select_item_whispers_and_transitions_regression() {
    use exile_vault_2_lib::client_log::whispers::parse_whisper_price_amount;
    use exile_vault_2_lib::clipboard::ParsedPoe2Item;
    use exile_vault_2_lib::db::slice2b::CachedPoe2ScoutUniques;
    use exile_vault_2_lib::db::TradeWhisperFilter;
    use exile_vault_2_lib::stash::poe2scout::UniquePriceEntry;
    use exile_vault_2_lib::economy::types::CurrencyRates;
    use exile_vault_2_lib::stash::valuation::StashPriceIndex;
    use exile_vault_2_lib::trade::hydrate_unidentified_unique_candidates_for_locale;
    use exile_vault_2_lib::trade::search::build_trade2_search_payload;
    use exile_vault_2_lib::trade::static_data::{
        league_allows_legacy_variants, UnidentifiedUniqueCandidate,
    };
    use exile_vault_2_lib::trade::unique_icons::PersistedUniqueIconRecord;
    use exile_vault_2_lib::trade_companion::TradeCompanionService;

    // 1. Exact permanent-league legacy gating (seasonal "Hardcore ..." MUST exclude legacy!)
    assert!(league_allows_legacy_variants("Standard"));
    assert!(league_allows_legacy_variants("Hardcore"));
    assert!(league_allows_legacy_variants("SSF Standard"));
    assert!(league_allows_legacy_variants("SSF Hardcore"));
    assert!(league_allows_legacy_variants("Standard (SSF)"));
    assert!(!league_allows_legacy_variants("Conquerors of Wraeclast"));
    assert!(!league_allows_legacy_variants("Hardcore Conquerors of Wraeclast"));
    assert!(!league_allows_legacy_variants("SSF Hardcore Conquerors of Wraeclast"));
    assert!(!league_allows_legacy_variants("Hardcore Dawn of the Hunt"));

    let items_idx = load_items_index();
    let hc_seasonal_cands =
        items_idx.uniques_for_base_type_in_league("Heavy Belt", "Hardcore Conquerors of Wraeclast");
    assert!(
        hc_seasonal_cands.iter().all(|c| !is_legacy_discriminator(c.disc.as_deref())),
        "Seasonal Hardcore league must exclude legacy discriminators"
    );

    // 2. Discriminator preserved in Trade2 query.type = { option, discriminator }
    let disc_req = PriceCheckSearchRequest {
        league: "Standard".into(),
        parsed_item: ParsedPoe2Item {
            rarity: "Unique".into(),
            name: "Variant Relic".into(),
            base_type: "Sapphire".into(),
            disc: Some("searing".into()),
            ..Default::default()
        },
        filters: PriceCheckFilterState::default(),
        save_history: false,
        source_locale: ClientLocale::En,
    };
    let disc_payload = build_trade2_search_payload(&disc_req);
    assert_eq!(
        disc_payload["query"]["type"],
        json!({ "option": "Sapphire", "discriminator": "searing" })
    );

    // 3. Grand Spectrum exact-pair pricing + stale Scout cache rejection + reserved manifest slot
    let dir = temp_test_dir("step5_picker");
    let db = Database::open(&dir.join("exilevault2.db")).unwrap();
    let now_ts = exile_vault_2_lib::db::unix_timestamp();

    // Seed fresh Scout cache with ONLY Grand Spectrum (Ruby) priced — Sapphire & Emerald unpriced!
    let fresh_scout = vec![UniquePriceEntry {
        name: "Grand Spectrum".into(),
        base_type: "Ruby".into(),
        icon_url: "https://web.poecdn.com/gen/image/grand-spectrum-ruby.png".into(),
        price_exalt: 420.0,
        quantity: 12,
        category: "jewel".into(),
    }];
    db.upsert_poe2scout_unique_cache(&CachedPoe2ScoutUniques {
        league: "Conquerors of Wraeclast".into(),
        fetched_at: now_ts,
        payload_json: serde_json::to_string(&fresh_scout).unwrap(),
    })
    .unwrap();

    let empty_price_index =
        StashPriceIndex::from_maps(CurrencyRates::default(), HashMap::new(), &[]);

    let mut cands = vec![
        UnidentifiedUniqueCandidate {
            name: "Grand Spectrum".into(),
            base_type: "Ruby".into(),
            disc: None,
            trade_category: "jewel".into(),
            icon_url: String::new(),
            icon_urls: vec![],
            price_exalt: None,
            price_divine: None,
        },
        UnidentifiedUniqueCandidate {
            name: "Grand Spectrum".into(),
            base_type: "Sapphire".into(),
            disc: None,
            trade_category: "jewel".into(),
            icon_url: String::new(),
            icon_urls: vec![],
            price_exalt: None,
            price_divine: None,
        },
        UnidentifiedUniqueCandidate {
            name: "Grand Spectrum".into(),
            base_type: "Ruby".into(),
            disc: Some("variant_alt".into()),
            trade_category: "jewel".into(),
            icon_url: String::new(),
            icon_urls: vec![],
            price_exalt: None,
            price_divine: None,
        },
    ];
    hydrate_unidentified_unique_candidates_for_locale(
        &db,
        "Conquerors of Wraeclast",
        ClientLocale::En,
        &empty_price_index,
        &[],
        &mut cands,
    );
    assert_eq!(cands[0].price_exalt, Some(420.0), "Exact Ruby pair gets fresh Scout price");
    assert_eq!(cands[1].price_exalt, None, "Sapphire must NEVER borrow Ruby's price!");
    assert_eq!(cands[2].price_exalt, None, "Discriminated variant must NEVER borrow non-disc price!");

    // Stale Scout cache (> 3600s old) must NEVER supply prices!
    db.upsert_poe2scout_unique_cache(&CachedPoe2ScoutUniques {
        league: "Stale League".into(),
        fetched_at: now_ts - 7200,
        payload_json: serde_json::to_string(&fresh_scout).unwrap(),
    })
    .unwrap();
    let mut stale_cands = vec![UnidentifiedUniqueCandidate {
        name: "Grand Spectrum".into(),
        base_type: "Ruby".into(),
        disc: None,
        trade_category: "jewel".into(),
        icon_url: String::new(),
        icon_urls: vec![],
        price_exalt: None,
        price_divine: None,
    }];
    hydrate_unidentified_unique_candidates_for_locale(
        &db,
        "Stale League",
        ClientLocale::En,
        &empty_price_index,
        &[],
        &mut stale_cands,
    );
    assert_eq!(stale_cands[0].price_exalt, None, "Stale Scout cache must stay unpriced");

    // Reserved manifest slot: even with 3 persisted URLs, verified manifest art stays reachable!
    let mut persisted_3 = HashMap::new();
    persisted_3.insert(
        format!(
            "{}::{}",
            normalize_unique_lookup_key("Headhunter"),
            normalize_unique_lookup_key("Heavy Belt")
        ),
        PersistedUniqueIconRecord {
            name: "Headhunter".into(),
            base_type: "Heavy Belt".into(),
            disc: None,
            urls: vec![
                "https://web.poecdn.com/gen/image/stale1.png".to_string(),
                "https://web.poecdn.com/gen/image/stale2.png".to_string(),
                "https://web.poecdn.com/gen/image/stale3.png".to_string(),
            ],
            source: "trade2_harvest".into(),
            last_success: now_ts,
            last_used_at: now_ts,
            retry_after: None,
        },
    );
    let manifest_hh = lookup_manifest_icon_urls("Headhunter", "Heavy Belt", None);
    assert!(!manifest_hh.is_empty());
    let resolved_hh = resolve_ordered_unique_icon_urls(
        "Headhunter",
        "Heavy Belt",
        None,
        &persisted_3,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(
        resolved_hh.iter().any(|u| manifest_hh.contains(u)),
        "Reserved final fallback slot must keep verified manifest art reachable: {resolved_hh:?}"
    );

    // 4. Companion whispers: whole-amount NNBSP/NBSP/space grouping, malformed punctuation, casual rejection
    assert_approx(parse_whisper_price_amount("1\u{202F}500"), Some(1500.0), "NNBSP 1 500");
    assert_approx(parse_whisper_price_amount("1\u{00A0}500"), Some(1500.0), "NBSP 1 500");
    assert_approx(parse_whisper_price_amount("1 500"), Some(1500.0), "ASCII space 1 500");
    assert_approx(parse_whisper_price_amount("1 500,5"), Some(1500.5), "space + comma decimal");
    assert_eq!(parse_whisper_price_amount("1.234,5,6"), None);
    assert_eq!(parse_whisper_price_amount("1 23"), None);

    let nnbsp_line = "2026/12/20 14:30:01 100301 aaa [INFO Client 100] @From BuyerFR: Hi, I would like to buy your Headhunter Heavy Belt listed for 1\u{202F}500 divine in Conquerors of Wraeclast";
    let parsed_nnbsp = parse_client_log_line(nnbsp_line, &[]).expect("NNBSP 1 500 divine must parse");
    match &parsed_nnbsp {
        ClientLogEvent::TradeWhisper {
            price_amount,
            price_currency,
            ..
        } => {
            assert_approx(*price_amount, Some(1500.0), "NNBSP whisper amount");
            assert_eq!(price_currency.as_deref(), Some("divine"));
        }
        other => panic!("expected TradeWhisper, got {other:?}"),
    }

    let valid_unpriced = "2026/12/20 14:30:02 100302 aaa [INFO Client 100] @From BuyerTwo: Hi, I would like to buy your Headhunter in Conquerors of Wraeclast";
    assert!(matches!(
        parse_client_log_line(valid_unpriced, &[]),
        Some(ClientLogEvent::TradeWhisper { price_amount: None, .. })
    ));

    let rejected_lines = [
        "2026/12/20 14:30:03 100303 aaa [INFO Client 100] @From BadNum: Hi, I would like to buy your Headhunter listed for 1.234,5,6 divine in Conquerors of Wraeclast",
        "2026/12/20 14:30:04 100304 aaa [INFO Client 100] @From BadSpace: Hi, I would like to buy your Headhunter listed for 1 23 divine in Conquerors of Wraeclast",
        "2026/12/20 14:30:05 100305 aaa [INFO Client 100] @From CasualChat: Hi, I would like to buy your advice in chat",
        "2026/12/20 14:30:06 100306 aaa [INFO Client 100] @From IncompletePrice: Hi, I would like to buy your Headhunter listed for in Conquerors of Wraeclast",
    ];
    for bad in rejected_lines {
        assert!(
            parse_client_log_line(bad, &[]).is_none(),
            "Rejected whisper line must stay silent: {bad}"
        );
    }

    // Exercise actual TradeCompanionService historical replay persistence path
    let companion = TradeCompanionService;
    let mut all_events = vec![parsed_nnbsp];
    for bad in rejected_lines {
        if let Some(ev) = parse_client_log_line(bad, &[]) {
            all_events.push(ev);
        }
    }
    let imported_count = companion
        .replay_historical_events(&db, &all_events, 1_797_777_010)
        .unwrap();
    assert_eq!(imported_count, 1, "Only the valid NNBSP whisper should persist");
    let stored = db
        .list_trade_whispers(&TradeWhisperFilter {
            limit: Some(50),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_approx(stored[0].price_amount, Some(1500.0), "persisted NNBSP whisper");

    // 5. Transition echo dedupe: client_log.json:278-279 + duplicate `: You have entered Riverside.` at 10:07:03
    let dup_trace = [
        "2026/12/20 10:06:00 300007 aaa [DEBUG Client 100] Generating level 65 area \"HideoutSummit\" with seed 55555",
        "2026/12/20 10:07:00 300009 aaa [DEBUG Client 100] Generating level 79 area \"MapRiverside\" with seed 77777",
        "2026/12/20 10:07:02 300010 aaa [INFO Client 100] : You have entered Riverside.",
        "2026/12/20 10:07:03 300011 aaa [INFO Client 100] : You have entered Riverside.",
        "2026/12/20 10:07:04 300012 aaa [INFO Client 100] [SCENE] Set Source [Riverside]",
        "2026/12/20 10:08:30 300013 aaa [DEBUG Client 100] Generating level 65 area \"HideoutSummit\" with seed 55555",
    ];
    let mut red = ZoneTransitionReducer::new();
    let mut replay_evs = Vec::new();
    let mut logical_entries = Vec::new();
    for line in dup_trace {
        if let Some(ev) = parse_client_log_line(line, &[]) {
            for out in red.push_event(ev) {
                if let ClientLogEvent::ZoneTransition(ref tr) = out {
                    if !tr.is_enrichment {
                        logical_entries.push(tr.clone());
                    }
                }
                replay_evs.push(out);
            }
        }
    }
    for tr in red.flush_all() {
        if !tr.is_enrichment {
            logical_entries.push(tr.clone());
        }
        replay_evs.push(ClientLogEvent::ZoneTransition(tr));
    }
    assert_eq!(
        logical_entries.len(),
        3,
        "Expected Hideout -> MapRiverside -> Hideout (zero phantom campaign splits!), got {logical_entries:?}"
    );
    assert!(
        logical_entries.iter().all(|t| t.zone_kind != ZoneKind::Campaign),
        "Duplicate Riverside echo must NEVER emit a phantom Campaign transition!"
    );

    let mapping = MappingService::default();
    let mstats = mapping
        .replay_historical_events(&db, "Conquerors of Wraeclast", &replay_evs, 1_797_768_000)
        .unwrap();
    assert_eq!(mstats.map_runs_imported, 1, "Duplicate Riverside echo must keep 1 map run");

    // Truncation reset BEFORE flush emits 0 stale transitions
    let mut trunc_red = ZoneTransitionReducer::new();
    let _ = trunc_red.push_event(ClientLogEvent::ZoneEntered {
        zone_name: "PendingZone".into(),
        timestamp: 100,
        from_scene_fallback: false,
    });
    trunc_red.reset_stream();
    assert!(
        trunc_red.flush_expired(200).is_empty(),
        "reset_stream before flush_expired must discard stale pre-truncation pending state"
    );
}

// ===========================================================================
// Step 6 · Full Pixel-Decoded app-logo.webp & ICO 7-Layer Verification
// ===========================================================================

#[test]
fn step6_app_logo_webp_and_icon_ico_pixel_verification() {
    use image::ImageFormat;

    // 1. Decode `src/assets/poe2-ui/app-logo.webp` & `src-tauri/icons/128x128.png` pixel-by-pixel!
    let webp_bytes = include_bytes!("../../src/assets/poe2-ui/app-logo.webp");
    let png_bytes = include_bytes!("../icons/128x128.png");

    let webp_img = image::load_from_memory_with_format(webp_bytes, ImageFormat::WebP)
        .expect("app-logo.webp must decode cleanly with spec-compliant WebP decoder")
        .to_rgba8();
    let png_img = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
        .expect("128x128.png must decode cleanly")
        .to_rgba8();

    assert_eq!(webp_img.dimensions(), (128, 128));
    assert_eq!(png_img.dimensions(), (128, 128));

    // Verify exact pixel equality over black, over white, and exact alpha on all 16,384 pixels!
    for y in 0..128 {
        for x in 0..128 {
            let wp = webp_img.get_pixel(x, y).0;
            let pp = png_img.get_pixel(x, y).0;
            assert_eq!(wp[3], pp[3], "alpha mismatch at ({x},{y})");
            let a = wp[3] as u32;
            for c in 0..3 {
                // Over black: premultiplied channel
                let wb = (wp[c] as u32 * a + 127) / 255;
                let pb = (pp[c] as u32 * a + 127) / 255;
                assert_eq!(wb, pb, "over-black channel {c} mismatch at ({x},{y})");
                // Over white: blended against 255
                let ww = (wp[c] as u32 * a + 255 * (255 - a) + 127) / 255;
                let pw = (pp[c] as u32 * a + 255 * (255 - a) + 127) / 255;
                assert_eq!(ww, pw, "over-white channel {c} mismatch at ({x},{y})");
            }
            assert_eq!(wp, pp, "raw RGBA mismatch at ({x},{y})");
        }
    }

    // 2. Bounded ICO directory parser: 7 distinct sizes in order [16,24,32,48,64,128,256], 32-bpp, transparent perimeter
    let ico_bytes = include_bytes!("../icons/icon.ico");
    assert!(ico_bytes.len() >= 6, "ICO header too small");
    let reserved = u16::from_le_bytes([ico_bytes[0], ico_bytes[1]]);
    let ico_type = u16::from_le_bytes([ico_bytes[2], ico_bytes[3]]);
    let count = u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]) as usize;
    assert_eq!(reserved, 0);
    assert_eq!(ico_type, 1);
    assert_eq!(count, 7, "icon.ico must have exactly 7 icon layers");

    let expected_sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let mut seen_sizes = Vec::with_capacity(count);
    for i in 0..count {
        let entry_off = 6 + i * 16;
        assert!(entry_off + 16 <= ico_bytes.len(), "ICO entry {i} out of bounds");
        let w = if ico_bytes[entry_off] == 0 { 256 } else { ico_bytes[entry_off] as u32 };
        let h = if ico_bytes[entry_off + 1] == 0 { 256 } else { ico_bytes[entry_off + 1] as u32 };
        let bpp = u16::from_le_bytes([ico_bytes[entry_off + 6], ico_bytes[entry_off + 7]]);
        let payload_len = u32::from_le_bytes([
            ico_bytes[entry_off + 8],
            ico_bytes[entry_off + 9],
            ico_bytes[entry_off + 10],
            ico_bytes[entry_off + 11],
        ]) as usize;
        let payload_off = u32::from_le_bytes([
            ico_bytes[entry_off + 12],
            ico_bytes[entry_off + 13],
            ico_bytes[entry_off + 14],
            ico_bytes[entry_off + 15],
        ]) as usize;
        assert_eq!(w, h, "ICO entry {i} must be square");
        assert_eq!(bpp, 32, "ICO entry {i} ({w}x{h}) must be 32-bpp");
        assert!(
            payload_off.saturating_add(payload_len) <= ico_bytes.len(),
            "ICO entry {i} payload out of bounds"
        );
        let payload = &ico_bytes[payload_off..payload_off + payload_len];
        let decoded = image::load_from_memory_with_format(payload, ImageFormat::Png)
            .unwrap_or_else(|e| panic!("ICO entry {i} ({w}x{h}) PNG decode failed: {e}"))
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (w, h));
        // Transparent perimeter check (all 4 outer border edges have alpha == 0)
        for x in 0..w {
            assert_eq!(decoded.get_pixel(x, 0).0[3], 0, "top edge non-transparent at ({x},0) in {w}px layer");
            assert_eq!(decoded.get_pixel(x, h - 1).0[3], 0, "bottom edge non-transparent at ({x},{}) in {w}px layer", h - 1);
        }
        for y in 0..h {
            assert_eq!(decoded.get_pixel(0, y).0[3], 0, "left edge non-transparent at (0,{y}) in {w}px layer");
            assert_eq!(decoded.get_pixel(w - 1, y).0[3], 0, "right edge non-transparent at ({},{y}) in {w}px layer", w - 1);
        }
        seen_sizes.push(w);
    }
    assert_eq!(seen_sizes, expected_sizes);

    // 3. Verify `build.rs` emits all 5 `cargo:rerun-if-changed=icons/...` directives
    let build_rs = include_str!("../build.rs");
    for icon in [
        "icons/icon.ico",
        "icons/32x32.png",
        "icons/128x128.png",
        "icons/128x128@2x.png",
        "icons/icon.png",
    ] {
        assert!(build_rs.contains(icon), "build.rs must watch {icon}");
    }
    assert!(build_rs.contains("cargo:rerun-if-changed="));
}
