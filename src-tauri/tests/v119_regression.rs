//! Shared offline syntax probes for the tooltip and Trade2 query builders.
use exile_vault_2_lib::clipboard::{parse_full_poe2_item, ClientLocale};
use exile_vault_2_lib::trade::search::{
    build_trade2_search_payload_with_options, MiscFilterSchemaKeys, PriceCheckFilterState,
    PriceCheckSearchRequest,
};
use exile_vault_2_lib::trade::stat_matcher::StatMatcher;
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
