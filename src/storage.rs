use crate::events::{DnsMode, DnsProvider, SearchEngine, ThemeMode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_HISTORY_ENTRIES: usize = 5_000;
pub const MAX_DOWNLOAD_RECORDS: usize = 500;
pub const MAX_FAVICON_ENTRIES: usize = 200;

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root: PathBuf,
    pub profile_dir: PathBuf,
    pub shields_cache_dir: PathBuf,
    pub extensions_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub settings_file: PathBuf,
    pub bookmarks_file: PathBuf,
    pub history_file: PathBuf,
    pub downloads_file: PathBuf,
    pub session_file: PathBuf,
    pub favicons_file: PathBuf,
    pub extensions_file: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local")))
            .unwrap_or_else(|| PathBuf::from("."));
        let root = base.join("mybrowser");
        let downloads_dir = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Downloads"))
            .unwrap_or_else(|| root.join("Downloads"));
        Self::from_root(root, downloads_dir)
    }

    pub fn from_root(root: PathBuf, downloads_dir: PathBuf) -> Self {
        Self {
            profile_dir: root.join("profile"),
            shields_cache_dir: root.join("shields_cache"),
            extensions_dir: root.join("extensions"),
            settings_file: root.join("settings.json"),
            bookmarks_file: root.join("bookmarks.json"),
            history_file: root.join("history.json"),
            downloads_file: root.join("downloads.json"),
            session_file: root.join("session.json"),
            favicons_file: root.join("favicons.json"),
            extensions_file: root.join("extensions.json"),
            root,
            downloads_dir,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.root,
            &self.profile_dir,
            &self.shields_cache_dir,
            &self.extensions_dir,
            &self.downloads_dir,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SidebarItem {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub search_engine: SearchEngine,
    pub restore_session: bool,
    pub show_bookmarks_bar: bool,
    pub homepage: String,
    pub shields_enabled: bool,
    pub tracker_param_stripping: bool,
    pub https_upgrade: bool,
    pub cosmetic_filtering: bool,
    pub custom_filter_url: String,
    pub disabled_hosts: HashSet<String>,
    pub total_blocked_lifetime: u64,
    pub last_filter_update: u64,
    pub sidebar_items: Vec<SidebarItem>,
    pub dns_provider: DnsProvider,
    pub dns_mode: DnsMode,
    pub dns_custom_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            search_engine: SearchEngine::Google,
            restore_session: true,
            show_bookmarks_bar: true,
            homepage: "mybrowser://newtab".into(),
            shields_enabled: true,
            tracker_param_stripping: true,
            https_upgrade: false,
            cosmetic_filtering: true,
            custom_filter_url: String::new(),
            disabled_hosts: HashSet::new(),
            total_blocked_lifetime: 0,
            last_filter_update: 0,
            sidebar_items: Vec::new(),
            dns_provider: DnsProvider::System,
            dns_mode: DnsMode::Automatic,
            dns_custom_url: String::new(),
        }
    }
}

/// Safely merges Chromium's `dns_over_https` settings into `EBWebView\Local State`
/// without wiping unrelated WebView2 browser preferences.
pub fn apply_doh_to_local_state(profile_dir: &Path, settings: &Settings) -> Result<(), String> {
    let eb_dir = profile_dir.join("EBWebView");
    let local_state_path = eb_dir.join("Local State");
    fs::create_dir_all(&eb_dir)
        .map_err(|e| format!("Gagal menyiapkan folder EBWebView untuk DNS: {e}"))?;

    let mut root: serde_json::Map<String, serde_json::Value> = if local_state_path.is_file() {
        fs::read(&local_state_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        serde_json::Map::new()
    };

    let mut doh = serde_json::Map::new();
    match settings.dns_provider {
        DnsProvider::System => {
            doh.insert("mode".into(), serde_json::Value::String("off".into()));
            doh.insert("templates".into(), serde_json::Value::String(String::new()));
        }
        provider => {
            let Some(template) = provider.template(&settings.dns_custom_url) else {
                return Err(
                    "URL DNS-over-HTTPS kustom harus diawali https:// tanpa spasi.".into(),
                );
            };
            doh.insert(
                "mode".into(),
                serde_json::Value::String(settings.dns_mode.as_chromium_str().into()),
            );
            doh.insert("templates".into(), serde_json::Value::String(template));
        }
    }

    root.insert("dns_over_https".into(), serde_json::Value::Object(doh));
    let data = serde_json::to_vec(&serde_json::Value::Object(root))
        .map_err(|e| format!("Gagal serialisasi Local State DNS: {e}"))?;
    let tmp_path = local_state_path.with_file_name(format!(".Local State.tmp.{}", std::process::id()));
    let mut f = fs::File::create(&tmp_path)
        .map_err(|e| format!("Gagal menulis Local State DNS: {e}"))?;
    f.write_all(&data)
        .map_err(|e| format!("Gagal menyimpan data Local State DNS: {e}"))?;
    f.sync_all()
        .map_err(|e| format!("Gagal sinkronisasi Local State DNS: {e}"))?;
    drop(f);
    fs::rename(&tmp_path, &local_state_path)
        .map_err(|e| format!("Gagal memperbarui Local State DNS: {e}"))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub visit_count: u64,
    pub last_visited: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    InProgress,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: u64,
    pub filename: String,
    pub url: String,
    pub path: String,
    pub status: DownloadStatus,
    pub started_at: u64,
    pub completed_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionState {
    pub active_index: usize,
    pub tabs: Vec<SessionTab>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredExtensionMeta {
    pub folder: String,
    #[serde(default)]
    pub store_id: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AppStore {
    pub settings: Settings,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadRecord>,
    pub session: SessionState,
    pub favicons: HashMap<String, String>,
    pub extensions: HashMap<String, StoredExtensionMeta>,
}

impl AppStore {
    pub fn load(paths: &AppPaths) -> Self {
        Self {
            settings: load_json_or_default(&paths.settings_file),
            bookmarks: load_json_or_default(&paths.bookmarks_file),
            history: load_json_or_default(&paths.history_file),
            downloads: load_json_or_default(&paths.downloads_file),
            session: load_json_or_default(&paths.session_file),
            favicons: load_json_or_default(&paths.favicons_file),
            extensions: load_json_or_default(&paths.extensions_file),
        }
    }

    pub fn save_extensions(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.extensions_file, &self.extensions)
    }

    pub fn save_favicons(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.favicons_file, &self.favicons)
    }

    pub fn set_favicon(&mut self, host: &str, data_uri: String) -> bool {
        if host.is_empty() || !data_uri.starts_with("data:image/png;base64,") {
            return false;
        }
        if self.favicons.get(host).map(String::as_str) == Some(data_uri.as_str()) {
            return false;
        }
        if self.favicons.len() >= MAX_FAVICON_ENTRIES && !self.favicons.contains_key(host) {
            if let Some(evict_key) = self.favicons.keys().next().cloned() {
                self.favicons.remove(&evict_key);
            }
        }
        self.favicons.insert(host.to_string(), data_uri);
        true
    }

    pub fn save_settings(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.settings_file, &self.settings)
    }

    pub fn save_bookmarks(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.bookmarks_file, &self.bookmarks)
    }

    pub fn save_history(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.history_file, &self.history)
    }

    pub fn save_downloads(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.downloads_file, &self.downloads)
    }

    pub fn save_session(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.session_file, &self.session)
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn toggle_bookmark(&mut self, title: &str, url: &str) -> bool {
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
            false
        } else {
            self.bookmarks.insert(
                0,
                Bookmark {
                    title: title.to_string(),
                    url: url.to_string(),
                    created_at: now_unix_secs(),
                },
            );
            true
        }
    }

    pub fn add_bookmark(&mut self, title: &str, url: &str) {
        if let Some(existing) = self.bookmarks.iter_mut().find(|b| b.url == url) {
            if !title.trim().is_empty() {
                existing.title = title.trim().to_string();
            }
            return;
        }
        self.bookmarks.insert(
            0,
            Bookmark {
                title: if title.trim().is_empty() {
                    url.to_string()
                } else {
                    title.trim().to_string()
                },
                url: url.to_string(),
                created_at: now_unix_secs(),
            },
        );
    }

    pub fn remove_bookmark(&mut self, url: &str) {
        self.bookmarks.retain(|b| b.url != url);
    }

    pub fn record_history(&mut self, url: &str, title: &str) {
        let now = now_unix_secs();
        if let Some(pos) = self.history.iter().position(|h| h.url == url) {
            let mut item = self.history.remove(pos);
            item.visit_count = item.visit_count.saturating_add(1);
            item.last_visited = now;
            if !title.trim().is_empty() {
                item.title = title.trim().to_string();
            }
            self.history.insert(0, item);
        } else {
            self.history.insert(
                0,
                HistoryEntry {
                    title: if title.trim().is_empty() {
                        url.to_string()
                    } else {
                        title.trim().to_string()
                    },
                    url: url.to_string(),
                    visit_count: 1,
                    last_visited: now,
                },
            );
            if self.history.len() > MAX_HISTORY_ENTRIES {
                self.history.truncate(MAX_HISTORY_ENTRIES);
            }
        }
    }

    pub fn update_history_title(&mut self, url: &str, title: &str) -> bool {
        if title.trim().is_empty() {
            return false;
        }
        if let Some(item) = self.history.iter_mut().find(|h| h.url == url) {
            if item.title != title.trim() {
                item.title = title.trim().to_string();
                return true;
            }
        }
        false
    }

    pub fn delete_history(&mut self, url: &str) {
        self.history.retain(|h| h.url != url);
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn push_download(&mut self, record: DownloadRecord) {
        self.downloads.insert(0, record);
        if self.downloads.len() > MAX_DOWNLOAD_RECORDS {
            self.downloads.truncate(MAX_DOWNLOAD_RECORDS);
        }
    }

    pub fn finish_download(&mut self, id: u64, path: Option<PathBuf>, success: bool) {
        if let Some(rec) = self.downloads.iter_mut().find(|d| d.id == id) {
            rec.status = if success {
                DownloadStatus::Completed
            } else {
                DownloadStatus::Failed
            };
            if let Some(p) = path {
                rec.path = p.to_string_lossy().into_owned();
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    rec.filename = name.to_string();
                }
            }
            rec.completed_at = Some(now_unix_secs());
        }
    }

    pub fn clear_finished_downloads(&mut self) {
        self.downloads
            .retain(|d| d.status == DownloadStatus::InProgress);
    }

    pub fn next_download_id(&self) -> u64 {
        self.downloads.iter().map(|d| d.id).max().unwrap_or(0) + 1
    }
}

pub fn load_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else {
        return T::default();
    };
    if bytes.is_empty() {
        return T::default();
    }
    match serde_json::from_slice(&bytes) {
        Ok(val) => val,
        Err(err) => {
            eprintln!("mybrowser: failed to parse {}: {err}", path.display());
            T::default()
        }
    }
}

pub fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_vec_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    let mut file = fs::File::create(&tmp_path)?;
    file.write_all(&data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mybrowser_storage_test_{tag}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_json_roundtrip_and_corrupt_recovery() {
        let dir = temp_test_dir("roundtrip");
        let file = dir.join("settings.json");
        let mut settings = Settings::default();
        settings.total_blocked_lifetime = 42;
        settings.disabled_hosts.insert("example.com".into());

        save_json_atomic(&file, &settings).unwrap();
        let loaded: Settings = load_json_or_default(&file);
        assert_eq!(loaded.total_blocked_lifetime, 42);
        assert!(loaded.disabled_hosts.contains("example.com"));

        fs::write(&file, b"{broken json").unwrap();
        let fallback: Settings = load_json_or_default(&file);
        assert_eq!(fallback.total_blocked_lifetime, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_deduplicates_and_updates_visit_count() {
        let mut store = AppStore::default();
        store.record_history("https://a.example/", "Page A");
        store.record_history("https://b.example/", "Page B");
        store.record_history("https://a.example/", "Page A Updated");

        assert_eq!(store.history.len(), 2);
        assert_eq!(store.history[0].url, "https://a.example/");
        assert_eq!(store.history[0].visit_count, 2);
        assert_eq!(store.history[0].title, "Page A Updated");
    }

    #[test]
    fn bookmark_toggle_works() {
        let mut store = AppStore::default();
        assert!(store.toggle_bookmark("Rust", "https://www.rust-lang.org/"));
        assert!(store.is_bookmarked("https://www.rust-lang.org/"));
        assert!(!store.toggle_bookmark("Rust", "https://www.rust-lang.org/"));
        assert!(!store.is_bookmarked("https://www.rust-lang.org/"));
    }

    #[test]
    fn merges_doh_into_local_state_preserving_other_keys() {
        let dir = temp_test_dir("doh");
        let eb = dir.join("EBWebView");
        fs::create_dir_all(&eb).unwrap();
        fs::write(eb.join("Local State"), r#"{"keep_me":true,"nested":{"a":1}}"#).unwrap();

        let mut settings = Settings::default();
        assert_eq!(settings.search_engine, SearchEngine::Google);
        settings.dns_provider = DnsProvider::Cloudflare;
        settings.dns_mode = DnsMode::Secure;
        apply_doh_to_local_state(&dir, &settings).unwrap();

        let parsed: serde_json::Value =
            serde_json::from_slice(&fs::read(eb.join("Local State")).unwrap()).unwrap();
        assert_eq!(parsed["keep_me"], true);
        assert_eq!(parsed["nested"]["a"], 1);
        assert_eq!(parsed["dns_over_https"]["mode"], "secure");
        assert_eq!(
            parsed["dns_over_https"]["templates"],
            "https://cloudflare-dns.com/dns-query{?dns}"
        );

        settings.dns_provider = DnsProvider::Custom;
        settings.dns_custom_url = "http://insecure.example/dns".into();
        assert!(apply_doh_to_local_state(&dir, &settings).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
