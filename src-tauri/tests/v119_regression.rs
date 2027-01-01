//! Shared offline syntax probes for the tooltip and Trade2 query builders.
use exile_vault_2_lib::clipboard::{is_tablet_usage_mod, parse_full_poe2_item, ClientLocale};
use exile_vault_2_lib::db::{AppSettings, Database, DEFAULT_PRICE_CHECK_BROAD_PERCENT};
use exile_vault_2_lib::trade::mod_levels::annotate_item_mod_levels;
use exile_vault_2_lib::trade::mod_scorer::{
    apply_could_value_to_filters, score_and_select_item_with_known_stats_and_relax,
};
use exile_vault_2_lib::trade::search::{
    build_trade2_search_payload_with_options, MiscFilterSchemaKeys, PriceCheckFilterState,
    PriceCheckSearchRequest,
};
use exile_vault_2_lib::trade::stat_matcher::StatMatcher;
use exile_vault_2_lib::trade::build_suggested_filters_with_relax;
use serde_json::{json, Value};

fn vectors() -> Value {
    serde_json::from_str(include_str!("fixtures/v119/vectors.json")).unwrap()
}

#[test]
fn tooltip_source_evidence_survives_serialization() {
    for case in vectors()["cases"].as_array().unwrap() {
        let raw = case["clipboard"].as_str().unwrap();
        let item = parse_full_poe2_item(raw, None).unwrap();
        let v = json!(item);
        for (field, expected) in case["expected"].as_object().unwrap() {
            assert_eq!(&v[field], expected, "{raw} / {field}");
        }
        if raw.starts_with("Gegenstandsklasse") {
            assert_eq!(item.weapon_stats.as_ref().unwrap().attacks_per_second, 1.25);
        }
        if item.quality_type.is_some() {
            assert_eq!(item.tooltip_state.display_properties[0].kind, "quality");
        }
        if item.name == "Divine Orb" || item.base_type == "Divine Orb" {
            assert!(item.mods.is_empty());
            assert_eq!(item.tooltip_state.instructions.len(), 1);
        }
        if item.name == "Atziri's Acuity" {
            assert_eq!(item.mods[0].group, "implicit");
            assert!(item.mods[1].mutated && item.mods[1].sanctified);
        }
        if item.name == "Soul Tether" {
            assert!(item.tooltip_state.cultivated);
            assert!(item.tooltip_state.mutated);
            assert!(item.tooltip_state.vaal_unique);
            assert!(item.mods[1].cultivated && item.mods[1].mutated);
        }
        if item.name == "Golem Edge" {
            assert_eq!(item.mods[0].group, "fractured");
            assert_eq!(item.mods[1].group, "fractured");
            assert_eq!(item.mods[2].group, "crafted");
        }
        let mut old = v;
        old.as_object_mut().unwrap().remove("forgeKind");
        old.as_object_mut().unwrap().remove("foil");
        let restored: exile_vault_2_lib::clipboard::ParsedPoe2Item =
            serde_json::from_value(old).unwrap();
        assert!(!restored.tooltip_state.foil);
    }
}

#[test]
fn final_flags_use_the_current_mod_list_and_preserve_footers() {
    let mut item =
        parse_full_poe2_item(vectors()["cases"][0]["clipboard"].as_str().unwrap(), None).unwrap();
    item.mods.clear();
    item.rebuild_rich_metadata();
    let state = item.tooltip_state;
    assert!(state.sanctified);
    assert!(!state.fractured && !state.crafted && !state.desecrated);
}

#[test]
fn sanctified_roll_quality_survives_matching_and_tier_lookup() {
    for case in vectors()["rollQuality"].as_array().unwrap() {
        let mut item = parse_full_poe2_item(case["clipboard"].as_str().unwrap(), None).unwrap();
        let expected = case["percent"].as_f64();
        assert_eq!(item.mods[0].roll_percentile, expected, "{case}");
        let stats = json!({"result":[{"id":"explicit","entries":[{"id":"explicit.stat_1","text":case["template"]}]}]});
        StatMatcher::from_json(&stats.to_string()).unwrap().annotate_item(&mut item);
        assert!(item.mods[0].stat_id.is_some(), "{case}");
        annotate_item_mod_levels(&mut item);
        assert_eq!(item.mods[0].roll_percentile, expected, "{case}");
    }

    let raw = "Item Class: Rings\nRarity: Rare\nStorm Band\nBreach Ring\n--------\nItem Level: 82\n--------\n+34 to Strength\n--------\nSanctified";
    let mut item = parse_full_poe2_item(raw, None).unwrap();
    annotate_item_mod_levels(&mut item);
    assert_eq!(item.mods[0].tier, Some(1));
    assert_eq!(item.mods[0].roll_percentile, Some(150.0));

    let tier_two = raw.replace("+34", "{ Suffix Modifier (Tier: 2) }\n+31");
    let mut item = parse_full_poe2_item(&tier_two, None).unwrap();
    annotate_item_mod_levels(&mut item);
    assert_eq!(item.mods[0].tier, Some(2));
    assert_eq!(item.mods[0].roll_ranges[0].max, 30.0);
    assert_eq!(item.mods[0].roll_percentile, Some(150.0));
}

#[test]
fn roll_span_is_proven_by_the_catalog() {
    for v in vectors()["rolls"].as_array().unwrap() {
        let stats = json!({"result":[{"id":"explicit","entries":[{"id":"explicit.stat_1","text":v["template"]}]}]});
        let matcher = StatMatcher::from_json(&stats.to_string()).unwrap();
        let matched = matcher
            .match_mod_text(v["text"].as_str().unwrap(), "explicit", "weapon")
            .unwrap();
        assert_eq!(json!(matched.roll_target), v["target"], "{v}");
        assert_eq!(matched.primary_value, v["value"].as_f64(), "{v}");
    }
}

#[test]
fn zero_maximum_and_schema_locked_status_survive_export() {
    let data = vectors();
    let gem = data["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["clipboard"].as_str().unwrap().contains("Fireball"))
        .unwrap();
    let item = parse_full_poe2_item(gem["clipboard"].as_str().unwrap(), None).unwrap();
    let mut f = PriceCheckFilterState {
        max_gem_level: Some(19),
        min_gem_sockets: Some(0),
        max_gem_sockets: Some(0),
        min_quality: Some(0),
        max_quality: Some(0),
        sanctified: "yes".into(),
        mirrored: "no".into(),
        ..Default::default()
    };
    let names = data["misc"].as_object().unwrap().keys().cloned().collect();
    let keys = MiscFilterSchemaKeys {
        supported_misc_filters: Some(&names),
        ..Default::default()
    };
    assert!(MiscFilterSchemaKeys::default().validate(&f).is_err());
    keys.validate(&f).unwrap();
    f.min_gem_level = Some(20);
    assert!(keys.validate(&f).is_err());
    f.min_gem_level = None;
    let req = PriceCheckSearchRequest {
        league: "Standard".into(),
        parsed_item: item,
        filters: f,
        save_history: false,
        source_locale: ClientLocale::En,
    };
    for export in [false, true] {
        let payload = build_trade2_search_payload_with_options(&req, false, keys, export);
        let filters = &payload["query"]["filters"];
        assert_eq!(
            filters["type_filters"]["filters"]["quality"],
            json!({"min":0,"max":0})
        );
        for (key, expected) in data["misc"].as_object().unwrap() {
            assert_eq!(&filters["misc_filters"]["filters"][key], expected, "{key}");
        }
    }
}

#[test]
fn tablet_usage_is_never_relaxed_by_broad_and_broad_percent_persists_in_sqlite() {
    let raw = concat!(
        "Item Class: Tablets\n",
        "Rarity: Magic\n",
        "Expedition Tablet of Twins\n",
        "--------\n",
        "Item Level: 81\n",
        "--------\n",
        "Adds a Kalguuran Expedition to a Map \n",
        "10 uses remaining (implicit)\n",
        "--------\n",
        "Expeditions have +34% Surpassing chance to Duplicate Runic Monsters in Map"
    );

    let mut item = parse_full_poe2_item(raw, None).unwrap();
    let stats_json = include_str!("fixtures/poe2_v1_stats_slice.json");
    let matcher = StatMatcher::from_json(stats_json).unwrap();
    matcher.annotate_item(&mut item);

    assert_eq!(item.mods.len(), 2);
    assert!(is_tablet_usage_mod(&item, &item.mods[0]));
    assert!(!is_tablet_usage_mod(&item, &item.mods[1]));

    for pct in [5u8, 10, 20, 30] {
        let relax = f64::from(pct) / 100.0;
        let mut filters = build_suggested_filters_with_relax(&item, relax);
        let signal = score_and_select_item_with_known_stats_and_relax(&item, None, None, relax);
        assert!(signal.mod_scores[0].discrete_exact_min);
        apply_could_value_to_filters(&item, &signal, &mut filters, relax);

        let usage_filter = filters
            .mods
            .iter()
            .find(|m| m.source_mod_index == Some(0))
            .expect("tablet usage filter");
        assert_eq!(
            usage_filter.min,
            Some(10.0),
            "tablet usage must remain exact 10 at -{pct}% broad"
        );

        let explicit_filter = filters
            .mods
            .iter()
            .find(|m| m.source_mod_index == Some(1))
            .expect("tablet explicit filter");
        let expected_explicit = (34.0 * (1.0 - relax)).floor();
        assert_eq!(
            explicit_filter.min,
            Some(expected_explicit),
            "explicit tablet mod should relax at -{pct}% broad"
        );
    }

    // Persistent broad tolerance in SQLite app_settings (no schema bump, stays v11)
    let db = Database::open_in_memory().expect("in-memory db");
    let defaults = db.get_settings().expect("default settings");
    assert_eq!(
        defaults.price_check_broad_percent,
        DEFAULT_PRICE_CHECK_BROAD_PERCENT
    );
    let custom = AppSettings {
        price_check_broad_percent: 3,
        ..defaults
    };
    db.save_settings(&custom).expect("save custom broad %");
    let reloaded = db.get_settings().expect("reload settings");
    assert_eq!(reloaded.price_check_broad_percent, 3);
}

#[test]
fn desecrated_fractured_and_crafted_mods_default_to_any_explicit_in_trade_payload() {
    let raw = concat!(
        "Item Class: Body Armours\n",
        "Rarity: Rare\n",
        "Viper Shell\n",
        "Vaal Regalia\n",
        "--------\n",
        "Item Level: 82\n",
        "--------\n",
        "+80 to maximum Life (fractured)\n",
        "+30% to Fire Resistance (desecrated)\n",
        "+40 to maximum Mana (crafted)"
    );
    let mut item = parse_full_poe2_item(raw, None).unwrap();
    let stats_json = json!({
        "result": [
            {"id":"explicit","entries":[
                {"id":"explicit.stat_1","text":"# to maximum Life"},
                {"id":"explicit.stat_2","text":"#% to Fire Resistance"},
                {"id":"explicit.stat_3","text":"# to maximum Mana"}
            ]},
            {"id":"fractured","entries":[{"id":"fractured.stat_1","text":"# to maximum Life"}]},
            {"id":"desecrated","entries":[{"id":"desecrated.stat_2","text":"#% to Fire Resistance"}]},
            {"id":"crafted","entries":[{"id":"crafted.stat_3","text":"# to maximum Mana"}]}
        ]
    });
    let matcher = StatMatcher::from_json(&stats_json.to_string()).unwrap();
    matcher.annotate_item(&mut item);

    let mut filters = build_suggested_filters_with_relax(&item, 0.05);
    assert_eq!(filters.mods.len(), 3);
    for m in &mut filters.mods {
        assert!(m.use_explicit_stat, "{} must default to Any (explicit)", m.stat_id);
        m.enabled = true;
    }
    let req = PriceCheckSearchRequest {
        league: "Standard".into(),
        parsed_item: item,
        filters,
        save_history: false,
        source_locale: ClientLocale::En,
    };
    let payload =
        build_trade2_search_payload_with_options(&req, false, MiscFilterSchemaKeys::default(), false);
    let ids: Vec<&str> = payload["query"]["stats"][0]["filters"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["explicit.stat_1", "explicit.stat_2", "explicit.stat_3"]);
}

#[test]
fn v119_tooltip_fixtures_run_against_current_release() {
    let app: Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
    assert_eq!(app["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(env!("CARGO_PKG_VERSION"), "1.2.0");
}
