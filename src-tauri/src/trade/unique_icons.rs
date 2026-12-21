//! Canonical PoE 2 Unique item artwork resolver, audited URL-only manifest loader,
//! persistent sharded SQLite icon metadata cache (`unique-icons:v1:<realm>:<locale>:<shard>`),
//! and passive Trade2 listing icon harvester.
//!
//! Security & compliance invariants:
//! - Zero local PoE item art bytes — remote HTTPS URLs ONLY, validated strictly against the
//!   same `evasset://localhost` allowlist (`cdn.poe2db.tw`, `web.poecdn.com`, `poe.ninja`, `assets.poe.ninja`).
//! - Zero schema migrations: persists inside existing SQLite v11 `trade_static_cache` under
//!   reserved `unique-icons:v1:...` endpoint keys, capped at 4,096 pairs with 24h stale revalidation.
//! - Reviewed base aliases apply strictly to equivalent artwork, NEVER to market prices.
//! - Explicit Grand Spectrum color variant pins override inconsistent upstream Scout rows.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::warn;

use crate::assets::normalize_and_validate_asset_url;
use crate::clipboard::ClientLocale;
use crate::db::{unix_timestamp, Database, TradeStaticCacheRecord};
use crate::economy::normalize::resolve_icon_url;
use crate::stash::poe2scout::{normalize_scout_icon_url, UniquePriceEntry};

const RAW_UNIQUE_ICON_MANIFEST_JSON: &str =
    include_str!("../../../data/unique_icon_urls_poe2.json");

pub const UNIQUE_ICON_CACHE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const UNIQUE_ICON_STALE_SECS: i64 = 24 * 60 * 60;
pub const UNIQUE_ICON_MAX_URLS_PER_PAIR: usize = 3;
pub const UNIQUE_ICON_TOTAL_PAIR_CAP: usize = 4_096;

const SHARDS: [&str; 8] = [
    "accessory",
    "armour",
    "flask",
    "jewel",
    "map",
    "weapon",
    "sanctum",
    "other",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniqueIconManifestEntry {
    pub name: String,
    pub base_type: String,
    #[serde(default)]
    pub disc: Option<String>,
    pub urls: Vec<String>,
    #[serde(default)]
    pub provenance: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UniqueIconManifestFile {
    #[serde(default)]
    entries: Vec<UniqueIconManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PersistedUniqueIconRecord {
    pub name: String,
    pub base_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<String>,
    pub urls: Vec<String>,
    pub source: String,
    #[serde(default)]
    pub last_success: i64,
    #[serde(default)]
    pub last_used_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UniqueIconShardPayload {
    records: HashMap<String, PersistedUniqueIconRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestedUniqueIcon {
    pub name: String,
    pub base_type: String,
    pub disc: Option<String>,
    pub shard: String,
    pub icon_url: String,
}

struct CompiledManifestIndex {
    /// Key: `(norm_name, norm_base, norm_disc)` -> validated URLs
    by_exact: HashMap<(String, String, String), Vec<String>>,
    /// Key: `(norm_name, norm_base)` -> validated URLs (disc-agnostic)
    by_pair: HashMap<(String, String), Vec<String>>,
    /// Key: `norm_name` -> validated URLs ONLY when all entries for that name agree on one icon
    by_unambiguous_name: HashMap<String, Vec<String>>,
}

static MANIFEST_INDEX: OnceLock<CompiledManifestIndex> = OnceLock::new();
static SHARD_LOCKS: OnceLock<Mutex<HashMap<String, std::sync::Arc<Mutex<()>>>>> = OnceLock::new();

fn shard_mutex(key: &str) -> std::sync::Arc<Mutex<()>> {
    let map_lock = SHARD_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(key.to_string())
        .or_insert_with(|| std::sync::Arc::new(Mutex::new(())))
        .clone()
}

/// Self-contained Unicode NFC canonical composer for common NFD combining pairs
/// (Latin diacritics, Turkish dotted/dotless, Cyrillic, Japanese Kana voiced marks, Hangul Jamo).
fn compose_nfc(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < chars.len() {
        let base = chars[i];
        // Hangul Jamo L + V (+ optional T) -> Hangul Syllable
        let b = base as u32;
        if (0x1100..=0x1112).contains(&b) && i + 1 < chars.len() {
            let v = chars[i + 1] as u32;
            if (0x1161..=0x1175).contains(&v) {
                let l_idx = b - 0x1100;
                let v_idx = v - 0x1161;
                let mut t_idx = 0u32;
                let mut consumed = 2usize;
                if i + 2 < chars.len() {
                    let t = chars[i + 2] as u32;
                    if (0x11A8..=0x11C2).contains(&t) {
                        t_idx = t - 0x11A7;
                        consumed = 3;
                    }
                }
                let code = 0xAC00 + (l_idx * 21 + v_idx) * 28 + t_idx;
                if let Some(ch) = char::from_u32(code) {
                    out.push(ch);
                    i += consumed;
                    continue;
                }
            }
        }
        // Single combining mark canonical composition
        if i + 1 < chars.len() {
            if let Some(composed) = compose_char_pair(base, chars[i + 1]) {
                out.push(composed);
                i += 2;
                continue;
            }
        }
        out.push(base);
        i += 1;
    }
    out
}

fn compose_char_pair(base: char, comb: char) -> Option<char> {
    let composed = match (base, comb) {
        // Combining Grave Accent U+0300
        ('A', '\u{0300}') => 'À', ('E', '\u{0300}') => 'È', ('I', '\u{0300}') => 'Ì',
        ('O', '\u{0300}') => 'Ò', ('U', '\u{0300}') => 'Ù',
        ('a', '\u{0300}') => 'à', ('e', '\u{0300}') => 'è', ('i', '\u{0300}') => 'ì',
        ('o', '\u{0300}') => 'ò', ('u', '\u{0300}') => 'ù',
        // Combining Acute Accent U+0301
        ('A', '\u{0301}') => 'Á', ('E', '\u{0301}') => 'É', ('I', '\u{0301}') => 'Í',
        ('O', '\u{0301}') => 'Ó', ('U', '\u{0301}') => 'Ú', ('Y', '\u{0301}') => 'Ý',
        ('C', '\u{0301}') => 'Ć', ('N', '\u{0301}') => 'Ń', ('S', '\u{0301}') => 'Ś',
        ('Z', '\u{0301}') => 'Ź',
        ('a', '\u{0301}') => 'á', ('e', '\u{0301}') => 'é', ('i', '\u{0301}') => 'í',
        ('o', '\u{0301}') => 'ó', ('u', '\u{0301}') => 'ú', ('y', '\u{0301}') => 'ý',
        ('c', '\u{0301}') => 'ć', ('n', '\u{0301}') => 'ń', ('s', '\u{0301}') => 'ś',
        ('z', '\u{0301}') => 'ź',
        // Combining Circumflex U+0302
        ('A', '\u{0302}') => 'Â', ('E', '\u{0302}') => 'Ê', ('I', '\u{0302}') => 'Î',
        ('O', '\u{0302}') => 'Ô', ('U', '\u{0302}') => 'Û',
        ('a', '\u{0302}') => 'â', ('e', '\u{0302}') => 'ê', ('i', '\u{0302}') => 'î',
        ('o', '\u{0302}') => 'ô', ('u', '\u{0302}') => 'û',
        // Combining Tilde U+0303
        ('A', '\u{0303}') => 'Ã', ('N', '\u{0303}') => 'Ñ', ('O', '\u{0303}') => 'Õ',
        ('a', '\u{0303}') => 'ã', ('n', '\u{0303}') => 'ñ', ('o', '\u{0303}') => 'õ',
        // Combining Breve U+0306 (Turkish Ğ/ğ, Cyrillic Й/й)
        ('G', '\u{0306}') => 'Ğ', ('g', '\u{0306}') => 'ğ',
        ('И', '\u{0306}') => 'Й', ('и', '\u{0306}') => 'й',
        // Combining Dot Above U+0307 (Turkish İ)
        ('I', '\u{0307}') => 'İ', ('Z', '\u{0307}') => 'Ż', ('z', '\u{0307}') => 'ż',
        // Combining Diaeresis U+0308 (German/French/Turkish/Cyrillic)
        ('A', '\u{0308}') => 'Ä', ('E', '\u{0308}') => 'Ë', ('I', '\u{0308}') => 'Ï',
        ('O', '\u{0308}') => 'Ö', ('U', '\u{0308}') => 'Ü', ('Y', '\u{0308}') => 'Ÿ',
        ('a', '\u{0308}') => 'ä', ('e', '\u{0308}') => 'ë', ('i', '\u{0308}') => 'ï',
        ('o', '\u{0308}') => 'ö', ('u', '\u{0308}') => 'ü', ('y', '\u{0308}') => 'ÿ',
        ('Е', '\u{0308}') => 'Ё', ('е', '\u{0308}') => 'ё',
        // Combining Ring Above U+030A
        ('A', '\u{030A}') => 'Å', ('a', '\u{030A}') => 'å',
        // Combining Caron U+030C
        ('C', '\u{030C}') => 'Č', ('c', '\u{030C}') => 'č',
        ('S', '\u{030C}') => 'Š', ('s', '\u{030C}') => 'š',
        ('Z', '\u{030C}') => 'Ž', ('z', '\u{030C}') => 'ž',
        // Combining Cedilla U+0327 (French/Portuguese/Turkish)
        ('C', '\u{0327}') => 'Ç', ('c', '\u{0327}') => 'ç',
        ('S', '\u{0327}') => 'Ş', ('s', '\u{0327}') => 'ş',
        // Japanese Kana Dakuten / Handakuten U+3099 / U+309A
        (c, '\u{3099}')
            if matches!(
                c,
                'か'..='と' | 'は'..='ほ' | 'カ'..='ト' | 'ハ'..='ホ'
            ) =>
        {
            char::from_u32(c as u32 + 1)?
        }
        (c, '\u{309A}')
            if matches!(c, 'は' | 'ひ' | 'ふ' | 'へ' | 'ほ' | 'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ') =>
        {
            char::from_u32(c as u32 + 2)?
        }
        _ => return None,
    };
    Some(composed)
}

/// Unicode-safe canonical key normalization: NFC, standardized curly/backtick apostrophes,
/// standardized dash variants, collapsed whitespace (including NBSP / narrow NBSP), full Unicode
/// lowercasing. Preserves diacritics and meaningful punctuation!
pub fn normalize_unique_lookup_key(raw: &str) -> String {
    let nfc = compose_nfc(raw);
    let mut out = String::with_capacity(nfc.len());
    let mut prev_space = true;
    for ch in nfc.chars() {
        let mapped = match ch {
            '\u{2018}' | '\u{2019}' | '\u{02BC}' | '`' => '\'',
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}' => '-',
            '\u{00A0}' | '\u{202F}' | '\u{FEFF}' => ' ',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lc in mapped.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        }
    }
    out.trim_end().to_string()
}

/// Reviewed base aliases for equivalent artwork ONLY — NEVER used to transfer prices!
pub fn reviewed_base_art_alias(norm_base: &str) -> Option<String> {
    if let Some(rest) = norm_base.strip_prefix("runemastered ") {
        return Some(rest.to_string());
    }
    if let Some(rest) = norm_base.strip_prefix("runeforged ") {
        return Some(rest.to_string());
    }
    match norm_base {
        "threaded shoes" => Some("velour shoes".to_string()),
        "knight armour" => Some("vagabond armour".to_string()),
        other => {
            if other.ends_with(" tablet") && !other.contains("precursor") {
                Some(format!(
                    "{} precursor tablet",
                    other.trim_end_matches(" tablet")
                ))
            } else {
                None
            }
        }
    }
}

/// Validates and normalizes an external icon URL strictly through the `evasset` allowlist.
pub fn validate_unique_icon_url(raw: &str) -> Option<String> {
    let pre = normalize_scout_icon_url(&resolve_icon_url(raw));
    if pre.is_empty() {
        return None;
    }
    normalize_and_validate_asset_url(&pre).ok()
}

/// Explicit reviewed artwork pins for multi-color variants whose upstream Scout art is inconsistent
/// (e.g. Grand Spectrum Ruby incorrectly pointing at Emerald on Scout).
pub fn pinned_variant_icon_urls(norm_name: &str, norm_base: &str) -> Option<&'static [&'static str]> {
    if norm_name == "grand spectrum" {
        return match norm_base {
            "ruby" => Some(&[
                "https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/GrandSpectrum_Ruby.webp",
            ]),
            "sapphire" => Some(&[
                "https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/GrandSpectrum_Sapphire.webp",
            ]),
            "emerald" => Some(&[
                "https://cdn.poe2db.tw/image/Art/2DItems/Jewels/Uniques/GrandSpectrum_Emerald.webp",
            ]),
            _ => None,
        };
    }
    None
}

/// Rejects known inconsistent upstream URLs for a given `(norm_name, norm_base)` identity.
pub fn is_inconsistent_upstream_icon(norm_name: &str, norm_base: &str, url: &str) -> bool {
    if norm_name == "grand spectrum" {
        let low = url.to_ascii_lowercase();
        if norm_base == "ruby" && (low.contains("emerald") || low.contains("sapphire")) {
            return true;
        }
        if norm_base == "sapphire" && (low.contains("emerald") || low.contains("ruby")) {
            return true;
        }
        if norm_base == "emerald" && (low.contains("ruby") || low.contains("sapphire")) {
            return true;
        }
    }
    false
}

fn manifest_index() -> &'static CompiledManifestIndex {
    MANIFEST_INDEX.get_or_init(|| {
        let parsed: UniqueIconManifestFile =
            serde_json::from_str(RAW_UNIQUE_ICON_MANIFEST_JSON)
                .expect("valid embedded data/unique_icon_urls_poe2.json");

        let mut by_exact: HashMap<(String, String, String), Vec<String>> = HashMap::new();
        let mut by_pair: HashMap<(String, String), Vec<String>> = HashMap::new();
        let mut by_name_sets: HashMap<String, HashSet<String>> = HashMap::new();
        let mut by_name_first: HashMap<String, Vec<String>> = HashMap::new();

        for entry in parsed.entries {
            let nk = normalize_unique_lookup_key(&entry.name);
            let bk = normalize_unique_lookup_key(&entry.base_type);
            let dk = entry
                .disc
                .as_deref()
                .map(normalize_unique_lookup_key)
                .unwrap_or_default();
            if nk.is_empty() || bk.is_empty() {
                continue;
            }
            let valid_urls: Vec<String> = entry
                .urls
                .iter()
                .filter_map(|u| validate_unique_icon_url(u))
                .filter(|u| !is_inconsistent_upstream_icon(&nk, &bk, u))
                .collect();
            if valid_urls.is_empty() {
                continue;
            }

            by_exact.insert((nk.clone(), bk.clone(), dk.clone()), valid_urls.clone());
            if dk.is_empty() || !by_pair.contains_key(&(nk.clone(), bk.clone())) {
                by_pair.insert((nk.clone(), bk), valid_urls.clone());
            }
            if let Some(first) = valid_urls.first() {
                by_name_sets
                    .entry(nk.clone())
                    .or_default()
                    .insert(first.clone());
                by_name_first.entry(nk).or_insert(valid_urls);
            }
        }

        let mut by_unambiguous_name = HashMap::new();
        for (nk, url_set) in by_name_sets {
            if url_set.len() == 1 {
                if let Some(urls) = by_name_first.remove(&nk) {
                    by_unambiguous_name.insert(nk, urls);
                }
            }
        }

        CompiledManifestIndex {
            by_exact,
            by_pair,
            by_unambiguous_name,
        }
    })
}

fn push_unique_url(out: &mut Vec<String>, u: &str) {
    if out.len() < UNIQUE_ICON_MAX_URLS_PER_PAIR && !out.iter().any(|x| x == u) {
        out.push(u.to_string());
    }
}

/// Resolves validated remote URLs from the embedded URL-only manifest for a canonical identity.
pub fn lookup_manifest_icon_urls(
    name: &str,
    base_type: &str,
    disc: Option<&str>,
) -> Vec<String> {
    let idx = manifest_index();
    let nk = normalize_unique_lookup_key(name);
    let bk = normalize_unique_lookup_key(base_type);
    let dk = disc.map(normalize_unique_lookup_key).unwrap_or_default();

    let mut out = Vec::new();

    if let Some(pinned) = pinned_variant_icon_urls(&nk, &bk) {
        for &u in pinned {
            if let Some(valid) = validate_unique_icon_url(u) {
                push_unique_url(&mut out, &valid);
            }
        }
    }

    if let Some(urls) = idx.by_exact.get(&(nk.clone(), bk.clone(), dk)) {
        for u in urls {
            push_unique_url(&mut out, u);
        }
    }
    if let Some(urls) = idx.by_pair.get(&(nk.clone(), bk.clone())) {
        for u in urls {
            push_unique_url(&mut out, u);
        }
    }
    if out.is_empty() {
        if let Some(alias) = reviewed_base_art_alias(&bk) {
            if let Some(urls) = idx.by_pair.get(&(nk.clone(), alias)) {
                for u in urls {
                    push_unique_url(&mut out, u);
                }
            }
        }
    }
    if out.is_empty() && pinned_variant_icon_urls(&nk, &bk).is_none() {
        if let Some(urls) = idx.by_unambiguous_name.get(&nk) {
            for u in urls {
                push_unique_url(&mut out, u);
            }
        }
    }

    out
}

pub fn shard_for_trade_category(trade_category: &str) -> &'static str {
    let tc = trade_category.trim().to_ascii_lowercase();
    if tc == "jewel" || tc.starts_with("jewel.") {
        "jewel"
    } else if tc.starts_with("accessory") {
        "accessory"
    } else if tc.starts_with("armour") {
        "armour"
    } else if tc.starts_with("weapon") {
        "weapon"
    } else if tc.starts_with("flask") {
        "flask"
    } else if tc.starts_with("map") {
        "map"
    } else if tc.starts_with("sanctum") {
        "sanctum"
    } else {
        "other"
    }
}

pub fn shard_endpoint_key(realm: &str, locale: ClientLocale, shard: &str) -> String {
    format!("unique-icons:v1:{}:{}:{}", realm, locale.as_str(), shard)
}

fn record_identity_key(name: &str, base_type: &str, disc: Option<&str>) -> String {
    let nk = normalize_unique_lookup_key(name);
    let bk = normalize_unique_lookup_key(base_type);
    let dk = disc.map(normalize_unique_lookup_key).unwrap_or_default();
    format!("{nk}::{bk}::{dk}")
}

/// Loads all persisted icon records for a given `(realm, locale, shard)` from SQLite
/// `trade_static_cache` (zero schema changes — SQLite remains v11).
pub fn load_persisted_shard(
    db: &Database,
    realm: &str,
    locale: ClientLocale,
    shard: &str,
) -> HashMap<String, PersistedUniqueIconRecord> {
    let key = shard_endpoint_key(realm, locale, shard);
    let Ok(Some(row)) = db.get_trade_static_cache(&key) else {
        return HashMap::new();
    };
    serde_json::from_str::<UniqueIconShardPayload>(&row.payload_json)
        .map(|p| p.records)
        .unwrap_or_default()
}

/// Loads all persisted icon records across all shards for `(realm, locale)`.
pub fn load_all_persisted_icons(
    db: &Database,
    realm: &str,
    locale: ClientLocale,
) -> HashMap<String, PersistedUniqueIconRecord> {
    let mut combined = HashMap::new();
    for shard in SHARDS {
        combined.extend(load_persisted_shard(db, realm, locale, shard));
    }
    combined
}

/// Persists a batch of validated `(name, base, disc, url)` observations into the sharded
/// `unique-icons:v1:...` SQLite cache (up to 3 distinct URLs per pair, total 4,096 pair cap,
/// per-shard lock, zero locks held over async awaits).
pub fn persist_unique_icon_observations(
    db: &Database,
    realm: &str,
    locale: ClientLocale,
    observations: &[HarvestedUniqueIcon],
    source: &str,
) {
    if observations.is_empty() {
        return;
    }
    let now = unix_timestamp();
    let mut by_shard: HashMap<&str, Vec<&HarvestedUniqueIcon>> = HashMap::new();
    for obs in observations {
        let shard = if SHARDS.contains(&obs.shard.as_str()) {
            obs.shard.as_str()
        } else {
            "other"
        };
        by_shard.entry(shard).or_default().push(obs);
    }

    let per_shard_cap = UNIQUE_ICON_TOTAL_PAIR_CAP / SHARDS.len();

    for (shard, items) in by_shard {
        let ep_key = shard_endpoint_key(realm, locale, shard);
        let lock = shard_mutex(&ep_key);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let mut payload = db
            .get_trade_static_cache(&ep_key)
            .ok()
            .flatten()
            .and_then(|row| serde_json::from_str::<UniqueIconShardPayload>(&row.payload_json).ok())
            .unwrap_or_default();

        let mut changed = false;
        for obs in items {
            let nk = normalize_unique_lookup_key(&obs.name);
            let bk = normalize_unique_lookup_key(&obs.base_type);
            if nk.is_empty() || bk.is_empty() {
                continue;
            }
            let Some(valid_url) = validate_unique_icon_url(&obs.icon_url) else {
                continue;
            };
            if is_inconsistent_upstream_icon(&nk, &bk, &valid_url) {
                continue;
            }
            let rec_key = record_identity_key(&obs.name, &obs.base_type, obs.disc.as_deref());
            let entry = payload
                .records
                .entry(rec_key)
                .or_insert_with(|| PersistedUniqueIconRecord {
                    name: obs.name.clone(),
                    base_type: obs.base_type.clone(),
                    disc: obs.disc.clone(),
                    urls: Vec::new(),
                    source: source.to_string(),
                    last_success: now,
                    last_used_at: now,
                    retry_after: None,
                });

            if !entry.urls.iter().any(|u| u == &valid_url) {
                if entry.urls.len() >= UNIQUE_ICON_MAX_URLS_PER_PAIR {
                    entry.urls.pop();
                }
                entry.urls.insert(0, valid_url);
                entry.source = source.to_string();
                entry.last_success = now;
                entry.last_used_at = now;
                changed = true;
            } else if now.saturating_sub(entry.last_used_at) >= UNIQUE_ICON_STALE_SECS / 4 {
                entry.last_used_at = now;
                entry.last_success = now;
                changed = true;
            }
        }

        if !changed {
            continue;
        }

        // Enforce bounded LRU pair cap per shard so SQLite never grows unboundedly
        if payload.records.len() > per_shard_cap {
            let mut ranked: Vec<(String, i64)> = payload
                .records
                .iter()
                .map(|(k, v)| (k.clone(), v.last_used_at))
                .collect();
            ranked.sort_by_key(|(_, ts)| *ts);
            let remove_count = payload.records.len().saturating_sub(per_shard_cap);
            for (old_key, _) in ranked.into_iter().take(remove_count) {
                payload.records.remove(&old_key);
            }
        }

        if let Ok(json) = serde_json::to_string(&payload) {
            if let Err(err) = db.upsert_trade_static_cache(&TradeStaticCacheRecord {
                endpoint_key: ep_key,
                league: UNIQUE_ICON_CACHE_VERSION.to_string(),
                fetched_at: now,
                payload_json: json,
            }) {
                warn!("Failed to persist unique icon shard '{shard}': {err}");
            }
        }
    }
}

/// Pure harvester extracting an identified Unique `(name, baseType, iconUrl)` from a raw GGG
/// Trade2 fetch entry BEFORE any price filter runs. Rejects unidentified items, non-Uniques,
/// missing name/base, and non-allowlisted URLs. Extracts ZERO seller data.
pub fn extract_identified_unique_icon_from_trade_entry(
    entry: &Value,
) -> Option<HarvestedUniqueIcon> {
    let item = entry.get("item").unwrap_or(entry);
    let identified = item
        .get("identified")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !identified {
        return None;
    }
    let is_unique = match item
        .get("frameTypeId")
        .and_then(Value::as_str)
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("unique") | Some("foil") => true,
        _ => matches!(item.get("frameType").and_then(Value::as_i64), Some(3 | 9)),
    };
    if !is_unique {
        return None;
    }
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("INCOMPLETE"))?
        .to_string();
    let base_type = item
        .get("baseType")
        .or_else(|| item.get("typeLine"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let raw_icon = item.get("icon").and_then(Value::as_str)?;
    let valid_url = validate_unique_icon_url(raw_icon)?;
    let nk = normalize_unique_lookup_key(&name);
    let bk = normalize_unique_lookup_key(&base_type);
    if is_inconsistent_upstream_icon(&nk, &bk, &valid_url) {
        return None;
    }
    let tc = crate::clipboard::infer_trade_category("", "Unique", &name, &base_type)
        .unwrap_or_default();
    let shard = shard_for_trade_category(&tc).to_string();
    Some(HarvestedUniqueIcon {
        name,
        base_type,
        disc: None,
        shard,
        icon_url: valid_url,
    })
}

/// Converts Scout Unique rows (including unpriced rows!) into validated `HarvestedUniqueIcon`
/// entries suitable for sharded SQLite persistence.
pub fn harvested_icons_from_scout_entries(entries: &[UniquePriceEntry]) -> Vec<HarvestedUniqueIcon> {
    let mut out = Vec::new();
    for u in entries {
        let name = u.name.trim();
        let base = u.base_type.trim();
        if name.is_empty() || base.is_empty() || name.eq_ignore_ascii_case("INCOMPLETE") {
            continue;
        }
        let Some(valid_url) = validate_unique_icon_url(&u.icon_url) else {
            continue;
        };
        let nk = normalize_unique_lookup_key(name);
        let bk = normalize_unique_lookup_key(base);
        if is_inconsistent_upstream_icon(&nk, &bk, &valid_url) {
            continue;
        }
        let shard = if SHARDS.contains(&u.category.as_str()) {
            u.category.clone()
        } else {
            "other".to_string()
        };
        out.push(HarvestedUniqueIcon {
            name: name.to_string(),
            base_type: base.to_string(),
            disc: None,
            shard,
            icon_url: valid_url,
        });
    }
    out
}

/// Ranks up to `UNIQUE_ICON_MAX_URLS_PER_PAIR` distinct allowlist-validated URLs for a candidate
/// identity, enforcing:
/// 1. Proven variant pins (e.g. Grand Spectrum Ruby/Sapphire/Emerald)
/// 2. Persisted sharded SQLite records (`unique-icons:v1:...`)
/// 3. Live / cached Scout exact pair -> reviewed art-only base alias -> unambiguous single-art name
/// 4. Audited URL-only manifest (`data/unique_icon_urls_poe2.json`)
/// 5. Compatible ninja / history exact-pair fallbacks
#[allow(clippy::too_many_arguments)]
pub fn resolve_ordered_unique_icon_urls(
    name: &str,
    base_type: &str,
    disc: Option<&str>,
    persisted: &HashMap<String, PersistedUniqueIconRecord>,
    scout_by_pair: &HashMap<(String, String), String>,
    scout_unambiguous_by_name: &HashMap<String, String>,
    extra_by_pair: &HashMap<(String, String), String>,
    extra_unambiguous_by_name: &HashMap<String, String>,
) -> Vec<String> {
    let nk = normalize_unique_lookup_key(name);
    let bk = normalize_unique_lookup_key(base_type);
    let dk = disc.map(normalize_unique_lookup_key).unwrap_or_default();

    let manifest_urls = lookup_manifest_icon_urls(name, base_type, disc);
    // Reserve the final fallback slot for verified manifest art whenever manifest URLs exist,
    // so 3 stale persisted/Scout URLs can never crowd out verified static artwork.
    let pre_manifest_cap = if !manifest_urls.is_empty() && UNIQUE_ICON_MAX_URLS_PER_PAIR > 1 {
        UNIQUE_ICON_MAX_URLS_PER_PAIR - 1
    } else {
        UNIQUE_ICON_MAX_URLS_PER_PAIR
    };

    let mut out: Vec<String> = Vec::new();
    let mut push_url_capped = |raw: &str, cap: usize| {
        if out.len() >= cap {
            return;
        }
        let Some(valid) = validate_unique_icon_url(raw) else {
            return;
        };
        if is_inconsistent_upstream_icon(&nk, &bk, &valid) {
            return;
        }
        if !out.iter().any(|existing| existing == &valid) {
            out.push(valid);
        }
    };

    // 1. Proven variant overrides ALWAYS take priority (e.g. Grand Spectrum Ruby/Sapphire/Emerald)
    let is_pinned = pinned_variant_icon_urls(&nk, &bk);
    if let Some(pins) = is_pinned {
        for &u in pins {
            push_url_capped(u, UNIQUE_ICON_MAX_URLS_PER_PAIR);
        }
    }

    // 2. Persisted sharded SQLite records (exact disc -> empty disc -> reviewed art base alias)
    let exact_key = format!("{nk}::{bk}::{dk}");
    let pair_key = format!("{nk}::{bk}::");
    if let Some(rec) = persisted.get(&exact_key).or_else(|| persisted.get(&pair_key)) {
        for u in &rec.urls {
            push_url_capped(u, pre_manifest_cap);
        }
    } else if let Some(alias) = reviewed_base_art_alias(&bk) {
        let alias_key = format!("{nk}::{alias}::");
        if let Some(rec) = persisted.get(&alias_key) {
            for u in &rec.urls {
                push_url_capped(u, pre_manifest_cap);
            }
        }
    }

    // 3. Scout (exact pair -> reviewed art base alias -> unambiguous single-art name)
    if let Some(u) = scout_by_pair.get(&(nk.clone(), bk.clone())) {
        push_url_capped(u, pre_manifest_cap);
    } else if let Some(alias) = reviewed_base_art_alias(&bk) {
        if let Some(u) = scout_by_pair.get(&(nk.clone(), alias)) {
            push_url_capped(u, pre_manifest_cap);
        }
    } else if is_pinned.is_none() {
        if let Some(u) = scout_unambiguous_by_name.get(&nk) {
            push_url_capped(u, pre_manifest_cap);
        }
    }

    // 4. Audited URL-only manifest (instant zero-wait first-paint & guaranteed verified fallback slot)
    for u in &manifest_urls {
        push_url_capped(u, UNIQUE_ICON_MAX_URLS_PER_PAIR);
    }

    // 5. Compatible ninja / history fallbacks
    if let Some(u) = extra_by_pair.get(&(nk.clone(), bk.clone())) {
        push_url_capped(u, UNIQUE_ICON_MAX_URLS_PER_PAIR);
    } else if is_pinned.is_none() {
        if let Some(u) = extra_unambiguous_by_name.get(&nk) {
            push_url_capped(u, UNIQUE_ICON_MAX_URLS_PER_PAIR);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_urls_all_pass_evasset_allowlist_and_pin_grand_spectrum_variants() {
        let idx = manifest_index();
        assert!(
            idx.by_pair.len() >= 178,
            "expected at least 178 eligible manifest pairs, got {}",
            idx.by_pair.len()
        );
        // Grand Spectrum 3-color variant pinning
        let ruby = lookup_manifest_icon_urls("Grand Spectrum", "Ruby", None);
        let sap = lookup_manifest_icon_urls("Grand Spectrum", "Sapphire", None);
        let eme = lookup_manifest_icon_urls("Grand Spectrum", "Emerald", None);
        assert!(ruby[0].contains("GrandSpectrum_Ruby"));
        assert!(sap[0].contains("GrandSpectrum_Sapphire"));
        assert!(eme[0].contains("GrandSpectrum_Emerald"));

        // Named §1 fallbacks present
        assert!(!lookup_manifest_icon_urls("Forbidden Gaze", "Chain Tiara", None).is_empty());
        assert!(!lookup_manifest_icon_urls("The Deepest Tower", "Spiritbone Crown", None).is_empty());
        assert!(!lookup_manifest_icon_urls("Palm of the Dreamer", "Shrine Sceptre", None).is_empty());
        assert!(!lookup_manifest_icon_urls("Blessed Bonds", "Linen Wraps", None).is_empty());

        // Reject inconsistent Ruby -> Emerald art from Scout
        assert!(is_inconsistent_upstream_icon(
            "grand spectrum",
            "ruby",
            "https://web.poecdn.com/gen/image/GrandSpectrum_Emerald.png"
        ));
    }

    #[test]
    fn sharded_icon_persistence_survives_restart_and_ignores_unidentified_harvests() {
        let db = Database::open_in_memory().unwrap();
        let identified_unpriced = serde_json::json!({
            "id": "listing_1",
            "listing": {},
            "item": {
                "identified": true,
                "frameType": 3,
                "name": "Headhunter",
                "baseType": "Heavy Belt",
                "icon": "https://web.poecdn.com/gen/image/headhunter.png"
            }
        });
        let unid = serde_json::json!({
            "item": {
                "identified": false,
                "frameType": 3,
                "name": "",
                "baseType": "Heavy Belt",
                "icon": "https://web.poecdn.com/gen/image/unid.png"
            }
        });
        assert!(extract_identified_unique_icon_from_trade_entry(&unid).is_none());
        let harvested = extract_identified_unique_icon_from_trade_entry(&identified_unpriced)
            .expect("harvest identified unpriced unique");
        assert_eq!(harvested.shard, "accessory");

        persist_unique_icon_observations(&db, "poe2", ClientLocale::En, &[harvested], "trade2_listing");
        let loaded = load_all_persisted_icons(&db, "poe2", ClientLocale::En);
        let rec = loaded
            .get("headhunter::heavy belt::")
            .expect("persisted headhunter icon");
        assert_eq!(rec.urls[0], "https://web.poecdn.com/gen/image/headhunter.png");
    }
}
