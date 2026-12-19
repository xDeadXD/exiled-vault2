use std::collections::HashMap;

use crate::db::{Database, StashSnapshotItemRecord};
use crate::economy::normalize::{
    exchange_snapshot_cache_key, normalize_exchange_overview, SubCategoryFilter,
};
use crate::economy::types::{CurrencyRates, NinjaExchangeOverview};
use crate::economy::EconomyService;
use crate::merchant::convert_price_to_ex_div;
use crate::stash::poe2scout::UniquePriceEntry;
use crate::stash::provider::RawStashItem;

/// Exchange categories pulled from `EconomyService` (30-min SQLite cache) for stash valuation & overlay pricing.
pub const VALUATION_EXCHANGE_CATEGORIES: &[&str] = &[
    "currency",
    "atziris-temple",
    "essences",
    "delirium",
    "breach",
    "abyss",
    "fragments",
    "runes",
    "ritual",
    "soul-cores",
    "idols",
    "uncut-gems",
    "expedition",
    "verisium",
    "forgemarks",
    "gems",
];

/// Maps each Specialty Stash tab key to the exact live `poe.ninja` exchange categories required
/// to price all of its slots (reusing `EconomyService`'s 30-min SQLite TTL & singleflight dedup).
pub fn required_economy_categories_for_stash_tab(tab_key: &str) -> &'static [&'static str] {
    match tab_key.trim().to_ascii_lowercase().as_str() {
        "abyss" => &["currency", "abyss", "ritual", "fragments"],
        "currency" => &["currency", "forgemarks"],
        "socketables" => &["currency", "runes", "soul-cores", "idols"],
        "essence" | "essences" => &["currency", "essences"],
        "delirium" => &["currency", "delirium"],
        "breach" => &["currency", "breach"],
        "fragments" | "fragment" => &["currency", "fragments"],
        "ritual" | "omens" => &["currency", "ritual", "fragments"],
        "expedition" => &["currency", "expedition", "verisium"],
        _ => VALUATION_EXCHANGE_CATEGORIES,
    }
}

/// Inspects SQLite `economy_snapshots` and returns ONLY the categories required for `tab_key`
/// that are currently missing, empty, or older than `ttl_secs`.
pub fn find_missing_or_stale_categories_for_tab(
    db: &Database,
    league: &str,
    tab_key: Option<&str>,
    ttl_secs: i64,
    now_ts: i64,
) -> Vec<&'static str> {
    let required = tab_key
        .map(required_economy_categories_for_stash_tab)
        .unwrap_or(VALUATION_EXCHANGE_CATEGORIES);

    let snaps = db
        .list_economy_snapshots_for_league(league)
        .unwrap_or_default();
    let by_key: HashMap<String, &crate::db::CachedEconomySnapshot> = snaps
        .iter()
        .map(|s| (s.category.to_ascii_lowercase(), s))
        .collect();

    let mut missing = Vec::new();
    for &cat in required {
        let Some(cache_key) = exchange_snapshot_cache_key(cat) else {
            continue;
        };
        let is_fresh = by_key
            .get(&cache_key.to_ascii_lowercase())
            .is_some_and(|snap| {
                now_ts.saturating_sub(snap.fetched_at) < ttl_secs
                    && (cat != "currency" || snap.divine_to_exalt.is_some_and(|r| r.is_finite() && r > 0.0))
                    && serde_json::from_str::<NinjaExchangeOverview>(&snap.payload_json)
                        .is_ok_and(|ov| !ov.lines.is_empty() || !ov.items.is_empty())
            });
        if !is_fresh {
            missing.push(cat);
        }
    }
    missing
}

pub fn normalize_item_lookup_key(raw: &str) -> String {
    raw.trim()
        .replace(['’', '‘', '`'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

#[derive(Debug, Clone, Default)]
pub struct PricedUnit {
    pub unit_exalt: f64,
    pub unit_divine: f64,
    pub unit_chaos: Option<f64>,
    pub unit_annul: Option<f64>,
    pub sparkline_7d: Vec<f64>,
    pub change_7d_percent: f64,
    pub volume_24h: Option<f64>,
    pub fetched_at: Option<i64>,
    pub category: String,
    pub icon_url: String,
    pub source: &'static str,
}

/// Combined live valuation table backed by Slice 2A `poe.ninja` Economy cache
/// plus optional `api.poe2scout.com` Unique item prices.
#[derive(Debug, Clone)]
pub struct StashPriceIndex {
    pub rates: CurrencyRates,
    pub divine_to_exalt: f64,
    exchange_by_name: HashMap<String, PricedUnit>,
    unique_by_name_base: HashMap<(String, String), PricedUnit>,
    unique_by_name: HashMap<String, PricedUnit>,
}

impl StashPriceIndex {
    pub async fn build_from_services(
        db: &Database,
        economy: &EconomyService,
        league: &str,
        unique_entries: &[UniquePriceEntry],
    ) -> Self {
        let mut rates = CurrencyRates::default();
        let mut exchange_by_name: HashMap<String, PricedUnit> = HashMap::new();

        for cat in VALUATION_EXCHANGE_CATEGORIES {
            if let Ok(resp) = economy.get_category(db, league, cat, false).await {
                if resp.is_stale {
                    continue;
                }
                if *cat == "currency" {
                    rates = resp.rates.clone();
                }
                let Some(d2e) = rates.divine_to_exalt.filter(|r| r.is_finite() && *r > 0.0) else {
                    continue;
                };
                let d2c = resp.rates.divine_to_chaos.or(rates.divine_to_chaos).filter(|r| *r > 0.0);
                let d2a = resp.rates.divine_to_annul.or(rates.divine_to_annul).filter(|r| *r > 0.0);
                let cat_label = pretty_exchange_category(cat);
                let fetched_at = Some(resp.fetched_at);
                for row in resp.items {
                    let unit_divine = row.price_divine;
                    let unit_exalt = unit_divine * d2e;
                    if !unit_exalt.is_finite() || unit_exalt <= 0.0 {
                        continue;
                    }
                    let unit_chaos = row.price_chaos.or_else(|| d2c.map(|r| unit_divine * r));
                    let unit_annul = row.price_annul.or_else(|| d2a.map(|r| unit_divine * r));
                    let key = normalize_item_lookup_key(&row.name);
                    exchange_by_name.entry(key).or_insert(PricedUnit {
                        unit_exalt,
                        unit_divine,
                        unit_chaos,
                        unit_annul,
                        sparkline_7d: row.sparkline_points,
                        change_7d_percent: row.change_7d_percent,
                        volume_24h: (row.volume_24h > 0.0).then_some(row.volume_24h),
                        fetched_at,
                        category: cat_label.to_string(),
                        icon_url: row.icon_url,
                        source: "poe.ninja",
                    });
                }
            }
        }

        Self::from_maps(rates, exchange_by_name, unique_entries)
    }

    /// Instant (<3ms) synchronous valuation index built strictly from SQLite-cached
    /// Slice 2A `poe.ninja` exchange snapshots—zero network calls, ideal for click-through
    /// hotkey cycling (`Alt+Left/Right/Up/Down`) and passive visual tab detection.
    pub fn build_from_cached_db(db: &Database, league: &str) -> (Self, Option<i64>) {
        let now = crate::db::unix_timestamp();
        let mut snaps = db
            .list_economy_snapshots_for_league(league)
            .unwrap_or_default();
        snaps
            .retain(|snap| now.saturating_sub(snap.fetched_at) < crate::economy::SNAPSHOT_TTL_SECS);
        let mut rates = CurrencyRates::default();
        let mut latest_fetched: Option<i64> = None;

        // Pass 1: find base rates (prefer `exchange:Currency` snapshot)
        for snap in &snaps {
            if snap.category.starts_with("stash:") {
                continue;
            }
            let clean_cat = snap
                .category
                .strip_prefix("exchange:")
                .unwrap_or(&snap.category);
            latest_fetched = Some(
                latest_fetched
                    .map(|prev| prev.max(snap.fetched_at))
                    .unwrap_or(snap.fetched_at),
            );
            if clean_cat.eq_ignore_ascii_case("Currency")
                && snap.divine_to_exalt.is_some_and(|r| r.is_finite() && r > 0.0)
            {
                rates = CurrencyRates {
                    primary: snap.primary_currency.clone(),
                    secondary: snap.secondary_currency.clone(),
                    divine_to_exalt: snap.divine_to_exalt,
                    divine_to_chaos: snap.divine_to_chaos,
                    divine_to_annul: snap.divine_to_annul,
                };
            }
        }

        let mut exchange_by_name: HashMap<String, PricedUnit> = HashMap::new();
        for snap in &snaps {
            if snap.category.starts_with("stash:") {
                continue;
            }
            let Ok(raw) = serde_json::from_str::<NinjaExchangeOverview>(&snap.payload_json) else {
                continue;
            };
            if raw.lines.is_empty() && raw.items.is_empty() {
                continue;
            }
            let clean_cat = snap
                .category
                .strip_prefix("exchange:")
                .unwrap_or(&snap.category);
            let (cat_rates, rows) = normalize_exchange_overview(
                &raw,
                clean_cat,
                SubCategoryFilter::All,
                Some(&rates),
            );
            let Some(d2e) = rates.divine_to_exalt else { continue };
            let d2c = cat_rates.divine_to_chaos.or(rates.divine_to_chaos).filter(|r| *r > 0.0);
            let d2a = cat_rates.divine_to_annul.or(rates.divine_to_annul).filter(|r| *r > 0.0);
            let cat_label = pretty_exchange_category(&clean_cat.to_ascii_lowercase());
            let fetched_at = Some(snap.fetched_at);
            for row in rows {
                let unit_divine = row.price_divine;
                let unit_exalt = unit_divine * d2e;
                if !unit_exalt.is_finite() || unit_exalt <= 0.0 {
                    continue;
                }
                let unit_chaos = row.price_chaos.or_else(|| d2c.map(|r| unit_divine * r));
                let unit_annul = row.price_annul.or_else(|| d2a.map(|r| unit_divine * r));
                let key = normalize_item_lookup_key(&row.name);
                exchange_by_name.entry(key).or_insert(PricedUnit {
                    unit_exalt,
                    unit_divine,
                    unit_chaos,
                    unit_annul,
                    sparkline_7d: row.sparkline_points,
                    change_7d_percent: row.change_7d_percent,
                    volume_24h: (row.volume_24h > 0.0).then_some(row.volume_24h),
                    fetched_at,
                    category: cat_label.to_string(),
                    icon_url: row.icon_url,
                    source: "poe.ninja",
                });
            }
        }

        (Self::from_maps(rates, exchange_by_name, &[]), latest_fetched)
    }

    fn lookup_normalized_with_variants(&self, normalized: &str) -> Option<&PricedUnit> {
        if let Some(hit) = self.exchange_by_name.get(normalized) {
            return Some(hit);
        }
        // Safe singular/plural & apostrophe fallbacks (`Rib` <-> `Ribs`, `Vertebrae` <-> `Vertebra`, etc.)
        if let Some(singular) = normalized.strip_suffix('s') {
            if let Some(hit) = self.exchange_by_name.get(singular) {
                return Some(hit);
            }
        } else {
            let plural = format!("{normalized}s");
            if let Some(hit) = self.exchange_by_name.get(&plural) {
                return Some(hit);
            }
        }
        if let Some(base) = normalized.strip_suffix("vertebrae") {
            let alt = format!("{base}vertebra");
            if let Some(hit) = self.exchange_by_name.get(&alt) {
                return Some(hit);
            }
        } else if let Some(base) = normalized.strip_suffix("vertebra") {
            let alt = format!("{base}vertebrae");
            if let Some(hit) = self.exchange_by_name.get(&alt) {
                return Some(hit);
            }
        }
        if normalized.contains('\'') {
            let no_apos = normalized.replace('\'', "");
            if let Some(hit) = self.exchange_by_name.get(&no_apos) {
                return Some(hit);
            }
        }
        None
    }

    pub fn lookup_exchange_unit(&self, item_name: &str, aliases: &[String]) -> Option<&PricedUnit> {
        let primary = normalize_item_lookup_key(item_name);
        if let Some(hit) = self.lookup_normalized_with_variants(&primary) {
            return Some(hit);
        }
        for alias in aliases {
            let key = normalize_item_lookup_key(alias);
            if let Some(hit) = self.lookup_normalized_with_variants(&key) {
                return Some(hit);
            }
        }
        None
    }

    pub fn has_live_rates(&self) -> bool {
        self.rates
            .divine_to_exalt
            .is_some_and(|r| r.is_finite() && r > 0.0)
    }

    pub fn from_maps(
        rates: CurrencyRates,
        mut exchange_by_name: HashMap<String, PricedUnit>,
        unique_entries: &[UniquePriceEntry],
    ) -> Self {
        let Some(d2e) = rates.divine_to_exalt.filter(|r| r.is_finite() && *r > 0.0) else {
            return Self {
                rates: CurrencyRates::default(),
                divine_to_exalt: 0.0,
                exchange_by_name: HashMap::new(),
                unique_by_name_base: HashMap::new(),
                unique_by_name: HashMap::new(),
            };
        };
        let d2c = rates.divine_to_chaos.filter(|r| *r > 0.0);
        let d2a = rates.divine_to_annul.filter(|r| *r > 0.0);

        // Guarantee exact core currency identities even if poe.ninja omits base currency line
        // Preserve fetched sparkline/volume/icon if poe.ninja already populated it!
        exchange_by_name
            .entry("exalted orb".to_string())
            .and_modify(|u| {
                u.unit_exalt = 1.0;
                u.unit_divine = 1.0 / d2e;
                if u.unit_chaos.is_none() {
                    u.unit_chaos = d2c.map(|r| r / d2e);
                }
                if u.unit_annul.is_none() {
                    u.unit_annul = d2a.map(|r| r / d2e);
                }
            })
            .or_insert(PricedUnit {
                unit_exalt: 1.0,
                unit_divine: 1.0 / d2e,
                unit_chaos: d2c.map(|r| r / d2e),
                unit_annul: d2a.map(|r| r / d2e),
                sparkline_7d: Vec::new(),
                change_7d_percent: 0.0,
                volume_24h: None,
                fetched_at: None,
                category: "Currency".to_string(),
                icon_url: String::new(),
                source: "poe.ninja",
            });
        exchange_by_name
            .entry("divine orb".to_string())
            .and_modify(|u| {
                u.unit_exalt = d2e;
                u.unit_divine = 1.0;
                if u.unit_chaos.is_none() {
                    u.unit_chaos = d2c;
                }
                if u.unit_annul.is_none() {
                    u.unit_annul = d2a;
                }
            })
            .or_insert(PricedUnit {
                unit_exalt: d2e,
                unit_divine: 1.0,
                unit_chaos: d2c,
                unit_annul: d2a,
                sparkline_7d: Vec::new(),
                change_7d_percent: 0.0,
                volume_24h: None,
                fetched_at: None,
                category: "Currency".to_string(),
                icon_url: String::new(),
                source: "poe.ninja",
            });
        if let Some(d2c_val) = d2c {
            exchange_by_name
                .entry("chaos orb".to_string())
                .or_insert(PricedUnit {
                    unit_exalt: d2e / d2c_val,
                    unit_divine: 1.0 / d2c_val,
                    unit_chaos: Some(1.0),
                    unit_annul: d2a.map(|a| a / d2c_val),
                    sparkline_7d: Vec::new(),
                    change_7d_percent: 0.0,
                    volume_24h: None,
                    fetched_at: None,
                    category: "Currency".to_string(),
                    icon_url: String::new(),
                    source: "poe.ninja",
                });
        }
        if let Some(d2a_val) = d2a {
            exchange_by_name
                .entry("orb of annulment".to_string())
                .or_insert(PricedUnit {
                    unit_exalt: d2e / d2a_val,
                    unit_divine: 1.0 / d2a_val,
                    unit_chaos: d2c.map(|c| c / d2a_val),
                    unit_annul: Some(1.0),
                    sparkline_7d: Vec::new(),
                    change_7d_percent: 0.0,
                    volume_24h: None,
                    fetched_at: None,
                    category: "Currency".to_string(),
                    icon_url: String::new(),
                    source: "poe.ninja",
                });
        }

        let mut unique_by_name_base: HashMap<(String, String), PricedUnit> = HashMap::new();
        let mut unique_by_name: HashMap<String, PricedUnit> = HashMap::new();

        for u in unique_entries {
            if !u.price_exalt.is_finite() || u.price_exalt <= 0.0 {
                continue;
            }
            let unit = PricedUnit {
                unit_exalt: u.price_exalt,
                unit_divine: u.price_exalt / d2e,
                unit_chaos: d2c.map(|c| (u.price_exalt / d2e) * c),
                unit_annul: d2a.map(|a| (u.price_exalt / d2e) * a),
                sparkline_7d: Vec::new(),
                change_7d_percent: 0.0,
                volume_24h: None,
                fetched_at: None,
                category: "Uniques".to_string(),
                icon_url: u.icon_url.clone(),
                source: "poe2scout",
            };
            let n_key = u.name.trim().to_ascii_lowercase();
            let b_key = u.base_type.trim().to_ascii_lowercase();
            unique_by_name_base.insert((n_key.clone(), b_key), unit.clone());
            unique_by_name.entry(n_key).or_insert(unit);
        }

        Self {
            rates,
            divine_to_exalt: d2e,
            exchange_by_name,
            unique_by_name_base,
            unique_by_name,
        }
    }

    /// Values a single `RawStashItem` honestly using `poe.ninja` exchange cache first,
    /// `poe2scout` unique fallback second, and optional listed-price fallback ONLY if opted in.
    pub fn value_item(
        &self,
        raw: &RawStashItem,
        use_listed_price_fallback: bool,
    ) -> StashSnapshotItemRecord {
        let name_key = normalize_item_lookup_key(&raw.name);
        let base_key = normalize_item_lookup_key(&raw.base_type);
        let stack = raw.stack_size.max(1) as f64;

        let matched = if raw.rarity.eq_ignore_ascii_case("Unique") {
            self.unique_by_name_base
                .get(&(name_key.clone(), base_key.clone()))
                .or_else(|| self.unique_by_name.get(&name_key))
                .or_else(|| self.exchange_by_name.get(&name_key))
        } else {
            self.exchange_by_name
                .get(&name_key)
                .or_else(|| self.exchange_by_name.get(&base_key))
        };

        let (unit_ex, unit_div, category, icon_url, price_source) = if let Some(hit) = matched {
            let icon = if !raw.icon_url.is_empty() {
                raw.icon_url.clone()
            } else {
                hit.icon_url.clone()
            };
            (
                hit.unit_exalt,
                hit.unit_divine,
                hit.category.clone(),
                icon,
                hit.source.to_string(),
            )
        } else if use_listed_price_fallback && !raw.is_sentinel_price {
            if let (Some(amt), Some(curr)) = (
                raw.listed_price_amount,
                raw.listed_price_currency.as_deref(),
            ) {
                let (ex_opt, div_opt) = convert_price_to_ex_div(amt, curr, &self.rates);
                let u_ex = ex_opt.unwrap_or(0.0);
                let u_div = div_opt.unwrap_or_else(|| {
                    if self.divine_to_exalt > 0.0 {
                        u_ex / self.divine_to_exalt
                    } else {
                        0.0
                    }
                });
                (
                    u_ex,
                    u_div,
                    raw.category.clone(),
                    raw.icon_url.clone(),
                    if u_ex > 0.0 {
                        "listed".to_string()
                    } else {
                        "unpriced".to_string()
                    },
                )
            } else {
                (
                    0.0,
                    0.0,
                    raw.category.clone(),
                    raw.icon_url.clone(),
                    "unpriced".to_string(),
                )
            }
        } else {
            (
                0.0,
                0.0,
                raw.category.clone(),
                raw.icon_url.clone(),
                "unpriced".to_string(),
            )
        };

        StashSnapshotItemRecord {
            id: 0,
            snapshot_id: 0,
            item_fingerprint: raw.item_fingerprint.clone(),
            tab_name: raw.tab_name.clone(),
            stash_kind: if raw.stash_kind.eq_ignore_ascii_case("merchant") {
                "merchant".to_string()
            } else {
                "player".to_string()
            },
            specialty_tab_key: raw.specialty_tab_key.clone(),
            x: raw.x,
            y: raw.y,
            w: raw.w.max(1),
            h: raw.h.max(1),
            name: raw.name.clone(),
            base_type: raw.base_type.clone(),
            rarity: raw.rarity.clone(),
            category,
            icon_url,
            stack_size: raw.stack_size.max(1),
            unit_value_exalt: unit_ex,
            unit_value_divine: unit_div,
            total_value_exalt: unit_ex * stack,
            total_value_divine: unit_div * stack,
            price_source,
            listed_price_text: raw.listed_price_text.clone(),
            item_json: raw.item_json.clone(),
        }
    }
}

fn pretty_exchange_category(slug: &str) -> &'static str {
    match slug.strip_prefix("exchange:").unwrap_or(slug) {
        "currency" => "Currency",
        "atziris-temple" | "vaal" => "Atziri's Temple",
        "essence" | "essences" => "Essences",
        "delirium" => "Delirium",
        "breach" => "Breach",
        "abyss" | "abyssal-bones" | "abyssalbones" => "Abyss",
        "fragment" | "fragments" => "Fragments",
        "rune" | "runes" => "Runes",
        "ritual" | "omen" | "omens" => "Ritual",
        "soul-cores" | "soul_cores" | "soulcores" => "Soul Cores",
        "idol" | "idols" => "Idols",
        "uncut-gems" | "uncut_gems" | "uncutgems" | "gems" | "lineagesupportgems" => "Gems",
        "expedition" => "Expedition",
        "verisium" | "alloys" | "verisium-alloys" => "Verisium & Alloys",
        "forgemarks" | "forgemark" | "bloodvials" => "Forgemarks",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_raw(name: &str, base: &str, rarity: &str, stack: i64) -> RawStashItem {
        RawStashItem {
            item_fingerprint: format!("fp-{name}"),
            tab_name: "Currency".to_string(),
            stash_kind: "player".to_string(),
            specialty_tab_key: "currency".to_string(),
            x: 0,
            y: 0,
            w: 1,
            h: 1,
            name: name.to_string(),
            base_type: base.to_string(),
            rarity: rarity.to_string(),
            category: "Other".to_string(),
            icon_url: String::new(),
            stack_size: stack,
            listed_price_amount: Some(50.0),
            listed_price_currency: Some("exalt".to_string()),
            listed_price_text: "50 exalt".to_string(),
            is_sentinel_price: false,
            is_merchant_listing: false,
            note: "~b/o 50 exalt".to_string(),
            item_json: "{}".to_string(),
        }
    }

    #[test]
    fn prices_currency_via_poe_ninja_and_uniques_via_poe2scout_fallback() {
        let rates = CurrencyRates {
            primary: "divine".to_string(),
            secondary: "chaos".to_string(),
            divine_to_exalt: Some(400.0),
            divine_to_chaos: Some(12.5),
            divine_to_annul: Some(2.0),
        };
        let mut exchange = HashMap::new();
        exchange.insert(
            "greater essence of life".to_string(),
            PricedUnit {
                unit_exalt: 25.0,
                unit_divine: 25.0 / 400.0,
                category: "Essences".to_string(),
                icon_url: "https://web.poecdn.com/gen/image/ess.png".to_string(),
                source: "poe.ninja",
                ..Default::default()
            },
        );

        let scout_uniques = vec![UniquePriceEntry {
            name: "Astramentis".to_string(),
            base_type: "Stellar Amulet".to_string(),
            category: "accessory".to_string(),
            icon_url: "https://web.poecdn.com/gen/image/astra.png".to_string(),
            price_exalt: 48_000.0, // 120 Divines
            quantity: 14,
        }];

        let index = StashPriceIndex::from_maps(rates, exchange, &scout_uniques);

        // 1. Stacked Divine Orbs
        let div_priced = index.value_item(&mk_raw("Divine Orb", "Divine Orb", "Currency", 3), false);
        assert_eq!(div_priced.price_source, "poe.ninja");
        assert!((div_priced.total_value_divine - 3.0).abs() < 1e-6);
        assert!((div_priced.total_value_exalt - 1200.0).abs() < 1e-6);

        // 2. Stacked Essence from poe.ninja
        let ess_priced = index.value_item(
            &mk_raw("Greater Essence of Life", "Greater Essence of Life", "Currency", 12),
            false,
        );
        assert_eq!(ess_priced.category, "Essences");
        assert!((ess_priced.total_value_exalt - 300.0).abs() < 1e-6);
        assert!((ess_priced.total_value_divine - 0.75).abs() < 1e-6);

        // 3. Unique item priced via poe2scout fallback
        let uniq_priced = index.value_item(&mk_raw("Astramentis", "Stellar Amulet", "Unique", 1), false);
        assert_eq!(uniq_priced.price_source, "poe2scout");
        assert_eq!(uniq_priced.category, "Uniques");
        assert!((uniq_priced.total_value_exalt - 48_000.0).abs() < 1e-6);
        assert!((uniq_priced.total_value_divine - 120.0).abs() < 1e-6);

        // 4. Unpriced Rare stays honestly 0 Ex unless listed fallback is explicitly enabled
        let rare_honest = index.value_item(&mk_raw("Bramble Band", "Breach Ring", "Rare", 1), false);
        assert_eq!(rare_honest.price_source, "unpriced");
        assert_eq!(rare_honest.total_value_exalt, 0.0);

        let rare_listed = index.value_item(&mk_raw("Bramble Band", "Breach Ring", "Rare", 1), true);
        assert_eq!(rare_listed.price_source, "listed");
        assert!((rare_listed.total_value_exalt - 50.0).abs() < 1e-6);
    }

    #[test]
    fn invalid_or_expired_rates_never_create_a_divine_quote() {
        for rate in [
            None,
            Some(0.0),
            Some(-1.0),
            Some(f64::INFINITY),
            Some(f64::NAN),
        ] {
            let idx = StashPriceIndex::from_maps(
                CurrencyRates {
                    divine_to_exalt: rate,
                    ..Default::default()
                },
                HashMap::new(),
                &[],
            );
            assert!(!idx.has_live_rates());
            assert!(idx.lookup_exchange_unit("Divine Orb", &[]).is_none());
            assert!(idx.lookup_exchange_unit("Exalted Orb", &[]).is_none());
        }
        let db = Database::open_in_memory().unwrap();
        let mut snap = crate::db::CachedEconomySnapshot {
            league: "test".into(),
            category: "exchange:Currency".into(),
            fetched_at: crate::db::unix_timestamp() - crate::economy::SNAPSHOT_TTL_SECS,
            primary_currency: "divine".into(),
            secondary_currency: "chaos".into(),
            divine_to_exalt: Some(400.0),
            divine_to_chaos: None,
            divine_to_annul: None,
            payload_json: "{}".into(),
        };
        db.upsert_economy_snapshot(&snap).unwrap();
        assert!(!StashPriceIndex::build_from_cached_db(&db, "test")
            .0
            .has_live_rates());
        snap.fetched_at = crate::db::unix_timestamp();
        db.upsert_economy_snapshot(&snap).unwrap();
        let idx = StashPriceIndex::build_from_cached_db(&db, "test").0;
        assert_eq!(
            idx.lookup_exchange_unit("Divine Orb", &[])
                .unwrap()
                .unit_exalt,
            400.0
        );
    }

    #[test]
    fn missing_or_stale_tab_categories_identifies_uncached_abyss_and_supports_plural_variants() {
        use crate::db::CachedEconomySnapshot;

        let db = Database::open_in_memory().expect("in-memory db");
        let league = "Conquerors of Wraeclast";
        let now = crate::db::unix_timestamp();
        let ttl = 1800i64;

        let make_snap = |cat: &str, fetched_at: i64, items_json: &str, lines_json: &str| {
            CachedEconomySnapshot {
                league: league.to_string(),
                category: cat.to_string(),
                fetched_at,
                primary_currency: "divine".to_string(),
                secondary_currency: "chaos".to_string(),
                divine_to_exalt: Some(360.0),
                divine_to_chaos: Some(12.0),
                divine_to_annul: Some(2.0),
                payload_json: format!(
                    r#"{{"core":{{"primary":"divine","secondary":"chaos","rates":{{"exalted":360.0,"chaos":12.0}},"items":[]}},"items":{items_json},"lines":{lines_json}}}"#
                ),
            }
        };

        // Simulate startup state where Home loaded Currency, Fragments, and Ritual — but NOT Abyss!
        db.upsert_economy_snapshot(&make_snap(
            "exchange:Currency",
            now - 60,
            r#"[{"id":"divine","name":"Divine Orb","category":"Currency","image":"","detailsId":"divine-orb"}]"#,
            r#"[{"id":"divine","primaryValue":1.0}]"#,
        ))
        .unwrap();
        db.upsert_economy_snapshot(&make_snap(
            "exchange:Fragments",
            now - 60,
            r#"[{"id":"kulemaks-invitation","name":"Kulemak's Invitation","category":"Fragments","image":"","detailsId":"kulemaks-invitation"}]"#,
            r#"[{"id":"kulemaks-invitation","primaryValue":1.16}]"#,
        ))
        .unwrap();
        db.upsert_economy_snapshot(&make_snap(
            "exchange:Ritual",
            now - 60,
            r#"[{"id":"omen-of-light","name":"Omen of Light","category":"Ritual","image":"","detailsId":"omen-of-light"}]"#,
            r#"[{"id":"omen-of-light","primaryValue":4.75}]"#,
        ))
        .unwrap();

        // Abyss tab MUST report `["abyss"]` missing even though Currency/Fragments/Ritual are fresh!
        let missing_before =
            find_missing_or_stale_categories_for_tab(&db, league, Some("abyss"), ttl, now);
        assert_eq!(missing_before, vec!["abyss"]);

        // Save fresh `exchange:Abyss` snapshot -> now 0 missing categories for Abyss tab!
        db.upsert_economy_snapshot(&make_snap(
            "exchange:Abyss",
            now - 10,
            r#"[
                {"id":"gnawed-rib","name":"Gnawed Rib","category":"Abyss","image":"","detailsId":"gnawed-rib"},
                {"id":"preserved-vertebrae","name":"Preserved Vertebrae","category":"Abyss","image":"","detailsId":"preserved-vertebrae"}
            ]"#,
            r#"[
                {"id":"gnawed-rib","primaryValue":0.025},
                {"id":"preserved-vertebrae","primaryValue":0.42}
            ]"#,
        ))
        .unwrap();

        assert!(
            find_missing_or_stale_categories_for_tab(&db, league, Some("abyss"), ttl, now)
                .is_empty()
        );

        // Once expired past TTL, `abyss` is detected as stale again
        let stale_after =
            find_missing_or_stale_categories_for_tab(&db, league, Some("abyss"), ttl, now + ttl);
        assert_eq!(stale_after, vec!["currency", "abyss", "ritual", "fragments"]);

        // Verify `build_from_cached_db` strips `"exchange:"` cleanly & supports singular/plural lookup
        let (idx, _) = StashPriceIndex::build_from_cached_db(&db, league);
        let rib = idx
            .lookup_exchange_unit("Gnawed Ribs", &[])
            .expect("plural Gnawed Ribs resolves to Gnawed Rib");
        assert_eq!(rib.category, "Abyss");
        assert!((rib.unit_divine - 0.025).abs() < 1e-6);
        assert!((rib.unit_exalt - 9.0).abs() < 1e-6);

        let vert = idx
            .lookup_exchange_unit("Preserved Vertebra", &[])
            .expect("singular Preserved Vertebra resolves to Preserved Vertebrae");
        assert!((vert.unit_divine - 0.42).abs() < 1e-6);

        // Verify every specialty tab key maps to valid exchange cache keys
        for tab in [
            "abyss",
            "currency",
            "socketables",
            "essence",
            "delirium",
            "breach",
            "fragments",
            "ritual",
            "expedition",
        ] {
            let cats = required_economy_categories_for_stash_tab(tab);
            assert!(!cats.is_empty());
            for cat in cats {
                assert!(
                    exchange_snapshot_cache_key(cat).is_some(),
                    "category '{cat}' for tab '{tab}' must resolve to an exchange snapshot key"
                );
            }
        }
    }
}
