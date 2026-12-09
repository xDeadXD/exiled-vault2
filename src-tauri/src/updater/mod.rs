use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tracing::info;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::net::build_http_client;

pub const GITHUB_REPO_SLUG: &str = "xDeadXD/exiled-vault2";
const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/xDeadXD/exiled-vault2/releases/latest";
const MAX_INSTALLER_BYTES: usize = 150 * 1024 * 1024; // 150 MB safety cap

const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "codeload.github.com",
];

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

pub fn validate_github_download_url(raw_url: &str) -> AppResult<Url> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|e| AppError::InvalidInput(format!("Invalid update URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput(
            "Update downloads must use HTTPS.".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ALLOWED_DOWNLOAD_HOSTS.contains(&host.as_str()) {
        return Err(AppError::InvalidInput(format!(
            "Blocked untrusted update host '{host}'."
        )));
    }
    if host == "github.com" {
        let path_low = parsed.path().to_ascii_lowercase();
        if !path_low.starts_with("/xdeadxd/exiled-vault2/") {
            return Err(AppError::InvalidInput(
                "Update URL must belong to xDeadXD/exiled-vault2.".to_string(),
            ));
        }
    }
    Ok(parsed)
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

pub async fn check_for_updates() -> AppResult<UpdateCheckResult> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let client = build_http_client(12)?;

    let resp = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| AppError::Network(format!("Update check failed: {e}")))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(UpdateCheckResult {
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
        });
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

    Ok(UpdateCheckResult {
        current_version,
        latest_version,
        update_available,
        release_name: rel.name.unwrap_or_else(|| rel.tag_name.clone()),
        release_notes: rel.body.unwrap_or_default(),
        release_url: rel.html_url,
        published_at: rel.published_at.unwrap_or_default(),
        installer_url: chosen_installer.map(|a| a.browser_download_url.clone()),
        installer_name: chosen_installer.map(|a| a.name.clone()),
        installer_size_bytes: chosen_installer.map(|a| a.size),
        portable_url: chosen_portable.map(|a| a.browser_download_url.clone()),
        portable_name: chosen_portable.map(|a| a.name.clone()),
    })
}

pub async fn download_and_launch_installer(
    app: &AppHandle,
    installer_url: &str,
    installer_name: &str,
) -> AppResult<()> {
    let validated_url = validate_github_download_url(installer_url)?;
    let safe_name = sanitize_installer_filename(installer_name)?;

    let client = build_http_client(300)?;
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

    // Re-verify final redirected URL stays on GitHub CDN
    let _ = validate_github_download_url(resp.url().as_str())?;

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
            std::process::Command::new("msiexec")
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
    let parsed = validate_github_download_url(url)?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(parsed.as_str())
            .spawn()
            .map_err(|e| AppError::Io(std::io::Error::other(format!("Failed to open browser: {e}"))))?;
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
        assert!(validate_github_download_url(
            "https://github.com/xDeadXD/exiled-vault2/releases/download/v1.0.2/ExileVault.exe"
        )
        .is_ok());
        assert!(validate_github_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/12345"
        )
        .is_ok());
        assert!(validate_github_download_url("http://github.com/xDeadXD/exiled-vault2/a.exe").is_err());
        assert!(validate_github_download_url("https://github.com/other/repo/a.exe").is_err());
        assert!(validate_github_download_url("https://evil.example.com/setup.exe").is_err());

        assert_eq!(
            sanitize_installer_filename("ExileVault II_1.0.2_x64-setup.exe").unwrap(),
            "ExileVault II_1.0.2_x64-setup.exe"
        );
        assert!(sanitize_installer_filename("malware.bat").is_err());
        assert!(sanitize_installer_filename("../../bad.ps1").is_err());
    }
}
