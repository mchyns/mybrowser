use crate::webview_win::base64_encode;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use url::Url;
use zip::ZipArchive;

/// Fallback Chromium version sent to the Chrome Web Store CRX endpoint if runtime query fails.
pub const CRX_PROD_VERSION_FALLBACK: &str = "159.0.0.0";
const MAX_CRX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 4_000;
const MAX_ICON_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Default)]
pub struct ExtensionMetadata {
    pub name: Option<String>,
    pub version: String,
    pub description: String,
    pub icon_data_uri: Option<String>,
    pub manifest_version: Option<u8>,
    pub popup_page: Option<String>,
    pub options_page: Option<String>,
    pub has_site_access: bool,
}

/// Validates a 32-character Chrome extension ID (`[a-p]{32}`).
pub fn is_valid_extension_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'a'..=b'p'))
}

/// Extracts a valid Chrome Web Store extension ID from either:
/// - a raw 32-char ID (`[a-p]{32}`)
/// - `https://chromewebstore.google.com/detail/.../<id>`
/// - `https://chrome.google.com/webstore/detail/.../<id>`
pub fn extract_extension_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if is_valid_extension_id(&lower) {
        return Some(lower);
    }
    let parsed = Url::parse(trimmed).ok()?;
    extract_id_from_webstore_url(&parsed)
}

/// Returns the extension ID only when browsing a Chrome Web Store extension detail page.
pub fn detect_webstore_id_from_url(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    extract_id_from_webstore_url(&parsed)
}

fn extract_id_from_webstore_url(parsed: &Url) -> Option<String> {
    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();

    let is_detail = match host.as_str() {
        "chromewebstore.google.com" => segments.first().copied() == Some("detail"),
        "chrome.google.com" => {
            segments.first().copied() == Some("webstore")
                && segments.get(1).copied() == Some("detail")
        }
        _ => false,
    };
    if !is_detail {
        return None;
    }

    for seg in segments.iter().rev() {
        let candidate = seg.to_ascii_lowercase();
        if is_valid_extension_id(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Strips a CRX2 or CRX3 header and returns the embedded ZIP payload bytes.
pub fn strip_crx_to_zip(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() < 12 {
        return Err("File CRX terlalu kecil atau rusak.".into());
    }
    if &bytes[0..4] != b"Cr24" {
        return Err("Format paket bukan CRX yang valid.".into());
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let zip_offset = match version {
        3 => {
            let header_len =
                u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
            12usize
                .checked_add(header_len)
                .ok_or_else(|| "Header CRX3 tidak valid.".to_string())?
        }
        2 => {
            if bytes.len() < 16 {
                return Err("Header CRX2 tidak lengkap.".into());
            }
            let pubkey_len =
                u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
            let sig_len =
                u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
            16usize
                .checked_add(pubkey_len)
                .and_then(|v| v.checked_add(sig_len))
                .ok_or_else(|| "Header CRX2 tidak valid.".to_string())?
        }
        other => return Err(format!("Versi CRX ({other}) tidak didukung.")),
    };

    if zip_offset >= bytes.len() {
        return Err("Payload ZIP di dalam CRX tidak ditemukan.".into());
    }
    let payload = &bytes[zip_offset..];
    if payload.len() < 4 || !payload.starts_with(b"PK\x03\x04") {
        if !payload.starts_with(b"PK\x05\x06") {
            return Err("Payload ekstensi di dalam CRX bukan arsip ZIP yang valid.".into());
        }
    }
    Ok(payload)
}

/// Safely extracts a ZIP archive into `dest_dir` with zip-slip, entry count, and total size guards.
pub fn safe_extract_zip(zip_bytes: &[u8], dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Gagal membuat folder tujuan ekstensi: {e}"))?;

    let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("Gagal membaca arsip ekstensi: {e}"))?;

    if archive.len() > MAX_ZIP_ENTRIES {
        return Err("Jumlah file di dalam ekstensi melebihi batas aman.".into());
    }

    let mut total_written = 0u64;
    let mut created_dirs: HashSet<PathBuf> = HashSet::new();
    created_dirs.insert(dest_dir.to_path_buf());
    let mut buf = vec![0u8; 64 * 1024];

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Gagal membaca entri arsip: {e}"))?;
        let Some(rel_path) = entry.enclosed_name().map(PathBuf::from) else {
            return Err("Arsip ekstensi mengandung path tidak aman.".into());
        };
        if rel_path.as_os_str().is_empty() {
            continue;
        }
        let target = dest_dir.join(&rel_path);
        if entry.is_dir() {
            if created_dirs.insert(target.clone()) {
                fs::create_dir_all(&target)
                    .map_err(|e| format!("Gagal membuat subfolder ekstensi: {e}"))?;
            }
            continue;
        }
        if let Some(parent) = target.parent() {
            if !created_dirs.contains(parent) {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Gagal menyiapkan subfolder ekstensi: {e}"))?;
                created_dirs.insert(parent.to_path_buf());
            }
        }

        let out_file = fs::File::create(&target)
            .map_err(|e| format!("Gagal menulis file ekstensi: {e}"))?;
        let mut writer = BufWriter::with_capacity(64 * 1024, out_file);
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|e| format!("Gagal mengekstrak file ekstensi: {e}"))?;
            if n == 0 {
                break;
            }
            total_written = total_written.saturating_add(n as u64);
            if total_written > MAX_EXTRACTED_BYTES {
                return Err("Ukuran ekstrak ekstensi melebihi batas aman (128 MB).".into());
            }
            writer
                .write_all(&buf[..n])
                .map_err(|e| format!("Gagal menyimpan file ekstensi: {e}"))?;
        }
        writer
            .flush()
            .map_err(|e| format!("Gagal menyelesaikan file ekstensi: {e}"))?;
    }
    Ok(())
}

/// Downloads a `.crx` package from the Chrome Web Store update endpoint, validates it,
/// and extracts it into a fresh folder inside `extensions_dir`.
///
/// When `skip_if_version` matches the newly downloaded `manifest.json` version, returns `Ok(None)`.
pub fn download_and_extract_webstore<F>(
    ext_id: &str,
    extensions_dir: &Path,
    skip_if_version: Option<&str>,
    prod_version: &str,
    mut on_progress: F,
) -> Result<Option<(PathBuf, String)>, String>
where
    F: FnMut(String),
{
    if !is_valid_extension_id(ext_id) {
        return Err("ID ekstensi Chrome Web Store tidak valid (harus 32 huruf a-p).".into());
    }
    fs::create_dir_all(extensions_dir)
        .map_err(|e| format!("Gagal menyiapkan folder ekstensi: {e}"))?;

    let pv = if prod_version.trim().is_empty() {
        CRX_PROD_VERSION_FALLBACK
    } else {
        prod_version.trim()
    };
    let crx_url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={pv}&acceptformat=crx2,crx3&x=id%3D{ext_id}%26uc"
    );

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(45)))
        .build()
        .into();

    on_progress(format!("Menghubungi Chrome Web Store ({ext_id})..."));
    let mut resp = agent
        .get(&crx_url)
        .call()
        .map_err(|e| format!("Gagal mengunduh dari Chrome Web Store: {e}"))?;

    let status = resp.status().as_u16();
    if status == 204 {
        return Err(
            "Chrome Web Store tidak menyediakan paket untuk ID ini (mungkin tidak ada atau tidak kompatibel).".into(),
        );
    }
    if !(200..300).contains(&status) {
        return Err(format!("Chrome Web Store mengembalikan status HTTP {status}."));
    }

    let content_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    let cap = content_len
        .map(|l| l.min(MAX_CRX_BYTES) as usize)
        .unwrap_or(512 * 1024);
    let mut crx_bytes = Vec::with_capacity(cap);
    let mut reader = resp.body_mut().as_reader().take(MAX_CRX_BYTES + 1);
    let mut chunk = vec![0u8; 64 * 1024];
    let mut last_report = Instant::now();
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|e| format!("Gagal membaca data paket CRX: {e}"))?;
        if n == 0 {
            break;
        }
        crx_bytes.extend_from_slice(&chunk[..n]);
        if crx_bytes.len() as u64 > MAX_CRX_BYTES {
            return Err("Ukuran paket ekstensi melebihi batas 64 MB.".into());
        }
        if last_report.elapsed() >= Duration::from_millis(220) {
            last_report = Instant::now();
            let got_mb = crx_bytes.len() as f64 / (1024.0 * 1024.0);
            if let Some(total) = content_len {
                let total_mb = total as f64 / (1024.0 * 1024.0);
                on_progress(format!("Mengunduh ekstensi... {got_mb:.1} / {total_mb:.1} MB"));
            } else {
                on_progress(format!("Mengunduh ekstensi... {got_mb:.1} MB"));
            }
        }
    }

    on_progress("Mengekstrak dan memvalidasi paket ekstensi...".into());
    let zip_bytes = strip_crx_to_zip(&crx_bytes)?;

    let staging = extensions_dir.join(format!(".{ext_id}.staging.{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    if let Err(err) = safe_extract_zip(zip_bytes, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    if !staging.join("manifest.json").is_file() {
        let _ = fs::remove_dir_all(&staging);
        return Err("Paket ekstensi tidak memiliki manifest.json di root folder.".into());
    }

    let meta = read_extension_metadata(&staging);
    let version = if meta.version.is_empty() {
        "0".to_string()
    } else {
        meta.version.clone()
    };

    if let Some(current) = skip_if_version {
        if !current.is_empty() && current == version {
            let _ = fs::remove_dir_all(&staging);
            return Ok(None);
        }
    }

    let ver_slug: String = version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    let mut final_dir = extensions_dir.join(format!("{ext_id}_{ver_slug}"));
    if final_dir.exists() {
        if fs::remove_dir_all(&final_dir).is_err() {
            let ts = crate::storage::now_unix_secs();
            final_dir = extensions_dir.join(format!("{ext_id}_{ver_slug}_{ts}"));
        }
    }

    fs::rename(&staging, &final_dir).map_err(|e| {
        let _ = fs::remove_dir_all(&staging);
        format!("Gagal memindahkan folder ekstensi: {e}")
    })?;

    Ok(Some((final_dir, version)))
}

/// Deletes a managed extension directory ONLY if it resides strictly inside `extensions_dir`.
pub fn remove_managed_folder(extensions_dir: &Path, folder: &Path) {
    let Ok(base) = fs::canonicalize(extensions_dir) else {
        return;
    };
    let Ok(target) = fs::canonicalize(folder) else {
        return;
    };
    if target != base && target.starts_with(&base) {
        let _ = fs::remove_dir_all(&target);
    }
}

/// Reads version, description, localized strings, manifest version, and icon data URI from `manifest.json`.
pub fn read_extension_metadata(folder: &Path) -> ExtensionMetadata {
    let Ok(raw) = fs::read_to_string(folder.join("manifest.json")) else {
        return ExtensionMetadata::default();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return ExtensionMetadata::default();
    };

    let default_locale = val.get("default_locale").and_then(Value::as_str);
    let locales = default_locale
        .map(|loc| load_locale_messages(folder, loc))
        .unwrap_or_default();

    let localize = |text: &str| -> String { resolve_i18n_string(text, &locales) };

    let name = val
        .get("name")
        .and_then(Value::as_str)
        .map(localize)
        .filter(|s| !s.is_empty());
    let version = val
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let description = val
        .get("description")
        .and_then(Value::as_str)
        .map(localize)
        .unwrap_or_default();
    let manifest_version = val
        .get("manifest_version")
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok());

    let icon_rel = pick_best_icon_path(&val);
    let icon_data_uri = icon_rel.and_then(|rel| load_icon_data_uri(folder, &rel));

    let action = val.get("action").or_else(|| val.get("browser_action"));
    let popup_page = action
        .and_then(|a| a.get("default_popup"))
        .and_then(Value::as_str)
        .and_then(sanitize_relative_ext_page);

    let options_page = val
        .get("options_ui")
        .and_then(|o| o.get("page"))
        .or_else(|| val.get("options_page"))
        .and_then(Value::as_str)
        .and_then(sanitize_relative_ext_page);

    let has_site_access = detect_site_access(&val);

    ExtensionMetadata {
        name,
        version,
        description,
        icon_data_uri,
        manifest_version,
        popup_page,
        options_page,
        has_site_access,
    }
}

fn sanitize_relative_ext_page(raw: &str) -> Option<String> {
    let cleaned = raw.trim().trim_start_matches('/').trim_start_matches('\\');
    if cleaned.is_empty()
        || cleaned.contains("..")
        || cleaned.contains(':')
        || cleaned.contains('\0')
        || cleaned.len() > 200
    {
        return None;
    }
    Some(cleaned.replace('\\', "/"))
}

fn detect_site_access(manifest: &Value) -> bool {
    if let Some(arr) = manifest.get("host_permissions").and_then(Value::as_array) {
        if !arr.is_empty() {
            return true;
        }
    }
    if let Some(arr) = manifest.get("content_scripts").and_then(Value::as_array) {
        if !arr.is_empty() {
            return true;
        }
    }
    if let Some(arr) = manifest.get("permissions").and_then(Value::as_array) {
        for p in arr.iter().filter_map(Value::as_str) {
            let low = p.to_ascii_lowercase();
            if low == "<all_urls>"
                || low.starts_with("http://")
                || low.starts_with("https://")
                || low.starts_with("*://")
                || matches!(
                    low.as_str(),
                    "activetab" | "tabs" | "scripting" | "cookies" | "webrequest" | "declarativenetrequest"
                )
            {
                return true;
            }
        }
    }
    false
}

fn load_locale_messages(folder: &Path, default_locale: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let candidates = [default_locale, "en", "en_US"];
    for loc in candidates {
        if loc.contains("..") || loc.contains('/') || loc.contains('\\') {
            continue;
        }
        let path = folder.join("_locales").join(loc).join("messages.json");
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        for (k, v) in obj {
            if let Some(msg) = v.get("message").and_then(Value::as_str) {
                map.insert(k.to_ascii_lowercase(), msg.to_string());
            }
        }
        if !map.is_empty() {
            break;
        }
    }
    map
}

fn resolve_i18n_string(raw: &str, messages: &HashMap<String, String>) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("__MSG_") {
        if let Some(key) = rest.strip_suffix("__") {
            if let Some(val) = messages.get(&key.to_ascii_lowercase()) {
                return val.clone();
            }
        }
    }
    trimmed.to_string()
}

fn pick_best_icon_path(manifest: &Value) -> Option<String> {
    let pick_from_map = |map: &serde_json::Map<String, Value>| -> Option<String> {
        for preferred in ["128", "96", "64", "48", "32", "16"] {
            if let Some(p) = map.get(preferred).and_then(Value::as_str) {
                return Some(p.to_string());
            }
        }
        map.iter()
            .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?)))
            .max_by_key(|(sz, _)| *sz)
            .map(|(_, p)| p.to_string())
    };

    if let Some(Value::Object(icons)) = manifest.get("icons") {
        if let Some(p) = pick_from_map(icons) {
            return Some(p);
        }
    }
    if let Some(action) = manifest.get("action").or_else(|| manifest.get("browser_action")) {
        match action.get("default_icon") {
            Some(Value::String(s)) if !s.trim().is_empty() => return Some(s.clone()),
            Some(Value::Object(map)) => return pick_from_map(map),
            _ => {}
        }
    }
    None
}

fn load_icon_data_uri(folder: &Path, rel: &str) -> Option<String> {
    let cleaned = rel.trim().trim_start_matches('/').trim_start_matches('\\');
    if cleaned.is_empty() || cleaned.contains("..") || cleaned.contains(':') {
        return None;
    }
    let normalized = cleaned.replace('\\', "/");
    let candidate = folder.join(&normalized);
    let Ok(bytes) = fs::read(&candidate) else {
        return None;
    };
    if bytes.is_empty() || bytes.len() > MAX_ICON_BYTES {
        return None;
    }
    let mime = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn extracts_ids_from_raw_and_webstore_urls() {
        let id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
        assert_eq!(extract_extension_id(id), Some(id.to_string()));
        assert_eq!(
            extract_extension_id(&id.to_ascii_uppercase()),
            Some(id.to_string())
        );
        assert_eq!(
            extract_extension_id(&format!(
                "https://chromewebstore.google.com/detail/ublock-origin/{id}?hl=en"
            )),
            Some(id.to_string())
        );
        assert_eq!(
            extract_extension_id(&format!(
                "https://chrome.google.com/webstore/detail/test/{id}"
            )),
            Some(id.to_string())
        );
        assert_eq!(extract_extension_id("https://example.com/detail/cjpalhdlnbpafiamejdnhcphjbkeiagm"), None);
        assert_eq!(extract_extension_id("not-an-id"), None);
        assert_eq!(extract_extension_id("zzzzhdlnbpafiamejdnhcphjbkeiagm"), None);
        assert_eq!(
            detect_webstore_id_from_url("https://chromewebstore.google.com/category/extensions"),
            None
        );
        assert_eq!(
            detect_webstore_id_from_url(&format!("https://chromewebstore.google.com/detail/foo/{id}")),
            Some(id.to_string())
        );
    }

    #[test]
    fn strips_crx2_and_crx3_headers() {
        let fake_zip = b"PK\x03\x04hello-zip";
        // CRX3
        let mut crx3 = Vec::new();
        crx3.extend_from_slice(b"Cr24");
        crx3.extend_from_slice(&3u32.to_le_bytes());
        crx3.extend_from_slice(&5u32.to_le_bytes());
        crx3.extend_from_slice(&[1, 2, 3, 4, 5]);
        crx3.extend_from_slice(fake_zip);
        assert_eq!(strip_crx_to_zip(&crx3).unwrap(), fake_zip);

        // CRX2
        let mut crx2 = Vec::new();
        crx2.extend_from_slice(b"Cr24");
        crx2.extend_from_slice(&2u32.to_le_bytes());
        crx2.extend_from_slice(&3u32.to_le_bytes());
        crx2.extend_from_slice(&4u32.to_le_bytes());
        crx2.extend_from_slice(&[0u8; 7]);
        crx2.extend_from_slice(fake_zip);
        assert_eq!(strip_crx_to_zip(&crx2).unwrap(), fake_zip);

        assert!(strip_crx_to_zip(b"NOTCRX1234567890").is_err());
    }

    #[test]
    fn safely_extracts_zip_and_rejects_traversal() {
        let dir = std::env::temp_dir().join(format!("mybrowser_ext_zip_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        // Good ZIP
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            zw.start_file("manifest.json", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(br#"{"name":"Test","version":"1.2.3","description":"__MSG_desc__","default_locale":"en","manifest_version":3,"action":{"default_popup":"popup/index.html"},"permissions":["activeTab"]}"#)
                .unwrap();
            zw.start_file("_locales/en/messages.json", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(br#"{"desc":{"message":"Deskripsi uji lokal"}}"#)
                .unwrap();
            zw.finish().unwrap();
        }
        safe_extract_zip(buf.get_ref(), &dir).unwrap();
        let meta = read_extension_metadata(&dir);
        assert_eq!(meta.version, "1.2.3");
        assert_eq!(meta.description, "Deskripsi uji lokal");
        assert_eq!(meta.manifest_version, Some(3));
        assert_eq!(meta.popup_page.as_deref(), Some("popup/index.html"));
        assert!(meta.has_site_access);

        // Bad ZIP with path traversal
        let mut bad = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut bad);
            zw.start_file("../escape.txt", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"evil").unwrap();
            zw.finish().unwrap();
        }
        assert!(safe_extract_zip(bad.get_ref(), &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "Downloads a real CRX from Chrome Web Store; run manually with --ignored"]
    fn downloads_real_webstore_extension_crx() {
        let dir = std::env::temp_dir().join(format!("mybrowser_crx_live_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sw = Instant::now();
        // Muse from Meta (requires newer prodversion >134)
        let id = "jnakhhjmpmoohbjgfccbccfoifnmbdjd";
        let res = download_and_extract_webstore(id, &dir, None, CRX_PROD_VERSION_FALLBACK, |m| {
            eprintln!("progress: {m}");
        });
        eprintln!("elapsed_ms={}", sw.elapsed().as_millis());
        let _ = fs::remove_dir_all(&dir);
        let (path, version) = res.expect("CRX download failed").expect("expected extraction");
        assert!(path.to_string_lossy().contains(id));
        assert!(!version.is_empty());
        eprintln!("downloaded version={version}");
    }
}
