use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use mivio_core::update::{
    is_newer_version, is_trusted_release_url, parse_sha256_for_asset, UpdateReleaseInfo,
    CHECKSUMS_ASSET, WINDOWS_INSTALLER_ASSET,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/minetan1229/mivio/releases/latest";
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

fn build_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(timeout_secs))
        .timeout_write(Duration::from_secs(6))
        .user_agent(&format!("mivio/{}", env!("CARGO_PKG_VERSION")))
        .build()
}

pub fn check_latest_release(current_version: &str) -> Option<UpdateReleaseInfo> {
    let agent = build_agent(8);
    let resp = agent
        .get(LATEST_RELEASE_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .ok()?;
    let body = resp.into_string().ok()?;
    let release: GithubRelease = serde_json::from_str(&body).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    if !is_newer_version(current_version, &release.tag_name) {
        return None;
    }
    let installer = release
        .assets
        .iter()
        .find(|a| a.name == WINDOWS_INSTALLER_ASSET)?;
    let checksums = release.assets.iter().find(|a| a.name == CHECKSUMS_ASSET)?;
    if !is_trusted_release_url(&installer.browser_download_url)
        || !is_trusted_release_url(&checksums.browser_download_url)
        || !is_trusted_release_url(&release.html_url)
    {
        return None;
    }
    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    Some(UpdateReleaseInfo {
        tag: release.tag_name,
        version,
        installer_url: installer.browser_download_url.clone(),
        checksums_url: checksums.browser_download_url.clone(),
        release_url: release.html_url,
    })
}

pub fn download_verify_and_launch(info: &UpdateReleaseInfo) -> Result<PathBuf, String> {
    if !is_trusted_release_url(&info.installer_url) || !is_trusted_release_url(&info.checksums_url)
    {
        return Err("Untrusted download URL rejected".to_string());
    }

    let agent = build_agent(60);
    let sums_body = agent
        .get(&info.checksums_url)
        .call()
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {e}"))?
        .into_string()
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {e}"))?;

    let expected_sha = parse_sha256_for_asset(&sums_body, WINDOWS_INSTALLER_ASSET)
        .ok_or_else(|| "Installer SHA-256 entry missing in SHA256SUMS.txt".to_string())?;

    let safe_tag: String = info
        .tag
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    let out_path = std::env::temp_dir().join(format!("mivio-update-{safe_tag}-setup.exe"));

    let resp = agent
        .get(&info.installer_url)
        .call()
        .map_err(|e| format!("Failed to download installer: {e}"))?;

    let mut reader = resp.into_reader();
    let mut file =
        File::create(&out_path).map_err(|e| format!("Failed to create temp installer: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    let mut total_written = 0u64;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Download read error: {e}"))?;
        if n == 0 {
            break;
        }
        total_written = total_written.saturating_add(n as u64);
        if total_written > MAX_INSTALLER_BYTES {
            let _ = std::fs::remove_file(&out_path);
            return Err("Installer exceeds maximum allowed size".to_string());
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| format!("Failed writing installer: {e}"))?;
    }
    file.flush()
        .map_err(|e| format!("Failed flushing installer: {e}"))?;
    drop(file);

    let actual_sha = format!("{:x}", hasher.finalize());
    if actual_sha != expected_sha {
        let _ = std::fs::remove_file(&out_path);
        return Err("SHA-256 verification failed; downloaded file deleted".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        crate::adapters::release_instance_mutex();
        std::process::Command::new(&out_path)
            .spawn()
            .map_err(|e| format!("Failed to launch installer: {e}"))?;
    }

    Ok(out_path)
}

pub fn cleanup_stale_installers() {
    let dir = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with("mivio-update-") && name_str.ends_with("-setup.exe") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
