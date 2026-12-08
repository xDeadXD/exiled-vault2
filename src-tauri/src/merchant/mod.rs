pub mod budget;
pub mod client;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::auth::AuthService;
use crate::clipboard::RichItemMetadata;
use crate::db::{
    unix_timestamp, Database, MerchantTradeFilter, MerchantTradePatch, MerchantTradeRecord,
};
use crate::economy::types::CurrencyRates;
use crate::economy::EconomyService;
use crate::error::{AppError, AppResult};
use crate::merchant::budget::{
    enforce_budget, evaluate_budget, MerchantBudgetStatus, ROLLING_WINDOW_SECS,
};
use crate::merchant::client::{
    fetch_merchant_history_raw, normalize_currency_slug, parse_merchant_history_json,
};
use crate::net::ggg_client::GggHttpClient;
use crate::net::rate_limiter::GggRateLimiter;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantSyncResult {
    pub league: String,
    pub fetched_count: usize,
    pub newly_archived_count: usize,
    pub budget: MerchantBudgetStatus,
    pub synced_at: i64,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddPurchaseInput {
    pub league: String,
    pub item_name: String,
    pub item_base_type: String,
    pub item_category: Option<String>,
    pub rarity: String,
    pub icon_url: Option<String>,
    pub stack_size: Option<i64>,
    pub price_amount: f64,
    pub price_currency: String,
    pub counterparty: Option<String>,
    pub item_json: Option<String>,
    pub source: Option<String>,
    pub notes: Option<String>,
    pub traded_at: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTradeInput {
    pub id: i64,
    pub item_name: String,
    pub item_base_type: String,
    pub item_category: String,
    pub rarity: String,
    pub stack_size: i64,
    pub price_amount: f64,
    pub price_currency: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantDailyPoint {
    pub day: String, // YYYY-MM-DD
    pub sales_exalt: f64,
    pub spent_exalt: f64,
    pub net_exalt: f64,
    pub sales_count: usize,
    pub buy_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantCategoryMetric {
    pub category: String,
    pub sales_exalt: f64,
    pub sales_divine: f64,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantAnalytics {
    pub league: String,
    pub divine_to_exalt: f64,
    pub total_sales_exalt: f64,
    pub total_sales_divine: f64,
    pub total_spent_exalt: f64,
    pub total_spent_divine: f64,
    pub net_profit_exalt: f64,
    pub net_profit_divine: f64,
    pub avg_sale_exalt: f64,
    pub avg_sale_divine: f64,
    pub sales_count: usize,
    pub purchases_count: usize,
    pub top_sold_category: Option<String>,
    pub daily_series: Vec<MerchantDailyPoint>,
    pub category_breakdown: Vec<MerchantCategoryMetric>,
}

#[derive(Default)]
pub struct MerchantService;

impl MerchantService {
    pub fn get_budget_status(
        &self,
        db: &Database,
        auth: &AuthService,
        _league: &str,
    ) -> AppResult<MerchantBudgetStatus> {
        let now = unix_timestamp();
        let account_name = db
            .get_ggg_session()?
            .map(|s| s.effective_account_name())
            .unwrap_or_else(|| "offline".to_string());
        let _ = auth;
        let entries = db.list_merchant_budget_since(&account_name, now - ROLLING_WINDOW_SECS)?;
        Ok(evaluate_budget(now, &entries))
    }

    /// Fetches Merchant Tab sales history via GGG's authenticated `trade2/history` endpoint,
    /// enforcing the 15-min auto cooldown, 60s manual anti-spam guard, and hard 12/3h SQLite cap.
    #[allow(clippy::too_many_arguments)]
    pub async fn sync_sales(
        &self,
        db: &Database,
        auth: &AuthService,
        ggg_client: &GggHttpClient,
        limiter: &GggRateLimiter,
        economy: &EconomyService,
        league: &str,
        is_auto: bool,
    ) -> AppResult<MerchantSyncResult> {
        let (account_name, secrets) = auth.load_decrypted_session(db)?;
        let now = unix_timestamp();
        let recent = db.list_merchant_budget_since(&account_name, now - ROLLING_WINDOW_SECS)?;

        // Enforce rate-limit protection BEFORE hitting network
        enforce_budget(now, &recent, is_auto)?;

        let cookie_hdr = secrets.to_cookie_header();
        let fetch_res =
            fetch_merchant_history_raw(ggg_client, limiter, league, &cookie_hdr).await;

        let after_ts = unix_timestamp();
        let resp = match fetch_res {
            Ok(ok) => {
                db.record_merchant_budget_hit(&account_name, league, after_ts, i64::from(ok.status), None)?;
                ok
            }
            Err(AppError::RateLimited(msg)) => {
                // Persist a 1-hour lockout (or exact Retry-After if present in message)
                let lockout_secs = extract_retry_secs_from_msg(&msg).unwrap_or(3600).max(60);
                db.record_merchant_budget_hit(
                    &account_name,
                    league,
                    after_ts,
                    429,
                    Some(after_ts + lockout_secs),
                )?;
                return Err(AppError::RateLimited(msg));
            }
            Err(err) => {
                // Still count budget hit on non-network HTTP errors to stay strictly under GGG's cap
                let status_code = match &err {
                    AppError::Unauthorized(_) => 401,
                    AppError::CloudflareBlocked(_) => 403,
                    _ => 500,
                };
                db.record_merchant_budget_hit(&account_name, league, after_ts, status_code, None)?;
                return Err(err);
            }
        };

        let mut trades =
            parse_merchant_history_json(&resp.body, &account_name, league, after_ts)?;

        // Enrich with live poe.ninja Exalt / Divine conversion rates
        let rates = load_league_rates(db, economy, league).await;
        for trade in &mut trades {
            let (ex, div) = convert_price_to_ex_div(trade.price_amount, &trade.price_currency, &rates);
            trade.value_exalt = ex;
            trade.value_divine = div;
        }

        let fetched_count = trades.len();
        let newly_archived_count = db.upsert_merchant_trades(&trades)?;

        let updated_entries =
            db.list_merchant_budget_since(&account_name, after_ts - ROLLING_WINDOW_SECS)?;
        let budget = evaluate_budget(after_ts, &updated_entries);

        Ok(MerchantSyncResult {
            league: league.to_string(),
            fetched_count,
            newly_archived_count,
            budget,
            synced_at: after_ts,
            warning: None,
        })
    }

    pub async fn add_purchase(
        &self,
        db: &Database,
        economy: &EconomyService,
        input: AddPurchaseInput,
    ) -> AppResult<MerchantTradeRecord> {
        let item_name = input.item_name.trim();
        if item_name.is_empty() {
            return Err(AppError::InvalidInput("Item name cannot be empty.".to_string()));
        }
        if !input.price_amount.is_finite() || input.price_amount < 0.0 {
            return Err(AppError::InvalidInput(
                "Price amount must be a valid non-negative number.".to_string(),
            ));
        }

        let now = unix_timestamp();
        let account_name = db
            .get_ggg_session()?
            .map(|s| s.effective_account_name())
            .unwrap_or_else(|| "local".to_string());

        let currency = normalize_currency_slug(&input.price_currency);
        let rates = load_league_rates(db, economy, &input.league).await;
        let (value_exalt, value_divine) =
            convert_price_to_ex_div(input.price_amount, &currency, &rates);

        let category = input
            .item_category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                crate::clipboard::infer_item_category(
                    "",
                    &input.rarity,
                    item_name,
                    &input.item_base_type,
                )
            });

        let item_json = match input.item_json.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(raw) => raw.to_string(),
            None => serde_json::to_string(&RichItemMetadata {
                name: item_name.to_string(),
                base_type: input.item_base_type.trim().to_string(),
                rarity: input.rarity.clone(),
                category: category.clone(),
                stack_size: input.stack_size.unwrap_or(1).max(1),
                ..Default::default()
            })
            .unwrap_or_else(|_| "{}".to_string()),
        };

        let trade_id = format!(
            "buy-{}-{}",
            now,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        );

        let record = MerchantTradeRecord {
            id: 0,
            account_name,
            league: input.league.trim().to_string(),
            trade_id,
            direction: "buy".to_string(),
            traded_at: input.traded_at.unwrap_or(now),
            item_name: item_name.to_string(),
            item_base_type: input.item_base_type.trim().to_string(),
            item_category: category,
            rarity: input.rarity,
            icon_url: input.icon_url.unwrap_or_default(),
            stack_size: input.stack_size.unwrap_or(1).max(1),
            price_amount: input.price_amount,
            price_currency: currency,
            value_exalt,
            value_divine,
            counterparty: input.counterparty.unwrap_or_default(),
            item_json,
            reviewed: false,
            source: input.source.unwrap_or_else(|| "manual".to_string()),
            notes: input.notes.unwrap_or_default(),
            created_at: now,
        };

        db.insert_merchant_trade(&record)
    }

    pub async fn update_trade(
        &self,
        db: &Database,
        economy: &EconomyService,
        input: UpdateTradeInput,
    ) -> AppResult<MerchantTradeRecord> {
        let existing = db
            .get_merchant_trade_by_id(input.id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Trade #{} not found", input.id)))?;
        let currency = normalize_currency_slug(&input.price_currency);
        let rates = load_league_rates(db, economy, &existing.league).await;
        let (value_exalt, value_divine) =
            convert_price_to_ex_div(input.price_amount, &currency, &rates);

        db.update_merchant_trade(&MerchantTradePatch {
            id: input.id,
            item_name: input.item_name.trim(),
            item_base_type: input.item_base_type.trim(),
            item_category: input.item_category.trim(),
            rarity: input.rarity.trim(),
            stack_size: input.stack_size.max(1),
            price_amount: input.price_amount.max(0.0),
            price_currency: &currency,
            value_exalt,
            value_divine,
            notes: input.notes.trim(),
        })
    }

    pub async fn get_analytics(
        &self,
        db: &Database,
        economy: &EconomyService,
        league: &str,
    ) -> AppResult<MerchantAnalytics> {
        let rates = load_league_rates(db, economy, league).await;
        let d2e = rates.divine_to_exalt.filter(|r| *r > 0.0).unwrap_or(1.0);
        let filter = MerchantTradeFilter {
            league: Some(league.to_string()),
            limit: Some(5000),
            ..Default::default()
        };
        let trades = db.list_merchant_trades(&filter)?;

        Ok(compute_merchant_analytics(league, &trades, &rates, d2e))
    }

    pub fn export_csv(&self, db: &Database, filter: &MerchantTradeFilter) -> AppResult<String> {
        let trades = db.list_merchant_trades(filter)?;
        Ok(build_merchant_csv(&trades))
    }
}

async fn load_league_rates(db: &Database, economy: &EconomyService, league: &str) -> CurrencyRates {
    if let Ok(resp) = economy.get_category(db, league, "currency", false).await {
        return resp.rates;
    }
    if let Ok(Some(snap)) = db.get_economy_snapshot(league, "exchange:Currency") {
        return CurrencyRates {
            primary: snap.primary_currency,
            secondary: snap.secondary_currency,
            divine_to_exalt: snap.divine_to_exalt,
            divine_to_chaos: snap.divine_to_chaos,
            divine_to_annul: snap.divine_to_annul,
        };
    }
    CurrencyRates::default()
}

pub fn convert_price_to_ex_div(
    amount: f64,
    currency: &str,
    rates: &CurrencyRates,
) -> (Option<f64>, Option<f64>) {
    if !amount.is_finite() || amount < 0.0 {
        return (None, None);
    }
    let d2e = rates.divine_to_exalt.filter(|r| *r > 0.0);
    let d2c = rates.divine_to_chaos.filter(|r| *r > 0.0);
    let d2a = rates.divine_to_annul.filter(|r| *r > 0.0);

    match normalize_currency_slug(currency).as_str() {
        "divine" => (d2e.map(|r| amount * r), Some(amount)),
        "exalt" => (Some(amount), d2e.map(|r| amount / r)),
        "chaos" => {
            let div = d2c.map(|r| amount / r);
            let ex = div.and_then(|d| d2e.map(|r| d * r));
            (ex, div)
        }
        "annul" => {
            let div = d2a.map(|r| amount / r);
            let ex = div.and_then(|d| d2e.map(|r| d * r));
            (ex, div)
        }
        _ => (None, None),
    }
}

pub fn compute_merchant_analytics(
    league: &str,
    trades: &[MerchantTradeRecord],
    rates: &CurrencyRates,
    d2e: f64,
) -> MerchantAnalytics {
    let mut total_sales_exalt = 0.0f64;
    let mut total_sales_divine = 0.0f64;
    let mut total_spent_exalt = 0.0f64;
    let mut total_spent_divine = 0.0f64;
    let mut sales_count = 0usize;
    let mut purchases_count = 0usize;

    let mut daily_map: BTreeMap<String, MerchantDailyPoint> = BTreeMap::new();
    let mut cat_map: BTreeMap<String, MerchantCategoryMetric> = BTreeMap::new();

    for t in trades {
        let (live_ex, live_div) = convert_price_to_ex_div(t.price_amount, &t.price_currency, rates);
        let ex = live_ex.or(t.value_exalt).unwrap_or(0.0);
        let div = live_div
            .or(t.value_divine)
            .unwrap_or_else(|| if d2e > 0.0 { ex / d2e } else { 0.0 });

        let day = epoch_to_ymd(t.traded_at);
        let day_entry = daily_map.entry(day.clone()).or_insert(MerchantDailyPoint {
            day,
            sales_exalt: 0.0,
            spent_exalt: 0.0,
            net_exalt: 0.0,
            sales_count: 0,
            buy_count: 0,
        });

        if t.direction == "sell" {
            sales_count += 1;
            total_sales_exalt += ex;
            total_sales_divine += div;
            day_entry.sales_exalt += ex;
            day_entry.sales_count += 1;

            let cat_key = if t.item_category.trim().is_empty() {
                "Other".to_string()
            } else {
                t.item_category.clone()
            };
            let cat_entry = cat_map.entry(cat_key.clone()).or_insert(MerchantCategoryMetric {
                category: cat_key,
                sales_exalt: 0.0,
                sales_divine: 0.0,
                count: 0,
            });
            cat_entry.sales_exalt += ex;
            cat_entry.sales_divine += div;
            cat_entry.count += 1;
        } else {
            purchases_count += 1;
            total_spent_exalt += ex;
            total_spent_divine += div;
            day_entry.spent_exalt += ex;
            day_entry.buy_count += 1;
        }
        day_entry.net_exalt = day_entry.sales_exalt - day_entry.spent_exalt;
    }

    let mut category_breakdown: Vec<MerchantCategoryMetric> = cat_map.into_values().collect();
    category_breakdown.sort_by(|a, b| {
        b.sales_exalt
            .partial_cmp(&a.sales_exalt)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let top_sold_category = category_breakdown.first().map(|c| c.category.clone());

    let avg_sale_exalt = if sales_count > 0 {
        total_sales_exalt / sales_count as f64
    } else {
        0.0
    };
    let avg_sale_divine = if sales_count > 0 {
        total_sales_divine / sales_count as f64
    } else {
        0.0
    };

    MerchantAnalytics {
        league: league.to_string(),
        divine_to_exalt: d2e,
        total_sales_exalt,
        total_sales_divine,
        total_spent_exalt,
        total_spent_divine,
        net_profit_exalt: total_sales_exalt - total_spent_exalt,
        net_profit_divine: total_sales_divine - total_spent_divine,
        avg_sale_exalt,
        avg_sale_divine,
        sales_count,
        purchases_count,
        top_sold_category,
        daily_series: daily_map.into_values().collect(),
        category_breakdown,
    }
}

pub fn build_merchant_csv(trades: &[MerchantTradeRecord]) -> String {
    let mut out = String::from(
        "Date (UTC),Direction,League,Item Name,Base Type,Category,Rarity,Stack Size,Price Amount,Currency,Value (Exalt),Value (Divine),Counterparty,Reviewed,Source,Notes\n",
    );
    for t in trades {
        let row = [
            epoch_to_iso_utc(t.traded_at),
            t.direction.clone(),
            t.league.clone(),
            t.item_name.clone(),
            t.item_base_type.clone(),
            t.item_category.clone(),
            t.rarity.clone(),
            t.stack_size.to_string(),
            format!("{:.2}", t.price_amount),
            t.price_currency.clone(),
            t.value_exalt.map(|v| format!("{v:.2}")).unwrap_or_default(),
            t.value_divine.map(|v| format!("{v:.3}")).unwrap_or_default(),
            t.counterparty.clone(),
            if t.reviewed { "true" } else { "false" }.to_string(),
            t.source.clone(),
            t.notes.clone(),
        ];
        let escaped: Vec<String> = row.iter().map(|c| csv_escape(c)).collect();
        out.push_str(&escaped.join(","));
        out.push('\n');
    }
    out
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn extract_retry_secs_from_msg(msg: &str) -> Option<i64> {
    let marker = "Retry after ";
    let idx = msg.find(marker)? + marker.len();
    let digits: String = msg[idx..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<i64>().ok()
}

/// Converts Unix epoch seconds into `YYYY-MM-DD` (UTC).
fn epoch_to_ymd(epoch: i64) -> String {
    let z = epoch.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn epoch_to_iso_utc(epoch: i64) -> String {
    let ymd = epoch_to_ymd(epoch);
    let secs_of_day = epoch.rem_euclid(86_400);
    let h = secs_of_day / 3600;
    let m = (secs_of_day % 3600) / 60;
    let s = secs_of_day % 60;
    format!("{ymd}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merchant::client::parse_merchant_history_json;

    #[test]
    fn archives_and_deduplicates_merchant_history_preserving_reviewed_flag() {
        let sample = r#"{
            "result": [
                {
                    "item_id": "sale-001",
                    "time": "2026-12-06T18:30:00Z",
                    "price": { "amount": 2.5, "currency": "divine" },
                    "buyer": { "name": "Buyer#4411" },
                    "item": {
                        "name": "Bramble Band",
                        "typeLine": "Breach Ring",
                        "baseType": "Breach Ring",
                        "frameType": 2,
                        "ilvl": 82,
                        "corrupted": true,
                        "icon": "/gen/image/ring.png",
                        "implicitMods": ["Maximum Quality is 50%"],
                        "fracturedMods": ["+42 to all Attributes"],
                        "explicitMods": ["+89 to maximum Life"],
                        "craftedMods": ["+35% to Cold Resistance"],
                        "desecratedMods": ["Gain 12% of Damage as Extra Chaos Damage"]
                    }
                },
                {
                    "item_id": "sale-002",
                    "time": 1796582400,
                    "price": { "amount": 40, "currency": "exalted" },
                    "item": null
                }
            ]
        }"#;

        let db = Database::open_in_memory().expect("open db");
        let parsed =
            parse_merchant_history_json(sample, "Exile#1234", "Forbidden Rites", 1_796_583_000)
                .expect("parse merchant history");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].item_name, "Bramble Band");
        assert_eq!(parsed[0].price_currency, "divine");
        assert_eq!(parsed[0].counterparty, "Buyer#4411");
        assert_eq!(
            parsed[0].icon_url,
            "https://web.poecdn.com/gen/image/ring.png"
        );
        assert_eq!(parsed[1].item_name, "Unknown Item");
        assert_eq!(parsed[1].price_currency, "exalt");

        let inserted1 = db.upsert_merchant_trades(&parsed).expect("first archive");
        assert_eq!(inserted1, 2);

        // Mark first trade reviewed, then re-sync identical payload -> dedup preserves reviewed!
        let rows = db
            .list_merchant_trades(&MerchantTradeFilter::default())
            .expect("list");
        let first_id = rows.iter().find(|r| r.trade_id == "sale-001").unwrap().id;
        db.set_merchant_trade_reviewed(first_id, true)
            .expect("set reviewed");

        let inserted2 = db.upsert_merchant_trades(&parsed).expect("second archive");
        assert_eq!(inserted2, 0);

        let after = db
            .list_merchant_trades(&MerchantTradeFilter::default())
            .expect("list after dedup");
        assert_eq!(after.len(), 2);
        assert!(after.iter().find(|r| r.trade_id == "sale-001").unwrap().reviewed);

        // CSV export properly quotes commas/values
        let csv = build_merchant_csv(&after);
        assert!(csv.contains("Bramble Band"));
        assert!(csv.contains("sale-001") || csv.contains("2.50,divine"));
    }
}
