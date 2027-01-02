use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::clipboard::{infer_item_category, RichItemMetadata};
use crate::db::MerchantTradeRecord;
use crate::economy::normalize::resolve_icon_url;
use crate::error::{AppError, AppResult};
use crate::net::ggg_client::{GggHttpClient, GggHttpResponse};
use crate::net::rate_limiter::GggRateLimiter;

/// Fetches authenticated PoE 2 Merchant Tab sales history from GGG's backend endpoint:
/// `GET https://www.pathofexile.com/api/trade2/history/poe2/{league}`
pub async fn fetch_merchant_history_raw(
    ggg_client: &GggHttpClient,
    limiter: &GggRateLimiter,
    league: &str,
    cookie_header: &str,
) -> AppResult<GggHttpResponse> {
    let encoded_league = url::form_urlencoded::byte_serialize(league.as_bytes()).collect::<String>();
    // Path segment encoding expects `%20` for spaces rather than `+`
    let path_league = encoded_league.replace('+', "%20");
    let url = format!("https://www.pathofexile.com/api/trade2/history/poe2/{path_league}");

    ggg_client
        .get_text(limiter, "trade2:history", &url, Some(cookie_header))
        .await
}

/// Parses GGG's `trade2/history` JSON response into normalized `MerchantTradeRecord` rows.
/// Resilient to schema drift (supports `{ "result": [...] }` or direct array, integer or ISO-8601
/// timestamps, `"Unknown"` items, and all PoE 2 mod arrays including crafted/fractured/desecrated).
pub fn parse_merchant_history_json(
    raw_json: &str,
    account_name: &str,
    league: &str,
    now_epoch: i64,
) -> AppResult<Vec<MerchantTradeRecord>> {
    let root: Value = serde_json::from_str(raw_json).map_err(|e| {
        AppError::Network(format!(
            "GGG trade2/history returned non-JSON response (possible schema or auth redirect): {e}"
        ))
    })?;

    if let Some(err_msg) = root
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
    {
        return Err(AppError::Network(format!(
            "GGG trade2/history error: {err_msg}"
        )));
    }

    let entries: &[Value] = if let Some(arr) = root.get("result").and_then(Value::as_array) {
        arr
    } else if let Some(arr) = root.get("history").and_then(Value::as_array) {
        arr
    } else if let Some(arr) = root.as_array() {
        arr
    } else {
        let keys: Vec<String> = root
            .as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        return Err(AppError::Network(format!(
            "Unexpected GGG trade2/history JSON schema (missing 'result' array; top-level keys: [{}])",
            keys.join(", ")
        )));
    };

    let mut trades = Vec::with_capacity(entries.len());

    for entry in entries {
        let traded_at = parse_timestamp(
            entry
                .get("time")
                .or_else(|| entry.get("timestamp"))
                .or_else(|| entry.get("date")),
        )
        .unwrap_or(now_epoch);

        let (price_amount, price_currency) = extract_price(entry);

        let item_val = entry.get("item");
        let (item_name, item_base_type, rarity, icon_url, stack_size, item_category, rich_meta) =
            extract_item_details(item_val);

        let counterparty = entry
            .get("buyer")
            .or_else(|| entry.get("account"))
            .and_then(|b| {
                b.as_str()
                    .map(str::to_string)
                    .or_else(|| {
                        b.get("name")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .or_else(|| {
                        b.get("lastCharacterName")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
            })
            .unwrap_or_default();

        let trade_id = entry
            .get("item_id")
            .or_else(|| entry.get("id"))
            .or_else(|| entry.get("trade_id"))
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                deterministic_trade_id(
                    account_name,
                    league,
                    traded_at,
                    &item_name,
                    &item_base_type,
                    price_amount,
                    &price_currency,
                )
            });

        // Preserve the distinction between an empty socket array and missing
        // evidence when appraising older sales from the same ledger.
        let mut item_data = serde_json::to_value(&rich_meta).unwrap_or_default();
        if let Some(item) = item_val {
            if let Some(sockets) = item.get("sockets").and_then(Value::as_array) {
                item_data["socketCount"] = sockets.len().into();
            }
            for field in ["twiceCorrupted", "mirrored", "sanctified", "identified"] {
                if let Some(flag) = item.get(field).and_then(Value::as_bool) {
                    item_data[field] = flag.into();
                }
            }
        }
        let item_json = item_data.to_string();

        trades.push(MerchantTradeRecord {
            id: 0,
            account_name: account_name.to_string(),
            league: league.to_string(),
            trade_id,
            direction: "sell".to_string(),
            traded_at,
            item_name,
            item_base_type,
            item_category,
            rarity,
            icon_url,
            stack_size,
            price_amount,
            price_currency,
            value_exalt: None,
            value_divine: None,
            counterparty,
            item_json,
            reviewed: false,
            source: "ggg_history".to_string(),
            notes: String::new(),
            created_at: now_epoch,
        });
    }

    Ok(trades)
}

pub fn normalize_currency_slug(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "divine" | "div" | "divines" | "divine orb" => "divine".to_string(),
        "exalted" | "exalt" | "exalts" | "exa" | "ex" | "exalted orb" => "exalt".to_string(),
        "chaos" | "ch" | "c" | "chaos orb" => "chaos".to_string(),
        "annul" | "annulment" | "an" | "orb of annulment" => "annul".to_string(),
        "mirror" | "mir" | "mirror of kalandra" => "mirror".to_string(),
        "alch" | "alchemy" | "orb of alchemy" => "alchemy".to_string(),
        "regal" | "regal orb" => "regal".to_string(),
        "vaal" | "vaal orb" => "vaal".to_string(),
        "" => "exalt".to_string(),
        other => other.to_string(),
    }
}

fn extract_price(entry: &Value) -> (f64, String) {
    let price_obj = entry.get("price");
    let amount = price_obj
        .and_then(|p| p.get("amount"))
        .or_else(|| entry.get("amount"))
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        })
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0);

    let currency_raw = price_obj
        .and_then(|p| p.get("currency"))
        .or_else(|| entry.get("currency"))
        .and_then(Value::as_str)
        .unwrap_or("exalt");

    (amount, normalize_currency_slug(currency_raw))
}

fn extract_item_details(
    item_opt: Option<&Value>,
) -> (String, String, String, String, i64, String, RichItemMetadata) {
    let Some(item) = item_opt.filter(|v| v.is_object()) else {
        let unknown = RichItemMetadata {
            name: "Unknown Item".to_string(),
            rarity: "Normal".to_string(),
            category: "Other".to_string(),
            stack_size: 1,
            ..Default::default()
        };
        return (
            "Unknown Item".to_string(),
            String::new(),
            "Normal".to_string(),
            String::new(),
            1,
            "Other".to_string(),
            unknown,
        );
    };

    let raw_name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let type_line = item
        .get("typeLine")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let base_type_raw = item
        .get("baseType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let display_name = if !raw_name.is_empty() {
        raw_name
    } else if !type_line.is_empty() {
        type_line.clone()
    } else if !base_type_raw.is_empty() {
        base_type_raw.clone()
    } else {
        "Unknown Item".to_string()
    };

    let base_type = if !base_type_raw.is_empty() {
        base_type_raw
    } else {
        type_line
    };

    let frame_type = item.get("frameType").and_then(Value::as_i64).unwrap_or(0);
    let rarity = match frame_type {
        1 => "Magic".to_string(),
        2 => "Rare".to_string(),
        3 => "Unique".to_string(),
        4 => "Gem".to_string(),
        5 => "Currency".to_string(),
        _ => item
            .get("rarity")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| "Normal".to_string()),
    };

    let icon_url = item
        .get("icon")
        .and_then(Value::as_str)
        .map(resolve_icon_url)
        .unwrap_or_default();

    let stack_size = item
        .get("stackSize")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .max(1);
    let max_stack_size = item.get("maxStackSize").and_then(Value::as_i64);
    let item_level = item
        .get("ilvl")
        .or_else(|| item.get("itemLevel"))
        .and_then(Value::as_i64)
        .map(|v| v as i32);
    let corrupted = item
        .get("corrupted")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let properties = format_poe_kv_array(item.get("properties"));
    let requirements = format_poe_kv_array(item.get("requirements"));
    let enchant_mods = extract_str_array(item.get("enchantMods"));
    let rune_mods = extract_str_array(item.get("runeMods"));
    let implicit_mods = extract_str_array(item.get("implicitMods"));
    let fractured_mods = extract_str_array(item.get("fracturedMods"));
    let explicit_mods = extract_str_array(item.get("explicitMods"));
    let crafted_mods = extract_str_array(item.get("craftedMods"));
    let desecrated_mods = extract_str_array(item.get("desecratedMods"))
        .into_iter()
        .chain(extract_str_array(item.get("veiledMods")))
        .collect();
    let flavour_text = extract_str_array(item.get("flavourText"));
    let note = item.get("note").and_then(Value::as_str).map(str::to_string);

    let item_class = item
        .get("extended")
        .and_then(|e| e.get("category"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let category = infer_item_category(&item_class, &rarity, &display_name, &base_type);

    let rich = RichItemMetadata {
        tooltip_state: None,
        item_class,
        rarity: rarity.clone(),
        name: display_name.clone(),
        base_type: base_type.clone(),
        category: category.clone(),
        stack_size,
        max_stack_size,
        item_level,
        quality: crate::trade::search::extract_item_quality_from_properties(item.get("properties")),
        corrupted,
        properties,
        requirements,
        enchant_mods,
        rune_mods,
        implicit_mods,
        fractured_mods,
        explicit_mods,
        crafted_mods,
        desecrated_mods,
        flavour_text,
        note,
    };

    (
        display_name,
        base_type,
        rarity,
        icon_url,
        stack_size,
        category,
        rich,
    )
}

/// Strips Path of Exile 2 glossary bracket markup from property/mod text:
/// - `"[EnergyShield|Energy Shield]"` -> `"Energy Shield"`
/// - `"[Quality]"` -> `"Quality"`
pub fn clean_poe2_markup(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut inner = String::new();
            let mut closed = false;
            for ic in chars.by_ref() {
                if ic == ']' {
                    closed = true;
                    break;
                }
                inner.push(ic);
            }
            if closed {
                if let Some((_, display)) = inner.split_once('|') {
                    out.push_str(display);
                } else {
                    out.push_str(&inner);
                }
            } else {
                out.push('[');
                out.push_str(&inner);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Preserves exact array indices (mapping empty/null slots to `None`) so `extended.hashes`
/// index lookups never drift when an earlier listing description is blank or non-string.
pub fn extract_indexed_str_array(val: Option<&Value>) -> Vec<Option<String>> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|entry| {
                    let raw = entry
                        .as_str()
                        .or_else(|| entry.get("description").and_then(Value::as_str))
                        .or_else(|| entry.get("text").and_then(Value::as_str))?;
                    let cleaned = clean_poe2_markup(raw.trim());
                    if cleaned.is_empty() {
                        None
                    } else {
                        Some(cleaned)
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn extract_str_array(val: Option<&Value>) -> Vec<String> {
    extract_indexed_str_array(val)
        .into_iter()
        .flatten()
        .collect()
}

pub fn format_poe_kv_array(val: Option<&Value>) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in arr {
        let name = clean_poe2_markup(
            entry
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim(),
        );
        if name.is_empty() {
            continue;
        }
        let values: Vec<String> = entry
            .get("values")
            .and_then(Value::as_array)
            .map(|vals| {
                vals.iter()
                    .filter_map(|pair| {
                        pair.as_array()
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .or_else(|| pair.as_str())
                    })
                    .map(|s| clean_poe2_markup(s.trim()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        if values.is_empty() {
            out.push(name);
        } else {
            out.push(format!("{name}: {}", values.join(", ")));
        }
    }
    out
}

fn deterministic_trade_id(
    account: &str,
    league: &str,
    traded_at: i64,
    name: &str,
    base: &str,
    amount: f64,
    currency: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!(
        "{account}|{league}|{traded_at}|{name}|{base}|{amount:.4}|{currency}"
    ));
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(24);
    for b in digest.iter().take(12) {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!("ggg-{hex}")
}

/// Parses either a Unix epoch timestamp (seconds or milliseconds) or an ISO-8601 UTC string
/// (`YYYY-MM-DDTHH:MM:SSZ`) without requiring external datetime crates.
pub fn parse_timestamp(val: Option<&Value>) -> Option<i64> {
    let v = val?;
    if let Some(num) = v.as_i64() {
        return Some(if num > 10_000_000_000 { num / 1000 } else { num });
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if let Ok(num) = trimmed.parse::<i64>() {
            return Some(if num > 10_000_000_000 { num / 1000 } else { num });
        }
        return parse_iso8601_utc(trimmed);
    }
    None
}

fn parse_iso8601_utc(s: &str) -> Option<i64> {
    // Supports `YYYY-MM-DDTHH:MM:SSZ` or `YYYY-MM-DD HH:MM:SS` with optional fractional seconds
    let bytes = s.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let minute: i64 = s.get(14..16)?.parse().ok()?;
    let second: i64 = s.get(17..19)?.parse().ok()?;

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    // Howard Hinnant civil-from-days inverse algorithm (days since 1970-01-01)
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}
