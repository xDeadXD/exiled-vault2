use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Semaphore};
use tracing::{debug, info, warn};
use url::Url;

use crate::db::{unix_timestamp, Database, StaticTradeIcon};
use crate::error::{AppError, AppResult};
use crate::net::build_http_client;
use crate::net::rate_limiter::GggRateLimiter;

/// Hard maximum size for any cached image asset (5 MB).
pub const MAX_ASSET_BYTES: usize = 5 * 1024 * 1024;

/// Allowed remote image hosts for the `evasset` disk cache proxy.
const ALLOWED_IMAGE_HOSTS: &[&str] = &[
    "cdn.poe2db.tw",
    "web.poecdn.com",
    "poe.ninja",
    "assets.poe.ninja",
];

/// Verified live official PoE 2 3-part item header nameplate textures (prefetched & disk-cached).
pub const POE2_NAMEPLATE_ASSET_URLS: &[&str] = &[
    "https://cdn.poe2db.tw/image/item/popup2/header-double-rare-left.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-double-rare-middle.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-double-rare-right.webp",
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderRareSingleLineLeft.webp",
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderRareSingleLineMiddle.webp",
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderRareSingleLineRight.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-double-unique-left.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-double-unique-middle.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-double-unique-right.webp",
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderUniqueSingleLineLeft.webp",
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderUniqueSingleLineMiddle.webp",
    "https://cdn.poe2db.tw/image/Art/2DArt/UIImages/InGame/ItemsHeaderUniqueSingleLineRight.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-magic-left.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-magic-middle.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-magic-right.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-normal-left.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-normal-middle.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-normal-right.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-currency-left.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-currency-middle.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-currency-right.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-gem-left.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-gem-middle.webp",
    "https://cdn.poe2db.tw/image/item/popup2/header-gem-right.webp",
];

/// Static trade2 icon catalog refresh TTL (24 hours).
const STATIC_ICONS_TTL_SECS: i64 = 24 * 60 * 60;

const ALLOWED_EXTENSIONS: [(&str, &str); 3] = [
    ("webp", "image/webp"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
];

#[derive(Debug, Clone)]
pub struct CachedAssetBytes {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetCacheStats {
    pub file_count: u64,
    pub total_bytes: u64,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrefetchReport {
    pub requested: usize,
    pub succeeded: usize,
    pub failed: usize,
}

#[derive(Debug, Deserialize)]
struct TradeStaticResponse {
    result: Vec<TradeStaticCategory>,
}

#[derive(Debug, Deserialize)]
struct TradeStaticCategory {
    id: String,
    entries: Vec<TradeStaticEntry>,
}

#[derive(Debug, Deserialize)]
struct TradeStaticEntry {
    id: String,
    text: String,
    image: Option<String>,
}

/// Hardened disk-backed PoE 2 image asset cache stored under `app_data_dir/assets_cache/`.
/// Enforces an HTTPS host allowlist, 5 MB download cap, magic-byte & MIME validation,
/// SHA-256 filenames, singleflight per-asset deduplication, and atomic disk writes.
pub struct AssetCacheService {
    cache_dir: PathBuf,
    client: reqwest::Client,
    in_flight: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl AssetCacheService {
    pub fn new(cache_dir: PathBuf) -> AppResult<Self> {
        std::fs::create_dir_all(&cache_dir)?;
        let client = build_http_client(15)?;
        Ok(Self {
            cache_dir,
            client,
            in_flight: Mutex::new(HashMap::new()),
        })
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Reads an allowed image asset from the SHA-256 disk cache or fetches, validates,
    /// and caches it atomically on first miss.
    pub async fn get_or_fetch(&self, raw_url: &str) -> AppResult<CachedAssetBytes> {
        let canonical = normalize_and_validate_asset_url(raw_url)?;
        let hash = sha256_hex(&canonical);

        // Fast path: check disk without acquiring per-key lock
        if let Some(hit) = read_cached_file(&self.cache_dir, &hash).await? {
            return Ok(hit);
        }

        // Singleflight deduplication per SHA-256 key
        let key_lock = {
            let mut map = self.in_flight.lock().await;
            map.entry(hash.clone())
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };

        let _guard = key_lock.lock().await;

        // Re-check disk in case a concurrent caller just populated it
        if let Some(hit) = read_cached_file(&self.cache_dir, &hash).await? {
            return Ok(hit);
        }

        debug!("Fetching PoE 2 asset into local cache: {}", canonical);
        let mut resp = self
            .client
            .get(&canonical)
            .send()
            .await
            .map_err(|e| AppError::Network(format!("Asset fetch failed for {canonical}: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Network(format!(
                "Asset host returned HTTP {} for {}",
                resp.status().as_u16(),
                canonical
            )));
        }

        if let Some(len) = resp.content_length() {
            if len as usize > MAX_ASSET_BYTES {
                return Err(AppError::AssetBlocked(format!(
                    "Asset exceeds 5 MB limit ({len} bytes)"
                )));
            }
        }

        let header_ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        // Stream response with strict 5 MB byte ceiling
        let mut buf = Vec::with_capacity(
            resp.content_length()
                .map(|l| (l as usize).min(MAX_ASSET_BYTES))
                .unwrap_or(16 * 1024),
        );
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::Network(format!("Asset stream read error: {e}")))?
        {
            if buf.len().saturating_add(chunk.len()) > MAX_ASSET_BYTES {
                return Err(AppError::AssetBlocked(
                    "Asset download exceeded 5 MB hard limit".to_string(),
                ));
            }
            buf.extend_from_slice(&chunk);
        }

        let (ext, content_type) = validate_image_payload(&buf, header_ct.as_deref())?;
        write_cached_file_atomic(&self.cache_dir, &hash, ext, &buf).await?;

        Ok(CachedAssetBytes {
            bytes: buf,
            content_type,
            from_cache: false,
        })
    }

    /// Prefetches a batch of curated PoE 2 asset URLs with bounded concurrency.
    pub async fn prefetch_urls(&self, urls: Vec<String>) -> PrefetchReport {
        let requested = urls.len();
        let sem = Arc::new(Semaphore::new(6));
        let mut succeeded = 0usize;
        let mut failed = 0usize;

        let mut handles = Vec::with_capacity(requested);
        for url in urls {
            let permit = sem.clone();
            handles.push(async move {
                let _p = permit.acquire().await.ok()?;
                self.get_or_fetch(&url).await.ok()
            });
        }

        for fut in handles {
            if fut.await.is_some() {
                succeeded += 1;
            } else {
                failed += 1;
            }
        }

        PrefetchReport {
            requested,
            succeeded,
            failed,
        }
    }

    /// Syncs official PoE 2 static icons from `https://www.pathofexile.com/api/trade2/data/static`
    /// through the shared GGG token-bucket rate limiter, persisting results in SQLite (24h TTL).
    pub async fn sync_static_trade_icons(
        &self,
        db: &Database,
        rate_limiter: &GggRateLimiter,
        force: bool,
    ) -> AppResult<Vec<StaticTradeIcon>> {
        let now = unix_timestamp();
        if !force {
            if let Some(last_ts) = db.get_static_trade_icons_last_updated()? {
                if now.saturating_sub(last_ts) < STATIC_ICONS_TTL_SECS {
                    let existing = db.get_static_trade_icons()?;
                    if !existing.is_empty() {
                        return Ok(existing);
                    }
                }
            }
        }

        rate_limiter.acquire().await;
        let resp = self
            .client
            .get("https://www.pathofexile.com/api/trade2/data/static")
            .send()
            .await
            .map_err(|e| AppError::Network(format!("trade2 static request failed: {e}")))?;

        rate_limiter.update_from_headers(resp.headers()).await;

        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(AppError::RateLimited(
                "pathofexile.com rate limited static icon sync".to_string(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AppError::Network(format!(
                "pathofexile.com static API returned HTTP {}",
                resp.status().as_u16()
            )));
        }

        let parsed: TradeStaticResponse = resp
            .json()
            .await
            .map_err(|e| AppError::Network(format!("Invalid trade2 static JSON: {e}")))?;

        let mut icons = Vec::new();
        for cat in parsed.result {
            for entry in cat.entries {
                if let Some(img) = entry.image {
                    if !img.trim().is_empty() {
                        icons.push(StaticTradeIcon {
                            id: entry.id,
                            category: cat.id.clone(),
                            label: entry.text,
                            image_path: img,
                            updated_at: now,
                        });
                    }
                }
            }
        }

        if !icons.is_empty() {
            db.upsert_static_trade_icons(&icons)?;
            info!("Synced {} official PoE 2 static trade icons", icons.len());
        }

        Ok(icons)
    }

    pub fn stats(&self) -> AppResult<AssetCacheStats> {
        let mut file_count = 0u64;
        let mut total_bytes = 0u64;

        if self.cache_dir.exists() {
            for entry in std::fs::read_dir(&self.cache_dir)? {
                let entry = entry?;
                let meta = entry.metadata()?;
                if meta.is_file() {
                    let is_tmp = entry
                        .file_name()
                        .to_str()
                        .map(|n| n.ends_with(".tmp"))
                        .unwrap_or(false);
                    if !is_tmp {
                        file_count += 1;
                        total_bytes += meta.len();
                    }
                }
            }
        }

        Ok(AssetCacheStats {
            file_count,
            total_bytes,
            cache_dir: self.cache_dir.to_string_lossy().to_string(),
        })
    }

    pub fn clear(&self) -> AppResult<()> {
        if self.cache_dir.exists() {
            for entry in std::fs::read_dir(&self.cache_dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_file() {
                    if let Err(err) = std::fs::remove_file(&path) {
                        warn!("Failed to remove cached asset {:?}: {}", path, err);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Validates and canonicalizes an external asset URL against the strict HTTPS host allowlist.
/// Also accepts relative `/gen/image/...` paths from `poe.ninja` / `pathofexile.com` static API.
pub fn normalize_and_validate_asset_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::AssetBlocked("Empty asset URL".to_string()));
    }

    let expanded = if trimmed.starts_with("/gen/image/") {
        format!("https://web.poecdn.com{trimmed}")
    } else {
        trimmed.to_string()
    };

    let parsed = Url::parse(&expanded)
        .map_err(|_| AppError::AssetBlocked(format!("Malformed asset URL: {trimmed}")))?;

    if parsed.scheme() != "https" {
        return Err(AppError::AssetBlocked(format!(
            "Only HTTPS assets are allowed (got '{}')",
            parsed.scheme()
        )));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::AssetBlocked(
            "Credentials are not allowed in asset URLs".to_string(),
        ));
    }

    if parsed.port().is_some() {
        return Err(AppError::AssetBlocked(
            "Non-standard ports are not allowed in asset URLs".to_string(),
        ));
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::AssetBlocked("Asset URL missing host".to_string()))?
        .to_ascii_lowercase();

    if !ALLOWED_IMAGE_HOSTS.contains(&host.as_str()) {
        return Err(AppError::AssetBlocked(format!(
            "Asset host '{host}' is not in the PoE 2 allowlist"
        )));
    }

    if parsed.path().contains("..") {
        return Err(AppError::AssetBlocked(
            "Path traversal sequences are forbidden".to_string(),
        ));
    }

    Ok(parsed.to_string())
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Validates image payload bytes via magic signatures and optional HTTP Content-Type header.
/// Only permits WebP, PNG, and JPEG images.
pub fn validate_image_payload(
    bytes: &[u8],
    header_content_type: Option<&str>,
) -> AppResult<(&'static str, &'static str)> {
    if bytes.len() < 12 {
        return Err(AppError::AssetBlocked(
            "Asset payload too small to be a valid image".to_string(),
        ));
    }
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(AppError::AssetBlocked(
            "Asset payload exceeds 5 MB limit".to_string(),
        ));
    }

    // Verify magic bytes directly so HTML error pages or SVG scripts are never cached
    let detected = if bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        ("webp", "image/webp")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        ("png", "image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ("jpg", "image/jpeg")
    } else {
        return Err(AppError::AssetBlocked(
            "Unsupported or invalid image magic signature (only WebP/PNG/JPEG allowed)".to_string(),
        ));
    };

    if let Some(ct) = header_content_type {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let allowed_mime = matches!(
            mime.as_str(),
            "image/webp" | "image/png" | "image/jpeg" | "image/jpg" | "application/octet-stream"
        );
        if !mime.is_empty() && !allowed_mime {
            return Err(AppError::AssetBlocked(format!(
                "Disallowed asset Content-Type '{mime}'"
            )));
        }
    }

    Ok(detected)
}

async fn read_cached_file(cache_dir: &Path, hash: &str) -> AppResult<Option<CachedAssetBytes>> {
    for (ext, content_type) in ALLOWED_EXTENSIONS {
        let candidate = cache_dir.join(format!("{hash}.{ext}"));
        if tokio::fs::try_exists(&candidate).await.unwrap_or(false) {
            let bytes = tokio::fs::read(&candidate).await?;
            if bytes.len() >= 12
                && bytes.len() <= MAX_ASSET_BYTES
                && validate_image_payload(&bytes, None).is_ok()
            {
                return Ok(Some(CachedAssetBytes {
                    bytes,
                    content_type,
                    from_cache: true,
                }));
            }
            // Auto-evict poisoned / empty / non-image cache entries so the asset refetches cleanly
            warn!(
                "Evicting invalid cached asset file {:?} ({} bytes)",
                candidate,
                bytes.len()
            );
            let _ = tokio::fs::remove_file(&candidate).await;
        }
    }
    Ok(None)
}

async fn write_cached_file_atomic(
    cache_dir: &Path,
    hash: &str,
    ext: &str,
    bytes: &[u8],
) -> AppResult<()> {
    tokio::fs::create_dir_all(cache_dir).await?;
    let final_path = cache_dir.join(format!("{hash}.{ext}"));
    let tmp_path = cache_dir.join(format!("{hash}.{ext}.{}.tmp", std::process::id()));
    tokio::fs::write(&tmp_path, bytes).await?;
    if let Err(err) = tokio::fs::rename(&tmp_path, &final_path).await {
        // On Windows, rename over an existing file can fail if another writer raced; clean up tmp
        let _ = tokio::fs::remove_file(&tmp_path).await;
        if !final_path.exists() {
            return Err(AppError::Io(err));
        }
    }
    Ok(())
}

/// Extracts the `url` query parameter from a custom `evasset` protocol request URI.
pub fn extract_proxy_url_param(uri: &str) -> AppResult<String> {
    // Tauri custom protocols on Windows look like `http://evasset.localhost/proxy?url=...`
    // and on macOS/Linux like `evasset://localhost/proxy?url=...`.
    let parsed = Url::parse(uri)
        .or_else(|_| Url::parse(&format!("http://evasset.localhost{uri}")))
        .map_err(|_| AppError::AssetBlocked("Invalid evasset request URI".to_string()))?;

    for (k, v) in parsed.query_pairs() {
        if k == "url" {
            return Ok(v.into_owned());
        }
    }

    Err(AppError::AssetBlocked(
        "Missing 'url' query parameter on evasset request".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_poe2_hosts_and_blocks_others() {
        assert_eq!(
            normalize_and_validate_asset_url("/gen/image/abc/Orb.png").unwrap(),
            "https://web.poecdn.com/gen/image/abc/Orb.png"
        );
        assert!(normalize_and_validate_asset_url(
            "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/GemlingAscendancy.webp"
        )
        .is_ok());
        assert!(normalize_and_validate_asset_url("https://poe.ninja/images/logo.png").is_ok());
        assert_eq!(
            normalize_and_validate_asset_url(
                "https://assets.poe.ninja/poe2/items/stackablecurrency/currencymodvalues.webp"
            )
            .unwrap(),
            "https://assets.poe.ninja/poe2/items/stackablecurrency/currencymodvalues.webp"
        );

        // Blocked cases
        assert!(normalize_and_validate_asset_url("http://cdn.poe2db.tw/image/a.webp").is_err());
        assert!(normalize_and_validate_asset_url("https://evil.example.com/a.png").is_err());
        assert!(normalize_and_validate_asset_url("file:///C:/Windows/win.ini").is_err());
        assert!(normalize_and_validate_asset_url("https://127.0.0.1/secret.png").is_err());
        assert!(normalize_and_validate_asset_url("https://cdn.poe2db.tw:8443/a.png").is_err());
        assert!(normalize_and_validate_asset_url("https://user:pass@cdn.poe2db.tw/a.png").is_err());
    }

    #[test]
    fn validates_magic_bytes_and_rejects_html_or_svg() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 1];
        assert_eq!(
            validate_image_payload(&png, Some("image/png; charset=binary")).unwrap(),
            ("png", "image/png")
        );

        let webp = b"RIFF\x24\x00\x00\x00WEBPextra";
        assert_eq!(
            validate_image_payload(webp, Some("image/webp")).unwrap(),
            ("webp", "image/webp")
        );

        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            validate_image_payload(&jpg, Some("image/jpeg")).unwrap(),
            ("jpg", "image/jpeg")
        );

        assert!(validate_image_payload(b"<html><body>404</body></html>", Some("text/html")).is_err());
        assert!(validate_image_payload(b"<svg xmlns='http://w3.org'></svg>", Some("image/svg+xml")).is_err());
        assert!(validate_image_payload(&png, Some("text/html")).is_err());
    }

    #[test]
    fn extracts_evasset_query_param() {
        let u = extract_proxy_url_param(
            "http://evasset.localhost/proxy?url=https%3A%2F%2Fcdn.poe2db.tw%2Fimage%2Ftest.webp",
        )
        .expect("extract url");
        assert_eq!(u, "https://cdn.poe2db.tw/image/test.webp");
    }

    #[tokio::test]
    async fn disk_cache_write_read_stats_and_clear_roundtrip() {
        let temp_dir = std::env::temp_dir().join(format!(
            "exile_vault_asset_test_{}_{}",
            std::process::id(),
            unix_timestamp()
        ));
        let svc = AssetCacheService::new(temp_dir.clone()).expect("init cache service");

        let url = "https://cdn.poe2db.tw/image/unit_test_sample.webp";
        let hash = sha256_hex(url);
        let payload = b"RIFF\x24\x00\x00\x00WEBPunit_test_bytes";

        write_cached_file_atomic(svc.cache_dir(), &hash, "webp", payload)
            .await
            .expect("write cached file");

        let hit = svc.get_or_fetch(url).await.expect("cache hit without network");
        assert!(hit.from_cache);
        assert_eq!(hit.content_type, "image/webp");
        assert_eq!(hit.bytes, payload);

        let stats = svc.stats().expect("cache stats");
        assert_eq!(stats.file_count, 1);
        assert_eq!(stats.total_bytes as usize, payload.len());

        svc.clear().expect("clear cache");
        let after = svc.stats().expect("stats after clear");
        assert_eq!(after.file_count, 0);

        // Verify poisoned non-image cache files are automatically evicted on read
        let bad_url = "https://assets.poe.ninja/poe2/items/poisoned.webp";
        let bad_hash = sha256_hex(bad_url);
        let bad_path = svc.cache_dir().join(format!("{bad_hash}.webp"));
        std::fs::write(&bad_path, b"<html>404 Not Found</html>").expect("write poisoned file");
        assert!(bad_path.exists());
        let miss = read_cached_file(svc.cache_dir(), &bad_hash)
            .await
            .expect("evict poisoned");
        assert!(miss.is_none());
        assert!(!bad_path.exists(), "poisoned cache entry must be auto-evicted");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
