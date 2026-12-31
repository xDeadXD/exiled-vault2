use base64::{
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use exile_vault_2_lib::{
    build_advisor::{
        codec,
        evaluator::{
            legal, slots, tier, BuildUpgradeEvaluator, EstimateEvaluator, PreparedBuild, Slots,
        },
        facts, files,
        storage::{Index, Profile, Snapshot, Writer, KEY},
        xml, Gear, Preferences,
    },
    db::Database,
};
use flate2::{write::ZlibEncoder, Compression};
use serde_json::{json, Value};
use std::{fs, hint::black_box, io::Write, path::PathBuf, time::Instant};

fn vectors() -> Value {
    serde_json::from_str(include_str!("fixtures/v120/vectors.json")).unwrap()
}
fn xml_text() -> String {
    vectors()["xml"].as_str().unwrap().into()
}
fn item(name: &str) -> Gear {
    facts::clipboard(vectors()["items"][name].as_str().unwrap()).unwrap()
}
fn prepared() -> PreparedBuild {
    PreparedBuild::new(
        xml::parse(&xml_text()).unwrap(),
        Slots::new(),
        Preferences {
            offence: "attack".into(),
            ..Default::default()
        },
    )
}
fn compress(data: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    z.write_all(data).unwrap();
    z.finish().unwrap()
}
#[test]
fn release_and_zero_weight() {
    assert_eq!(env!("CARGO_PKG_VERSION"), "1.2.0");
    let db = Database::open_in_memory().unwrap();
    assert_eq!(db.schema_version().unwrap(), 11);
    for k in [KEY, "build_comparison_enabled"] {
        assert_eq!(db.get_raw_app_setting(k).unwrap(), None)
    }
    let settings = serde_json::to_value(db.get_settings().unwrap()).unwrap();
    assert!(settings.get("upgradeComparisonEnabled").is_none());
    assert!(!include_str!("../tauri.conf.json").contains("pob2"));
}
#[test]
fn link_and_transport_are_closed() {
    for url in ["https://pobb.in/a-b_c", "https://pobb.in/pob/a-b_c"] {
        assert_eq!(codec::raw_url(url).unwrap(), "https://pobb.in/pob/a-b_c")
    }
    for url in vectors()["badUrls"].as_array().unwrap() {
        assert!(codec::raw_url(url.as_str().unwrap()).is_err(), "{url}")
    }
    let mut h = reqwest::header::HeaderMap::new();
    h.insert("content-type", "text/plain; charset=utf-8".parse().unwrap());
    for code in [302, 301, 307, 404, 429, 500] {
        assert!(codec::validate_headers(reqwest::StatusCode::from_u16(code).unwrap(), &h).is_err())
    }
    assert!(codec::validate_headers(reqwest::StatusCode::OK, &h).is_ok());
    for (k, v) in [
        ("content-encoding", "gzip"),
        ("content-length", "2796205"),
        ("content-type", "text/html"),
    ] {
        let mut wrong = h.clone();
        wrong.insert(k, v.parse().unwrap());
        assert!(codec::validate_headers(reqwest::StatusCode::OK, &wrong).is_err())
    }
}
#[test]
fn single_stream_bounds_and_checksum() {
    let xml = xml_text();
    let compressed = compress(xml.as_bytes());
    for engine in [URL_SAFE, URL_SAFE_NO_PAD] {
        assert_eq!(codec::decode(&engine.encode(&compressed)).unwrap(), xml)
    }
    for bad in ["", "x", "***", "eA==\nAA", "a+b/c==", "data:abc", "AAA==="] {
        assert!(codec::decode(bad).is_err())
    }
    let mut bad = compressed.clone();
    *bad.last_mut().unwrap() ^= 1;
    for bytes in [
        bad,
        compressed[1..].to_vec(),
        compressed[..compressed.len() - 1].to_vec(),
        [compressed.clone(), vec![0]].concat(),
        compressed.repeat(2),
    ] {
        assert!(codec::decode(&URL_SAFE.encode(bytes)).is_err())
    }
    for n in [codec::XML_LIMIT, codec::XML_LIMIT + 1] {
        assert_eq!(
            codec::decode(&URL_SAFE.encode(compress(&vec![b'x'; n]))).is_ok(),
            n == codec::XML_LIMIT
        );
    }
}
#[test]
fn xml_hardening_and_selection() {
    for bad in vectors()["badXml"].as_array().unwrap() {
        assert!(xml::parse(bad.as_str().unwrap()).is_err(), "{bad}")
    }
    for bad in [
        "<a>".repeat(65) + "</a>".repeat(65).as_str(),
        "<a>".to_string() + &"x".repeat(262145) + "</a>",
        "<?xml version='1.0' encoding='UTF-16'?><a/>".into(),
        "<a>\0</a>".into(),
    ] {
        assert!(xml::document(&bad).is_err())
    }
    let b = prepared();
    assert_eq!(b.base.skill, "Lightning Arrow");
    assert_eq!(b.base.item_set, "2");
    assert_eq!(b.base.stats["FullDPS"], 0.);
    assert_eq!(b.current["Ring 1"].raw["FireResist"], 13.);
    for (set, suffix) in [(2, " Swap"), (3, " Set 3")] {
        let xml = xml_text()
            .replace("weaponSet=\"1\"", &format!("weaponSet=\"{set}\""))
            .replace("name=\"Weapon 1\"", &format!("name=\"Weapon 1{suffix}\""));
        assert_eq!(
            xml::parse(&xml).unwrap().gear["Weapon 1"].raw["Weapon DPS"],
            430.
        )
    }
    let xml="<PathOfBuilding2><Build className='A &amp; B'/><Items><Item id='1'><![CDATA[Rarity: RARE\nTest\nDualstring Bow\nPhysical Damage: 30-60]]></Item><Slot name='Weapon 1' itemId='1'/></Items></PathOfBuilding2>";
    let b = xml::parse(xml).unwrap();
    assert_eq!(b.class_name, "A & B");
    assert!(!b.gear["Weapon 1"].raw.contains_key("Weapon DPS"));
}
#[test]
fn shared_comparisons_and_thresholds() {
    let data = vectors();
    let b = prepared();
    for row in data["expect"].as_array().unwrap() {
        let c = &EstimateEvaluator.evaluate(&b, &item(row[0].as_str().unwrap()), false)[0];
        assert_eq!(c.slot, row[1]);
        assert_eq!(json!(c.tier), row[2], "{c:?}");
        assert!((c.gain.unwrap_or_default() - row[3].as_f64().unwrap_or_default()).abs() < 1e-6)
    }
    for t in data["thresholds"].as_array().unwrap() {
        assert_eq!(tier(t[0].as_f64().unwrap(), false), t[1])
    }
    assert_eq!(tier(15., true), "Sidegrade");
    assert_eq!(tier(-5., true), "Downgrade");
}
#[test]
fn item_facts_and_overrides() {
    let w = item("q0");
    assert_eq!(w.raw["pDPS"], 400.);
    assert_eq!(w.q20["pDPS"], 480.);
    let caster = item("caster");
    assert_eq!(caster.raw["Spell Damage"], 45.);
    assert_eq!(caster.raw["Levels: all spell skills"], 3.);
    let b = prepared();
    let candidate = item("body");
    let result = EstimateEvaluator.evaluate(&b, &candidate, false);
    assert!(result[0]
        .rows
        .iter()
        .any(|r| r.metric == "EnergyShield" && r.before == 6400. && r.after == 6960.));
    let edited = PreparedBuild::new(
        b.base,
        Slots::from([("Body Armour".into(), candidate.clone())]),
        Preferences::default(),
    );
    assert_eq!(
        EstimateEvaluator.evaluate(&edited, &candidate, true)[0].gain,
        Some(0.)
    );
    let mut outlier = edited.base.clone();
    outlier.stats.insert("EnergyShield".into(), 1e9);
    let b = PreparedBuild::new(outlier, Slots::new(), Preferences::default());
    assert!(EstimateEvaluator.evaluate(&b, &candidate, false)[0]
        .tier
        .is_none());
}
#[test]
fn dual_ring_and_safety() {
    let b = prepared();
    let c = EstimateEvaluator.evaluate(&b, &item("ring"), true);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].slot, "Ring 2");
    assert!(c[0]
        .rows
        .iter()
        .any(|r| r.metric == "ColdResist" && r.total && r.after == 75.));
    for word in ["Spirit", "Str", "Fire"] {
        assert!(c[1].warnings.iter().any(|w| w.contains(word)), "{c:?}")
    }
    assert!(c[1]
        .rows
        .iter()
        .any(|r| r.metric == "FireResist" && r.total && r.after == 62.));
    let mut unknown = b.clone();
    unknown.base.stats.remove("FireResistOverCap");
    assert!(EstimateEvaluator.evaluate(&unknown, &item("ring"), true)[1]
        .warnings
        .iter()
        .any(|w| w.contains("may fall")));
}
#[test]
fn hands() {
    let mut gear = Slots::new();
    for (a, b, allowed) in [
        ("bow", "Quiver", true),
        ("crossbow", "Quiver", false),
        ("staff", "Focus", false),
        ("spear", "Buckler", true),
        ("wand", "wand", false),
        ("wand", "Focus", true),
        ("dagger", "spear", false),
        ("onesword", "dagger", true),
        ("twosword", "Shield", false),
    ] {
        gear.insert(
            "Weapon 1".into(),
            Gear {
                kind: a.into(),
                ..Default::default()
            },
        );
        assert_eq!(legal(&gear, "Weapon 2", b), allowed, "{a} + {b}")
    }
    assert_eq!(slots("Ring"), ["Ring 1", "Ring 2"]);
    assert!(!legal(&gear, "Weapon 1", "trap"));
    assert!(!EstimateEvaluator.evaluate(&prepared(), &item("shield"), true)[0].legal);
}
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("ev-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
#[test]
fn local_detection_validates_manifest_and_executable() {
    let temp = Temp::new();
    let dir = &temp.0;
    assert!(files::inspect(dir).is_none());
    fs::create_dir(dir.join("Modules")).unwrap();
    for name in [
        "Modules/Build.lua",
        "Launch.lua",
        "lua51.dll",
        "lua-utf8.dll",
    ] {
        fs::write(dir.join(name), []).unwrap()
    }
    let mut bytes = [0; 70];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 64;
    bytes[64..].copy_from_slice(b"PE\0\0\x64\x86");
    fs::write(dir.join("Path of Building-PoE2.exe"), bytes).unwrap();
    let m = dir.join("manifest.xml");
    fs::write(&m, "<PoBVersion><Version number='0.28.1'/></PoBVersion>").unwrap();
    assert_eq!(files::inspect(dir).unwrap().version, "0.28.1");
    fs::write(m, "<!DOCTYPE a><PoBVersion/>").unwrap();
    assert!(files::inspect(dir).is_none());
    if let Some(found) = files::detect() {
        println!("Installed PoB2 {} {}", found.version, found.architecture);
    }
}
#[cfg(windows)]
#[test]
fn dpapi_storage_cas_rollback_and_deletion() {
    let temp = Temp::new();
    let dir = temp.0.join("builds");
    let db = Database::open_in_memory().unwrap();
    let old = db.get_settings().unwrap();
    let p = Profile::new("League".into(), None, "Test".into());
    let original = Snapshot::imported(xml_text(), Preferences::default());
    let writer = Writer::begin(&db, dir.clone(), 0).unwrap();
    assert!(Writer::begin(&db, dir.clone(), 0).is_err());
    writer.save(p, original, Some(true)).unwrap();
    let i = Index::read(&db).unwrap().0;
    let p = i.active("League", None).unwrap();
    assert!(i.active("Other", None).is_none());
    assert!(db
        .save_settings(&old)
        .unwrap()
        .upgrade_comparison_enabled
        .is_some());
    assert!(!serde_json::to_string(&db.get_settings().unwrap())
        .unwrap()
        .contains("build_advisor:"));
    let path = dir.join(&p.id).join("1.evb");
    let bytes = fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Deadeye"));
    let mut s = p.load(&dir).unwrap();
    assert_eq!(s.xml, xml_text());
    assert!(Writer::begin(&db, dir.clone(), 0).is_err());
    s.overrides.insert(
        "Ring 1".into(),
        vectors()["items"]["body"].as_str().unwrap().into(),
    );
    assert!(Writer::begin(&db, dir.clone(), 1)
        .unwrap()
        .save(p.clone(), s, None)
        .is_err());
    let writer = Writer::begin(&db, dir.clone(), 1).unwrap();
    let prev = db.get_raw_app_setting(KEY).unwrap().unwrap();
    db.set_raw_app_setting(KEY, &format!("{prev} ")).unwrap();
    assert!(writer.save(p.clone(), p.load(&dir).unwrap(), None).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(!dir.join(&p.id).join("2.evb").exists());
    fs::write(&path, b"corrupt").unwrap();
    assert!(p.load(&dir).is_err());
    let mut writer = Writer::begin(&db, dir, 1).unwrap();
    writer.index.profiles.clear();
    writer.commit(None).unwrap();
    assert!(!path.exists());
    assert_eq!(
        db.get_raw_app_setting("build_comparison_enabled").unwrap(),
        None
    );
    assert_eq!(db.schema_version().unwrap(), 11);
}
#[test]
fn evaluator_latency() {
    for k in ["bow", "body", "ring", "evasion"] {
        let b = if k == "evasion" {
            evasion_build()
        } else {
            prepared()
        };
        let g = item(k);
        let run = || black_box(EstimateEvaluator.evaluate(black_box(&b), black_box(&g), false));
        for _ in 0..1000 {
            run();
        }
        let mut samples = Vec::with_capacity(10000);
        for _ in 0..10000 {
            let t = Instant::now();
            let result = run();
            samples.push(t.elapsed().as_nanos());
            assert!(!result.is_empty())
        }
        samples.sort_unstable();
        println!(
            "{k}: p50 {} p95 {} p99 {} max {} ns",
            samples[4999], samples[9499], samples[9899], samples[9999]
        );
        if !cfg!(debug_assertions) {
            assert!(samples[9899] < 2000000)
        }
    }
}

fn evasion_build() -> PreparedBuild {
    let v = &vectors()["avoidance"];
    let mut xml = String::from("<PathOfBuilding2><Build>");
    for (stat, value) in v["stats"].as_object().unwrap() {
        xml.push_str(&format!(r#"<PlayerStat stat="{stat}" value="{value}"/>"#));
    }
    xml.push_str(&format!(
        r#"</Build><Items><Item id="1">{}</Item><Slot name="Body Armour" itemId="1"/></Items></PathOfBuilding2>"#,
        v["export"].as_str().unwrap()
    ));
    PreparedBuild::new(
        xml::parse(&xml).unwrap(),
        Slots::new(),
        Preferences::default(),
    )
}

#[test]
fn evade_and_deflect_use_build_totals_and_replace_conversions() {
    let b = evasion_build();
    let new = item("evasion");
    assert_eq!(new.raw["Evasion to Deflection"], 25.);
    let result = EstimateEvaluator.evaluate(&b, &new, true);
    let c = &result[0];
    assert_eq!(c.metric.as_deref(), Some("Evasion"));
    for r in vectors()["avoidance"]["expected"].as_array().unwrap() {
        let row = c.rows.iter().find(|x| x.total && x.metric == r[0]).unwrap();
        assert_eq!(
            (row.before, row.after),
            (r[1].as_f64().unwrap(), r[2].as_f64().unwrap())
        );
    }
    assert!(!c.rows.iter().any(|r| r.metric == "Melee Evade"));
    let mut no_mod = new.clone();
    no_mod.raw.remove("Evasion to Deflection");
    assert!(EstimateEvaluator.evaluate(&b, &no_mod, false)[0]
        .rows
        .iter()
        .any(|r| r.metric == "Deflect Chance" && r.after == 0.));
    let manual = PreparedBuild::new(
        b.base,
        Slots::from([("Body Armour".into(), new.clone())]),
        Preferences::default(),
    );
    let swapped = EstimateEvaluator.evaluate(&manual, &new, true);
    assert!(swapped[0]
        .rows
        .iter()
        .any(|r| r.metric == "Deflect Chance" && r.before == 35. && r.delta == 0.));
}

#[test]
fn passive_and_reduced_deflection_stay_anchored_across_global_evasion_changes() {
    let ring = facts::clipboard("Item Class: Rings\nRarity: Rare\nWind Coil\nRuby Ring\n--------\nItem Level: 80\n--------\n20% increased Evasion Rating").unwrap();
    assert_eq!(ring.raw["Global Evasion"], 20.);
    for (rating, target) in [(800., 840.), (2400., 2520.)] {
        let mut b = evasion_build();
        b.base.stats.insert("DeflectionRating".into(), rating);
        let comparisons = EstimateEvaluator.evaluate(&b, &ring, true);
        let rows = &comparisons[0].rows;
        assert!(rows
            .iter()
            .any(|r| r.metric == "Evasion" && r.total && r.after == 8400.));
        assert!(rows
            .iter()
            .any(|r| r.metric == "Deflection Rating" && r.before == rating && r.after == target));
        assert!(rows
            .iter()
            .any(|r| r.metric == "Chance to Evade" && r.after == 61.));
    }
}

#[test]
fn first_deflection_source_caps_missing_baselines_and_armour_conversion() {
    let mut base = evasion_build().base;
    base.gear
        .get_mut("Body Armour")
        .unwrap()
        .raw
        .remove("Evasion to Deflection");
    base.stats.insert("DeflectChance".into(), 0.);
    base.stats.insert("DeflectionRating".into(), 0.);
    let b = PreparedBuild::new(base.clone(), Slots::new(), Preferences::default());
    let new = item("evasion");
    assert!(EstimateEvaluator.evaluate(&b, &new, true)[0]
        .rows
        .iter()
        .any(|r| r.metric == "Deflect Chance" && r.before == 0. && r.after == 35.));
    base.stats.insert("EvadeChance".into(), 95.);
    let b = PreparedBuild::new(base.clone(), Slots::new(), Preferences::default());
    let capped = EstimateEvaluator.evaluate(&b, &new, true);
    assert!(capped[0]
        .rows
        .iter()
        .any(|r| r.metric == "Chance to Evade" && r.after == 95.));
    assert!(!capped[0].rows.iter().any(|r| r.metric == "Deflect Chance"));
    base.stats.retain(|k, _| !k.ends_with("Chance"));
    let b = PreparedBuild::new(base, Slots::new(), Preferences::default());
    assert!(!EstimateEvaluator.evaluate(&b, &new, true)[0]
        .rows
        .iter()
        .any(|r| r.metric.contains("Chance")));
    let mut base = evasion_build().base;
    base.stats.insert("Armour".into(), 4000.);
    let raw = format!(
        "{}\nGain Deflection Rating equal to 20% of Armour",
        vectors()["plateExport"].as_str().unwrap()
    );
    base.gear.insert(
        "Body Armour".into(),
        facts::from_export(&raw, "Body Armour").unwrap(),
    );
    base.stats.insert("DeflectionRating".into(), 800.);
    let b = PreparedBuild::new(base, Slots::new(), Preferences::default());
    let next = facts::clipboard(&format!(
        "{}\nGain Deflection Rating equal to 20% of Armour",
        vectors()["items"]["plate"].as_str().unwrap()
    ))
    .unwrap();
    assert!(EstimateEvaluator.evaluate(&b, &next, true)[0]
        .rows
        .iter()
        .any(|r| r.metric == "Deflection Rating" && r.before == 800. && r.after == 1200.));
}

#[test]
fn calibrated_defences_and_resources() {
    for spec in vectors()["scales"].as_array().unwrap() {
        let k = spec[0].as_str().unwrap();
        let mut b = prepared();
        b.preferences.primary = k.into();
        b.base.gear.clear();
        let mut g = Gear {
            kind: "Body Armour".into(),
            ..Gear::default()
        };
        g.raw.insert(k.into(), spec[1].as_f64().unwrap());
        b.base.gear.insert(g.kind.clone(), g.clone());
        b.base.stats.insert(k.into(), spec[2].as_f64().unwrap());
        let prepared = PreparedBuild::new(b.base, Slots::new(), b.preferences);
        g.raw.insert(k.into(), spec[3].as_f64().unwrap());
        let c = &EstimateEvaluator.evaluate(&prepared, &g, true)[0];
        let row = c.rows.iter().find(|r| r.total && r.metric == k).unwrap();
        assert_eq!(row.after, spec[4].as_f64().unwrap());
        assert_eq!(c.metric.as_deref(), Some(k));
    }
    let g = item("pair");
    for k in ["FireResist", "ColdResist"] {
        assert_eq!(g.raw[k], 16.)
    }
    for k in ["Str", "Dex", "Int"] {
        assert_eq!(g.raw[k], 7.)
    }
    assert_eq!(g.raw["ChaosResistMax"], 2.);
}
#[test]
fn missing_weapon_stats_can_be_supplied_by_paste() {
    let g = facts::from_export(vectors()["items"]["sword"].as_str().unwrap(), "Weapon 1").unwrap();
    assert_eq!(g.kind, "onesword");
    let mut b = prepared();
    assert_eq!(b.base.inferred_offence, "attack");
    b.base.gear.get_mut("Weapon 1").unwrap().raw.clear();
    let first = PreparedBuild::new(b.base.clone(), Slots::new(), b.preferences.clone());
    assert!(EstimateEvaluator.evaluate(&first, &item("bow"), false)[0]
        .gain
        .is_none());
    let b = PreparedBuild::new(
        b.base,
        Slots::from([("Weapon 1".into(), item("q0"))]),
        b.preferences,
    );
    let c = EstimateEvaluator.evaluate(&b, &item("bow"), true);
    assert!((c[0].gain.unwrap() - 22.4).abs() < 1e-6);
    assert_eq!(
        EstimateEvaluator.evaluate(&b, &item("q0"), true)[0].gain,
        Some(0.)
    );
}
#[test]
fn attack_components_and_spell_pools_never_multiply_aps_twice() {
    let mut b = prepared();
    for (k, n) in [
        ("PhysicalDPS", 6000.),
        ("ElementalDPS", 2000.),
        ("ChaosDPS", 0.),
    ] {
        b.base.stats.insert(k.into(), n);
    }
    assert!(EstimateEvaluator.evaluate(&b, &item("bow"), false)[0]
        .gain
        .is_none());
    let mut g = item("q0");
    g.raw.insert("eDPS".into(), 100.);
    g.raw.insert("Weapon DPS".into(), 500.);
    b.base.gear.insert("Weapon 1".into(), g.clone());
    let mut b = PreparedBuild::new(b.base, Slots::new(), b.preferences);
    g.raw.insert("pDPS".into(), 500.);
    g.raw.insert("Weapon DPS".into(), 600.);
    g.raw.insert("APS".into(), 2.5);
    assert_eq!(EstimateEvaluator.evaluate(&b, &g, true)[0].gain, Some(15.));
    let mut g = item("caster");
    b.base.gear.insert("Weapon 1".into(), g.clone());
    b.preferences.offence = "spell".into();
    b.base.stats.insert("SpellDamageInc".into(), 100.);
    let b = PreparedBuild::new(b.base, Slots::new(), b.preferences);
    g.raw.insert("Spell Damage".into(), 65.);
    assert_eq!(EstimateEvaluator.evaluate(&b, &g, true)[0].gain, Some(8.));
    g.raw.insert("Levels: all spell skills".into(), 4.);
    assert!(EstimateEvaluator.evaluate(&b, &g, true)[0].gain.is_none());
}
#[cfg(windows)]
#[test]
fn local_xml_requires_same_file_and_never_follows_links() {
    let temp = Temp::new();
    let source = temp.0.join("build.xml");
    let link = temp.0.join("other.xml");
    fs::write(&source, xml_text()).unwrap();
    let id = files::file_identity(&source).unwrap();
    assert_eq!(files::read_xml(&source, Some(id)).unwrap(), xml_text());
    assert!(files::read_xml(&source, Some(id ^ 1)).is_err());
    fs::hard_link(&source, &link).unwrap();
    assert!(files::read_xml(&link, None).is_err());
    assert!(files::read_xml(&source, None).is_err());
    assert_eq!(fs::read_to_string(&source).unwrap(), xml_text());
    for path in [
        r"\\server\build.xml",
        r"C:\user\build.xml:zone.xml",
        r"\\?\C:\user\build.xml",
    ] {
        assert!(files::checked(std::path::Path::new(path)).is_err());
    }
}
#[cfg(windows)]
#[test]
fn revisions_and_scope_do_not_leak_across_characters() {
    let temp = Temp::new();
    let dir = temp.0.join("builds");
    let db = Database::open_in_memory().unwrap();
    for (generation, league, binding, label) in [
        (0, "A", None, "general"),
        (1, "A", Some("self"), "pinned"),
        (2, "B", Some("self"), "other"),
    ] {
        let profile = Profile::new(league.into(), binding.map(str::to_string), label.into());
        Writer::begin(&db, dir.clone(), generation)
            .unwrap()
            .save(
                profile,
                Snapshot::imported(xml_text(), Preferences::default()),
                None,
            )
            .unwrap();
    }
    let i = Index::read(&db).unwrap().0;
    assert_eq!(i.active("A", None).unwrap().label, "general");
    assert_eq!(i.active("A", Some("guest")).unwrap().label, "general");
    assert_eq!(i.active("B", Some("self")).unwrap().label, "other");
    assert!(i.active("B", None).is_none());
    let p = i.active("A", Some("self")).unwrap();
    assert_eq!(p.label, "pinned");
    let sub = dir.join(&p.id);
    fs::write(sub.join("keep.txt"), "keep").unwrap();
    fs::write(sub.join("999.evb"), "orphan").unwrap();
    for gen in 3..6 {
        let index = Index::read(&db).unwrap().0;
        let p = index.active("A", Some("self")).unwrap();
        let mut snap = p.load(&dir).unwrap();
        if gen == 5 {
            snap.overrides.clear()
        } else {
            snap.overrides.insert(
                "Body Armour".into(),
                vectors()["items"]["body"].as_str().unwrap().into(),
            );
        }
        Writer::begin(&db, dir.clone(), gen)
            .unwrap()
            .save(p.clone(), snap, None)
            .unwrap();
        let index = Index::read(&db).unwrap().0;
        let saved = index
            .active("A", Some("self"))
            .unwrap()
            .load(&dir)
            .unwrap()
            .prepare()
            .unwrap();
        assert_eq!(
            saved.current["Body Armour"].raw["EnergyShield"],
            if gen == 5 { 500. } else { 780. }
        );
        assert_eq!(saved.base.stats["EnergyShield"], 6400.);
    }
    assert!(sub.join("keep.txt").exists());
    assert!(!sub.join("999.evb").exists());
    db.set_raw_app_setting(KEY, r#"{"schema":2,"generation":1,"profiles":[]}"#)
        .unwrap();
    assert!(Index::read(&db).is_err());
}

#[test]
fn realistic_export_recovers_local_rolls_and_main_skill_dps() {
    let v = vectors();
    let raw = v["weaponExport"].as_str().unwrap();
    let xml = format!(
        r#"<PathOfBuilding2><Build mainSocketGroup="1"><PlayerStat stat="TotalDPS" value="17000"/></Build>
    <Skills><Skill><Gem nameSpec="Charged Slash" level="16"/></Skill></Skills>
    <Items><Item id="3">{raw}</Item><Slot name="Weapon 1" itemId="3"/></Items></PathOfBuilding2>"#
    );
    let base = xml::parse(&xml).unwrap();
    let sword = &base.gear["Weapon 1"];
    assert!(sword.reconstructed);
    for (k, n) in [
        ("Weapon DPS", 441.),
        ("pDPS", 117.9),
        ("eDPS", 323.1),
        ("Crit Chance", 9.6),
        ("APS", 1.8),
    ] {
        assert!((sword.raw[k] - n).abs() < 1e-6, "{k} {sword:?}")
    }
    let b = PreparedBuild::new(base, Slots::new(), Preferences::default());
    let candidates = EstimateEvaluator.evaluate(&b, &item("newSword"), true);
    let c = &candidates[0];
    assert_eq!(c.skill, "Charged Slash");
    let row = c
        .rows
        .iter()
        .find(|r| r.metric == "Main Skill DPS")
        .unwrap();
    assert_eq!((row.before, row.after), (17000., 34000.));
    assert!(
        !facts::from_export(
            &raw.replace("Kalguuran Shortsword", "Unmapped Sword"),
            "Weapon 1"
        )
        .unwrap()
        .reconstructed
    );
    let partial = raw.replace("Quality: 20", "Quality: 20\nPhysical Damage: 1-2");
    assert!(
        !facts::from_export(&partial, "Weapon 1")
            .unwrap()
            .reconstructed
    );
}
#[test]
fn armour_and_max_hits_use_character_totals_and_weakest_element() {
    let v = vectors();
    let old = facts::from_export(v["plateExport"].as_str().unwrap(), "Body Armour").unwrap();
    let mut b = prepared().base;
    b.stats = serde_json::from_value(v["maxHit"].clone()).unwrap();
    b.gear = Slots::from([("Body Armour".into(), old)]);
    let b = PreparedBuild::new(b, Slots::new(), Preferences::default());
    let results = EstimateEvaluator.evaluate(&b, &item("plate"), true);
    let c = &results[0];
    for (metric, start, end) in [
        ("Armour", 4000., 6000.),
        ("Physical Max Hit", 2400., 2545.1278898819437),
        ("Elemental Max Hit", 8000., 5714.285714285715),
        ("Cold Max Hit", 8000., 8000.),
    ] {
        let r = c
            .rows
            .iter()
            .find(|r| r.total && r.metric == metric)
            .unwrap();
        assert!(
            (r.before - start).abs() < 1e-6 && (r.after - end).abs() < 1e-6,
            "{r:?}"
        );
    }
    assert_eq!(c.gain, Some(50.));
    assert_eq!(c.tier.as_deref(), Some("Sidegrade"));
    let mut unknown = b.clone();
    unknown.base.stats.remove("FireResistOverCap");
    assert!(
        !EstimateEvaluator.evaluate(&unknown, &item("plate"), true)[0]
            .rows
            .iter()
            .any(|r| r.metric == "Elemental Max Hit")
    );
}
#[test]
fn spell_level_uses_specific_skill_curve_and_gear_level_bonuses() {
    let mut b = prepared().base;
    b.skill = "Arc".into();
    b.skill_level = Some(17);
    b.inferred_offence = "spell".into();
    let mut wand = item("caster");
    b.gear = Slots::from([("Weapon 1".into(), wand.clone())]);
    let b = PreparedBuild::new(b, Slots::new(), Preferences::default());
    wand.raw.insert("Levels: all spell skills".into(), 4.);
    let results = EstimateEvaluator.evaluate(&b, &wand, true);
    let row = results[0]
        .rows
        .iter()
        .find(|r| r.metric == "Main Skill DPS")
        .unwrap();
    assert!((row.after - 8000. * 700. / 616.).abs() < 1e-6);
    assert!(results[0]
        .rows
        .iter()
        .any(|r| r.metric == "Skill Level" && r.before == 20. && r.after == 21.));
}

#[test]
fn jewellery_changes_character_armour_and_applicable_gem_levels() {
    let mut base = prepared().base;
    base.skill_level = Some(20);
    base.stats.insert("Armour".into(), 4000.);
    base.gear.insert(
        "Body Armour".into(),
        facts::from_export(vectors()["plateExport"].as_str().unwrap(), "Body Armour").unwrap(),
    );
    let b = PreparedBuild::new(base, Slots::new(), Preferences::default());
    let ring=facts::clipboard("Item Class: Rings\nRarity: Rare\nStorm Ring\nRuby Ring\n--------\nItem Level: 80\n--------\n20% increased Armour\n+1 to Level of all Projectile Skills").unwrap();
    let result = EstimateEvaluator.evaluate(&b, &ring, true);
    let rows = &result[0].rows;
    assert!(rows
        .iter()
        .any(|r| r.total && r.metric == "Armour" && r.before == 4000. && r.after == 4200.));
    assert!(rows
        .iter()
        .any(|r| r.metric == "Main Skill DPS" && (r.after - 8384.).abs() < 1e-6));
}
