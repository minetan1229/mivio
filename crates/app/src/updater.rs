use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mivio_core::update::{
    is_newer_version, is_trusted_release_url, parse_sha256_for_asset, UpdateCheckStatus,
    UpdateReleaseInfo, CHECKSUMS_ASSET, WINDOWS_INSTALLER_ASSET,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::debug_log;

pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/minetan1229/mivio/releases/latest";
pub const TLS_BACKEND_LABEL: &str = "native-tls";
const MAX_INSTALLER_BYTES: u64 = 256 * 1024 * 1024;
pub const SILENT_UPDATE_ARGS: &[&str] = &[
    "/VERYSILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/SP-",
    "/CLOSEAPPLICATIONS",
];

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

fn build_agent(timeout_secs: u64) -> Result<ureq::Agent, String> {
    let tls = native_tls::TlsConnector::new()
        .map_err(|e| format!("Failed to initialize native-tls connector: {e}"))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(timeout_secs))
        .timeout_write(Duration::from_secs(6))
        .user_agent(&format!("mivio/{}", env!("CARGO_PKG_VERSION")))
        .build())
}

pub fn check_latest_release(current_version: &str) -> Option<UpdateReleaseInfo> {
    check_latest_release_detailed(current_version).available
}

pub fn check_latest_release_detailed(current_version: &str) -> UpdateCheckStatus {
    let started = Instant::now();
    debug_log::log_line(
        "updater",
        &format!(
            "checking latest release current=v{current_version} tls={TLS_BACKEND_LABEL} url={LATEST_RELEASE_API}"
        ),
    );
    let mut status = UpdateCheckStatus {
        current_version: current_version.to_string(),
        api_url: LATEST_RELEASE_API.to_string(),
        tls_backend: TLS_BACKEND_LABEL.to_string(),
        http_status: None,
        latest_tag: None,
        elapsed_ms: 0,
        available: None,
        error: None,
    };

    let agent = match build_agent(8) {
        Ok(agent) => agent,
        Err(err) => {
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            debug_log::log_line("updater", &format!("agent init error: {err}"));
            status.error = Some(err);
            return status;
        }
    };

    let resp = match agent
        .get(LATEST_RELEASE_API)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, resp)) => {
            status.http_status = Some(code);
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            let snippet = resp
                .into_string()
                .ok()
                .map(|s| s.chars().take(180).collect::<String>())
                .unwrap_or_default();
            let err = if snippet.is_empty() {
                format!("HTTP {code}")
            } else {
                format!("HTTP {code}: {snippet}")
            };
            debug_log::log_line("updater", &format!("fetch failed: {err}"));
            status.error = Some(err);
            return status;
        }
        Err(ureq::Error::Transport(transport)) => {
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            let err = format!("Transport error ({:?}): {transport}", transport.kind());
            debug_log::log_line("updater", &format!("fetch failed: {err}"));
            status.error = Some(err);
            return status;
        }
    };

    status.http_status = Some(resp.status());
    let body = match resp.into_string() {
        Ok(body) => body,
        Err(e) => {
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            let err = format!("Failed to read response body: {e}");
            debug_log::log_line("updater", &err);
            status.error = Some(err);
            return status;
        }
    };

    let release: GithubRelease = match serde_json::from_str(&body) {
        Ok(release) => release,
        Err(e) => {
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            let err = format!("Failed to parse GitHub release JSON: {e}");
            debug_log::log_line("updater", &err);
            status.error = Some(err);
            return status;
        }
    };

    status.latest_tag = Some(release.tag_name.clone());
    status.elapsed_ms = started.elapsed().as_millis() as u64;

    if release.draft || release.prerelease {
        debug_log::log_line(
            "updater",
            &format!(
                "ignoring release tag={} draft={} prerelease={}",
                release.tag_name, release.draft, release.prerelease
            ),
        );
        return status;
    }

    if !is_newer_version(current_version, &release.tag_name) {
        debug_log::log_line(
            "updater",
            &format!(
                "up to date: current=v{current_version} latest={} ({} ms)",
                release.tag_name, status.elapsed_ms
            ),
        );
        return status;
    }

    let Some(installer) = release
        .assets
        .iter()
        .find(|a| a.name == WINDOWS_INSTALLER_ASSET)
    else {
        let err = format!(
            "Release {} is missing asset {}",
            release.tag_name, WINDOWS_INSTALLER_ASSET
        );
        debug_log::log_line("updater", &err);
        status.error = Some(err);
        return status;
    };
    let Some(checksums) = release.assets.iter().find(|a| a.name == CHECKSUMS_ASSET) else {
        let err = format!(
            "Release {} is missing asset {}",
            release.tag_name, CHECKSUMS_ASSET
        );
        debug_log::log_line("updater", &err);
        status.error = Some(err);
        return status;
    };
    if !is_trusted_release_url(&installer.browser_download_url)
        || !is_trusted_release_url(&checksums.browser_download_url)
        || !is_trusted_release_url(&release.html_url)
    {
        let err = "Release contains untrusted download or HTML URL".to_string();
        debug_log::log_line("updater", &err);
        status.error = Some(err);
        return status;
    }

    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    debug_log::log_line(
        "updater",
        &format!(
            "update available: {} -> {} ({} ms)",
            current_version, release.tag_name, status.elapsed_ms
        ),
    );
    status.available = Some(UpdateReleaseInfo {
        tag: release.tag_name,
        version,
        installer_url: installer.browser_download_url.clone(),
        checksums_url: checksums.browser_download_url.clone(),
        release_url: release.html_url,
    });
    status
}

pub fn download_verify_and_launch(info: &UpdateReleaseInfo) -> Result<PathBuf, String> {
    if !is_trusted_release_url(&info.installer_url) || !is_trusted_release_url(&info.checksums_url)
    {
        return Err("Untrusted download URL rejected".to_string());
    }

    debug_log::log_line(
        "updater",
        &format!("downloading checksums for {}", info.tag),
    );
    let agent = build_agent(60)?;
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

    debug_log::log_line(
        "updater",
        &format!("downloading installer to {}", out_path.display()),
    );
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
    debug_log::log_line(
        "updater",
        &format!("SHA-256 verified ({total_written} bytes)"),
    );

    #[cfg(target_os = "windows")]
    {
        crate::adapters::release_instance_mutex();
        std::process::Command::new(&out_path)
            .args(SILENT_UPDATE_ARGS)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_agent_with_native_tls_connector() {
        let agent = build_agent(5);
        assert!(agent.is_ok());
    }

    #[test]
    fn silent_update_args_enable_unattended_inno_upgrade() {
        assert!(SILENT_UPDATE_ARGS.contains(&"/VERYSILENT"));
        assert!(SILENT_UPDATE_ARGS.contains(&"/SUPPRESSMSGBOXES"));
        assert!(SILENT_UPDATE_ARGS.contains(&"/NORESTART"));
        assert!(SILENT_UPDATE_ARGS.contains(&"/SP-"));
        assert!(SILENT_UPDATE_ARGS.contains(&"/CLOSEAPPLICATIONS"));
    }
}
