use crate::events::UpdateInfo;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::PathBuf;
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

pub fn download_and_validate_update(
    url: &str,
    version: &str,
    on_progress: impl Fn(u32, String),
) -> Result<PathBuf, String> {
    if !is_allowed_update_url(url) {
        return Err("URL pembaruan tidak berasal dari GitHub Releases resmi.".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .into();

    on_progress(2, "Menghubungkan ke GitHub Releases...".into());
    let mut resp = agent
        .get(url)
        .header("User-Agent", &format!("mybrowser/{}", current_version()))
        .call()
        .map_err(|e| format!("Gagal mengunduh pembaruan: {e}"))?;

    if resp.status().as_u16() != 200 {
        return Err(format!("Server mengembalikan status HTTP {}.", resp.status().as_u16()));
    }

    let total_bytes = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let safe_ver: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .take(24)
        .collect();
    let out_name = if safe_ver.is_empty() {
        "mybrowser-update.exe".to_string()
    } else {
        format!("mybrowser-update-{safe_ver}.exe")
    };
    let dest = std::env::temp_dir().join(out_name);
    let tmp = dest.with_extension("exe.part");

    let mut file = std::fs::File::create(&tmp)
        .map_err(|e| format!("Gagal membuat file sementara: {e}"))?;
    let mut reader = resp.body_mut().as_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut received: u64 = 0;
    let mut header = [0u8; 2];
    let mut header_len = 0usize;
    let mut last_pct = 0u32;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Koneksi unduhan terputus: {e}"))?;
        if n == 0 {
            break;
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Gagal menulis file pembaruan: {e}"))?;
        received += n as u64;
        if received > 100 * 1024 * 1024 {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err("Ukuran file pembaruan melebihi batas aman.".into());
        }
        let pct = if total_bytes > 0 {
            ((received.saturating_mul(100)) / total_bytes).min(99) as u32
        } else {
            ((received / (100 * 1024)) as u32).min(90)
        };
        if pct >= last_pct + 3 || received == total_bytes {
            last_pct = pct;
            let mb = received as f64 / (1024.0 * 1024.0);
            if total_bytes > 0 {
                let tot_mb = total_bytes as f64 / (1024.0 * 1024.0);
                on_progress(pct, format!("Mengunduh pembaruan... {mb:.1} / {tot_mb:.1} MB"));
            } else {
                on_progress(pct, format!("Mengunduh pembaruan... {mb:.1} MB"));
            }
        }
    }
    file.sync_all()
        .map_err(|e| format!("Gagal menyimpan file pembaruan: {e}"))?;
    drop(file);

    if received < 100_000 || header != *b"MZ" {
        let _ = std::fs::remove_file(&tmp);
        return Err("File pembaruan tidak valid atau rusak.".into());
    }
    std::fs::rename(&tmp, &dest)
        .map_err(|e| format!("Gagal menyiapkan installer pembaruan: {e}"))?;
    on_progress(100, "Memasang pembaruan...".into());
    Ok(dest)
}

pub fn is_allowed_update_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://github.com/mchyns/mybrowser/")
        || lower.starts_with("https://objects.githubusercontent.com/")
        || lower.starts_with("https://release-assets.githubusercontent.com/")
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

    #[test]
    fn allows_only_official_github_release_urls() {
        assert!(is_allowed_update_url(
            "https://github.com/mchyns/mybrowser/releases/download/v0.7.0/mybrowser-setup.exe"
        ));
        assert!(is_allowed_update_url(
            "https://objects.githubusercontent.com/github-production-release-asset/foo"
        ));
        assert!(!is_allowed_update_url("http://github.com/mchyns/mybrowser/releases/latest"));
        assert!(!is_allowed_update_url("https://evil.example/mybrowser-setup.exe"));
    }
}
