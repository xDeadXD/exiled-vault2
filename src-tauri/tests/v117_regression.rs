use exile_vault_2_lib::client_log::parser::{
    hydrate_state_from_tail_bytes, hydrate_state_from_tail_bytes_with_regexes,
    parse_client_log_line, ClientLogEvent, HydratedLogState, ZoneKind,
};
use exile_vault_2_lib::client_log::transitions::ZoneTransitionReducer;
use exile_vault_2_lib::db::{
    waystone_extra_setting_key, Database, MapRunUpdate, UpsertWaystoneRegexPreset,
};
use exile_vault_2_lib::mapping::identity::{
    decide_actor_ownership, normalize_character_key, ActorEventKind, IdentityDecision,
    IdentityDecisionContext, OtherPlayerTracker,
};
use exile_vault_2_lib::mapping::MappingService;
use exile_vault_2_lib::waystone::{
    compile_int_range_regex, compile_waystone_regex_for_locale, effective_max_chars,
    evaluate_raw_stash_query_against_normalized, evaluate_waystone_tooltip,
    normalize_waystone_tooltip, validate_catalog, WaystoneCatalog, WaystoneExtra,
    WaystoneRarityFilter, WaystoneRegexSelection, WaystoneTriState, WaystoneWantMode,
};
use regex::RegexBuilder;
use serde_json::Value;
use sha2::{Digest, Sha256};

const RAW_WAYSTONE_CATALOG_JSON: &str = include_str!("../../data/waystone_mods_poe2.json");
const RAW_WAYSTONE_EXAMPLES_JSON: &str = include_str!("../../data/waystone_examples_poe2.json");
const RAW_V116_CLIPBOARD_JSON: &str = include_str!("fixtures/v116/clipboard.json");
const RAW_V117_WAYSTONES_JSON: &str = include_str!("fixtures/v117/waystones.json");

const EXPECTED_BOUNDED_SWEEP_SHA256: &str =
    "37ef6b2ddfbcb670704ea7e89a894519b733240a4b6cfe6010a9eb8ab25f2f54";
const EXPECTED_OPEN_SWEEP_SHA256: &str =
    "840aa8fd187893ae0d6746adc58a8f743dac547eb8eb570e558195eac03b8b33";

fn load_catalog() -> WaystoneCatalog {
    let cat: WaystoneCatalog =
        serde_json::from_str(RAW_WAYSTONE_CATALOG_JSON).expect("valid waystone catalog JSON");
    validate_catalog(&cat).expect("builtin catalog must pass validation");
    cat
}

fn sha256_hex(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn eval_compiled(
    compiled: &exile_vault_2_lib::waystone::CompiledWaystoneRegex,
    tooltip: &str,
) -> exile_vault_2_lib::waystone::WaystoneTestResult {
    let normalized = normalize_waystone_tooltip(tooltip).expect("valid waystone tooltip");
    evaluate_raw_stash_query_against_normalized(&compiled.regex, &compiled.clauses, &normalized)
}

// ===========================================================================
// §6.1 — Exhaustive Bounded Integer Language Proof (125,751 pairs × 501 = 63,001,251 decisions)
// ===========================================================================

#[test]
fn v117_p1_exhaustive_bounded_int_range_proof_and_ts_parity() {
    let decimals: Vec<String> = (0..=500u32).map(|v| v.to_string()).collect();
    let mut bounded_hash = Sha256::new();
    let mut pair_count: u64 = 0;
    let mut decision_count: u64 = 0;

    for lo in 0..=500u32 {
        for hi in lo..=500u32 {
            let rx = compile_int_range_regex(lo, Some(hi));
            assert!(!rx.is_empty(), "empty regex for [{lo}, {hi}]");
            bounded_hash.update(format!("{lo},{hi}={rx}\n").as_bytes());

            let anchored = format!("^(?:{rx})$");
            let re = RegexBuilder::new(&anchored)
                .unicode(false)
                .build()
                .unwrap_or_else(|e| panic!("invalid regex '{anchored}' for [{lo}, {hi}]: {e}"));

            for (v, s) in decimals.iter().enumerate() {
                let v_u32 = v as u32;
                let expected = v_u32 >= lo && v_u32 <= hi;
                let actual = re.is_match(s);
                assert_eq!(
                    actual, expected,
                    "range [{lo}, {hi}] regex '{rx}' returned {actual} for v={v_u32} (expected {expected})"
                );
                decision_count += 1;
            }
            pair_count += 1;
        }
    }

    assert_eq!(pair_count, 125_751);
    assert_eq!(decision_count, 63_001_251);
    assert_eq!(
        sha256_hex(bounded_hash),
        EXPECTED_BOUNDED_SWEEP_SHA256,
        "Rust and TS bounded integer range sweeps MUST match byte-for-byte!"
    );

    // All 125,250 inverted pairs rejected cleanly
    let mut inverted_count: u64 = 0;
    for lo in 1..=500u32 {
        for hi in 0..lo {
            assert!(compile_int_range_regex(lo, Some(hi)).is_empty());
            inverted_count += 1;
        }
    }
    assert_eq!(inverted_count, 125_250);

    // Inverted bounds rejected by compiler without partial regex
    let cat = load_catalog();
    let inv = compile_waystone_regex_for_locale(
        &cat,
        &WaystoneRegexSelection {
            min_iir: Some(40),
            extra: WaystoneExtra {
                max_iir: Some(20),
                ..Default::default()
            },
            ..Default::default()
        },
        Some("en"),
    );
    assert!(inv.regex.is_empty());
    assert!(inv.errors.iter().any(|e| e.field == "iir"));
}

#[test]
fn v117_p1_open_bounds_probes_and_all_seven_property_semantics() {
    let decimals: Vec<String> = (0..=500u32).map(|v| v.to_string()).collect();
    let probes: [u32; 29] = [
        0, 1, 8, 9, 10, 19, 20, 39, 40, 41, 79, 80, 89, 90, 99, 100, 101, 109, 110, 199, 200,
        499, 500, 501, 998, 999, 1000, 1001, 9999,
    ];
    let mut open_hash = Sha256::new();

    for t in 0..=500u32 {
        let rx = compile_int_range_regex(t, None);
        open_hash.update(format!("{t}={rx}\n").as_bytes());
        let re = RegexBuilder::new(&format!("^(?:{rx})$"))
            .unicode(false)
            .build()
            .expect("valid open range regex");
        for (v, s) in decimals.iter().enumerate() {
            assert_eq!(re.is_match(s), (v as u32) >= t, "open >= {t} on {v}");
        }
        for &p in &probes {
            assert_eq!(re.is_match(&p.to_string()), p >= t, "open >= {t} probe {p}");
        }
    }
    assert_eq!(
        sha256_hex(open_hash),
        EXPECTED_OPEN_SWEEP_SHA256,
        "Rust and TS open integer range sweeps MUST match byte-for-byte!"
    );

    // Negated upper bound <= m via !(>= m+1) for every m in 0..=500
    for m in 0..=500u32 {
        let neg_rx = compile_int_range_regex(m + 1, None);
        let re = RegexBuilder::new(&format!("^(?:{neg_rx})$"))
            .unicode(false)
            .build()
            .expect("valid negated upper bound regex");
        for (v, s) in decimals.iter().enumerate() {
            assert_eq!(!re.is_match(s), (v as u32) <= m, "<= {m} on {v}");
        }
        for &p in &probes {
            assert_eq!(!re.is_match(&p.to_string()), p <= m, "<= {m} probe {p}");
        }
    }

    let cat = load_catalog();

    // Exact four Revives Available strings + absent revives fails zero-only
    let rev00 = compile_waystone_regex_for_locale(
        &cat,
        &WaystoneRegexSelection {
            extra: WaystoneExtra {
                min_revives: Some(0),
                max_revives: Some(0),
                ..Default::default()
            },
            ..Default::default()
        },
        Some("en"),
    );
    let rev01 = compile_waystone_regex_for_locale(
        &cat,
        &WaystoneRegexSelection {
            extra: WaystoneExtra {
                min_revives: Some(0),
                max_revives: Some(1),
                ..Default::default()
            },
            ..Default::default()
        },
        Some("en"),
    );
    let rev_n2 = compile_waystone_regex_for_locale(
        &cat,
        &WaystoneRegexSelection {
            extra: WaystoneExtra {
                min_revives: None,
                max_revives: Some(2),
                ..Default::default()
            },
            ..Default::default()
        },
        Some("en"),
    );
    let rev1n = compile_waystone_regex_for_locale(
        &cat,
        &WaystoneRegexSelection {
            extra: WaystoneExtra {
                min_revives: Some(1),
                max_revives: None,
                ..Default::default()
            },
            ..Default::default()
        },
        Some("en"),
    );
    assert_eq!(rev00.regex, r#""revives available: 0""#);
    assert_eq!(rev01.regex, r#""revives available: [01]""#);
    assert_eq!(rev_n2.regex, r#""revives available: [0-2]""#);
    assert_eq!(rev1n.regex, r#""revives available: [1-9]""#);
    assert_eq!(
        eval_compiled(&rev00, "Waystone Tier: 15\nItem Rarity: +20%\n").status,
        "excluded"
    );

    // Every legal min/max/unset combo on Revives (0..=6)
    for min_o in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)] {
        for max_o in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)] {
            if let (Some(a), Some(b)) = (min_o, max_o) {
                if a > b {
                    continue;
                }
            }
            let comp = compile_waystone_regex_for_locale(
                &cat,
                &WaystoneRegexSelection {
                    extra: WaystoneExtra {
                        min_revives: min_o,
                        max_revives: max_o,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Some("en"),
            );
            assert!(comp.errors.is_empty());
            for v in 0..=6i32 {
                let tt = format!("Waystone Tier: 15\nRevives Available: {v}\n");
                let ok = min_o.is_none_or(|a| v >= a) && max_o.is_none_or(|b| v <= b);
                assert_eq!(
                    eval_compiled(&comp, &tt).status == "match",
                    ok,
                    "revives [{min_o:?},{max_o:?}] v={v} rx={}",
                    comp.regex
                );
            }
        }
    }

    // Every legal min/max/unset combo on Tiers (1..=16) across both tier formats
    let tier_opts: Vec<Option<i32>> = std::iter::once(None).chain((1..=16).map(Some)).collect();
    for &min_o in &tier_opts {
        for &max_o in &tier_opts {
            if let (Some(a), Some(b)) = (min_o, max_o) {
                if a > b {
                    continue;
                }
            }
            let comp = compile_waystone_regex_for_locale(
                &cat,
                &WaystoneRegexSelection {
                    extra: WaystoneExtra {
                        min_tier: min_o,
                        max_tier: max_o,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Some("en"),
            );
            assert!(comp.errors.is_empty());
            for t in 1..=16i32 {
                let ok = min_o.is_none_or(|a| t >= a) && max_o.is_none_or(|b| t <= b);
                assert_eq!(
                    eval_compiled(&comp, &format!("Waystone Tier: {t}\n")).status == "match",
                    ok,
                    "tier line [{min_o:?},{max_o:?}] t={t}"
                );
                assert_eq!(
                    eval_compiled(&comp, &format!("Waystone (Tier {t})\n")).status == "match",
                    ok,
                    "tier base [{min_o:?},{max_o:?}] t={t}"
                );
            }
        }
    }

    // All 5 omitted-when-zero percentage properties + disambiguation + augmented suffix
    type PctSetter = fn(&mut WaystoneRegexSelection, Option<i32>, Option<i32>);
    let pct_specs: &[(&str, &[&str], &str, PctSetter)] = &[
        (
            "iir",
            &["Item Rarity"],
            "Monster Rarity: +35%",
            |s, lo, hi| {
                s.min_iir = lo;
                s.extra.max_iir = hi;
            },
        ),
        (
            "pack",
            &["Pack Size", "Monster Pack Size"],
            "Monster Magic Pack Size: +35%",
            |s, lo, hi| {
                s.min_pack_size = lo;
                s.extra.max_pack_size = hi;
            },
        ),
        (
            "monster_rarity",
            &["Monster Rarity"],
            "Item Rarity: +35%",
            |s, lo, hi| {
                s.extra.min_monster_rarity = lo;
                s.extra.max_monster_rarity = hi;
            },
        ),
        (
            "monster_eff",
            &["Monster Effectiveness"],
            "Item Rarity: +35%",
            |s, lo, hi| {
                s.extra.min_monster_effectiveness = lo;
                s.extra.max_monster_effectiveness = hi;
            },
        ),
        (
            "waystone_drop",
            &["Waystone Drop Chance"],
            "Item Rarity: +35%",
            |s, lo, hi| {
                s.min_waystone_chance = lo;
                s.extra.max_waystone_chance = hi;
            },
        ),
    ];

    for (name, labels, decoy, setter) in pct_specs {
        // 0/None -> no-op
        let mut s = WaystoneRegexSelection::default();
        setter(&mut s, Some(0), None);
        assert!(compile_waystone_regex_for_locale(&cat, &s, Some("en")).regex.is_empty());

        // None/0 and 0/0 -> negated presence matching absent, +0%, decoy, rejecting +1%
        for (lo, hi) in [(None, Some(0)), (Some(0), Some(0))] {
            let mut s = WaystoneRegexSelection::default();
            setter(&mut s, lo, hi);
            let comp = compile_waystone_regex_for_locale(&cat, &s, Some("en"));
            assert_eq!(eval_compiled(&comp, "Waystone Tier: 15\n").status, "match");
            assert_eq!(
                eval_compiled(&comp, &format!("Waystone Tier: 15\n{decoy}\n")).status,
                "match"
            );
            for lbl in *labels {
                assert_eq!(
                    eval_compiled(&comp, &format!("Waystone Tier: 15\n{lbl}: +0%\n")).status,
                    "match"
                );
                assert_eq!(
                    eval_compiled(&comp, &format!("Waystone Tier: 15\n{lbl}: +0% (augmented)\n"))
                        .status,
                    "match"
                );
                assert_eq!(
                    eval_compiled(&comp, &format!("Waystone Tier: 15\n{lbl}: +1%\n")).status,
                    "excluded"
                );
                assert_eq!(
                    eval_compiled(&comp, &format!("Waystone Tier: 15\n{lbl}: +1% (augmented)\n"))
                        .status,
                    "excluded"
                );
            }
        }

        // Bounded 20..=40 rejects 4, 19, 41, 140 and decoy
        let mut s2040 = WaystoneRegexSelection::default();
        setter(&mut s2040, Some(20), Some(40));
        let comp2040 = compile_waystone_regex_for_locale(&cat, &s2040, Some("en"));
        assert_eq!(
            eval_compiled(&comp2040, &format!("Waystone Tier: 15\n{decoy}\n")).status,
            "excluded",
            "{name} 20..40 must reject decoy"
        );
        for lbl in *labels {
            for (val, expect) in [
                (4, false),
                (19, false),
                (20, true),
                (35, true),
                (40, true),
                (41, false),
                (140, false),
            ] {
                assert_eq!(
                    eval_compiled(&comp2040, &format!("Waystone Tier: 15\n{lbl}: +{val}%\n"))
                        .status
                        == "match",
                    expect,
                    "{name}/{lbl} 20..40 on +{val}%"
                );
                assert_eq!(
                    eval_compiled(
                        &comp2040,
                        &format!("Waystone Tier: 15\n{lbl}: +{val}% (augmented)\n")
                    )
                    .status
                        == "match",
                    expect,
                    "{name}/{lbl} 20..40 augmented on +{val}%"
                );
            }
        }

        // Upper bound 0..=30 matches absent, +0%, +30%, decoy (+35%), rejects +31%
        let mut su = WaystoneRegexSelection::default();
        setter(&mut su, Some(0), Some(30));
        let comp_u = compile_waystone_regex_for_locale(&cat, &su, Some("en"));
        assert_eq!(
            eval_compiled(&comp_u, &format!("Waystone Tier: 15\n{decoy}\n")).status,
            "match"
        );
        for lbl in *labels {
            assert_eq!(
                eval_compiled(&comp_u, &format!("Waystone Tier: 15\n{lbl}: +30%\n")).status,
                "match"
            );
            assert_eq!(
                eval_compiled(&comp_u, &format!("Waystone Tier: 15\n{lbl}: +31%\n")).status,
                "excluded"
            );
        }
    }

    // Seven simultaneous exact properties on Stained Charge (14fff1ce) fit <= 250 and match both plain & advanced
    let clip: Value = serde_json::from_str(RAW_V116_CLIPBOARD_JSON).expect("v116 clipboard JSON");
    let stained = clip["waystones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == "14fff1ce")
        .unwrap();
    let seven = WaystoneRegexSelection {
        min_iir: Some(13),
        min_pack_size: Some(21),
        min_waystone_chance: Some(90),
        extra: WaystoneExtra {
            min_tier: Some(16),
            max_tier: Some(16),
            min_revives: Some(0),
            max_revives: Some(0),
            max_iir: Some(13),
            max_pack_size: Some(21),
            min_monster_rarity: Some(23),
            max_monster_rarity: Some(23),
            min_monster_effectiveness: Some(16),
            max_monster_effectiveness: Some(16),
            max_waystone_chance: Some(90),
            ..Default::default()
        },
        ..Default::default()
    };
    let compiled_seven = compile_waystone_regex_for_locale(&cat, &seven, Some("en"));
    assert!(compiled_seven.errors.is_empty());
    assert!(!compiled_seven.exceeds_limit);
    assert_eq!(
        evaluate_waystone_tooltip(&cat, &seven, stained["plain"].as_str().unwrap(), Some("en"))
            .status,
        "match"
    );
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &seven,
            stained["advanced"].as_str().unwrap(),
            Some("en")
        )
        .status,
        "match"
    );
}

#[test]
fn v117_p1_statuses_tooltip_oracle_catalog_corpus_and_limits() {
    let cat = load_catalog();
    let clip: Value = serde_json::from_str(RAW_V116_CLIPBOARD_JSON).expect("v116 clipboard JSON");
    let corpus: Value = serde_json::from_str(RAW_V117_WAYSTONES_JSON).expect("v117 corpus JSON");
    let examples: Value =
        serde_json::from_str(RAW_WAYSTONE_EXAMPLES_JSON).expect("waystone examples JSON");

    // 1. All statuses & rarities
    let corr_only = WaystoneRegexSelection {
        extra: WaystoneExtra {
            corrupted: WaystoneTriState::Only,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        evaluate_waystone_tooltip(&cat, &corr_only, "Waystone Tier: 15\nCorrupted\n", Some("en"))
            .status,
        "match"
    );
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &corr_only,
            "Waystone Tier: 15\nCorrupted Blood\n",
            Some("en")
        )
        .status,
        "excluded"
    );

    let unid_only = WaystoneRegexSelection {
        extra: WaystoneExtra {
            unidentified: WaystoneTriState::Only,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &unid_only,
            "Waystone Tier: 15\nUnidentified\n",
            Some("en")
        )
        .status,
        "match"
    );
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &unid_only,
            "Waystone Tier: 15\nUnidentified Item\n",
            Some("en")
        )
        .status,
        "excluded"
    );

    let delir_only = WaystoneRegexSelection {
        extra: WaystoneExtra {
            delirious: WaystoneTriState::Only,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &delir_only,
            "Waystone Tier: 15\nPlayers in Area are 32% Delirious\n",
            Some("en")
        )
        .status,
        "match"
    );
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &delir_only,
            "Waystone Tier: 15\nDelirium Reward Type: Currency\n",
            Some("en")
        )
        .status,
        "excluded"
    );

    let abyss_only = WaystoneRegexSelection {
        extra: WaystoneExtra {
            overrun_by_abyss: WaystoneTriState::Only,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &abyss_only,
            "Waystone Tier: 15\nArea is overrun by the Abyssal\n",
            Some("en")
        )
        .status,
        "match"
    );
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &abyss_only,
            "Waystone Tier: 15\n40% increased Experience gained from Abyssal Monsters\n",
            Some("en")
        )
        .status,
        "excluded"
    );

    for (rf, label) in [
        (WaystoneRarityFilter::Normal, "Normal"),
        (WaystoneRarityFilter::Magic, "Magic"),
        (WaystoneRarityFilter::Rare, "Rare"),
    ] {
        let sel = WaystoneRegexSelection {
            extra: WaystoneExtra {
                rarity: rf,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            evaluate_waystone_tooltip(
                &cat,
                &sel,
                &format!("Waystone Tier: 15\nRarity: {label}\n"),
                Some("en")
            )
            .status,
            "match"
        );
        assert_eq!(
            evaluate_waystone_tooltip(
                &cat,
                &sel,
                "Waystone Tier: 15\nRarity: Unique\n",
                Some("en")
            )
            .status,
            "excluded"
        );
    }

    // 2. Real tooltip oracle: BOM + CRLF, ALL vs ANY, Ancestral Control IIR=0, Terror Resolve collision regression
    let ws_arr = clip["waystones"].as_array().unwrap();
    let stained = ws_arr.iter().find(|w| w["id"] == "14fff1ce").unwrap();
    let ancestral = ws_arr.iter().find(|w| w["id"] == "ac69f4b4").unwrap();
    let terror = ws_arr.iter().find(|w| w["id"] == "b17a19fe").unwrap();

    let bom_crlf = format!(
        "\u{FEFF}{}",
        stained["plain"].as_str().unwrap().replace('\n', "\r\n")
    );
    let want_all = WaystoneRegexSelection {
        want_mod_ids: vec!["extra_fire".into(), "extra_lightning".into()],
        extra: WaystoneExtra {
            want_mode: WaystoneWantMode::All,
            ..Default::default()
        },
        ..Default::default()
    };
    let want_any = WaystoneRegexSelection {
        want_mod_ids: vec!["extra_fire".into(), "extra_lightning".into()],
        extra: WaystoneExtra {
            want_mode: WaystoneWantMode::Any,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        evaluate_waystone_tooltip(&cat, &want_all, &bom_crlf, Some("en")).status,
        "match"
    );
    let fire_only = "Waystone Tier: 15\nMonsters deal 25% of Damage as Extra Fire\n";
    assert_eq!(
        evaluate_waystone_tooltip(&cat, &want_all, fire_only, Some("en")).status,
        "excluded"
    );
    assert_eq!(
        evaluate_waystone_tooltip(&cat, &want_any, fire_only, Some("en")).status,
        "match"
    );

    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &WaystoneRegexSelection {
                extra: WaystoneExtra {
                    max_iir: Some(0),
                    ..Default::default()
                },
                ..Default::default()
            },
            ancestral["plain"].as_str().unwrap(),
            Some("en")
        )
        .status,
        "match"
    );
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &WaystoneRegexSelection {
                min_iir: Some(1),
                ..Default::default()
            },
            ancestral["plain"].as_str().unwrap(),
            Some("en")
        )
        .status,
        "excluded"
    );

    let pen_res = evaluate_waystone_tooltip(
        &cat,
        &WaystoneRegexSelection {
            avoid_mod_ids: vec!["ele_pen".into()],
            ..Default::default()
        },
        terror["plain"].as_str().unwrap(),
        Some("en"),
    );
    assert_eq!(pen_res.status, "excluded");
    assert!(pen_res
        .failures
        .iter()
        .any(|f| !f.passed && f.line_number.is_some()));
    assert_eq!(
        evaluate_waystone_tooltip(
            &cat,
            &WaystoneRegexSelection {
                avoid_mod_ids: vec!["monster_damage".into()],
                ..Default::default()
            },
            terror["plain"].as_str().unwrap(),
            Some("en")
        )
        .status,
        "match"
    );

    // 3. Built-in examples verbatim match v116/clipboard.json
    let ex_arr = examples.as_array().unwrap();
    assert_eq!(ex_arr.len(), 3);
    for ex in ex_arr {
        let id = ex["id"].as_str().unwrap();
        let src = ws_arr.iter().find(|w| w["id"] == id).expect("example in v116");
        assert_eq!(ex["tooltip"].as_str().unwrap(), src["plain"].as_str().unwrap());
    }

    // 4. Full 69-family catalog positive/negative matrix + zero PoE 1 contamination
    let families = corpus["families"].as_array().unwrap();
    let negatives = corpus["negativeCorpus"].as_array().unwrap();
    assert_eq!(cat.mods.len(), families.len());
    for fam in families {
        let id = fam["id"].as_str().unwrap();
        let m = cat
            .mods
            .iter()
            .find(|m| m.id == id)
            .unwrap_or_else(|| panic!("missing catalog mod {id}"));
        let re = RegexBuilder::new(&m.regex_token)
            .case_insensitive(true)
            .build()
            .expect("valid mod token regex");
        for pos in fam["positiveVariants"].as_array().unwrap() {
            let line = pos.as_str().unwrap();
            assert!(re.is_match(line), "{id} token '{}' missed '{line}'", m.regex_token);
        }
        for other in families {
            if other["id"] == id {
                continue;
            }
            for other_pos in other["positiveVariants"].as_array().unwrap() {
                let line = other_pos.as_str().unwrap();
                assert!(
                    !re.is_match(line),
                    "{id} token '{}' collided with {} line '{line}'",
                    m.regex_token,
                    other["id"]
                );
            }
        }
        for neg in negatives {
            let line = neg.as_str().unwrap();
            assert!(
                !re.is_match(line),
                "{id} token '{}' matched negative '{line}'",
                m.regex_token
            );
        }
        let low_label = m.label.to_ascii_lowercase();
        assert!(!low_label.contains("reflect"), "PoE 1 reflect leak: {id}");
        assert!(
            !low_label.contains("cannot regenerate"),
            "PoE 1 no-regen leak: {id}"
        );
    }

    // 5. Exact 249 / 250 / 251 boundaries, UTF-16 astral overage, override max > 250, warning+overflow
    let make_len = |n: usize| {
        let rem = n - 164;
        compile_waystone_regex_for_locale(
            &cat,
            &WaystoneRegexSelection {
                custom_include: format!("{},{},{}", "a".repeat(80), "b".repeat(80), "c".repeat(rem)),
                ..Default::default()
            },
            Some("en"),
        )
    };
    assert!(!make_len(249).exceeds_limit);
    assert_eq!(make_len(249).char_count, 249);
    assert!(!make_len(250).exceeds_limit);
    assert_eq!(make_len(250).char_count, 250);
    assert!(make_len(251).exceeds_limit);
    assert_eq!(make_len(251).char_count, 251);

    let emoji = compile_waystone_regex_for_locale(
        &cat,
        &WaystoneRegexSelection {
            custom_include: format!("{},{}", "🔥".repeat(65), "💎".repeat(65)),
            ..Default::default()
        },
        Some("en"),
    );
    assert!(!emoji.exceeds_limit);
    assert!(emoji.exceeds_utf16_limit);

    assert_eq!(effective_max_chars(999), 250);
    let mut big_cat = cat.clone();
    big_cat.max_chars = 999;
    let de_over = compile_waystone_regex_for_locale(
        &big_cat,
        &WaystoneRegexSelection {
            custom_include: format!("{},{},{}", "a".repeat(80), "b".repeat(80), "c".repeat(87)),
            ..Default::default()
        },
        Some("de"),
    );
    assert!(de_over.exceeds_limit);
    let warn = de_over.warning.unwrap_or_default();
    assert!(warn.contains("250") && warn.contains("English"), "warn={warn}");
}

#[test]
fn v117_p1_sqlite_v11_sidecars_rollback_and_settings_preservation() {
    let db = Database::open_in_memory().expect("in-memory sqlite");
    assert_eq!(db.schema_version().unwrap(), 11);

    // Save preset with explicit zeros & nulls
    let created = db
        .save_waystone_regex_preset(&UpsertWaystoneRegexPreset {
            id: None,
            name: "ZeroReviveZeroIir".into(),
            avoid_mod_ids: vec!["ele_pen".into()],
            want_mod_ids: vec!["extra_fire".into()],
            custom_include: String::new(),
            custom_exclude: String::new(),
            min_iir: None,
            min_pack_size: Some(0),
            min_waystone_chance: None,
            extra: WaystoneExtra {
                min_tier: Some(15),
                max_tier: Some(16),
                min_revives: Some(0),
                max_revives: Some(0),
                max_iir: Some(0),
                max_pack_size: Some(25),
                corrupted: WaystoneTriState::Exclude,
                unidentified: WaystoneTriState::Any,
                delirious: WaystoneTriState::Only,
                overrun_by_abyss: WaystoneTriState::Any,
                rarity: WaystoneRarityFilter::Rare,
                want_mode: WaystoneWantMode::All,
                ..Default::default()
            },
            generated_regex: r#"!"pen" "revives available: 0""#.into(),
            char_count: 29,
        })
        .expect("save preset");

    assert_eq!(created.extra.min_revives, Some(0));
    assert_eq!(created.extra.max_revives, Some(0));
    assert_eq!(created.extra.max_iir, Some(0));
    assert_eq!(created.min_iir, None);
    assert_eq!(created.extra.corrupted, WaystoneTriState::Exclude);
    assert_eq!(created.extra.delirious, WaystoneTriState::Only);
    assert_eq!(created.extra.rarity, WaystoneRarityFilter::Rare);
    assert_eq!(created.extra.want_mode, WaystoneWantMode::All);
    assert!(!created.needs_review);

    // Duplicate preset name gets its own independent ID & sidecar (keyed by ID, not name!)
    let dup_preset = db
        .save_waystone_regex_preset(&UpsertWaystoneRegexPreset {
            id: None,
            name: "ZeroReviveZeroIir".into(),
            extra: WaystoneExtra {
                min_tier: Some(14),
                ..Default::default()
            },
            ..Default::default()
        })
        .expect("duplicate name creates independent preset");
    assert_ne!(dup_preset.id, created.id);
    assert_eq!(dup_preset.extra.min_tier, Some(14));
    db.delete_waystone_regex_preset(dup_preset.id)
        .expect("delete duplicate");
    assert!(db
        .get_raw_app_setting(&waystone_extra_setting_key(dup_preset.id))
        .unwrap()
        .is_none());
    // Original preset & sidecar unaffected!
    assert!(db
        .get_raw_app_setting(&waystone_extra_setting_key(created.id))
        .unwrap()
        .is_some());

    // Rename & verify sidecar survives
    let renamed = db
        .rename_waystone_regex_preset(created.id, "ZeroReviveRenamed")
        .expect("rename");
    assert_eq!(renamed.name, "ZeroReviveRenamed");
    assert_eq!(renamed.extra.min_revives, Some(0));
    assert_eq!(renamed.extra.max_iir, Some(0));

    // Settings round-trip MUST preserve sidecars, pinned character, and removed characters
    db.set_pinned_character("Conquerors of Wraeclast", Some("xDeadonuyom"))
        .expect("pin");
    let settings = db.get_settings().expect("get settings");
    db.save_settings(&settings).expect("save settings");
    assert_eq!(
        db.get_pinned_character("Conquerors of Wraeclast").unwrap().as_deref(),
        Some("xDeadonuyom")
    );
    assert!(db
        .get_raw_app_setting(&waystone_extra_setting_key(created.id))
        .unwrap()
        .is_some());

    // Inject future sidecar format version v=99 -> marks needs_review and blocks silent overwrite!
    db.set_raw_app_setting(&waystone_extra_setting_key(created.id), r#"{"v":99}"#)
        .unwrap();
    let listed = db.list_waystone_regex_presets().unwrap();
    assert!(listed[0].needs_review);
    assert!(listed[0].sidecar_warning.is_some());
    assert!(db
        .save_waystone_regex_preset(&UpsertWaystoneRegexPreset {
            id: Some(created.id),
            name: "ZeroReviveRenamed".into(),
            ..Default::default()
        })
        .is_err());

    // Delete preset -> cleans up sidecar key completely (zero orphan)
    db.delete_waystone_regex_preset(created.id).expect("delete");
    assert!(db
        .get_raw_app_setting(&waystone_extra_setting_key(created.id))
        .unwrap()
        .is_none());
    assert_eq!(db.schema_version().unwrap(), 11);
}

// ===========================================================================
// §6.2 — Party-Play Identity, Presence, Trade, Maps, Campaign Reroll, Hydration, Import & Cleanup
// ===========================================================================

#[test]
fn v117_p2_presence_whispers_lru_and_ownership_priority_matrix() {
    let mut tr = OtherPlayerTracker::default();
    tr.on_presence("PartyA", true);
    assert_eq!(tr.other_players_in_current_area(), 1);
    tr.on_presence("PartyA", true);
    assert_eq!(tr.other_players_in_current_area(), 1);
    tr.on_presence("PartyB", true);
    assert_eq!(tr.other_players_in_current_area(), 2);
    tr.on_presence("PartyA", false);
    assert_eq!(tr.other_players_in_current_area(), 1);
    tr.on_presence("PartyA", false);
    assert_eq!(tr.other_players_in_current_area(), 1);
    assert!(tr.is_known_other("partya"));

    // Unmatched leave records evidence without underflow
    tr.on_presence("UnmatchedLeaver", false);
    assert!(tr.is_known_other("unmatchedleaver"));
    assert_eq!(tr.other_players_in_current_area(), 1);

    // 501+ trade whisper churn never evicts active-area member PartyB
    for i in 0..520 {
        tr.on_trade_counterparty(&format!("Trader_{i}"));
    }
    assert!(tr.is_known_other("partyb"));
    assert!(!tr.is_known_other("trader_0"));
    assert!(tr.is_known_other("trader_519"));
    assert_eq!(tr.other_players_in_current_area(), 1);

    // Area reset clears occupancy, keeps recent known others
    tr.on_new_physical_area();
    assert_eq!(tr.other_players_in_current_area(), 0);
    assert!(tr.is_known_other("trader_519"));

    // Unicode-aware key normalization parity
    assert_eq!(
        normalize_character_key("  Älpha_Ö  ").as_deref(),
        Some("älpha_ö")
    );
    assert_eq!(normalize_character_key("bad:name"), None);

    // Priority 2: pin accepts only match; other non-disqualified LevelUp becomes unverified candidate only (never switches pin), PlayerDeath rejects mismatch
    let dec = decide_actor_ownership(
        "OtherAlt",
        &IdentityDecisionContext {
            actor_kind: ActorEventKind::LevelUp,
            pinned_key: Some("xdeadonuyom"),
            pin_conflict: false,
            established_key: Some("xdeadonuyom"),
            awaiting_identity: false,
            is_known_other: false,
            is_removed: false,
            is_disqualified_review: false,
            other_players_in_area: 0,
            zone_kind: Some(ZoneKind::Town),
            has_unpaused_endgame_run: false,
            stream_uncertain: false,
        },
    );
    assert_eq!(dec.1, IdentityDecision::RejectOfferUnverified);
    let dec_death = decide_actor_ownership(
        "OtherAlt",
        &IdentityDecisionContext {
            actor_kind: ActorEventKind::PlayerDeath,
            pinned_key: Some("xdeadonuyom"),
            pin_conflict: false,
            established_key: Some("xdeadonuyom"),
            awaiting_identity: false,
            is_known_other: false,
            is_removed: false,
            is_disqualified_review: false,
            other_players_in_area: 0,
            zone_kind: Some(ZoneKind::Town),
            has_unpaused_endgame_run: false,
            stream_uncertain: false,
        },
    );
    assert_eq!(dec_death.1, IdentityDecision::RejectMismatch);
}

#[test]
fn v117_p2_live_party_map_pinnacle_alt_reroll_pin_and_obs_sink() {
    let db = Database::open_in_memory().expect("in-memory sqlite");
    let svc = MappingService::default();
    let league = "Conquerors of Wraeclast";
    let mut obs_deaths: Vec<String> = Vec::new();

    // v1.1.8 §2.1: Unconfirmed LevelUp in Town is offered as unverified candidate only (never auto-counted!)
    svc.handle_event(
        &db,
        league,
        &ClientLogEvent::AreaGenerated {
            area_level: 1,
            area_code: "G1_town".into(),
            seed: Some(1),
            zone_kind: ZoneKind::Town,
            timestamp: 1000,
        },
        false,
    )
    .unwrap();
    let cold_lv = svc
        .handle_event(
            &db,
            league,
            &ClientLogEvent::LevelUp {
                character_name: "xDeadonuyom".into(),
                class_name: Some("Deadeye".into()),
                level: 91,
                timestamp: 1002,
            },
            false,
        )
        .unwrap();
    assert!(!cold_lv.inserted_leveling_event);
    let cold_dash = svc.get_dashboard(&db, league, None).unwrap();
    assert!(cold_dash.character_profile.is_none());
    // Confirm xDeadonuyom once (seeds confirmed Auto), then switch back to Auto mode to exercise Auto ownership
    let confirmed = svc
        .set_pinned_character(
            &db,
            league,
            Some("xDeadonuyom"),
            None,
            Some(cold_dash.identity_revision),
        )
        .unwrap();
    svc.set_pinned_character(&db, league, None, None, Some(confirmed.identity_revision))
        .unwrap();

    svc.handle_event(
        &db,
        league,
        &ClientLogEvent::LevelUp {
            character_name: "xDeadonuyom".into(),
            class_name: Some("Deadeye".into()),
            level: 92,
            timestamp: 1005,
        },
        false,
    )
    .unwrap();

    // Case variant XDEADONUYOM levels to 93 -> 1 canonical character, 2 splits
    let out93 = svc
        .handle_event(
            &db,
            league,
            &ClientLogEvent::LevelUp {
                character_name: "XDEADONUYOM".into(),
                class_name: Some("Deadeye".into()),
                level: 93,
                timestamp: 1050,
            },
            false,
        )
        .unwrap();
    assert!(out93.inserted_leveling_event);

    // Enter Map & Pinnacle without any join line (already-open party map!)
    for (idx, (code, kind)) in [
        ("MapRiverside", ZoneKind::Map),
        ("MapUberBoss_Arbiter", ZoneKind::Pinnacle),
    ]
    .iter()
    .enumerate()
    {
        let base_ts = 2000 + (idx as i64) * 500;
        svc.handle_event(
            &db,
            league,
            &ClientLogEvent::AreaGenerated {
                area_level: 80,
                area_code: (*code).into(),
                seed: Some(100 + idx as u64),
                zone_kind: *kind,
                timestamp: base_ts,
            },
            false,
        )
        .unwrap();

        // Stranger levels & dies before any join line -> BOTH rejected, 0 OBS events, 0 deaths!
        let bad_lvl = svc
            .handle_event(
                &db,
                league,
                &ClientLogEvent::LevelUp {
                    character_name: "PartyHost".into(),
                    class_name: Some("Titan".into()),
                    level: 95,
                    timestamp: base_ts + 10,
                },
                false,
            )
            .unwrap();
        assert!(!bad_lvl.inserted_leveling_event);

        let bad_death = svc
            .handle_event(
                &db,
                league,
                &ClientLogEvent::PlayerDeath {
                    character_name: "PartyHost".into(),
                    zone_name: None,
                    timestamp: base_ts + 20,
                },
                false,
            )
            .unwrap();
        assert!(bad_death.player_died.is_none());

        // Self dies -> +1 death and exactly 1 OBS death event
        let self_death = svc
            .handle_event(
                &db,
                league,
                &ClientLogEvent::PlayerDeath {
                    character_name: "xdeadonuyom".into(),
                    zone_name: None,
                    timestamp: base_ts + 30,
                },
                false,
            )
            .unwrap();
        if let Some(ev) = self_death.player_died {
            obs_deaths.push(ev.character_name);
        }
    }

    assert_eq!(obs_deaths.len(), 2);
    let dash = svc.get_dashboard(&db, league, None).unwrap();
    assert_eq!(
        dash.character_profile.as_ref().map(|p| p.character_name.as_str()),
        Some("xDeadonuyom")
    );
    assert_eq!(dash.character_profile.as_ref().and_then(|p| p.level), Some(93));
    assert_eq!(dash.leveling_splits.len(), 2);
    assert_eq!(dash.mapping_summary.total_deaths, 2);

    // Pin conflict: pin xDeadonuyom, then see xDeadonuyom join area (counterparty evidence) -> fail closed!
    let pinned = svc
        .set_pinned_character(
            &db,
            league,
            Some("xDeadonuyom"),
            None,
            Some(dash.identity_revision),
        )
        .unwrap();
    assert_eq!(pinned.pinned_character_name.as_deref(), Some("xDeadonuyom"));
    assert!(!pinned.pin_conflict);

    svc.handle_event(
        &db,
        league,
        &ClientLogEvent::PlayerAreaPresence {
            player_name: "xDeadonuyom".into(),
            joined: true,
            timestamp: 3000,
        },
        false,
    )
    .unwrap();
    let conflicted = svc.get_dashboard(&db, league, None).unwrap();
    assert!(conflicted.pin_conflict);
    assert!(
        conflicted.character_profile.is_none(),
        "Conflicted pin MUST fail closed!"
    );

    // Unpin to Auto & test solo G1_2 campaign alt reroll
    let unpinned = svc
        .set_pinned_character(&db, league, None, None, Some(conflicted.identity_revision))
        .unwrap();
    assert!(!unpinned.pin_conflict);

    // Enter solo G1_2 (Level 2) -> clears profile until alt is confirmed, no inherited class!
    let svc2 = MappingService::default();
    let db2 = Database::open_in_memory().unwrap();
    db2.set_confirmed_auto_character(league, Some("MainChar"), "")
        .unwrap();
    svc2.hydrate_character_from_db(&db2, league);
    svc2.handle_event(
        &db2,
        league,
        &ClientLogEvent::AreaGenerated {
            area_level: 1,
            area_code: "G1_town".into(),
            seed: Some(1),
            zone_kind: ZoneKind::Town,
            timestamp: 100,
        },
        false,
    )
    .unwrap();
    svc2.handle_event(
        &db2,
        league,
        &ClientLogEvent::LevelUp {
            character_name: "MainChar".into(),
            class_name: Some("Deadeye".into()),
            level: 92,
            timestamp: 110,
        },
        false,
    )
    .unwrap();
    svc2.handle_event(
        &db2,
        league,
        &ClientLogEvent::AreaGenerated {
            area_level: 2,
            area_code: "G1_2".into(),
            seed: Some(2),
            zone_kind: ZoneKind::Campaign,
            timestamp: 200,
        },
        false,
    )
    .unwrap();
    assert!(
        svc2.get_dashboard(&db2, league, None)
            .unwrap()
            .character_profile
            .is_none(),
        "Solo G1_2 reroll leaves profile empty until alt is confirmed"
    );
    svc2.handle_event(
        &db2,
        league,
        &ClientLogEvent::LevelUp {
            character_name: "FreshAlt".into(),
            class_name: None,
            level: 3,
            timestamp: 250,
        },
        false,
    )
    .unwrap();
    let pre_alt = svc2.get_dashboard(&db2, league, None).unwrap();
    assert!(pre_alt.character_profile.is_none());
    let alt_dash = svc2
        .set_pinned_character(
            &db2,
            league,
            Some("FreshAlt"),
            None,
            Some(pre_alt.identity_revision),
        )
        .unwrap();
    assert_eq!(
        alt_dash.character_profile.as_ref().map(|p| p.character_name.as_str()),
        Some("FreshAlt")
    );
    assert_eq!(
        alt_dash.character_profile.as_ref().and_then(|p| p.class_name.as_deref()),
        None,
        "New alt must NOT inherit Deadeye class from MainChar!"
    );
}

#[test]
fn v117_p2_hydration_transitions_replay_idempotency_and_polluted_history_cleanup() {
    // 1. Transition reducer: provisional zone -> join -> generation -> level ordering!
    let mut red = ZoneTransitionReducer::default();
    let e1 = red.push_zone_entered_events("Riverside".into(), false, 100);
    assert!(e1.is_empty(), "held in provisional slot");
    let e2 = red.push_event(ClientLogEvent::PlayerAreaPresence {
        player_name: "PartyMate".into(),
        joined: true,
        timestamp: 100,
    });
    assert!(e2.is_empty(), "buffered behind provisional zone");
    let e3 = red.push_area_generated_events(80, "MapRiverside".into(), Some(77), ZoneKind::Map, 101);
    assert_eq!(e3.len(), 2);
    assert!(matches!(e3[0], ClientLogEvent::ZoneTransition(_)));
    assert!(matches!(
        e3[1],
        ClientLogEvent::PlayerAreaPresence { joined: true, .. }
    ));

    // 2. Hydration: presence-only, torn UTF-8 at 128 KiB boundary, late leave after earlier level
    let mut big_tail = vec![b'x'; 128 * 1024 - 1];
    big_tail.extend_from_slice("🔥\n".as_bytes());
    big_tail.extend_from_slice(
        concat!(
            "2026/12/20 10:00:00 1 a [DEBUG Client 1] Generating level 1 area \"G1_town\" with seed 1\n",
            "2026/12/20 10:00:02 2 a [INFO Client 1] : xDeadonuyom (Deadeye) is now level 92\n",
            "2026/12/20 10:00:05 3 a [INFO Client 1] : SneakyMate (Titan) is now level 94\n",
            "2026/12/20 10:00:10 4 a [INFO Client 1] : SneakyMate has left the area.\n",
        )
        .as_bytes(),
    );
    let hyd = hydrate_state_from_tail_bytes(&big_tail, true);
    // v1.1.8 §2.3: Parser tail NEVER marks an unknown actor trusted; it emits ordered evidence
    assert!(hyd.detected_character_name.is_none());
    assert!(hyd.detected_level.is_none());
    assert!(hyd.evidence.iter().any(|e| matches!(
        e,
        exile_vault_2_lib::client_log::parser::HydrationEvidenceEvent::LevelCandidate {
            character_name,
            level: 92,
            ..
        } if character_name == "xDeadonuyom"
    )));
    {
        let db_h = Database::open_in_memory().unwrap();
        let svc_h = MappingService::default();
        svc_h
            .handle_event(&db_h, "HydTest", &ClientLogEvent::Hydrated(hyd.clone()), false)
            .unwrap();
        let hd = svc_h.get_dashboard(&db_h, "HydTest", None).unwrap();
        assert!(hd.character_profile.is_none());
        assert!(hd
            .character_choices
            .iter()
            .any(|c| c.character_name == "xDeadonuyom" && c.unverified));
        assert!(!hd
            .character_choices
            .iter()
            .any(|c| c.character_name.eq_ignore_ascii_case("sneakymate")));

        // Confirmed Auto identity applies hydrated level & class cleanly
        db_h.set_confirmed_auto_character("HydTest", Some("xDeadonuyom"), "")
            .unwrap();
        let svc_h2 = MappingService::default();
        svc_h2.hydrate_character_from_db(&db_h, "HydTest");
        svc_h2
            .handle_event(&db_h, "HydTest", &ClientLogEvent::Hydrated(hyd), false)
            .unwrap();
        let hd2 = svc_h2.get_dashboard(&db_h, "HydTest", None).unwrap();
        assert_eq!(
            hd2.character_profile
                .as_ref()
                .map(|p| p.character_name.as_str()),
            Some("xDeadonuyom")
        );
        assert_eq!(hd2.character_profile.as_ref().and_then(|p| p.level), Some(92));
    }

    // Presence-only & custom-whisper hydration (started_mid_file = false, plus torn first-line skip check)
    let custom_re = vec![regex::Regex::new(r"(?i)wtb\s+(?P<item>.+)").unwrap()];
    let whisper_only = b"\n2026/12/20 10:01:00 1 a [INFO Client 1] @From TradeGuy: wtb Headhunter\n";
    let hyd_w = hydrate_state_from_tail_bytes_with_regexes(whisper_only, true, &custom_re);
    assert!(!hyd_w.evidence.is_empty());

    // 3. Isolated 2-pass historical replay: double import idempotency + duplicate run protection
    let db = Database::open_in_memory().unwrap();
    let svc = MappingService::default();
    let league = "Conquerors of Wraeclast";
    let log_lines = [
        "2026/12/20 11:00:00 1 a [DEBUG Client 1] Generating level 1 area \"G1_town\" with seed 1",
        "2026/12/20 11:00:02 2 a [INFO Client 1] : xDeadonuyom (Deadeye) is now level 92",
        "2026/12/20 11:01:00 3 a [DEBUG Client 1] Generating level 80 area \"MapRiverside\" with seed 777",
        "2026/12/20 11:01:05 4 a [INFO Client 1] : PartyMate (Titan) is now level 94",
        "2026/12/20 11:01:10 5 a [INFO Client 1] : PartyMate has been slain.",
        "2026/12/20 11:01:15 6 a [INFO Client 1] : PartyMate has left the area.",
        "2026/12/20 11:01:30 7 a [INFO Client 1] : xDeadonuyom (Deadeye) is now level 93",
        "2026/12/20 11:02:00 8 a [INFO Client 1] : xDeadonuyom has been slain.",
        "2026/12/20 11:03:00 9 a [DEBUG Client 1] Generating level 65 area \"HideoutSummit\" with seed 99",
    ];
    let parsed: Vec<ClientLogEvent> = log_lines
        .iter()
        .filter_map(|l| parse_client_log_line(l, &[]))
        .collect();
    // Cold-start replay without confirmation refuses to auto-adopt while surfacing clean candidates
    let db_cold = Database::open_in_memory().unwrap();
    let svc_cold = MappingService::default();
    let r_cold = svc_cold
        .replay_historical_events(&db_cold, league, &parsed, 1_800_000_000)
        .unwrap();
    assert_eq!(r_cold.leveling_events_imported, 0);
    let cold_d = svc_cold.get_dashboard(&db_cold, league, None).unwrap();
    assert!(cold_d.character_profile.is_none());
    assert!(cold_d
        .character_choices
        .iter()
        .any(|c| c.character_name == "xDeadonuyom" && c.unverified));
    assert!(!cold_d
        .character_choices
        .iter()
        .any(|c| c.character_name.eq_ignore_ascii_case("partymate")));

    // Confirmed Auto ownership imports exact splits + self death cleanly
    db.set_confirmed_auto_character(league, Some("xDeadonuyom"), "")
        .unwrap();
    svc.hydrate_character_from_db(&db, league);
    let r1 = svc
        .replay_historical_events(&db, league, &parsed, 1_800_000_000)
        .unwrap();
    assert_eq!(r1.map_runs_imported, 1);
    assert_eq!(r1.leveling_events_imported, 2);

    let dash1 = svc.get_dashboard(&db, league, None).unwrap();
    assert_eq!(dash1.map_runs.len(), 1);
    assert_eq!(dash1.map_runs[0].deaths, 1);
    // Attach extra deaths to prove read-only duplicate protection on 2nd import!
    db.update_map_run(
        dash1.map_runs[0].id,
        &MapRunUpdate {
            ended_at: dash1.map_runs[0].ended_at,
            duration_secs: dash1.map_runs[0].duration_secs,
            hideout_secs: dash1.map_runs[0].hideout_secs,
            deaths: 5,
            net_currency_exalt: None,
            net_currency_divine: None,
            stash_end_snapshot_id: None,
        },
    )
    .unwrap();
    let r2 = svc
        .replay_historical_events(&db, league, &parsed, 1_800_000_000)
        .unwrap();
    assert_eq!(r2.map_runs_imported, 0);
    assert_eq!(r2.leveling_events_imported, 0);
    let dash2 = svc.get_dashboard(&db, league, None).unwrap();
    assert_eq!(
        dash2.map_runs[0].deaths, 5,
        "Preexisting duplicate run MUST be protected from all replay mutations!"
    );

    // 4. Polluted history (>200 rows across characters + other league isolation + safe cleanup)
    let db_p = Database::open_in_memory().unwrap();
    let svc_p = MappingService::default();
    for lvl in 1..=90u32 {
        db_p.upsert_leveling_event(league, "xDeadonuyom", "Deadeye", lvl, "Zone", 10, 1000 + lvl as i64)
            .unwrap();
    }
    for lvl in 1..=80u32 {
        db_p.upsert_leveling_event(league, "OtherAlt", "Monk", lvl, "Zone", 10, 2000 + lvl as i64)
            .unwrap();
    }
    // Newer polluted party member with mixed case spellings in active league AND same name in Standard
    for lvl in 1..=60u32 {
        let spelling = if lvl % 2 == 0 { "Polluter" } else { "POLLUTER" };
        db_p.upsert_leveling_event(league, spelling, "Titan", lvl, "Map", 10, 5000 + lvl as i64)
            .unwrap();
    }
    db_p.upsert_leveling_event("Standard", "Polluter", "Titan", 70, "Map", 10, 9000)
        .unwrap();

    // Create an active session polluted with "Polluter" (seed confirmed Auto to simulate previously selected polluted character)
    let sess = db_p
        .create_mapping_session(league, "Polluter", 5000, None, "")
        .unwrap();
    db_p.set_confirmed_auto_character(league, Some("Polluter"), "")
        .unwrap();
    svc_p.hydrate_character_from_db(&db_p, league);
    let polluted_dash = svc_p.get_dashboard(&db_p, league, None).unwrap();
    assert_eq!(
        polluted_dash.character_profile.as_ref().map(|p| p.character_name.as_str()),
        Some("Polluter")
    );
    assert_eq!(
        polluted_dash.character_choices.len(),
        3,
        "Must list all 3 characters beyond 200 rows!"
    );

    // Wrong count or stale revision rejected
    assert!(svc_p
        .remove_character_history(
            &db_p,
            league,
            "Polluter",
            59,
            None,
            Some(polluted_dash.identity_revision),
        )
        .is_err());
    assert!(svc_p
        .remove_character_history(
            &db_p,
            league,
            "Polluter",
            60,
            None,
            Some(polluted_dash.identity_revision + 1),
        )
        .is_err());

    // Remove the false confirmed winner -> NEVER auto-promotes unconfirmed OtherAlt, clears active session label!
    let cleaned = svc_p
        .remove_character_history(
            &db_p,
            league,
            "Polluter",
            60,
            None,
            Some(polluted_dash.identity_revision),
        )
        .unwrap();
    assert!(
        cleaned.character_profile.is_none(),
        "v1.1.8 §2.2: Removing confirmed character must NOT auto-promote unconfirmed history!"
    );
    assert!(cleaned
        .removed_character_names
        .iter()
        .any(|n| n.eq_ignore_ascii_case("polluter")));
    let repaired_sess = db_p.get_mapping_session_by_id(sess.id).unwrap().unwrap();
    assert_eq!(repaired_sess.character_name, "");

    // Standard league's Polluter rows remain 100% untouched!
    let std_rows = db_p.list_leveling_events_for_key("Standard", "polluter").unwrap();
    assert_eq!(std_rows.len(), 1);

    // Pin xDeadonuyom immediately restores xDeadonuyom + its 90 splits
    let pinned_good = svc_p
        .set_pinned_character(
            &db_p,
            league,
            Some("xDeadonuyom"),
            None,
            Some(cleaned.identity_revision),
        )
        .unwrap();
    assert_eq!(
        pinned_good.character_profile.as_ref().map(|p| p.character_name.as_str()),
        Some("xDeadonuyom")
    );
    assert_eq!(pinned_good.leveling_splits.len(), 90);
    // Cannot remove active pin
    assert!(svc_p
        .remove_character_history(
            &db_p,
            league,
            "xDeadonuyom",
            90,
            None,
            Some(pinned_good.identity_revision),
        )
        .is_err());

    // Allow future detection removes manual exclusion
    let allowed = svc_p
        .allow_character_detection(
            &db_p,
            league,
            "Polluter",
            None,
            Some(pinned_good.identity_revision),
        )
        .unwrap();
    assert!(allowed.removed_character_names.is_empty());

    // Broadcast lag + Hydrated reset behavior
    svc_p.on_broadcast_lag();
    let _ = parse_client_log_line(
        "2026/12/20 10:00:00 1 a [INFO Client 1] : You have entered Clearfell Encampment.",
        &[],
    );
    let reset_hyd = HydratedLogState {
        stream_reset: true,
        ..Default::default()
    };
    svc_p
        .handle_event(&db_p, league, &ClientLogEvent::Hydrated(reset_hyd), false)
        .unwrap();
    assert_eq!(db_p.schema_version().unwrap(), 11);
}

// ===========================================================================
// §6.3 — Windows Icon Resource Constant & Version Sync Verification
// ===========================================================================

#[test]
fn v117_p3_icon_resource_id_and_version_sync_constants() {
    let pkg_ver = env!("CARGO_PKG_VERSION");
    assert_eq!(tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID, 32512);
    assert_eq!(
        exile_vault_2_lib::trade::unique_icons::UNIQUE_ICON_CACHE_VERSION,
        pkg_ver
    );
    assert!(
        exile_vault_2_lib::net::USER_AGENT.starts_with(&format!("ExileVaultII/{pkg_ver}")),
        "UA={}",
        exile_vault_2_lib::net::USER_AGENT
    );
}
