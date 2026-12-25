#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let body = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        if body.is_empty() || body.contains('-') || body.contains('+') {
            return None;
        }
        let mut parts = body.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReleaseInfo {
    pub tag: String,
    pub version: String,
    pub installer_url: String,
    pub checksums_url: String,
    pub release_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheckStatus {
    pub current_version: String,
    pub api_url: String,
    pub tls_backend: String,
    pub http_status: Option<u16>,
    pub latest_tag: Option<String>,
    pub elapsed_ms: u64,
    pub available: Option<UpdateReleaseInfo>,
    pub error: Option<String>,
}

pub const WINDOWS_INSTALLER_ASSET: &str = "mivio-windows-x64-setup.exe";
pub const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";

pub fn is_newer_version(current: &str, candidate_tag: &str) -> bool {
    match (SemVer::parse(current), SemVer::parse(candidate_tag)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn is_trusted_release_url(url: &str) -> bool {
    let trusted_prefixes = [
        "https://github.com/minetan1229/mivio/",
        "https://objects.githubusercontent.com/",
        "https://release-assets.githubusercontent.com/",
    ];
    trusted_prefixes.iter().any(|p| url.starts_with(p))
}

pub fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        if file == asset_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_semver_and_compares_versions() {
        assert_eq!(
            SemVer::parse("v1.2.0"),
            Some(SemVer {
                major: 1,
                minor: 2,
                patch: 0
            })
        );
        assert!(is_newer_version("1.2.0", "v1.2.1"));
        assert!(is_newer_version("1.2.0", "v2.0.0"));
        assert!(!is_newer_version("1.2.0", "v1.2.0"));
        assert!(!is_newer_version("1.2.1", "v1.2.0"));
        assert!(!is_newer_version("1.2.0", "v1.3.0-rc1"));
    }

    #[test]
    fn parses_sha256sums_for_windows_installer() {
        let expected = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let body = format!(
            "{expected}  mivio-windows-x64-setup.exe\n\
             ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff  mivio-windows-x64.zip\n"
        );
        assert_eq!(
            parse_sha256_for_asset(&body, WINDOWS_INSTALLER_ASSET).as_deref(),
            Some(expected)
        );
        assert_eq!(parse_sha256_for_asset(&body, "missing.exe"), None);
    }

    #[test]
    fn validates_trusted_release_urls() {
        assert!(is_trusted_release_url(
            "https://github.com/minetan1229/mivio/releases/download/v1.2.1/mivio-windows-x64-setup.exe"
        ));
        assert!(!is_trusted_release_url(
            "http://github.com/minetan1229/mivio/releases/download/v1.2.1/mivio-windows-x64-setup.exe"
        ));
        assert!(!is_trusted_release_url(
            "https://evil.example.com/mivio-windows-x64-setup.exe"
        ));
    }
}
