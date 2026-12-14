use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, USER_AGENT as HDR_USER_AGENT};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tracing::{info, warn};
use url::Url;

use crate::error::{AppError, AppResult};
use crate::net::{build_http_client, USER_AGENT};

pub const GITHUB_REPO_SLUG: &str = "xDeadXD/exiled-vault2";
const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/xDeadXD/exiled-vault2/releases/latest";
const MAX_INSTALLER_BYTES: usize = 150 * 1024 * 1024; // 150 MB safety cap
const MAX_SHA256_FILE_BYTES: usize = 64 * 1024; // 64 KB cap for optional .sha256 sidecar

const ALLOWED_REDIRECT_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Debug, Clone)]
struct VerifiedPendingUpdate {
    result: UpdateCheckResult,
    checksum_url: Option<String>,
}

/// Rust-owned state holding the last verified GitHub release check so IPC cannot supply
/// arbitrary installer URLs to download and execute.
#[derive(Default)]
pub struct UpdaterService {
    last_verified: Mutex<Option<VerifiedPendingUpdate>>,
}

impl UpdaterService {
    pub fn store_verified(&self, result: UpdateCheckResult, checksum_url: Option<String>) {
        if let Ok(mut guard) = self.last_verified.lock() {
            *guard = Some(VerifiedPendingUpdate {
                result,
                checksum_url,
            });
        }
    }

    fn get_verified(&self) -> Option<VerifiedPendingUpdate> {
        self.last_verified.lock().ok().and_then(|g| g.clone())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_notes: String,
    pub release_url: String,
    pub published_at: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub installer_size_bytes: Option<u64>,
    pub portable_url: Option<String>,
    pub portable_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDownloadProgress {
    pub stage: String, // "downloading" | "launching" | "done"
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseApi {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAssetApi>,
}

#[derive(Debug, Deserialize)]
struct GitHubAssetApi {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parses a semantic version like `v1.0.2` or `1.0.2-beta.1` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Validates an initial installer or checksum download URL from our GitHub release:
/// MUST be HTTPS on `github.com` under `/xDeadXD/exiled-vault2/releases/download/`
/// with no userinfo credentials and no custom ports.
pub fn validate_initial_installer_url(raw_url: &str) -> AppResult<Url> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|e| AppError::InvalidInput(format!("Invalid update URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput(
            "Update downloads must use HTTPS.".to_string(),
        ));
    }
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput(
            "Update URLs must not include credentials or custom ports.".to_string(),
        ));
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host != "github.com" {
        return Err(AppError::InvalidInput(format!(
            "Initial update URL must originate from github.com (got '{host}')."
        )));
    }
    let path_low = parsed.path().to_ascii_lowercase();
    if !path_low.starts_with("/xdeadxd/exiled-vault2/releases/download/") {
        return Err(AppError::InvalidInput(
            "Update installer URL must belong to xDeadXD/exiled-vault2/releases/download/."
                .to_string(),
        ));
    }
    Ok(parsed)
}

/// Validates a redirect hop URL during installer download (official GitHub release CDN hosts only).
pub fn validate_redirect_download_url(raw_url: &str) -> AppResult<Url> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|e| AppError::InvalidInput(format!("Invalid update redirect URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput(
            "Update redirect must use HTTPS.".to_string(),
        ));
    }
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput(
            "Update redirect must not include credentials or custom ports.".to_string(),
        ));
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if !ALLOWED_REDIRECT_DOWNLOAD_HOSTS.contains(&host.as_str()) {
        return Err(AppError::InvalidInput(format!(
            "Blocked untrusted update redirect host '{host}'."
        )));
    }
    if host == "github.com" {
        let path_low = parsed.path().to_ascii_lowercase();
        if !path_low.starts_with("/xdeadxd/exiled-vault2/") {
            return Err(AppError::InvalidInput(
                "Update redirect on github.com must belong to xDeadXD/exiled-vault2.".to_string(),
            ));
        }
    }
    Ok(parsed)
}

/// Validates a GitHub release page or portable zip URL opened in the user's browser.
pub fn validate_github_release_page_url(raw_url: &str) -> AppResult<Url> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|e| AppError::InvalidInput(format!("Invalid release URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput(
            "Release links must use HTTPS.".to_string(),
        ));
    }
    if parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput(
            "Release links must not include credentials or custom ports.".to_string(),
        ));
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host != "github.com" {
        return Err(AppError::InvalidInput(format!(
            "Blocked untrusted release host '{host}'."
        )));
    }
    let path_low = parsed.path().to_ascii_lowercase();
    if !path_low.starts_with("/xdeadxd/exiled-vault2/") {
        return Err(AppError::InvalidInput(
            "Release URL must belong to xDeadXD/exiled-vault2.".to_string(),
        ));
    }
    Ok(parsed)
}

fn build_updater_download_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
    let mut default_headers = HeaderMap::new();
    default_headers.insert(HDR_USER_AGENT, HeaderValue::from_static(USER_AGENT));
    default_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));

    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Too many update download redirects");
        }
        match validate_redirect_download_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(err) => attempt.error(err.to_string()),
        }
    });

    reqwest::Client::builder()
        .default_headers(default_headers)
        .redirect(redirect_policy)
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| AppError::Network(format!("Failed to initialize updater HTTP client: {e}")))
}

/// Parses an expected 64-char hex SHA-256 digest from a `.sha256` or `SHA256SUMS` file.
pub fn parse_sha256_for_asset(text: &str, asset_name: &str) -> Option<String> {
    let asset_lower = asset_name.trim().to_ascii_lowercase();
    let mut single_hash_candidate: Option<String> = None;
    let mut non_empty_lines = 0usize;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        non_empty_lines += 1;
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let rest = parts.collect::<Vec<_>>().join(" ");
        let file_part = rest.trim_start_matches('*').trim();
        if !file_part.is_empty() {
            let base = file_part
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(file_part)
                .to_ascii_lowercase();
            if base == asset_lower {
                return Some(hash.to_ascii_lowercase());
            }
        } else if non_empty_lines == 1 {
            single_hash_candidate = Some(hash.to_ascii_lowercase());
        }
    }

    if non_empty_lines == 1 {
        single_hash_candidate
    } else {
        None
    }
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

pub fn sanitize_installer_filename(raw_name: &str) -> AppResult<String> {
    let base = raw_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
        .collect();
    let lower = clean.to_ascii_lowercase();
    if clean.is_empty() || !(lower.ends_with(".exe") || lower.ends_with(".msi")) {
        return Err(AppError::InvalidInput(
            "Installer file must be a valid .exe or .msi package.".to_string(),
        ));
    }
    Ok(clean)
}

pub async fn check_for_updates(updater: Option<&UpdaterService>) -> AppResult<UpdateCheckResult> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let client = build_http_client(12)?;

    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Update check failed: {e}")))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        let res = UpdateCheckResult {
            current_version: current_version.clone(),
            latest_version: current_version,
            update_available: false,
            release_name: "No published releases yet".to_string(),
            release_notes: String::new(),
            release_url: format!("https://github.com/{GITHUB_REPO_SLUG}/releases"),
            published_at: String::new(),
            installer_url: None,
            installer_name: None,
            installer_size_bytes: None,
            portable_url: None,
            portable_name: None,
        };
        if let Some(svc) = updater {
            svc.store_verified(res.clone(), None);
        }
        return Ok(res);
    }

    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "GitHub release check returned HTTP {}",
            resp.status().as_u16()
        )));
    }

    let rel: GitHubReleaseApi = resp
        .json()
        .await
        .map_err(|e| AppError::Network(format!("Invalid GitHub release JSON: {e}")))?;

    let latest_version = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer_version(&current_version, &latest_version);

    // Prefer NSIS -setup.exe installer, fall back to .msi
    let chosen_installer = rel
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
        });

    let chosen_portable = rel.assets.iter().find(|a| {
        let low = a.name.to_ascii_lowercase();
        low.contains("portable") && low.ends_with(".zip")
    });

    // Optional SHA-256 sidecar asset (`<installer>.sha256` or `SHA256SUMS*`) when published
    let checksum_url = chosen_installer.and_then(|inst| {
        let inst_sha_name = format!("{}.sha256", inst.name.to_ascii_lowercase());
        rel.assets
            .iter()
            .find(|a| {
                let low = a.name.to_ascii_lowercase();
                low == inst_sha_name
                    || low == "sha256sums"
                    || low == "sha256sums.txt"
                    || low.ends_with(".sha256")
            })
            .and_then(|a| {
                validate_initial_installer_url(&a.browser_download_url)
                    .ok()
                    .map(|u| u.to_string())
            })
    });

    let validated_installer_url = chosen_installer.and_then(|a| {
        validate_initial_installer_url(&a.browser_download_url)
            .ok()
            .map(|u| u.to_string())
    });
    let validated_portable_url = chosen_portable.and_then(|a| {
        validate_github_release_page_url(&a.browser_download_url)
            .ok()
            .map(|u| u.to_string())
    });
    let validated_release_url = validate_github_release_page_url(&rel.html_url)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| format!("https://github.com/{GITHUB_REPO_SLUG}/releases"));

    let res = UpdateCheckResult {
        current_version,
        latest_version,
        update_available,
        release_name: rel.name.unwrap_or_else(|| rel.tag_name.clone()),
        release_notes: rel.body.unwrap_or_default(),
        release_url: validated_release_url,
        published_at: rel.published_at.unwrap_or_default(),
        installer_url: validated_installer_url,
        installer_name: chosen_installer.map(|a| a.name.clone()),
        installer_size_bytes: chosen_installer.map(|a| a.size),
        portable_url: validated_portable_url,
        portable_name: chosen_portable.map(|a| a.name.clone()),
    };

    if let Some(svc) = updater {
        svc.store_verified(res.clone(), checksum_url);
    }

    Ok(res)
}

/// Downloads and launches the installer strictly from the Rust-verified `UpdaterService`
/// check cache (ignoring any arbitrary URL strings from WebView IPC).
pub async fn download_and_launch_verified_update(
    app: &AppHandle,
    updater: &UpdaterService,
) -> AppResult<()> {
    let verified = match updater.get_verified() {
        Some(v) => v,
        None => {
            let _ = check_for_updates(Some(updater)).await?;
            updater.get_verified().ok_or_else(|| {
                AppError::InvalidInput("No verified update release is available.".to_string())
            })?
        }
    };

    if !verified.result.update_available {
        return Err(AppError::InvalidInput(
            "ExileVault II is already up to date.".to_string(),
        ));
    }

    let installer_url = verified.result.installer_url.as_deref().ok_or_else(|| {
        AppError::InvalidInput("Latest GitHub release has no installer asset.".to_string())
    })?;
    let installer_name = verified.result.installer_name.as_deref().ok_or_else(|| {
        AppError::InvalidInput("Latest GitHub release installer filename missing.".to_string())
    })?;

    let validated_url = validate_initial_installer_url(installer_url)?;
    let safe_name = sanitize_installer_filename(installer_name)?;

    let client = build_updater_download_client(300)?;
    let mut resp = client
        .get(validated_url.as_str())
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Installer download failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::Network(format!(
            "Installer download returned HTTP {}",
            resp.status().as_u16()
        )));
    }

    // Re-verify final redirected URL stays on GitHub official release hosts
    let _ = validate_redirect_download_url(resp.url().as_str())?;

    let total_bytes = resp.content_length();
    if let Some(len) = total_bytes {
        if len as usize > MAX_INSTALLER_BYTES {
            return Err(AppError::InvalidInput(
                "Installer exceeds 150 MB safety cap.".to_string(),
            ));
        }
    }

    let update_dir: PathBuf = std::env::temp_dir().join("ExileVaultII_Update");
    tokio::fs::create_dir_all(&update_dir).await?;
    let target_path = update_dir.join(&safe_name);

    let mut out_bytes = Vec::with_capacity(
        total_bytes
            .map(|l| (l as usize).min(MAX_INSTALLER_BYTES))
            .unwrap_or(1024 * 1024),
    );
    let mut last_emitted_pct: Option<u8> = None;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| AppError::Network(format!("Download interrupted: {e}")))?
    {
        if out_bytes.len().saturating_add(chunk.len()) > MAX_INSTALLER_BYTES {
            return Err(AppError::InvalidInput(
                "Installer download exceeded 150 MB safety cap.".to_string(),
            ));
        }
        out_bytes.extend_from_slice(&chunk);
        let downloaded = out_bytes.len() as u64;
        let pct = total_bytes
            .filter(|t| *t > 0)
            .map(|t| ((downloaded.saturating_mul(100)) / t).min(100) as u8);
        if pct != last_emitted_pct || pct.is_none() {
            last_emitted_pct = pct;
            let _ = app.emit(
                "update-download-progress",
                UpdateDownloadProgress {
                    stage: "downloading".to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes,
                    percent: pct,
                },
            );
        }
    }

    // Optional SHA-256 verification when the release publishes a .sha256 / SHA256SUMS asset
    // (never blocks current unsigned community builds that omit checksum sidecars).
    if let Some(ref sha_url) = verified.checksum_url {
        if let Ok(sha_validated) = validate_initial_installer_url(sha_url) {
            if let Ok(sha_resp) = client.get(sha_validated.as_str()).send().await {
                if sha_resp.status().is_success() {
                    if let Ok(sha_bytes) = sha_resp.bytes().await {
                        if sha_bytes.len() <= MAX_SHA256_FILE_BYTES {
                            let sha_text = String::from_utf8_lossy(&sha_bytes);
                            if let Some(expected_hex) =
                                parse_sha256_for_asset(&sha_text, &safe_name)
                            {
                                let actual_hex = sha256_bytes_hex(&out_bytes);
                                if actual_hex != expected_hex {
                                    warn!(
                                        "Updater SHA-256 mismatch for {}: expected {}, got {}",
                                        safe_name, expected_hex, actual_hex
                                    );
                                    return Err(AppError::InvalidInput(
                                        "Downloaded installer failed SHA-256 integrity verification."
                                            .to_string(),
                                    ));
                                }
                                info!("Verified SHA-256 checksum for {}", safe_name);
                            }
                        }
                    }
                }
            }
        }
    }

    tokio::fs::write(&target_path, &out_bytes).await?;
    info!("Downloaded ExileVault II update to {:?}", target_path);

    let _ = app.emit(
        "update-download-progress",
        UpdateDownloadProgress {
            stage: "launching".to_string(),
            downloaded_bytes: out_bytes.len() as u64,
            total_bytes,
            percent: Some(100),
        },
    );

    #[cfg(windows)]
    {
        let lower = safe_name.to_ascii_lowercase();
        if lower.ends_with(".msi") {
            let sys_root =
                std::env::var_os("SystemRoot").unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows"));
            let msiexec_path = PathBuf::from(sys_root).join("System32").join("msiexec.exe");
            std::process::Command::new(msiexec_path)
                .arg("/i")
                .arg(&target_path)
                .spawn()
                .map_err(|e| AppError::Io(std::io::Error::other(format!("Failed to launch MSI: {e}"))))?;
        } else {
            std::process::Command::new(&target_path)
                .spawn()
                .map_err(|e| AppError::Io(std::io::Error::other(format!("Failed to launch installer: {e}"))))?;
        }
    }

    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    crate::quit_app_cleanly(app);
    Ok(())
}

pub fn open_github_release_url(url: &str) -> AppResult<()> {
    let parsed = validate_github_release_page_url(url)?;
    #[cfg(windows)]
    {
        crate::win32::open_url_with_shell(parsed.as_str()).map_err(|e| {
            AppError::Io(std::io::Error::other(format!(
                "Failed to open browser: {e}"
            )))
        })?;
    }
    #[cfg(not(windows))]
    {
        let _ = parsed;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_cleanly() {
        assert!(is_newer_version("1.0.1", "v1.0.2"));
        assert!(is_newer_version("1.0.9", "1.1.0"));
        assert!(is_newer_version("1.9.9", "2.0.0"));
        assert!(!is_newer_version("1.0.2", "v1.0.2"));
        assert!(!is_newer_version("1.0.2", "1.0.1"));
    }

    #[test]
    fn enforces_github_url_allowlist_and_installer_filename() {
        // Initial installer URLs MUST start with https://github.com/xDeadXD/exiled-vault2/releases/download/
        assert!(validate_initial_installer_url(
            "https://github.com/xDeadXD/exiled-vault2/releases/download/v1.1.2/ExileVault.exe"
        )
        .is_ok());
        // Direct arbitrary CDN URLs must be rejected as initial URLs (blocks arbitrary repo IPC injection)
        assert!(validate_initial_installer_url(
            "https://objects.githubusercontent.com/github-production-release-asset/12345"
        )
        .is_err());
        assert!(validate_initial_installer_url(
            "https://release-assets.githubusercontent.com/attacker/payload.exe"
        )
        .is_err());
        assert!(validate_initial_installer_url(
            "https://codeload.github.com/attacker/repo/zip/main"
        )
        .is_err());
        assert!(validate_initial_installer_url(
            "http://github.com/xDeadXD/exiled-vault2/releases/download/v1.1.2/a.exe"
        )
        .is_err());
        assert!(validate_initial_installer_url(
            "https://user:pass@github.com/xDeadXD/exiled-vault2/releases/download/v1.1.2/a.exe"
        )
        .is_err());
        assert!(validate_initial_installer_url(
            "https://github.com:8443/xDeadXD/exiled-vault2/releases/download/v1.1.2/a.exe"
        )
        .is_err());
        assert!(validate_initial_installer_url(
            "https://github.com/other/repo/releases/download/v1.0.0/a.exe"
        )
        .is_err());

        // Redirect hops may land on official GitHub release CDN hosts, never arbitrary domains or HTTP
        assert!(validate_redirect_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/12345"
        )
        .is_ok());
        assert!(validate_redirect_download_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/999"
        )
        .is_ok());
        assert!(validate_redirect_download_url("https://evil.example.com/setup.exe").is_err());
        assert!(validate_redirect_download_url("http://objects.githubusercontent.com/a").is_err());
        assert!(validate_redirect_download_url("https://github.com/other/repo/a.exe").is_err());

        // Release page / portable links strictly stay on xDeadXD/exiled-vault2
        assert!(validate_github_release_page_url(
            "https://github.com/xDeadXD/exiled-vault2/releases/tag/v1.1.2"
        )
        .is_ok());
        assert!(validate_github_release_page_url(
            "https://objects.githubusercontent.com/arbitrary"
        )
        .is_err());

        // Optional SHA-256 sidecar parser handles both multi-file SHA256SUMS and single-hash files
        let sample_hash = "a".repeat(64);
        let sums = format!("{sample_hash}  ExileVault II_1.1.2_x64-setup.exe\n");
        assert_eq!(
            parse_sha256_for_asset(&sums, "ExileVault II_1.1.2_x64-setup.exe"),
            Some(sample_hash.clone())
        );
        assert_eq!(
            parse_sha256_for_asset(&sample_hash, "ExileVault II_1.1.2_x64-setup.exe"),
            Some(sample_hash)
        );
        assert_eq!(
            parse_sha256_for_asset("not-a-hash  ExileVault.exe", "ExileVault.exe"),
            None
        );

        assert_eq!(
            sanitize_installer_filename("ExileVault II_1.1.2_x64-setup.exe").unwrap(),
            "ExileVault II_1.1.2_x64-setup.exe"
        );
        assert!(sanitize_installer_filename("malware.bat").is_err());
        assert!(sanitize_installer_filename("../../bad.ps1").is_err());
    }
}
