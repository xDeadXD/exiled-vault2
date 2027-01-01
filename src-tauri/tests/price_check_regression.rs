use std::collections::HashMap;
use std::time::Duration;

use exile_vault_2_lib::clipboard::{
    parse_full_poe2_item, pick_more_specific_trade_category, ItemBaseResolver,
};
use exile_vault_2_lib::net::rate_limiter::GggRateLimiter;
use exile_vault_2_lib::trade::combined_mods::PSEUDO_TOTAL_ELE_RES;
use exile_vault_2_lib::trade::mod_levels::annotate_item_mod_levels;
use exile_vault_2_lib::trade::mod_scorer::{
    apply_could_value_to_filters, score_and_select_item_with_known_stats,
};
use exile_vault_2_lib::trade::search::{
    build_trade2_search_payload_with_schema, compute_price_stats_from_listings,
    MiscFilterSchemaKeys, PriceCheckFilterState, PriceCheckModFilter, PriceCheckSearchRequest,
    TradeListingRow,
};
use exile_vault_2_lib::trade::stat_matcher::{StatMatcher, TradeStatsResponse};
use exile_vault_2_lib::trade::static_data::TradeItemsIndex;
use exile_vault_2_lib::trade::{build_suggested_filters, relaxed_bounds_for_mod};
use reqwest::header::{HeaderMap, HeaderValue};
use serde::Deserialize;

const ITEMS_32_JSON: &str = include_str!("fixtures/poe2_v1_32_items.json");
const STATS_SLICE_JSON: &str = include_str!("fixtures/poe2_v1_stats_slice.json");
const ITEMS_SLICE_JSON: &str = include_str!("fixtures/poe2_v1_items_slice.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureItem {
    id: String,
    bucket: String,
    clipboard: String,
    expected_trade_category: Option<String>,
    expected_rarity: String,
    expected_base_type: String,
    expected_mod_count: usize,
    expected_truth_hashes: Vec<String>,
}

fn load_corpus() -> (Vec<FixtureItem>, StatMatcher, TradeItemsIndex) {
    let fixtures: Vec<FixtureItem> =
        serde_json::from_str(ITEMS_32_JSON).expect("parse 32-item regression corpus");
    assert_eq!(fixtures.len(), 32, "expected full 32-item PoE 2 1.0 corpus");

    let stats_resp: TradeStatsResponse =
        serde_json::from_str(STATS_SLICE_JSON).expect("parse stats slice");
    let stat_matcher = StatMatcher::from_response(stats_resp);
    let items_index = TradeItemsIndex::from_json(ITEMS_SLICE_JSON).expect("parse items slice");

    (fixtures, stat_matcher, items_index)
}

fn parse_and_prepare(
    clip: &str,
    stat_matcher: &StatMatcher,
    items_index: &TradeItemsIndex,
) -> (
    exile_vault_2_lib::clipboard::ParsedPoe2Item,
    PriceCheckFilterState,
    serde_json::Value,
) {
    let mut parsed =
        parse_full_poe2_item(clip, Some(items_index as &dyn ItemBaseResolver)).expect("parse item");
    if parsed.rarity.eq_ignore_ascii_case("Unique") && !parsed.name.trim().is_empty() {
        if let Some((cn, cb, cc)) = items_index.resolve_unique(&parsed.name, &parsed.base_type) {
            parsed.name = cn;
            parsed.base_type = cb;
            parsed.trade_category = pick_more_specific_trade_category(
                parsed.trade_category.clone(),
                Some(cc),
                !parsed.item_class.trim().is_empty(),
            );
        }
    }
    stat_matcher.annotate_item(&mut parsed);
    annotate_item_mod_levels(&mut parsed);

    let mut filters = build_suggested_filters(&parsed);
    let signal = score_and_select_item_with_known_stats(
        &parsed,
        None,
        Some(stat_matcher.known_stat_ids()),
    );
    filters.combined_mods = signal.combined_mods.clone();
    apply_could_value_to_filters(&parsed, &signal, &mut filters, 0.10);

    let req = PriceCheckSearchRequest {
        league: "Conquerors of Wraeclast".to_string(),
        parsed_item: parsed.clone(),
        filters: filters.clone(),
        save_history: false,
        source_locale: exile_vault_2_lib::clipboard::ClientLocale::En,
    };
    let payload = build_trade2_search_payload_with_schema(
        &req,
        false,
        MiscFilterSchemaKeys {
            fractured: Some("fractured_item"),
            identified: Some("identified"),
            unidentified_tier: Some("unidentified_tier"),
            ..MiscFilterSchemaKeys::default()
        },
    );
    (parsed, filters, payload)
}

#[test]
fn all_32_live_poe2_v1_items_parse_match_and_preserve_exact_categories_and_hashes() {
    let (fixtures, stat_matcher, items_index) = load_corpus();

    let mut total_mods = 0usize;
    let mut matched_mods = 0usize;

    for fx in &fixtures {
        let (parsed, _filters, _payload) =
            parse_and_prepare(&fx.clipboard, &stat_matcher, &items_index);

        assert_eq!(
            parsed.trade_category, fx.expected_trade_category,
            "{} ({}) category mismatch",
            fx.id, fx.bucket
        );
        assert!(
            !matches!(
                parsed.trade_category.as_deref(),
                Some("weapon" | "armour" | "accessory" | "gem")
            ),
            "{} degraded to coarse category {:?}",
            fx.id,
            parsed.trade_category
        );
        assert_eq!(parsed.rarity, fx.expected_rarity, "{} rarity mismatch", fx.id);
        assert_eq!(
            parsed.base_type, fx.expected_base_type,
            "{} base_type mismatch",
            fx.id
        );
        assert_eq!(
            parsed.mods.len(),
            fx.expected_mod_count,
            "{} parsed mod count mismatch: {:?}",
            fx.id,
            parsed.mods.iter().map(|m| &m.text).collect::<Vec<_>>()
        );

        let truth_suffixes: Vec<&str> = fx
            .expected_truth_hashes
            .iter()
            .map(|h| h.split_once('.').map(|(_, s)| s).unwrap_or(h.as_str()))
            .collect();

        for m in &parsed.mods {
            total_mods += 1;
            let sid = m.stat_id.as_deref().unwrap_or_else(|| {
                panic!("{} unmatched mod [{}]: {}", fx.id, m.group, m.text)
            });
            matched_mods += 1;

            if !truth_suffixes.is_empty() {
                let got_suffix = sid.split_once('.').map(|(_, s)| s).unwrap_or(sid);
                assert!(
                    truth_suffixes.contains(&got_suffix),
                    "{} mod '{}' matched wrong stat_id '{}' (expected one of {:?})",
                    fx.id,
                    m.text,
                    sid,
                    fx.expected_truth_hashes
                );
                if matches!(m.group.as_str(), "fractured" | "desecrated" | "crafted") {
                    if let Some(ref eid) = m.explicit_stat_id {
                        let exp_suffix = eid.split_once('.').map(|(_, s)| s).unwrap_or(eid);
                        assert_eq!(
                            exp_suffix, got_suffix,
                            "{} mod '{}' explicit_stat_id '{}' diverged from stat_id '{}'",
                            fx.id, m.text, eid, sid
                        );
                    }
                }
            }
        }
    }

    assert_eq!(
        matched_mods, total_mods,
        "expected 100% mod match rate across all 32 PoE 2 1.0 items"
    );
    assert!(
        total_mods >= 155,
        "expected >=155 real mods verified (got {total_mods})"
    );
}

#[test]
fn smart_default_filters_and_payloads_cover_all_6_gameplay_buckets() {
    let (fixtures, stat_matcher, items_index) = load_corpus();
    let by_id: HashMap<&str, &FixtureItem> = fixtures.iter().map(|f| (f.id.as_str(), f)).collect();

    // 1. 1H Sword (Q0): Class search, 1H pDPS threshold triggers, Attack Speed + Melee Skills
    {
        let (parsed, filters, payload) =
            parse_and_prepare(&by_id["wep_01_1h_sword_q0"].clipboard, &stat_matcher, &items_index);
        assert!(!filters.match_base_type);
        assert_eq!(
            payload["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "weapon.onesword"
        );
        assert!(filters.min_pdps.unwrap_or(0.0) >= 170.0);
        assert!(parsed.weapon_stats.as_ref().is_some_and(|w| w.q20_applied));
    }

    // 2. Runed Q20 Spear: Local Crit (stat_2375316951), zero rune mods enabled
    {
        let (parsed, filters, payload) = parse_and_prepare(
            &by_id["wep_02_spear_runed_q20"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(!filters.match_base_type);
        let stat_ids: Vec<&str> = payload["query"]["stats"][0]["filters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["id"].as_str())
            .collect();
        assert!(
            stat_ids.contains(&"explicit.stat_2375316951"),
            "Spear must use Local Crit stat_2375316951, got {:?}",
            stat_ids
        );
        assert!(!stat_ids.contains(&"explicit.stat_587431675"));
        for mf in &filters.mods {
            if mf.enabled {
                if let Some(idx) = mf.source_mod_index {
                    assert_ne!(
                        parsed.mods[idx].group, "rune",
                        "socketed rune mod must never be auto-enabled"
                    );
                }
            }
        }
    }

    // 3. Caster Sceptre: Spirit selected, Allies-in-Presence Ele Res NEVER leaks into player pseudo Ele Res
    {
        let (_parsed, filters, payload) = parse_and_prepare(
            &by_id["wep_07_caster_sceptre"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(filters.min_spirit.unwrap_or(0.0) >= 120.0);
        assert!(
            !filters
                .combined_mods
                .iter()
                .any(|c| c.id == "combined_ele_res"),
            "Allies-in-Presence res must never synthesize player combined_ele_res"
        );
        let stat_ids: Vec<&str> = payload["query"]["stats"][0]["filters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["id"].as_str())
            .collect();
        assert!(!stat_ids.contains(&PSEUDO_TOTAL_ELE_RES));
    }

    // 4. Boots: Class search, exact 30% Movement Speed (not relaxed to 27%) + Total Ele Res
    {
        let (_parsed, filters, payload) = parse_and_prepare(
            &by_id["arm_04_boots_ms_res"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(!filters.match_base_type);
        let stat_filters = payload["query"]["stats"][0]["filters"].as_array().unwrap();
        let ms = stat_filters
            .iter()
            .find(|f| f["id"] == "explicit.stat_2250533757")
            .expect("Boots Movement Speed must be enabled");
        assert_eq!(ms["value"]["min"], 30.0, "Boots MS must remain exact 30%");
        assert!(stat_filters.iter().any(|f| f["id"] == PSEUDO_TOTAL_ELE_RES));
    }

    // 5. Runeforged Shield: Base-locked + Runic Ward >= 90
    {
        let (_parsed, filters, payload) = parse_and_prepare(
            &by_id["arm_05_shield_runic_ward"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(filters.match_base_type);
        assert!(filters.min_runic_ward.unwrap_or(0.0) >= 85.0);
        assert!(
            payload["query"]["filters"]["equipment_filters"]["filters"]["ward"]["min"]
                .as_f64()
                .unwrap_or(0.0)
                >= 85.0
        );
    }

    // 6. Breach Ring & Heavy Belt: Value-bearing bases stay Base-locked
    {
        let (_p1, f1, p1) =
            parse_and_prepare(&by_id["acc_01_breach_ring"].clipboard, &stat_matcher, &items_index);
        assert!(f1.match_base_type);
        assert_eq!(p1["query"]["type"], "Breach Ring");

        let (_p2, f2, p2) =
            parse_and_prepare(&by_id["acc_04_belt_charms"].clipboard, &stat_matcher, &items_index);
        assert!(f2.match_base_type);
        assert_eq!(p2["query"]["type"], "Heavy Belt");
    }

    // 7. Fractured/Crafted Reaping Staff: `68% more Spell Damage (crafted)` defaults to
    //    inclusive "Any" (`explicit.stat_2886964002`, `use_explicit_stat: true`) while preserving
    //    exact `crafted.stat_2886964002` as an opt-in origin toggle.
    {
        let (parsed, mut filters, payload) =
            parse_and_prepare(&by_id["craft_01_fractured"].clipboard, &stat_matcher, &items_index);
        let stat_ids: Vec<&str> = payload["query"]["stats"][0]["filters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["id"].as_str())
            .collect();
        assert!(
            stat_ids.contains(&"explicit.stat_2886964002"),
            "Crafted more Spell Damage must default to inclusive explicit.stat_2886964002 (Any), got {:?}",
            stat_ids
        );
        let crafted_f = filters
            .mods
            .iter_mut()
            .find(|m| m.stat_id == "crafted.stat_2886964002")
            .expect("crafted spell damage filter");
        assert_eq!(
            crafted_f.explicit_stat_id.as_deref(),
            Some("explicit.stat_2886964002")
        );
        assert!(crafted_f.use_explicit_stat);
        // Opting in to origin-specific crafted matching emits crafted.stat_2886964002
        crafted_f.use_explicit_stat = false;
        let origin_payload = build_trade2_search_payload_with_schema(
            &PriceCheckSearchRequest {
                league: "Conquerors of Wraeclast".to_string(),
                parsed_item: parsed,
                filters,
                save_history: false,
                source_locale: exile_vault_2_lib::clipboard::ClientLocale::En,
            },
            false,
            MiscFilterSchemaKeys::default(),
        );
        let origin_ids: Vec<&str> = origin_payload["query"]["stats"][0]["filters"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["id"].as_str())
            .collect();
        assert!(origin_ids.contains(&"crafted.stat_2886964002"));
    }

    // 8. Exceptional Crafting Base (Q23 Brigand Mask): Base-locked, Normal, Q>=23, iLvl>=82
    {
        let (_parsed, filters, payload) = parse_and_prepare(
            &by_id["craft_03_exceptional_base"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(filters.match_base_type);
        assert_eq!(filters.rarity_filter.as_deref(), Some("normal"));
        assert_eq!(filters.min_quality, Some(23));
        assert_eq!(filters.min_item_level, Some(82));
        assert_eq!(payload["query"]["type"], "Brigand Mask");
        assert_eq!(
            payload["query"]["filters"]["type_filters"]["filters"]["quality"]["min"],
            23
        );
        assert_eq!(
            payload["query"]["filters"]["type_filters"]["filters"]["ilvl"]["min"],
            82
        );
    }

    // 9. High-variance Uniques: 4-Socket Morior Invictus, Pipe-ID From Nothing, Tangletongue, Unid Diamond
    {
        let (_p_m, f_m, pl_m) = parse_and_prepare(
            &by_id["uniq_02_morior_invictus"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert_eq!(f_m.min_sockets, Some(4));
        assert_eq!(
            pl_m["query"]["filters"]["equipment_filters"]["filters"]["rune_sockets"]["min"],
            4
        );
        assert!(
            pl_m["query"]["stats"][0]["filters"]
                .as_array()
                .unwrap()
                .len()
                >= 2,
            "Morior Invictus must filter on its per-socket mods"
        );

        let (_p_fn, _f_fn, pl_fn) = parse_and_prepare(
            &by_id["uniq_03_from_nothing"].clipboard,
            &stat_matcher,
            &items_index,
        );
        let fn_filters = pl_fn["query"]["stats"][0]["filters"].as_array().unwrap();
        assert_eq!(fn_filters.len(), 1);
        assert!(fn_filters[0]["id"].as_str().unwrap().contains('|'));
        assert!(fn_filters[0].get("value").is_none());

        let (_p_t, _f_t, pl_t) = parse_and_prepare(
            &by_id["uniq_04_megalomaniac_or_tangletongue"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(pl_t["query"]["stats"][0]["filters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "explicit.stat_518292764"));

        let (_p_u, _f_u, pl_u) = parse_and_prepare(
            &by_id["uniq_05_unid_diamond"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(pl_u["query"].get("name").is_none());
        assert_eq!(pl_u["query"]["type"], "Diamond");
        assert_eq!(
            pl_u["query"]["filters"]["misc_filters"]["filters"]["identified"]["option"],
            "false"
        );
    }

    // 10. Non-Gear Drops: Jewels, T15 Waystone, Precursor Tablet, Skill Gem, Currencies
    {
        let (_pj, fj, plj) =
            parse_and_prepare(&by_id["non_01_rare_jewel"].clipboard, &stat_matcher, &items_index);
        assert!(fj.match_base_type);
        assert!(!plj["query"]["stats"][0]["filters"].as_array().unwrap().is_empty());

        let (_ptl, ftl, pl_tl) = parse_and_prepare(
            &by_id["non_02_timelost_jewel"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(ftl.match_base_type);
        assert!(!pl_tl["query"]["stats"][0]["filters"].as_array().unwrap().is_empty());

        let (pws, fws, pl_ws) = parse_and_prepare(
            &by_id["non_03_waystone_t15"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(!fws.match_base_type);
        assert_eq!(pws.waystone_stats.as_ref().and_then(|w| w.tier), Some(15));
        assert_eq!(
            pl_ws["query"]["filters"]["map_filters"]["filters"]["map_tier"]["min"],
            15
        );

        let (ptab, ftab, pl_tab) = parse_and_prepare(
            &by_id["non_04_precursor_tablet"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert!(ftab.match_base_type);
        assert_eq!(
            ptab.waystone_stats.as_ref().and_then(|w| w.remaining_uses),
            Some(10)
        );
        assert!(!pl_tab["query"]["stats"][0]["filters"].as_array().unwrap().is_empty());

        let (pgem, fgem, pl_gem) = parse_and_prepare(
            &by_id["non_05_skill_gem_hi"].clipboard,
            &stat_matcher,
            &items_index,
        );
        assert_eq!(pgem.gem_level, Some(19));
        assert_eq!(pgem.gem_sockets, Some(4));
        assert_eq!(pgem.quality, Some(20));
        assert_eq!(fgem.min_gem_level, Some(19));
        assert_eq!(fgem.min_gem_sockets, Some(4));
        assert_eq!(fgem.min_quality, Some(20));
        assert_eq!(
            pl_gem["query"]["filters"]["misc_filters"]["filters"]["gem_level"]["min"],
            19
        );
        assert_eq!(
            pl_gem["query"]["filters"]["misc_filters"]["filters"]["gem_sockets"]["min"],
            4
        );
        assert_eq!(
            pl_gem["query"]["filters"]["type_filters"]["filters"]["quality"]["min"],
            20
        );

        for curr_id in ["non_06_omen_and_abyss", "non_07_soul_core", "non_08_abyssal_bone"] {
            let (pc, _fc, _plc) =
                parse_and_prepare(&by_id[curr_id].clipboard, &stat_matcher, &items_index);
            assert_eq!(pc.rarity, "Currency", "{curr_id} must parse as Currency");
            assert!(
                pc.mods.is_empty(),
                "{curr_id} must emit 0 bogus unmatched mods, got {:?}",
                pc.mods
            );
        }
    }
}

#[test]
fn ordinary_bases_include_available_properties_and_each_equipment_rarity_is_explicit() {
    let (fixtures, matcher, items) = load_corpus();
    for sockets in ["Sockets: S", "Augment Sockets: 1", "Rune Sockets: 1"] {
        let clip = format!(
            "Item Class: Helmets\nRarity: Normal\nSuperior Brigand Mask\n--------\nQuality: +12%\n--------\n{sockets}\n--------\nItem Level: 64"
        );
        let (_, filters, payload) = parse_and_prepare(&clip, &matcher, &items);
        let query = &payload["query"];
        assert_eq!(query["type"], "Brigand Mask");
        assert!(query.get("name").is_none());
        assert!(filters.match_base_type);
        let types = &query["filters"]["type_filters"]["filters"];
        assert_eq!(types["rarity"]["option"], "normal");
        assert_eq!(types["ilvl"]["min"], 64);
        assert_eq!(types["quality"]["min"], 12);
        assert_eq!(query["filters"]["equipment_filters"]["filters"]["rune_sockets"]["min"], 1);
    }
    for (id, rarity) in [("arm_02_helmet", "rare"), ("uniq_01_ingenuity", "unique")] {
        let clip = &fixtures.iter().find(|fx| fx.id == id).unwrap().clipboard;
        let (_, _, payload) = parse_and_prepare(clip, &matcher, &items);
        assert_eq!(payload["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"], rarity);
    }
    let (_, _, magic) = parse_and_prepare(
        "Item Class: Helmets\nRarity: Magic\nBrigand Mask of the Bear\n--------\nItem Level: 64",
        &matcher,
        &items,
    );
    assert_eq!(magic["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"], "magic");
}

#[test]
fn exact_and_broad_presets_preserve_exceptional_bounds_and_separate_socket_types() {
    let (fixtures, matcher, items) = load_corpus();
    for (id, gem) in [
        ("non_05_skill_gem_hi", true),
        ("craft_03_exceptional_base", false),
    ] {
        let clip = &fixtures.iter().find(|fx| fx.id == id).unwrap().clipboard;
        let text = if gem {
            clip.clone()
        } else {
            format!("{clip}\nSockets: S S")
        };
        let (parsed, _, _) = parse_and_prepare(&text, &matcher, &items);
        assert_eq!(parsed.sockets, (!gem).then_some(2));
        assert_eq!(parsed.gem_sockets, gem.then_some(4));
        let signal =
            score_and_select_item_with_known_stats(&parsed, None, Some(matcher.known_stat_ids()));
        for relaxation in [0.0, 0.10] {
            let mut filters = build_suggested_filters(&parsed);
            apply_could_value_to_filters(&parsed, &signal, &mut filters, relaxation);
            // Even stale client-side socket fields must never cross item types on the wire.
            if gem {
                filters.min_sockets = Some(4);
                filters.max_sockets = Some(4);
            } else {
                filters.min_gem_sockets = Some(4);
            }
            let payload = build_trade2_search_payload_with_schema(
                &PriceCheckSearchRequest {
                    league: "Standard".into(),
                    parsed_item: parsed.clone(),
                    filters,
                    save_history: false,
                    source_locale: exile_vault_2_lib::clipboard::ClientLocale::En,
                },
                false,
                MiscFilterSchemaKeys::default(),
            );
            let groups = &payload["query"]["filters"];
            let rune = &groups["equipment_filters"]["filters"]["rune_sockets"];
            let support = &groups["misc_filters"]["filters"]["gem_sockets"];
            if gem {
                assert_eq!(support["min"], 4);
                assert!(rune.is_null());
            } else {
                assert_eq!(rune["min"], 2);
                assert!(support.is_null());
                assert_eq!(groups["type_filters"]["filters"]["quality"]["min"], 23);
                assert_eq!(groups["type_filters"]["filters"]["ilvl"]["min"], 82);
            }
        }
    }
}

#[test]
fn anonymous_count_enforces_edited_and_relaxed_member_bounds() {
    let (fixtures, matcher, items) = load_corpus();
    let ring = fixtures
        .iter()
        .find(|fx| fx.id == "acc_01_breach_ring")
        .unwrap();
    let (parsed_item, filters, _) = parse_and_prepare(&ring.clipboard, &matcher, &items);
    let mut req = PriceCheckSearchRequest {
        league: "Standard".into(),
        parsed_item,
        filters,
        save_history: false,
        source_locale: exile_vault_2_lib::clipboard::ClientLocale::En,
    };
    for cf in &mut req.filters.combined_mods {
        cf.enabled = false;
    }
    let idx = req
        .filters
        .combined_mods
        .iter()
        .position(|cf| {
            cf.pseudo_stat_id.is_none() && cf.single_stat_id.is_none() && cf.stat_entries.len() >= 2
        })
        .expect("mixed elemental attack rolls");
    for bound in [10.0, 9.0] {
        let row = &mut req.filters.combined_mods[idx];
        row.enabled = true;
        row.mode = "count".into();
        row.count_min = 1;
        row.min = None;
        row.max = None;
        row.per_stat_min = Some(bound);
        for anonymous in [true, false] {
            let body = build_trade2_search_payload_with_schema(
                &req,
                anonymous,
                MiscFilterSchemaKeys::default(),
            );
            let group = body["query"]["stats"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["type"] == "count")
                .unwrap();
            assert_eq!(group["value"]["min"], 1);
            let entries = group["filters"].as_array().unwrap();
            assert!(entries.len() >= 2);
            assert!(entries.iter().all(|e| e["value"]["min"] == bound));
        }
    }
}

#[test]
fn negated_polarity_mods_emit_max_bound_not_min_in_trade2_payload() {
    let (min_b, max_b) = relaxed_bounds_for_mod(Some(-55.0), true, false, 0.10);
    assert_eq!(min_b, None, "negated negative roll must not set min");
    assert_eq!(
        max_b,
        Some(-49.0),
        "negated -55% relaxed 10% upward toward 0 must be -49"
    );

    let parsed = parse_full_poe2_item(
        "Item Class: Helmets\nRarity: Rare\nDread Crown\nAncestral Tiara\n--------\nItem Level: 81\n--------\n55% reduced Attribute Requirements",
        None,
    )
    .unwrap();
    let req = PriceCheckSearchRequest {
        league: "Conquerors of Wraeclast".to_string(),
        parsed_item: parsed,
        filters: PriceCheckFilterState {
            match_base_type: false,
            mods: vec![PriceCheckModFilter {
                stat_id: "explicit.stat_3639275092".to_string(),
                explicit_stat_id: None,
                use_explicit_stat: false,
                enabled: true,
                min: min_b,
                max: max_b,
                source_mod_index: Some(0),
                is_fractured_twin: false,
                ..Default::default()
            }],
            ..Default::default()
        },
        save_history: false,
        source_locale: exile_vault_2_lib::clipboard::ClientLocale::En,
    };
    let payload =
        build_trade2_search_payload_with_schema(&req, false, MiscFilterSchemaKeys::default());
    let f0 = &payload["query"]["stats"][0]["filters"][0];
    assert!(f0["value"].get("min").is_none());
    assert_eq!(f0["value"]["max"], -49.0);
}

#[tokio::test]
async fn anti_price_fixer_stats_and_sliding_window_limiter_regression() {
    let mk = |ex: f64, is_merchant: bool| TradeListingRow {
        id: format!("row-{ex}"),
        item_name: "Ingenuity".to_string(),
        base_type: "Utility Belt".to_string(),
        rarity: "Unique".to_string(),
        price_amount: ex,
        price_currency: "exalted".to_string(),
        value_exalt: Some(ex),
        value_divine: Some(ex / 200.0),
        indexed_at: String::new(),
        account_name: "seller".to_string(),
        online_status: Some("online".to_string()),
        is_merchant,
        gold_fee: if is_merchant { Some(200) } else { None },
        whisper: None,
        item_level: Some(82),
        item_quality: None,
        corrupted: false,
        twice_corrupted: false,
        icon_url: String::new(),
        weighted_score: None,
        weighted_score_source: None,
        weighted_group_scores: None,
        item_json: "{}".to_string(),
    };

    // 3 whisper bait listings (1 ex) ahead of 7 genuine 60-90 ex Instant Buyout listings
    let listings = vec![
        mk(1.0, false),
        mk(1.0, false),
        mk(2.0, false),
        mk(60.0, true),
        mk(65.0, true),
        mk(70.0, true),
        mk(75.0, true),
        mk(80.0, true),
        mk(85.0, true),
        mk(90.0, true),
    ];
    let stats = compute_price_stats_from_listings(&listings, Some(200.0));
    assert_eq!(stats.excluded_outlier_count, 3);
    assert_eq!(stats.min_exalt, Some(60.0));
    assert_eq!(stats.median_exalt, Some(75.0));

    // Flat 1-exalt cheap market must NEVER be trimmed
    let flat_1ex: Vec<TradeListingRow> = (0..10).map(|_| mk(1.0, true)).collect();
    let flat_stats = compute_price_stats_from_listings(&flat_1ex, Some(200.0));
    assert_eq!(flat_stats.excluded_outlier_count, 0);
    assert_eq!(flat_stats.median_exalt, Some(1.0));

    // Sliding-window limiter must never lock for hours on 600:21600:3600 window
    let limiter = GggRateLimiter::new(Duration::from_millis(10));
    let mut headers = HeaderMap::new();
    headers.insert("x-rate-limit-rules", HeaderValue::from_static("Ip"));
    headers.insert(
        "x-rate-limit-ip",
        HeaderValue::from_static("5:10:60,15:60:300,30:300:1800,600:21600:3600"),
    );
    headers.insert(
        "x-rate-limit-ip-state",
        HeaderValue::from_static("1:10:0,2:60:0,3:300:0,599:21600:0"),
    );
    limiter
        .update_from_headers_scoped("trade2:search", &headers)
        .await;
    assert_eq!(limiter.peek_wait_secs("trade2:search").await, 0);
    assert!(limiter
        .try_acquire_scoped("trade2:search", Duration::from_secs(4))
        .await
        .is_ok());
}
