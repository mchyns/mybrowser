use crate::downloads::{open_file, reveal_in_explorer};
use crate::events::{
    ActiveTabState, AppEvent, BookmarkBarItem, BrowserSnapshot, ExtensionInfo, InternalPage,
    PinnedExtensionItem, PopoverKind, ShieldsPanelState, ShortcutAction, SidebarItemView,
    ThemeMode, UI_SCHEME, UiCommand,
};
use crate::extensions::{
    CRX_PROD_VERSION_FALLBACK, detect_webstore_id_from_url, download_and_extract_webstore,
    extract_extension_id, read_extension_metadata, remove_managed_folder,
};
use crate::omnibox::{build_suggestions, display_url, extract_host, is_ui_url, parse_internal_url, resolve_input};
use crate::protocols::handle_ui_request;
use crate::shields::ShieldsEngine;
use crate::storage::{
    AppPaths, AppStore, DownloadRecord, DownloadStatus, SessionState, SessionTab, SidebarItem,
    StoredExtensionMeta, apply_doh_to_local_state, now_unix_secs,
};
use crate::tabs::{TabCreateParams, TabManager, content_bounds};
use crate::webview_win::{
    SharedShields, ShieldsRuntimeConfig, add_extension_folder, attach_shortcut_hook,
    get_profile7, get_webview2_version, go_back, go_forward, hide_window,
    is_cursor_inside_screen_rect, is_window_or_child_active, list_extensions, open_devtools,
    pick_extension_folder, query_tab_memory_usage, reload, remove_extension,
    replace_extension_folder, set_extension_enabled, set_memory_usage_low,
    set_preferred_color_scheme, set_zoom_factor, show_window_no_activate, show_window_top, stop,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Fullscreen, Icon, Theme, Window, WindowBuilder};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const CHROME_HEIGHT_BASE: f64 = 90.0;
const BOOKMARKS_BAR_HEIGHT: f64 = 32.0;
const SIDEBAR_WIDTH: f64 = 42.0;

pub fn run() -> Result<(), String> {
    let paths = AppPaths::discover();
    paths
        .ensure_dirs()
        .map_err(|e| format!("Gagal menyiapkan direktori data di {}: {e}", paths.root.display()))?;

    let store = AppStore::load(&paths);
    // Start with lightweight baseline (<1ms) so the window appears immediately.
    // Full EasyList/uBO/Brave snapshot deserializes right after first paint.
    let shields_engine = ShieldsEngine::new_baseline(store.settings.last_filter_update);
    let shields_config = ShieldsRuntimeConfig {
        global_enabled: store.settings.shields_enabled,
        tracker_param_stripping: store.settings.tracker_param_stripping,
        https_upgrade: store.settings.https_upgrade,
        cosmetic_filtering: store.settings.cosmetic_filtering,
        disabled_hosts: store.settings.disabled_hosts.clone(),
    };
    let shared_shields = SharedShields::new(shields_engine, shields_config);

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let app_icon = Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok();

    let main_window = WindowBuilder::new()
        .with_title("MyBrowser")
        .with_window_icon(app_icon.clone())
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(620.0, 420.0))
        .build(&event_loop)
        .map_err(|e| format!("Gagal membuat window utama: {e}"))?;

    let scale = main_window.scale_factor();
    let init_logical = main_window.inner_size().to_logical::<f64>(scale);

    // Apply Secure DNS (DoH) into EBWebView\Local State BEFORE creating WebContext.
    if let Err(err) = apply_doh_to_local_state(&paths.profile_dir, &store.settings) {
        eprintln!("mybrowser dns warning: {err}");
    }

    // Single shared WebContext (1 WebView2 Browser Manager + 1 GPU + 1 Network Service),
    // with separate WebView2 profile names isolating cookies/storage per trust zone.
    let mut web_context = WebContext::new(Some(paths.profile_dir.clone()));

    let sys_theme = main_window.theme();
    let is_dark_init = match store.settings.theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => sys_theme == Theme::Dark,
    };
    let init_bg = if is_dark_init {
        (14, 19, 29, 255)
    } else {
        (230, 236, 245, 255)
    };

    let chrome_webview = build_chrome_webview(
        &main_window,
        init_logical.width,
        if store.settings.show_bookmarks_bar {
            CHROME_HEIGHT_BASE + BOOKMARKS_BAR_HEIGHT
        } else {
            CHROME_HEIGHT_BASE
        },
        init_bg,
        &mut web_context,
        proxy.clone(),
    )?;

    let init_chrome_h = if store.settings.show_bookmarks_bar {
        CHROME_HEIGHT_BASE + BOOKMARKS_BAR_HEIGHT
    } else {
        CHROME_HEIGHT_BASE
    };
    let sidebar_webview = build_sidebar_webview(
        &main_window,
        init_logical.width,
        init_logical.height,
        init_chrome_h,
        init_bg,
        &mut web_context,
        proxy.clone(),
    )?;

    let main_hwnd = main_window.hwnd();
    let popover_window = WindowBuilder::new()
        .with_title("MyBrowser Popover")
        .with_window_icon(app_icon.clone())
        .with_decorations(false)
        .with_visible(false)
        .with_transparent(false)
        .with_skip_taskbar(true)
        .with_owner_window(main_hwnd)
        .with_inner_size(LogicalSize::new(360.0, 260.0))
        .build(&event_loop)
        .map_err(|e| format!("Gagal membuat window popover: {e}"))?;

    let ext_popup_window = WindowBuilder::new()
        .with_title("MyBrowser Extension")
        .with_window_icon(app_icon)
        .with_decorations(false)
        .with_visible(false)
        .with_transparent(false)
        .with_skip_taskbar(true)
        .with_owner_window(main_hwnd)
        .with_inner_size(LogicalSize::new(380.0, 520.0))
        .build(&event_loop)
        .map_err(|e| format!("Gagal membuat window popup ekstensi: {e}"))?;

    let next_download_id = Arc::new(AtomicU64::new(store.next_download_id()));
    let mut tabs = TabManager::new();
    let c_bounds = content_bounds(init_logical.width, init_logical.height, init_chrome_h, SIDEBAR_WIDTH);

    // Restore prior session if enabled, otherwise open homepage/newtab.
    let initial_tabs: Vec<String> = if store.settings.restore_session && !store.session.tabs.is_empty()
    {
        store.session.tabs.iter().map(|t| t.url.clone()).collect()
    } else {
        vec![resolve_input(&store.settings.homepage, store.settings.search_engine)]
    };

    let restore_active_idx = store
        .session
        .active_index
        .min(initial_tabs.len().saturating_sub(1));

    // Only build the ACTIVE tab synchronously on startup; defer background tabs so window opens fast.
    let active_url = initial_tabs[restore_active_idx].clone();
    let mut deferred_urls = Vec::new();
    for (idx, url) in initial_tabs.into_iter().enumerate() {
        if idx != restore_active_idx {
            deferred_urls.push(url);
        }
    }

    match tabs.create_tab(TabCreateParams {
        window: &main_window,
        bounds: c_bounds,
        url: active_url.clone(),
        is_private: false,
        web_context: &mut web_context,
        proxy: proxy.clone(),
        shields: shared_shields.clone(),
        downloads_dir: paths.downloads_dir.clone(),
        next_download_id: next_download_id.clone(),
    }) {
        Ok((id, _)) => {
            if let Some(host) = extract_host(&active_url) {
                if let Some(fav) = store.favicons.get(&host).cloned() {
                    if let Some(t) = tabs.tab_mut(id) {
                        t.favicon = Some(fav);
                    }
                }
            }
        }
        Err(err) => eprintln!("mybrowser: failed to create initial tab: {err}"),
    }

    let auto_update_filters = store.settings.shields_enabled
        && ShieldsEngine::needs_auto_update(
            &paths.shields_cache_dir,
            store.settings.last_filter_update,
        );

    let mut state = BrowserState {
        paths,
        store,
        shields: shared_shields,
        tabs,
        main_window,
        chrome_webview,
        sidebar_webview,
        popover_window,
        popover_webview: None,
        ext_popup_window,
        ext_popup_webview: None,
        ext_popup_open: false,
        ext_popup_opened_at: None,
        last_ext_popup_closed: None,
        ext_popup_active_id: None,
        web_context,
        proxy,
        next_download_id,
        popover: PopoverKind::None,
        popover_anchor: (0.0, 0.0),
        popover_opened_at: None,
        last_popover_closed: None,
        hovered_tab: None,
        sidebar_add_anchor_y: 160.0,
        tab_memory_cache: HashMap::new(),
        omnibox_query: String::new(),
        is_fullscreen: false,
        system_theme: Theme::Light,
        filter_refresh_in_flight: false,
        dirty_blocked_saves: 0,
        extensions: Vec::new(),
        extension_feedback: String::new(),
        extension_busy: false,
        dns_feedback: String::new(),
        webview2_version: get_webview2_version()
            .unwrap_or_else(|| CRX_PROD_VERSION_FALLBACK.to_string()),
        ext_profile_host: None,
    };
    state.system_theme = state.main_window.theme();
    state.sync_theme_to_webviews();
    state.sync_chrome();
    state.sync_sidebar();

    // Hydrate full EasyList/uBO/Brave snapshot off the critical startup path.
    {
        let cache_dir = state.paths.shields_cache_dir.clone();
        let proxy_s = state.proxy.clone();
        std::thread::spawn(move || {
            let (dat_bytes, resources_json, list_count) =
                ShieldsEngine::read_cache_payload(&cache_dir);
            let _ = proxy_s.send_event(AppEvent::ShieldsSnapshotLoaded {
                dat_bytes,
                resources_json,
                list_count,
            });
        });
    }

    // Defer background tabs, popover warming, and spare newtab so first frame stays silky smooth.
    {
        let proxy_d = state.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(160));
            if !deferred_urls.is_empty() {
                let _ = proxy_d.send_event(AppEvent::RestoreDeferredTabs(deferred_urls));
            }
            std::thread::sleep(Duration::from_millis(120));
            let _ = proxy_d.send_event(AppEvent::WarmPopover);
            std::thread::sleep(Duration::from_millis(80));
            let _ = proxy_d.send_event(AppEvent::RefreshExtensions);
            std::thread::sleep(Duration::from_millis(120));
            let _ = proxy_d.send_event(AppEvent::ReplenishSpareNewTab);
        });
    }

    if auto_update_filters {
        state.start_filter_refresh();
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id,
                event: win_event,
                ..
            } => {
                if window_id == state.main_window.id() {
                    match win_event {
                        WindowEvent::CloseRequested => {
                            state.persist_session();
                            let _ = state.store.save_settings(&state.paths);
                            *control_flow = ControlFlow::Exit;
                        }
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                            state.relayout();
                            if state.popover != PopoverKind::None {
                                state.position_popover();
                            }
                        }
                        WindowEvent::Moved(_) => {
                            if state.popover != PopoverKind::None {
                                state.hide_popover();
                            }
                            if state.ext_popup_open {
                                state.hide_ext_popup();
                            }
                        }
                        WindowEvent::Focused(true) => {
                            if state.popover == PopoverKind::TabCard {
                                state.hide_popover();
                            } else if state.popover != PopoverKind::None
                                && state.popover != PopoverKind::Omnibox
                            {
                                let just_opened = state
                                    .popover_opened_at
                                    .map(|t| t.elapsed() < Duration::from_millis(180))
                                    .unwrap_or(false);
                                if !just_opened {
                                    state.hide_popover();
                                }
                            }
                            if state.ext_popup_open {
                                let just_opened = state
                                    .ext_popup_opened_at
                                    .map(|t| t.elapsed() < Duration::from_millis(180))
                                    .unwrap_or(false);
                                if !just_opened {
                                    state.hide_ext_popup();
                                }
                            }
                        }
                        WindowEvent::Focused(false) => {
                            if state.popover == PopoverKind::TabCard {
                                state.hide_popover();
                            }
                        }
                        WindowEvent::ThemeChanged(new_theme) => {
                            state.system_theme = new_theme;
                            state.sync_chrome();
                            state.sync_sidebar();
                            state.sync_active_internal_page();
                            if state.popover != PopoverKind::None {
                                state.sync_popover();
                            }
                        }
                        _ => {}
                    }
                } else if window_id == state.popover_window.id() {
                    match win_event {
                        WindowEvent::Focused(false) if state.popover != PopoverKind::Omnibox => {
                            // Defer check by 20ms so Win32 finishes updating GetForegroundWindow()
                            // after a click outside (including into cross-process WebView2 pages
                            // like YouTube or chrome toolbar), without closing on clicks inside
                            // the popover's own child WebView2 HWND.
                            let proxy_chk = state.proxy.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(20));
                                let _ = proxy_chk.send_event(AppEvent::VerifyPopoverFocus);
                            });
                        }
                        WindowEvent::CloseRequested => {
                            state.hide_popover();
                        }
                        _ => {}
                    }
                } else if window_id == state.ext_popup_window.id() {
                    match win_event {
                        WindowEvent::Focused(false) if state.ext_popup_open => {
                            let proxy_chk = state.proxy.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_millis(20));
                                let _ = proxy_chk.send_event(AppEvent::VerifyExtPopupFocus);
                            });
                        }
                        WindowEvent::CloseRequested => {
                            state.hide_ext_popup();
                        }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(app_event) => {
                state.handle_event(app_event);
            }
            _ => {}
        }
    });
}

struct BrowserState {
    paths: AppPaths,
    store: AppStore,
    shields: SharedShields,
    tabs: TabManager,
    main_window: Window,
    chrome_webview: WebView,
    sidebar_webview: WebView,
    popover_window: Window,
    popover_webview: Option<WebView>,
    ext_popup_window: Window,
    ext_popup_webview: Option<WebView>,
    ext_popup_open: bool,
    ext_popup_opened_at: Option<Instant>,
    last_ext_popup_closed: Option<(String, Instant)>,
    ext_popup_active_id: Option<String>,
    web_context: WebContext,
    proxy: EventLoopProxy<AppEvent>,
    next_download_id: Arc<AtomicU64>,
    popover: PopoverKind,
    popover_anchor: (f64, f64),
    popover_opened_at: Option<Instant>,
    last_popover_closed: Option<(PopoverKind, Instant)>,
    hovered_tab: Option<(u64, f64, f64)>,
    sidebar_add_anchor_y: f64,
    tab_memory_cache: HashMap<u64, (u64, bool)>,
    omnibox_query: String,
    is_fullscreen: bool,
    system_theme: Theme,
    filter_refresh_in_flight: bool,
    dirty_blocked_saves: u64,
    extensions: Vec<ExtensionInfo>,
    extension_feedback: String,
    extension_busy: bool,
    dns_feedback: String,
    webview2_version: String,
    ext_profile_host: Option<WebView>,
}

impl BrowserState {
    fn resolved_theme(&self) -> &'static str {
        match self.store.settings.theme {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
            ThemeMode::System => match self.system_theme {
                Theme::Dark => "dark",
                _ => "light",
            },
        }
    }

    fn chrome_height(&self) -> f64 {
        if self.store.settings.show_bookmarks_bar {
            CHROME_HEIGHT_BASE + BOOKMARKS_BAR_HEIGHT
        } else {
            CHROME_HEIGHT_BASE
        }
    }

    fn sidebar_width(&self) -> f64 {
        if self.is_fullscreen { 0.0 } else { SIDEBAR_WIDTH }
    }

    fn current_content_bounds(&self) -> Rect {
        let scale = self.main_window.scale_factor();
        let size = self.main_window.inner_size().to_logical::<f64>(scale);
        let chrome_h = if self.is_fullscreen {
            0.0
        } else {
            self.chrome_height()
        };
        content_bounds(size.width, size.height, chrome_h, self.sidebar_width())
    }

    fn relayout(&self) {
        let scale = self.main_window.scale_factor();
        let size = self.main_window.inner_size().to_logical::<f64>(scale);
        let bar_h = self.chrome_height();
        let chrome_h = if self.is_fullscreen { 0.0 } else { bar_h };
        let sb_w = self.sidebar_width();
        let _ = self.chrome_webview.set_visible(!self.is_fullscreen);
        let _ = self.sidebar_webview.set_visible(!self.is_fullscreen);
        if !self.is_fullscreen {
            let _ = self.chrome_webview.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(size.width.max(1.0), bar_h).into(),
            });
            let _ = self.sidebar_webview.set_bounds(Rect {
                position: LogicalPosition::new((size.width - sb_w).max(0.0), bar_h).into(),
                size: LogicalSize::new(sb_w, (size.height - bar_h).max(1.0)).into(),
            });
        }
        self.tabs
            .resize_all(content_bounds(size.width, size.height, chrome_h, sb_w));
    }

    fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::UiCommandFromChrome(raw)
            | AppEvent::UiCommandFromSidebar(raw)
            | AppEvent::UiCommandFromPopover(raw) => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&raw) {
                    self.handle_command(cmd, None);
                }
            }
            AppEvent::UiCommandFromInternal { tab_id, raw } => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&raw) {
                    self.handle_command(cmd, Some(tab_id));
                }
            }
            AppEvent::TabTitleChanged { tab_id, title } => {
                let mut url_for_history = None;
                let mut is_private = false;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.title = title.clone();
                    if !tab.is_internal {
                        url_for_history = Some(tab.url.clone());
                        is_private = tab.is_private;
                    }
                }
                if !is_private {
                    if let Some(url) = url_for_history {
                        if self.store.update_history_title(&url, &title) {
                            let _ = self.store.save_history(&self.paths);
                        }
                    }
                }
                self.sync_chrome();
                self.persist_session();
            }
            AppEvent::TabFaviconChanged {
                tab_id,
                host,
                data_uri,
            } => {
                let mut is_private = false;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.favicon = Some(data_uri.clone());
                    is_private = tab.is_private;
                }
                if !is_private && !host.is_empty() {
                    if self.store.set_favicon(&host, data_uri) {
                        let _ = self.store.save_favicons(&self.paths);
                        self.sync_sidebar();
                        self.sync_internal_pages_matching(InternalPage::NewTab);
                        self.sync_internal_pages_matching(InternalPage::Bookmarks);
                        self.sync_internal_pages_matching(InternalPage::History);
                    }
                }
                self.sync_chrome();
            }
            AppEvent::TabSourceChanged { tab_id, url } => {
                let cached = extract_host(&url)
                    .and_then(|h| self.store.favicons.get(&h).cloned());
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    let prev_host = extract_host(&tab.url);
                    let next_host = extract_host(&url);
                    if prev_host != next_host {
                        tab.favicon = cached;
                    }
                    tab.url = url;
                }
                self.sync_chrome();
                self.sync_sidebar();
            }
            AppEvent::TabHistoryChanged {
                tab_id,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                }
                self.sync_chrome();
            }
            AppEvent::TabNavigationStarted { tab_id, url } => {
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.url = url;
                    tab.loading = true;
                    tab.reset_blocked();
                }
                if self.tabs.active_id() == Some(tab_id) {
                    if self.popover == PopoverKind::Omnibox || self.popover == PopoverKind::TabCard {
                        self.hide_popover();
                    } else if self.popover == PopoverKind::Shields {
                        self.sync_popover();
                    }
                }
                self.sync_chrome();
            }
            AppEvent::TabNavigationCompleted {
                tab_id,
                url,
                success,
            } => {
                let mut record_info = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.url = url.clone();
                    tab.loading = false;
                    if success && !tab.is_internal && !tab.is_private {
                        record_info = Some((url, tab.title.clone()));
                    }
                }
                if let Some((u, title)) = record_info {
                    self.store.record_history(&u, &title);
                    let _ = self.store.save_history(&self.paths);
                    self.persist_session();
                }
                self.sync_chrome();
                if self.popover == PopoverKind::Shields && self.tabs.active_id() == Some(tab_id) {
                    self.sync_popover();
                }
            }
            AppEvent::TabMemoryUpdated {
                tab_id,
                memory_bytes,
                shared,
            } => {
                self.tab_memory_cache.insert(tab_id, (memory_bytes, shared));
                if self.popover == PopoverKind::TabCard
                    && self.hovered_tab.map(|(t, _, _)| t) == Some(tab_id)
                {
                    self.sync_popover();
                }
            }
            AppEvent::OpenUrlInNewTab { url, private } => {
                let resolved = resolve_input(&url, self.store.settings.search_engine);
                self.open_new_tab(resolved, private);
            }
            AppEvent::ShieldsBlocked {
                tab_id,
                blocked_url,
            } => {
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.record_blocked(blocked_url);
                }
                self.store.settings.total_blocked_lifetime =
                    self.store.settings.total_blocked_lifetime.saturating_add(1);
                self.dirty_blocked_saves += 1;
                if self.dirty_blocked_saves >= 10 {
                    self.dirty_blocked_saves = 0;
                    let _ = self.store.save_settings(&self.paths);
                }
                if self.tabs.active_id() == Some(tab_id) {
                    let count = self.tabs.tab(tab_id).map(|t| t.blocked_count).unwrap_or(0);
                    let _ = self.chrome_webview.evaluate_script(&format!(
                        "window.__aegisShieldsCount && window.__aegisShieldsCount({count});"
                    ));
                    if self.popover == PopoverKind::Shields {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::DownloadStarted {
                id,
                url,
                path,
                filename,
            } => {
                self.store.push_download(DownloadRecord {
                    id,
                    filename,
                    url,
                    path: path.to_string_lossy().into_owned(),
                    status: DownloadStatus::InProgress,
                    started_at: now_unix_secs(),
                    completed_at: None,
                });
                let _ = self.store.save_downloads(&self.paths);
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Downloads);
                if self.popover == PopoverKind::Downloads {
                    self.sync_popover();
                }
            }
            AppEvent::DownloadCompleted {
                url,
                path,
                success,
            } => {
                let target_id = path
                    .as_ref()
                    .and_then(|p| {
                        let ps = p.to_string_lossy();
                        self.store
                            .downloads
                            .iter()
                            .find(|d| d.path == ps.as_ref() && d.status == DownloadStatus::InProgress)
                            .map(|d| d.id)
                    })
                    .or_else(|| {
                        self.store
                            .downloads
                            .iter()
                            .find(|d| d.url == url && d.status == DownloadStatus::InProgress)
                            .map(|d| d.id)
                    });
                if let Some(id) = target_id {
                    self.store.finish_download(id, path, success);
                    let _ = self.store.save_downloads(&self.paths);
                }
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Downloads);
                if self.popover == PopoverKind::Downloads {
                    self.sync_popover();
                }
            }
            AppEvent::FilterListsUpdated {
                status,
                updated_at,
                reload_from_cache,
            } => {
                self.filter_refresh_in_flight = false;
                if updated_at > 0 {
                    self.store.settings.last_filter_update = updated_at;
                    let _ = self.store.save_settings(&self.paths);
                }
                if reload_from_cache {
                    let mut rebuilt = ShieldsEngine::load_with_cache(
                        &self.paths.shields_cache_dir,
                        updated_at,
                    );
                    rebuilt.filter_status = status;
                    *self.shields.engine.borrow_mut() = rebuilt;
                } else {
                    self.shields.engine.borrow_mut().filter_status = status;
                }
                self.sync_internal_pages_matching(InternalPage::Settings);
                if self.popover == PopoverKind::Shields {
                    self.sync_popover();
                }
            }
            AppEvent::Shortcut(action) => {
                self.handle_shortcut(action);
            }
            AppEvent::ReplenishSpareNewTab => {
                if !self.tabs.has_spare_newtab() {
                    let bounds = self.current_content_bounds();
                    self.tabs.warm_spare_newtab(
                        &self.main_window,
                        bounds,
                        &mut self.web_context,
                        self.proxy.clone(),
                        self.shields.clone(),
                        self.paths.downloads_dir.clone(),
                        self.next_download_id.clone(),
                    );
                }
            }
            AppEvent::ShieldsSnapshotLoaded {
                dat_bytes,
                resources_json,
                list_count,
            } => {
                let hydrated = dat_bytes
                    .as_deref()
                    .and_then(|bytes| {
                        ShieldsEngine::try_from_snapshot(
                            bytes,
                            resources_json.as_deref(),
                            list_count,
                            self.store.settings.last_filter_update,
                        )
                    })
                    .unwrap_or_else(|| {
                        ShieldsEngine::load_with_cache(
                            &self.paths.shields_cache_dir,
                            self.store.settings.last_filter_update,
                        )
                    });
                *self.shields.engine.borrow_mut() = hydrated;
                self.sync_internal_pages_matching(InternalPage::NewTab);
                self.sync_internal_pages_matching(InternalPage::Settings);
                if self.popover == PopoverKind::Shields {
                    self.sync_popover();
                }
            }
            AppEvent::RestoreDeferredTabs(urls) => {
                let bounds = self.current_content_bounds();
                for url in urls {
                    match self.tabs.create_background_tab(TabCreateParams {
                        window: &self.main_window,
                        bounds,
                        url: url.clone(),
                        is_private: false,
                        web_context: &mut self.web_context,
                        proxy: self.proxy.clone(),
                        shields: self.shields.clone(),
                        downloads_dir: self.paths.downloads_dir.clone(),
                        next_download_id: self.next_download_id.clone(),
                    }) {
                        Ok(id) => {
                            if let Some(host) = extract_host(&url) {
                                if let Some(fav) = self.store.favicons.get(&host).cloned() {
                                    if let Some(t) = self.tabs.tab_mut(id) {
                                        t.favicon = Some(fav);
                                    }
                                }
                            }
                        }
                        Err(err) => eprintln!("mybrowser: failed to restore tab: {err}"),
                    }
                }
                self.sync_chrome();
            }
            AppEvent::WarmPopover => {
                self.ensure_popover_webview();
            }
            AppEvent::VerifyPopoverFocus => {
                if self.popover != PopoverKind::None && self.popover != PopoverKind::Omnibox {
                    let just_opened = self
                        .popover_opened_at
                        .map(|t| t.elapsed() < Duration::from_millis(180))
                        .unwrap_or(false);
                    if !just_opened && !is_window_or_child_active(self.popover_window.hwnd()) {
                        self.hide_popover();
                    }
                }
            }
            AppEvent::VerifyExtPopupFocus => {
                if self.ext_popup_open {
                    let just_opened = self
                        .ext_popup_opened_at
                        .map(|t| t.elapsed() < Duration::from_millis(180))
                        .unwrap_or(false);
                    if !just_opened && !is_window_or_child_active(self.ext_popup_window.hwnd()) {
                        self.hide_ext_popup();
                    }
                }
            }
            AppEvent::RefreshExtensions => {
                self.refresh_extensions();
            }
            AppEvent::ExtensionsListed(mut items) => {
                for item in &mut items {
                    if let Some(saved) = self.store.extensions.get(&item.id) {
                        item.folder = Some(saved.folder.clone());
                        item.store_id = saved.store_id.clone();
                        item.pinned = saved.pinned;
                        let meta = read_extension_metadata(std::path::Path::new(&saved.folder));
                        if !meta.version.is_empty() {
                            item.version = meta.version;
                        } else if let Some(v) = &saved.version {
                            item.version = v.clone();
                        }
                        item.description = meta.description;
                        item.icon = meta.icon_data_uri;
                        item.manifest_version = meta.manifest_version;
                        item.popup_page = meta.popup_page;
                        item.options_page = meta.options_page;
                        item.has_site_access = meta.has_site_access;
                        if let Some(localized_name) = meta.name {
                            if item.name.trim().is_empty() || item.name.starts_with("__MSG_") {
                                item.name = localized_name;
                            }
                        }
                    }
                }
                self.extensions = items;
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Extensions);
                if self.popover == PopoverKind::Extensions {
                    self.position_popover();
                    self.sync_popover();
                }
            }
            AppEvent::ExtensionCrxReady {
                store_id,
                folder,
                replacing_id,
            } => {
                if let Some(profile) = self.ensure_default_profile() {
                    if let Some(old_id) = replacing_id {
                        replace_extension_folder(
                            &profile,
                            old_id,
                            folder,
                            store_id,
                            self.proxy.clone(),
                        );
                    } else {
                        add_extension_folder(
                            &profile,
                            &folder,
                            Some(store_id),
                            self.proxy.clone(),
                        );
                    }
                } else {
                    self.extension_busy = false;
                    self.extension_feedback =
                        "API ekstensi WebView2 tidak tersedia pada runtime ini.".into();
                    self.sync_internal_pages_matching(InternalPage::Extensions);
                }
            }
            AppEvent::ExtensionInstalled {
                id,
                name,
                folder,
                store_id,
            } => {
                let mut preserve_pinned = false;
                if let Some(ref sid) = store_id {
                    let stale: Vec<(String, String, bool)> = self
                        .store
                        .extensions
                        .iter()
                        .filter(|(k, v)| k.as_str() != id.as_str() && v.store_id.as_deref() == Some(sid.as_str()))
                        .map(|(k, v)| (k.clone(), v.folder.clone(), v.pinned))
                        .collect();
                    for (old_id, old_folder, was_pinned) in stale {
                        preserve_pinned = preserve_pinned || was_pinned;
                        self.store.extensions.remove(&old_id);
                        if old_folder != folder {
                            remove_managed_folder(
                                &self.paths.extensions_dir,
                                std::path::Path::new(&old_folder),
                            );
                        }
                    }
                }
                let prev_pinned = self
                    .store
                    .extensions
                    .get(&id)
                    .map(|m| m.pinned)
                    .unwrap_or(false)
                    || preserve_pinned;
                let meta = read_extension_metadata(std::path::Path::new(&folder));
                let version = if meta.version.is_empty() {
                    None
                } else {
                    Some(meta.version)
                };
                self.store.extensions.insert(
                    id.clone(),
                    StoredExtensionMeta {
                        folder,
                        store_id,
                        version,
                        pinned: prev_pinned,
                    },
                );
                let _ = self.store.save_extensions(&self.paths);
                self.extension_busy = false;
                self.extension_feedback = format!("Berhasil memasang \"{name}\".");
                self.sync_chrome();
                self.refresh_extensions();
                self.sync_internal_pages_matching(InternalPage::Extensions);
            }
            AppEvent::ExtensionRemoved { id } => {
                if let Some(meta) = self.store.extensions.remove(&id) {
                    remove_managed_folder(
                        &self.paths.extensions_dir,
                        std::path::Path::new(&meta.folder),
                    );
                    let _ = self.store.save_extensions(&self.paths);
                }
                self.extension_busy = false;
                self.extension_feedback = "Ekstensi berhasil dihapus.".into();
                self.refresh_extensions();
                self.sync_internal_pages_matching(InternalPage::Extensions);
            }
            AppEvent::ExtensionUpdateCheckDone {
                updated,
                checked,
                message,
            } => {
                if updated == 0 || checked == 0 {
                    self.extension_busy = false;
                }
                self.extension_feedback = message;
                self.sync_internal_pages_matching(InternalPage::Extensions);
            }
            AppEvent::ExtensionProgress(msg) => {
                self.extension_feedback = msg;
                self.sync_internal_pages_matching(InternalPage::Extensions);
            }
            AppEvent::ExtensionActionResult { ok, message } => {
                if !ok {
                    eprintln!("mybrowser extension error: {message}");
                }
                self.extension_busy = false;
                self.extension_feedback = message;
                self.sync_chrome();
                self.refresh_extensions();
                self.sync_internal_pages_matching(InternalPage::Extensions);
            }
        }
    }

    fn handle_command(&mut self, cmd: UiCommand, source_tab_id: Option<u64>) {
        match cmd {
            UiCommand::ChromeReady => self.sync_chrome(),
            UiCommand::SidebarReady => self.sync_sidebar(),
            UiCommand::PopoverReady => {
                if self.popover != PopoverKind::None {
                    self.sync_popover();
                }
            }
            UiCommand::PageReady { page } => {
                if page == InternalPage::Extensions {
                    self.refresh_extensions();
                }
                if let Some(tid) = source_tab_id {
                    self.send_page_data(tid, page);
                } else {
                    self.sync_active_internal_page();
                }
            }
            UiCommand::NewTab { url, private } => {
                let target = url
                    .map(|u| resolve_input(&u, self.store.settings.search_engine))
                    .unwrap_or_else(|| {
                        if private {
                            "about:blank".to_string()
                        } else {
                            InternalPage::NewTab.webview_url()
                        }
                    });
                self.open_new_tab(target, private);
            }
            UiCommand::CloseTab { id } => {
                self.close_tab(id);
            }
            UiCommand::SwitchTab { id } => {
                self.hide_popover();
                self.tabs.switch_to(id);
                self.sync_chrome();
                self.persist_session();
            }
            UiCommand::ReopenClosedTab => {
                if let Some(entry) = self.tabs.pop_closed_tab() {
                    self.open_new_tab(entry.url, entry.is_private);
                }
            }
            UiCommand::Navigate { input, new_tab } => {
                let target = resolve_input(&input, self.store.settings.search_engine);
                if new_tab {
                    self.open_new_tab(target, false);
                } else if let Some(tid) = source_tab_id.or_else(|| self.tabs.active_id()) {
                    self.navigate_tab(tid, target);
                }
            }
            UiCommand::Back => {
                if let Some(tab) = self.tabs.active_tab() {
                    go_back(&tab.webview);
                }
            }
            UiCommand::Forward => {
                if let Some(tab) = self.tabs.active_tab() {
                    go_forward(&tab.webview);
                }
            }
            UiCommand::Reload => {
                if let Some(tab) = self.tabs.active_tab() {
                    reload(&tab.webview);
                }
            }
            UiCommand::Stop => {
                if let Some(tab) = self.tabs.active_tab_mut() {
                    stop(&tab.webview);
                    tab.loading = false;
                }
                self.sync_chrome();
            }
            UiCommand::ToggleBookmark => {
                let bm_info = self.tabs.active_tab().and_then(|t| {
                    if t.is_internal {
                        None
                    } else {
                        Some((t.title.clone(), t.url.clone()))
                    }
                });
                if let Some((title, url)) = bm_info {
                    self.store.toggle_bookmark(&title, &url);
                    let _ = self.store.save_bookmarks(&self.paths);
                    self.sync_chrome();
                    self.sync_internal_pages_matching(InternalPage::Bookmarks);
                    self.sync_internal_pages_matching(InternalPage::NewTab);
                }
            }
            UiCommand::AddBookmark { title, url } => {
                let resolved = resolve_input(&url, self.store.settings.search_engine);
                self.store.add_bookmark(&title, &resolved);
                let _ = self.store.save_bookmarks(&self.paths);
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Bookmarks);
                self.sync_internal_pages_matching(InternalPage::NewTab);
            }
            UiCommand::RemoveBookmark { url } => {
                self.store.remove_bookmark(&url);
                let _ = self.store.save_bookmarks(&self.paths);
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Bookmarks);
                self.sync_internal_pages_matching(InternalPage::NewTab);
            }
            UiCommand::AddSidebarItem { title, url } => {
                let target_host = extract_host(&url);
                let already = self.store.settings.sidebar_items.iter().any(|s| {
                    if let (Some(a), Some(b)) = (&target_host, extract_host(&s.url)) {
                        a == &b
                    } else {
                        s.url == url
                    }
                });
                if !already && (url.starts_with("https://") || url.starts_with("http://")) {
                    let clean_title = if title.trim().is_empty() {
                        target_host.clone().unwrap_or_else(|| url.clone())
                    } else {
                        title.trim().to_string()
                    };
                    self.store.settings.sidebar_items.push(SidebarItem {
                        title: clean_title,
                        url,
                    });
                    let _ = self.store.save_settings(&self.paths);
                    self.sync_sidebar();
                }
            }
            UiCommand::RemoveSidebarItem { url } => {
                let target_host = extract_host(&url);
                let before = self.store.settings.sidebar_items.len();
                self.store.settings.sidebar_items.retain(|s| {
                    if let (Some(a), Some(b)) = (&target_host, extract_host(&s.url)) {
                        a != &b
                    } else {
                        s.url != url
                    }
                });
                if self.store.settings.sidebar_items.len() != before {
                    let _ = self.store.save_settings(&self.paths);
                    self.sync_sidebar();
                }
            }
            UiCommand::ShowSidebarAdd { anchor_y } => {
                self.sidebar_add_anchor_y = anchor_y;
                self.show_popover(PopoverKind::SidebarAdd);
            }
            UiCommand::DeleteHistoryItem { url } => {
                self.store.delete_history(&url);
                let _ = self.store.save_history(&self.paths);
                self.sync_internal_pages_matching(InternalPage::History);
            }
            UiCommand::ClearHistory => {
                self.store.clear_history();
                let _ = self.store.save_history(&self.paths);
                self.sync_internal_pages_matching(InternalPage::History);
            }
            UiCommand::OpenDownload { id } => {
                if let Some(rec) = self.store.downloads.iter().find(|d| d.id == id) {
                    open_file(&PathBuf::from(&rec.path));
                }
            }
            UiCommand::RevealDownload { id } => {
                if let Some(rec) = self.store.downloads.iter().find(|d| d.id == id) {
                    reveal_in_explorer(&PathBuf::from(&rec.path));
                }
            }
            UiCommand::ClearDownloads => {
                self.store.clear_finished_downloads();
                let _ = self.store.save_downloads(&self.paths);
                self.sync_internal_pages_matching(InternalPage::Downloads);
            }
            UiCommand::InstallExtensionFolder => {
                if let Some(folder) = pick_extension_folder(self.main_window.hwnd()) {
                    if let Some(profile) = self.ensure_default_profile() {
                        self.extension_busy = true;
                        self.extension_feedback = "Memasang ekstensi...".into();
                        self.sync_internal_pages_matching(InternalPage::Extensions);
                        add_extension_folder(&profile, &folder, None, self.proxy.clone());
                    } else {
                        self.extension_feedback =
                            "API ekstensi WebView2 tidak tersedia pada runtime ini.".into();
                        self.sync_internal_pages_matching(InternalPage::Extensions);
                    }
                }
            }
            UiCommand::InstallExtensionFromStore { input } => {
                let Some(ext_id) = extract_extension_id(&input) else {
                    self.extension_feedback =
                        "Tempel URL halaman ekstensi Chrome Web Store atau ID 32 huruf (a-p) yang valid.".into();
                    self.sync_internal_pages_matching(InternalPage::Extensions);
                    return;
                };
                let existing_id = self
                    .store
                    .extensions
                    .iter()
                    .find(|(_, m)| m.store_id.as_deref() == Some(ext_id.as_str()))
                    .map(|(rid, _)| rid.clone());
                self.extension_busy = true;
                self.extension_feedback =
                    format!("Mengunduh ekstensi {ext_id} dari Chrome Web Store...");
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Extensions);
                if source_tab_id.is_none() {
                    // Triggered from the toolbar pill on Chrome Web Store: open Extensions tab so user sees progress.
                    let has_ext_tab = self
                        .tabs
                        .tabs()
                        .iter()
                        .any(|t| parse_internal_url(&t.url) == Some(InternalPage::Extensions));
                    if !has_ext_tab {
                        self.open_new_tab(InternalPage::Extensions.webview_url(), false);
                    } else if let Some(tid) = self
                        .tabs
                        .tabs()
                        .iter()
                        .find(|t| parse_internal_url(&t.url) == Some(InternalPage::Extensions))
                        .map(|t| t.id)
                    {
                        self.tabs.switch_to(tid);
                        self.sync_chrome();
                    }
                }

                let ext_dir = self.paths.extensions_dir.clone();
                let pv = self.webview2_version.clone();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let progress_proxy = proxy.clone();
                    match download_and_extract_webstore(&ext_id, &ext_dir, None, &pv, |msg| {
                        let _ = progress_proxy.send_event(AppEvent::ExtensionProgress(msg));
                    }) {
                        Ok(Some((folder, _ver))) => {
                            let _ = proxy.send_event(AppEvent::ExtensionCrxReady {
                                store_id: ext_id,
                                folder,
                                replacing_id: existing_id,
                            });
                        }
                        Ok(None) => {
                            let _ = proxy.send_event(AppEvent::ExtensionActionResult {
                                ok: true,
                                message: "Ekstensi sudah berada di versi terbaru.".into(),
                            });
                        }
                        Err(err) => {
                            let _ = proxy.send_event(AppEvent::ExtensionActionResult {
                                ok: false,
                                message: err,
                            });
                        }
                    }
                });
            }
            UiCommand::UpdateExtensions => {
                let targets: Vec<(String, String, String)> = self
                    .extensions
                    .iter()
                    .filter_map(|e| {
                        let sid = e.store_id.clone()?;
                        Some((e.id.clone(), sid, e.version.clone()))
                    })
                    .collect();
                if targets.is_empty() {
                    self.extension_feedback =
                        "Belum ada ekstensi dari Chrome Web Store untuk diperbarui.".into();
                    self.sync_internal_pages_matching(InternalPage::Extensions);
                    return;
                }
                self.extension_busy = true;
                self.extension_feedback =
                    format!("Memeriksa pembaruan untuk {} ekstensi...", targets.len());
                self.sync_internal_pages_matching(InternalPage::Extensions);

                let ext_dir = self.paths.extensions_dir.clone();
                let pv = self.webview2_version.clone();
                let proxy = self.proxy.clone();
                let checked = targets.len();
                std::thread::spawn(move || {
                    let mut updated = 0usize;
                    let mut errors = Vec::new();
                    for (rid, sid, cur_ver) in targets {
                        let skip = if cur_ver.is_empty() {
                            None
                        } else {
                            Some(cur_ver.as_str())
                        };
                        let progress_proxy = proxy.clone();
                        match download_and_extract_webstore(&sid, &ext_dir, skip, &pv, |msg| {
                            let _ = progress_proxy.send_event(AppEvent::ExtensionProgress(msg));
                        }) {
                            Ok(Some((folder, _new_ver))) => {
                                updated += 1;
                                let _ = proxy.send_event(AppEvent::ExtensionCrxReady {
                                    store_id: sid,
                                    folder,
                                    replacing_id: Some(rid),
                                });
                            }
                            Ok(None) => {}
                            Err(err) => errors.push(err),
                        }
                    }
                    let message = if updated > 0 {
                        format!("Memperbarui {updated} dari {checked} ekstensi Web Store...")
                    } else if !errors.is_empty() {
                        format!("Gagal memeriksa sebagian ekstensi: {}", errors[0])
                    } else {
                        format!("Semua {checked} ekstensi Web Store sudah versi terbaru.")
                    };
                    let _ = proxy.send_event(AppEvent::ExtensionUpdateCheckDone {
                        updated,
                        checked,
                        message,
                    });
                });
            }
            UiCommand::RevealExtensionFolder { id } => {
                if let Some(meta) = self.store.extensions.get(&id) {
                    open_file(&PathBuf::from(&meta.folder));
                }
            }
            UiCommand::TogglePinExtension { id } => {
                if let Some(meta) = self.store.extensions.get_mut(&id) {
                    meta.pinned = !meta.pinned;
                    let next = meta.pinned;
                    let _ = self.store.save_extensions(&self.paths);
                    if let Some(ext) = self.extensions.iter_mut().find(|e| e.id == id) {
                        ext.pinned = next;
                    }
                    self.sync_chrome();
                    self.sync_internal_pages_matching(InternalPage::Extensions);
                    if self.popover == PopoverKind::Extensions {
                        self.sync_popover();
                    }
                }
            }
            UiCommand::OpenExtensionAction {
                id,
                anchor_x,
                anchor_width,
            } => {
                self.open_extension_action(&id, anchor_x, anchor_width);
            }
            UiCommand::OpenExtensionOptions { id } => {
                let target = self.extensions.iter().find(|e| e.id == id).and_then(|e| {
                    e.options_page
                        .as_deref()
                        .map(|p| format!("chrome-extension://{}/{}", e.id, p))
                });
                self.hide_popover();
                if let Some(url) = target {
                    self.open_new_tab(url, false);
                } else {
                    self.open_new_tab(InternalPage::Extensions.webview_url(), false);
                }
            }
            UiCommand::ToggleExtension { id, enabled } => {
                if let Some(profile) = self.ensure_default_profile() {
                    set_extension_enabled(&profile, id, enabled, self.proxy.clone());
                }
            }
            UiCommand::RemoveExtension { id } => {
                if let Some(profile) = self.ensure_default_profile() {
                    remove_extension(&profile, id, self.proxy.clone());
                }
            }
            UiCommand::ToggleShieldsForSite => {
                if let Some(host) = self.tabs.active_host() {
                    if self.store.settings.disabled_hosts.contains(&host) {
                        self.store.settings.disabled_hosts.remove(&host);
                    } else {
                        self.store.settings.disabled_hosts.insert(host);
                    }
                    self.push_shields_config();
                    let _ = self.store.save_settings(&self.paths);
                    if let Some(tab) = self.tabs.active_tab() {
                        reload(&tab.webview);
                    }
                    self.sync_chrome();
                    self.sync_popover();
                    self.sync_internal_pages_matching(InternalPage::Settings);
                }
            }
            UiCommand::UpdateSettings {
                theme,
                search_engine,
                restore_session,
                show_bookmarks_bar,
                shields_enabled,
                tracker_param_stripping,
                https_upgrade,
                cosmetic_filtering,
                custom_filter_url,
                homepage,
                dns_provider,
                dns_mode,
                dns_custom_url,
            } => {
                let mut bar_changed = false;
                let mut theme_changed = false;
                let mut dns_changed = false;
                if let Some(v) = theme {
                    if self.store.settings.theme != v {
                        self.store.settings.theme = v;
                        theme_changed = true;
                    }
                }
                if let Some(v) = search_engine {
                    self.store.settings.search_engine = v;
                }
                if let Some(v) = restore_session {
                    self.store.settings.restore_session = v;
                }
                if let Some(v) = show_bookmarks_bar {
                    if self.store.settings.show_bookmarks_bar != v {
                        self.store.settings.show_bookmarks_bar = v;
                        bar_changed = true;
                    }
                }
                if let Some(v) = shields_enabled {
                    self.store.settings.shields_enabled = v;
                }
                if let Some(v) = tracker_param_stripping {
                    self.store.settings.tracker_param_stripping = v;
                }
                if let Some(v) = https_upgrade {
                    self.store.settings.https_upgrade = v;
                }
                if let Some(v) = cosmetic_filtering {
                    self.store.settings.cosmetic_filtering = v;
                }
                if let Some(v) = custom_filter_url {
                    self.store.settings.custom_filter_url = v;
                }
                if let Some(v) = homepage {
                    self.store.settings.homepage = v;
                }
                if let Some(v) = dns_provider {
                    self.store.settings.dns_provider = v;
                    dns_changed = true;
                }
                if let Some(v) = dns_mode {
                    self.store.settings.dns_mode = v;
                    dns_changed = true;
                }
                if let Some(v) = dns_custom_url {
                    self.store.settings.dns_custom_url = v;
                    dns_changed = true;
                }
                if dns_changed {
                    match apply_doh_to_local_state(&self.paths.profile_dir, &self.store.settings) {
                        Ok(()) => {
                            self.dns_feedback =
                                "Pengaturan DNS tersimpan. Mulai ulang MyBrowser agar DNS baru aktif penuh."
                                    .into();
                        }
                        Err(err) => {
                            self.dns_feedback = err;
                        }
                    }
                }
                self.push_shields_config();
                let _ = self.store.save_settings(&self.paths);
                if theme_changed {
                    self.sync_theme_to_webviews();
                    self.sync_sidebar();
                }
                if bar_changed {
                    self.relayout();
                }
                self.sync_chrome();
                self.sync_active_internal_page();
                self.sync_internal_pages_matching(InternalPage::NewTab);
                self.sync_internal_pages_matching(InternalPage::Settings);
                if self.popover != PopoverKind::None {
                    self.sync_popover();
                }
            }
            UiCommand::RefreshFilterLists => {
                self.start_filter_refresh();
            }
            UiCommand::ShowPopover {
                kind,
                query,
                anchor_x,
                anchor_width,
            } => {
                if let Some(q) = query {
                    self.omnibox_query = q;
                }
                if let (Some(ax), Some(aw)) = (anchor_x, anchor_width) {
                    self.popover_anchor = (ax, aw);
                }
                self.show_popover(kind);
            }
            UiCommand::HidePopover => {
                self.hide_popover();
                self.hide_ext_popup();
            }
            UiCommand::HoverTab {
                id,
                anchor_x,
                anchor_width,
            } => {
                if self.ext_popup_open
                    || (self.popover != PopoverKind::None && self.popover != PopoverKind::TabCard)
                {
                    return;
                }
                if self.tabs.tab(id).is_none() {
                    return;
                }
                // Verify the real OS cursor is still physically over this tab rect (prevents ghost popups).
                if let Ok(origin) = self.main_window.inner_position() {
                    let scale = self.main_window.scale_factor();
                    let rx = origin.x as f64 + anchor_x * scale;
                    let ry = origin.y as f64;
                    let rw = anchor_width * scale;
                    let rh = 42.0 * scale;
                    if !is_cursor_inside_screen_rect(rx, ry, rw, rh) {
                        return;
                    }
                }
                self.hovered_tab = Some((id, anchor_x, anchor_width));
                self.popover_anchor = (anchor_x, anchor_width);
                self.show_popover(PopoverKind::TabCard);
                if let Some(tab) = self.tabs.tab(id) {
                    query_tab_memory_usage(&tab.webview, id, self.proxy.clone());
                }
            }
            UiCommand::UnhoverTab { id } => {
                if self.popover == PopoverKind::TabCard
                    && self.hovered_tab.map(|(t, _, _)| t) == Some(id)
                {
                    self.hovered_tab = None;
                    self.hide_popover();
                }
            }
            UiCommand::QueryOmnibox { query } => {
                self.omnibox_query = query;
                if self.popover == PopoverKind::Omnibox {
                    self.position_popover();
                    self.sync_popover();
                }
            }
            UiCommand::FocusOmnibox => {
                let _ = self
                    .chrome_webview
                    .evaluate_script("window.__aegisFocusOmnibox && window.__aegisFocusOmnibox();");
            }
            UiCommand::ZoomIn => self.adjust_zoom(0.1),
            UiCommand::ZoomOut => self.adjust_zoom(-0.1),
            UiCommand::ZoomReset => self.set_zoom(1.0),
            UiCommand::ToggleDevTools => {
                if let Some(tab) = self.tabs.active_tab() {
                    open_devtools(&tab.webview);
                }
            }
            UiCommand::ToggleFullscreen => {
                self.is_fullscreen = !self.is_fullscreen;
                self.hide_popover();
                self.main_window.set_fullscreen(if self.is_fullscreen {
                    Some(Fullscreen::Borderless(None))
                } else {
                    None
                });
                self.relayout();
            }
            UiCommand::ToggleBookmarksBar => {
                self.store.settings.show_bookmarks_bar = !self.store.settings.show_bookmarks_bar;
                let _ = self.store.save_settings(&self.paths);
                self.relayout();
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::OpenInternal { page, new_tab } => {
                let target = page.webview_url();
                if new_tab {
                    self.open_new_tab(target, false);
                } else if let Some(tid) = source_tab_id.or_else(|| self.tabs.active_id()) {
                    self.navigate_tab(tid, target);
                }
            }
        }
    }

    fn handle_shortcut(&mut self, action: ShortcutAction) {
        match action {
            ShortcutAction::NewTab => self.open_new_tab(InternalPage::NewTab.webview_url(), false),
            ShortcutAction::NewPrivateTab => self.open_new_tab("about:blank".to_string(), true),
            ShortcutAction::CloseTab => {
                if let Some(id) = self.tabs.active_id() {
                    self.close_tab(id);
                }
            }
            ShortcutAction::ReopenClosedTab => {
                if let Some(entry) = self.tabs.pop_closed_tab() {
                    self.open_new_tab(entry.url, entry.is_private);
                }
            }
            ShortcutAction::NextTab => {
                self.tabs.switch_relative(1);
                self.sync_chrome();
            }
            ShortcutAction::PrevTab => {
                self.tabs.switch_relative(-1);
                self.sync_chrome();
            }
            ShortcutAction::SwitchTabIndex(idx) => {
                self.tabs.switch_to_index(idx);
                self.sync_chrome();
            }
            ShortcutAction::FocusOmnibox => {
                if self.is_fullscreen {
                    self.is_fullscreen = false;
                    self.main_window.set_fullscreen(None);
                    self.relayout();
                }
                let _ = self.chrome_webview.focus();
                let _ = self
                    .chrome_webview
                    .evaluate_script("window.__aegisFocusOmnibox && window.__aegisFocusOmnibox();");
            }
            ShortcutAction::Reload => {
                if let Some(tab) = self.tabs.active_tab() {
                    reload(&tab.webview);
                }
            }
            ShortcutAction::Back => {
                if let Some(tab) = self.tabs.active_tab() {
                    go_back(&tab.webview);
                }
            }
            ShortcutAction::Forward => {
                if let Some(tab) = self.tabs.active_tab() {
                    go_forward(&tab.webview);
                }
            }
            ShortcutAction::ToggleBookmark => {
                self.handle_command(UiCommand::ToggleBookmark, None);
            }
            ShortcutAction::OpenHistory => {
                self.open_new_tab(InternalPage::History.webview_url(), false);
            }
            ShortcutAction::OpenDownloads => {
                self.open_new_tab(InternalPage::Downloads.webview_url(), false);
            }
            ShortcutAction::ZoomIn => self.adjust_zoom(0.1),
            ShortcutAction::ZoomOut => self.adjust_zoom(-0.1),
            ShortcutAction::ZoomReset => self.set_zoom(1.0),
            ShortcutAction::ToggleDevTools => {
                self.handle_command(UiCommand::ToggleDevTools, None);
            }
            ShortcutAction::ToggleFullscreen => {
                self.handle_command(UiCommand::ToggleFullscreen, None);
            }
            ShortcutAction::ToggleBookmarksBar => {
                self.handle_command(UiCommand::ToggleBookmarksBar, None);
            }
            ShortcutAction::Escape => {
                if self.ext_popup_open {
                    self.hide_ext_popup();
                } else if self.popover != PopoverKind::None {
                    self.hide_popover();
                } else if self.is_fullscreen {
                    self.handle_command(UiCommand::ToggleFullscreen, None);
                } else if self.tabs.active_tab().map(|t| t.loading).unwrap_or(false) {
                    self.handle_command(UiCommand::Stop, None);
                }
            }
        }
    }

    fn schedule_replenish_spare(&self) {
        if self.tabs.has_spare_newtab() {
            return;
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(220));
            let _ = proxy.send_event(AppEvent::ReplenishSpareNewTab);
        });
    }

    fn sync_theme_to_webviews(&self) {
        let mode = self.store.settings.theme;
        set_preferred_color_scheme(&self.chrome_webview, mode);
        set_preferred_color_scheme(&self.sidebar_webview, mode);
        if let Some(ref pv) = self.popover_webview {
            set_preferred_color_scheme(pv, mode);
        }
        if let Some(ref epv) = self.ext_popup_webview {
            set_preferred_color_scheme(epv, mode);
        }
        if let Some(ref host) = self.ext_profile_host {
            set_preferred_color_scheme(host, mode);
        }
        for tab in self.tabs.tabs() {
            set_preferred_color_scheme(&tab.webview, mode);
        }
    }

    fn open_new_tab(&mut self, url: String, private: bool) {
        self.hide_popover();
        let bounds = self.current_content_bounds();
        match self.tabs.create_tab(TabCreateParams {
            window: &self.main_window,
            bounds,
            url: url.clone(),
            is_private: private,
            web_context: &mut self.web_context,
            proxy: self.proxy.clone(),
            shields: self.shields.clone(),
            downloads_dir: self.paths.downloads_dir.clone(),
            next_download_id: self.next_download_id.clone(),
        }) {
            Ok((id, used_spare)) => {
                if let Some(tab) = self.tabs.tab(id) {
                    set_preferred_color_scheme(&tab.webview, self.store.settings.theme);
                }
                if used_spare {
                    self.send_page_data(id, InternalPage::NewTab);
                }
                if !private && parse_internal_url(&url) == Some(InternalPage::NewTab) {
                    self.schedule_replenish_spare();
                }
            }
            Err(err) => eprintln!("mybrowser: {err}"),
        }
        self.sync_chrome();
        self.persist_session();
    }

    fn navigate_tab(&mut self, tab_id: u64, url: String) {
        self.hide_popover();
        let bounds = self.current_content_bounds();
        if let Err(err) = self.tabs.navigate_tab(
            tab_id,
            url,
            &self.main_window,
            bounds,
            &mut self.web_context,
            self.proxy.clone(),
            self.shields.clone(),
            self.paths.downloads_dir.clone(),
            self.next_download_id.clone(),
        ) {
            eprintln!("mybrowser: {err}");
        }
        self.sync_chrome();
        self.persist_session();
    }

    fn close_tab(&mut self, id: u64) {
        self.hide_popover();
        self.tab_memory_cache.remove(&id);
        let remaining = self.tabs.close_tab(id);
        if remaining.is_none() {
            self.open_new_tab(InternalPage::NewTab.webview_url(), false);
            return;
        }
        self.sync_chrome();
        self.persist_session();
    }

    fn adjust_zoom(&mut self, delta: f64) {
        if let Some(tab) = self.tabs.active_tab_mut() {
            tab.zoom_factor = (tab.zoom_factor + delta).clamp(0.5, 3.0);
            set_zoom_factor(&tab.webview, tab.zoom_factor);
        }
        self.sync_chrome();
    }

    fn set_zoom(&mut self, factor: f64) {
        if let Some(tab) = self.tabs.active_tab_mut() {
            tab.zoom_factor = factor.clamp(0.5, 3.0);
            set_zoom_factor(&tab.webview, tab.zoom_factor);
        }
        self.sync_chrome();
    }

    fn push_shields_config(&self) {
        let mut cfg = self.shields.config.borrow_mut();
        cfg.global_enabled = self.store.settings.shields_enabled;
        cfg.tracker_param_stripping = self.store.settings.tracker_param_stripping;
        cfg.https_upgrade = self.store.settings.https_upgrade;
        cfg.cosmetic_filtering = self.store.settings.cosmetic_filtering;
        cfg.disabled_hosts = self.store.settings.disabled_hosts.clone();
    }

    fn start_filter_refresh(&mut self) {
        if self.filter_refresh_in_flight {
            return;
        }
        self.filter_refresh_in_flight = true;
        self.shields.engine.borrow_mut().filter_status =
            "Mengunduh EasyList & EasyPrivacy...".to_string();
        self.sync_internal_pages_matching(InternalPage::Settings);
        if self.popover == PopoverKind::Shields {
            self.sync_popover();
        }

        let cache_dir = self.paths.shields_cache_dir.clone();
        let custom_url = self.store.settings.custom_filter_url.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            match ShieldsEngine::download_filter_lists(&cache_dir, &custom_url) {
                Ok((status, updated_at)) => {
                    let _ = proxy.send_event(AppEvent::FilterListsUpdated {
                        status,
                        updated_at,
                        reload_from_cache: true,
                    });
                }
                Err(err) => {
                    let _ = proxy.send_event(AppEvent::FilterListsUpdated {
                        status: err,
                        updated_at: 0,
                        reload_from_cache: false,
                    });
                }
            }
        });
    }

    fn ensure_popover_webview(&mut self) {
        if self.popover_webview.is_some() {
            return;
        }
        match build_popover_webview(&self.popover_window, &mut self.web_context, self.proxy.clone())
        {
            Ok(wv) => {
                set_memory_usage_low(&wv, true);
                self.popover_webview = Some(wv);
            }
            Err(err) => eprintln!("mybrowser: {err}"),
        }
    }

    fn show_popover(&mut self, kind: PopoverKind) {
        if kind == PopoverKind::None {
            self.hide_popover();
            return;
        }
        self.ensure_popover_webview();
        // When clicking a toolbar toggle button to dismiss an already-open popover,
        // mousedown triggers focus-loss hide right before click arrives. Ignore that
        // immediate re-open so the popover doesn't bounce back open.
        if kind != PopoverKind::Omnibox && kind != PopoverKind::TabCard {
            if let Some((prev, closed_at)) = self.last_popover_closed {
                if prev == kind && closed_at.elapsed() < Duration::from_millis(280) {
                    self.last_popover_closed = None;
                    return;
                }
            }
        }
        self.popover = kind;
        self.popover_opened_at = Some(Instant::now());
        self.position_popover();
        self.sync_popover();
        if let Some(ref pv) = self.popover_webview {
            set_memory_usage_low(pv, false);
        }
        if kind == PopoverKind::Omnibox || kind == PopoverKind::TabCard {
            show_window_no_activate(self.popover_window.hwnd());
        } else {
            show_window_top(self.popover_window.hwnd());
            if let Some(ref pv) = self.popover_webview {
                let _ = pv.focus();
            }
        }
        self.sync_chrome();
    }

    fn hide_popover(&mut self) {
        if self.popover == PopoverKind::None {
            return;
        }
        let prev = self.popover;
        self.popover = PopoverKind::None;
        self.popover_opened_at = None;
        if prev == PopoverKind::TabCard {
            self.hovered_tab = None;
        } else {
            self.last_popover_closed = Some((prev, Instant::now()));
        }
        // Show/hide popover synchronously via Win32 ShowWindow so tao's async
        // thread_executor flag cache never races with rapid open/close toggles.
        hide_window(self.popover_window.hwnd());
        if prev != PopoverKind::TabCard {
            if let Some(ref pv) = self.popover_webview {
                set_memory_usage_low(pv, true);
            }
            self.sync_chrome();
        }
    }

    fn position_popover(&self) {
        let Ok(origin) = self.main_window.inner_position() else {
            return;
        };
        let scale = self.main_window.scale_factor();
        let win_logical = self.main_window.inner_size().to_logical::<f64>(scale);
        let origin_logical = origin.to_logical::<f64>(scale);

        let (anchor_x, anchor_w) = self.popover_anchor;
        let (width, height, x) = match self.popover {
            PopoverKind::Omnibox => {
                let count = build_suggestions(
                    &self.omnibox_query,
                    &self.store.bookmarks,
                    &self.store.history,
                    self.store.settings.search_engine,
                    8,
                )
                .len();
                let h = if count == 0 {
                    64.0
                } else {
                    (count as f64 * 50.0 + 24.0).clamp(74.0, 380.0)
                };
                let w = anchor_w.max(360.0).min(win_logical.width - 20.0);
                let x = anchor_x.clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::Shields => {
                let blocked_rows = self
                    .tabs
                    .active_tab()
                    .map(|t| t.recent_blocked.len().min(6))
                    .unwrap_or(0);
                let h = if blocked_rows == 0 {
                    250.0
                } else {
                    (250.0 + blocked_rows as f64 * 19.0 + 24.0).min(420.0)
                };
                let w = 340.0;
                let x = (anchor_x + anchor_w - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::Downloads => {
                let count = self.store.downloads.len().min(6);
                let h = if count == 0 {
                    126.0
                } else {
                    (66.0 + count as f64 * 48.0).min(360.0)
                };
                let w = 320.0;
                let x = (anchor_x + anchor_w - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::Extensions => {
                let total = self.extensions.len();
                let h = if total == 0 {
                    190.0
                } else {
                    let full_cnt = self.extensions.iter().filter(|e| e.has_site_access).count();
                    let none_cnt = total.saturating_sub(full_cnt);
                    let headers = usize::from(full_cnt > 0) + usize::from(none_cnt > 0);
                    let raw_h = 54.0 + headers as f64 * 52.0 + total as f64 * 44.0 + 54.0;
                    raw_h.clamp(190.0, (win_logical.height - self.chrome_height() - 20.0).clamp(240.0, 520.0))
                };
                let w = 336.0;
                let x = (anchor_x + anchor_w - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::Menu => {
                let w = 320.0;
                let h = 496.0_f64.min((win_logical.height - self.chrome_height() - 16.0).max(240.0));
                let x = (anchor_x + anchor_w - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::TabCard => {
                let w = 276.0;
                let h = 98.0;
                let x = anchor_x.clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::SidebarAdd => {
                let w = 232.0;
                let h = 98.0;
                let x = (win_logical.width - self.sidebar_width() - w - 6.0).max(8.0);
                (w, h, x)
            }
            PopoverKind::None => return,
        };

        let y_offset = match self.popover {
            PopoverKind::TabCard => 42.0,
            PopoverKind::SidebarAdd => {
                let raw_y = self.chrome_height() + self.sidebar_add_anchor_y - 24.0;
                raw_y.clamp(
                    self.chrome_height() + 8.0,
                    (win_logical.height - height - 10.0).max(self.chrome_height() + 8.0),
                )
            }
            _ => self.chrome_height(),
        };
        let y = origin_logical.y + y_offset;
        self.popover_window
            .set_outer_position(LogicalPosition::new(origin_logical.x + x, y));
        self.popover_window
            .set_inner_size(LogicalSize::new(width, height));
        if let Some(ref pv) = self.popover_webview {
            let _ = pv.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(width, height).into(),
            });
        }
    }

    fn sync_chrome(&self) {
        let cfg = self.shields.config.borrow();
        let tab_summaries = self
            .tabs
            .tabs()
            .iter()
            .map(|t| {
                let s_on = !t.is_internal && cfg.is_enabled_for_url(&t.url);
                t.summary(s_on)
            })
            .collect();

        let active_tab = self.tabs.active_tab().map(|t| {
            let disp = display_url(&t.url);
            let host = extract_host(&t.url).unwrap_or_default();
            let shields_on = !t.is_internal && cfg.is_enabled_for_url(&t.url);
            ActiveTabState {
                id: t.id,
                title: t.title.clone(),
                url: t.url.clone(),
                display_url: disp,
                host,
                is_https: t.url.starts_with("https://"),
                is_http: t.url.starts_with("http://") && !t.is_internal,
                is_internal: t.is_internal,
                is_private: t.is_private,
                loading: t.loading,
                can_go_back: t.can_go_back,
                can_go_forward: t.can_go_forward,
                is_bookmarked: !t.is_internal && self.store.is_bookmarked(&t.url),
                shields_enabled: shields_on,
                blocked_count: t.blocked_count,
                zoom_percent: (t.zoom_factor * 100.0).round() as u32,
                webstore_ext_id: if t.is_internal {
                    None
                } else {
                    detect_webstore_id_from_url(&t.url)
                },
            }
        });

        let active_downloads = self
            .store
            .downloads
            .iter()
            .filter(|d| d.status == DownloadStatus::InProgress)
            .count();

        let bookmarks_bar = self
            .store
            .bookmarks
            .iter()
            .take(18)
            .map(|b| BookmarkBarItem {
                title: if b.title.trim().is_empty() {
                    extract_host(&b.url).unwrap_or_else(|| b.url.clone())
                } else {
                    b.title.clone()
                },
                url: b.url.clone(),
                favicon: extract_host(&b.url)
                    .and_then(|h| self.store.favicons.get(&h).cloned()),
            })
            .collect();

        let pinned_extensions = self
            .extensions
            .iter()
            .filter(|e| e.pinned)
            .map(|e| PinnedExtensionItem {
                id: e.id.clone(),
                name: e.name.clone(),
                icon: e.icon.clone(),
                enabled: e.enabled,
            })
            .collect();

        let snapshot = BrowserSnapshot {
            tabs: tab_summaries,
            active_tab,
            bookmarks_bar,
            show_bookmarks_bar: self.store.settings.show_bookmarks_bar,
            theme_resolved: self.resolved_theme().to_string(),
            popover: self.popover,
            total_blocked_lifetime: self.store.settings.total_blocked_lifetime,
            active_downloads,
            can_reopen_closed: self.tabs.can_reopen_closed(),
            pinned_extensions,
            extension_busy: self.extension_busy,
        };

        if let Ok(json) = serde_json::to_string(&snapshot) {
            let _ = self
                .chrome_webview
                .evaluate_script(&format!("window.__aegisSync && window.__aegisSync({json});"));
        }
    }

    fn sync_sidebar(&self) {
        let items: Vec<SidebarItemView> = self
            .store
            .settings
            .sidebar_items
            .iter()
            .map(|s| SidebarItemView {
                title: s.title.clone(),
                url: s.url.clone(),
                favicon: extract_host(&s.url).and_then(|h| self.store.favicons.get(&h).cloned()),
            })
            .collect();
        let active_host = self
            .tabs
            .active_tab()
            .filter(|t| !t.is_internal)
            .and_then(|t| extract_host(&t.url))
            .unwrap_or_default();
        let payload = serde_json::json!({
            "theme_resolved": self.resolved_theme(),
            "items": items,
            "active_host": active_host,
        });
        if let Ok(json) = serde_json::to_string(&payload) {
            let _ = self.sidebar_webview.evaluate_script(&format!(
                "window.__aegisSidebar && window.__aegisSidebar({json});"
            ));
        }
    }

    fn sync_popover(&self) {
        let theme = self.resolved_theme();
        let payload = match self.popover {
            PopoverKind::None => return,
            PopoverKind::Omnibox => {
                let mut suggestions = build_suggestions(
                    &self.omnibox_query,
                    &self.store.bookmarks,
                    &self.store.history,
                    self.store.settings.search_engine,
                    8,
                );
                for s in &mut suggestions {
                    s.favicon = extract_host(&s.url)
                        .and_then(|h| self.store.favicons.get(&h).cloned());
                }
                serde_json::json!({
                    "kind": "omnibox",
                    "theme_resolved": theme,
                    "suggestions": suggestions,
                })
            }
            PopoverKind::Shields => {
                let active = self.tabs.active_tab();
                let is_internal = active.map(|t| t.is_internal).unwrap_or(true);
                let url = active.map(|t| t.url.as_str()).unwrap_or("");
                let host = extract_host(url).unwrap_or_default();
                let site_enabled =
                    !is_internal && self.shields.config.borrow().is_enabled_for_url(url);
                let (filter_status, last_filter_update) = {
                    let e = self.shields.engine.borrow();
                    (e.filter_status.clone(), e.last_filter_update)
                };
                let state = ShieldsPanelState {
                    host,
                    is_internal,
                    global_enabled: self.store.settings.shields_enabled,
                    site_enabled,
                    blocked_this_tab: active.map(|t| t.blocked_count).unwrap_or(0),
                    total_blocked_lifetime: self.store.settings.total_blocked_lifetime,
                    tracker_param_stripping: self.store.settings.tracker_param_stripping,
                    https_upgrade: self.store.settings.https_upgrade,
                    cosmetic_filtering: self.store.settings.cosmetic_filtering,
                    filter_status,
                    last_filter_update,
                    recent_blocked: active
                        .map(|t| t.recent_blocked.iter().cloned().collect())
                        .unwrap_or_default(),
                };
                serde_json::json!({
                    "kind": "shields",
                    "theme_resolved": theme,
                    "shields": state,
                })
            }
            PopoverKind::Downloads => {
                serde_json::json!({
                    "kind": "downloads",
                    "theme_resolved": theme,
                    "items": self.store.downloads,
                })
            }
            PopoverKind::Extensions => {
                serde_json::json!({
                    "kind": "extensions",
                    "theme_resolved": theme,
                    "items": self.extensions,
                })
            }
            PopoverKind::Menu => {
                let zoom_percent = self
                    .tabs
                    .active_tab()
                    .map(|t| (t.zoom_factor * 100.0).round() as u32)
                    .unwrap_or(100);
                serde_json::json!({
                    "kind": "menu",
                    "theme_resolved": theme,
                    "zoom_percent": zoom_percent,
                    "can_reopen_closed": self.tabs.can_reopen_closed(),
                    "show_bookmarks_bar": self.store.settings.show_bookmarks_bar,
                })
            }
            PopoverKind::TabCard => {
                let Some((tab_id, _, _)) = self.hovered_tab else {
                    return;
                };
                let Some(tab) = self.tabs.tab(tab_id) else {
                    return;
                };
                let title = if tab.title.trim().is_empty() {
                    if tab.is_internal {
                        parse_internal_url(&tab.url)
                            .map(|p| p.title().to_string())
                            .unwrap_or_else(|| "Tab Baru".into())
                    } else {
                        display_url(&tab.url)
                    }
                } else {
                    tab.title.clone()
                };
                let subtitle = if tab.is_internal {
                    display_url(&tab.url)
                } else {
                    extract_host(&tab.url).unwrap_or_else(|| display_url(&tab.url))
                };
                let mem = self.tab_memory_cache.get(&tab_id).copied();
                serde_json::json!({
                    "kind": "tabcard",
                    "theme_resolved": theme,
                    "title": title,
                    "subtitle": subtitle,
                    "is_private": tab.is_private,
                    "memory_bytes": mem.map(|(b, _)| b),
                    "memory_shared": mem.map(|(_, s)| s).unwrap_or(false),
                })
            }
            PopoverKind::SidebarAdd => {
                let active = self.tabs.active_tab();
                let is_web = active
                    .map(|t| !t.is_internal && (t.url.starts_with("https://") || t.url.starts_with("http://")))
                    .unwrap_or(false);
                if is_web {
                    let tab = active.unwrap();
                    let host = extract_host(&tab.url).unwrap_or_default();
                    let url = if !host.is_empty() {
                        format!("{}://{host}/", if tab.url.starts_with("https://") { "https" } else { "http" })
                    } else {
                        tab.url.clone()
                    };
                    let already_added = self.store.settings.sidebar_items.iter().any(|s| {
                        extract_host(&s.url).as_deref() == Some(host.as_str())
                    });
                    let title = if !host.is_empty() {
                        host.clone()
                    } else {
                        tab.title.clone()
                    };
                    serde_json::json!({
                        "kind": "sidebar_add",
                        "theme_resolved": theme,
                        "can_add": true,
                        "already_added": already_added,
                        "host": host,
                        "title": title,
                        "url": url,
                    })
                } else {
                    serde_json::json!({
                        "kind": "sidebar_add",
                        "theme_resolved": theme,
                        "can_add": false,
                    })
                }
            }
        };

        if let (Some(pv), Ok(json)) = (&self.popover_webview, serde_json::to_string(&payload)) {
            let _ = pv.evaluate_script(&format!(
                "window.__aegisPopover && window.__aegisPopover({json});"
            ));
        }
    }

    fn sync_active_internal_page(&self) {
        if let Some(tab) = self.tabs.active_tab() {
            if let Some(page) = parse_internal_url(&tab.url) {
                self.send_page_data(tab.id, page);
            }
        }
    }

    fn sync_internal_pages_matching(&self, page: InternalPage) {
        for tab in self.tabs.tabs() {
            if parse_internal_url(&tab.url) == Some(page) {
                self.send_page_data(tab.id, page);
            }
        }
    }

    fn ensure_ext_popup_webview(&mut self) {
        if self.ext_popup_webview.is_some() {
            return;
        }
        // Build extension popup strictly on the "default" profile with NO IPC or custom UI protocol.
        match WebViewBuilder::new_with_web_context(&mut self.web_context)
            .with_browser_extensions_enabled(true)
            .with_profile_name("default")
            .with_url("about:blank")
            .build(&self.ext_popup_window)
        {
            Ok(wv) => {
                let _ = attach_shortcut_hook(&wv.controller(), self.proxy.clone());
                self.ext_popup_webview = Some(wv);
            }
            Err(err) => eprintln!("mybrowser: gagal membuat popup ekstensi: {err}"),
        }
    }

    fn open_extension_action(
        &mut self,
        id: &str,
        anchor_x: Option<f64>,
        anchor_width: Option<f64>,
    ) {
        // Debounce re-open when clicking the same pinned toolbar icon to dismiss.
        if let Some((ref prev_id, closed_at)) = self.last_ext_popup_closed {
            if prev_id == id && closed_at.elapsed() < Duration::from_millis(280) {
                self.last_ext_popup_closed = None;
                return;
            }
        }
        let Some(ext) = self.extensions.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        if !ext.enabled {
            self.hide_popover();
            self.open_or_focus_extensions_page();
            return;
        }
        if let Some(popup_rel) = ext.popup_page.as_deref() {
            let popup_url = format!("chrome-extension://{}/{popup_rel}", ext.id);
            let ax = anchor_x.unwrap_or(self.popover_anchor.0);
            let aw = anchor_width.unwrap_or(self.popover_anchor.1.max(32.0));
            self.hide_popover();
            self.ensure_ext_popup_webview();
            if let Ok(origin) = self.main_window.inner_position() {
                let scale = self.main_window.scale_factor();
                let win_logical = self.main_window.inner_size().to_logical::<f64>(scale);
                let origin_logical = origin.to_logical::<f64>(scale);
                let w = 380.0_f64.min((win_logical.width - 20.0).max(260.0));
                let h = 520.0_f64.min((win_logical.height - self.chrome_height() - 20.0).max(260.0));
                let x = (ax + aw - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                let y = origin_logical.y + self.chrome_height();
                self.ext_popup_window
                    .set_outer_position(LogicalPosition::new(origin_logical.x + x, y));
                self.ext_popup_window
                    .set_inner_size(LogicalSize::new(w, h));
                if let Some(ref wv) = self.ext_popup_webview {
                    let _ = wv.set_bounds(Rect {
                        position: LogicalPosition::new(0.0, 0.0).into(),
                        size: LogicalSize::new(w, h).into(),
                    });
                }
            }
            if let Some(ref wv) = self.ext_popup_webview {
                set_memory_usage_low(wv, false);
                crate::webview_win::navigate_webview(wv, &popup_url);
            }
            self.ext_popup_open = true;
            self.ext_popup_opened_at = Some(Instant::now());
            self.ext_popup_active_id = Some(ext.id);
            show_window_top(self.ext_popup_window.hwnd());
            if let Some(ref wv) = self.ext_popup_webview {
                let _ = wv.focus();
            }
        } else if let Some(options_rel) = ext.options_page.as_deref() {
            self.hide_popover();
            let opt_url = format!("chrome-extension://{}/{options_rel}", ext.id);
            self.open_new_tab(opt_url, false);
        } else {
            self.hide_popover();
            self.open_or_focus_extensions_page();
        }
    }

    fn hide_ext_popup(&mut self) {
        if !self.ext_popup_open {
            return;
        }
        let prev = self.ext_popup_active_id.take();
        self.ext_popup_open = false;
        self.ext_popup_opened_at = None;
        if let Some(id) = prev {
            self.last_ext_popup_closed = Some((id, Instant::now()));
        }
        hide_window(self.ext_popup_window.hwnd());
        if let Some(ref wv) = self.ext_popup_webview {
            crate::webview_win::navigate_webview(wv, "about:blank");
            set_memory_usage_low(wv, true);
        }
    }

    fn open_or_focus_extensions_page(&mut self) {
        if let Some(tid) = self
            .tabs
            .tabs()
            .iter()
            .find(|t| parse_internal_url(&t.url) == Some(InternalPage::Extensions))
            .map(|t| t.id)
        {
            self.tabs.switch_to(tid);
            self.sync_chrome();
            self.persist_session();
        } else {
            self.open_new_tab(InternalPage::Extensions.webview_url(), false);
        }
    }

    fn ensure_default_profile(&mut self) -> Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Profile7> {
        for tab in self.tabs.tabs() {
            if !tab.is_internal && !tab.is_private {
                if let Some(p) = get_profile7(&tab.webview) {
                    return Some(p);
                }
            }
        }
        if self.ext_profile_host.is_none() {
            if let Ok(wv) = WebViewBuilder::new_with_web_context(&mut self.web_context)
                .with_browser_extensions_enabled(true)
                .with_profile_name("default")
                .with_visible(false)
                .with_url("about:blank")
                .build_as_child(&self.main_window)
            {
                set_memory_usage_low(&wv, true);
                self.ext_profile_host = Some(wv);
            }
        }
        self.ext_profile_host.as_ref().and_then(get_profile7)
    }

    fn refresh_extensions(&mut self) {
        if let Some(profile) = self.ensure_default_profile() {
            list_extensions(&profile, self.proxy.clone());
        }
    }

    fn send_page_data(&self, tab_id: u64, _page: InternalPage) {
        let Some(tab) = self.tabs.tab(tab_id) else {
            return;
        };
        if !tab.is_internal {
            return;
        }
        let (filter_status, last_filter_update) = {
            let e = self.shields.engine.borrow();
            (e.filter_status.clone(), e.last_filter_update)
        };

        let payload = serde_json::json!({
            "theme_resolved": self.resolved_theme(),
            "settings": self.store.settings,
            "search_engine_label": self.store.settings.search_engine.label(),
            "bookmarks": self.store.bookmarks,
            "history": self.store.history,
            "downloads": self.store.downloads,
            "extensions": self.extensions,
            "extension_feedback": self.extension_feedback,
            "extension_busy": self.extension_busy,
            "dns_feedback": self.dns_feedback,
            "favicons": self.store.favicons,
            "total_blocked_lifetime": self.store.settings.total_blocked_lifetime,
            "filter_status": filter_status,
            "last_filter_update": last_filter_update,
        });

        if let Ok(json) = serde_json::to_string(&payload) {
            let _ = tab.webview.evaluate_script(&format!(
                "window.__aegisPageData && window.__aegisPageData({json});"
            ));
        }
    }

    fn persist_session(&mut self) {
        if !self.store.settings.restore_session {
            return;
        }
        let mut tabs = Vec::new();
        let mut active_index = 0usize;
        let active_id = self.tabs.active_id();
        for tab in self.tabs.tabs() {
            if tab.is_private {
                continue;
            }
            if active_id == Some(tab.id) {
                active_index = tabs.len();
            }
            tabs.push(SessionTab {
                url: tab.url.clone(),
                title: tab.title.clone(),
            });
        }
        self.store.session = SessionState { active_index, tabs };
        let _ = self.store.save_session(&self.paths);
    }
}

fn build_chrome_webview(
    window: &Window,
    width: f64,
    height: f64,
    bg: (u8, u8, u8, u8),
    context: &mut WebContext,
    proxy: EventLoopProxy<AppEvent>,
) -> Result<WebView, String> {
    let proxy_ipc = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(context)
        .with_browser_extensions_enabled(true)
        .with_profile_name("chromeui")
        .with_custom_protocol(UI_SCHEME.into(), |_id, req| {
            handle_ui_request(&req.uri().to_string())
        })
        .with_ipc_handler(move |req| {
            if is_ui_url(&req.uri().to_string()) {
                let _ = proxy_ipc.send_event(AppEvent::UiCommandFromChrome(req.body().clone()));
            }
        })
        .with_bounds(Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(width.max(1.0), height).into(),
        })
        .with_background_color(bg)
        .with_url(&format!("http://{UI_SCHEME}.localhost/chrome"))
        .build_as_child(window)
        .map_err(|e| format!("Gagal membuat Chrome UI WebView2: {e}"))?;

    if let Err(err) = attach_shortcut_hook(&webview.controller(), proxy) {
        eprintln!("mybrowser: warning attaching chrome shortcut hook: {err}");
    }
    Ok(webview)
}

fn build_sidebar_webview(
    window: &Window,
    win_width: f64,
    win_height: f64,
    chrome_height: f64,
    bg: (u8, u8, u8, u8),
    context: &mut WebContext,
    proxy: EventLoopProxy<AppEvent>,
) -> Result<WebView, String> {
    let proxy_ipc = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(context)
        .with_browser_extensions_enabled(true)
        .with_profile_name("chromeui")
        .with_custom_protocol(UI_SCHEME.into(), |_id, req| {
            handle_ui_request(&req.uri().to_string())
        })
        .with_ipc_handler(move |req| {
            if is_ui_url(&req.uri().to_string()) {
                let _ = proxy_ipc.send_event(AppEvent::UiCommandFromSidebar(req.body().clone()));
            }
        })
        .with_bounds(Rect {
            position: LogicalPosition::new((win_width - SIDEBAR_WIDTH).max(0.0), chrome_height).into(),
            size: LogicalSize::new(SIDEBAR_WIDTH, (win_height - chrome_height).max(1.0)).into(),
        })
        .with_background_color(bg)
        .with_url(&format!("http://{UI_SCHEME}.localhost/sidebar"))
        .build_as_child(window)
        .map_err(|e| format!("Gagal membuat Sidebar WebView2: {e}"))?;

    if let Err(err) = attach_shortcut_hook(&webview.controller(), proxy) {
        eprintln!("mybrowser: warning attaching sidebar shortcut hook: {err}");
    }
    Ok(webview)
}

fn build_popover_webview(
    window: &Window,
    context: &mut WebContext,
    proxy: EventLoopProxy<AppEvent>,
) -> Result<WebView, String> {
    let proxy_ipc = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(context)
        .with_browser_extensions_enabled(true)
        .with_profile_name("chromeui")
        .with_custom_protocol(UI_SCHEME.into(), |_id, req| {
            handle_ui_request(&req.uri().to_string())
        })
        .with_ipc_handler(move |req| {
            if is_ui_url(&req.uri().to_string()) {
                let _ = proxy_ipc.send_event(AppEvent::UiCommandFromPopover(req.body().clone()));
            }
        })
        .with_url(&format!("http://{UI_SCHEME}.localhost/popover"))
        .build(window)
        .map_err(|e| format!("Gagal membuat Popover WebView2: {e}"))?;

    if let Err(err) = attach_shortcut_hook(&webview.controller(), proxy) {
        eprintln!("mybrowser: warning attaching popover shortcut hook: {err}");
    }
    Ok(webview)
}
