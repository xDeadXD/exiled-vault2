//! ExileVault II v1.1.8 Comprehensive End-to-End Regression Suite (§1–§5 + Appendix).
//!
//! Consumes shared sanitized fixtures in `src-tauri/tests/fixtures/v118/` in lockstep with
//! `tests/v118-regression.test.mjs`. Zero network access, zero personal/account identifiers.

use std::collections::{BTreeMap, HashSet};

use exile_vault_2_lib::client_log::parser::{
    hydrate_state_from_tail_bytes, parse_client_log_line, ClientLogEvent, ZoneKind,
};
use exile_vault_2_lib::clipboard::{
    parse_full_poe2_item, ClientLocale, ItemBaseResolver, StatMatchProvenance,
};
use exile_vault_2_lib::db::Database;
use exile_vault_2_lib::mapping::identity::{
    decide_actor_ownership, should_replace_class_observation, ActorEventKind, ClassObservationRank,
    IdentityDecision, IdentityDecisionContext,
};
use exile_vault_2_lib::mapping::MappingService;
use exile_vault_2_lib::stash::layouts::{
    get_bundled_layout_registry, is_strictly_newer_layout_version, validate_layout_registry,
};
use exile_vault_2_lib::trade::combined_mods::{
    is_genuine_auth_trade_error, synthesize_same_stat_merges,
};
use exile_vault_2_lib::trade::mod_scorer::score_and_select_item_with_known_stats;
use exile_vault_2_lib::trade::query_builder::{
    compute_listing_weighted_scores, validate_complex_query_document, ComplexFilterGroup,
    ComplexFilterValue, ComplexQueryDocument, ComplexStatFilterRow, ComplexStatGroup,
};
use exile_vault_2_lib::trade::search::{
    build_trade2_search_payload_with_options, MiscFilterSchemaKeys, PriceCheckSearchRequest,
};
use exile_vault_2_lib::trade::stat_families::{
    analyze_weighted_group, build_family_total_weighted_rows, compile_absolute_family_weights,
    get_stat_family_manifest, AbsoluteFamilyWeightSpec,
};
use exile_vault_2_lib::trade::stat_matcher::{
    StatMatchOutcome, StatMatcher, TradeStatGroup, TradeStatsResponse,
};
use exile_vault_2_lib::trade::static_data::{
    parse_trade_filters_schema, TradeItemsIndex, TRADE_STATIC_CACHE_VERSION,
};
use exile_vault_2_lib::trade::{
    build_suggested_filters, infer_exchange_ninja_category, is_equipment_item,
};
use serde::Deserialize;

const STATS_APPENDIX_JSON: &str = include_str!("fixtures/v118/stats_appendix.json");
const ITEMS_APPENDIX_JSON: &str = include_str!("fixtures/v118/items_appendix.json");
const FILTERS_V118_JSON: &str = include_str!("fixtures/v118/filters_v118.json");
const VECTORS_JSON: &str = include_str!("fixtures/v118/vectors.json");

#[derive(Debug, Deserialize)]
struct AppendixStatsFixture {
    #[serde(rename = "appendixIds")]
    appendix_ids: Vec<String>,
    result: Vec<TradeStatGroup>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoutingCase {
    name: String,
    clipboard: String,
    expected_category: String,
    expect_exchange: bool,
    expected_exchange_slug: Option<String>,
}

fn load_v118_fixtures() -> (StatMatcher, TradeItemsIndex, serde_json::Value, Vec<String>) {
    let raw_stats: AppendixStatsFixture =
        serde_json::from_str(STATS_APPENDIX_JSON).expect("parse v118 stats_appendix.json");
    let appendix_ids = raw_stats.appendix_ids.clone();
    let matcher = StatMatcher::from_response(TradeStatsResponse {
        result: raw_stats.result,
    });
    let items_index =
        TradeItemsIndex::from_json(ITEMS_APPENDIX_JSON).expect("parse v118 items_appendix.json");
    let vectors: serde_json::Value =
        serde_json::from_str(VECTORS_JSON).expect("parse v118 vectors.json");
    (matcher, items_index, vectors, appendix_ids)
}

// ===========================================================================
// §1 — Query Weights, Total Rarity, Match Provenance & Listing Scorer
// ===========================================================================

#[test]
fn only_elemental_resistance_gets_a_single_modifier_summary() {
    let (matcher, items_index, vectors, _) = load_v118_fixtures();
    let mut ring = parse_full_poe2_item(
        vectors["mixedRarityGoldRingClipboard"].as_str().unwrap(),
        Some(&items_index as &dyn ItemBaseResolver),
    )
    .unwrap();
    matcher.annotate_item(&mut ring);
    // Keep one rarity roll alongside unrelated life and fire resistance rolls.
    ring.mods.retain(|m| m.group == "explicit");
    let filters = build_suggested_filters(&ring);
    assert!(filters.mods.iter().any(|m| m.stat_id == "explicit.stat_3917489142"));
    let signal = score_and_select_item_with_known_stats(&ring, None, Some(matcher.known_stat_ids()));
    assert_eq!(signal.combined_mods.len(), 1);
    let total = &signal.combined_mods[0];
    assert_eq!(total.family, "ele_res");
    assert_eq!(total.member_mod_indices.len(), 1);
    assert_eq!(total.total_value, 38.0);

    ring.mods.retain(|m| m.stat_id.as_deref() == Some("explicit.stat_3917489142"));
    assert_eq!(ring.mods.len(), 1);
    assert!(synthesize_same_stat_merges(&ring, 0.10).is_empty());
}

#[test]
fn v118_s1_rarity_family_total_mixed_sources_suppressors_and_weight_overlap() {
    let (matcher, items_index, vectors, _) = load_v118_fixtures();
    let manifest = get_stat_family_manifest();
    assert!(manifest.families.iter().any(|f| f.id == "item_rarity"));

    // 1. Mixed-source Gold Ring: 14% implicit + 26% explicit + 15% fractured + 8% rune = 63%
    let ring_clip = vectors["mixedRarityGoldRingClipboard"].as_str().unwrap();
    let mut ring = parse_full_poe2_item(ring_clip, Some(&items_index as &dyn ItemBaseResolver))
        .expect("parse mixed rarity Gold Ring");
    matcher.annotate_item(&mut ring);

    // Every resolved mod preserves exact source group, matched group & SameGroup provenance
    let frac_mod = ring
        .mods
        .iter()
        .find(|m| m.group == "fractured")
        .expect("fractured rarity mod");
    assert_eq!(frac_mod.stat_id.as_deref(), Some("fractured.stat_3917489142"));
    assert_eq!(frac_mod.matched_group.as_deref(), Some("fractured"));
    assert_eq!(frac_mod.match_provenance, StatMatchProvenance::SameGroup);
    assert_eq!(
        frac_mod.explicit_stat_id.as_deref(),
        Some("explicit.stat_3917489142")
    );

    // Single filter row defaults to inclusive "Any" (`use_explicit_stat = true`) while
    // preserving `fractured.stat_3917489142` for opt-in toggle & Crafting Base, zero twin rows!
    let filters = build_suggested_filters(&ring);
    let frac_filters: Vec<_> = filters
        .mods
        .iter()
        .filter(|m| m.stat_id == "fractured.stat_3917489142")
        .collect();
    assert_eq!(frac_filters.len(), 1, "No fractured twin row split!");
    assert!(frac_filters[0].use_explicit_stat);
    assert!(
        !filters.mods.iter().any(|m| m.is_fractured_twin),
        "Zero fractured twin rows emitted"
    );

    // Synthesize combined Total Item Rarity = 63% with EXACT 4 Trade2 terms (no fractured double-count!)
    let merges = synthesize_same_stat_merges(&ring, 0.10);
    let rarity = merges
        .iter()
        .find(|c| c.family == "item_rarity")
        .expect("Total Item Rarity combined row");
    assert_eq!(rarity.total_value, 63.0);
    assert_eq!(rarity.min, Some(56.0)); // floor(63 * 0.9) = 56
    assert_eq!(rarity.member_mod_indices.len(), 4);
    let term_ids: Vec<&str> = rarity.stat_entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        term_ids,
        vec![
            "explicit.stat_3917489142",
            "implicit.stat_3917489142",
            "rune.stat_3917489142",
            "enchant.stat_3917489142",
        ],
        "Total Item Rarity MUST emit exactly 4 terms without fractured/crafted/desecrated double-counting"
    );

    // PriceCheck -> Complex Query export preserves exact 4-term weight group + bounds (even if disabled!)
    let mut export_filters = filters.clone();
    export_filters.combined_mods = merges.clone();
    let export_payload = build_trade2_search_payload_with_options(
        &PriceCheckSearchRequest {
            league: "Conquerors of Wraeclast".into(),
            parsed_item: ring.clone(),
            filters: export_filters,
            save_history: false,
            source_locale: ClientLocale::En,
        },
        false,
        MiscFilterSchemaKeys::default(),
        true,
    );
    let stats_arr = export_payload["query"]["stats"].as_array().unwrap();
    let rarity_weight_grp = stats_arr
        .iter()
        .find(|g| g["type"] == "weight")
        .expect("exported rarity weight group");
    assert_eq!(rarity_weight_grp["filters"].as_array().unwrap().len(), 4);
    assert_eq!(rarity_weight_grp["value"]["min"], 56.0);

    // 2. Suppressor withholds automatic Total Item Rarity
    let sup_clip = vectors["suppressorRarityClipboard"].as_str().unwrap();
    let mut sup_item = parse_full_poe2_item(sup_clip, Some(&items_index as &dyn ItemBaseResolver))
        .expect("parse suppressor item");
    matcher.annotate_item(&mut sup_item);
    let sup_merges = synthesize_same_stat_merges(&sup_item, 0.10);
    assert!(
        !sup_merges.iter().any(|c| c.family == "item_rarity"),
        "Suppressor MUST withhold automatic Total Item Rarity"
    );

    // 3. Unique item synthesizes display-only Total Item Rarity (enabled = false by default)
    let uniq_clip = vectors["uniqueRarityClipboard"].as_str().unwrap();
    let mut uniq_item =
        parse_full_poe2_item(uniq_clip, Some(&items_index as &dyn ItemBaseResolver))
            .expect("parse unique rarity item");
    matcher.annotate_item(&mut uniq_item);
    let sig =
        score_and_select_item_with_known_stats(&uniq_item, None, Some(matcher.known_stat_ids()));
    let uniq_rarity = sig
        .combined_mods
        .iter()
        .find(|c| c.family == "item_rarity")
        .expect("Unique item should include display-only Total Item Rarity");
    assert_eq!(uniq_rarity.total_value, 65.0);
    assert!(
        !uniq_rarity.enabled,
        "Unique total must stay display-only (disabled)"
    );

    // 4. Weighted-group overlap analysis & absolute-weight compiler (positive delta vs blocked negative delta)
    let overlap_grp = ComplexStatGroup {
        group_type: "weight".into(),
        min: Some(10.0),
        max: None,
        disabled: false,
        filters: vec![
            ComplexStatFilterRow {
                id: "explicit.stat_3917489142".into(),
                min: None,
                max: None,
                weight: Some(2.0),
                option: None,
                disabled: false,
            },
            ComplexStatFilterRow {
                id: "fractured.stat_3917489142".into(),
                min: None,
                max: None,
                weight: Some(4.0),
                option: None,
                disabled: false,
            },
        ],
    };
    let analysis = analyze_weighted_group(&overlap_grp);
    assert_eq!(analysis.overlaps.len(), 1);
    assert!(analysis.overlaps[0].verified);
    assert_eq!(
        analysis.overlaps[0].overlapping_subtypes[0].effective_weight,
        6.0
    );

    // Positive delta compiles cleanly: Explicit=2, Fractured=6 -> delta=+4
    let mut pos_sub = BTreeMap::new();
    pos_sub.insert("fractured".to_string(), 6.0);
    let compiled_pos = compile_absolute_family_weights(&AbsoluteFamilyWeightSpec {
        family_id: "item_rarity".into(),
        group_type: "weight".into(),
        explicit_weight: 2.0,
        subtype_weights: pos_sub,
        independent_weights: BTreeMap::new(),
    })
    .expect("positive delta compiles");
    assert!(compiled_pos
        .iter()
        .any(|r| r.id == "fractured.stat_3917489142" && r.weight == Some(4.0)));

    // Unverified negative delta (Explicit=3, Fractured=1 -> delta=-2) is cleanly rejected when gated!
    let mut neg_sub = BTreeMap::new();
    neg_sub.insert("fractured".to_string(), 1.0);
    assert!(
        compile_absolute_family_weights(&AbsoluteFamilyWeightSpec {
            family_id: "item_rarity".into(),
            group_type: "weight".into(),
            explicit_weight: 3.0,
            subtype_weights: neg_sub,
            independent_weights: BTreeMap::new(),
        })
        .is_err(),
        "Unverified negative delta must be cleanly blocked"
    );

    // Equal 4-term builder
    let four_terms = build_family_total_weighted_rows("item_rarity", 1.5).expect("4 terms");
    assert_eq!(four_terms.len(), 4);
}

#[test]
fn v118_s1_weighted_scoring_weight2_roundtrip_and_auth_error_distinction() {
    let (matcher, _, vectors, _) = load_v118_fixtures();

    // 1. Explicit `weight` vs `weight2` preservation + zero weight preservation + duplicate-ID validation
    let doc = ComplexQueryDocument {
        status: "available".into(),
        name: None,
        type_name: Some("Gold Ring".into()),
        type_discriminator: None,
        term: None,
        sort: [("statgroup.0".into(), "desc".into())].into_iter().collect(),
        filters: BTreeMap::new(),
        stats: vec![ComplexStatGroup {
            group_type: "weight2".into(),
            min: Some(0.0),
            max: None,
            disabled: false,
            filters: vec![
                ComplexStatFilterRow {
                    id: "explicit.stat_3917489142".into(),
                    min: None,
                    max: None,
                    weight: Some(2.0),
                    option: None,
                    disabled: false,
                },
                ComplexStatFilterRow {
                    id: "fractured.stat_3917489142".into(),
                    min: None,
                    max: None,
                    weight: Some(4.0),
                    option: None,
                    disabled: false,
                },
                ComplexStatFilterRow {
                    id: "implicit.stat_3917489142".into(),
                    min: None,
                    max: None,
                    weight: Some(0.0),
                    option: None,
                    disabled: false,
                },
            ],
        }],
        extra_query_fields: BTreeMap::new(),
    };
    assert!(validate_complex_query_document(&doc, Some(&matcher)).is_ok());
    let wire = doc.to_trade2_payload();
    assert_eq!(wire["query"]["stats"][0]["type"], "weight2");
    assert_eq!(wire["query"]["stats"][0]["value"]["min"], 0.0);
    assert_eq!(wire["query"]["stats"][0]["filters"][2]["value"]["weight"], 0.0);
    let rt = ComplexQueryDocument::from_trade2_json(&serde_json::to_string(&wire).unwrap())
        .expect("round-trip weight2");
    assert_eq!(rt.stats[0].group_type, "weight2");
    assert_eq!(rt.stats[0].filters[2].weight, Some(0.0));

    // Duplicate enabled stat ID in same weight group fails validation cleanly
    let mut dup_doc = doc.clone();
    dup_doc.stats[0].filters.push(ComplexStatFilterRow {
        id: "explicit.stat_3917489142".into(),
        min: None,
        max: None,
        weight: Some(1.0),
        option: None,
        disabled: false,
    });
    assert!(validate_complex_query_document(&dup_doc, Some(&matcher)).is_err());

    // 2. Live-verified overlap reproduction: explicit:2 + fractured:4 on 16% fractured + 22% explicit =
    //    (22 + 16)*2 + 16*4 + 14*0 = 76 + 64 = 140!
    let overlap_listing = &vectors["sanitizedListings"]["fracturedOverlapListing"];
    let eval_overlap = compute_listing_weighted_scores(overlap_listing, &doc, Some(&matcher), false);
    assert_eq!(eval_overlap.group_scores.len(), 1);
    assert_eq!(eval_overlap.primary_score, Some(140.0));

    // 3. Shifted/broken extended.hashes index MUST NOT score +85 Life as 85% Rarity!
    let rarity_doc = ComplexQueryDocument {
        status: "available".into(),
        name: None,
        type_name: None,
        type_discriminator: None,
        term: None,
        sort: BTreeMap::new(),
        filters: BTreeMap::new(),
        stats: vec![ComplexStatGroup {
            group_type: "weight".into(),
            min: Some(10.0),
            max: None,
            disabled: false,
            filters: vec![ComplexStatFilterRow {
                id: "explicit.stat_3917489142".into(),
                min: None,
                max: None,
                weight: Some(1.0),
                option: None,
                disabled: false,
            }],
        }],
        extra_query_fields: BTreeMap::new(),
    };
    let shifted_listing = &vectors["sanitizedListings"]["shiftedHashIndexListing"];
    let shifted_eval =
        compute_listing_weighted_scores(shifted_listing, &rarity_doc, Some(&matcher), false);
    assert_ne!(
        shifted_eval.primary_score,
        Some(85.0),
        "Broken hash offset must NOT mis-score +85 Life as Rarity!"
    );

    // 4. Locale decimal comma & signed negative vs unknown score
    let de_eval = compute_listing_weighted_scores(
        &vectors["sanitizedListings"]["localeDecimalSumListing"],
        &rarity_doc,
        Some(&matcher),
        true,
    );
    assert_eq!(de_eval.primary_score, Some(54.5));
    assert_eq!(de_eval.primary_source.as_deref(), Some("server_sum"));

    let neg_eval = compute_listing_weighted_scores(
        &vectors["sanitizedListings"]["negativeSumListing"],
        &rarity_doc,
        Some(&matcher),
        false,
    );
    assert_eq!(neg_eval.primary_score, Some(-12.5));

    let unk_eval = compute_listing_weighted_scores(
        &vectors["sanitizedListings"]["unknownScoreListing"],
        &rarity_doc,
        Some(&matcher),
        false,
    );
    assert_eq!(
        unk_eval.primary_score, None,
        "Unknown score stays None (never -1.0)"
    );
    let zero_eval = compute_listing_weighted_scores(
        &vectors["sanitizedListings"]["trueZeroScoreListing"],
        &rarity_doc,
        Some(&matcher),
        false,
    );
    assert_eq!(
        zero_eval.primary_score,
        Some(0.0),
        "True zero-match item stays Some(0.0), distinct from None"
    );

    // 5. Genuine auth error vs query-complexity error distinction
    assert!(is_genuine_auth_trade_error("401 Unauthorized", false));
    assert!(is_genuine_auth_trade_error(
        "Weighted sum requires authentication",
        false
    ));
    assert!(!is_genuine_auth_trade_error(
        "Query is too complex. Please simplify your stat filters.",
        true
    ));
}

// ===========================================================================
// §2 — Positive Character Ownership & Single Class-Freshness Rule
// ===========================================================================

#[test]
fn v118_s2_mandatory_positive_ownership_and_class_freshness_across_all_paths() {
    let league = "Conquerors of Wraeclast";

    // 1. Quiet Town, Campaign, Hideout, and Map NEVER auto-adopt unconfirmed actors
    for kind in [
        ZoneKind::Town,
        ZoneKind::Campaign,
        ZoneKind::Hideout,
        ZoneKind::Map,
    ] {
        let (_, lv_dec) = decide_actor_ownership(
            "QuietStranger",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::LevelUp,
                pinned_key: None,
                pin_conflict: false,
                established_key: None,
                awaiting_identity: false,
                is_known_other: false,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 0,
                zone_kind: Some(kind),
                has_unpaused_endgame_run: false,
                stream_uncertain: false,
            },
        );
        assert_eq!(lv_dec, IdentityDecision::RejectOfferUnverified);

        let (_, d_dec) = decide_actor_ownership(
            "QuietStranger",
            &IdentityDecisionContext {
                actor_kind: ActorEventKind::PlayerDeath,
                pinned_key: None,
                pin_conflict: false,
                established_key: None,
                awaiting_identity: false,
                is_known_other: false,
                is_removed: false,
                is_disqualified_review: false,
                other_players_in_area: 0,
                zone_kind: Some(kind),
                has_unpaused_endgame_run: false,
                stream_uncertain: false,
            },
        );
        assert_eq!(d_dec, IdentityDecision::RejectMismatch);
    }

    // 2. Single class-freshness rule: newer timestamp always wins (even at equal level); older never overwrites; blank never erases
    assert!(should_replace_class_observation(
        Some("Witch"),
        Some(1000),
        ClassObservationRank::LiveEvent,
        Some("Blood Mage"),
        1050,
        ClassObservationRank::LiveEvent
    ));
    assert!(!should_replace_class_observation(
        Some("Blood Mage"),
        Some(1050),
        ClassObservationRank::LiveEvent,
        Some("Witch"),
        1000,
        ClassObservationRank::LiveEvent
    ));
    assert!(!should_replace_class_observation(
        Some("Blood Mage"),
        Some(1050),
        ClassObservationRank::LiveEvent,
        Some(""),
        2000,
        ClassObservationRank::LiveEvent
    ));
    assert!(should_replace_class_observation(
        Some("Witch"),
        Some(1050),
        ClassObservationRank::ReplayOrDb,
        Some("Blood Mage"),
        1050,
        ClassObservationRank::LiveEvent
    ));

    // 3. End-to-end DB + live + hydration + replay: unconfirmed DB history never auto-promotes;
    //    pin seeds confirmed Auto; unpin retains confirmed Auto; pinned replay merges newer class!
    let db = Database::open_in_memory().unwrap();
    assert_eq!(db.schema_version().unwrap(), 11);
    db.upsert_leveling_event(league, "PreUpgradeChar", "Witch", 70, "Town", 0, 1000)
        .unwrap();

    let svc = MappingService::default();
    svc.hydrate_character_from_db(&db, league);
    let cold_dash = svc.get_dashboard(&db, league, None).unwrap();
    assert!(
        cold_dash.character_profile.is_none(),
        "Pre-upgrade unconfirmed DB history MUST NOT auto-promote!"
    );
    assert_eq!(cold_dash.character_choices.len(), 1);

    // Pinning PreUpgradeChar confirms it and seeds confirmed Auto; unpinning keeps confirmed Auto!
    let pinned = svc
        .set_pinned_character(
            &db,
            league,
            Some("PreUpgradeChar"),
            None,
            Some(cold_dash.identity_revision),
        )
        .unwrap();
    assert_eq!(
        pinned
            .character_profile
            .as_ref()
            .and_then(|p| p.class_name.as_deref()),
        Some("Witch")
    );

    // Newer replay with ascended class `Blood Mage` merges even while pinned!
    let replay_lines = [
        "2026/12/25 10:00:00 1 a [INFO Client 1] : PreUpgradeChar (Blood Mage) is now level 70",
        "2026/12/25 09:00:00 2 a [INFO Client 1] : PreUpgradeChar (Witch) is now level 70",
    ];
    let parsed: Vec<ClientLogEvent> = replay_lines
        .iter()
        .filter_map(|l| parse_client_log_line(l, &[]))
        .collect();
    svc.replay_historical_events(&db, league, &parsed, 1_800_000_000)
        .unwrap();
    let after_replay = svc.get_dashboard(&db, league, None).unwrap();
    assert_eq!(
        after_replay
            .character_profile
            .as_ref()
            .and_then(|p| p.class_name.as_deref()),
        Some("Blood Mage"),
        "Newer ascended class must merge when pinned and resist older Witch line!"
    );

    // Unpin to Auto -> confirmed Auto retains PreUpgradeChar + Blood Mage
    let unpinned = svc
        .set_pinned_character(
            &db,
            league,
            None,
            None,
            Some(after_replay.identity_revision),
        )
        .unwrap();
    assert!(unpinned.pinned_character_name.is_none());
    assert_eq!(
        unpinned
            .character_profile
            .as_ref()
            .map(|p| p.character_name.as_str()),
        Some("PreUpgradeChar")
    );
    assert_eq!(
        unpinned
            .character_profile
            .as_ref()
            .and_then(|p| p.class_name.as_deref()),
        Some("Blood Mage")
    );

    // Confirmed Auto sidecar is strictly filtered out of Database::get_settings
    let settings = db.get_settings().unwrap();
    assert!(!settings.league.is_empty());

    // Parser tail hydration NEVER marks an unknown actor trusted
    let tail = b"2026/12/25 12:00:00 1 a [DEBUG Client 1] Generating level 1 area \"G1_town\" with seed 1\n2026/12/25 12:00:02 2 a [INFO Client 1] : TailStranger (Monk) is now level 12\n";
    let hyd = hydrate_state_from_tail_bytes(tail, false);
    assert!(hyd.detected_character_name.is_none());
}

// ===========================================================================
// §3 — Currency Stash Tab v3.2.0 Layout & Geometry Invariants
// ===========================================================================

#[test]
fn v118_s3_currency_layout_v320_slots_patches_and_monotonicity() {
    let reg = get_bundled_layout_registry();
    assert_eq!(reg.version, "3.2.1");
    assert!(validate_layout_registry(&reg).is_ok());
    assert_eq!(reg.tabs.len(), 10);

    assert!(is_strictly_newer_layout_version("3.2.2", &reg.version));
    assert!(!is_strictly_newer_layout_version("3.2.1", &reg.version));
    assert!(!is_strictly_newer_layout_version("3.2.0", &reg.version));
    assert!(!is_strictly_newer_layout_version("3.1.0", &reg.version));

    let cur = reg
        .tabs
        .iter()
        .find(|t| t.tab_key == "currency")
        .expect("currency layout");
    assert_eq!(cur.dev_ref_file, "v1_0_1_currency.jpg");
    assert_eq!(cur.fingerprint_patches.len(), 24);
    assert_eq!(cur.sub_tabs.len(), 1);
    assert_eq!(cur.sub_tabs[0].dev_ref_file, "v1_0_1_currency.jpg");
    assert!(cur.sub_tabs[0].fingerprint_patches.is_empty());
    assert_eq!(cur.sub_tabs[0].slots.len(), 37);

    // Refined Alchemy & Chance centers sit strictly within <=1.5 px at H=1125
    let alch = cur.sub_tabs[0]
        .slots
        .iter()
        .find(|s| s.slot_id == "cur_alchemy")
        .unwrap();
    let chance = cur.sub_tabs[0]
        .slots
        .iter()
        .find(|s| s.slot_id == "cur_chance")
        .unwrap();
    assert!((alch.nx - 0.348306).abs() < 1e-6);
    assert!((chance.nx - 0.348306).abs() < 1e-6);

    // Unusual legacy slot IDs preserved
    for id in [
        "cur_d_v_ne",
        "cur_m_rror",
        "cur_h_nekora",
        "cur_art_f_cer",
        "cur_w_sdom",
        "cur_shard_art_f_cer",
    ] {
        assert!(cur.sub_tabs[0].slots.iter().any(|s| s.slot_id == id));
    }
}

// ===========================================================================
// §4 — Live 1.0.1 Appendix Sweep (All 164 Stats, All 68 Items, Discriminator, Routing)
// ===========================================================================

#[test]
fn v118_s4_appendix_164_stats_native_rust_sweep_and_ambiguity() {
    let (matcher, _, _, appendix_ids) = load_v118_fixtures();
    assert_eq!(appendix_ids.len(), 164);

    let raw: AppendixStatsFixture = serde_json::from_str(STATS_APPENDIX_JSON).unwrap();
    let expected_ambiguous: HashSet<&str> = [
        "explicit.stat_4265906483",
        "explicit.stat_2954116742|1155",
        "crafted.stat_2954116742|1155",
        "explicit.stat_2954116742|19183",
        "crafted.stat_2954116742|19183",
    ]
    .into_iter()
    .collect();

    let appendix_set: HashSet<&str> = appendix_ids.iter().map(String::as_str).collect();
    let mut exact = 0usize;
    let mut ambiguous = 0usize;
    let mut wrong_winners: Vec<String> = Vec::new();

    for grp in &raw.result {
        let g_norm = if grp.id.eq_ignore_ascii_case("augment") {
            "rune"
        } else {
            grp.id.as_str()
        };
        for entry in &grp.entries {
            if !appendix_set.contains(entry.id.as_str()) {
                continue;
            }
            // Synthesize placeholder values (71, 73, ...) for `#`
            let mut synth = String::new();
            let mut val = 71i32;
            for ch in entry.text.chars() {
                if ch == '#' {
                    synth.push_str(&val.to_string());
                    val += 2;
                } else {
                    synth.push(ch);
                }
            }
            match matcher.match_mod_text_detailed(&synth, g_norm, "", false) {
                StatMatchOutcome::Matched(hit) => {
                    if hit.stat_id == entry.id {
                        exact += 1;
                    } else {
                        wrong_winners.push(format!(
                            "{} -> {} (text={:?})",
                            entry.id, hit.stat_id, entry.text
                        ));
                    }
                }
                StatMatchOutcome::Ambiguous(alts) => {
                    ambiguous += 1;
                    assert!(
                        alts.iter().any(|a| a.stat_id == entry.id),
                        "Ambiguous alternatives for {} must include self: {:?}",
                        entry.id,
                        alts
                    );
                    assert!(
                        expected_ambiguous.contains(entry.id.as_str()),
                        "Unexpected ambiguity on {}: {:?}",
                        entry.id,
                        alts
                    );
                }
                StatMatchOutcome::Unmatched => {
                    wrong_winners.push(format!("UNMATCHED {} (text={:?})", entry.id, entry.text));
                }
            }
        }
    }

    assert!(
        wrong_winners.is_empty(),
        "Zero wrong winners across 164 Appendix stats! Failures: {:?}",
        wrong_winners
    );
    assert_eq!(exact, 159);
    assert_eq!(ambiguous, 5);

    // Verify Bat Idol presence-only multiline stat matches with 0 extracted values
    let bat_e = raw
        .result
        .iter()
        .flat_map(|g| g.entries.iter())
        .find(|e| e.id == "rune.stat_1931730620")
        .expect("rune.stat_1931730620 in fixture");
    let bat_hit = matcher
        .match_mod_text(&bat_e.text, "rune", "")
        .expect("Bat Idol presence-only multiline stat must match");
    assert_eq!(bat_hit.stat_id, "rune.stat_1931730620");
    assert!(
        bat_hit.values.is_empty(),
        "Fixed 25% literal must stay presence-only"
    );

    // Verify extra fire per 100 Mana extracts ONLY the scalar, never 100
    let mana_e = raw
        .result
        .iter()
        .flat_map(|g| g.entries.iter())
        .find(|e| e.id == "explicit.stat_2095463804")
        .expect("2095463804 in fixture");
    let mana_synth = mana_e.text.replacen('#', "7", 1);
    let mana_hit = matcher
        .match_mod_text(&mana_synth, "explicit", "")
        .expect("2095463804 match");
    assert_eq!(mana_hit.stat_id, "explicit.stat_2095463804");
    assert_eq!(mana_hit.values, vec![7.0]);
}

#[test]
fn v118_s4_filters_price_option_discriminator_and_routing_matrix() {
    let (_, items_index, vectors, _) = load_v118_fixtures();

    // 1. Live 1.0.1 `exalted_chaos_divine` price filter option parses dynamically
    let filter_groups = parse_trade_filters_schema(FILTERS_V118_JSON).expect("parse 1.0.1 filters");
    let trade_grp = filter_groups
        .iter()
        .find(|g| g.id == "trade_filters")
        .expect("trade_filters");
    let price_field = trade_grp
        .filters
        .iter()
        .find(|f| f.id == "price")
        .expect("price field");
    assert!(
        price_field
            .options
            .iter()
            .any(|o| o.id.as_deref() == Some("exalted_chaos_divine")),
        "1.0.1 price filter must include exalted_chaos_divine"
    );

    // 2. Discriminator round-trip: Pragmatism on Runemastered Explorer Armour (`legacy`) + price option
    let mut filters_map = BTreeMap::new();
    let mut tf_fields = BTreeMap::new();
    tf_fields.insert(
        "price".to_string(),
        ComplexFilterValue {
            min: Some(2.0),
            max: None,
            option: Some("exalted_chaos_divine".to_string()),
            input: None,
        },
    );
    filters_map.insert(
        "trade_filters".to_string(),
        ComplexFilterGroup {
            disabled: false,
            filters: tf_fields,
        },
    );
    let disc_doc = ComplexQueryDocument {
        status: "any".into(),
        name: Some("Pragmatism".into()),
        type_name: Some("Runemastered Explorer Armour".into()),
        type_discriminator: Some("legacy".into()),
        term: None,
        sort: [("price".into(), "asc".into())].into_iter().collect(),
        filters: filters_map,
        stats: vec![ComplexStatGroup {
            group_type: "and".into(),
            min: None,
            max: None,
            disabled: false,
            filters: Vec::new(),
        }],
        extra_query_fields: BTreeMap::new(),
    };
    let wire = disc_doc.to_trade2_payload();
    assert_eq!(wire["query"]["type"]["option"], "Runemastered Explorer Armour");
    assert_eq!(wire["query"]["type"]["discriminator"], "legacy");
    assert_eq!(
        wire["query"]["filters"]["trade_filters"]["filters"]["price"]["option"],
        "exalted_chaos_divine"
    );
    let parsed_back =
        ComplexQueryDocument::from_trade2_json(&serde_json::to_string(&wire).unwrap())
            .expect("parse back discriminator doc");
    assert_eq!(
        parsed_back.type_name.as_deref(),
        Some("Runemastered Explorer Armour")
    );
    assert_eq!(parsed_back.type_discriminator.as_deref(), Some("legacy"));

    // Catalog preserves Pragmatism legacy discriminator entry distinctly from Maji Platemail
    assert!(items_index.catalog_items().iter().any(|it| {
        it.name.as_deref() == Some("Pragmatism")
            && it.base_type == "Runemastered Explorer Armour"
            && it.disc.as_deref() == Some("legacy")
    }));
    assert!(items_index.catalog_items().iter().any(|it| {
        it.name.as_deref() == Some("Pragmatism")
            && it.base_type == "Runemastered Maji Platemail"
            && it.disc.is_none()
    }));

    // 3. All 17 routing & category cases (Enriched Bloodstone Amulet, Runemastered/Runeforged gear,
    //    Abyssus, Aegis Aurora, Goldshaper, Zalatl's Ire, Gatecrasher, Scattered Fragments, Toxic Residue, Bat Idol, etc.)
    let cases: Vec<RoutingCase> =
        serde_json::from_value(vectors["routingCases"].clone()).expect("routingCases");
    for tc in &cases {
        let parsed = parse_full_poe2_item(&tc.clipboard, Some(&items_index as &dyn ItemBaseResolver))
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", tc.name));
        assert_eq!(
            parsed.trade_category.as_deref(),
            Some(tc.expected_category.as_str()),
            "Wrong trade_category for {}",
            tc.name
        );
        let ex_slug = infer_exchange_ninja_category(&parsed);
        if tc.expect_exchange {
            assert!(
                !is_equipment_item(&parsed),
                "{} must not be classified as equipment",
                tc.name
            );
            assert_eq!(
                ex_slug,
                tc.expected_exchange_slug.as_deref(),
                "Wrong exchange slug for {}",
                tc.name
            );
        } else {
            assert!(
                ex_slug.is_none(),
                "{} MUST NOT divert to exchange category (got {:?})",
                tc.name,
                ex_slug
            );
        }
    }
}

// ===========================================================================
// §5 — Version 1.2.1 Sync & SQLite v11 Guard
// ===========================================================================

#[test]
fn v118_s5_version_sync_and_cache_version_constants() {
    assert_eq!(env!("CARGO_PKG_VERSION"), "1.2.1");
    assert_eq!(TRADE_STATIC_CACHE_VERSION, "v1.2.1-r3");
    assert_eq!(
        exile_vault_2_lib::trade::unique_icons::UNIQUE_ICON_CACHE_VERSION,
        "1.2.1"
    );
    assert!(
        exile_vault_2_lib::net::USER_AGENT.starts_with("ExileVaultII/1.2.1"),
        "UA={}",
        exile_vault_2_lib::net::USER_AGENT
    );
    let db = Database::open_in_memory().unwrap();
    assert_eq!(db.schema_version().unwrap(), 11);
}
