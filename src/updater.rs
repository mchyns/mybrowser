use crate::events::UpdateInfo;
use serde_json::Value;
use std::time::Duration;

const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/mchyns/mybrowser/releases/latest";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn check_latest_release() -> Option<UpdateInfo> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .into();

    let mut resp = agent
        .get(RELEASES_LATEST_API)
        .header("User-Agent", &format!("mybrowser/{}", current_version()))
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()?;

    if resp.status().as_u16() != 200 {
        return None;
    }
    let body = resp.body_mut().read_to_string().ok()?;
    parse_release_json(&body, current_version())
}

pub fn parse_release_json(body: &str, current: &str) -> Option<UpdateInfo> {
    let val: Value = serde_json::from_str(body).ok()?;
    let tag = val.get("tag_name").and_then(Value::as_str)?.trim();
    if !is_newer_version(tag, current) {
        return None;
    }
    let release_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("https://github.com/mchyns/mybrowser/releases/latest")
        .to_string();
    let download_url = val
        .get("assets")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter().find_map(|a| {
                let name = a.get("name").and_then(Value::as_str)?;
                if name.eq_ignore_ascii_case("mybrowser-setup.exe") {
                    a.get("browser_download_url")
                        .and_then(Value::as_str)
                        .map(String::from)
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| {
            "https://github.com/mchyns/mybrowser/releases/latest/download/mybrowser-setup.exe"
                .to_string()
        });

    Some(UpdateInfo {
        version: tag.trim_start_matches('v').to_string(),
        download_url,
        release_url,
    })
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let Some(l) = parse_semver(latest) else {
        return false;
    };
    let Some(c) = parse_semver(current) else {
        return false;
    };
    l > c
}

fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("v0.0.9", "0.1.0"));
        assert!(!is_newer_version("invalid", "0.1.0"));
    }

    #[test]
    fn parses_github_release_payload() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/mchyns/mybrowser/releases/tag/v0.3.0",
            "assets": [{
                "name": "mybrowser-setup.exe",
                "browser_download_url": "https://github.com/mchyns/mybrowser/releases/download/v0.3.0/mybrowser-setup.exe"
            }]
        }"#;
        let info = parse_release_json(json, "0.2.0").unwrap();
        assert_eq!(info.version, "0.3.0");
        assert!(info.download_url.ends_with("mybrowser-setup.exe"));
        assert!(parse_release_json(json, "0.3.0").is_none());
    }
}
