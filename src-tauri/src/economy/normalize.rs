use std::collections::HashMap;

use crate::economy::types::{
    CurrencyRates, EconomyItemRow, NinjaExchangeCore, NinjaExchangeLine, NinjaExchangeOverview,
    NinjaItemMeta, NinjaSparkline, NinjaStashItemOverview,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategorySource {
    Exchange {
        api_type: &'static str,
        sub_category_filter: SubCategoryFilter,
    },
    Stash {
        api_type: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubCategoryFilter {
    All,
    ExcludeVaal,
    OnlyVaal,
}

/// Maps UI category slugs (from `02_economy.png`) and stash-overlay category hints to live
/// `poe.ninja` PoE 2 endpoints (`0` empty/404 categories).
pub fn resolve_category_source(ui_category: &str) -> CategorySource {
    match ui_category.trim().to_ascii_lowercase().as_str() {
        "currency" => CategorySource::Exchange {
            api_type: "Currency",
            sub_category_filter: SubCategoryFilter::ExcludeVaal,
        },
        "atziris-temple" | "vaal" => CategorySource::Exchange {
            api_type: "Currency",
            sub_category_filter: SubCategoryFilter::OnlyVaal,
        },
        "essence" | "essences" => CategorySource::Exchange {
            api_type: "Essences",
            sub_category_filter: SubCategoryFilter::All,
        },
        "delirium" => CategorySource::Exchange {
            api_type: "Delirium",
            sub_category_filter: SubCategoryFilter::All,
        },
        "breach" => CategorySource::Exchange {
            api_type: "Breach",
            sub_category_filter: SubCategoryFilter::All,
        },
        "abyss" | "abyssal-bones" | "abyssal_bones" | "abyssalbones" => CategorySource::Exchange {
            api_type: "Abyss",
            sub_category_filter: SubCategoryFilter::All,
        },
        "fragment" | "fragments" => CategorySource::Exchange {
            api_type: "Fragments",
            sub_category_filter: SubCategoryFilter::All,
        },
        "rune" | "runes" => CategorySource::Exchange {
            api_type: "Runes",
            sub_category_filter: SubCategoryFilter::All,
        },
        "ritual" | "omen" | "omens" => CategorySource::Exchange {
            api_type: "Ritual",
            sub_category_filter: SubCategoryFilter::All,
        },
        "soul-cores" | "soul_cores" | "soulcores" => CategorySource::Exchange {
            api_type: "SoulCores",
            sub_category_filter: SubCategoryFilter::All,
        },
        "idol" | "idols" => CategorySource::Exchange {
            api_type: "Idols",
            sub_category_filter: SubCategoryFilter::All,
        },
        "uncut-gems" | "uncut_gems" | "uncutgems" => CategorySource::Exchange {
            api_type: "UncutGems",
            sub_category_filter: SubCategoryFilter::All,
        },
        "expedition" => CategorySource::Exchange {
            api_type: "Expedition",
            sub_category_filter: SubCategoryFilter::All,
        },
        "verisium" | "alloys" | "runic-alloys" | "verisium-alloys" => CategorySource::Exchange {
            api_type: "Verisium",
            sub_category_filter: SubCategoryFilter::All,
        },
        "forgemarks" | "forgemark" | "bloodvials" | "bloodvial" | "bloodmarks" => {
            CategorySource::Exchange {
                api_type: "Forgemarks",
                sub_category_filter: SubCategoryFilter::All,
            }
        }
        "gems" | "lineagesupportgems" => CategorySource::Exchange {
            api_type: "LineageSupportGems",
            sub_category_filter: SubCategoryFilter::All,
        },
        "unique-weapons" | "uniqueweapon" => CategorySource::Stash {
            api_type: "UniqueWeapon",
        },
        "unique-armours" | "uniquearmour" => CategorySource::Stash {
            api_type: "UniqueArmour",
        },
        "unique-accessories" | "uniqueaccessory" => CategorySource::Stash {
            api_type: "UniqueAccessory",
        },
        "unique-jewels" | "uniquejewel" => CategorySource::Stash {
            api_type: "UniqueJewel",
        },
        "unique-flasks" | "uniqueflask" => CategorySource::Stash {
            api_type: "UniqueFlask",
        },
        _ => CategorySource::Exchange {
            api_type: "Currency",
            sub_category_filter: SubCategoryFilter::All,
        },
    }
}

/// Returns the canonical SQLite `economy_snapshots.category` cache key (`"exchange:<ApiType>"`)
/// for any UI exchange category slug.
pub fn exchange_snapshot_cache_key(ui_category: &str) -> Option<String> {
    match resolve_category_source(ui_category) {
        CategorySource::Exchange { api_type, .. } => Some(format!("exchange:{api_type}")),
        CategorySource::Stash { .. } => None,
    }
}

/// Resolves relative `/gen/image/...` paths from `poe.ninja` to canonical `https://web.poecdn.com/...`.
pub fn resolve_icon_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if trimmed.starts_with('/') {
        return format!("https://web.poecdn.com{trimmed}");
    }
    format!("https://web.poecdn.com/{trimmed}")
}

/// Extracts normalized Divine -> Exalt / Chaos / Annul exchange rates from `poe.ninja`'s `core`
/// object and optional `Currency` lines (needed to derive `divine_to_annul`).
pub fn extract_rates(
    core: &NinjaExchangeCore,
    lines: &[NinjaExchangeLine],
    fallback: Option<&CurrencyRates>,
) -> CurrencyRates {
    let primary = if core.primary.trim().is_empty() {
        fallback
            .map(|f| f.primary.clone())
            .unwrap_or_else(|| "divine".to_string())
    } else {
        core.primary.to_ascii_lowercase()
    };

    let secondary = if core.secondary.trim().is_empty() {
        fallback
            .map(|f| f.secondary.clone())
            .unwrap_or_else(|| "chaos".to_string())
    } else {
        core.secondary.to_ascii_lowercase()
    };

    let mut divine_to_exalt = core
        .rates
        .get("exalted")
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .or_else(|| fallback.and_then(|f| f.divine_to_exalt));

    let mut divine_to_chaos = core
        .rates
        .get("chaos")
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .or_else(|| fallback.and_then(|f| f.divine_to_chaos));

    let mut divine_to_annul = core
        .rates
        .get("annul")
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .or_else(|| fallback.and_then(|f| f.divine_to_annul));

    // When primary is divine, derive missing rates directly from Currency overview rows
    if primary == "divine" {
        for line in lines {
            if !line.primary_value.is_finite() || line.primary_value <= 0.0 {
                continue;
            }
            match line.id.as_str() {
                "exalted" if divine_to_exalt.is_none() => {
                    divine_to_exalt = Some(1.0 / line.primary_value);
                }
                "chaos" if divine_to_chaos.is_none() => {
                    divine_to_chaos = Some(1.0 / line.primary_value);
                }
                "annul" => {
                    divine_to_annul = Some(1.0 / line.primary_value);
                }
                _ => {}
            }
        }
    } else if primary == "exalted" {
        // Fallback if a future league ever sets primary = exalted
        if let Some(div_line) = lines.iter().find(|l| l.id == "divine" && l.primary_value > 0.0) {
            divine_to_exalt = Some(div_line.primary_value);
        }
    }

    CurrencyRates {
        primary,
        secondary,
        divine_to_exalt,
        divine_to_chaos,
        divine_to_annul,
    }
}

/// Normalizes a `poe.ninja` exchange overview into UI-ready `EconomyItemRow` items.
pub fn normalize_exchange_overview(
    overview: &NinjaExchangeOverview,
    ui_category: &str,
    filter: SubCategoryFilter,
    known_rates: Option<&CurrencyRates>,
) -> (CurrencyRates, Vec<EconomyItemRow>) {
    let rates = extract_rates(&overview.core, &overview.lines, known_rates);

    let mut meta_by_id: HashMap<&str, &NinjaItemMeta> = HashMap::new();
    for item in &overview.core.items {
        meta_by_id.insert(item.id.as_str(), item);
    }
    for item in &overview.items {
        meta_by_id.insert(item.id.as_str(), item);
    }

    let mut rows = Vec::with_capacity(overview.lines.len());
    for line in &overview.lines {
        if !line.primary_value.is_finite() || line.primary_value <= 0.0 {
            continue;
        }

        let meta = meta_by_id.get(line.id.as_str()).copied();
        let sub_category = meta
            .map(|m| m.category.clone())
            .unwrap_or_default();

        let is_vaal = sub_category.eq_ignore_ascii_case("vaal");
        match filter {
            SubCategoryFilter::All => {}
            SubCategoryFilter::ExcludeVaal => {
                if is_vaal {
                    continue;
                }
            }
            SubCategoryFilter::OnlyVaal => {
                if !is_vaal {
                    continue;
                }
            }
        }

        let name = meta
            .map(|m| m.name.clone())
            .unwrap_or_else(|| title_case_slug(&line.id));
        let details_id = meta
            .map(|m| m.details_id.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| line.id.clone());
        let icon_url = meta
            .map(|m| resolve_icon_url(&m.image))
            .unwrap_or_default();

        let price_divine = to_divine_value(line.primary_value, &rates);
        if !price_divine.is_finite() || price_divine <= 0.0 {
            continue;
        }

        let price_exalt = rates.divine_to_exalt.map(|r| price_divine * r);
        let price_chaos = rates.divine_to_chaos.map(|r| price_divine * r);
        let price_annul = rates.divine_to_annul.map(|r| price_divine * r);

        let default_display_currency =
            pick_default_display_currency(&line.id, &line.max_volume_currency, price_divine, &rates);

        let (change_7d_percent, sparkline_points) = extract_sparkline(line.sparkline.as_ref());

        // Compute honest 7-day absolute delta: current - previous, where previous = current / (1 + pct/100)
        let delta_divine_7d = compute_absolute_delta(price_divine, change_7d_percent);
        let delta_exalt_7d = price_exalt.map(|p| compute_absolute_delta(p, change_7d_percent));
        let delta_chaos_7d = price_chaos.map(|p| compute_absolute_delta(p, change_7d_percent));
        let delta_annul_7d = price_annul.map(|p| compute_absolute_delta(p, change_7d_percent));

        // Estimated 24h units traded: poe.ninja `volumePrimaryValue` is hourly primary-currency volume
        let volume_primary_hourly = line.volume_primary_value.max(0.0);
        let volume_24h = if line.primary_value > 0.0 && volume_primary_hourly.is_finite() {
            (volume_primary_hourly / line.primary_value) * 24.0
        } else {
            0.0
        };

        rows.push(EconomyItemRow {
            id: line.id.clone(),
            details_id,
            name,
            category: ui_category.to_string(),
            sub_category,
            icon_url,
            price_divine,
            price_exalt,
            price_chaos,
            price_annul,
            default_display_currency,
            max_volume_currency: normalize_currency_code(&line.max_volume_currency),
            max_volume_rate: line.max_volume_rate,
            volume_24h,
            volume_primary_hourly,
            change_7d_percent,
            delta_divine_7d,
            delta_exalt_7d,
            delta_chaos_7d,
            delta_annul_7d,
            sparkline_points,
        });
    }

    // Default sort: highest Divine value first (matches 02_economy.png)
    rows.sort_by(|a, b| {
        b.price_divine
            .partial_cmp(&a.price_divine)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    (rates, rows)
}

/// Normalizes a `poe.ninja` PoE 2 Stash Item Overview into `EconomyItemRow` items.
pub fn normalize_stash_overview(
    overview: &NinjaStashItemOverview,
    ui_category: &str,
    known_rates: Option<&CurrencyRates>,
) -> (CurrencyRates, Vec<EconomyItemRow>) {
    let rates = match &overview.core {
        Some(core) => extract_rates(core, &[], known_rates),
        None => known_rates.cloned().unwrap_or_default(),
    };

    let mut rows = Vec::with_capacity(overview.lines.len());
    for line in &overview.lines {
        let price_divine = if let Some(div) = line.divine_value.filter(|v| v.is_finite() && *v > 0.0)
        {
            div
        } else if let (Some(ex), Some(d2e)) = (
            line.exalted_value.filter(|v| v.is_finite() && *v > 0.0),
            rates.divine_to_exalt.filter(|r| *r > 0.0),
        ) {
            ex / d2e
        } else if let (Some(ch), Some(d2c)) = (
            line.chaos_value.filter(|v| v.is_finite() && *v > 0.0),
            rates.divine_to_chaos.filter(|r| *r > 0.0),
        ) {
            ch / d2c
        } else {
            continue;
        };

        let price_exalt = line
            .exalted_value
            .filter(|v| v.is_finite() && *v > 0.0)
            .or_else(|| rates.divine_to_exalt.map(|r| price_divine * r));
        let price_chaos = line
            .chaos_value
            .filter(|v| v.is_finite() && *v > 0.0)
            .or_else(|| rates.divine_to_chaos.map(|r| price_divine * r));
        let price_annul = rates.divine_to_annul.map(|r| price_divine * r);

        let (change_7d_percent, sparkline_points) = extract_sparkline(line.sparkline.as_ref());
        let id_str = match &line.id {
            serde_json::Value::String(s) if !s.is_empty() => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => line.name.to_ascii_lowercase().replace(' ', "-"),
        };
        let details_id = line
            .details_id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| id_str.clone());
        let volume_24h = line.listing_count.or(line.count).unwrap_or(0) as f64;

        let default_display_currency = if price_divine >= 0.8 {
            "divine".to_string()
        } else {
            "exalt".to_string()
        };

        rows.push(EconomyItemRow {
            id: id_str,
            details_id,
            name: line.name.clone(),
            category: ui_category.to_string(),
            sub_category: line.base_type.clone().unwrap_or_default(),
            icon_url: resolve_icon_url(&line.icon),
            price_divine,
            price_exalt,
            price_chaos,
            price_annul,
            default_display_currency,
            max_volume_currency: "divine".to_string(),
            max_volume_rate: 0.0,
            volume_24h,
            volume_primary_hourly: 0.0,
            change_7d_percent,
            delta_divine_7d: compute_absolute_delta(price_divine, change_7d_percent),
            delta_exalt_7d: price_exalt.map(|p| compute_absolute_delta(p, change_7d_percent)),
            delta_chaos_7d: price_chaos.map(|p| compute_absolute_delta(p, change_7d_percent)),
            delta_annul_7d: price_annul.map(|p| compute_absolute_delta(p, change_7d_percent)),
            sparkline_points,
        });
    }

    rows.sort_by(|a, b| {
        b.price_divine
            .partial_cmp(&a.price_divine)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    (rates, rows)
}

/// Picks the top 3 liquid gainers and top 3 liquid decliners across cached market categories
/// for the Home Screen `Top movers` and `Bottom movers` cards.
pub fn compute_market_movers(
    all_rows: &[EconomyItemRow],
    limit: usize,
) -> (Vec<EconomyItemRow>, Vec<EconomyItemRow>) {
    // Filter for meaningful liquidity so 1-trade outliers never pollute Home movers.
    // If very few items meet strict liquidity (e.g. brand-new league), gracefully relax threshold.
    let mut liquid: Vec<EconomyItemRow> = all_rows
        .iter()
        .filter(|r| {
            r.price_divine >= 0.01
                && r.volume_primary_hourly >= 12.0
                && r.change_7d_percent.is_finite()
                && r.change_7d_percent.abs() >= 0.5
        })
        .cloned()
        .collect();

    if liquid.len() < limit * 2 {
        liquid = all_rows
            .iter()
            .filter(|r| {
                r.price_divine > 0.0
                    && r.volume_primary_hourly >= 1.0
                    && r.change_7d_percent.is_finite()
                    && r.change_7d_percent.abs() >= 0.1
            })
            .cloned()
            .collect();
    }

    // Deduplicate by item id in case multiple views overlap
    let mut dedup: HashMap<String, EconomyItemRow> = HashMap::new();
    for row in liquid {
        dedup.entry(row.id.clone()).or_insert(row);
    }
    let unique: Vec<EconomyItemRow> = dedup.into_values().collect();

    let mut gainers: Vec<EconomyItemRow> = unique
        .iter()
        .filter(|r| r.change_7d_percent > 0.0)
        .cloned()
        .collect();
    gainers.sort_by(|a, b| {
        // Rank primarily by absolute Divine gain for high-impact movers, then % gain
        let score_a = a.delta_divine_7d.max(0.0) * 10.0 + a.change_7d_percent;
        let score_b = b.delta_divine_7d.max(0.0) * 10.0 + b.change_7d_percent;
        score_b
            .partial_cmp(&score_a)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    gainers.truncate(limit);

    let mut decliners: Vec<EconomyItemRow> = unique
        .iter()
        .filter(|r| r.change_7d_percent < 0.0)
        .cloned()
        .collect();
    decliners.sort_by(|a, b| {
        // Rank primarily by biggest negative Divine delta + % drop
        let score_a = a.delta_divine_7d.min(0.0) * 10.0 + a.change_7d_percent;
        let score_b = b.delta_divine_7d.min(0.0) * 10.0 + b.change_7d_percent;
        score_a
            .partial_cmp(&score_b)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    decliners.truncate(limit);

    (gainers, decliners)
}

fn to_divine_value(primary_value: f64, rates: &CurrencyRates) -> f64 {
    match rates.primary.as_str() {
        "divine" => primary_value,
        "exalted" => rates
            .divine_to_exalt
            .filter(|r| *r > 0.0)
            .map(|r| primary_value / r)
            .unwrap_or(primary_value),
        "chaos" => rates
            .divine_to_chaos
            .filter(|r| *r > 0.0)
            .map(|r| primary_value / r)
            .unwrap_or(primary_value),
        _ => primary_value,
    }
}

fn normalize_currency_code(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "divine" => "divine".to_string(),
        "exalted" | "exalt" => "exalt".to_string(),
        "chaos" => "chaos".to_string(),
        "annul" => "annul".to_string(),
        _ => "divine".to_string(),
    }
}

fn pick_default_display_currency(
    item_id: &str,
    max_vol_currency: &str,
    price_divine: f64,
    rates: &CurrencyRates,
) -> String {
    let max_vol = normalize_currency_code(max_vol_currency);

    // Matches 02_economy.png: Divine Orb itself quotes against secondary currency (Chaos)
    if item_id == "divine" {
        if rates.secondary == "chaos" && rates.divine_to_chaos.is_some() {
            return "chaos".to_string();
        }
        return "exalt".to_string();
    }

    // Exalted Orb quotes in Divine (as reverse ratio 392 <-> 1 Div) or Chaos
    if item_id == "exalted" {
        return "divine".to_string();
    }

    // High-value or Divine-paired items display in Divine (forward >= 1, reverse < 1)
    if price_divine >= 0.05 || (max_vol == "divine" && price_divine >= 0.01) {
        return "divine".to_string();
    }

    if max_vol == "chaos" && rates.divine_to_chaos.is_some() {
        return "chaos".to_string();
    }

    if rates.divine_to_exalt.is_some() {
        return "exalt".to_string();
    }

    "divine".to_string()
}

pub fn extract_sparkline(sparkline: Option<&NinjaSparkline>) -> (f64, Vec<f64>) {
    let Some(sp) = sparkline else {
        return (0.0, Vec::new());
    };
    let change = if sp.total_change.is_finite() {
        sp.total_change
    } else {
        0.0
    };
    // poe.ninja sparkline data points represent relative % change from the start of the 7d window.
    // Convert to a clean baseline-100 series so sparkline curves render smoothly even around 0%.
    let mut points: Vec<f64> = Vec::with_capacity(sp.data.len() + 1);
    let valid: Vec<f64> = sp
        .data
        .iter()
        .filter_map(|opt| opt.filter(|v| v.is_finite()))
        .collect();
    if !valid.is_empty() {
        points.push(100.0);
        for pct in valid {
            points.push((100.0 + pct).max(1.0));
        }
    }
    (change, points)
}

pub fn compute_absolute_delta(current_price: f64, change_7d_percent: f64) -> f64 {
    if !current_price.is_finite() || !change_7d_percent.is_finite() || change_7d_percent == 0.0 {
        return 0.0;
    }
    let factor = 1.0 + (change_7d_percent / 100.0);
    if factor <= 0.05 {
        // Guard extreme -95%+ crashes against exploding division
        return current_price * (change_7d_percent / 100.0);
    }
    let prev = current_price / factor;
    current_price - prev
}

fn title_case_slug(slug: &str) -> String {
    slug.split('-')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CURRENCY_JSON: &str = r#"{
        "core": {
            "items": [
                { "id": "divine", "name": "Divine Orb", "image": "/gen/image/div.png", "category": "Currency", "detailsId": "divine-orb" },
                { "id": "exalted", "name": "Exalted Orb", "image": "/gen/image/ex.png", "category": "Currency", "detailsId": "exalted-orb" },
                { "id": "chaos", "name": "Chaos Orb", "image": "/gen/image/ch.png", "category": "Currency", "detailsId": "chaos-orb" }
            ],
            "rates": { "exalted": 391.5, "chaos": 12.44 },
            "primary": "divine",
            "secondary": "chaos"
        },
        "lines": [
            {
                "id": "mirror",
                "primaryValue": 7947.0,
                "volumePrimaryValue": 19867.5,
                "maxVolumeCurrency": "divine",
                "maxVolumeRate": 0.0001258,
                "sparkline": { "totalChange": 24.34, "data": [0.0, null, 10.5, 24.34] }
            },
            {
                "id": "divine",
                "primaryValue": 1.0,
                "volumePrimaryValue": 6781.0,
                "maxVolumeCurrency": "chaos",
                "maxVolumeRate": 0.08042,
                "sparkline": { "totalChange": -7.70, "data": [1.0, -3.5, -7.70] }
            },
            {
                "id": "annul",
                "primaryValue": 0.5312,
                "volumePrimaryValue": 1153.0,
                "maxVolumeCurrency": "divine",
                "maxVolumeRate": 1.88,
                "sparkline": { "totalChange": 121.5, "data": [12.0, 50.0, 121.5] }
            },
            {
                "id": "ancient-infuser",
                "primaryValue": 0.7725,
                "volumePrimaryValue": 30.0,
                "maxVolumeCurrency": "divine",
                "maxVolumeRate": 1.29,
                "sparkline": { "totalChange": -0.84, "data": [-11.0, -0.84] }
            }
        ],
        "items": [
            { "id": "mirror", "name": "Mirror of Kalandra", "image": "/gen/image/mir.png", "category": "Currency", "detailsId": "mirror-of-kalandra" },
            { "id": "divine", "name": "Divine Orb", "image": "/gen/image/div.png", "category": "Currency", "detailsId": "divine-orb" },
            { "id": "annul", "name": "Orb of Annulment", "image": "/gen/image/annul.png", "category": "Currency", "detailsId": "orb-of-annulment" },
            { "id": "ancient-infuser", "name": "Ancient Infuser", "image": "/gen/image/infuser.png", "category": "Vaal", "detailsId": "ancient-infuser" }
        ]
    }"#;

    #[test]
    fn normalizes_currency_rates_and_splits_vaal_from_currency() {
        let raw: NinjaExchangeOverview =
            serde_json::from_str(SAMPLE_CURRENCY_JSON).expect("parse sample json");

        let (rates, currency_rows) = normalize_exchange_overview(
            &raw,
            "currency",
            SubCategoryFilter::ExcludeVaal,
            None,
        );
        assert_eq!(rates.divine_to_exalt, Some(391.5));
        assert_eq!(rates.divine_to_chaos, Some(12.44));
        let annul_rate = rates.divine_to_annul.expect("derived annul rate");
        assert!((annul_rate - (1.0 / 0.5312)).abs() < 1e-4);

        assert_eq!(
            resolve_icon_url(
                "https://assets.poe.ninja/poe2/items/stackablecurrency/currencymodvalues.webp"
            ),
            "https://assets.poe.ninja/poe2/items/stackablecurrency/currencymodvalues.webp"
        );
        assert_eq!(
            resolve_icon_url("/gen/image/mir.png"),
            "https://web.poecdn.com/gen/image/mir.png"
        );

        // Vaal item excluded from Currency
        assert_eq!(currency_rows.len(), 3);
        assert_eq!(currency_rows[0].id, "mirror");
        assert_eq!(
            currency_rows[0].icon_url,
            "https://web.poecdn.com/gen/image/mir.png"
        );
        // 24h volume = (19867.5 / 7947.0) * 24 = 60.0
        assert!((currency_rows[0].volume_24h - 60.0).abs() < 0.01);
        // Sparkline filtered out null and prepended baseline 100
        assert_eq!(currency_rows[0].sparkline_points, vec![100.0, 100.0, 110.5, 124.34]);

        // Divine Orb quotes in Chaos by default in ALL mode
        let divine = currency_rows.iter().find(|r| r.id == "divine").unwrap();
        assert_eq!(divine.default_display_currency, "chaos");
        assert!((divine.price_chaos.unwrap() - 12.44).abs() < 1e-4);

        // Orb of Annulment has price_divine < 1 (reverse ratio 1.88 <-> 1 Div)
        let annul = currency_rows.iter().find(|r| r.id == "annul").unwrap();
        assert_eq!(annul.default_display_currency, "divine");
        assert!((1.0 / annul.price_divine - 1.8825).abs() < 0.01);
        assert!((annul.price_annul.unwrap() - 1.0).abs() < 1e-4);

        // Atziri's Temple gets only Vaal items
        let (_, vaal_rows) = normalize_exchange_overview(
            &raw,
            "atziris-temple",
            SubCategoryFilter::OnlyVaal,
            Some(&rates),
        );
        assert_eq!(vaal_rows.len(), 1);
        assert_eq!(vaal_rows[0].id, "ancient-infuser");
    }

    #[test]
    fn handles_empty_exchange_and_stash_overviews_cleanly() {
        let empty = NinjaExchangeOverview::default();
        let (rates, rows) =
            normalize_exchange_overview(&empty, "runes", SubCategoryFilter::All, None);
        assert!(rows.is_empty());
        assert_eq!(rates.primary, "divine");

        let stash_json = r#"{
            "lines": [
                {
                    "id": 42,
                    "name": "Astramentis",
                    "icon": "/gen/image/astra.png",
                    "baseType": "Stellar Amulet",
                    "divineValue": 145.0,
                    "listingCount": 88,
                    "sparkline": { "totalChange": 5.2, "data": [1.0, 5.2] }
                }
            ]
        }"#;
        let stash: NinjaStashItemOverview = serde_json::from_str(stash_json).unwrap();
        let known = CurrencyRates {
            primary: "divine".to_string(),
            secondary: "chaos".to_string(),
            divine_to_exalt: Some(400.0),
            divine_to_chaos: Some(12.0),
            divine_to_annul: Some(2.0),
        };
        let (_, s_rows) = normalize_stash_overview(&stash, "unique-accessories", Some(&known));
        assert_eq!(s_rows.len(), 1);
        assert_eq!(s_rows[0].name, "Astramentis");
        assert_eq!(s_rows[0].price_exalt, Some(58000.0));
        assert_eq!(s_rows[0].volume_24h, 88.0);
    }

    #[test]
    fn computes_top_and_bottom_movers() {
        let raw: NinjaExchangeOverview = serde_json::from_str(SAMPLE_CURRENCY_JSON).unwrap();
        let (_, rows) =
            normalize_exchange_overview(&raw, "currency", SubCategoryFilter::All, None);
        let (top, bottom) = compute_market_movers(&rows, 3);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].id, "mirror");
        assert_eq!(bottom.len(), 2);
        assert_eq!(bottom[0].id, "divine");
    }

    #[test]
    fn resolves_and_normalizes_poe2_1_0_verisium_and_forgemarks_categories() {
        assert_eq!(
            resolve_category_source("verisium"),
            CategorySource::Exchange {
                api_type: "Verisium",
                sub_category_filter: SubCategoryFilter::All,
            }
        );
        assert_eq!(
            resolve_category_source("alloys"),
            CategorySource::Exchange {
                api_type: "Verisium",
                sub_category_filter: SubCategoryFilter::All,
            }
        );
        assert_eq!(
            resolve_category_source("forgemarks"),
            CategorySource::Exchange {
                api_type: "Forgemarks",
                sub_category_filter: SubCategoryFilter::All,
            }
        );
        assert_eq!(
            exchange_snapshot_cache_key("verisium").as_deref(),
            Some("exchange:Verisium")
        );
        assert_eq!(
            exchange_snapshot_cache_key("forgemarks").as_deref(),
            Some("exchange:Forgemarks")
        );

        let sample_verisium = r#"{
            "core": {
                "items": [],
                "rates": { "exalted": 400.0, "chaos": 12.0 },
                "primary": "divine",
                "secondary": "chaos"
            },
            "lines": [
                {
                    "id": "runic-alloy",
                    "primaryValue": 0.25,
                    "volumePrimaryValue": 50.0,
                    "maxVolumeCurrency": "divine",
                    "maxVolumeRate": 4.0,
                    "sparkline": { "totalChange": 18.4, "data": [0.0, 5.0, 18.4] }
                }
            ],
            "items": [
                {
                    "id": "runic-alloy",
                    "name": "Runic Alloy",
                    "image": "https://assets.poe.ninja/poe2/items/stackablecurrency/alloy4.webp",
                    "category": "Verisium",
                    "detailsId": "runic-alloy"
                }
            ]
        }"#;
        let parsed: NinjaExchangeOverview = serde_json::from_str(sample_verisium).unwrap();
        let (_, rows) =
            normalize_exchange_overview(&parsed, "verisium", SubCategoryFilter::All, None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Runic Alloy");
        assert_eq!(rows[0].price_exalt, Some(100.0));
        assert_eq!(
            rows[0].icon_url,
            "https://assets.poe.ninja/poe2/items/stackablecurrency/alloy4.webp"
        );
        assert_eq!(rows[0].sparkline_points, vec![100.0, 100.0, 105.0, 118.4]);
    }
}
