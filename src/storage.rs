use crate::events::{CustomSearchEngine, DnsMode, DnsProvider, SearchEngine, ThemeMode};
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
    pub wallpaper_file: PathBuf,
    pub workspaces_file: PathBuf,
    pub passwords_file: PathBuf,
    pub permissions_file: PathBuf,
    pub profiles_file: PathBuf,
    pub profiles_config_file: PathBuf,
    pub reading_list_file: PathBuf,
    pub notes_file: PathBuf,
    pub active_profile_id: String,
}

impl AppPaths {
    pub fn sanitize_profile_id(raw: &str) -> String {
        let mut out = String::new();
        for ch in raw.trim().to_ascii_lowercase().chars() {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                out.push(ch);
            } else if ch.is_whitespace() && !out.ends_with('-') {
                out.push('-');
            }
        }
        let cleaned = out.trim_matches('-').to_string();
        if cleaned.is_empty() {
            "default".to_string()
        } else {
            cleaned.chars().take(32).collect()
        }
    }

    pub fn base_root() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("mybrowser")
    }

    pub fn discover_for_profile(profile_id: &str) -> Self {
        let base_root = Self::base_root();
        let pid = Self::sanitize_profile_id(profile_id);
        let root = if pid == "default" {
            base_root.clone()
        } else {
            base_root.join("profiles").join(&pid)
        };
        let downloads_dir = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Downloads"))
            .unwrap_or_else(|| root.join("Downloads"));
        let mut paths = Self::from_root(root, downloads_dir);
        paths.profiles_file = base_root.join("profiles.json");
        paths.profiles_config_file = base_root.join("profiles_config.json");
        paths.active_profile_id = pid;
        paths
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
            wallpaper_file: root.join("wallpaper.dat"),
            workspaces_file: root.join("workspaces.json"),
            passwords_file: root.join("vault.dat"),
            permissions_file: root.join("permissions.json"),
            profiles_file: root.join("profiles.json"),
            profiles_config_file: root.join("profiles_config.json"),
            reading_list_file: root.join("reading_list.json"),
            notes_file: root.join("notes.txt"),
            active_profile_id: "default".to_string(),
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
    pub sleeping_tabs_enabled: bool,
    pub sleep_timeout_mins: u64,
    pub check_updates_on_start: bool,
    pub show_ntp_stats: bool,
    pub has_custom_wallpaper: bool,
    pub ask_download_location: bool,
    pub custom_search_engines: Vec<CustomSearchEngine>,
    pub vertical_tabs: bool,
    pub vertical_tabs_collapsed: bool,
    pub site_zoom: HashMap<String, f64>,
}

pub fn default_custom_search_engines() -> Vec<CustomSearchEngine> {
    vec![
        CustomSearchEngine {
            name: "YouTube".into(),
            keyword: "@yt".into(),
            url_template: "https://www.youtube.com/results?search_query=%s".into(),
        },
        CustomSearchEngine {
            name: "GitHub".into(),
            keyword: "@gh".into(),
            url_template: "https://github.com/search?q=%s".into(),
        },
        CustomSearchEngine {
            name: "Wikipedia".into(),
            keyword: "@wiki".into(),
            url_template: "https://id.wikipedia.org/w/index.php?search=%s".into(),
        },
    ]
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
            sleeping_tabs_enabled: true,
            sleep_timeout_mins: 15,
            check_updates_on_start: true,
            show_ntp_stats: true,
            has_custom_wallpaper: false,
            ask_download_location: true,
            custom_search_engines: default_custom_search_engines(),
            vertical_tabs: false,
            vertical_tabs_collapsed: false,
            site_zoom: HashMap::new(),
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
    Paused,
    Completed,
    Failed,
    Canceled,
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
    #[serde(default)]
    pub bytes_received: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub can_resume: bool,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    pub tabs: Vec<SessionTab>,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordEntry {
    pub id: u64,
    pub site: String,
    pub username: String,
    pub password: String,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilesConfig {
    pub show_on_startup: bool,
}

impl Default for ProfilesConfig {
    fn default() -> Self {
        Self {
            show_on_startup: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingItem {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub read: bool,
    pub added_at: u64,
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
    pub workspaces: Vec<Workspace>,
    pub passwords: Vec<PasswordEntry>,
    pub permissions: HashMap<String, String>,
    pub profiles: Vec<crate::events::ProfileMeta>,
    pub profiles_config: ProfilesConfig,
    pub reading_list: Vec<ReadingItem>,
    pub notes_text: String,
}

impl AppStore {
    pub fn load(paths: &AppPaths) -> Self {
        let mut profiles: Vec<crate::events::ProfileMeta> = load_json_or_default(&paths.profiles_file);
        for p in &mut profiles {
            if p.color.trim().is_empty() {
                p.color = "blue".into();
            }
            if let Some((head, tail)) = p.name.split_once(',') {
                let tail_l = tail.to_ascii_lowercase();
                if tail_l.contains("langganan")
                    || tail_l.contains("subscription")
                    || tail_l.contains("google one")
                    || tail_l.contains("member")
                {
                    let clean = head.trim();
                    if !clean.is_empty() {
                        p.name = clean.to_string();
                    }
                }
            }
        }
        if !profiles.iter().any(|p| p.id == "default") {
            profiles.insert(
                0,
                crate::events::ProfileMeta {
                    id: "default".into(),
                    name: "Default".into(),
                    color: "blue".into(),
                    email: None,
                    avatar: None,
                    avatar_url: None,
                },
            );
        }
        let mut downloads: Vec<DownloadRecord> = load_json_or_default(&paths.downloads_file);
        let orig_dl_len = downloads.len();
        // Remove failed/canceled Chrome Web Store CRX intercepts left from earlier versions.
        downloads.retain(|d| {
            !(d.filename.to_ascii_lowercase().ends_with(".crx")
                && d.status != DownloadStatus::Completed)
        });
        let mut dl_dirty = downloads.len() != orig_dl_len;
        // Reconcile any download stuck in InProgress/Paused from a previous run.
        for rec in &mut downloads {
            if matches!(rec.status, DownloadStatus::InProgress | DownloadStatus::Paused) {
                let p = Path::new(&rec.path);
                let disk_len = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                if p.is_file() && disk_len > 0 && (rec.total_bytes == 0 || disk_len >= rec.total_bytes) {
                    rec.status = DownloadStatus::Completed;
                    rec.bytes_received = disk_len;
                    rec.total_bytes = rec.total_bytes.max(disk_len);
                    rec.can_resume = false;
                    rec.completed_at = Some(now_unix_secs());
                } else {
                    rec.status = DownloadStatus::Failed;
                    rec.can_resume = false;
                }
                dl_dirty = true;
            }
        }
        if dl_dirty {
            let _ = save_json_atomic(&paths.downloads_file, &downloads);
        }

        Self {
            settings: load_json_or_default(&paths.settings_file),
            bookmarks: load_json_or_default(&paths.bookmarks_file),
            history: load_json_or_default(&paths.history_file),
            downloads,
            session: load_json_or_default(&paths.session_file),
            favicons: load_json_or_default(&paths.favicons_file),
            extensions: load_json_or_default(&paths.extensions_file),
            workspaces: load_json_or_default(&paths.workspaces_file),
            passwords: load_encrypted_passwords(&paths.passwords_file),
            permissions: load_json_or_default(&paths.permissions_file),
            profiles,
            profiles_config: load_json_or_default(&paths.profiles_config_file),
            reading_list: load_json_or_default(&paths.reading_list_file),
            notes_text: fs::read_to_string(&paths.notes_file).unwrap_or_default(),
        }
    }

    pub fn save_reading_list(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.reading_list_file, &self.reading_list)
    }

    pub fn next_reading_id(&self) -> u64 {
        self.reading_list.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }

    pub fn save_notes(&self, paths: &AppPaths) -> std::io::Result<()> {
        let tmp_path = paths
            .notes_file
            .with_file_name(format!(".notes.tmp.{}", std::process::id()));
        if let Some(parent) = paths.notes_file.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(self.notes_text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp_path, &paths.notes_file)
    }

    pub fn save_profiles_config(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.profiles_config_file, &self.profiles_config)
    }

    pub fn save_permissions(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.permissions_file, &self.permissions)
    }

    pub fn save_profiles(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.profiles_file, &self.profiles)
    }

    pub fn reload_profiles(&mut self, paths: &AppPaths) {
        let mut profiles: Vec<crate::events::ProfileMeta> = load_json_or_default(&paths.profiles_file);
        for p in &mut profiles {
            if p.color.trim().is_empty() {
                p.color = "blue".into();
            }
            if let Some((head, tail)) = p.name.split_once(',') {
                let tail_l = tail.to_ascii_lowercase();
                if tail_l.contains("langganan")
                    || tail_l.contains("subscription")
                    || tail_l.contains("google one")
                    || tail_l.contains("member")
                {
                    let clean = head.trim();
                    if !clean.is_empty() {
                        p.name = clean.to_string();
                    }
                }
            }
        }
        if !profiles.iter().any(|p| p.id == "default") {
            profiles.insert(
                0,
                crate::events::ProfileMeta {
                    id: "default".into(),
                    name: "Default".into(),
                    color: "blue".into(),
                    email: None,
                    avatar: None,
                    avatar_url: None,
                },
            );
        }
        self.profiles = profiles;
    }

    pub fn next_profile_name(&self) -> (String, String) {
        let mut n = 1usize;
        loop {
            let id = format!("profile-{n}");
            if !self.profiles.iter().any(|p| p.id == id) {
                return (id, format!("Profile {n}"));
            }
            n += 1;
        }
    }

    pub fn save_workspaces(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_json_atomic(&paths.workspaces_file, &self.workspaces)
    }

    pub fn next_workspace_id(&self) -> u64 {
        self.workspaces.iter().map(|w| w.id).max().unwrap_or(0) + 1
    }

    pub fn save_passwords(&self, paths: &AppPaths) -> std::io::Result<()> {
        save_encrypted_passwords(&paths.passwords_file, &self.passwords)
    }

    pub fn next_password_id(&self) -> u64 {
        self.passwords.iter().map(|p| p.id).max().unwrap_or(0) + 1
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

    pub fn finish_download(&mut self, id: u64, path: Option<PathBuf>, success: bool, canceled: bool) {
        if let Some(rec) = self.downloads.iter_mut().find(|d| d.id == id) {
            rec.status = if canceled {
                DownloadStatus::Canceled
            } else if success {
                DownloadStatus::Completed
            } else {
                DownloadStatus::Failed
            };
            rec.can_resume = false;
            if let Some(p) = path {
                rec.path = p.to_string_lossy().into_owned();
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    rec.filename = name.to_string();
                }
            }
            if success && rec.total_bytes > 0 {
                rec.bytes_received = rec.total_bytes;
            }
            rec.completed_at = Some(now_unix_secs());
        }
    }

    pub fn clear_finished_downloads(&mut self) {
        self.downloads.retain(|d| {
            matches!(d.status, DownloadStatus::InProgress | DownloadStatus::Paused)
        });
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

#[cfg(target_os = "windows")]
fn dpapi_protect(plain: &[u8]) -> std::io::Result<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };
    use windows::core::PCWSTR;

    let mut in_buf = plain.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_buf.len() as u32,
        pbData: in_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    let desc: Vec<u16> = "MyBrowserVault\0".encode_utf16().collect();
    unsafe {
        CryptProtectData(
            &in_blob,
            PCWSTR(desc.as_ptr()),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("DPAPI encrypt: {e}")))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let encrypted = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        Ok(encrypted)
    }
}

#[cfg(target_os = "windows")]
fn dpapi_unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    let mut in_buf = cipher.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_buf.len() as u32,
        pbData: in_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .ok()?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let plain = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        Some(plain)
    }
}

#[cfg(not(target_os = "windows"))]
fn dpapi_protect(plain: &[u8]) -> std::io::Result<Vec<u8>> {
    Ok(plain.to_vec())
}

#[cfg(not(target_os = "windows"))]
fn dpapi_unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
    Some(cipher.to_vec())
}

pub fn load_encrypted_passwords(path: &Path) -> Vec<PasswordEntry> {
    let Ok(cipher) = fs::read(path) else {
        return Vec::new();
    };
    if cipher.is_empty() {
        return Vec::new();
    }
    let Some(plain) = dpapi_unprotect(&cipher) else {
        return Vec::new();
    };
    serde_json::from_slice(&plain).unwrap_or_default()
}

pub fn save_encrypted_passwords(path: &Path, items: &[PasswordEntry]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let plain = serde_json::to_vec(items)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let cipher = dpapi_protect(&plain)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("vault.dat");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    let mut file = fs::File::create(&tmp_path)?;
    file.write_all(&cipher)?;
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

        assert_eq!(
            DnsProvider::OpenDns.template("").as_deref(),
            Some("https://doh.opendns.com/dns-query{?dns}")
        );
        assert_eq!(
            DnsProvider::OpenDnsFamily.template("").as_deref(),
            Some("https://doh.familyshield.opendns.com/dns-query{?dns}")
        );

        settings.dns_provider = DnsProvider::Custom;
        settings.dns_custom_url = "http://insecure.example/dns".into();
        assert!(apply_doh_to_local_state(&dir, &settings).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dpapi_vault_roundtrip() {
        let dir = temp_test_dir("vault");
        let file = dir.join("vault.dat");
        let entries = vec![PasswordEntry {
            id: 1,
            site: "https://example.com".into(),
            username: "budi".into(),
            password: "rahasia-super-aman".into(),
            updated_at: 100,
        }];
        save_encrypted_passwords(&file, &entries).unwrap();
        let raw = fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("rahasia-super-aman"));
        let loaded = load_encrypted_passwords(&file);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].password, "rahasia-super-aman");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitizes_profile_ids() {
        assert_eq!(AppPaths::sanitize_profile_id("  Kerja 2026! "), "kerja-2026");
        assert_eq!(AppPaths::sanitize_profile_id("///"), "default");
        assert_eq!(AppPaths::sanitize_profile_id("Kuliah_TI"), "kuliah_ti");
        let mut store = AppStore::default();
        assert_eq!(store.next_profile_name(), ("profile-1".into(), "Profile 1".into()));
        store.profiles.push(crate::events::ProfileMeta {
            id: "profile-1".into(),
            name: "Budi".into(),
            color: "emerald".into(),
            email: None,
            avatar: None,
            avatar_url: None,
        });
        assert_eq!(store.next_profile_name(), ("profile-2".into(), "Profile 2".into()));
    }
}
