use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const INTERNAL_SCHEME: &str = "mybrowser";
pub const UI_SCHEME: &str = "mybrowser-ui";
pub const INTERNAL_HOST: &str = "mybrowser.localhost";
pub const UI_HOST: &str = "mybrowser-ui.localhost";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InternalPage {
    NewTab,
    Bookmarks,
    History,
    Downloads,
    Extensions,
    Passwords,
    Workspaces,
    Reader,
    Profiles,
    Settings,
}

impl InternalPage {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::NewTab => "newtab",
            Self::Bookmarks => "bookmarks",
            Self::History => "history",
            Self::Downloads => "downloads",
            Self::Extensions => "extensions",
            Self::Passwords => "passwords",
            Self::Workspaces => "workspaces",
            Self::Reader => "reader",
            Self::Profiles => "profiles",
            Self::Settings => "settings",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().trim_matches('/').to_ascii_lowercase().as_str() {
            "" | "newtab" => Some(Self::NewTab),
            "bookmarks" => Some(Self::Bookmarks),
            "history" => Some(Self::History),
            "downloads" => Some(Self::Downloads),
            "extensions" => Some(Self::Extensions),
            "passwords" => Some(Self::Passwords),
            "workspaces" => Some(Self::Workspaces),
            "reader" => Some(Self::Reader),
            "profiles" => Some(Self::Profiles),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    pub fn display_url(self) -> String {
        format!("{INTERNAL_SCHEME}://{}", self.as_slug())
    }

    pub fn webview_url(self) -> String {
        format!("http://{INTERNAL_HOST}/{}", self.as_slug())
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::NewTab => "Tab Baru",
            Self::Bookmarks => "Bookmark",
            Self::History => "Riwayat",
            Self::Downloads => "Unduhan",
            Self::Extensions => "Ekstensi",
            Self::Passwords => "Sandi",
            Self::Workspaces => "Workspace",
            Self::Reader => "Mode Baca",
            Self::Profiles => "Pilih Profil",
            Self::Settings => "Pengaturan",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    Google,
    Brave,
    DuckDuckGo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DnsProvider {
    #[default]
    System,
    Cloudflare,
    Google,
    Quad9,
    OpenDns,
    OpenDnsFamily,
    AdGuard,
    Custom,
}

impl DnsProvider {
    pub fn template(self, custom_url: &str) -> Option<String> {
        match self {
            Self::System => None,
            Self::Cloudflare => Some("https://cloudflare-dns.com/dns-query{?dns}".into()),
            Self::Google => Some("https://dns.google/dns-query{?dns}".into()),
            Self::Quad9 => Some("https://dns.quad9.net/dns-query{?dns}".into()),
            Self::OpenDns => Some("https://doh.opendns.com/dns-query{?dns}".into()),
            Self::OpenDnsFamily => {
                Some("https://doh.familyshield.opendns.com/dns-query{?dns}".into())
            }
            Self::AdGuard => Some("https://dns.adguard-dns.com/dns-query{?dns}".into()),
            Self::Custom => {
                let trimmed = custom_url.trim();
                if trimmed.starts_with("https://") && !trimmed.contains(char::is_whitespace) {
                    Some(trimmed.to_string())
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DnsMode {
    #[default]
    Automatic,
    Secure,
}

impl DnsMode {
    pub fn as_chromium_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Secure => "secure",
        }
    }
}

impl SearchEngine {
    pub fn search_url(self, encoded_query: &str) -> String {
        match self {
            Self::Brave => format!("https://search.brave.com/search?q={encoded_query}"),
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded_query}"),
            Self::Google => format!("https://www.google.com/search?q={encoded_query}"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Brave => "Brave Search",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PopoverKind {
    #[default]
    None,
    Omnibox,
    Shields,
    Downloads,
    Extensions,
    Menu,
    TabCard,
    SidebarAdd,
    Find,
    TabMenu,
    Palette,
    Permission,
    Profiles,
    TabSearch,
    Media,
    ReadingList,
    Notes,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteCookieSummary {
    pub domain: String,
    pub cookie_count: usize,
    pub has_permission: bool,
    pub zoom_percent: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PermissionEntry {
    pub key: String,
    pub host: String,
    pub kind: String,
    pub label: String,
    pub state: String, // "allow" or "deny"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomSearchEngine {
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReaderArticle {
    pub title: String,
    pub byline: String,
    pub url: String,
    pub paragraphs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
    pub release_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabGroupSummary {
    pub id: u64,
    pub name: String,
    pub color: String,
    pub collapsed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionKind {
    Bookmark,
    History,
    Internal,
    Search,
    Url,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmniboxSuggestion {
    pub kind: SuggestionKind,
    pub title: String,
    pub url: String,
    pub display_url: String,
    #[serde(default)]
    pub favicon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub store_id: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub manifest_version: Option<u8>,
    #[serde(default)]
    pub popup_page: Option<String>,
    #[serde(default)]
    pub options_page: Option<String>,
    #[serde(default)]
    pub has_site_access: bool,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinnedExtensionItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkBarItem {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub favicon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SidebarItemView {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub favicon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabSummary {
    pub id: u64,
    pub title: String,
    pub display_url: String,
    #[serde(default)]
    pub favicon: Option<String>,
    pub loading: bool,
    pub is_private: bool,
    pub is_internal: bool,
    pub shields_enabled: bool,
    pub blocked_count: u64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub playing_audio: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub sleeping: bool,
    #[serde(default)]
    pub group_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveTabState {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub display_url: String,
    pub host: String,
    pub is_https: bool,
    pub is_http: bool,
    pub is_internal: bool,
    pub is_private: bool,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_bookmarked: bool,
    pub shields_enabled: bool,
    pub blocked_count: u64,
    pub zoom_percent: u32,
    #[serde(default)]
    pub webstore_ext_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSnapshot {
    pub tabs: Vec<TabSummary>,
    pub active_tab: Option<ActiveTabState>,
    pub bookmarks_bar: Vec<BookmarkBarItem>,
    pub show_bookmarks_bar: bool,
    pub theme_resolved: String, // "light" or "dark"
    pub popover: PopoverKind,
    pub total_blocked_lifetime: u64,
    pub active_downloads: usize,
    #[serde(default)]
    pub unread_download_done: bool,
    pub can_reopen_closed: bool,
    #[serde(default)]
    pub pinned_extensions: Vec<PinnedExtensionItem>,
    #[serde(default)]
    pub extension_busy: bool,
    #[serde(default)]
    pub groups: Vec<TabGroupSummary>,
    #[serde(default)]
    pub split_active: bool,
    #[serde(default)]
    pub split_secondary_id: Option<u64>,
    #[serde(default)]
    pub update_available: Option<UpdateInfo>,
    #[serde(default)]
    pub other_window_open: bool,
    #[serde(default)]
    pub active_profile: Option<ProfileMeta>,
    #[serde(default)]
    pub vertical_tabs: bool,
    #[serde(default)]
    pub vertical_tabs_collapsed: bool,
    #[serde(default)]
    pub media_active_count: usize,
    #[serde(default)]
    pub media_playing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShieldsPanelState {
    pub host: String,
    pub is_internal: bool,
    pub global_enabled: bool,
    pub site_enabled: bool,
    pub blocked_this_tab: u64,
    pub total_blocked_lifetime: u64,
    pub tracker_param_stripping: bool,
    pub https_upgrade: bool,
    pub cosmetic_filtering: bool,
    pub filter_status: String,
    pub last_filter_update: u64,
    pub recent_blocked: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiCommand {
    ChromeReady,
    SidebarReady,
    PopoverReady,
    PageReady {
        page: InternalPage,
    },
    NewTab {
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        private: bool,
    },
    CloseTab {
        id: u64,
    },
    SwitchTab {
        id: u64,
    },
    ReopenClosedTab,
    Navigate {
        input: String,
        #[serde(default)]
        new_tab: bool,
    },
    Back,
    Forward,
    Reload,
    Stop,
    ToggleBookmark,
    AddBookmark {
        title: String,
        url: String,
    },
    RemoveBookmark {
        url: String,
    },
    AddSidebarItem {
        title: String,
        url: String,
    },
    RemoveSidebarItem {
        url: String,
    },
    ShowSidebarAdd {
        anchor_y: f64,
    },
    DeleteHistoryItem {
        url: String,
    },
    ClearHistory,
    OpenDownload {
        id: u64,
    },
    RevealDownload {
        id: u64,
    },
    ClearDownloads,
    PauseDownload {
        id: u64,
    },
    ResumeDownload {
        id: u64,
    },
    CancelDownload {
        id: u64,
    },
    ImportBookmarks {
        source: String,
    },
    ClearBrowsingData {
        range: String,
        clear_history: bool,
        clear_site_data: bool,
    },
    PickCustomWallpaper,
    ResetCustomWallpaper,
    CheckForUpdates,
    InstallUpdate,
    ToggleVerticalTabs,
    ToggleVerticalTabsCollapse,
    VtabsReady,
    ToggleMediaPlayback {
        id: u64,
    },
    SetTabVolume {
        id: u64,
        volume: u8,
    },
    ResetSiteZoom {
        host: String,
    },
    ShowSidebarPanel {
        kind: PopoverKind,
        anchor_y: f64,
    },
    AddReadingItem {
        title: String,
        url: String,
    },
    ToggleReadingRead {
        id: u64,
    },
    RemoveReadingItem {
        id: u64,
    },
    SaveNotes {
        text: String,
    },
    LoadSiteData,
    DeleteSiteCookies {
        domain: String,
    },
    OpenFind,
    FindUpdate {
        query: String,
        #[serde(default)]
        case_sensitive: bool,
    },
    FindNext,
    FindPrev,
    FindClose,
    ShowTabMenu {
        id: u64,
        anchor_x: f64,
        anchor_width: f64,
        #[serde(default)]
        anchor_y: Option<f64>,
    },
    TogglePinTab {
        id: u64,
    },
    DuplicateTab {
        id: u64,
    },
    ToggleMuteTab {
        id: u64,
    },
    CloseOtherTabs {
        id: u64,
    },
    CloseTabsRight {
        id: u64,
    },
    MoveTab {
        id: u64,
        to_index: usize,
    },
    DetachTab {
        id: u64,
        #[serde(default)]
        screen_x: Option<f64>,
        #[serde(default)]
        screen_y: Option<f64>,
    },
    MergeTabToOtherWindow {
        id: u64,
    },
    CreateTabGroup {
        tab_id: u64,
        name: String,
        color: String,
    },
    AddTabToGroup {
        tab_id: u64,
        group_id: u64,
    },
    RemoveTabFromGroup {
        tab_id: u64,
    },
    ToggleGroupCollapse {
        group_id: u64,
    },
    OpenSplitView {
        tab_id: u64,
    },
    CloseSplitView,
    InstallExtensionFolder,
    InstallExtensionFromStore {
        input: String,
    },
    UpdateExtensions,
    RevealExtensionFolder {
        id: String,
    },
    TogglePinExtension {
        id: String,
    },
    OpenExtensionAction {
        id: String,
        #[serde(default)]
        anchor_x: Option<f64>,
        #[serde(default)]
        anchor_width: Option<f64>,
    },
    OpenExtensionOptions {
        id: String,
    },
    ToggleExtension {
        id: String,
        enabled: bool,
    },
    RemoveExtension {
        id: String,
    },
    ToggleShieldsForSite,
    UpdateSettings {
        #[serde(default)]
        theme: Option<ThemeMode>,
        #[serde(default)]
        search_engine: Option<SearchEngine>,
        #[serde(default)]
        restore_session: Option<bool>,
        #[serde(default)]
        show_bookmarks_bar: Option<bool>,
        #[serde(default)]
        shields_enabled: Option<bool>,
        #[serde(default)]
        tracker_param_stripping: Option<bool>,
        #[serde(default)]
        https_upgrade: Option<bool>,
        #[serde(default)]
        cosmetic_filtering: Option<bool>,
        #[serde(default)]
        custom_filter_url: Option<String>,
        #[serde(default)]
        homepage: Option<String>,
        #[serde(default)]
        dns_provider: Option<DnsProvider>,
        #[serde(default)]
        dns_mode: Option<DnsMode>,
        #[serde(default)]
        dns_custom_url: Option<String>,
        #[serde(default)]
        sleeping_tabs_enabled: Option<bool>,
        #[serde(default)]
        sleep_timeout_mins: Option<u64>,
        #[serde(default)]
        check_updates_on_start: Option<bool>,
        #[serde(default)]
        show_ntp_stats: Option<bool>,
        #[serde(default)]
        ask_download_location: Option<bool>,
        #[serde(default)]
        vertical_tabs: Option<bool>,
        #[serde(default)]
        vertical_tabs_collapsed: Option<bool>,
    },
    RefreshFilterLists,
    ShowPopover {
        kind: PopoverKind,
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        anchor_x: Option<f64>,
        #[serde(default)]
        anchor_width: Option<f64>,
    },
    HidePopover,
    HoverTab {
        id: u64,
        anchor_x: f64,
        anchor_width: f64,
        #[serde(default)]
        anchor_y: Option<f64>,
    },
    UnhoverTab {
        id: u64,
    },
    QueryOmnibox {
        query: String,
    },
    FocusOmnibox,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleDevTools,
    ToggleFullscreen,
    ToggleBookmarksBar,
    OpenInternal {
        page: InternalPage,
        #[serde(default)]
        new_tab: bool,
    },
    OpenPalette,
    OpenReaderMode,
    CaptureScreenshot,
    TogglePiP,
    ExportBookmarksHtml,
    SaveWorkspace {
        name: String,
    },
    OpenWorkspace {
        id: u64,
        #[serde(default)]
        replace: bool,
    },
    UpdateWorkspace {
        id: u64,
    },
    RenameWorkspace {
        id: u64,
        name: String,
    },
    DeleteWorkspace {
        id: u64,
    },
    AddPassword {
        site: String,
        username: String,
        password: String,
    },
    DeletePassword {
        id: u64,
    },
    SaveCustomSearchEngine {
        name: String,
        keyword: String,
        url_template: String,
    },
    DeleteCustomSearchEngine {
        keyword: String,
    },
    RunPaletteAction {
        action: String,
    },
    PrintPage,
    TranslatePage,
    CloseDuplicateTabs,
    AutoGroupTabsByDomain,
    RespondPermission {
        id: u64,
        allow: bool,
        remember: bool,
    },
    DeleteSitePermission {
        key: String,
    },
    GeneratePassword {
        length: u8,
        #[serde(default)]
        symbols: bool,
    },
    CreateProfile {
        #[serde(default)]
        name: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        open_now: bool,
    },
    QuickCreateProfile,
    LaunchProfile {
        id: String,
    },
    SelectProfileOnLaunch {
        id: String,
    },
    SetShowProfilePicker {
        enabled: bool,
    },
    DeleteProfile {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    NewTab,
    NewPrivateTab,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    SwitchTabIndex(usize),
    FocusOmnibox,
    TabSearch,
    Find,
    CommandPalette,
    ReaderMode,
    Screenshot,
    Print,
    Translate,
    Reload,
    Back,
    Forward,
    ToggleBookmark,
    OpenHistory,
    OpenDownloads,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleDevTools,
    ToggleFullscreen,
    ToggleBookmarksBar,
    Escape,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    UiCommandFromChrome(String),
    UiCommandFromVtabs(String),
    UiCommandFromDetachedChrome {
        win_hwnd: isize,
        raw: String,
    },
    UiCommandFromSidebar(String),
    UiCommandFromPopover(String),
    UiCommandFromInternal {
        tab_id: u64,
        raw: String,
    },
    TabTitleChanged {
        tab_id: u64,
        title: String,
    },
    TabFaviconChanged {
        tab_id: u64,
        host: String,
        data_uri: String,
    },
    TabSourceChanged {
        tab_id: u64,
        url: String,
    },
    TabHistoryChanged {
        tab_id: u64,
        can_go_back: bool,
        can_go_forward: bool,
    },
    TabNavigationStarted {
        tab_id: u64,
        url: String,
    },
    TabNavigationCompleted {
        tab_id: u64,
        url: String,
        success: bool,
    },
    TabMemoryUpdated {
        tab_id: u64,
        memory_bytes: u64,
        shared: bool,
    },
    TabAudioChanged {
        tab_id: u64,
        playing_audio: bool,
        muted: bool,
    },
    TabSuspendedChanged {
        tab_id: u64,
        sleeping: bool,
    },
    TabFullscreenChanged {
        tab_id: u64,
        is_fullscreen: bool,
    },
    MergeTabReceived {
        url: String,
        private: bool,
    },
    ExitApp,
    TabFindUpdated {
        tab_id: u64,
        active_index: i32,
        total: i32,
    },
    OpenUrlInNewTab {
        url: String,
        private: bool,
    },
    ShieldsBlocked {
        tab_id: u64,
        blocked_url: String,
    },
    DownloadStarted {
        id: u64,
        url: String,
        path: PathBuf,
        filename: String,
        total_bytes: u64,
    },
    DownloadProgress {
        id: u64,
        bytes_received: u64,
        total_bytes: u64,
        paused: bool,
        can_resume: bool,
    },
    DownloadCompleted {
        id: u64,
        url: String,
        path: Option<PathBuf>,
        success: bool,
        canceled: bool,
    },
    CheckSleepingTabs,
    UpdateCheckResult(Option<UpdateInfo>),
    UpdateDownloadProgress {
        pct: u32,
        text: String,
    },
    UpdateDownloadFailed(String),
    UpdateReadyToInstall(PathBuf),
    SiteCookiesLoaded(Vec<(String, usize)>),
    SiteCookiesDeleted {
        domain: String,
        deleted: usize,
    },
    ClearBrowsingDataDone(String),
    FilterListsUpdated {
        status: String,
        updated_at: u64,
        reload_from_cache: bool,
    },
    Shortcut(ShortcutAction),
    ReplenishSpareNewTab,
    ShieldsSnapshotLoaded {
        dat_bytes: Option<Vec<u8>>,
        resources_json: Option<String>,
        list_count: usize,
    },
    RestoreDeferredTabs(Vec<String>),
    WarmPopover,
    VerifyPopoverFocus,
    VerifyExtPopupFocus,
    RefreshExtensions,
    ExtensionsListed(Vec<ExtensionInfo>),
    ExtensionCrxReady {
        store_id: String,
        folder: PathBuf,
        replacing_id: Option<String>,
    },
    ExtensionInstalled {
        id: String,
        name: String,
        folder: String,
        store_id: Option<String>,
    },
    ExtensionRemoved {
        id: String,
    },
    ExtensionUpdateCheckDone {
        updated: usize,
        checked: usize,
        message: String,
    },
    ExtensionProgress(String),
    ExtensionActionResult {
        ok: bool,
        message: String,
    },
    ReaderArticleExtracted(ReaderArticle),
    ScreenshotCaptured {
        path: PathBuf,
        bytes: usize,
        url: String,
    },
    ScreenshotFailed(String),
    PermissionRequested {
        id: u64,
        host: String,
        kind: String,
        label: String,
    },
    PasswordGenerated(String),
    GoogleAccountDetected {
        name: Option<String>,
        email: Option<String>,
        avatar_url: Option<String>,
    },
    ProfileAvatarFetched {
        profile_id: String,
        avatar_url: String,
        data_uri: String,
    },
    RetryGoogleAccountSync(u64),
    EnsureWindowVisible,
}
