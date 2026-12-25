use crate::downloads::{open_file, reveal_in_explorer};
use crate::events::{
    ActiveTabState, AppEvent, BookmarkBarItem, BrowserSnapshot, CustomSearchEngine, ExtensionInfo,
    InternalPage, PermissionEntry, PinnedExtensionItem, PopoverKind, ProfileMeta, ReaderArticle,
    ShieldsPanelState, ShortcutAction, SidebarItemView, SiteCookieSummary, ThemeMode, UI_SCHEME,
    UiCommand, UpdateInfo,
};
use crate::extensions::{
    CRX_PROD_VERSION_FALLBACK, detect_webstore_id_from_url, download_and_extract_webstore,
    extract_extension_id, read_extension_metadata, remove_managed_folder,
};
use crate::import::{detect_available_browsers, format_bookmarks_html, load_chromium_bookmarks};
use crate::omnibox::{
    build_suggestions_with_custom, display_url, extract_host, is_ui_url, parse_internal_url,
    resolve_input_with_custom,
};
use crate::protocols::handle_ui_request;
use crate::shields::ShieldsEngine;
use crate::storage::{
    AppPaths, AppStore, DownloadRecord, DownloadStatus, PasswordEntry, ReadingItem, SessionState,
    SessionTab, SidebarItem, StoredExtensionMeta, Workspace, apply_doh_to_local_state,
    now_unix_secs,
};
use crate::tabs::{
    Tab, TabCreateParams, TabManager, build_tab_webview, content_bounds, content_bounds_with_left,
};
use crate::updater::{check_latest_release, current_version, download_and_validate_update};
use crate::webview_win::{
    SharedDownloads, SharedPermissions, SharedShields, ShieldsRuntimeConfig,
    acquire_profile_instance_lock, add_extension_folder,
    apply_rounded_corners, attach_shortcut_hook, cancel_download, capture_screenshot,
    clear_browsing_data, delete_site_cookies, extract_google_account, extract_reader_article,
    fetch_google_avatar_data_uri, find_next, find_other_mybrowser_window, find_prev,
    find_profile_window, find_start, find_stop, focus_existing_window, generate_secure_password,
    get_profile7, get_webview2_version, go_back, go_forward, hide_window, install_tab_merge_hook,
    is_bare_window_focused, is_cursor_inside_screen_rect, is_window_or_child_active, list_extensions, mark_profile_window,
    navigate_webview, new_shared_downloads,
    new_shared_permissions, open_devtools, pause_download, pick_extension_folder,
    pick_save_html_file, pick_wallpaper_file, query_site_cookies, query_tab_memory_usage, reload,
    remove_extension, reparent_webview, replace_extension_folder, respond_permission,
    resume_download, resume_tab, send_merge_tab, set_extension_enabled, set_memory_usage_low,
    set_preferred_color_scheme, set_tab_muted, set_tab_volume, set_window_bg_color,
    set_zoom_factor, show_print_ui, show_window_no_activate, show_window_top, stop, suspend_tab,
    toggle_media_playback, toggle_picture_in_picture, window_contains_top_band,
};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Fullscreen, Icon, Theme, Window, WindowBuilder};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const CHROME_HEIGHT_BASE: f64 = 90.0;
const CHROME_HEIGHT_VERTICAL: f64 = 48.0;
const BOOKMARKS_BAR_HEIGHT: f64 = 32.0;
const SIDEBAR_WIDTH: f64 = 42.0;
const VTABS_WIDTH_EXPANDED: f64 = 216.0;
const VTABS_WIDTH_COLLAPSED: f64 = 48.0;

struct LaunchArgs {
    url: Option<String>,
    private: bool,
    detached: bool,
    picked: bool,
    pos_x: Option<f64>,
    pos_y: Option<f64>,
    profile_id: String,
}

fn parse_launch_args() -> LaunchArgs {
    let mut out = LaunchArgs {
        url: None,
        private: false,
        detached: false,
        picked: false,
        pos_x: None,
        pos_y: None,
        profile_id: "default".to_string(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--url" => {
                if let Some(v) = it.next() {
                    if !v.trim().is_empty() {
                        out.url = Some(v);
                    }
                }
            }
            "--profile" => {
                if let Some(v) = it.next() {
                    out.profile_id = AppPaths::sanitize_profile_id(&v);
                }
            }
            "--private" => out.private = true,
            "--detached" => out.detached = true,
            "--picked" => out.picked = true,
            "--x" => {
                if let Some(v) = it.next() {
                    out.pos_x = v.parse::<f64>().ok();
                }
            }
            "--y" => {
                if let Some(v) = it.next() {
                    out.pos_y = v.parse::<f64>().ok();
                }
            }
            _ => {}
        }
    }
    out
}

pub fn run() -> Result<(), String> {
    let launch = parse_launch_args();
    // Atomic kernel-level single-instance guard per profile (eliminates launch race conditions).
    let _instance_lock = if !launch.detached {
        match acquire_profile_instance_lock(&launch.profile_id) {
            Some(lock) => Some(lock),
            None => {
                // Another process for this profile is already running or finishing startup.
                let mut found = find_profile_window(&launch.profile_id);
                if found.is_none() {
                    for _ in 0..8 {
                        std::thread::sleep(Duration::from_millis(100));
                        found = find_profile_window(&launch.profile_id);
                        if found.is_some() {
                            break;
                        }
                    }
                }
                if let Some(existing_hwnd) = found {
                    if let Some(ref u) = launch.url {
                        let _ = send_merge_tab(0, existing_hwnd, u, launch.private);
                    }
                    focus_existing_window(existing_hwnd);
                }
                return Ok(());
            }
        }
    } else {
        None
    };
    let paths = AppPaths::discover_for_profile(&launch.profile_id);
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

    let mut wb = WindowBuilder::new()
        .with_title("MyBrowser")
        .with_window_icon(app_icon.clone())
        .with_visible(false)
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(620.0, 420.0));
    if launch.detached {
        if let (Some(x), Some(y)) = (launch.pos_x, launch.pos_y) {
            wb = wb.with_position(LogicalPosition::new((x - 160.0).max(0.0), (y - 24.0).max(0.0)));
        }
    } else {
        wb = wb.with_maximized(true);
    }
    let main_window = wb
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

    let init_base_h = if store.settings.vertical_tabs {
        CHROME_HEIGHT_VERTICAL
    } else {
        CHROME_HEIGHT_BASE
    };
    let init_chrome_h = if store.settings.show_bookmarks_bar {
        init_base_h + BOOKMARKS_BAR_HEIGHT
    } else {
        init_base_h
    };
    let chrome_webview = build_chrome_webview(
        &main_window,
        init_logical.width,
        init_chrome_h,
        init_bg,
        &mut web_context,
        proxy.clone(),
    )?;

    let init_vtabs_w = if store.settings.vertical_tabs {
        if store.settings.vertical_tabs_collapsed {
            VTABS_WIDTH_COLLAPSED
        } else {
            VTABS_WIDTH_EXPANDED
        }
    } else {
        0.0
    };
    let vtabs_webview = build_vtabs_webview(
        &main_window,
        init_logical.height,
        init_chrome_h,
        init_vtabs_w,
        store.settings.vertical_tabs,
        init_bg,
        &mut web_context,
        proxy.clone(),
    )?;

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
    install_tab_merge_hook(main_hwnd, proxy.clone());
    set_window_bg_color(main_hwnd, init_bg.0, init_bg.1, init_bg.2);
    mark_profile_window(main_hwnd, &launch.profile_id);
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

    apply_rounded_corners(popover_window.hwnd());
    apply_rounded_corners(ext_popup_window.hwnd());

    let next_download_id = Arc::new(AtomicU64::new(store.next_download_id()));
    let shared_downloads = new_shared_downloads();
    let shared_permissions = new_shared_permissions(store.permissions.clone());
    let ask_download_location = Arc::new(AtomicBool::new(store.settings.ask_download_location));
    let mut tabs = TabManager::new();
    let c_bounds = content_bounds(init_logical.width, init_logical.height, init_chrome_h, SIDEBAR_WIDTH);

    // Show Chrome-style Profile Picker on normal launch when user has multiple profiles.
    let show_picker_on_launch = !launch.detached
        && !launch.picked
        && launch.url.is_none()
        && store.profiles_config.show_on_startup
        && store.profiles.len() > 1;
    let initial_tabs: Vec<String> = if show_picker_on_launch {
        vec![InternalPage::Profiles.webview_url()]
    } else if let Some(ref u) = launch.url {
        vec![resolve_input_with_custom(
            u,
            store.settings.search_engine,
            &store.settings.custom_search_engines,
        )]
    } else if store.settings.restore_session && !store.session.tabs.is_empty() {
        store.session.tabs.iter().map(|t| t.url.clone()).collect()
    } else {
        vec![resolve_input_with_custom(
            &store.settings.homepage,
            store.settings.search_engine,
            &store.settings.custom_search_engines,
        )]
    };

    let restore_active_idx = if show_picker_on_launch {
        0
    } else {
        store
            .session
            .active_index
            .min(initial_tabs.len().saturating_sub(1))
    };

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
        is_private: launch.private,
        web_context: &mut web_context,
        proxy: proxy.clone(),
        shields: shared_shields.clone(),
        downloads: shared_downloads.clone(),
        permissions: shared_permissions.clone(),
        ask_download_location: ask_download_location.clone(),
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
        downloads_ops: shared_downloads,
        permissions: shared_permissions,
        ask_download_location,
        tabs,
        main_window,
        chrome_webview,
        vtabs_webview,
        sidebar_webview,
        detached_windows: Vec::new(),
        pending_detaches: Vec::new(),
        next_detached_tab_id: 1_000_000,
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
        sidebar_panel_anchor_y: 120.0,
        popover_anchor_y: None,
        tab_menu_id: None,
        find_query: String::new(),
        find_case_sensitive: false,
        find_active_index: 0,
        find_total: 0,
        tab_memory_cache: HashMap::new(),
        omnibox_query: String::new(),
        is_fullscreen: false,
        was_maximized: !launch.detached,
        is_detached: launch.detached,
        system_theme: Theme::Light,
        filter_refresh_in_flight: false,
        dirty_blocked_saves: 0,
        extensions: Vec::new(),
        extension_feedback: String::new(),
        extension_busy: false,
        dns_feedback: String::new(),
        import_feedback: String::new(),
        clear_data_feedback: String::new(),
        update_feedback: String::new(),
        update_available: None,
        update_downloading: false,
        update_progress_pct: 0,
        site_cookies_cache: Vec::new(),
        site_data_feedback: String::new(),
        reader_article: None,
        vault_feedback: String::new(),
        workspace_feedback: String::new(),
        search_feedback: String::new(),
        profile_feedback: String::new(),
        unread_download_done: false,
        download_banner: String::new(),
        pending_permission: None,
        last_profile_launch: None,
        pending_newtab_focus: None,
        window_shown: false,
        webview2_version: get_webview2_version()
            .unwrap_or_else(|| CRX_PROD_VERSION_FALLBACK.to_string()),
        ext_profile_host: None,
    };
    state.system_theme = state.main_window.theme();
    state.sync_theme_to_webviews();
    state.relayout();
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
            std::thread::sleep(Duration::from_millis(650));
            let _ = proxy_d.send_event(AppEvent::EnsureWindowVisible);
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

    // Periodic sleeping-tab check (every 60s, lightweight).
    {
        let proxy_sleep = state.proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            if proxy_sleep.send_event(AppEvent::CheckSleepingTabs).is_err() {
                break;
            }
        });
    }

    // Optional background update check against GitHub Releases.
    if state.store.settings.check_updates_on_start {
        let proxy_upd = state.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let info = check_latest_release();
            let _ = proxy_upd.send_event(AppEvent::UpdateCheckResult(info));
        });
    }

    if auto_update_filters {
        state.start_filter_refresh();
    }

    event_loop.run(move |event, target, control_flow| {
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
                            state.hide_all_windows();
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
                                && state.popover != PopoverKind::Find
                                && state.popover != PopoverKind::Palette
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
                            // After Alt-Tab from another app (e.g. VS Code), Win32 leaves keyboard
                            // focus on the bare shell HWND where WebView2 accelerator hooks don't fire.
                            if state.popover == PopoverKind::None
                                && !state.ext_popup_open
                                && is_bare_window_focused(state.main_window.hwnd())
                            {
                                state.restore_keyboard_focus();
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
                            state.sync_all_detached_chromes();
                            state.sync_active_internal_page();
                            if state.popover != PopoverKind::None {
                                state.sync_popover();
                            }
                        }
                        _ => {}
                    }
                } else if window_id == state.popover_window.id() {
                    match win_event {
                        WindowEvent::Focused(false)
                            if state.popover != PopoverKind::Omnibox
                                && state.popover != PopoverKind::Find
                                && state.popover != PopoverKind::Palette => {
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
                } else if let Some(dw_hwnd) = state
                    .detached_windows
                    .iter()
                    .find(|d| d.window.id() == window_id)
                    .map(|d| d.window.hwnd())
                {
                    match win_event {
                        WindowEvent::CloseRequested => {
                            state.close_detached_window(dw_hwnd);
                        }
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                            state.relayout_detached(dw_hwnd);
                        }
                        WindowEvent::Focused(true) => {
                            if is_bare_window_focused(dw_hwnd) {
                                if let Some(dw) = state
                                    .detached_windows
                                    .iter()
                                    .find(|d| d.window.hwnd() == dw_hwnd)
                                {
                                    if let Some(tab) = dw.active_tab() {
                                        let _ = tab.webview.focus();
                                    } else {
                                        let _ = dw.chrome_webview.focus();
                                    }
                                }
                            }
                        }
                        WindowEvent::ThemeChanged(new_theme) => {
                            state.system_theme = new_theme;
                            state.sync_chrome();
                            state.sync_sidebar();
                            state.sync_all_detached_chromes();
                            state.sync_active_internal_page();
                        }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(AppEvent::ExitApp) => {
                state.hide_all_windows();
                state.persist_session();
                let _ = state.store.save_settings(&state.paths);
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(app_event) => {
                state.handle_event(app_event);
                state.drain_pending_detaches(target);
            }
            _ => {}
        }
    });
}

struct DetachedWindow {
    window: Window,
    chrome_webview: WebView,
    tabs: Vec<Tab>,
    active_tab_id: u64,
    is_fullscreen: bool,
    was_maximized: bool,
}

impl DetachedWindow {
    fn content_bounds(&self) -> Rect {
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let chrome_h = if self.is_fullscreen {
            0.0
        } else {
            CHROME_HEIGHT_BASE
        };
        content_bounds(size.width, size.height, chrome_h, 0.0)
    }

    fn relayout(&self) {
        let scale = self.window.scale_factor();
        let size = self.window.inner_size().to_logical::<f64>(scale);
        let _ = self.chrome_webview.set_visible(!self.is_fullscreen);
        if !self.is_fullscreen {
            let _ = self.chrome_webview.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(size.width.max(1.0), CHROME_HEIGHT_BASE).into(),
            });
        }
        let bounds = self.content_bounds();
        for tab in &self.tabs {
            let _ = tab.webview.set_bounds(bounds);
            let _ = tab.webview.set_visible(tab.id == self.active_tab_id);
        }
    }

    fn switch_to(&mut self, id: u64) {
        if !self.tabs.iter().any(|t| t.id == id) {
            return;
        }
        self.active_tab_id = id;
        for tab in &mut self.tabs {
            let is_vis = tab.id == id;
            if is_vis {
                resume_tab(&tab.webview);
                tab.sleeping = false;
                tab.last_active_at = Instant::now();
            }
            let _ = tab.webview.set_visible(is_vis);
            set_memory_usage_low(&tab.webview, !is_vis);
        }
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.active_tab_id)
    }

    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let id = self.active_tab_id;
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn take_tab(&mut self, id: u64, allow_last: bool) -> Option<Tab> {
        if !allow_last && self.tabs.len() <= 1 {
            return None;
        }
        let pos = self.tabs.iter().position(|t| t.id == id)?;
        let removed = self.tabs.remove(pos);
        if !self.tabs.is_empty() && self.active_tab_id == id {
            let next_idx = pos.min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].id;
            self.switch_to(next_id);
        }
        Some(removed)
    }
}

struct PendingDetach {
    tab_id: u64,
    from_win_hwnd: Option<isize>,
    screen_x: Option<f64>,
    screen_y: Option<f64>,
}

struct BrowserState {
    paths: AppPaths,
    store: AppStore,
    shields: SharedShields,
    downloads_ops: SharedDownloads,
    permissions: SharedPermissions,
    ask_download_location: Arc<AtomicBool>,
    tabs: TabManager,
    main_window: Window,
    chrome_webview: WebView,
    vtabs_webview: WebView,
    sidebar_webview: WebView,
    detached_windows: Vec<DetachedWindow>,
    pending_detaches: Vec<PendingDetach>,
    next_detached_tab_id: u64,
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
    sidebar_panel_anchor_y: f64,
    popover_anchor_y: Option<f64>,
    tab_menu_id: Option<u64>,
    find_query: String,
    find_case_sensitive: bool,
    find_active_index: i32,
    find_total: i32,
    tab_memory_cache: HashMap<u64, (u64, bool)>,
    omnibox_query: String,
    is_fullscreen: bool,
    was_maximized: bool,
    is_detached: bool,
    system_theme: Theme,
    filter_refresh_in_flight: bool,
    dirty_blocked_saves: u64,
    extensions: Vec<ExtensionInfo>,
    extension_feedback: String,
    extension_busy: bool,
    dns_feedback: String,
    import_feedback: String,
    clear_data_feedback: String,
    update_feedback: String,
    update_available: Option<UpdateInfo>,
    update_downloading: bool,
    update_progress_pct: u32,
    site_cookies_cache: Vec<(String, usize)>,
    site_data_feedback: String,
    reader_article: Option<ReaderArticle>,
    vault_feedback: String,
    workspace_feedback: String,
    search_feedback: String,
    profile_feedback: String,
    unread_download_done: bool,
    download_banner: String,
    pending_permission: Option<(u64, String, String, String)>,
    last_profile_launch: Option<(String, Instant)>,
    pending_newtab_focus: Option<Instant>,
    window_shown: bool,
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
        let base = if self.store.settings.vertical_tabs {
            CHROME_HEIGHT_VERTICAL
        } else {
            CHROME_HEIGHT_BASE
        };
        if self.store.settings.show_bookmarks_bar {
            base + BOOKMARKS_BAR_HEIGHT
        } else {
            base
        }
    }

    fn vtabs_width(&self) -> f64 {
        if self.is_fullscreen || !self.store.settings.vertical_tabs {
            0.0
        } else if self.store.settings.vertical_tabs_collapsed {
            VTABS_WIDTH_COLLAPSED
        } else {
            VTABS_WIDTH_EXPANDED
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
        content_bounds_with_left(
            size.width,
            size.height,
            chrome_h,
            self.vtabs_width(),
            self.sidebar_width(),
        )
    }

    fn relayout(&self) {
        let scale = self.main_window.scale_factor();
        let size = self.main_window.inner_size().to_logical::<f64>(scale);
        let bar_h = self.chrome_height();
        let chrome_h = if self.is_fullscreen { 0.0 } else { bar_h };
        let left_w = self.vtabs_width();
        let sb_w = self.sidebar_width();
        let _ = self.chrome_webview.set_visible(!self.is_fullscreen);
        let _ = self.vtabs_webview.set_visible(!self.is_fullscreen && left_w > 0.0);
        let _ = self.sidebar_webview.set_visible(!self.is_fullscreen);
        if !self.is_fullscreen {
            let _ = self.chrome_webview.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(size.width.max(1.0), bar_h).into(),
            });
            if left_w > 0.0 {
                let _ = self.vtabs_webview.set_bounds(Rect {
                    position: LogicalPosition::new(0.0, bar_h).into(),
                    size: LogicalSize::new(left_w, (size.height - bar_h).max(1.0)).into(),
                });
            }
            let _ = self.sidebar_webview.set_bounds(Rect {
                position: LogicalPosition::new((size.width - sb_w).max(0.0), bar_h).into(),
                size: LogicalSize::new(sb_w, (size.height - bar_h).max(1.0)).into(),
            });
        }
        self.tabs.resize_all(content_bounds_with_left(
            size.width,
            size.height,
            chrome_h,
            left_w,
            sb_w,
        ));
    }

    fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::UiCommandFromChrome(raw)
            | AppEvent::UiCommandFromVtabs(raw)
            | AppEvent::UiCommandFromSidebar(raw)
            | AppEvent::UiCommandFromPopover(raw) => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&raw) {
                    self.handle_command(cmd, None);
                }
            }
            AppEvent::UiCommandFromDetachedChrome { win_hwnd, raw } => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&raw) {
                    self.handle_detached_command(win_hwnd, cmd);
                }
            }
            AppEvent::UiCommandFromInternal { tab_id, raw } => {
                if let Ok(cmd) = serde_json::from_str::<UiCommand>(&raw) {
                    if let Some(dw_hwnd) = self
                        .detached_windows
                        .iter()
                        .find(|d| d.tabs.iter().any(|t| t.id == tab_id))
                        .map(|d| d.window.hwnd())
                    {
                        self.handle_detached_command(dw_hwnd, cmd);
                    } else {
                        self.handle_command(cmd, Some(tab_id));
                    }
                }
            }
            AppEvent::TabTitleChanged { tab_id, title } => {
                let mut url_for_history = None;
                let mut is_private = false;
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.title = title.clone();
                    if !tab.is_internal {
                        url_for_history = Some(tab.url.clone());
                        is_private = tab.is_private;
                    }
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.title = title.clone();
                    if !tab.is_internal {
                        url_for_history = Some(tab.url.clone());
                        is_private = tab.is_private;
                    }
                    dw_hwnd_sync = Some(hwnd);
                }
                if !is_private {
                    if let Some(url) = url_for_history {
                        if self.store.update_history_title(&url, &title) {
                            let _ = self.store.save_history(&self.paths);
                        }
                    }
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    self.persist_session();
                }
            }
            AppEvent::TabFaviconChanged {
                tab_id,
                host,
                data_uri,
            } => {
                let mut is_private = false;
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.favicon = Some(data_uri.clone());
                    is_private = tab.is_private;
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.favicon = Some(data_uri.clone());
                    is_private = tab.is_private;
                    dw_hwnd_sync = Some(hwnd);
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
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    if self.popover == PopoverKind::Media {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::TabSourceChanged { tab_id, url } => {
                let cached = extract_host(&url)
                    .and_then(|h| self.store.favicons.get(&h).cloned());
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    let prev_host = extract_host(&tab.url);
                    let next_host = extract_host(&url);
                    if prev_host != next_host {
                        tab.favicon = cached;
                    }
                    tab.url = url;
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    let prev_host = extract_host(&tab.url);
                    let next_host = extract_host(&url);
                    if prev_host != next_host {
                        tab.favicon = cached;
                    }
                    tab.url = url;
                    dw_hwnd_sync = Some(hwnd);
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    self.sync_sidebar();
                }
            }
            AppEvent::TabHistoryChanged {
                tab_id,
                can_go_back,
                can_go_forward,
            } => {
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                    dw_hwnd_sync = Some(hwnd);
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    if self.popover == PopoverKind::Media {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::TabNavigationStarted { tab_id, url } => {
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.url = url;
                    tab.loading = true;
                    tab.reset_blocked();
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.url = url;
                    tab.loading = true;
                    tab.reset_blocked();
                    dw_hwnd_sync = Some(hwnd);
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    if self.tabs.active_id() == Some(tab_id) {
                        if self.popover == PopoverKind::Omnibox || self.popover == PopoverKind::TabCard {
                            self.hide_popover();
                        } else if self.popover == PopoverKind::Shields {
                            self.sync_popover();
                        }
                    }
                    self.sync_chrome();
                }
            }
            AppEvent::TabNavigationCompleted {
                tab_id,
                url,
                success,
            } => {
                let mut record_info = None;
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.url = url.clone();
                    tab.loading = false;
                    if success && !tab.is_internal && !tab.is_private {
                        record_info = Some((url, tab.title.clone()));
                    }
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.url = url.clone();
                    tab.loading = false;
                    if success && !tab.is_internal && !tab.is_private {
                        record_info = Some((url, tab.title.clone()));
                    }
                    dw_hwnd_sync = Some(hwnd);
                }
                if let Some((u, title)) = record_info {
                    self.store.record_history(&u, &title);
                    let _ = self.store.save_history(&self.paths);
                    if dw_hwnd_sync.is_none() {
                        self.apply_saved_zoom(tab_id, &u);
                        if let Some(tab) = self.tabs.tab(tab_id) {
                            if tab.volume < 0.995 {
                                set_tab_volume(&tab.webview, (tab.volume * 100.0).round() as u8);
                            }
                        }
                        self.persist_session();
                    }
                    if let Some(h) = extract_host(&u) {
                        if h == "google.com"
                            || h.ends_with(".google.com")
                            || h == "youtube.com"
                            || h.ends_with(".youtube.com")
                        {
                            if let Some(tab) = self.tabs.tab(tab_id) {
                                extract_google_account(&tab.webview, self.proxy.clone());
                            } else if let Some(dw) = self
                                .detached_windows
                                .iter()
                                .find(|d| d.tabs.iter().any(|t| t.id == tab_id))
                            {
                                if let Some(tab) = dw.tabs.iter().find(|t| t.id == tab_id) {
                                    extract_google_account(&tab.webview, self.proxy.clone());
                                }
                            }
                            // Google mounts its account header bar asynchronously after load.
                            let proxy_r = self.proxy.clone();
                            std::thread::spawn(move || {
                                for delay_ms in [600u64, 1200, 1700] {
                                    std::thread::sleep(Duration::from_millis(delay_ms));
                                    if proxy_r.send_event(AppEvent::RetryGoogleAccountSync(tab_id)).is_err() {
                                        break;
                                    }
                                }
                            });
                        }
                    }
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    if self.popover == PopoverKind::Shields && self.tabs.active_id() == Some(tab_id) {
                        self.sync_popover();
                    }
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
                let resolved = resolve_input_with_custom(
                    &url,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
                );
                self.open_new_tab(resolved, private);
            }
            AppEvent::ShieldsBlocked {
                tab_id,
                blocked_url,
            } => {
                let mut dw_hit: Option<(isize, u64, bool)> = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.record_blocked(blocked_url);
                } else if let Some(dw) = self
                    .detached_windows
                    .iter_mut()
                    .find(|d| d.tabs.iter().any(|t| t.id == tab_id))
                {
                    if let Some(tab) = dw.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.record_blocked(blocked_url);
                        dw_hit = Some((dw.window.hwnd(), tab.blocked_count, dw.active_tab_id == tab_id));
                    }
                }
                self.store.settings.total_blocked_lifetime =
                    self.store.settings.total_blocked_lifetime.saturating_add(1);
                self.dirty_blocked_saves += 1;
                if self.dirty_blocked_saves >= 10 {
                    self.dirty_blocked_saves = 0;
                    let _ = self.store.save_settings(&self.paths);
                }
                if let Some((dw_hwnd, count, is_active)) = dw_hit {
                    if is_active {
                        if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == dw_hwnd) {
                            let _ = dw.chrome_webview.evaluate_script(&format!(
                                "window.__aegisShieldsCount && window.__aegisShieldsCount({count});"
                            ));
                        }
                    }
                } else if self.tabs.active_id() == Some(tab_id) {
                    let count = self.tabs.tab(tab_id).map(|t| t.blocked_count).unwrap_or(0);
                    let _ = self.chrome_webview.evaluate_script(&format!(
                        "window.__aegisShieldsCount && window.__aegisShieldsCount({count});"
                    ));
                    if self.popover == PopoverKind::Shields {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::TabAudioChanged {
                tab_id,
                playing_audio,
                muted,
            } => {
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.playing_audio = playing_audio;
                    tab.muted = muted;
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.playing_audio = playing_audio;
                    tab.muted = muted;
                    dw_hwnd_sync = Some(hwnd);
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    if self.popover == PopoverKind::Media {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::TabSuspendedChanged { tab_id, sleeping } => {
                let mut dw_hwnd_sync = None;
                if let Some(tab) = self.tabs.tab_mut(tab_id) {
                    tab.sleeping = sleeping;
                } else if let Some((hwnd, tab)) = self.find_detached_tab_mut(tab_id) {
                    tab.sleeping = sleeping;
                    dw_hwnd_sync = Some(hwnd);
                }
                if let Some(hwnd) = dw_hwnd_sync {
                    self.sync_detached_chrome(hwnd);
                } else {
                    self.sync_chrome();
                    if self.popover == PopoverKind::Media {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::TabFullscreenChanged {
                tab_id,
                is_fullscreen,
            } => {
                if self.tabs.active_id() == Some(tab_id)
                    || self.tabs.split_secondary_id() == Some(tab_id)
                {
                    self.set_fullscreen_mode(is_fullscreen, false);
                } else if let Some(dw_hwnd) = self
                    .detached_windows
                    .iter()
                    .find(|d| d.active_tab_id == tab_id)
                    .map(|d| d.window.hwnd())
                {
                    self.set_detached_fullscreen(dw_hwnd, is_fullscreen, false);
                }
            }
            AppEvent::MergeTabReceived { url, private } => {
                let resolved = resolve_input_with_custom(
                    &url,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
                );
                self.open_new_tab(resolved, private);
                let _ = self.main_window.set_focus();
            }
            AppEvent::ExitApp => {}
            AppEvent::TabFindUpdated {
                tab_id,
                active_index,
                total,
            } => {
                if self.tabs.active_id() == Some(tab_id) {
                    self.find_active_index = active_index;
                    self.find_total = total;
                    if self.popover == PopoverKind::Find {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::DownloadStarted {
                id,
                url,
                path,
                filename,
                total_bytes,
            } => {
                self.store.push_download(DownloadRecord {
                    id,
                    filename,
                    url,
                    path: path.to_string_lossy().into_owned(),
                    status: DownloadStatus::InProgress,
                    started_at: now_unix_secs(),
                    completed_at: None,
                    bytes_received: 0,
                    total_bytes,
                    can_resume: false,
                });
                let _ = self.store.save_downloads(&self.paths);
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Downloads);
                if self.popover == PopoverKind::Downloads {
                    self.sync_popover();
                }
            }
            AppEvent::DownloadProgress {
                id,
                bytes_received,
                total_bytes,
                paused,
                can_resume,
            } => {
                if let Some(rec) = self.store.downloads.iter_mut().find(|d| d.id == id) {
                    // Never regress a finished/canceled/failed record back to InProgress.
                    if matches!(
                        rec.status,
                        DownloadStatus::Completed | DownloadStatus::Canceled | DownloadStatus::Failed
                    ) {
                        return;
                    }
                    rec.bytes_received = bytes_received;
                    if total_bytes > 0 {
                        rec.total_bytes = total_bytes;
                    }
                    rec.can_resume = can_resume;
                    rec.status = if paused {
                        DownloadStatus::Paused
                    } else {
                        DownloadStatus::InProgress
                    };
                }
                self.sync_internal_pages_matching(InternalPage::Downloads);
                if self.popover == PopoverKind::Downloads {
                    self.sync_popover();
                }
            }
            AppEvent::DownloadCompleted {
                id,
                url,
                path,
                success,
                canceled,
            } => {
                let target_id = if self.store.downloads.iter().any(|d| d.id == id) {
                    Some(id)
                } else {
                    self.store
                        .downloads
                        .iter()
                        .find(|d| {
                            d.url == url
                                && matches!(d.status, DownloadStatus::InProgress | DownloadStatus::Paused)
                        })
                        .map(|d| d.id)
                };
                if let Some(tid) = target_id {
                    self.store.finish_download(tid, path, success, canceled);
                    let _ = self.store.save_downloads(&self.paths);
                }
                self.sync_internal_pages_matching(InternalPage::Downloads);
                if success && !canceled {
                    self.unread_download_done = true;
                    self.download_banner = "Unduhan selesai".to_string();
                    self.sync_chrome();
                    if !self.is_fullscreen {
                        let scale = self.main_window.scale_factor();
                        let win_logical = self.main_window.inner_size().to_logical::<f64>(scale);
                        self.popover_anchor = ((win_logical.width - 78.0).max(8.0), 32.0);
                        self.show_popover_mode(PopoverKind::Downloads, true);
                    }
                } else {
                    self.sync_chrome();
                    if self.popover == PopoverKind::Downloads {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::CheckSleepingTabs => {
                if !self.store.settings.sleeping_tabs_enabled {
                    return;
                }
                let timeout = Duration::from_secs(self.store.settings.sleep_timeout_mins.max(1) * 60);
                let active_id = self.tabs.active_id();
                let split_id = self.tabs.split_secondary_id();
                let candidates: Vec<u64> = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|t| {
                        Some(t.id) != active_id
                            && Some(t.id) != split_id
                            && !t.pinned
                            && !t.is_internal
                            && !t.playing_audio
                            && !t.sleeping
                            && !t.loading
                            && t.last_active_at.elapsed() >= timeout
                    })
                    .map(|t| t.id)
                    .collect();
                for tid in candidates {
                    if let Some(tab) = self.tabs.tab(tid) {
                        suspend_tab(&tab.webview, tid, self.proxy.clone());
                    }
                }
            }
            AppEvent::UpdateCheckResult(info) => {
                let had_update = info.is_some();
                self.update_available = info.clone();
                if let Some(u) = info {
                    self.update_feedback = format!("Versi baru v{} tersedia di GitHub Releases.", u.version);
                } else {
                    self.update_feedback = format!("Anda sudah memakai versi terbaru (v{}).", current_version());
                }
                if had_update {
                    self.sync_chrome();
                }
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            AppEvent::UpdateDownloadProgress { pct, text } => {
                self.update_downloading = true;
                self.update_progress_pct = pct;
                self.update_feedback = text;
                self.sync_internal_pages_matching(InternalPage::Settings);
                if self.popover == PopoverKind::Menu {
                    self.sync_popover();
                }
            }
            AppEvent::UpdateDownloadFailed(err) => {
                self.update_downloading = false;
                self.update_progress_pct = 0;
                self.update_feedback = err;
                self.sync_internal_pages_matching(InternalPage::Settings);
                if self.popover == PopoverKind::Menu {
                    self.sync_popover();
                }
            }
            AppEvent::UpdateReadyToInstall(exe_path) => {
                self.update_downloading = false;
                self.update_progress_pct = 100;
                self.update_feedback = "Memasang pembaruan dan memulai ulang...".into();
                self.hide_all_windows();
                let _ = std::process::Command::new(&exe_path)
                    .arg("--silent-relaunch")
                    .spawn();
                let _ = self.proxy.send_event(AppEvent::ExitApp);
            }
            AppEvent::SiteCookiesLoaded(list) => {
                self.site_cookies_cache = list;
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            AppEvent::SiteCookiesDeleted { domain, deleted } => {
                self.site_data_feedback = format!("{deleted} cookie dihapus untuk {domain}.");
                if let Some(tab) = self.tabs.active_tab() {
                    query_site_cookies(&tab.webview, self.proxy.clone());
                } else {
                    self.sync_internal_pages_matching(InternalPage::Settings);
                }
            }
            AppEvent::ClearBrowsingDataDone(msg) => {
                self.clear_data_feedback = msg;
                self.sync_internal_pages_matching(InternalPage::Settings);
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
                        self.downloads_ops.clone(),
                        self.permissions.clone(),
                        self.ask_download_location.clone(),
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
                        downloads: self.downloads_ops.clone(),
                        permissions: self.permissions.clone(),
                        ask_download_location: self.ask_download_location.clone(),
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
                if self.popover != PopoverKind::None
                    && self.popover != PopoverKind::Omnibox
                    && self.popover != PopoverKind::Find
                    && self.popover != PopoverKind::Palette
                {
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
            AppEvent::ReaderArticleExtracted(article) => {
                self.reader_article = Some(article);
                if let Some(existing_id) = self
                    .tabs
                    .tabs()
                    .iter()
                    .find(|t| parse_internal_url(&t.url) == Some(InternalPage::Reader))
                    .map(|t| t.id)
                {
                    self.tabs.switch_to(existing_id);
                    self.relayout();
                    self.sync_chrome();
                    self.send_page_data(existing_id, InternalPage::Reader);
                } else {
                    self.open_new_tab(InternalPage::Reader.webview_url(), false);
                }
            }
            AppEvent::ScreenshotCaptured { path, bytes, url } => {
                let id = self.next_download_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let filename = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("mybrowser-screenshot.png")
                    .to_string();
                self.store.push_download(DownloadRecord {
                    id,
                    filename,
                    url,
                    path: path.to_string_lossy().into_owned(),
                    status: DownloadStatus::Completed,
                    started_at: now_unix_secs(),
                    completed_at: Some(now_unix_secs()),
                    bytes_received: bytes as u64,
                    total_bytes: bytes as u64,
                    can_resume: false,
                });
                let _ = self.store.save_downloads(&self.paths);
                self.sync_internal_pages_matching(InternalPage::Downloads);
                self.unread_download_done = true;
                self.download_banner = "Screenshot tersimpan".to_string();
                self.sync_chrome();
                if !self.is_fullscreen {
                    let scale = self.main_window.scale_factor();
                    let win_logical = self.main_window.inner_size().to_logical::<f64>(scale);
                    self.popover_anchor = ((win_logical.width - 78.0).max(8.0), 32.0);
                    self.show_popover_mode(PopoverKind::Downloads, true);
                }
            }
            AppEvent::ScreenshotFailed(msg) => {
                eprintln!("mybrowser screenshot error: {msg}");
            }
            AppEvent::PermissionRequested {
                id,
                host,
                kind,
                label,
            } => {
                if let Some((old_id, _, _, _)) = self.pending_permission.take() {
                    respond_permission(old_id, false);
                }
                self.pending_permission = Some((id, host, kind, label));
                self.popover_anchor = (116.0, 32.0);
                self.show_popover(PopoverKind::Permission);
            }
            AppEvent::PasswordGenerated(pw) => {
                if let Some(tab) = self.tabs.active_tab() {
                    if let Ok(json) = serde_json::to_string(&pw) {
                        let _ = tab.webview.evaluate_script(&format!(
                            "window.__aegisGeneratedPassword && window.__aegisGeneratedPassword({json});"
                        ));
                    }
                }
            }
            AppEvent::GoogleAccountDetected {
                name,
                email,
                avatar_url,
            } => {
                self.store.reload_profiles(&self.paths);
                let pid = self.paths.active_profile_id.clone();
                let mut changed = false;
                let mut need_fetch_url: Option<String> = None;
                if let Some(prof) = self.store.profiles.iter_mut().find(|p| p.id == pid) {
                    if let Some(ref nm) = name {
                        let trimmed = nm.trim();
                        if !trimmed.is_empty() && prof.name != trimmed {
                            prof.name = trimmed.to_string();
                            changed = true;
                        }
                    }
                    if let Some(ref em) = email {
                        if prof.email.as_deref() != Some(em.as_str()) {
                            prof.email = Some(em.clone());
                            changed = true;
                        }
                    }
                    if let Some(ref au) = avatar_url {
                        if prof.avatar.is_none() || prof.avatar_url.as_deref() != Some(au.as_str()) {
                            need_fetch_url = Some(au.clone());
                        }
                    }
                }
                if changed {
                    let _ = self.store.save_profiles(&self.paths);
                    self.sync_chrome();
                    self.sync_all_detached_chromes();
                    self.sync_internal_pages_matching(InternalPage::Profiles);
                    self.sync_internal_pages_matching(InternalPage::Settings);
                    if self.popover == PopoverKind::Profiles {
                        self.sync_popover();
                    }
                }
                if let Some(au) = need_fetch_url {
                    let proxy = self.proxy.clone();
                    let pid_bg = pid;
                    std::thread::spawn(move || {
                        if let Some(data_uri) = fetch_google_avatar_data_uri(&au) {
                            let _ = proxy.send_event(AppEvent::ProfileAvatarFetched {
                                profile_id: pid_bg,
                                avatar_url: au,
                                data_uri,
                            });
                        }
                    });
                }
            }
            AppEvent::ProfileAvatarFetched {
                profile_id,
                avatar_url,
                data_uri,
            } => {
                self.store.reload_profiles(&self.paths);
                if let Some(prof) = self.store.profiles.iter_mut().find(|p| p.id == profile_id) {
                    prof.avatar_url = Some(avatar_url);
                    prof.avatar = Some(data_uri);
                    let _ = self.store.save_profiles(&self.paths);
                    self.sync_chrome();
                    self.sync_all_detached_chromes();
                    self.sync_internal_pages_matching(InternalPage::Profiles);
                    self.sync_internal_pages_matching(InternalPage::Settings);
                    if self.popover == PopoverKind::Profiles {
                        self.sync_popover();
                    }
                }
            }
            AppEvent::RetryGoogleAccountSync(tab_id) => {
                if let Some(tab) = self.tabs.tab(tab_id) {
                    if !tab.is_private && !tab.is_internal {
                        extract_google_account(&tab.webview, self.proxy.clone());
                    }
                } else if let Some(dw) = self
                    .detached_windows
                    .iter()
                    .find(|d| d.tabs.iter().any(|t| t.id == tab_id))
                {
                    if let Some(tab) = dw.tabs.iter().find(|t| t.id == tab_id) {
                        if !tab.is_private && !tab.is_internal {
                            extract_google_account(&tab.webview, self.proxy.clone());
                        }
                    }
                }
            }
            AppEvent::EnsureWindowVisible => {
                self.reveal_main_window();
            }
        }
    }

    fn handle_command(&mut self, cmd: UiCommand, source_tab_id: Option<u64>) {
        match cmd {
            UiCommand::ChromeReady => {
                self.sync_chrome();
                self.reveal_main_window();
            }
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
                if page == InternalPage::NewTab {
                    if let Some(at) = self.pending_newtab_focus {
                        if at.elapsed() < Duration::from_millis(1800) {
                            self.pending_newtab_focus = None;
                            self.focus_omnibox_quiet();
                        }
                    }
                }
            }
            UiCommand::NewTab { url, private } => {
                let target = url
                    .map(|u| {
                        resolve_input_with_custom(
                            &u,
                            self.store.settings.search_engine,
                            &self.store.settings.custom_search_engines,
                        )
                    })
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
                if let Some(dw_hwnd) = self
                    .detached_windows
                    .iter()
                    .find(|d| d.tabs.iter().any(|t| t.id == id))
                    .map(|d| d.window.hwnd())
                {
                    if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == dw_hwnd) {
                        dw.switch_to(id);
                        dw.relayout();
                        let _ = dw.window.set_focus();
                    }
                    self.sync_detached_chrome(dw_hwnd);
                    return;
                }
                self.tabs.switch_to(id);
                self.relayout();
                self.sync_chrome();
                self.sync_sidebar();
                self.persist_session();
                self.restore_keyboard_focus();
            }
            UiCommand::ReopenClosedTab => {
                if let Some(entry) = self.tabs.pop_closed_tab() {
                    self.open_new_tab(entry.url, entry.is_private);
                }
            }
            UiCommand::Navigate { input, new_tab } => {
                let target = resolve_input_with_custom(
                    &input,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
                );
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
                let resolved = resolve_input_with_custom(
                    &url,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
                );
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
            UiCommand::ShowSidebarPanel { kind, anchor_y } => {
                self.sidebar_panel_anchor_y = anchor_y;
                if self.popover == kind {
                    self.hide_popover();
                } else {
                    self.show_popover(kind);
                }
            }
            UiCommand::AddReadingItem { title, url } => {
                let clean_url = url.trim().to_string();
                if (clean_url.starts_with("https://") || clean_url.starts_with("http://"))
                    && !self.store.reading_list.iter().any(|r| r.url == clean_url)
                {
                    let clean_title = if title.trim().is_empty() {
                        extract_host(&clean_url).unwrap_or_else(|| clean_url.clone())
                    } else {
                        title.trim().to_string()
                    };
                    let id = self.store.next_reading_id();
                    self.store.reading_list.insert(
                        0,
                        ReadingItem {
                            id,
                            title: clean_title,
                            url: clean_url,
                            read: false,
                            added_at: now_unix_secs(),
                        },
                    );
                    let _ = self.store.save_reading_list(&self.paths);
                    if self.popover == PopoverKind::ReadingList {
                        self.sync_popover();
                    }
                }
            }
            UiCommand::ToggleReadingRead { id } => {
                if let Some(it) = self.store.reading_list.iter_mut().find(|r| r.id == id) {
                    it.read = !it.read;
                    let _ = self.store.save_reading_list(&self.paths);
                }
                if self.popover == PopoverKind::ReadingList {
                    self.sync_popover();
                }
            }
            UiCommand::RemoveReadingItem { id } => {
                self.store.reading_list.retain(|r| r.id != id);
                let _ = self.store.save_reading_list(&self.paths);
                if self.popover == PopoverKind::ReadingList {
                    self.sync_popover();
                }
            }
            UiCommand::SaveNotes { text } => {
                self.store.notes_text = text;
                let _ = self.store.save_notes(&self.paths);
            }
            UiCommand::LoadSiteData => {
                if let Some(tab) = self.tabs.active_tab() {
                    query_site_cookies(&tab.webview, self.proxy.clone());
                }
            }
            UiCommand::DeleteSiteCookies { domain } => {
                if let Some(tab) = self.tabs.active_tab() {
                    delete_site_cookies(&tab.webview, domain, self.proxy.clone());
                }
            }
            UiCommand::ToggleMediaPlayback { id } => {
                if let Some(tab) = self.tabs.tab(id) {
                    toggle_media_playback(&tab.webview);
                }
            }
            UiCommand::SetTabVolume { id, volume } => {
                let pct = volume.min(100);
                if let Some(tab) = self.tabs.tab_mut(id) {
                    tab.volume = (pct as f32) / 100.0;
                    set_tab_volume(&tab.webview, pct);
                }
            }
            UiCommand::ResetSiteZoom { host } => {
                let h = host.trim().to_ascii_lowercase();
                self.store.settings.site_zoom.remove(&h);
                let _ = self.store.save_settings(&self.paths);
                for tab in self.tabs.tabs() {
                    if extract_host(&tab.url).as_deref() == Some(h.as_str()) {
                        set_zoom_factor(&tab.webview, 1.0);
                    }
                }
                if let Some(tab) = self.tabs.active_tab_mut() {
                    if extract_host(&tab.url).as_deref() == Some(h.as_str()) {
                        tab.zoom_factor = 1.0;
                    }
                }
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::VtabsReady => {
                self.sync_vtabs();
            }
            UiCommand::ToggleVerticalTabs => {
                self.store.settings.vertical_tabs = !self.store.settings.vertical_tabs;
                let _ = self.store.save_settings(&self.paths);
                self.relayout();
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::ToggleVerticalTabsCollapse => {
                self.store.settings.vertical_tabs_collapsed =
                    !self.store.settings.vertical_tabs_collapsed;
                let _ = self.store.save_settings(&self.paths);
                self.relayout();
                self.sync_chrome();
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
            UiCommand::PauseDownload { id } => {
                pause_download(&self.downloads_ops, id);
            }
            UiCommand::ResumeDownload { id } => {
                resume_download(&self.downloads_ops, id);
            }
            UiCommand::CancelDownload { id } => {
                cancel_download(&self.downloads_ops, id);
            }
            UiCommand::ImportBookmarks { source } => {
                match load_chromium_bookmarks(&source) {
                    Ok((label, items)) => {
                        let mut added = 0usize;
                        for bm in items {
                            if !self.store.is_bookmarked(&bm.url) {
                                self.store.add_bookmark(&bm.title, &bm.url);
                                added += 1;
                            }
                        }
                        if added > 0 {
                            let _ = self.store.save_bookmarks(&self.paths);
                        }
                        self.import_feedback = format!(
                            "Berhasil mengimpor {added} bookmark baru dari {label}."
                        );
                    }
                    Err(err) => {
                        self.import_feedback = err;
                    }
                }
                self.sync_chrome();
                self.sync_internal_pages_matching(InternalPage::Bookmarks);
                self.sync_internal_pages_matching(InternalPage::NewTab);
            }
            UiCommand::ClearBrowsingData {
                range,
                clear_history,
                clear_site_data,
            } => {
                let range_secs: Option<f64> = match range.as_str() {
                    "1h" => Some(3600.0),
                    "24h" => Some(86400.0),
                    "7d" => Some(7.0 * 86400.0),
                    _ => None,
                };
                if clear_history {
                    if let Some(secs) = range_secs {
                        let cutoff = now_unix_secs().saturating_sub(secs as u64);
                        self.store.history.retain(|h| h.last_visited < cutoff);
                    } else {
                        self.store.clear_history();
                    }
                    let _ = self.store.save_history(&self.paths);
                    self.sync_internal_pages_matching(InternalPage::History);
                }
                if clear_site_data {
                    if let Some(tab) = self.tabs.tabs().iter().find(|t| !t.is_internal && !t.is_private) {
                        clear_browsing_data(
                            &tab.webview,
                            range_secs,
                            clear_history,
                            clear_site_data,
                            self.proxy.clone(),
                        );
                    } else if let Some(host) = self.ext_profile_host.as_ref() {
                        clear_browsing_data(
                            host,
                            range_secs,
                            clear_history,
                            clear_site_data,
                            self.proxy.clone(),
                        );
                    } else {
                        self.clear_data_feedback = "Riwayat lokal berhasil dihapus. Buka tab web dulu untuk menghapus cache/cookie WebView2.".into();
                        self.sync_internal_pages_matching(InternalPage::Settings);
                    }
                } else {
                    self.clear_data_feedback = "Riwayat browsing berhasil dihapus.".into();
                    self.sync_internal_pages_matching(InternalPage::Settings);
                }
            }
            UiCommand::PickCustomWallpaper => {
                if let Some(src) = pick_wallpaper_file(self.main_window.hwnd()) {
                    if let Ok(meta) = std::fs::metadata(&src) {
                        if meta.len() > 0 && meta.len() <= 8 * 1024 * 1024 {
                            if let Ok(bytes) = std::fs::read(&src) {
                                let valid = bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47])
                                    || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
                                    || (bytes.len() >= 12
                                        && &bytes[0..4] == b"RIFF"
                                        && &bytes[8..12] == b"WEBP");
                                if valid && std::fs::write(&self.paths.wallpaper_file, &bytes).is_ok() {
                                    self.store.settings.has_custom_wallpaper = true;
                                    let _ = self.store.save_settings(&self.paths);
                                    for tab in self.tabs.tabs() {
                                        if parse_internal_url(&tab.url) == Some(InternalPage::NewTab) {
                                            reload(&tab.webview);
                                        }
                                    }
                                    self.sync_internal_pages_matching(InternalPage::Settings);
                                }
                            }
                        }
                    }
                }
            }
            UiCommand::ResetCustomWallpaper => {
                let _ = std::fs::remove_file(&self.paths.wallpaper_file);
                self.store.settings.has_custom_wallpaper = false;
                let _ = self.store.save_settings(&self.paths);
                for tab in self.tabs.tabs() {
                    if parse_internal_url(&tab.url) == Some(InternalPage::NewTab) {
                        reload(&tab.webview);
                    }
                }
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::CheckForUpdates => {
                self.update_feedback = "Memeriksa pembaruan di GitHub...".into();
                self.sync_internal_pages_matching(InternalPage::Settings);
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let info = check_latest_release();
                    let _ = proxy.send_event(AppEvent::UpdateCheckResult(info));
                });
            }
            UiCommand::InstallUpdate => {
                if self.update_downloading {
                    return;
                }
                let Some(info) = self.update_available.clone() else {
                    self.update_feedback = "Belum ada pembaruan baru yang terdeteksi.".into();
                    self.sync_internal_pages_matching(InternalPage::Settings);
                    return;
                };
                self.update_downloading = true;
                self.update_progress_pct = 1;
                self.update_feedback = format!("Menyiapkan unduhan v{}...", info.version);
                self.sync_internal_pages_matching(InternalPage::Settings);
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let proxy_cb = proxy.clone();
                    let res = download_and_validate_update(
                        &info.download_url,
                        &info.version,
                        move |pct, text| {
                            let _ = proxy_cb.send_event(AppEvent::UpdateDownloadProgress { pct, text });
                        },
                    );
                    match res {
                        Ok(path) => {
                            let _ = proxy.send_event(AppEvent::UpdateReadyToInstall(path));
                        }
                        Err(err) => {
                            let _ = proxy.send_event(AppEvent::UpdateDownloadFailed(err));
                        }
                    }
                });
            }
            UiCommand::OpenFind => {
                self.show_popover(PopoverKind::Find);
            }
            UiCommand::FindUpdate {
                query,
                case_sensitive,
            } => {
                self.find_query = query.clone();
                self.find_case_sensitive = case_sensitive;
                if let Some(tab) = self.tabs.active_tab() {
                    if query.is_empty() {
                        self.find_active_index = 0;
                        self.find_total = 0;
                        find_stop(&tab.webview);
                        self.sync_popover();
                    } else {
                        find_start(&tab.webview, tab.id, &query, case_sensitive, self.proxy.clone());
                    }
                }
            }
            UiCommand::FindNext => {
                if let Some(tab) = self.tabs.active_tab() {
                    find_next(&tab.webview);
                }
            }
            UiCommand::FindPrev => {
                if let Some(tab) = self.tabs.active_tab() {
                    find_prev(&tab.webview);
                }
            }
            UiCommand::FindClose => {
                if let Some(tab) = self.tabs.active_tab() {
                    find_stop(&tab.webview);
                }
                self.find_active_index = 0;
                self.find_total = 0;
                self.hide_popover();
            }
            UiCommand::ShowTabMenu {
                id,
                anchor_x,
                anchor_width,
                anchor_y,
            } => {
                if self.tabs.tab(id).is_some() {
                    self.tab_menu_id = Some(id);
                    self.popover_anchor = (anchor_x, anchor_width);
                    self.popover_anchor_y = anchor_y;
                    self.show_popover(PopoverKind::TabMenu);
                }
            }
            UiCommand::TogglePinTab { id } => {
                self.tabs.toggle_pin_tab(id);
                self.sync_chrome();
            }
            UiCommand::DuplicateTab { id } => {
                if let Some(url) = self.tabs.tab(id).map(|t| t.url.clone()) {
                    let private = self.tabs.tab(id).map(|t| t.is_private).unwrap_or(false);
                    self.open_new_tab(url, private);
                }
            }
            UiCommand::ToggleMuteTab { id } => {
                if let Some(tab) = self.tabs.tab_mut(id) {
                    let next = !tab.muted;
                    tab.muted = next;
                    set_tab_muted(&tab.webview, next);
                }
                self.sync_chrome();
            }
            UiCommand::CloseOtherTabs { id } => {
                self.tabs.close_other_tabs(id);
                self.relayout();
                self.sync_chrome();
                self.persist_session();
            }
            UiCommand::CloseTabsRight { id } => {
                self.tabs.close_tabs_right(id);
                self.relayout();
                self.sync_chrome();
                self.persist_session();
            }
            UiCommand::MoveTab { id, to_index } => {
                self.tabs.move_tab(id, to_index);
                self.sync_chrome();
                self.persist_session();
            }
            UiCommand::DetachTab {
                id,
                screen_x,
                screen_y,
            } => {
                let self_hwnd = self.main_window.hwnd();
                let scale = self.main_window.scale_factor();
                let drop_pt = match (screen_x, screen_y) {
                    (Some(x), Some(y)) => {
                        Some(((x * scale).round() as i32, (y * scale).round() as i32))
                    }
                    _ => None,
                };
                // 1. Check in-process detached windows first -> zero-reload SetParentWindow reparenting!
                if let Some((px, py)) = drop_pt {
                    if let Some(target_hwnd) = self
                        .detached_windows
                        .iter()
                        .find(|d| window_contains_top_band(d.window.hwnd(), px, py))
                        .map(|d| d.window.hwnd())
                    {
                        self.reparent_tab_from_main_to_detached(id, target_hwnd);
                        return;
                    }
                }
                // 2. Fallback for externally launched separate MyBrowser process -> WM_COPYDATA.
                if let Some(target_hwnd) =
                    drop_pt.and_then(|pt| find_other_mybrowser_window(self_hwnd, Some(pt)))
                {
                    self.merge_tab_into_window(id, target_hwnd);
                    return;
                }
                // 3. Normal tear-off into a brand-new in-process DetachedWindow (zero reload!).
                if self.tabs.tabs().len() > 1 && self.tabs.tab(id).is_some() {
                    self.pending_detaches.push(PendingDetach {
                        tab_id: id,
                        from_win_hwnd: None,
                        screen_x,
                        screen_y,
                    });
                }
            }
            UiCommand::MergeTabToOtherWindow { id } => {
                if let Some(target_hwnd) = self.detached_windows.first().map(|d| d.window.hwnd()) {
                    self.reparent_tab_from_main_to_detached(id, target_hwnd);
                    return;
                }
                let self_hwnd = self.main_window.hwnd();
                if let Some(target_hwnd) = find_other_mybrowser_window(self_hwnd, None) {
                    self.merge_tab_into_window(id, target_hwnd);
                }
            }
            UiCommand::CreateTabGroup {
                tab_id,
                name,
                color,
            } => {
                self.tabs.create_group(tab_id, name, color);
                self.sync_chrome();
            }
            UiCommand::AddTabToGroup { tab_id, group_id } => {
                self.tabs.add_to_group(tab_id, group_id);
                self.sync_chrome();
            }
            UiCommand::RemoveTabFromGroup { tab_id } => {
                self.tabs.remove_from_group(tab_id);
                self.sync_chrome();
            }
            UiCommand::ToggleGroupCollapse { group_id } => {
                self.tabs.toggle_group_collapse(group_id);
                self.sync_chrome();
            }
            UiCommand::OpenSplitView { tab_id } => {
                self.tabs.set_split_secondary(Some(tab_id));
                self.relayout();
                self.sync_chrome();
            }
            UiCommand::CloseSplitView => {
                self.tabs.set_split_secondary(None);
                self.relayout();
                self.sync_chrome();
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
                sleeping_tabs_enabled,
                sleep_timeout_mins,
                check_updates_on_start,
                show_ntp_stats,
                ask_download_location,
                vertical_tabs,
                vertical_tabs_collapsed,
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
                if let Some(v) = sleeping_tabs_enabled {
                    self.store.settings.sleeping_tabs_enabled = v;
                }
                if let Some(v) = sleep_timeout_mins {
                    self.store.settings.sleep_timeout_mins = v.clamp(1, 240);
                }
                if let Some(v) = check_updates_on_start {
                    self.store.settings.check_updates_on_start = v;
                }
                if let Some(v) = show_ntp_stats {
                    self.store.settings.show_ntp_stats = v;
                }
                if let Some(v) = ask_download_location {
                    self.store.settings.ask_download_location = v;
                    self.ask_download_location.store(v, Ordering::Release);
                }
                if let Some(v) = vertical_tabs {
                    if self.store.settings.vertical_tabs != v {
                        self.store.settings.vertical_tabs = v;
                        bar_changed = true;
                    }
                }
                if let Some(v) = vertical_tabs_collapsed {
                    if self.store.settings.vertical_tabs_collapsed != v {
                        self.store.settings.vertical_tabs_collapsed = v;
                        bar_changed = true;
                    }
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
                anchor_y,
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
                if anchor_y.is_none() {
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
                }
                self.hovered_tab = Some((id, anchor_x, anchor_width));
                self.popover_anchor = (anchor_x, anchor_width);
                self.popover_anchor_y = anchor_y;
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
                let next = !self.is_fullscreen;
                self.set_fullscreen_mode(next, !next);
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
            UiCommand::OpenPalette => {
                self.show_popover(PopoverKind::Palette);
            }
            UiCommand::OpenReaderMode => {
                if let Some(tab) = self.tabs.active_tab() {
                    if !tab.is_internal {
                        extract_reader_article(&tab.webview, tab.url.clone(), self.proxy.clone());
                    }
                }
            }
            UiCommand::CaptureScreenshot => {
                self.hide_popover();
                if let Some(tab) = self.tabs.active_tab() {
                    capture_screenshot(
                        &tab.webview,
                        self.paths.downloads_dir.clone(),
                        tab.url.clone(),
                        self.proxy.clone(),
                    );
                }
            }
            UiCommand::TogglePiP => {
                if let Some(tab) = self.tabs.active_tab() {
                    if !tab.is_internal {
                        toggle_picture_in_picture(&tab.webview);
                    }
                }
            }
            UiCommand::ExportBookmarksHtml => {
                if let Some(dest) = pick_save_html_file(
                    self.main_window.hwnd(),
                    "mybrowser-bookmarks.html",
                ) {
                    let html = format_bookmarks_html(&self.store.bookmarks);
                    match std::fs::write(&dest, html.as_bytes()) {
                        Ok(()) => {
                            self.import_feedback =
                                format!("Berhasil mengekspor bookmark ke {}.", dest.display());
                        }
                        Err(err) => {
                            self.import_feedback = format!("Gagal mengekspor bookmark: {err}");
                        }
                    }
                    self.sync_internal_pages_matching(InternalPage::Bookmarks);
                }
            }
            UiCommand::SaveWorkspace { name } => {
                let clean = name.trim();
                let tabs: Vec<SessionTab> = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|t| !t.is_private)
                    .map(|t| SessionTab {
                        url: t.url.clone(),
                        title: t.title.clone(),
                    })
                    .collect();
                if !clean.is_empty() && !tabs.is_empty() {
                    let id = self.store.next_workspace_id();
                    self.store.workspaces.insert(
                        0,
                        Workspace {
                            id,
                            name: clean.to_string(),
                            tabs,
                            created_at: now_unix_secs(),
                        },
                    );
                    let _ = self.store.save_workspaces(&self.paths);
                    self.workspace_feedback = format!("Workspace \"{clean}\" disimpan.");
                    self.sync_internal_pages_matching(InternalPage::Workspaces);
                }
            }
            UiCommand::OpenWorkspace { id, replace } => {
                let Some(ws) = self.store.workspaces.iter().find(|w| w.id == id).cloned() else {
                    return;
                };
                let urls: Vec<String> = ws
                    .tabs
                    .iter()
                    .map(|t| {
                        resolve_input_with_custom(
                            &t.url,
                            self.store.settings.search_engine,
                            &self.store.settings.custom_search_engines,
                        )
                    })
                    .collect();
                if !urls.is_empty() {
                    if replace {
                        let old_ids: Vec<u64> = self.tabs.tabs().iter().map(|t| t.id).collect();
                        for u in &urls {
                            self.open_new_tab(u.clone(), false);
                        }
                        for oid in old_ids {
                            self.tabs.close_tab(oid);
                        }
                        self.relayout();
                        self.sync_chrome();
                        self.persist_session();
                    } else {
                        for u in urls {
                            self.open_new_tab(u, false);
                        }
                    }
                    self.workspace_feedback = format!("Workspace \"{}\" dibuka.", ws.name);
                    self.sync_internal_pages_matching(InternalPage::Workspaces);
                }
            }
            UiCommand::UpdateWorkspace { id } => {
                let tabs: Vec<SessionTab> = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|t| !t.is_private)
                    .map(|t| SessionTab {
                        url: t.url.clone(),
                        title: t.title.clone(),
                    })
                    .collect();
                if let Some(ws) = self.store.workspaces.iter_mut().find(|w| w.id == id) {
                    ws.tabs = tabs;
                    let name = ws.name.clone();
                    let _ = self.store.save_workspaces(&self.paths);
                    self.workspace_feedback = format!("Workspace \"{name}\" diperbarui.");
                    self.sync_internal_pages_matching(InternalPage::Workspaces);
                }
            }
            UiCommand::RenameWorkspace { id, name } => {
                let clean = name.trim();
                if !clean.is_empty() {
                    if let Some(ws) = self.store.workspaces.iter_mut().find(|w| w.id == id) {
                        ws.name = clean.to_string();
                        let _ = self.store.save_workspaces(&self.paths);
                        self.workspace_feedback = format!("Nama diubah menjadi \"{clean}\".");
                        self.sync_internal_pages_matching(InternalPage::Workspaces);
                    }
                }
            }
            UiCommand::DeleteWorkspace { id } => {
                self.store.workspaces.retain(|w| w.id != id);
                let _ = self.store.save_workspaces(&self.paths);
                self.workspace_feedback = "Workspace dihapus.".into();
                self.sync_internal_pages_matching(InternalPage::Workspaces);
            }
            UiCommand::AddPassword {
                site,
                username,
                password,
            } => {
                let s = site.trim();
                let u = username.trim();
                if !s.is_empty() && !u.is_empty() && !password.is_empty() {
                    if let Some(existing) = self
                        .store
                        .passwords
                        .iter_mut()
                        .find(|p| p.site.eq_ignore_ascii_case(s) && p.username == u)
                    {
                        existing.password = password;
                        existing.updated_at = now_unix_secs();
                    } else {
                        let id = self.store.next_password_id();
                        self.store.passwords.insert(
                            0,
                            PasswordEntry {
                                id,
                                site: s.to_string(),
                                username: u.to_string(),
                                password,
                                updated_at: now_unix_secs(),
                            },
                        );
                    }
                    match self.store.save_passwords(&self.paths) {
                        Ok(()) => {
                            self.vault_feedback = "Kredensial disimpan terenkripsi (DPAPI Windows).".into();
                        }
                        Err(err) => {
                            self.vault_feedback = format!("Gagal mengenkripsi sandi: {err}");
                        }
                    }
                    self.sync_internal_pages_matching(InternalPage::Passwords);
                }
            }
            UiCommand::DeletePassword { id } => {
                self.store.passwords.retain(|p| p.id != id);
                let _ = self.store.save_passwords(&self.paths);
                self.vault_feedback = "Entri sandi dihapus.".into();
                self.sync_internal_pages_matching(InternalPage::Passwords);
            }
            UiCommand::SaveCustomSearchEngine {
                name,
                keyword,
                url_template,
            } => {
                let n = name.trim();
                let k = keyword.trim().to_ascii_lowercase();
                let t = url_template.trim();
                let valid_url = (t.to_ascii_lowercase().starts_with("https://")
                    || t.to_ascii_lowercase().starts_with("http://"))
                    && t.contains("%s")
                    && !t.contains(char::is_whitespace);
                if n.is_empty() || k.is_empty() || k.contains(char::is_whitespace) || !valid_url {
                    self.search_feedback =
                        "Isi nama, kata kunci tanpa spasi (mis. @yt), dan URL http/https dengan %s.".into();
                } else {
                    if let Some(ex) = self
                        .store
                        .settings
                        .custom_search_engines
                        .iter_mut()
                        .find(|e| e.keyword.eq_ignore_ascii_case(&k))
                    {
                        ex.name = n.to_string();
                        ex.url_template = t.to_string();
                    } else {
                        self.store.settings.custom_search_engines.push(CustomSearchEngine {
                            name: n.to_string(),
                            keyword: k.clone(),
                            url_template: t.to_string(),
                        });
                    }
                    let _ = self.store.save_settings(&self.paths);
                    self.search_feedback = format!("Mesin pencari {k} tersimpan.");
                }
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::DeleteCustomSearchEngine { keyword } => {
                let kl = keyword.trim().to_ascii_lowercase();
                self.store
                    .settings
                    .custom_search_engines
                    .retain(|e| !e.keyword.eq_ignore_ascii_case(&kl));
                let _ = self.store.save_settings(&self.paths);
                self.search_feedback = "Mesin pencari kustom dihapus.".into();
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::RunPaletteAction { action } => {
                self.hide_popover();
                match action.as_str() {
                    "new_tab" => self.open_new_tab(InternalPage::NewTab.webview_url(), false),
                    "private_tab" => self.open_new_tab("about:blank".into(), true),
                    "reader" => self.handle_command(UiCommand::OpenReaderMode, None),
                    "screenshot" => self.handle_command(UiCommand::CaptureScreenshot, None),
                    "pip" => self.handle_command(UiCommand::TogglePiP, None),
                    "export_bookmarks" => self.handle_command(UiCommand::ExportBookmarksHtml, None),
                    "workspaces" => self.open_new_tab(InternalPage::Workspaces.webview_url(), false),
                    "passwords" => self.open_new_tab(InternalPage::Passwords.webview_url(), false),
                    "bookmarks" => self.open_new_tab(InternalPage::Bookmarks.webview_url(), false),
                    "history" => self.open_new_tab(InternalPage::History.webview_url(), false),
                    "downloads" => self.open_new_tab(InternalPage::Downloads.webview_url(), false),
                    "extensions" => self.open_new_tab(InternalPage::Extensions.webview_url(), false),
                    "settings" => self.open_new_tab(InternalPage::Settings.webview_url(), false),
                    "fullscreen" => self.handle_command(UiCommand::ToggleFullscreen, None),
                    "update" => self.handle_command(UiCommand::CheckForUpdates, None),
                    "find" => self.show_popover(PopoverKind::Find),
                    "print" => self.handle_command(UiCommand::PrintPage, None),
                    "translate" => self.handle_command(UiCommand::TranslatePage, None),
                    "close_dupes" => self.handle_command(UiCommand::CloseDuplicateTabs, None),
                    "auto_group" => self.handle_command(UiCommand::AutoGroupTabsByDomain, None),
                    "vertical_tabs" => self.handle_command(UiCommand::ToggleVerticalTabs, None),
                    "tab_search" => self.show_popover(PopoverKind::TabSearch),
                    "media" => self.show_popover(PopoverKind::Media),
                    "reading_list" => {
                        self.sidebar_panel_anchor_y = 120.0;
                        self.show_popover(PopoverKind::ReadingList);
                    }
                    "notes" => {
                        self.sidebar_panel_anchor_y = 160.0;
                        self.show_popover(PopoverKind::Notes);
                    }
                    _ => {}
                }
            }
            UiCommand::PrintPage => {
                if let Some(tab) = self.tabs.active_tab() {
                    show_print_ui(&tab.webview);
                }
            }
            UiCommand::TranslatePage => {
                let target_opt = self.tabs.active_tab().and_then(|t| {
                    if !t.is_internal
                        && (t.url.starts_with("https://") || t.url.starts_with("http://"))
                    {
                        let enc: String = url::form_urlencoded::byte_serialize(t.url.as_bytes()).collect();
                        Some(format!("https://translate.google.com/translate?sl=auto&tl=id&u={enc}"))
                    } else {
                        None
                    }
                });
                if let Some(u) = target_opt {
                    self.open_new_tab(u, false);
                }
            }
            UiCommand::CloseDuplicateTabs => {
                self.tabs.close_duplicate_tabs();
                self.relayout();
                self.sync_chrome();
                self.persist_session();
            }
            UiCommand::AutoGroupTabsByDomain => {
                self.tabs.auto_group_by_domain();
                self.sync_chrome();
            }
            UiCommand::RespondPermission {
                id,
                allow,
                remember,
            } => {
                if let Some((pid, host, kind, _)) = self.pending_permission.take() {
                    if pid == id {
                        respond_permission(pid, allow);
                        if remember {
                            let key = format!("{host}|{kind}");
                            let val = if allow { "allow" } else { "deny" }.to_string();
                            self.permissions.borrow_mut().insert(key.clone(), val.clone());
                            self.store.permissions.insert(key, val);
                            let _ = self.store.save_permissions(&self.paths);
                            self.sync_internal_pages_matching(InternalPage::Settings);
                        }
                    } else {
                        respond_permission(pid, false);
                    }
                }
                self.hide_popover();
            }
            UiCommand::DeleteSitePermission { key } => {
                self.permissions.borrow_mut().remove(&key);
                self.store.permissions.remove(&key);
                let _ = self.store.save_permissions(&self.paths);
                self.sync_internal_pages_matching(InternalPage::Settings);
            }
            UiCommand::GeneratePassword { length, symbols } => {
                let pw = generate_secure_password(length as usize, symbols);
                let _ = self.proxy.send_event(AppEvent::PasswordGenerated(pw));
            }
            UiCommand::QuickCreateProfile => {
                self.store.reload_profiles(&self.paths);
                let (id, name) = self.store.next_profile_name();
                let palette = ["emerald", "amber", "rose", "violet", "slate", "blue"];
                let chosen_color = palette[self.store.profiles.len() % palette.len()].to_string();
                self.store.profiles.push(ProfileMeta {
                    id: id.clone(),
                    name,
                    color: chosen_color,
                    email: None,
                    avatar: None,
                    avatar_url: None,
                });
                let _ = self.store.save_profiles(&self.paths);
                self.spawn_or_focus_profile(&id);
                if self.is_only_picker_tab() {
                    self.hide_all_windows();
                    let _ = self.proxy.send_event(AppEvent::ExitApp);
                    return;
                }
                self.hide_popover();
                self.sync_internal_pages_matching(InternalPage::Settings);
                self.sync_internal_pages_matching(InternalPage::Profiles);
                self.sync_chrome();
            }
            UiCommand::CreateProfile {
                name,
                color,
                open_now,
            } => {
                self.store.reload_profiles(&self.paths);
                let (id, clean_name) = if name.trim().is_empty() {
                    self.store.next_profile_name()
                } else {
                    let n = name.trim().to_string();
                    (AppPaths::sanitize_profile_id(&n), n)
                };
                if id == "default" {
                    self.profile_feedback = "Masukkan nama profil yang valid.".into();
                } else if self.store.profiles.iter().any(|p| p.id == id) {
                    self.profile_feedback = format!("Profil \"{clean_name}\" sudah ada.");
                } else {
                    let palette = ["emerald", "amber", "rose", "violet", "slate", "blue"];
                    let chosen_color = color
                        .filter(|c| !c.trim().is_empty())
                        .unwrap_or_else(|| palette[self.store.profiles.len() % palette.len()].to_string());
                    self.store.profiles.push(ProfileMeta {
                        id: id.clone(),
                        name: clean_name.clone(),
                        color: chosen_color,
                        email: None,
                        avatar: None,
                        avatar_url: None,
                    });
                    let _ = self.store.save_profiles(&self.paths);
                    self.profile_feedback = format!("Profil \"{clean_name}\" dibuat.");
                    if open_now {
                        self.spawn_or_focus_profile(&id);
                        if self.is_only_picker_tab() {
                            self.hide_all_windows();
                            let _ = self.proxy.send_event(AppEvent::ExitApp);
                            return;
                        }
                    }
                }
                self.sync_internal_pages_matching(InternalPage::Settings);
                self.sync_internal_pages_matching(InternalPage::Profiles);
                self.sync_chrome();
            }
            UiCommand::LaunchProfile { id } => {
                let pid = AppPaths::sanitize_profile_id(&id);
                if pid == self.paths.active_profile_id {
                    self.hide_popover();
                    focus_existing_window(self.main_window.hwnd());
                    return;
                }
                // Keep current profile open so multiple profiles run side-by-side.
                // Same-profile deduplication is still enforced by the per-profile mutex.
                self.hide_popover();
                self.spawn_or_focus_profile(&pid);
                if self.is_only_picker_tab() {
                    self.hide_all_windows();
                    let _ = self.proxy.send_event(AppEvent::ExitApp);
                }
            }
            UiCommand::SelectProfileOnLaunch { id } => {
                let pid = AppPaths::sanitize_profile_id(&id);
                if pid == self.paths.active_profile_id {
                    // Enter this active profile instantly with zero process restart.
                    let picker_only = self.is_only_picker_tab();
                    if picker_only {
                        let urls: Vec<String> = if self.store.settings.restore_session
                            && !self.store.session.tabs.is_empty()
                        {
                            self.store.session.tabs.iter().map(|t| t.url.clone()).collect()
                        } else {
                            vec![resolve_input_with_custom(
                                &self.store.settings.homepage,
                                self.store.settings.search_engine,
                                &self.store.settings.custom_search_engines,
                            )]
                        };
                        let picker_id = self.tabs.active_id();
                        for u in urls {
                            self.open_new_tab(u, false);
                        }
                        if let Some(old_id) = picker_id {
                            self.tabs.close_tab(old_id);
                        }
                        self.relayout();
                        self.sync_chrome();
                        self.sync_sidebar();
                        self.persist_session();
                    } else if let Some(tid) = self.tabs.active_id() {
                        if self
                            .tabs
                            .tab(tid)
                            .and_then(|t| parse_internal_url(&t.url))
                            == Some(InternalPage::Profiles)
                        {
                            self.close_tab(tid);
                        }
                    }
                } else {
                    self.spawn_or_focus_profile(&pid);
                    if self.is_only_picker_tab() {
                        self.hide_all_windows();
                        let _ = self.proxy.send_event(AppEvent::ExitApp);
                    }
                }
            }
            UiCommand::SetShowProfilePicker { enabled } => {
                self.store.profiles_config.show_on_startup = enabled;
                let _ = self.store.save_profiles_config(&self.paths);
                self.sync_internal_pages_matching(InternalPage::Profiles);
            }
            UiCommand::DeleteProfile { id } => {
                let pid = AppPaths::sanitize_profile_id(&id);
                if pid == "default" || pid == self.paths.active_profile_id {
                    self.profile_feedback =
                        "Profil Default atau profil yang sedang aktif tidak bisa dihapus.".into();
                } else {
                    self.store.profiles.retain(|p| p.id != pid);
                    let _ = self.store.save_profiles(&self.paths);
                    let dir = AppPaths::base_root().join("profiles").join(&pid);
                    let _ = std::fs::remove_dir_all(&dir);
                    self.profile_feedback = "Profil dihapus.".into();
                }
                self.sync_internal_pages_matching(InternalPage::Settings);
                self.sync_internal_pages_matching(InternalPage::Profiles);
            }
        }
    }

    fn handle_shortcut(&mut self, action: ShortcutAction) {
        if let Some(dw_hwnd) = self.focused_detached_hwnd() {
            match action {
                ShortcutAction::NewTab => {
                    self.open_tab_in_detached(dw_hwnd, InternalPage::NewTab.webview_url(), false);
                    return;
                }
                ShortcutAction::NewPrivateTab => {
                    self.open_tab_in_detached(dw_hwnd, "about:blank".to_string(), true);
                    return;
                }
                ShortcutAction::CloseTab => {
                    let active = self
                        .detached_windows
                        .iter()
                        .find(|d| d.window.hwnd() == dw_hwnd)
                        .map(|d| d.active_tab_id);
                    if let Some(id) = active {
                        self.close_detached_tab(dw_hwnd, id);
                    }
                    return;
                }
                ShortcutAction::NextTab | ShortcutAction::PrevTab => {
                    let delta: isize = if matches!(action, ShortcutAction::NextTab) { 1 } else { -1 };
                    if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == dw_hwnd) {
                        if dw.tabs.len() >= 2 {
                            let cur = dw.tabs.iter().position(|t| t.id == dw.active_tab_id).unwrap_or(0) as isize;
                            let len = dw.tabs.len() as isize;
                            let next = ((cur + delta) % len + len) % len;
                            let tid = dw.tabs[next as usize].id;
                            dw.switch_to(tid);
                            dw.relayout();
                        }
                    }
                    self.sync_detached_chrome(dw_hwnd);
                    return;
                }
                ShortcutAction::SwitchTabIndex(idx) => {
                    if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == dw_hwnd) {
                        let target = if idx == 8 { dw.tabs.last() } else { dw.tabs.get(idx) };
                        if let Some(tid) = target.map(|t| t.id) {
                            dw.switch_to(tid);
                            dw.relayout();
                        }
                    }
                    self.sync_detached_chrome(dw_hwnd);
                    return;
                }
                ShortcutAction::FocusOmnibox => {
                    if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == dw_hwnd) {
                        if dw.is_fullscreen {
                            self.set_detached_fullscreen(dw_hwnd, false, false);
                        }
                    }
                    if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == dw_hwnd) {
                        let _ = dw.chrome_webview.focus();
                        let _ = dw.chrome_webview.evaluate_script(
                            "window.__aegisFocusOmnibox && window.__aegisFocusOmnibox();",
                        );
                    }
                    return;
                }
                ShortcutAction::Reload => {
                    self.handle_detached_command(dw_hwnd, UiCommand::Reload);
                    return;
                }
                ShortcutAction::Back => {
                    self.handle_detached_command(dw_hwnd, UiCommand::Back);
                    return;
                }
                ShortcutAction::Forward => {
                    self.handle_detached_command(dw_hwnd, UiCommand::Forward);
                    return;
                }
                ShortcutAction::ToggleBookmark => {
                    self.handle_detached_command(dw_hwnd, UiCommand::ToggleBookmark);
                    return;
                }
                ShortcutAction::ToggleFullscreen => {
                    self.handle_detached_command(dw_hwnd, UiCommand::ToggleFullscreen);
                    return;
                }
                ShortcutAction::ToggleDevTools => {
                    if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == dw_hwnd) {
                        if let Some(tab) = dw.active_tab() {
                            open_devtools(&tab.webview);
                        }
                    }
                    return;
                }
                ShortcutAction::Print => {
                    if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == dw_hwnd) {
                        if let Some(tab) = dw.active_tab() {
                            show_print_ui(&tab.webview);
                        }
                    }
                    return;
                }
                ShortcutAction::Translate => {
                    let target_opt = self
                        .detached_windows
                        .iter()
                        .find(|d| d.window.hwnd() == dw_hwnd)
                        .and_then(|d| d.active_tab())
                        .and_then(|t| {
                            if !t.is_internal
                                && (t.url.starts_with("https://") || t.url.starts_with("http://"))
                            {
                                let enc: String =
                                    url::form_urlencoded::byte_serialize(t.url.as_bytes()).collect();
                                Some(format!("https://translate.google.com/translate?sl=auto&tl=id&u={enc}"))
                            } else {
                                None
                            }
                        });
                    if let Some(u) = target_opt {
                        self.open_tab_in_detached(dw_hwnd, u, false);
                    }
                    return;
                }
                ShortcutAction::Escape => {
                    let dw_fs = self
                        .detached_windows
                        .iter()
                        .find(|d| d.window.hwnd() == dw_hwnd)
                        .map(|d| d.is_fullscreen)
                        .unwrap_or(false);
                    if dw_fs {
                        self.set_detached_fullscreen(dw_hwnd, false, true);
                    } else if self
                        .detached_windows
                        .iter()
                        .find(|d| d.window.hwnd() == dw_hwnd)
                        .and_then(|d| d.active_tab())
                        .map(|t| t.loading)
                        .unwrap_or(false)
                    {
                        self.handle_detached_command(dw_hwnd, UiCommand::Stop);
                    }
                    return;
                }
                _ => {}
            }
        }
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
            ShortcutAction::TabSearch => {
                if self.popover == PopoverKind::TabSearch {
                    self.hide_popover();
                } else {
                    self.show_popover(PopoverKind::TabSearch);
                }
            }
            ShortcutAction::Find => {
                self.show_popover(PopoverKind::Find);
            }
            ShortcutAction::CommandPalette => {
                if self.popover == PopoverKind::Palette {
                    self.hide_popover();
                } else {
                    self.show_popover(PopoverKind::Palette);
                }
            }
            ShortcutAction::ReaderMode => {
                self.handle_command(UiCommand::OpenReaderMode, None);
            }
            ShortcutAction::Screenshot => {
                self.handle_command(UiCommand::CaptureScreenshot, None);
            }
            ShortcutAction::Print => {
                self.handle_command(UiCommand::PrintPage, None);
            }
            ShortcutAction::Translate => {
                self.handle_command(UiCommand::TranslatePage, None);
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
                let fs_dw = self
                    .detached_windows
                    .iter()
                    .find(|d| d.is_fullscreen)
                    .map(|d| d.window.hwnd());
                if self.ext_popup_open {
                    self.hide_ext_popup();
                } else if self.popover == PopoverKind::Find {
                    if let Some(tab) = self.tabs.active_tab() {
                        find_stop(&tab.webview);
                    }
                    self.hide_popover();
                } else if self.popover != PopoverKind::None {
                    self.hide_popover();
                } else if let Some(dw_hwnd) = fs_dw {
                    self.set_detached_fullscreen(dw_hwnd, false, true);
                } else if self.is_fullscreen {
                    self.set_fullscreen_mode(false, true);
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
        let bg = if self.resolved_theme() == "dark" {
            (14, 19, 29)
        } else {
            (230, 236, 245)
        };
        set_window_bg_color(self.main_window.hwnd(), bg.0, bg.1, bg.2);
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
        for dw in &self.detached_windows {
            set_preferred_color_scheme(&dw.chrome_webview, mode);
            for tab in &dw.tabs {
                set_preferred_color_scheme(&tab.webview, mode);
            }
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
            downloads: self.downloads_ops.clone(),
            permissions: self.permissions.clone(),
            ask_download_location: self.ask_download_location.clone(),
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
        self.relayout();
        self.sync_chrome();
        self.persist_session();
        if parse_internal_url(&url) == Some(InternalPage::NewTab) {
            self.pending_newtab_focus = Some(Instant::now());
            self.focus_omnibox_quiet_clear();
        } else if let Some(tab) = self.tabs.active_tab() {
            let _ = tab.webview.focus();
        }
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
            self.downloads_ops.clone(),
            self.permissions.clone(),
            self.ask_download_location.clone(),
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
            // Closing the last tab closes the browser window cleanly (matching Chrome/Brave).
            self.persist_session();
            let _ = self.store.save_settings(&self.paths);
            let _ = self.proxy.send_event(AppEvent::ExitApp);
            return;
        }
        self.sync_chrome();
        self.persist_session();
    }

    fn apply_saved_zoom(&mut self, tab_id: u64, url: &str) {
        let desired = extract_host(url)
            .and_then(|h| self.store.settings.site_zoom.get(&h).copied())
            .map(|z| z.clamp(0.5, 3.0))
            .unwrap_or(1.0);
        if let Some(tab) = self.tabs.tab_mut(tab_id) {
            if (tab.zoom_factor - desired).abs() > 0.005 {
                tab.zoom_factor = desired;
                set_zoom_factor(&tab.webview, desired);
            }
        }
    }

    fn persist_zoom_for_active(&mut self, factor: f64) {
        let host = self
            .tabs
            .active_tab()
            .filter(|t| !t.is_internal)
            .and_then(|t| extract_host(&t.url));
        if let Some(h) = host {
            if (factor - 1.0).abs() < 0.01 {
                self.store.settings.site_zoom.remove(&h);
            } else {
                self.store
                    .settings
                    .site_zoom
                    .insert(h, (factor * 100.0).round() / 100.0);
            }
            let _ = self.store.save_settings(&self.paths);
            self.sync_internal_pages_matching(InternalPage::Settings);
        }
    }

    fn adjust_zoom(&mut self, delta: f64) {
        let updated = if let Some(tab) = self.tabs.active_tab_mut() {
            tab.zoom_factor = (tab.zoom_factor + delta).clamp(0.5, 3.0);
            set_zoom_factor(&tab.webview, tab.zoom_factor);
            Some(tab.zoom_factor)
        } else {
            None
        };
        if let Some(z) = updated {
            self.persist_zoom_for_active(z);
        }
        self.sync_chrome();
    }

    fn set_zoom(&mut self, factor: f64) {
        let updated = if let Some(tab) = self.tabs.active_tab_mut() {
            tab.zoom_factor = factor.clamp(0.5, 3.0);
            set_zoom_factor(&tab.webview, tab.zoom_factor);
            Some(tab.zoom_factor)
        } else {
            None
        };
        if let Some(z) = updated {
            self.persist_zoom_for_active(z);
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
        self.show_popover_mode(kind, false);
    }

    fn show_popover_mode(&mut self, kind: PopoverKind, no_activate: bool) {
        if kind == PopoverKind::None {
            self.hide_popover();
            return;
        }
        if kind == PopoverKind::Profiles {
            if let Some(tab) = self.tabs.active_tab() {
                if !tab.is_private && !tab.is_internal {
                    extract_google_account(&tab.webview, self.proxy.clone());
                }
            }
        }
        if kind == PopoverKind::Downloads && !no_activate {
            self.unread_download_done = false;
            self.download_banner.clear();
        }
        self.ensure_popover_webview();
        // When clicking a toolbar toggle button to dismiss an already-open popover,
        // mousedown triggers focus-loss hide right before click arrives. Ignore that
        // immediate re-open so the popover doesn't bounce back open.
        if !no_activate && kind != PopoverKind::Omnibox && kind != PopoverKind::TabCard {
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
        if no_activate || kind == PopoverKind::Omnibox || kind == PopoverKind::TabCard {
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
        if prev == PopoverKind::Permission {
            if let Some((pid, _, _, _)) = self.pending_permission.take() {
                respond_permission(pid, false);
            }
        }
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
                let count = build_suggestions_with_custom(
                    &self.omnibox_query,
                    &self.store.bookmarks,
                    &self.store.history,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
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
                let h = 92.0;
                let x = if self.popover_anchor_y.is_some() {
                    (self.vtabs_width() + 4.0).clamp(8.0, (win_logical.width - w - 8.0).max(8.0))
                } else {
                    anchor_x.clamp(8.0, (win_logical.width - w - 8.0).max(8.0))
                };
                (w, h, x)
            }
            PopoverKind::SidebarAdd => {
                let w = 232.0;
                let h = 98.0;
                let x = (win_logical.width - self.sidebar_width() - w - 6.0).max(8.0);
                (w, h, x)
            }
            PopoverKind::TabSearch => {
                let w = 380.0_f64.min((win_logical.width - 28.0).max(280.0));
                let h = 420.0_f64.min((win_logical.height - self.chrome_height() - 24.0).max(220.0));
                let x = if self.store.settings.vertical_tabs {
                    (self.vtabs_width() + 8.0).min((win_logical.width - w - 8.0).max(8.0))
                } else {
                    (win_logical.width - self.sidebar_width() - w - 12.0).max(8.0)
                };
                (w, h, x)
            }
            PopoverKind::Media => {
                let cnt = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|t| t.playing_audio || t.muted)
                    .count()
                    .max(1)
                    .min(5);
                let w = 352.0;
                let h = (64.0 + cnt as f64 * 90.0).min(480.0);
                let x = (anchor_x + anchor_w - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::ReadingList => {
                let w = 330.0;
                let h = 420.0_f64.min((win_logical.height - self.chrome_height() - 24.0).max(220.0));
                let x = (win_logical.width - self.sidebar_width() - w - 6.0).max(8.0);
                (w, h, x)
            }
            PopoverKind::Notes => {
                let w = 320.0;
                let h = 360.0_f64.min((win_logical.height - self.chrome_height() - 24.0).max(220.0));
                let x = (win_logical.width - self.sidebar_width() - w - 6.0).max(8.0);
                (w, h, x)
            }
            PopoverKind::Find => {
                let w = 340.0;
                let h = 54.0;
                let x = (win_logical.width - self.sidebar_width() - w - 12.0).max(8.0);
                (w, h, x)
            }
            PopoverKind::Palette => {
                let w = 540.0_f64.min((win_logical.width - 28.0).max(320.0));
                let h = 420.0_f64.min((win_logical.height - self.chrome_height() - 40.0).max(240.0));
                let x = ((win_logical.width - self.sidebar_width() - w) / 2.0).max(8.0);
                (w, h, x)
            }
            PopoverKind::Permission => {
                let w = 328.0;
                let h = 158.0;
                let x = anchor_x.clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::Profiles => {
                let others = self
                    .store
                    .profiles
                    .len()
                    .saturating_sub(1)
                    .min(6);
                let w = 264.0;
                let h = (210.0 + others as f64 * 42.0).min(460.0);
                let x = (anchor_x + anchor_w - w).clamp(8.0, (win_logical.width - w - 8.0).max(8.0));
                (w, h, x)
            }
            PopoverKind::TabMenu => {
                let group_cnt = self.tabs.groups_summary().len();
                let w = 248.0;
                let h = (318.0 + group_cnt as f64 * 32.0).min(460.0);
                let x = if self.popover_anchor_y.is_some() {
                    (self.vtabs_width() + 4.0).clamp(8.0, (win_logical.width - w - 8.0).max(8.0))
                } else {
                    anchor_x.clamp(8.0, (win_logical.width - w - 8.0).max(8.0))
                };
                (w, h, x)
            }
            PopoverKind::None => return,
        };

        let y_offset = match self.popover {
            PopoverKind::TabCard | PopoverKind::TabMenu => {
                if let Some(ay) = self.popover_anchor_y {
                    (self.chrome_height() + ay).clamp(
                        self.chrome_height() + 4.0,
                        (win_logical.height - height - 10.0).max(self.chrome_height() + 4.0),
                    )
                } else {
                    42.0
                }
            }
            PopoverKind::Omnibox => {
                if self.store.settings.vertical_tabs {
                    44.0
                } else {
                    86.0
                }
            }
            PopoverKind::TabSearch => self.chrome_height() + 8.0,
            PopoverKind::ReadingList | PopoverKind::Notes => {
                let raw_y = self.chrome_height() + self.sidebar_panel_anchor_y - 12.0;
                raw_y.clamp(
                    self.chrome_height() + 8.0,
                    (win_logical.height - height - 10.0).max(self.chrome_height() + 8.0),
                )
            }
            PopoverKind::Find => self.chrome_height() + 8.0,
            PopoverKind::Palette => self.chrome_height() + 26.0,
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
            .filter(|d| matches!(d.status, DownloadStatus::InProgress | DownloadStatus::Paused))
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

        let media_active_count = self
            .tabs
            .tabs()
            .iter()
            .filter(|t| t.playing_audio || t.muted)
            .count();
        let media_playing = self.tabs.tabs().iter().any(|t| t.playing_audio && !t.muted);

        let snapshot = BrowserSnapshot {
            tabs: tab_summaries,
            active_tab,
            bookmarks_bar,
            show_bookmarks_bar: self.store.settings.show_bookmarks_bar,
            theme_resolved: self.resolved_theme().to_string(),
            popover: self.popover,
            total_blocked_lifetime: self.store.settings.total_blocked_lifetime,
            active_downloads,
            unread_download_done: self.unread_download_done,
            can_reopen_closed: self.tabs.can_reopen_closed(),
            pinned_extensions,
            extension_busy: self.extension_busy,
            groups: self.tabs.groups_summary(),
            split_active: self.tabs.split_secondary_id().is_some(),
            split_secondary_id: self.tabs.split_secondary_id(),
            update_available: self.update_available.clone(),
            other_window_open: !self.detached_windows.is_empty()
                || find_other_mybrowser_window(self.main_window.hwnd(), None).is_some(),
            active_profile: Some(self.active_profile_meta()),
            vertical_tabs: self.store.settings.vertical_tabs,
            vertical_tabs_collapsed: self.store.settings.vertical_tabs_collapsed,
            media_active_count,
            media_playing,
        };

        if let Ok(json) = serde_json::to_string(&snapshot) {
            let _ = self
                .chrome_webview
                .evaluate_script(&format!("window.__aegisSync && window.__aegisSync({json});"));
        }
        self.sync_vtabs();
    }

    fn sync_vtabs(&self) {
        if !self.store.settings.vertical_tabs {
            return;
        }
        let cfg = self.shields.config.borrow();
        let tab_summaries: Vec<_> = self
            .tabs
            .tabs()
            .iter()
            .map(|t| {
                let s_on = !t.is_internal && cfg.is_enabled_for_url(&t.url);
                t.summary(s_on)
            })
            .collect();
        let payload = serde_json::json!({
            "theme_resolved": self.resolved_theme(),
            "collapsed": self.store.settings.vertical_tabs_collapsed,
            "active_id": self.tabs.active_id(),
            "groups": self.tabs.groups_summary(),
            "tabs": tab_summaries,
        });
        if let Ok(json) = serde_json::to_string(&payload) {
            let _ = self
                .vtabs_webview
                .evaluate_script(&format!("window.__aegisVtabs && window.__aegisVtabs({json});"));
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
                let mut suggestions = build_suggestions_with_custom(
                    &self.omnibox_query,
                    &self.store.bookmarks,
                    &self.store.history,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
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
                    "banner": self.download_banner,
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
                    "split_active": self.tabs.split_secondary_id().is_some(),
                    "update_available": self.update_available,
                    "update_downloading": self.update_downloading,
                    "update_progress_pct": self.update_progress_pct,
                    "vertical_tabs": self.store.settings.vertical_tabs,
                })
            }
            PopoverKind::TabSearch => {
                let active_id = self.tabs.active_id();
                let tabs_list: Vec<serde_json::Value> = self
                    .tabs
                    .tabs()
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "id": t.id,
                            "title": t.title,
                            "url": t.url,
                            "display_url": display_url(&t.url),
                            "favicon": t.favicon,
                            "active": Some(t.id) == active_id,
                            "playing_audio": t.playing_audio,
                            "muted": t.muted,
                        })
                    })
                    .collect();
                let closed: Vec<serde_json::Value> = self
                    .tabs
                    .closed_tabs_recent(8)
                    .into_iter()
                    .map(|c| {
                        serde_json::json!({
                            "url": c.url,
                            "display_url": display_url(&c.url),
                            "is_private": c.is_private,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "kind": "tab_search",
                    "theme_resolved": theme,
                    "tabs": tabs_list,
                    "closed_tabs": closed,
                })
            }
            PopoverKind::Media => {
                let items: Vec<serde_json::Value> = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|t| t.playing_audio || t.muted)
                    .map(|t| {
                        serde_json::json!({
                            "id": t.id,
                            "title": t.title,
                            "display_url": display_url(&t.url),
                            "favicon": t.favicon,
                            "playing_audio": t.playing_audio,
                            "muted": t.muted,
                            "volume": (t.volume * 100.0).round() as u8,
                            "active": Some(t.id) == self.tabs.active_id(),
                        })
                    })
                    .collect();
                serde_json::json!({
                    "kind": "media",
                    "theme_resolved": theme,
                    "items": items,
                })
            }
            PopoverKind::ReadingList => {
                let active = self.tabs.active_tab();
                let active_web = active
                    .filter(|t| !t.is_internal && (t.url.starts_with("https://") || t.url.starts_with("http://")))
                    .map(|t| {
                        serde_json::json!({
                            "title": t.title,
                            "url": t.url,
                            "saved": self.store.reading_list.iter().any(|r| r.url == t.url),
                        })
                    });
                serde_json::json!({
                    "kind": "reading_list",
                    "theme_resolved": theme,
                    "items": self.store.reading_list,
                    "active_page": active_web,
                })
            }
            PopoverKind::Notes => {
                serde_json::json!({
                    "kind": "notes",
                    "theme_resolved": theme,
                    "text": self.store.notes_text,
                })
            }
            PopoverKind::Find => {
                serde_json::json!({
                    "kind": "find",
                    "theme_resolved": theme,
                    "query": self.find_query,
                    "case_sensitive": self.find_case_sensitive,
                    "active_index": self.find_active_index,
                    "total": self.find_total,
                })
            }
            PopoverKind::Palette => {
                let mut tabs_list: Vec<serde_json::Value> = self
                    .tabs
                    .tabs()
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "id": t.id,
                            "title": if t.title.trim().is_empty() { display_url(&t.url) } else { t.title.clone() },
                            "url": display_url(&t.url),
                            "detached": false,
                        })
                    })
                    .collect();
                for dw in &self.detached_windows {
                    for t in &dw.tabs {
                        tabs_list.push(serde_json::json!({
                            "id": t.id,
                            "title": if t.title.trim().is_empty() { display_url(&t.url) } else { t.title.clone() },
                            "url": display_url(&t.url),
                            "detached": true,
                        }));
                    }
                }
                serde_json::json!({
                    "kind": "palette",
                    "theme_resolved": theme,
                    "tabs": tabs_list,
                    "workspaces": self.store.workspaces,
                    "bookmarks": self.store.bookmarks.iter().take(40).collect::<Vec<_>>(),
                    "history": self.store.history.iter().take(40).collect::<Vec<_>>(),
                })
            }
            PopoverKind::Permission => {
                let Some((id, host, kind, label)) = self.pending_permission.as_ref() else {
                    return;
                };
                serde_json::json!({
                    "kind": "permission",
                    "theme_resolved": theme,
                    "id": id,
                    "host": host,
                    "perm_kind": kind,
                    "label": label,
                })
            }
            PopoverKind::Profiles => {
                serde_json::json!({
                    "kind": "profiles",
                    "theme_resolved": theme,
                    "active_profile_id": self.paths.active_profile_id,
                    "profiles": self.store.profiles,
                })
            }
            PopoverKind::TabMenu => {
                let Some(tid) = self.tab_menu_id else {
                    return;
                };
                let Some(tab) = self.tabs.tab(tid) else {
                    return;
                };
                let is_active = self.tabs.active_id() == Some(tid);
                let is_split = self.tabs.split_secondary_id() == Some(tid);
                serde_json::json!({
                    "kind": "tabmenu",
                    "theme_resolved": theme,
                    "tab_id": tid,
                    "pinned": tab.pinned,
                    "muted": tab.muted,
                    "playing_audio": tab.playing_audio,
                    "group_id": tab.group_id,
                    "is_active": is_active,
                    "is_split": is_split,
                    "has_split": self.tabs.split_secondary_id().is_some(),
                    "other_window_open": !self.detached_windows.is_empty()
                        || find_other_mybrowser_window(self.main_window.hwnd(), None).is_some(),
                    "groups": self.tabs.groups_summary(),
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

    fn build_site_cookie_summaries(&self) -> Vec<SiteCookieSummary> {
        let mut map: HashMap<String, SiteCookieSummary> = HashMap::new();
        for (dom, count) in &self.site_cookies_cache {
            map.entry(dom.clone()).or_insert_with(|| SiteCookieSummary {
                domain: dom.clone(),
                cookie_count: *count,
                has_permission: false,
                zoom_percent: None,
            }).cookie_count = *count;
        }
        for key in self.store.permissions.keys() {
            if let Some((host, _)) = key.split_once('|') {
                let h = host.trim().to_ascii_lowercase();
                if !h.is_empty() {
                    map.entry(h.clone()).or_insert_with(|| SiteCookieSummary {
                        domain: h,
                        cookie_count: 0,
                        has_permission: true,
                        zoom_percent: None,
                    }).has_permission = true;
                }
            }
        }
        for (host, z) in &self.store.settings.site_zoom {
            let h = host.trim().to_ascii_lowercase();
            if !h.is_empty() {
                map.entry(h.clone()).or_insert_with(|| SiteCookieSummary {
                    domain: h,
                    cookie_count: 0,
                    has_permission: false,
                    zoom_percent: None,
                }).zoom_percent = Some((z * 100.0).round() as u32);
            }
        }
        let mut out: Vec<SiteCookieSummary> = map.into_values().collect();
        out.sort_by(|a, b| b.cookie_count.cmp(&a.cookie_count).then_with(|| a.domain.cmp(&b.domain)));
        out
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
            "import_feedback": self.import_feedback,
            "import_sources": detect_available_browsers(),
            "clear_data_feedback": self.clear_data_feedback,
            "update_feedback": self.update_feedback,
            "update_available": self.update_available,
            "update_downloading": self.update_downloading,
            "update_progress_pct": self.update_progress_pct,
            "site_data_feedback": self.site_data_feedback,
            "site_cookies": self.build_site_cookie_summaries(),
            "site_zoom_list": self
                .store
                .settings
                .site_zoom
                .iter()
                .map(|(h, z)| serde_json::json!({
                    "host": h,
                    "zoom_percent": (z * 100.0).round() as u32,
                }))
                .collect::<Vec<_>>(),
            "workspaces": self.store.workspaces,
            "workspace_feedback": self.workspace_feedback,
            "passwords": self.store.passwords,
            "vault_feedback": self.vault_feedback,
            "search_feedback": self.search_feedback,
            "reader_article": self.reader_article,
            "active_profile_id": self.paths.active_profile_id,
            "profiles": self.store.profiles,
            "profile_feedback": self.profile_feedback,
            "show_profile_picker": self.store.profiles_config.show_on_startup,
            "site_permissions": self
                .store
                .permissions
                .iter()
                .map(|(k, v)| {
                    let (host, kind) = k.split_once('|').unwrap_or((k.as_str(), ""));
                    let label = match kind {
                        "camera" => "Kamera",
                        "microphone" => "Mikrofon",
                        "geolocation" => "Lokasi",
                        "notifications" => "Notifikasi",
                        "clipboard_read" => "Baca Clipboard",
                        "autoplay" => "Autoplay",
                        _ => kind,
                    };
                    PermissionEntry {
                        key: k.clone(),
                        host: host.to_string(),
                        kind: kind.to_string(),
                        label: label.to_string(),
                        state: v.clone(),
                    }
                })
                .collect::<Vec<_>>(),
            "app_version": current_version(),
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

    fn focused_detached_hwnd(&self) -> Option<isize> {
        self.detached_windows
            .iter()
            .find(|d| is_window_or_child_active(d.window.hwnd()))
            .map(|d| d.window.hwnd())
    }

    fn find_detached_tab_mut(&mut self, tab_id: u64) -> Option<(isize, &mut Tab)> {
        for dw in &mut self.detached_windows {
            let hwnd = dw.window.hwnd();
            if let Some(tab) = dw.tabs.iter_mut().find(|t| t.id == tab_id) {
                return Some((hwnd, tab));
            }
        }
        None
    }

    fn sync_all_detached_chromes(&self) {
        let hwnds: Vec<isize> = self.detached_windows.iter().map(|d| d.window.hwnd()).collect();
        for hwnd in hwnds {
            self.sync_detached_chrome(hwnd);
        }
    }

    fn relayout_detached(&self, win_hwnd: isize) {
        if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
            dw.relayout();
        }
    }

    fn close_detached_window(&mut self, win_hwnd: isize) {
        if let Some(pos) = self.detached_windows.iter().position(|d| d.window.hwnd() == win_hwnd) {
            let removed = self.detached_windows.remove(pos);
            for tab in &removed.tabs {
                self.tab_memory_cache.remove(&tab.id);
            }
            drop(removed);
            self.sync_chrome();
        }
    }

    fn set_detached_fullscreen(&mut self, win_hwnd: isize, enable: bool, exit_dom: bool) {
        let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == win_hwnd) else {
            return;
        };
        if dw.is_fullscreen == enable {
            return;
        }
        if enable {
            dw.was_maximized = dw.window.is_maximized();
            dw.is_fullscreen = true;
            dw.window.set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            dw.is_fullscreen = false;
            dw.window.set_fullscreen(None);
            if dw.was_maximized {
                dw.window.set_maximized(true);
            }
            if exit_dom {
                if let Some(tab) = dw.active_tab() {
                    let _ = tab.webview.evaluate_script(
                        "if (document.fullscreenElement && document.exitFullscreen) { document.exitFullscreen().catch(()=>{}); }",
                    );
                }
            }
        }
        dw.relayout();
    }

    fn drain_pending_detaches(&mut self, target: &EventLoopWindowTarget<AppEvent>) {
        let pending = std::mem::take(&mut self.pending_detaches);
        for req in pending {
            self.spawn_detached_window(req, target);
        }
    }

    fn spawn_detached_window(
        &mut self,
        req: PendingDetach,
        target: &EventLoopWindowTarget<AppEvent>,
    ) {
        let tab = if let Some(src_hwnd) = req.from_win_hwnd {
            let Some(src) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == src_hwnd) else {
                return;
            };
            let Some(t) = src.take_tab(req.tab_id, false) else {
                return;
            };
            t
        } else {
            let Some(t) = self.tabs.take_tab(req.tab_id, false) else {
                return;
            };
            t
        };

        let app_icon = Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok();
        let mut wb = WindowBuilder::new()
            .with_title("MyBrowser")
            .with_window_icon(app_icon)
            .with_inner_size(LogicalSize::new(1140.0, 740.0))
            .with_min_inner_size(LogicalSize::new(620.0, 420.0));
        if let (Some(x), Some(y)) = (req.screen_x, req.screen_y) {
            wb = wb.with_position(LogicalPosition::new((x - 160.0).max(0.0), (y - 24.0).max(0.0)));
        }
        let Ok(window) = wb.build(target) else {
            // Put tab back safely so we never lose a live tab.
            if let Some(src_hwnd) = req.from_win_hwnd {
                if let Some(src) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == src_hwnd) {
                    let id = tab.id;
                    src.tabs.push(tab);
                    src.switch_to(id);
                    src.relayout();
                }
            } else {
                self.tabs.insert_existing_tab(tab);
                self.relayout();
            }
            return;
        };

        let scale = window.scale_factor();
        let init_logical = window.inner_size().to_logical::<f64>(scale);
        let init_bg = if self.resolved_theme() == "dark" {
            (14, 19, 29, 255)
        } else {
            (230, 236, 245, 255)
        };
        let new_hwnd = window.hwnd();
        let Ok(chrome_webview) = build_detached_chrome_webview(
            &window,
            init_logical.width,
            init_bg,
            &mut self.web_context,
            self.proxy.clone(),
        ) else {
            if let Some(src_hwnd) = req.from_win_hwnd {
                if let Some(src) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == src_hwnd) {
                    let id = tab.id;
                    src.tabs.push(tab);
                    src.switch_to(id);
                    src.relayout();
                }
            } else {
                self.tabs.insert_existing_tab(tab);
                self.relayout();
            }
            return;
        };

        // Reparent the LIVE WebView2 controller into the new window: zero reload!
        let tab_id = tab.id;
        let bounds = content_bounds(init_logical.width, init_logical.height, CHROME_HEIGHT_BASE, 0.0);
        reparent_webview(&tab.webview, new_hwnd);
        set_preferred_color_scheme(&chrome_webview, self.store.settings.theme);
        set_preferred_color_scheme(&tab.webview, self.store.settings.theme);
        set_memory_usage_low(&tab.webview, false);
        let _ = tab.webview.set_bounds(bounds);
        let _ = tab.webview.set_visible(true);
        let _ = tab.webview.focus();

        let dw = DetachedWindow {
            window,
            chrome_webview,
            tabs: vec![tab],
            active_tab_id: tab_id,
            is_fullscreen: false,
            was_maximized: false,
        };
        dw.relayout();
        self.detached_windows.push(dw);

        if let Some(src_hwnd) = req.from_win_hwnd {
            self.relayout_detached(src_hwnd);
            self.sync_detached_chrome(src_hwnd);
        } else {
            self.relayout();
            self.sync_sidebar();
            self.persist_session();
        }
        self.sync_chrome();
        self.sync_detached_chrome(new_hwnd);
    }

    fn reparent_tab_from_main_to_detached(&mut self, tab_id: u64, target_hwnd: isize) {
        if !self.detached_windows.iter().any(|d| d.window.hwnd() == target_hwnd) {
            return;
        }
        let Some(mut tab) = self.tabs.take_tab(tab_id, false) else {
            return;
        };
        tab.group_id = None;
        tab.pinned = false;
        tab.last_active_at = Instant::now();
        reparent_webview(&tab.webview, target_hwnd);
        if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == target_hwnd) {
            let id = tab.id;
            dw.tabs.push(tab);
            dw.switch_to(id);
            dw.relayout();
            let _ = dw.window.set_focus();
        }
        self.relayout();
        self.sync_chrome();
        self.sync_sidebar();
        self.sync_detached_chrome(target_hwnd);
        self.persist_session();
    }

    fn reparent_tab_from_detached_to_main(&mut self, src_hwnd: isize, tab_id: u64) {
        let Some(src_pos) = self.detached_windows.iter().position(|d| d.window.hwnd() == src_hwnd) else {
            return;
        };
        let Some(tab) = self.detached_windows[src_pos].take_tab(tab_id, true) else {
            return;
        };
        let main_hwnd = self.main_window.hwnd();
        reparent_webview(&tab.webview, main_hwnd);
        self.tabs.insert_existing_tab(tab);
        if self.detached_windows[src_pos].tabs.is_empty() {
            let empty_dw = self.detached_windows.remove(src_pos);
            drop(empty_dw);
        } else {
            self.relayout_detached(src_hwnd);
            self.sync_detached_chrome(src_hwnd);
        }
        self.relayout();
        self.sync_chrome();
        self.sync_sidebar();
        self.persist_session();
        let _ = self.main_window.set_focus();
    }

    fn reparent_tab_between_detached(&mut self, src_hwnd: isize, target_hwnd: isize, tab_id: u64) {
        if src_hwnd == target_hwnd {
            return;
        }
        let Some(src_pos) = self.detached_windows.iter().position(|d| d.window.hwnd() == src_hwnd) else {
            return;
        };
        if !self.detached_windows.iter().any(|d| d.window.hwnd() == target_hwnd) {
            return;
        }
        let Some(mut tab) = self.detached_windows[src_pos].take_tab(tab_id, true) else {
            return;
        };
        tab.group_id = None;
        tab.pinned = false;
        tab.last_active_at = Instant::now();
        reparent_webview(&tab.webview, target_hwnd);
        if self.detached_windows[src_pos].tabs.is_empty() {
            let empty_dw = self.detached_windows.remove(src_pos);
            drop(empty_dw);
        } else {
            self.relayout_detached(src_hwnd);
            self.sync_detached_chrome(src_hwnd);
        }
        if let Some(dst) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == target_hwnd) {
            let id = tab.id;
            dst.tabs.push(tab);
            dst.switch_to(id);
            dst.relayout();
            let _ = dst.window.set_focus();
        }
        self.sync_detached_chrome(target_hwnd);
        self.sync_chrome();
    }

    fn handle_detached_command(&mut self, win_hwnd: isize, cmd: UiCommand) {
        match cmd {
            UiCommand::ChromeReady => self.sync_detached_chrome(win_hwnd),
            UiCommand::SwitchTab { id } => {
                if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == win_hwnd) {
                    dw.switch_to(id);
                    dw.relayout();
                }
                self.sync_detached_chrome(win_hwnd);
            }
            UiCommand::CloseTab { id } => {
                self.close_detached_tab(win_hwnd, id);
            }
            UiCommand::MoveTab { id, to_index } => {
                if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(from_pos) = dw.tabs.iter().position(|t| t.id == id) {
                        let target = to_index.min(dw.tabs.len().saturating_sub(1));
                        if target != from_pos {
                            let tab = dw.tabs.remove(from_pos);
                            dw.tabs.insert(target, tab);
                        }
                    }
                }
                self.sync_detached_chrome(win_hwnd);
            }
            UiCommand::Back => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab() {
                        go_back(&tab.webview);
                    }
                }
            }
            UiCommand::Forward => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab() {
                        go_forward(&tab.webview);
                    }
                }
            }
            UiCommand::Reload => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab() {
                        reload(&tab.webview);
                    }
                }
            }
            UiCommand::Stop => {
                if let Some(dw) = self.detached_windows.iter_mut().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab_mut() {
                        stop(&tab.webview);
                        tab.loading = false;
                    }
                }
                self.sync_detached_chrome(win_hwnd);
            }
            UiCommand::NewTab { url, private } => {
                let target = url
                    .map(|u| {
                        resolve_input_with_custom(
                            &u,
                            self.store.settings.search_engine,
                            &self.store.settings.custom_search_engines,
                        )
                    })
                    .unwrap_or_else(|| {
                        if private {
                            "about:blank".to_string()
                        } else {
                            InternalPage::NewTab.webview_url()
                        }
                    });
                self.open_tab_in_detached(win_hwnd, target, private);
            }
            UiCommand::Navigate { input, new_tab } => {
                let target = resolve_input_with_custom(
                    &input,
                    self.store.settings.search_engine,
                    &self.store.settings.custom_search_engines,
                );
                if new_tab {
                    self.open_tab_in_detached(win_hwnd, target, false);
                } else {
                    self.navigate_detached_tab(win_hwnd, target);
                }
            }
            UiCommand::OpenInternal { page, new_tab } => {
                let target = page.webview_url();
                if new_tab {
                    self.open_tab_in_detached(win_hwnd, target, false);
                } else {
                    self.navigate_detached_tab(win_hwnd, target);
                }
            }
            UiCommand::ToggleBookmark => {
                let bm_info = self
                    .detached_windows
                    .iter()
                    .find(|d| d.window.hwnd() == win_hwnd)
                    .and_then(|d| d.active_tab())
                    .and_then(|t| {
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
                    self.sync_detached_chrome(win_hwnd);
                    self.sync_internal_pages_matching(InternalPage::Bookmarks);
                    self.sync_internal_pages_matching(InternalPage::NewTab);
                }
            }
            UiCommand::FocusOmnibox => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    let _ = dw
                        .chrome_webview
                        .evaluate_script("window.__aegisFocusOmnibox && window.__aegisFocusOmnibox();");
                }
            }
            UiCommand::ToggleFullscreen => {
                let currently_fs = self
                    .detached_windows
                    .iter()
                    .find(|d| d.window.hwnd() == win_hwnd)
                    .map(|d| d.is_fullscreen)
                    .unwrap_or(false);
                self.set_detached_fullscreen(win_hwnd, !currently_fs, currently_fs);
            }
            UiCommand::DetachTab {
                id,
                screen_x,
                screen_y,
            } => {
                let scale = self
                    .detached_windows
                    .iter()
                    .find(|d| d.window.hwnd() == win_hwnd)
                    .map(|d| d.window.scale_factor())
                    .unwrap_or(1.0);
                let drop_pt = match (screen_x, screen_y) {
                    (Some(x), Some(y)) => {
                        Some(((x * scale).round() as i32, (y * scale).round() as i32))
                    }
                    _ => None,
                };
                if let Some((px, py)) = drop_pt {
                    // Dropped onto main window top band -> zero-reload merge back into main window!
                    if window_contains_top_band(self.main_window.hwnd(), px, py) {
                        self.reparent_tab_from_detached_to_main(win_hwnd, id);
                        return;
                    }
                    // Dropped onto another detached window top band -> zero-reload reparent there!
                    if let Some(target_hwnd) = self
                        .detached_windows
                        .iter()
                        .find(|d| {
                            d.window.hwnd() != win_hwnd
                                && window_contains_top_band(d.window.hwnd(), px, py)
                        })
                        .map(|d| d.window.hwnd())
                    {
                        self.reparent_tab_between_detached(win_hwnd, target_hwnd, id);
                        return;
                    }
                }
                // Dropped into empty space: detach into another window only if >1 tab remains.
                let tab_count = self
                    .detached_windows
                    .iter()
                    .find(|d| d.window.hwnd() == win_hwnd)
                    .map(|d| d.tabs.len())
                    .unwrap_or(0);
                if tab_count > 1 {
                    self.pending_detaches.push(PendingDetach {
                        tab_id: id,
                        from_win_hwnd: Some(win_hwnd),
                        screen_x,
                        screen_y,
                    });
                }
            }
            UiCommand::TogglePiP => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab() {
                        if !tab.is_internal {
                            toggle_picture_in_picture(&tab.webview);
                        }
                    }
                }
            }
            UiCommand::OpenReaderMode => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab() {
                        if !tab.is_internal {
                            extract_reader_article(&tab.webview, tab.url.clone(), self.proxy.clone());
                        }
                    }
                }
            }
            UiCommand::CaptureScreenshot => {
                if let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) {
                    if let Some(tab) = dw.active_tab() {
                        capture_screenshot(
                            &tab.webview,
                            self.paths.downloads_dir.clone(),
                            tab.url.clone(),
                            self.proxy.clone(),
                        );
                    }
                }
            }
            UiCommand::MergeTabToOtherWindow { id } => {
                self.reparent_tab_from_detached_to_main(win_hwnd, id);
            }
            _ => {}
        }
    }

    fn open_tab_in_detached(&mut self, win_hwnd: isize, url: String, is_private: bool) {
        let Some(pos) = self.detached_windows.iter().position(|d| d.window.hwnd() == win_hwnd) else {
            return;
        };
        let bounds = self.detached_windows[pos].content_bounds();
        let is_internal = parse_internal_url(&url).is_some();
        let tab_id = self.next_detached_tab_id;
        self.next_detached_tab_id += 1;
        let slot_id = Arc::new(AtomicU64::new(tab_id));
        let Ok(wv) = build_tab_webview(
            slot_id,
            &self.detached_windows[pos].window,
            bounds,
            is_internal,
            is_private,
            true,
            &mut self.web_context,
            self.proxy.clone(),
            self.shields.clone(),
            self.downloads_ops.clone(),
            self.permissions.clone(),
            self.ask_download_location.clone(),
            self.paths.downloads_dir.clone(),
            self.next_download_id.clone(),
        ) else {
            return;
        };
        set_preferred_color_scheme(&wv, self.store.settings.theme);
        if !is_internal {
            crate::webview_win::prepare_document_script(&wv, &url, &self.shields);
        }
        navigate_webview(&wv, &url);
        let initial_title = parse_internal_url(&url)
            .map(|p| p.title().to_string())
            .unwrap_or_else(|| {
                if is_private {
                    "Tab Privat".to_string()
                } else {
                    "Tab Baru".to_string()
                }
            });
        let dw = &mut self.detached_windows[pos];
        dw.tabs.push(Tab {
            id: tab_id,
            title: initial_title,
            url,
            favicon: None,
            loading: !is_internal,
            can_go_back: false,
            can_go_forward: false,
            is_private,
            is_internal,
            pinned: false,
            playing_audio: false,
            muted: false,
            sleeping: false,
            group_id: None,
            last_active_at: Instant::now(),
            blocked_count: 0,
            recent_blocked: VecDeque::new(),
            zoom_factor: 1.0,
            volume: 1.0,
            webview: wv,
        });
        dw.switch_to(tab_id);
        dw.relayout();
        self.sync_detached_chrome(win_hwnd);
    }

    fn navigate_detached_tab(&mut self, win_hwnd: isize, target_url: String) {
        let Some(pos) = self.detached_windows.iter().position(|d| d.window.hwnd() == win_hwnd) else {
            return;
        };
        let target_is_internal = parse_internal_url(&target_url).is_some();
        let active_id = self.detached_windows[pos].active_tab_id;
        let bounds = self.detached_windows[pos].content_bounds();
        let Some(t_pos) = self.detached_windows[pos].tabs.iter().position(|t| t.id == active_id) else {
            return;
        };
        let current_is_internal = self.detached_windows[pos].tabs[t_pos].is_internal;
        let is_private = self.detached_windows[pos].tabs[t_pos].is_private;
        let zoom_factor = self.detached_windows[pos].tabs[t_pos].zoom_factor;

        if current_is_internal != target_is_internal {
            let slot_id = Arc::new(AtomicU64::new(active_id));
            let Ok(new_wv) = build_tab_webview(
                slot_id,
                &self.detached_windows[pos].window,
                bounds,
                target_is_internal,
                is_private,
                true,
                &mut self.web_context,
                self.proxy.clone(),
                self.shields.clone(),
                self.downloads_ops.clone(),
                self.permissions.clone(),
                self.ask_download_location.clone(),
                self.paths.downloads_dir.clone(),
                self.next_download_id.clone(),
            ) else {
                return;
            };
            set_preferred_color_scheme(&new_wv, self.store.settings.theme);
            set_zoom_factor(&new_wv, zoom_factor);
            if !target_is_internal {
                crate::webview_win::prepare_document_script(&new_wv, &target_url, &self.shields);
            }
            navigate_webview(&new_wv, &target_url);
            let tab = &mut self.detached_windows[pos].tabs[t_pos];
            tab.webview = new_wv;
            tab.is_internal = target_is_internal;
            tab.url = target_url.clone();
            tab.favicon = None;
            tab.loading = !target_is_internal;
            tab.can_go_back = false;
            tab.can_go_forward = false;
            tab.playing_audio = false;
            tab.muted = false;
            tab.sleeping = false;
            tab.last_active_at = Instant::now();
            tab.reset_blocked();
            if let Some(page) = parse_internal_url(&target_url) {
                tab.title = page.title().to_string();
            }
        } else {
            let tab = &mut self.detached_windows[pos].tabs[t_pos];
            resume_tab(&tab.webview);
            tab.sleeping = false;
            tab.last_active_at = Instant::now();
            if extract_host(&tab.url) != extract_host(&target_url) {
                tab.favicon = None;
            }
            tab.url = target_url.clone();
            tab.loading = !target_is_internal;
            if let Some(page) = parse_internal_url(&target_url) {
                tab.title = page.title().to_string();
            }
            tab.reset_blocked();
            navigate_webview(&tab.webview, &target_url);
        }
        self.sync_detached_chrome(win_hwnd);
    }

    fn close_detached_tab(&mut self, win_hwnd: isize, id: u64) {
        let Some(pos) = self.detached_windows.iter().position(|d| d.window.hwnd() == win_hwnd) else {
            return;
        };
        let dw = &mut self.detached_windows[pos];
        if let Some(t_pos) = dw.tabs.iter().position(|t| t.id == id) {
            dw.tabs.remove(t_pos);
            self.tab_memory_cache.remove(&id);
            if dw.tabs.is_empty() {
                let empty_dw = self.detached_windows.remove(pos);
                drop(empty_dw);
                self.sync_chrome();
                return;
            }
            if dw.active_tab_id == id {
                let next_idx = t_pos.min(dw.tabs.len() - 1);
                let next_id = dw.tabs[next_idx].id;
                dw.switch_to(next_id);
            }
            dw.relayout();
        }
        self.sync_detached_chrome(win_hwnd);
    }

    fn sync_detached_chrome(&self, win_hwnd: isize) {
        let Some(dw) = self.detached_windows.iter().find(|d| d.window.hwnd() == win_hwnd) else {
            return;
        };
        let cfg = self.shields.config.borrow();
        let tab_summaries = dw
            .tabs
            .iter()
            .map(|t| {
                let s_on = !t.is_internal && cfg.is_enabled_for_url(&t.url);
                t.summary(s_on)
            })
            .collect();

        let active_tab = dw.active_tab().map(|t| {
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

        let snapshot = BrowserSnapshot {
            tabs: tab_summaries,
            active_tab,
            bookmarks_bar: Vec::new(),
            show_bookmarks_bar: false,
            theme_resolved: self.resolved_theme().to_string(),
            popover: PopoverKind::None,
            total_blocked_lifetime: self.store.settings.total_blocked_lifetime,
            active_downloads: 0,
            unread_download_done: false,
            can_reopen_closed: false,
            pinned_extensions: Vec::new(),
            extension_busy: false,
            groups: Vec::new(),
            split_active: false,
            split_secondary_id: None,
            update_available: None,
            other_window_open: true,
            active_profile: Some(self.active_profile_meta()),
            vertical_tabs: false,
            vertical_tabs_collapsed: false,
            media_active_count: 0,
            media_playing: false,
        };

        if let Ok(json) = serde_json::to_string(&snapshot) {
            let _ = dw
                .chrome_webview
                .evaluate_script(&format!("window.__aegisSync && window.__aegisSync({json});"));
        }
    }

    fn merge_tab_into_window(&mut self, tab_id: u64, target_hwnd: isize) {
        let Some((url, is_private)) = self
            .tabs
            .tab(tab_id)
            .map(|t| (t.url.clone(), t.is_private))
        else {
            return;
        };
        if !send_merge_tab(self.main_window.hwnd(), target_hwnd, &url, is_private) {
            return;
        }
        self.tabs.remove_tab_force_no_undo(tab_id);
        if self.tabs.tabs().is_empty() {
            let _ = self.proxy.send_event(AppEvent::ExitApp);
        } else {
            self.relayout();
            self.sync_chrome();
            self.sync_sidebar();
            self.persist_session();
        }
    }

    fn set_fullscreen_mode(&mut self, enable: bool, exit_dom_fullscreen: bool) {
        if self.is_fullscreen == enable {
            return;
        }
        if enable {
            self.was_maximized = self.main_window.is_maximized();
            self.hide_popover();
            self.hide_ext_popup();
            self.is_fullscreen = true;
            self.main_window
                .set_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            self.is_fullscreen = false;
            self.main_window.set_fullscreen(None);
            if self.was_maximized {
                self.main_window.set_maximized(true);
            }
            if exit_dom_fullscreen {
                if let Some(tab) = self.tabs.active_tab() {
                    let _ = tab.webview.evaluate_script(
                        "if (document.fullscreenElement && document.exitFullscreen) { document.exitFullscreen().catch(()=>{}); }",
                    );
                }
            }
        }
        self.relayout();
    }

    fn focus_omnibox_quiet(&self) {
        let _ = self.chrome_webview.focus();
        let _ = self
            .chrome_webview
            .evaluate_script("window.__aegisFocusOmnibox && window.__aegisFocusOmnibox(true, false);");
    }

    fn focus_omnibox_quiet_clear(&self) {
        let _ = self.chrome_webview.focus();
        let _ = self
            .chrome_webview
            .evaluate_script("window.__aegisFocusOmnibox && window.__aegisFocusOmnibox(true, true);");
    }

    fn restore_keyboard_focus(&self) {
        let Some(tab) = self.tabs.active_tab() else {
            let _ = self.chrome_webview.focus();
            return;
        };
        if parse_internal_url(&tab.url) == Some(InternalPage::NewTab) {
            self.focus_omnibox_quiet();
        } else {
            let _ = tab.webview.focus();
        }
    }

    fn reveal_main_window(&mut self) {
        if self.window_shown {
            return;
        }
        self.window_shown = true;
        self.main_window.set_visible(true);
        if !self.is_detached {
            self.main_window.set_maximized(true);
        }
        self.relayout();
        let _ = self.main_window.set_focus();
        let is_newtab = self
            .tabs
            .active_tab()
            .and_then(|t| parse_internal_url(&t.url))
            == Some(InternalPage::NewTab);
        if is_newtab {
            self.pending_newtab_focus = Some(Instant::now());
            self.focus_omnibox_quiet();
        }
    }

    fn hide_all_windows(&self) {
        hide_window(self.popover_window.hwnd());
        hide_window(self.ext_popup_window.hwnd());
        for dw in &self.detached_windows {
            hide_window(dw.window.hwnd());
        }
        hide_window(self.main_window.hwnd());
    }

    fn spawn_or_focus_profile(&mut self, pid: &str) {
        if let Some((ref prev_id, at)) = self.last_profile_launch {
            if prev_id == pid && at.elapsed() < Duration::from_millis(1500) {
                return;
            }
        }
        self.last_profile_launch = Some((pid.to_string(), Instant::now()));
        if pid == self.paths.active_profile_id {
            focus_existing_window(self.main_window.hwnd());
            return;
        }
        if let Some(existing_hwnd) = find_profile_window(pid) {
            focus_existing_window(existing_hwnd);
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .arg("--profile")
                .arg(pid)
                .arg("--picked")
                .spawn();
        }
    }

    fn active_profile_meta(&self) -> ProfileMeta {
        self.store
            .profiles
            .iter()
            .find(|p| p.id == self.paths.active_profile_id)
            .cloned()
            .unwrap_or_else(|| ProfileMeta {
                id: self.paths.active_profile_id.clone(),
                name: self.paths.active_profile_id.clone(),
                color: "blue".into(),
                email: None,
                avatar: None,
                avatar_url: None,
            })
    }

    fn is_only_picker_tab(&self) -> bool {
        self.tabs.tabs().len() == 1
            && parse_internal_url(&self.tabs.tabs()[0].url) == Some(InternalPage::Profiles)
    }

    fn persist_session(&mut self) {
        if self.is_detached || !self.store.settings.restore_session || self.is_only_picker_tab() {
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

fn build_detached_chrome_webview(
    window: &Window,
    width: f64,
    bg: (u8, u8, u8, u8),
    context: &mut WebContext,
    proxy: EventLoopProxy<AppEvent>,
) -> Result<WebView, String> {
    let win_hwnd = window.hwnd();
    let proxy_ipc = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(context)
        .with_browser_extensions_enabled(true)
        .with_profile_name("chromeui")
        .with_custom_protocol(UI_SCHEME.into(), |_id, req| {
            handle_ui_request(&req.uri().to_string())
        })
        .with_ipc_handler(move |req| {
            if is_ui_url(&req.uri().to_string()) {
                let _ = proxy_ipc.send_event(AppEvent::UiCommandFromDetachedChrome {
                    win_hwnd,
                    raw: req.body().clone(),
                });
            }
        })
        .with_bounds(Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(width.max(1.0), CHROME_HEIGHT_BASE).into(),
        })
        .with_background_color(bg)
        .with_url(&format!("http://{UI_SCHEME}.localhost/chrome"))
        .build_as_child(window)
        .map_err(|e| format!("Gagal membuat Chrome UI jendela baru: {e}"))?;

    if let Err(err) = attach_shortcut_hook(&webview.controller(), proxy) {
        eprintln!("mybrowser: warning attaching detached chrome shortcut hook: {err}");
    }
    Ok(webview)
}

fn build_vtabs_webview(
    window: &Window,
    win_height: f64,
    chrome_height: f64,
    width: f64,
    visible: bool,
    bg: (u8, u8, u8, u8),
    context: &mut WebContext,
    proxy: EventLoopProxy<AppEvent>,
) -> Result<WebView, String> {
    let proxy_ipc = proxy.clone();
    let w = width.max(VTABS_WIDTH_COLLAPSED);
    let webview = WebViewBuilder::new_with_web_context(context)
        .with_browser_extensions_enabled(true)
        .with_profile_name("chromeui")
        .with_custom_protocol(UI_SCHEME.into(), |_id, req| {
            handle_ui_request(&req.uri().to_string())
        })
        .with_ipc_handler(move |req| {
            if is_ui_url(&req.uri().to_string()) {
                let _ = proxy_ipc.send_event(AppEvent::UiCommandFromVtabs(req.body().clone()));
            }
        })
        .with_bounds(Rect {
            position: LogicalPosition::new(0.0, chrome_height).into(),
            size: LogicalSize::new(w, (win_height - chrome_height).max(1.0)).into(),
        })
        .with_visible(visible)
        .with_background_color(bg)
        .with_url(&format!("http://{UI_SCHEME}.localhost/vtabs"))
        .build_as_child(window)
        .map_err(|e| format!("Gagal membuat Vertical Tabs WebView2: {e}"))?;

    if let Err(err) = attach_shortcut_hook(&webview.controller(), proxy) {
        eprintln!("mybrowser: warning attaching vtabs shortcut hook: {err}");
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
        .with_background_color((14, 19, 29, 255))
        .with_url(&format!("http://{UI_SCHEME}.localhost/popover"))
        .build(window)
        .map_err(|e| format!("Gagal membuat Popover WebView2: {e}"))?;

    if let Err(err) = attach_shortcut_hook(&webview.controller(), proxy) {
        eprintln!("mybrowser: warning attaching popover shortcut hook: {err}");
    }
    Ok(webview)
}
