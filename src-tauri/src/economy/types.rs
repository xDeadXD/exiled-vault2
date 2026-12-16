use std::collections::HashMap;

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Raw poe.ninja PoE 2 JSON DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaIndexState {
    #[serde(default)]
    pub economy_leagues: Vec<NinjaLeagueEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaLeagueEntry {
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub hardcore: bool,
    #[serde(default)]
    pub indexed: bool,
    #[serde(default)]
    pub is_private: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaExchangeOverview {
    #[serde(default)]
    pub core: NinjaExchangeCore,
    #[serde(default)]
    pub lines: Vec<NinjaExchangeLine>,
    #[serde(default)]
    pub items: Vec<NinjaItemMeta>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaExchangeCore {
    #[serde(default)]
    pub items: Vec<NinjaItemMeta>,
    #[serde(default)]
    pub rates: HashMap<String, f64>,
    #[serde(default)]
    pub primary: String,
    #[serde(default)]
    pub secondary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaExchangeLine {
    pub id: String,
    #[serde(default)]
    pub primary_value: f64,
    #[serde(default)]
    pub volume_primary_value: f64,
    #[serde(default)]
    pub max_volume_currency: String,
    #[serde(default)]
    pub max_volume_rate: f64,
    #[serde(default)]
    pub sparkline: Option<NinjaSparkline>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaSparkline {
    #[serde(default)]
    pub total_change: f64,
    #[serde(default)]
    pub data: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaItemMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub details_id: String,
}

/// Raw `poe.ninja` PoE 2 Stash Item Overview DTO (plug-and-play when PoE 2 unique endpoints activate).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaStashItemOverview {
    #[serde(default)]
    pub core: Option<NinjaExchangeCore>,
    #[serde(default)]
    pub lines: Vec<NinjaStashItemLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NinjaStashItemLine {
    #[serde(default)]
    pub id: serde_json::Value,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub base_type: Option<String>,
    #[serde(default)]
    pub details_id: Option<String>,
    #[serde(default)]
    pub divine_value: Option<f64>,
    #[serde(default)]
    pub exalted_value: Option<f64>,
    #[serde(default)]
    pub chaos_value: Option<f64>,
    #[serde(default)]
    pub count: Option<u64>,
    #[serde(default)]
    pub listing_count: Option<u64>,
    #[serde(default)]
    pub sparkline: Option<NinjaSparkline>,
}

// ---------------------------------------------------------------------------
// Frontend-Facing Normalized DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LeagueInfo {
    pub name: String,
    pub display_name: String,
    pub url: String,
    pub hardcore: bool,
    pub indexed: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyRates {
    pub primary: String,
    pub secondary: String,
    pub divine_to_exalt: Option<f64>,
    pub divine_to_chaos: Option<f64>,
    pub divine_to_annul: Option<f64>,
}

impl Default for CurrencyRates {
    fn default() -> Self {
        Self {
            primary: "divine".to_string(),
            secondary: "chaos".to_string(),
            divine_to_exalt: None,
            divine_to_chaos: None,
            divine_to_annul: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EconomyItemRow {
    pub id: String,
    pub details_id: String,
    pub name: String,
    /// UI category slug (e.g. "currency", "atziris-temple", "fragments", "gems")
    pub category: String,
    /// Raw source subcategory from poe.ninja (e.g. "Currency", "Vaal", "Runes")
    pub sub_category: String,
    pub icon_url: String,
    pub price_divine: f64,
    pub price_exalt: Option<f64>,
    pub price_chaos: Option<f64>,
    pub price_annul: Option<f64>,
    /// Preferred quote denominator in `ALL` mode: "divine" | "chaos" | "exalt" | "annul"
    pub default_display_currency: String,
    pub max_volume_currency: String,
    pub max_volume_rate: f64,
    /// Estimated 24h units traded (`(volumePrimaryValue / primaryValue) * 24`)
    pub volume_24h: f64,
    /// Raw hourly trade volume valued in primary currency (Divines)
    pub volume_primary_hourly: f64,
    pub change_7d_percent: f64,
    pub delta_divine_7d: f64,
    pub delta_exalt_7d: Option<f64>,
    pub delta_chaos_7d: Option<f64>,
    pub delta_annul_7d: Option<f64>,
    pub sparkline_points: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyCategoryResponse {
    pub league: String,
    pub category: String,
    pub fetched_at: i64,
    pub from_cache: bool,
    pub is_stale: bool,
    pub rates: CurrencyRates,
    pub items: Vec<EconomyItemRow>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeMarketWatchResponse {
    pub league: String,
    pub fetched_at: i64,
    pub rates: CurrencyRates,
    pub favorites: Vec<EconomyItemRow>,
    pub top_movers: Vec<EconomyItemRow>,
    pub bottom_movers: Vec<EconomyItemRow>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSearchItemMatch {
    pub id: String,
    pub details_id: String,
    pub name: String,
    pub base_type: Option<String>,
    pub category: String,
    pub category_label: String,
    pub icon_url: String,
    pub price_divine: f64,
    pub price_exalt: Option<f64>,
    pub price_chaos: Option<f64>,
    pub price_annul: Option<f64>,
    pub default_display_currency: String,
    pub change_7d_percent: f64,
    pub volume_24h: f64,
    pub is_unique: bool,
    pub trade_url: Option<String>,
    pub match_score: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalItemSearchResponse {
    pub league: String,
    pub query: String,
    pub results: Vec<GlobalSearchItemMatch>,
    pub cached_categories: usize,
    pub total_categories: usize,
    pub warming_in_background: bool,
}
