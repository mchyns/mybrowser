use crate::downloads::{resolve_destination, suggest_filename_from_url};
use crate::events::{AppEvent, ExtensionInfo, INTERNAL_HOST, ShortcutAction, ThemeMode, UI_HOST};
use crate::omnibox::extract_host;
use crate::shields::{NetworkDecision, ShieldsEngine, maybe_upgrade_https, strip_tracking_params};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSING_DATA_KINDS, COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE,
    COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY,
    COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE, COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES,
    COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS, COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED,
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_PERMISSION_KIND,
    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
    COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT, COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER,
    COREWEBVIEW2_PROCESS_KIND_RENDERER, COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST, GetAvailableCoreWebView2BrowserVersionString,
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_8,
    ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2_16, ICoreWebView2_19, ICoreWebView2_20,
    ICoreWebView2_28, ICoreWebView2Controller, ICoreWebView2Deferral,
    ICoreWebView2DownloadOperation, ICoreWebView2Environment13, ICoreWebView2Environment15,
    ICoreWebView2FrameInfo2, ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2Profile2,
    ICoreWebView2Profile7, ICoreWebView2Settings,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    BytesReceivedChangedEventHandler, CapturePreviewCompletedHandler,
    ClearBrowsingDataCompletedHandler, ContainsFullScreenElementChangedEventHandler,
    DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
    ExecuteScriptCompletedHandler, FaviconChangedEventHandler,
    FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
    FindStartCompletedHandler, GetCookiesCompletedHandler, GetFaviconCompletedHandler,
    GetProcessExtendedInfosCompletedHandler,
    HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    IsMutedChangedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    PermissionRequestedEventHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, SourceChangedEventHandler,
    StateChangedEventHandler, TrySuspendCompletedHandler, WebResourceRequestedEventHandler,
    take_pwstr,
};
use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWA_WINDOW_CORNER_PREFERENCE,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, HDC};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IStream, STREAM_SEEK_SET,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetFocus};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
    FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName,
    SHCreateMemStream, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, EnumWindows, GWLP_WNDPROC, GetClientRect, GetCursorPos, GetForegroundWindow,
    GetPropW, GetWindowRect, HWND_TOP, IsChild, IsIconic, IsWindowVisible, RemovePropW, SW_HIDE,
    SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW,
    SetForegroundWindow, SetPropW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_COPYDATA,
    WM_ERASEBKGND, WM_NCDESTROY, WNDPROC,
};
use windows::core::{BOOL, Interface, PCWSTR, PWSTR};
use wry::{WebView, WebViewExtWindows};

#[derive(Debug, Clone)]
pub struct ShieldsRuntimeConfig {
    pub global_enabled: bool,
    pub tracker_param_stripping: bool,
    pub https_upgrade: bool,
    pub cosmetic_filtering: bool,
    pub disabled_hosts: HashSet<String>,
}

impl ShieldsRuntimeConfig {
    pub fn is_enabled_for_url(&self, source_url: &str) -> bool {
        if !self.global_enabled {
            return false;
        }
        let Some(host) = extract_host(source_url) else {
            return false;
        };
        !self.disabled_hosts.contains(&host)
    }
}

#[derive(Clone)]
pub struct SharedShields {
    pub engine: Rc<RefCell<ShieldsEngine>>,
    pub config: Rc<RefCell<ShieldsRuntimeConfig>>,
}

impl SharedShields {
    pub fn new(engine: ShieldsEngine, config: ShieldsRuntimeConfig) -> Self {
        Self {
            engine: Rc::new(RefCell::new(engine)),
            config: Rc::new(RefCell::new(config)),
        }
    }
}

pub type SharedDownloads = Rc<RefCell<HashMap<u64, ICoreWebView2DownloadOperation>>>;
pub type SharedPermissions = Rc<RefCell<HashMap<String, String>>>;

pub fn new_shared_downloads() -> SharedDownloads {
    Rc::new(RefCell::new(HashMap::new()))
}

pub fn new_shared_permissions(initial: HashMap<String, String>) -> SharedPermissions {
    Rc::new(RefCell::new(initial))
}

thread_local! {
    static PENDING_PERMISSIONS: RefCell<HashMap<u64, (ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2Deferral)>> =
        RefCell::new(HashMap::new());
}
static NEXT_PERMISSION_ID: AtomicU64 = AtomicU64::new(1);

fn permission_kind_meta(kind: COREWEBVIEW2_PERMISSION_KIND) -> (&'static str, &'static str) {
    if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
        ("camera", "Kamera")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
        ("microphone", "Mikrofon")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION {
        ("geolocation", "Lokasi")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS {
        ("notifications", "Notifikasi")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ {
        ("clipboard_read", "Baca Clipboard")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
        ("autoplay", "Putar otomatis media")
    } else {
        ("other", "Izin situs")
    }
}

pub fn respond_permission(id: u64, allow: bool) -> Option<()> {
    let (args, def) = PENDING_PERMISSIONS.with(|m| m.borrow_mut().remove(&id))?;
    unsafe {
        let _ = args.SetState(if allow {
            COREWEBVIEW2_PERMISSION_STATE_ALLOW
        } else {
            COREWEBVIEW2_PERMISSION_STATE_DENY
        });
        let _ = def.Complete();
    }
    Some(())
}

pub fn attach_tab_hooks(
    webview: &WebView,
    tab_id_cell: Arc<AtomicU64>,
    proxy: EventLoopProxy<AppEvent>,
    shields: SharedShields,
    downloads: SharedDownloads,
    permissions: SharedPermissions,
    ask_download_location: Arc<AtomicBool>,
    downloads_dir: PathBuf,
    next_download_id: Arc<AtomicU64>,
    is_internal: bool,
) -> windows::core::Result<()> {
    let controller: ICoreWebView2Controller = webview.controller();
    let core: ICoreWebView2 = unsafe { controller.CoreWebView2()? };

    // Disable noisy default status bar on external pages while keeping DevTools available via F12.
    if let Ok(settings) = unsafe { core.Settings() } {
        apply_default_settings(&settings, is_internal);
    }

    // Track current page URL and currently registered document-start scriptlet ID.
    let current_source = Rc::new(RefCell::new(String::new()));
    let active_doc_script: Rc<RefCell<Option<(String, String)>>> = Rc::new(RefCell::new(None));

    // Register network interception BEFORE initial load_url so no first-load trackers slip through.
    if !is_internal {
        let filter_pattern: Vec<u16> = "*\0".encode_utf16().collect();
        unsafe {
            core.AddWebResourceRequestedFilter(
                PCWSTR(filter_pattern.as_ptr()),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
        }

        let proxy_req = proxy.clone();
        let shields_req = shields.clone();
        let source_req = current_source.clone();
        let id_req = tab_id_cell.clone();
        let req_handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let request = unsafe { args.Request()? };
            let mut uri_raw = PWSTR::null();
            unsafe { request.Uri(&mut uri_raw)? };
            let url = take_pwstr(uri_raw);

            // Never intercept internal schemes or browser UI assets.
            if should_skip_interception(&url) {
                return Ok(());
            }

            let mut method_raw = PWSTR::null();
            let method = if unsafe { request.Method(&mut method_raw) }.is_ok() {
                take_pwstr(method_raw)
            } else {
                "GET".to_string()
            };

            let source_url = source_req.borrow().clone();

            let enabled = {
                let cfg = shields_req.config.borrow();
                let check_target = if source_url.is_empty() {
                    url.as_str()
                } else {
                    source_url.as_str()
                };
                cfg.is_enabled_for_url(check_target)
            };

            if !enabled {
                return Ok(());
            }

            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            unsafe {
                let _ = args.ResourceContext(&mut context);
            }
            let res_type = context_to_adblock_type(context);

            // Don't block top-level document navigations via subresource stubbing.
            if res_type == "document" {
                return Ok(());
            }

            let decision = shields_req
                .engine
                .borrow()
                .decide_network(&url, &source_url, res_type, &method);

            match decision {
                NetworkDecision::Allow => {}
                NetworkDecision::Redirect { content_type, body } => {
                    if let Ok(core2) = sender.cast::<ICoreWebView2_2>() {
                        if let Ok(env) = unsafe { core2.Environment() } {
                            let hdr = format!("Content-Type: {content_type}\r\n");
                            let headers_w: Vec<u16> = hdr.encode_utf16().chain(Some(0)).collect();
                            let reason_w: Vec<u16> = "OK\0".encode_utf16().collect();
                            let stream = unsafe { SHCreateMemStream(Some(&body)) };
                            if let Ok(resp) = unsafe {
                                env.CreateWebResourceResponse(
                                    stream.as_ref(),
                                    200,
                                    PCWSTR(reason_w.as_ptr()),
                                    PCWSTR(headers_w.as_ptr()),
                                )
                            } {
                                let _ = unsafe { args.SetResponse(&resp) };
                            }
                        }
                    }
                    let tab_id = id_req.load(Ordering::Acquire);
                    if tab_id != 0 {
                        let _ = proxy_req.send_event(AppEvent::ShieldsBlocked {
                            tab_id,
                            blocked_url: url,
                        });
                    }
                }
                NetworkDecision::Block => {
                    if let Ok(core2) = sender.cast::<ICoreWebView2_2>() {
                        if let Ok(env) = unsafe { core2.Environment() } {
                            let (status, reason, headers) = blocked_response_meta(context);
                            let headers_w: Vec<u16> = headers.encode_utf16().chain(Some(0)).collect();
                            let reason_w: Vec<u16> = reason.encode_utf16().chain(Some(0)).collect();
                            let stream = unsafe { SHCreateMemStream(Some(&[])) };
                            if let Ok(resp) = unsafe {
                                env.CreateWebResourceResponse(
                                    stream.as_ref(),
                                    status,
                                    PCWSTR(reason_w.as_ptr()),
                                    PCWSTR(headers_w.as_ptr()),
                                )
                            } {
                                let _ = unsafe { args.SetResponse(&resp) };
                            }
                        }
                    }
                    let tab_id = id_req.load(Ordering::Acquire);
                    if tab_id != 0 {
                        let _ = proxy_req.send_event(AppEvent::ShieldsBlocked {
                            tab_id,
                            blocked_url: url,
                        });
                    }
                }
            }

            Ok(())
        }));
        let mut req_token = 0i64;
        unsafe {
            core.add_WebResourceRequested(&req_handler, &mut req_token)?;
        }
    }

    // NavigationStarting: $removeparam, tracker param stripping, HTTPS upgrade, & document-start scriptlets.
    {
        let proxy_nav = proxy.clone();
        let shields_nav = shields.clone();
        let source_nav = current_source.clone();
        let doc_script_nav = active_doc_script;
        let id_nav = tab_id_cell.clone();
        let nav_handler = NavigationStartingEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let mut uri_raw = PWSTR::null();
            unsafe { args.Uri(&mut uri_raw)? };
            let url = take_pwstr(uri_raw);

            if !is_internal {
                let (shields_on, strip_on, upgrade_on, cosmetic_on) = {
                    let c = shields_nav.config.borrow();
                    let active = c.global_enabled
                        && extract_host(&url)
                            .map(|h| !c.disabled_hosts.contains(&h))
                            .unwrap_or(false);
                    (
                        active,
                        active && c.tracker_param_stripping,
                        active && c.https_upgrade,
                        active && c.cosmetic_filtering,
                    )
                };

                let mut rewritten = None;
                if upgrade_on {
                    if let Some(upgraded) = maybe_upgrade_https(&url) {
                        rewritten = Some(upgraded);
                    }
                }
                if shields_on {
                    let candidate = rewritten.as_deref().unwrap_or(&url);
                    if let Some(rp) = shields_nav.engine.borrow().document_rewritten_url(candidate) {
                        rewritten = Some(rp);
                    }
                }
                if strip_on {
                    let candidate = rewritten.as_deref().unwrap_or(&url);
                    if let Some(stripped) = strip_tracking_params(candidate) {
                        rewritten = Some(stripped);
                    }
                }

                if let Some(next_url) = rewritten {
                    if next_url != url {
                        unsafe {
                            let _ = args.SetCancel(true);
                            let next_w: Vec<u16> = next_url.encode_utf16().chain(Some(0)).collect();
                            let _ = sender.Navigate(PCWSTR(next_w.as_ptr()));
                        }
                        return Ok(());
                    }
                }

                // Keep document-start scriptlets synchronized per host (Brave ##+js + early CSS).
                sync_doc_start_script(&sender, &url, shields_on, cosmetic_on, &shields_nav, &doc_script_nav);
            }

            *source_nav.borrow_mut() = url.clone();
            let tab_id = id_nav.load(Ordering::Acquire);
            if tab_id != 0 {
                let _ = proxy_nav.send_event(AppEvent::TabNavigationStarted { tab_id, url });
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            core.add_NavigationStarting(&nav_handler, &mut token)?;
        }
    }

    // NavigationCompleted: finish spinner + inject cosmetic hiding CSS on external pages.
    {
        let proxy_done = proxy.clone();
        let shields_done = shields.clone();
        let source_done = current_source.clone();
        let id_done = tab_id_cell.clone();
        let done_handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let mut is_success = false.into();
            unsafe {
                let _ = args.IsSuccess(&mut is_success);
            }
            let mut src_raw = PWSTR::null();
            let url = if unsafe { sender.Source(&mut src_raw) }.is_ok() {
                take_pwstr(src_raw)
            } else {
                source_done.borrow().clone()
            };
            *source_done.borrow_mut() = url.clone();

            if !is_internal && is_success.as_bool() {
                let cosmetic_on = {
                    let c = shields_done.config.borrow();
                    c.cosmetic_filtering && c.is_enabled_for_url(&url)
                };
                if cosmetic_on {
                    if let Some(css) = shields_done.engine.borrow().cosmetic_css_for_url(&url) {
                        let script = build_cosmetic_script(&css);
                        let script_w: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
                        unsafe {
                            let _ = sender.ExecuteScript(PCWSTR(script_w.as_ptr()), None);
                        }
                    }
                }
            }

            let tab_id = id_done.load(Ordering::Acquire);
            if tab_id != 0 {
                let _ = proxy_done.send_event(AppEvent::TabNavigationCompleted {
                    tab_id,
                    url,
                    success: is_success.as_bool(),
                });
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            core.add_NavigationCompleted(&done_handler, &mut token)?;
        }
    }

    // SourceChanged (handles SPA history.pushState / hash navigations!).
    {
        let proxy_src = proxy.clone();
        let source_cell = current_source.clone();
        let id_src = tab_id_cell.clone();
        let src_handler = SourceChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(sender) = sender else {
                return Ok(());
            };
            let mut src_raw = PWSTR::null();
            unsafe { sender.Source(&mut src_raw)? };
            let url = take_pwstr(src_raw);
            *source_cell.borrow_mut() = url.clone();
            let tab_id = id_src.load(Ordering::Acquire);
            if tab_id != 0 {
                let _ = proxy_src.send_event(AppEvent::TabSourceChanged { tab_id, url });
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            core.add_SourceChanged(&src_handler, &mut token)?;
        }
    }

    // HistoryChanged (exact CanGoBack / CanGoForward sync).
    {
        let proxy_hist = proxy.clone();
        let id_hist = tab_id_cell.clone();
        let hist_handler = HistoryChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(sender) = sender else {
                return Ok(());
            };
            let mut can_back = false.into();
            let mut can_forward = false.into();
            unsafe {
                let _ = sender.CanGoBack(&mut can_back);
                let _ = sender.CanGoForward(&mut can_forward);
            }
            let tab_id = id_hist.load(Ordering::Acquire);
            if tab_id != 0 {
                let _ = proxy_hist.send_event(AppEvent::TabHistoryChanged {
                    tab_id,
                    can_go_back: can_back.as_bool(),
                    can_go_forward: can_forward.as_bool(),
                });
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            core.add_HistoryChanged(&hist_handler, &mut token)?;
        }
    }

    // DocumentTitleChanged.
    {
        let proxy_title = proxy.clone();
        let id_title = tab_id_cell.clone();
        let title_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(sender) = sender else {
                return Ok(());
            };
            let mut raw = PWSTR::null();
            unsafe { sender.DocumentTitle(&mut raw)? };
            let title = take_pwstr(raw);
            let tab_id = id_title.load(Ordering::Acquire);
            if tab_id != 0 {
                let _ = proxy_title.send_event(AppEvent::TabTitleChanged { tab_id, title });
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            core.add_DocumentTitleChanged(&title_handler, &mut token)?;
        }
    }

    // ContainsFullScreenElementChanged (YouTube / HTML5 video fullscreen!).
    {
        let proxy_fs = proxy.clone();
        let id_fs = tab_id_cell.clone();
        let fs_handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _args| {
                let Some(sender) = sender else {
                    return Ok(());
                };
                let mut is_fs = false.into();
                unsafe {
                    let _ = sender.ContainsFullScreenElement(&mut is_fs);
                }
                let tab_id = id_fs.load(Ordering::Acquire);
                if tab_id != 0 {
                    let _ = proxy_fs.send_event(AppEvent::TabFullscreenChanged {
                        tab_id,
                        is_fullscreen: is_fs.as_bool(),
                    });
                }
                Ok(())
            }));
        let mut token = 0i64;
        unsafe {
            let _ = core.add_ContainsFullScreenElementChanged(&fs_handler, &mut token);
        }
    }

    // FaviconChanged (reads PNG straight from WebView2 cache; zero extra network requests).
    if !is_internal {
        if let Ok(core15) = core.cast::<ICoreWebView2_15>() {
            let proxy_fav = proxy.clone();
            let id_fav = tab_id_cell.clone();
            let source_fav = current_source;
            let fav_handler = FaviconChangedEventHandler::create(Box::new(move |sender, _args| {
                let Some(sender) = sender else {
                    return Ok(());
                };
                let Ok(c15) = sender.cast::<ICoreWebView2_15>() else {
                    return Ok(());
                };
                let host = extract_host(&source_fav.borrow()).unwrap_or_default();
                let proxy_cb = proxy_fav.clone();
                let id_cb = id_fav.clone();
                let completed = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                    if hr.is_err() {
                        return Ok(());
                    }
                    let Some(stream) = stream else {
                        return Ok(());
                    };
                    if let Some(png) = read_istream_capped(&stream, 64 * 1024) {
                        if png.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
                            let tab_id = id_cb.load(Ordering::Acquire);
                            if tab_id != 0 {
                                let data_uri = format!(
                                    "data:image/png;base64,{}",
                                    base64_encode(&png)
                                );
                                let _ = proxy_cb.send_event(AppEvent::TabFaviconChanged {
                                    tab_id,
                                    host: host.clone(),
                                    data_uri,
                                });
                            }
                        }
                    }
                    Ok(())
                }));
                unsafe {
                    let _ = c15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &completed);
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = core15.add_FaviconChanged(&fav_handler, &mut token);
            }
        }

        // Audio playing / muted indicators via ICoreWebView2_8.
        if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
            let emit_audio = {
                let proxy_a = proxy.clone();
                let id_a = tab_id_cell.clone();
                move |c8: &ICoreWebView2_8| {
                    let mut playing = false.into();
                    let mut muted = false.into();
                    unsafe {
                        let _ = c8.IsDocumentPlayingAudio(&mut playing);
                        let _ = c8.IsMuted(&mut muted);
                    }
                    let tab_id = id_a.load(Ordering::Acquire);
                    if tab_id != 0 {
                        let _ = proxy_a.send_event(AppEvent::TabAudioChanged {
                            tab_id,
                            playing_audio: playing.as_bool(),
                            muted: muted.as_bool(),
                        });
                    }
                }
            };
            let emit_audio_2 = emit_audio.clone();
            let playing_h =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(s) = sender {
                        if let Ok(c8) = s.cast::<ICoreWebView2_8>() {
                            emit_audio(&c8);
                        }
                    }
                    Ok(())
                }));
            let muted_h = IsMutedChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(s) = sender {
                    if let Ok(c8) = s.cast::<ICoreWebView2_8>() {
                        emit_audio_2(&c8);
                    }
                }
                Ok(())
            }));
            let mut t1 = 0i64;
            let mut t2 = 0i64;
            unsafe {
                let _ = core8.add_IsDocumentPlayingAudioChanged(&playing_h, &mut t1);
                let _ = core8.add_IsMutedChanged(&muted_h, &mut t2);
            }
        }

        // Real-time downloads with Save-As dialog and Pause/Resume/Cancel via ICoreWebView2_4::add_DownloadStarting.
        if let Ok(core4) = core.cast::<ICoreWebView2_4>() {
            let proxy_dl = proxy.clone();
            let ops_map = downloads;
            let dl_dir = downloads_dir;
            let id_gen = next_download_id;
            let ask_flag = ask_download_location;
            let ctrl_dl = controller.clone();
            let dl_handler = DownloadStartingEventHandler::create(Box::new(move |_sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Ok(op) = (unsafe { args.DownloadOperation() }) else {
                    return Ok(());
                };
                let mut uri_raw = PWSTR::null();
                let url = if unsafe { op.Uri(&mut uri_raw) }.is_ok() {
                    take_pwstr(uri_raw)
                } else {
                    String::new()
                };

                // Route Chrome Web Store CRX downloads straight into our safe local CRX installer.
                let lower = url.to_ascii_lowercase();
                if lower.contains("clients2.google.com/service/update2/crx")
                    || lower.contains("clients2.googleusercontent.com/crx/")
                {
                    if let Some(ext_id) = extract_crx_id_from_dl_url(&url) {
                        unsafe {
                            let _ = args.SetCancel(true);
                            let _ = args.SetHandled(true);
                        }
                        let _ = proxy_dl.send_event(AppEvent::UiCommandFromChrome(
                            serde_json::json!({
                                "type": "install_extension_from_store",
                                "input": ext_id
                            })
                            .to_string(),
                        ));
                        return Ok(());
                    }
                }

                let mut res_raw = PWSTR::null();
                let hinted_path = if unsafe { args.ResultFilePath(&mut res_raw) }.is_ok() {
                    Some(take_pwstr(res_raw))
                } else {
                    None
                };
                let hinted_name = hinted_path
                    .as_deref()
                    .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()));
                let filename = suggest_filename_from_url(&url, hinted_name);
                let dest = if ask_flag.load(Ordering::Acquire) {
                    let _defer = unsafe { args.GetDeferral().ok() };
                    let mut parent_hwnd = HWND::default();
                    unsafe {
                        let _ = ctrl_dl.ParentWindow(&mut parent_hwnd);
                    }
                    let chosen = pick_save_download_file(parent_hwnd.0 as isize, &dl_dir, &filename);
                    let Some(path) = chosen else {
                        unsafe {
                            let _ = args.SetCancel(true);
                            let _ = args.SetHandled(true);
                        }
                        if let Some(d) = _defer {
                            unsafe {
                                let _ = d.Complete();
                            }
                        }
                        return Ok(());
                    };
                    let dest_w: Vec<u16> = path
                        .to_string_lossy()
                        .encode_utf16()
                        .chain(Some(0))
                        .collect();
                    unsafe {
                        let _ = args.SetResultFilePath(PCWSTR(dest_w.as_ptr()));
                        let _ = args.SetHandled(true);
                    }
                    if let Some(d) = _defer {
                        unsafe {
                            let _ = d.Complete();
                        }
                    }
                    path
                } else {
                    let d = resolve_destination(&dl_dir, &filename);
                    let dest_w: Vec<u16> = d
                        .to_string_lossy()
                        .encode_utf16()
                        .chain(Some(0))
                        .collect();
                    unsafe {
                        let _ = args.SetResultFilePath(PCWSTR(dest_w.as_ptr()));
                        let _ = args.SetHandled(true);
                    }
                    d
                };
                let final_name = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("download")
                    .to_string();

                let dl_id = id_gen.fetch_add(1, Ordering::Relaxed);
                let mut total_bytes = 0i64;
                unsafe {
                    let _ = op.TotalBytesToReceive(&mut total_bytes);
                }
                let _ = proxy_dl.send_event(AppEvent::DownloadStarted {
                    id: dl_id,
                    url: url.clone(),
                    path: dest.clone(),
                    filename: final_name,
                    total_bytes: total_bytes.max(0) as u64,
                });

                ops_map.borrow_mut().insert(dl_id, op.clone());

                let dl_finished = Arc::new(AtomicBool::new(false));

                let proxy_prog = proxy_dl.clone();
                let ops_prog_cleanup = ops_map.clone();
                let finished_prog = dl_finished.clone();
                let url_prog_done = url.clone();
                let dest_prog_done = dest.clone();
                let last_emit = Rc::new(RefCell::new(std::time::Instant::now()));
                let bytes_h = BytesReceivedChangedEventHandler::create(Box::new(move |op_opt, _| {
                    let Some(cur) = op_opt else {
                        return Ok(());
                    };
                    if finished_prog.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                    let mut got = 0i64;
                    let mut tot = 0i64;
                    let mut can_res = false.into();
                    unsafe {
                        let _ = cur.State(&mut state);
                        let _ = cur.BytesReceived(&mut got);
                        let _ = cur.TotalBytesToReceive(&mut tot);
                        let _ = cur.CanResume(&mut can_res);
                    }
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                        if !finished_prog.swap(true, Ordering::AcqRel) {
                            ops_prog_cleanup.borrow_mut().remove(&dl_id);
                            let _ = proxy_prog.send_event(AppEvent::DownloadCompleted {
                                id: dl_id,
                                url: url_prog_done.clone(),
                                path: Some(dest_prog_done.clone()),
                                success: true,
                                canceled: false,
                            });
                        }
                        return Ok(());
                    }
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && !can_res.as_bool() {
                        if !finished_prog.swap(true, Ordering::AcqRel) {
                            ops_prog_cleanup.borrow_mut().remove(&dl_id);
                            let _ = proxy_prog.send_event(AppEvent::DownloadCompleted {
                                id: dl_id,
                                url: url_prog_done.clone(),
                                path: Some(dest_prog_done.clone()),
                                success: false,
                                canceled: true,
                            });
                        }
                        return Ok(());
                    }
                    if last_emit.borrow().elapsed() < std::time::Duration::from_millis(120) {
                        return Ok(());
                    }
                    *last_emit.borrow_mut() = std::time::Instant::now();
                    let paused = state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && can_res.as_bool();
                    let _ = proxy_prog.send_event(AppEvent::DownloadProgress {
                        id: dl_id,
                        bytes_received: got.max(0) as u64,
                        total_bytes: tot.max(0) as u64,
                        paused,
                        can_resume: can_res.as_bool(),
                    });
                    Ok(())
                }));

                let proxy_state = proxy_dl.clone();
                let ops_cleanup = ops_map.clone();
                let finished_state = dl_finished.clone();
                let url_done = url;
                let dest_done = dest;
                let state_h = StateChangedEventHandler::create(Box::new(move |op_opt, _| {
                    let Some(cur) = op_opt else {
                        return Ok(());
                    };
                    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                    let mut got = 0i64;
                    let mut tot = 0i64;
                    let mut can_res = false.into();
                    unsafe {
                        let _ = cur.State(&mut state);
                        let _ = cur.BytesReceived(&mut got);
                        let _ = cur.TotalBytesToReceive(&mut tot);
                        let _ = cur.CanResume(&mut can_res);
                    }
                    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                        if !finished_state.swap(true, Ordering::AcqRel) {
                            ops_cleanup.borrow_mut().remove(&dl_id);
                            let _ = proxy_state.send_event(AppEvent::DownloadCompleted {
                                id: dl_id,
                                url: url_done.clone(),
                                path: Some(dest_done.clone()),
                                success: true,
                                canceled: false,
                            });
                        }
                    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                        if can_res.as_bool() {
                            if !finished_state.load(Ordering::Acquire) {
                                let _ = proxy_state.send_event(AppEvent::DownloadProgress {
                                    id: dl_id,
                                    bytes_received: got.max(0) as u64,
                                    total_bytes: tot.max(0) as u64,
                                    paused: true,
                                    can_resume: true,
                                });
                            }
                        } else if !finished_state.swap(true, Ordering::AcqRel) {
                            ops_cleanup.borrow_mut().remove(&dl_id);
                            let _ = proxy_state.send_event(AppEvent::DownloadCompleted {
                                id: dl_id,
                                url: url_done.clone(),
                                path: Some(dest_done.clone()),
                                success: false,
                                canceled: true,
                            });
                        }
                    } else if !finished_state.load(Ordering::Acquire) {
                        let _ = proxy_state.send_event(AppEvent::DownloadProgress {
                            id: dl_id,
                            bytes_received: got.max(0) as u64,
                            total_bytes: tot.max(0) as u64,
                            paused: false,
                            can_resume: can_res.as_bool(),
                        });
                    }
                    Ok(())
                }));

                let mut tb = 0i64;
                let mut ts = 0i64;
                unsafe {
                    let _ = op.add_BytesReceivedChanged(&bytes_h, &mut tb);
                    let _ = op.add_StateChanged(&state_h, &mut ts);
                }
                Ok(())
            }));
            let mut dt = 0i64;
            unsafe {
                let _ = core4.add_DownloadStarting(&dl_handler, &mut dt);
            }
        }

        // Site permissions prompt & persistence via add_PermissionRequested.
        {
            let proxy_perm = proxy.clone();
            let perms_map = permissions;
            let perm_h = PermissionRequestedEventHandler::create(Box::new(move |_sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri_raw = PWSTR::null();
                let uri = if unsafe { args.Uri(&mut uri_raw) }.is_ok() {
                    take_pwstr(uri_raw)
                } else {
                    String::new()
                };
                let Some(host) = extract_host(&uri) else {
                    return Ok(());
                };
                let mut kind = COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY;
                if unsafe { args.PermissionKind(&mut kind) }.is_err() {
                    return Ok(());
                }
                let (kind_key, label) = permission_kind_meta(kind);
                let lookup = format!("{host}|{kind_key}");
                if let Some(saved) = perms_map.borrow().get(&lookup).cloned() {
                    unsafe {
                        let _ = args.SetState(if saved == "allow" {
                            COREWEBVIEW2_PERMISSION_STATE_ALLOW
                        } else {
                            COREWEBVIEW2_PERMISSION_STATE_DENY
                        });
                    }
                    return Ok(());
                }
                let Ok(def) = (unsafe { args.GetDeferral() }) else {
                    return Ok(());
                };
                let pid = NEXT_PERMISSION_ID.fetch_add(1, Ordering::Relaxed);
                PENDING_PERMISSIONS.with(|m| {
                    m.borrow_mut().insert(pid, (args.clone(), def));
                });
                let _ = proxy_perm.send_event(AppEvent::PermissionRequested {
                    id: pid,
                    host,
                    kind: kind_key.to_string(),
                    label: label.to_string(),
                });
                Ok(())
            }));
            let mut pt = 0i64;
            unsafe {
                let _ = core.add_PermissionRequested(&perm_h, &mut pt);
            }
        }
    }

    attach_shortcut_hook(&controller, proxy)?;
    Ok(())
}

fn extract_crx_id_from_dl_url(raw_url: &str) -> Option<String> {
    let parsed = url::Url::parse(raw_url).ok()?;
    for (k, v) in parsed.query_pairs() {
        if k == "x" {
            for part in v.split('&') {
                if let Some(id_raw) = part.strip_prefix("id=") {
                    if let Some(id) = crate::extensions::extract_extension_id(id_raw) {
                        return Some(id);
                    }
                }
            }
        }
    }
    None
}

pub fn pause_download(downloads: &SharedDownloads, id: u64) {
    if let Some(op) = downloads.borrow().get(&id) {
        unsafe {
            let _ = op.Pause();
        }
    }
}

pub fn resume_download(downloads: &SharedDownloads, id: u64) {
    if let Some(op) = downloads.borrow().get(&id) {
        unsafe {
            let _ = op.Resume();
        }
    }
}

pub fn cancel_download(downloads: &SharedDownloads, id: u64) {
    if let Some(op) = downloads.borrow().get(&id) {
        unsafe {
            let _ = op.Cancel();
        }
    }
}

pub fn set_tab_muted(webview: &WebView, muted: bool) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
            unsafe {
                let _ = core8.SetIsMuted(muted);
            }
        }
    }
}

pub fn suspend_tab(webview: &WebView, tab_id: u64, proxy: EventLoopProxy<AppEvent>) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let Ok(core3) = core.cast::<ICoreWebView2_3>() else {
        return;
    };
    let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, ok| {
        if hr.is_ok() && ok {
            let _ = proxy.send_event(AppEvent::TabSuspendedChanged {
                tab_id,
                sleeping: true,
            });
        }
        Ok(())
    }));
    unsafe {
        let _ = core3.TrySuspend(&handler);
    }
}

pub fn resume_tab(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
            let mut suspended = false.into();
            unsafe {
                if core3.IsSuspended(&mut suspended).is_ok() && suspended.as_bool() {
                    let _ = core3.Resume();
                }
            }
        }
    }
}

pub fn find_start(
    webview: &WebView,
    tab_id: u64,
    query: &str,
    case_sensitive: bool,
    proxy: EventLoopProxy<AppEvent>,
) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let Ok(core28) = core.cast::<ICoreWebView2_28>() else {
        return;
    };
    let Ok(find) = (unsafe { core28.Find() }) else {
        return;
    };
    let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
        return;
    };
    let Ok(env) = (unsafe { core2.Environment() }) else {
        return;
    };
    let Ok(env15) = env.cast::<ICoreWebView2Environment15>() else {
        return;
    };
    let Ok(opts) = (unsafe { env15.CreateFindOptions() }) else {
        return;
    };
    let q_w: Vec<u16> = query.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = opts.SetFindTerm(PCWSTR(q_w.as_ptr()));
        let _ = opts.SetIsCaseSensitive(case_sensitive);
        let _ = opts.SetShouldHighlightAllMatches(true);
    }

    let emit_idx = {
        let p = proxy.clone();
        FindActiveMatchIndexChangedEventHandler::create(Box::new(move |f_opt, _| {
            if let Some(f) = f_opt {
                let mut idx = 0i32;
                let mut total = 0i32;
                unsafe {
                    let _ = f.ActiveMatchIndex(&mut idx);
                    let _ = f.MatchCount(&mut total);
                }
                let _ = p.send_event(AppEvent::TabFindUpdated {
                    tab_id,
                    active_index: idx,
                    total,
                });
            }
            Ok(())
        }))
    };
    let emit_cnt = {
        let p = proxy.clone();
        FindMatchCountChangedEventHandler::create(Box::new(move |f_opt, _| {
            if let Some(f) = f_opt {
                let mut idx = 0i32;
                let mut total = 0i32;
                unsafe {
                    let _ = f.ActiveMatchIndex(&mut idx);
                    let _ = f.MatchCount(&mut total);
                }
                let _ = p.send_event(AppEvent::TabFindUpdated {
                    tab_id,
                    active_index: idx,
                    total,
                });
            }
            Ok(())
        }))
    };
    let find_after = find.clone();
    let started = FindStartCompletedHandler::create(Box::new(move |hr| {
        if hr.is_ok() {
            let mut idx = 0i32;
            let mut total = 0i32;
            unsafe {
                let _ = find_after.ActiveMatchIndex(&mut idx);
                let _ = find_after.MatchCount(&mut total);
            }
            let _ = proxy.send_event(AppEvent::TabFindUpdated {
                tab_id,
                active_index: idx,
                total,
            });
        }
        Ok(())
    }));

    let mut ti = 0i64;
    let mut tc = 0i64;
    unsafe {
        let _ = find.add_ActiveMatchIndexChanged(&emit_idx, &mut ti);
        let _ = find.add_MatchCountChanged(&emit_cnt, &mut tc);
        let _ = find.Start(&opts, &started);
    }
}

pub fn find_next(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core28) = core.cast::<ICoreWebView2_28>() {
            if let Ok(find) = unsafe { core28.Find() } {
                unsafe {
                    let _ = find.FindNext();
                }
            }
        }
    }
}

pub fn find_prev(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core28) = core.cast::<ICoreWebView2_28>() {
            if let Ok(find) = unsafe { core28.Find() } {
                unsafe {
                    let _ = find.FindPrevious();
                }
            }
        }
    }
}

pub fn find_stop(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core28) = core.cast::<ICoreWebView2_28>() {
            if let Ok(find) = unsafe { core28.Find() } {
                unsafe {
                    let _ = find.Stop();
                }
            }
        }
    }
}

pub fn clear_browsing_data(
    webview: &WebView,
    range_secs: Option<f64>,
    clear_history: bool,
    clear_site_data: bool,
    proxy: EventLoopProxy<AppEvent>,
) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        let _ = proxy.send_event(AppEvent::ClearBrowsingDataDone(
            "Data riwayat lokal dibersihkan.".into(),
        ));
        return;
    };
    let Ok(core13) = core.cast::<ICoreWebView2_13>() else {
        return;
    };
    let Ok(profile) = (unsafe { core13.Profile() }) else {
        return;
    };
    let Ok(profile2) = profile.cast::<ICoreWebView2Profile2>() else {
        return;
    };

    let mut kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(0);
    if clear_history {
        kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(
            kinds.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0,
        );
    }
    if clear_site_data {
        kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(
            kinds.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES.0
                | COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE.0,
        );
    }
    if kinds.0 == 0 {
        let _ = proxy.send_event(AppEvent::ClearBrowsingDataDone(
            "Pilih minimal satu jenis data untuk dihapus.".into(),
        ));
        return;
    }

    let now = crate::storage::now_unix_secs() as f64;
    let start = range_secs.map(|d| (now - d).max(0.0)).unwrap_or(0.0);
    let end = now + 60.0;

    let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |hr| {
        let msg = if hr.is_ok() {
            "Data browsing berhasil dihapus."
        } else {
            "Gagal menghapus sebagian data WebView2."
        };
        let _ = proxy.send_event(AppEvent::ClearBrowsingDataDone(msg.into()));
        Ok(())
    }));
    unsafe {
        let _ = profile2.ClearBrowsingDataInTimeRange(kinds, start, end, &handler);
    }
}

pub fn set_tab_volume(webview: &WebView, percent: u8) {
    let clamped = percent.min(100);
    let vol = (clamped as f64) / 100.0;
    let script = format!(
        r#"(() => {{
          const v = {vol:.4};
          const applyToDoc = (doc) => {{
            try {{
              doc.querySelectorAll('video, audio').forEach((m) => {{
                if (Math.abs(m.volume - v) > 0.005) m.volume = v;
                if (!m.__mbVolBound) {{
                  m.__mbVolBound = true;
                  m.addEventListener('volumechange', () => {{
                    const want = window.__mbTabVolume;
                    if (typeof want === 'number' && !m.__mbVolApplying && Math.abs(m.volume - want) > 0.01) {{
                      m.__mbVolApplying = true;
                      try {{ m.volume = want; }} finally {{ m.__mbVolApplying = false; }}
                    }}
                  }});
                }}
              }});
              doc.querySelectorAll('iframe').forEach((f) => {{
                try {{ if (f.contentDocument) applyToDoc(f.contentDocument); }} catch {{}}
              }});
            }} catch {{}}
          }};
          window.__mbTabVolume = v;
          if (!window.__mbVolHooked) {{
            window.__mbVolHooked = true;
            try {{
              const origPlay = HTMLMediaElement.prototype.play;
              HTMLMediaElement.prototype.play = function(...args) {{
                const want = window.__mbTabVolume;
                if (typeof want === 'number' && Math.abs(this.volume - want) > 0.005) {{
                  this.volume = want;
                }}
                return origPlay.apply(this, args);
              }};
            }} catch {{}}
            try {{
              const obs = new MutationObserver(() => applyToDoc(document));
              obs.observe(document.documentElement || document, {{ childList: true, subtree: true }});
            }} catch {{}}
          }}
          applyToDoc(document);
        }})();"#
    );
    let _ = webview.evaluate_script(&script);
}

pub fn toggle_media_playback(webview: &WebView) {
    let script = r#"(() => {
      const list = Array.from(document.querySelectorAll('video, audio'));
      if (!list.length) return;
      const playing = list.filter(m => !m.paused && !m.ended);
      if (playing.length) {
        playing.forEach(m => { try { m.pause(); } catch {} });
      } else {
        const target = list.sort((a, b) => (b.duration || 0) - (a.duration || 0))[0];
        if (target) { try { target.play(); } catch {} }
      }
    })();"#;
    let _ = webview.evaluate_script(script);
}

pub fn query_site_cookies(webview: &WebView, proxy: EventLoopProxy<AppEvent>) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        let _ = proxy.send_event(AppEvent::SiteCookiesLoaded(Vec::new()));
        return;
    };
    let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
        let _ = proxy.send_event(AppEvent::SiteCookiesLoaded(Vec::new()));
        return;
    };
    let Ok(mgr) = (unsafe { core2.CookieManager() }) else {
        let _ = proxy.send_event(AppEvent::SiteCookiesLoaded(Vec::new()));
        return;
    };
    let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
        let mut counts: HashMap<String, usize> = HashMap::new();
        if hr.is_ok() {
            if let Some(cookies) = list {
                let mut len = 0u32;
                let _ = unsafe { cookies.Count(&mut len) };
                for i in 0..len {
                    if let Ok(cookie) = unsafe { cookies.GetValueAtIndex(i) } {
                        let mut raw_dom = windows::core::PWSTR::null();
                        if unsafe { cookie.Domain(&mut raw_dom) }.is_ok() && !raw_dom.is_null() {
                            let dom = take_pwstr(raw_dom)
                                .trim()
                                .trim_start_matches('.')
                                .to_ascii_lowercase();
                            if !dom.is_empty() {
                                *counts.entry(dom).or_insert(0) += 1;
                            }
                        }
                    }
                }
            }
        }
        let mut out: Vec<(String, usize)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let _ = proxy.send_event(AppEvent::SiteCookiesLoaded(out));
        Ok(())
    }));
    unsafe {
        let _ = mgr.GetCookies(PCWSTR::null(), &handler);
    }
}

pub fn delete_site_cookies(webview: &WebView, domain: String, proxy: EventLoopProxy<AppEvent>) {
    let target = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    if target.is_empty() {
        return;
    }
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        let _ = proxy.send_event(AppEvent::SiteCookiesDeleted {
            domain: target,
            deleted: 0,
        });
        return;
    };
    let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
        return;
    };
    let Ok(mgr) = (unsafe { core2.CookieManager() }) else {
        return;
    };
    let mgr_cb = mgr.clone();
    let target_cb = target.clone();
    let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list| {
        let mut deleted = 0usize;
        if hr.is_ok() {
            if let Some(cookies) = list {
                let mut len = 0u32;
                let _ = unsafe { cookies.Count(&mut len) };
                let suffix = format!(".{target_cb}");
                for i in 0..len {
                    if let Ok(cookie) = unsafe { cookies.GetValueAtIndex(i) } {
                        let mut raw_dom = windows::core::PWSTR::null();
                        if unsafe { cookie.Domain(&mut raw_dom) }.is_ok() && !raw_dom.is_null() {
                            let dom = take_pwstr(raw_dom)
                                .trim()
                                .trim_start_matches('.')
                                .to_ascii_lowercase();
                            if dom == target_cb || dom.ends_with(&suffix) {
                                if unsafe { mgr_cb.DeleteCookie(&cookie) }.is_ok() {
                                    deleted += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        let _ = proxy.send_event(AppEvent::SiteCookiesDeleted {
            domain: target_cb.clone(),
            deleted,
        });
        Ok(())
    }));
    unsafe {
        let _ = mgr.GetCookies(PCWSTR::null(), &handler);
    }
}

pub fn pick_wallpaper_file(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
        let title: Vec<u16> = "Pilih gambar wallpaper Tab Baru (PNG/JPG/WEBP)\0"
            .encode_utf16()
            .collect();
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        if dialog.Show(Some(HWND(owner_hwnd as *mut _))).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let raw_pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = raw_pwstr.to_string().ok();
        CoTaskMemFree(Some(raw_pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

fn is_vk_down(vk: i32) -> bool {
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

pub fn attach_shortcut_hook(
    controller: &ICoreWebView2Controller,
    proxy: EventLoopProxy<AppEvent>,
) -> windows::core::Result<()> {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
        unsafe { args.KeyEventKind(&mut kind)? };
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        {
            return Ok(());
        }
        let mut vk = 0u32;
        unsafe { args.VirtualKey(&mut vk)? };

        let mut status = Default::default();
        let has_status = unsafe { args.PhysicalKeyStatus(&mut status) }.is_ok();
        let is_repeat = has_status && status.WasKeyDown.as_bool();

        // Use GetAsyncKeyState instead of GetKeyState because WebView2 delivers
        // AcceleratorKeyPressed outside the Win32 TranslateMessage queue where
        // synchronous GetKeyState can report stale modifier bits.
        let ctrl = is_vk_down(0x11) || is_vk_down(0xA2) || is_vk_down(0xA3);
        let shift = is_vk_down(0x10) || is_vk_down(0xA0) || is_vk_down(0xA1);
        let alt = is_vk_down(0x12)
            || is_vk_down(0xA4)
            || is_vk_down(0xA5)
            || (has_status && status.IsMenuKeyDown.as_bool());

        if let Some(action) = map_shortcut(vk, ctrl, shift, alt) {
            unsafe {
                let _ = args.SetHandled(true);
            }
            if !is_repeat || allows_repeat(action) {
                let _ = proxy.send_event(AppEvent::Shortcut(action));
            }
        }
        Ok(())
    }));
    let mut token = 0i64;
    unsafe {
        controller.add_AcceleratorKeyPressed(&handler, &mut token)?;
    }
    Ok(())
}

fn allows_repeat(action: ShortcutAction) -> bool {
    matches!(
        action,
        ShortcutAction::ZoomIn
            | ShortcutAction::ZoomOut
            | ShortcutAction::NextTab
            | ShortcutAction::PrevTab
            | ShortcutAction::Back
            | ShortcutAction::Forward
    )
}

fn sync_doc_start_script(
    core: &ICoreWebView2,
    url: &str,
    shields_on: bool,
    cosmetic_on: bool,
    shields: &SharedShields,
    slot: &Rc<RefCell<Option<(String, String)>>>,
) {
    let target_host = if shields_on {
        extract_host(url)
    } else {
        None
    };

    if let Some((prev_host, _)) = slot.borrow().as_ref() {
        if target_host.as_deref() == Some(prev_host.as_str()) {
            return;
        }
    }

    if let Some((_, old_id)) = slot.borrow_mut().take() {
        let old_w: Vec<u16> = old_id.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = core.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(old_w.as_ptr()));
        }
    }

    if !shields_on {
        return;
    }

    let Some((host, script)) = shields
        .engine
        .borrow()
        .document_start_script_for_url(url, cosmetic_on)
    else {
        return;
    };

    let script_w: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
    let slot_cb = slot.clone();
    let host_cb = host;
    let completed = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
        move |hr, id| {
            if hr.is_ok() {
                if !id.is_empty() {
                    *slot_cb.borrow_mut() = Some((host_cb.clone(), id));
                }
            }
            Ok(())
        },
    ));
    unsafe {
        let _ = core.AddScriptToExecuteOnDocumentCreated(PCWSTR(script_w.as_ptr()), &completed);
    }
}

pub fn prepare_document_script(webview: &WebView, url: &str, shields: &SharedShields) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let (shields_on, cosmetic_on) = {
        let c = shields.config.borrow();
        let active = c.is_enabled_for_url(url);
        (active, active && c.cosmetic_filtering)
    };
    if !shields_on {
        return;
    }
    let Some((_, script)) = shields
        .engine
        .borrow()
        .document_start_script_for_url(url, cosmetic_on)
    else {
        return;
    };
    let script_w: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = core.AddScriptToExecuteOnDocumentCreated(PCWSTR(script_w.as_ptr()), None);
    }
}

pub fn navigate_webview(webview: &WebView, url: &str) {
    let controller = webview.controller();
    if let Ok(core) = unsafe { controller.CoreWebView2() } {
        let wide: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = core.Navigate(PCWSTR(wide.as_ptr()));
        }
    }
}

pub fn go_back(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        unsafe {
            let _ = core.GoBack();
        }
    }
}

pub fn go_forward(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        unsafe {
            let _ = core.GoForward();
        }
    }
}

pub fn reload(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        unsafe {
            let _ = core.Reload();
        }
    }
}

pub fn stop(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        unsafe {
            let _ = core.Stop();
        }
    }
}

pub fn open_devtools(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        unsafe {
            let _ = core.OpenDevToolsWindow();
        }
    }
}

pub fn set_zoom_factor(webview: &WebView, factor: f64) {
    let clamped = factor.clamp(0.5, 3.0);
    unsafe {
        let _ = webview.controller().SetZoomFactor(clamped);
    }
}

pub fn set_memory_usage_low(webview: &WebView, low: bool) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            unsafe {
                let _ = core19.SetMemoryUsageTargetLevel(level);
            }
        }
    }
}

pub fn show_window_no_activate(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            h,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn show_window_top(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let _ = SetForegroundWindow(h);
    }
}

pub fn is_window_or_child_active(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let fg = GetForegroundWindow();
        if fg == h || (!fg.0.is_null() && IsChild(h, fg).as_bool()) {
            return true;
        }
        let focused = GetFocus();
        focused == h || (!focused.0.is_null() && IsChild(h, focused).as_bool())
    }
}

/// Returns true when Win32 keyboard focus is sitting on the bare top-level shell window
/// (or nowhere) instead of inside a child WebView2 control.
pub fn is_bare_window_focused(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let focused = GetFocus();
        focused.0.is_null() || focused == h
    }
}

pub fn hide_window(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
    }
}

fn read_process_working_set_bytes(pid: u32) -> u64 {
    if pid == 0 {
        return 0;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid)
        else {
            return 0;
        };
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = K32GetProcessMemoryInfo(handle, &mut pmc, pmc.cb).as_bool();
        let _ = CloseHandle(handle);
        if ok { pmc.WorkingSetSize as u64 } else { 0 }
    }
}

pub fn query_tab_memory_usage(webview: &WebView, tab_id: u64, proxy: EventLoopProxy<AppEvent>) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let Ok(core20) = core.cast::<ICoreWebView2_20>() else {
        return;
    };
    let mut target_frame_id = 0u32;
    if unsafe { core20.FrameId(&mut target_frame_id) }.is_err() || target_frame_id == 0 {
        return;
    }
    let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
        return;
    };
    let Ok(env) = (unsafe { core2.Environment() }) else {
        return;
    };
    let Ok(env13) = env.cast::<ICoreWebView2Environment13>() else {
        return;
    };

    let handler = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |hr, list_opt| {
        if hr.is_err() {
            return Ok(());
        }
        let Some(list) = list_opt else {
            return Ok(());
        };
        let mut count = 0u32;
        if unsafe { list.Count(&mut count) }.is_err() {
            return Ok(());
        }

        let mut matched_pids: HashSet<u32> = HashSet::new();
        let mut shared = false;
        for idx in 0..count {
            let Ok(ext_info) = (unsafe { list.GetValueAtIndex(idx) }) else {
                continue;
            };
            let Ok(proc_info) = (unsafe { ext_info.ProcessInfo() }) else {
                continue;
            };
            let mut kind = COREWEBVIEW2_PROCESS_KIND_RENDERER;
            if unsafe { proc_info.Kind(&mut kind) }.is_err()
                || kind != COREWEBVIEW2_PROCESS_KIND_RENDERER
            {
                continue;
            }
            let Ok(frames) = (unsafe { ext_info.AssociatedFrameInfos() }) else {
                continue;
            };
            let Ok(iter) = (unsafe { frames.GetIterator() }) else {
                continue;
            };
            let mut has_target = false;
            let mut top_frames = 0u32;
            loop {
                let mut has_cur = false.into();
                if unsafe { iter.HasCurrent(&mut has_cur) }.is_err() || !has_cur.as_bool() {
                    break;
                }
                if let Ok(frame_info) = unsafe { iter.GetCurrent() } {
                    if let Ok(fi2) = frame_info.cast::<ICoreWebView2FrameInfo2>() {
                        if unsafe { fi2.ParentFrameInfo() }.is_err() {
                            top_frames = top_frames.saturating_add(1);
                        }
                        let mut fid = 0u32;
                        if unsafe { fi2.FrameId(&mut fid) }.is_ok() && fid == target_frame_id {
                            has_target = true;
                        }
                    }
                }
                let mut moved = false.into();
                if unsafe { iter.MoveNext(&mut moved) }.is_err() || !moved.as_bool() {
                    break;
                }
            }
            if has_target {
                let mut pid = 0i32;
                if unsafe { proc_info.ProcessId(&mut pid) }.is_ok() && pid > 0 {
                    matched_pids.insert(pid as u32);
                    if top_frames > 1 {
                        shared = true;
                    }
                }
            }
        }

        if !matched_pids.is_empty() {
            let mut total_bytes = 0u64;
            for pid in matched_pids {
                total_bytes = total_bytes.saturating_add(read_process_working_set_bytes(pid));
            }
            if total_bytes > 0 {
                let _ = proxy.send_event(AppEvent::TabMemoryUpdated {
                    tab_id,
                    memory_bytes: total_bytes,
                    shared,
                });
            }
        }
        Ok(())
    }));
    unsafe {
        let _ = env13.GetProcessExtendedInfos(&handler);
    }
}

pub fn set_preferred_color_scheme(webview: &WebView, mode: ThemeMode) {
    let scheme = match mode {
        ThemeMode::System => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
        ThemeMode::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        ThemeMode::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    };
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core13) = core.cast::<ICoreWebView2_13>() {
            if let Ok(profile) = unsafe { core13.Profile() } {
                unsafe {
                    let _ = profile.SetPreferredColorScheme(scheme);
                }
            }
        }
    }
}

pub fn reparent_webview(webview: &WebView, new_parent_hwnd: isize) {
    // CRITICAL: use wry's reparent() so wry's container HWND moves with the WebView2 controller.
    // Calling controller.SetParentWindow() directly leaves wry's container behind and breaks set_bounds().
    let _ = webview.reparent(new_parent_hwnd);
    unsafe {
        let _ = webview.controller().NotifyParentWindowPositionChanged();
    }
}

pub fn apply_rounded_corners(hwnd: isize) {
    let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

thread_local! {
    static PENDING_CAPTURES: RefCell<HashMap<u64, IStream>> = RefCell::new(HashMap::new());
}
static NEXT_CAPTURE_ID: AtomicU64 = AtomicU64::new(1);

pub fn capture_screenshot(
    webview: &WebView,
    downloads_dir: PathBuf,
    current_url: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        let _ = proxy.send_event(AppEvent::ScreenshotFailed("Tab aktif tidak siap difoto.".into()));
        return;
    };
    let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
        let _ = proxy.send_event(AppEvent::ScreenshotFailed("Gagal membuat buffer gambar.".into()));
        return;
    };
    let cid = NEXT_CAPTURE_ID.fetch_add(1, Ordering::Relaxed);
    PENDING_CAPTURES.with(|m| {
        m.borrow_mut().insert(cid, stream.clone());
    });
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        let st_opt = PENDING_CAPTURES.with(|m| m.borrow_mut().remove(&cid));
        let Some(st) = st_opt else {
            return Ok(());
        };
        if hr.is_err() {
            let _ = proxy.send_event(AppEvent::ScreenshotFailed(
                "WebView2 gagal mengambil screenshot.".into(),
            ));
            return Ok(());
        }
        unsafe {
            let _ = st.Seek(0, STREAM_SEEK_SET, None);
        }
        let Some(bytes) = read_istream_capped(&st, 32 * 1024 * 1024) else {
            let _ = proxy.send_event(AppEvent::ScreenshotFailed(
                "Screenshot kosong atau terlalu besar.".into(),
            ));
            return Ok(());
        };
        let ts = crate::storage::now_unix_secs();
        let dest = resolve_destination(&downloads_dir, &format!("mybrowser-screenshot-{ts}.png"));
        match std::fs::write(&dest, &bytes) {
            Ok(()) => {
                let _ = proxy.send_event(AppEvent::ScreenshotCaptured {
                    path: dest,
                    bytes: bytes.len(),
                    url: current_url,
                });
            }
            Err(err) => {
                let _ = proxy.send_event(AppEvent::ScreenshotFailed(format!(
                    "Gagal menyimpan PNG: {err}"
                )));
            }
        }
        Ok(())
    }));
    if unsafe {
        core.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        )
    }
    .is_err()
    {
        PENDING_CAPTURES.with(|m| {
            m.borrow_mut().remove(&cid);
        });
    }
}

pub fn extract_reader_article(
    webview: &WebView,
    fallback_url: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let script = r#"(() => {
        const clean = (s) => (s || '').replace(/\s+/g, ' ').trim();
        const root = document.querySelector('article') || document.querySelector('main') || document.body;
        const h1 = (root && root.querySelector('h1')) || document.querySelector('h1');
        const title = clean((h1 && h1.innerText) || document.title || location.hostname);
        const byEl = document.querySelector('[rel="author"], .author, .byline, meta[name="author"]');
        const byline = byEl ? clean(byEl.content || byEl.innerText || '') : location.hostname;
        const paras = [];
        if (root) {
            const nodes = root.querySelectorAll('h2, h3, p, li, blockquote');
            const seen = new Set();
            for (const n of nodes) {
                if (n.closest('nav, header, footer, aside, script, style, noscript, form')) continue;
                const txt = clean(n.innerText);
                if (txt.length < (n.tagName === 'H2' || n.tagName === 'H3' ? 4 : 30)) continue;
                if (seen.has(txt)) continue;
                seen.add(txt);
                paras.push(n.tagName === 'H2' || n.tagName === 'H3' ? '## ' + txt : txt);
                if (paras.length >= 220) break;
            }
        }
        return JSON.stringify({ title, byline, url: location.href, paragraphs: paras });
    })()"#;
    let wide: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw_json| {
        if hr.is_ok() {
            // ExecuteScript returns a JSON-encoded string containing our JSON object.
            if let Ok(inner) = serde_json::from_str::<String>(&raw_json) {
                if let Ok(mut art) = serde_json::from_str::<crate::events::ReaderArticle>(&inner) {
                    if art.url.is_empty() {
                        art.url = fallback_url.clone();
                    }
                    if art.paragraphs.is_empty() {
                        art.paragraphs.push(
                            "Tidak ditemukan teks artikel yang cukup panjang pada halaman ini.".into(),
                        );
                    }
                    let _ = proxy.send_event(AppEvent::ReaderArticleExtracted(art));
                }
            }
        }
        Ok(())
    }));
    unsafe {
        let _ = core.ExecuteScript(PCWSTR(wide.as_ptr()), &handler);
    }
}

pub fn toggle_picture_in_picture(webview: &WebView) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let script = r#"(() => {
        if (document.pictureInPictureElement) {
            document.exitPictureInPicture().catch(() => {});
            return;
        }
        const vids = Array.from(document.querySelectorAll('video'));
        const active = vids.find(v => !v.paused && v.readyState >= 2) || vids.find(v => v.readyState >= 2) || vids[0];
        if (active && active.requestPictureInPicture) {
            active.requestPictureInPicture().catch(() => {});
        }
    })()"#;
    let wide: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = core.ExecuteScript(PCWSTR(wide.as_ptr()), None);
    }
}

pub fn extract_google_account(webview: &WebView, proxy: EventLoopProxy<AppEvent>) {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return;
    };
    let script = r#"(() => {
        const host = (location.hostname || '').toLowerCase();
        const isGoogle = host === 'google.com' || host.endsWith('.google.com') || host === 'youtube.com' || host.endsWith('.youtube.com');
        if (!isGoogle) return '';
        let name = null;
        let email = null;
        let avatar_url = null;
        const candidates = document.querySelectorAll(
            'a[aria-label*="Google Account"], a[aria-label*="Akun Google"], button[aria-label*="Google Account"], button[aria-label*="Akun Google"], [role="button"][aria-label*="Google Account"], [role="button"][aria-label*="Akun Google"], a[href*="SignOutOptions"]'
        );
        for (const btn of candidates) {
            const raw = (btn.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
            if (raw) {
                const emailMatch = raw.match(/[^\s()<>"]+@[^\s()<>"]+\.[^\s()<>"]+/);
                if (emailMatch) email = emailMatch[0].trim();
                let nm = raw
                    .replace(/^(Google Account|Akun Google)\s*:?\s*/i, '')
                    .replace(/\([^)]*@[^)]*\)/g, '')
                    .replace(/[^\s()<>"]+@[^\s()<>"]+\.[^\s()<>"]+/g, '')
                    .replace(/[\(\),|•]+$/g, '')
                    .trim();
                nm = nm.split(',')[0].replace(/[:|]+$/g, '').trim();
                if (nm.length > 0 && nm.length < 80) name = nm;
            }
            const innerImg = btn.querySelector('img');
            if (innerImg && innerImg.src && innerImg.src.startsWith('https://') && innerImg.src.includes('googleusercontent.com')) {
                avatar_url = innerImg.src;
            }
            if (name || email) break;
        }
        if (!avatar_url) {
            const imgs = document.querySelectorAll(
                '#avatar-btn img, yt-img-shadow#avatar img, img[src*="googleusercontent.com"]'
            );
            for (const img of imgs) {
                const rect = img.getBoundingClientRect();
                const sz = Math.max(rect.width || 0, rect.height || 0, img.naturalWidth || 0);
                if (sz >= 16 && sz <= 200 && img.src && img.src.startsWith('https://') && img.src.includes('googleusercontent.com')) {
                    avatar_url = img.src;
                    break;
                }
            }
        }
        if (!name && !email && !avatar_url) return '';
        if (avatar_url) {
            avatar_url = avatar_url.replace(/=s\d+-/, '=s96-');
        }
        return JSON.stringify({ name, email, avatar_url });
    })()"#;
    let wide: Vec<u16> = script.encode_utf16().chain(Some(0)).collect();
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw_json| {
        if hr.is_ok() {
            if let Ok(inner) = serde_json::from_str::<String>(&raw_json) {
                if !inner.is_empty() {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&inner) {
                        let name = val.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let email = val.get("email").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let avatar_url = val
                            .get("avatar_url")
                            .and_then(|v| v.as_str())
                            .filter(|u| is_safe_google_avatar_url(u))
                            .map(|s| s.to_string());
                        if name.is_some() || email.is_some() || avatar_url.is_some() {
                            let _ = proxy.send_event(AppEvent::GoogleAccountDetected {
                                name,
                                email,
                                avatar_url,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }));
    unsafe {
        let _ = core.ExecuteScript(PCWSTR(wide.as_ptr()), &handler);
    }
}

pub fn is_safe_google_avatar_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    host == "googleusercontent.com" || host.ends_with(".googleusercontent.com")
}

pub fn fetch_google_avatar_data_uri(raw_url: &str) -> Option<String> {
    if !is_safe_google_avatar_url(raw_url) {
        return None;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .build()
        .into();
    let mut resp = agent.get(raw_url).call().ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let bytes = resp.body_mut().with_config().limit(512 * 1024).read_to_vec().ok()?;
    if bytes.is_empty() || bytes.len() > 512 * 1024 {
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

pub fn pick_save_download_file(
    owner_hwnd: isize,
    default_dir: &Path,
    default_name: &str,
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT);
        let title: Vec<u16> = "Simpan unduhan sebagai\0".encode_utf16().collect();
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        let dir_w: Vec<u16> = default_dir
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        if let Ok(folder_item) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(dir_w.as_ptr()), None)
        {
            let _ = dialog.SetFolder(&folder_item);
        }
        let def_w: Vec<u16> = default_name.encode_utf16().chain(Some(0)).collect();
        let _ = dialog.SetFileName(PCWSTR(def_w.as_ptr()));
        let owner = if owner_hwnd != 0 {
            Some(HWND(owner_hwnd as *mut _))
        } else {
            None
        };
        if dialog.Show(owner).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let raw_pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = raw_pwstr.to_string().ok();
        CoTaskMemFree(Some(raw_pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

pub fn show_print_ui(webview: &WebView) {
    if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
        if let Ok(core16) = core.cast::<ICoreWebView2_16>() {
            unsafe {
                let _ = core16.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER);
            }
        }
    }
}

pub fn generate_secure_password(length: usize, include_symbols: bool) -> String {
    let len = length.clamp(8, 64);
    let charset: &[u8] = if include_symbols {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*()-_=+?"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
    };
    let mut random_bytes = vec![0u8; len];
    let _ = unsafe {
        BCryptGenRandom(None, &mut random_bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
    };
    random_bytes
        .into_iter()
        .map(|b| charset[(b as usize) % charset.len()] as char)
        .collect()
}

pub fn pick_save_html_file(owner_hwnd: isize, default_name: &str) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT);
        let title: Vec<u16> = "Ekspor Bookmark ke HTML\0".encode_utf16().collect();
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        let def_w: Vec<u16> = default_name.encode_utf16().chain(Some(0)).collect();
        let _ = dialog.SetFileName(PCWSTR(def_w.as_ptr()));
        let ext_w: Vec<u16> = "html\0".encode_utf16().collect();
        let _ = dialog.SetDefaultExtension(PCWSTR(ext_w.as_ptr()));
        if dialog.Show(Some(HWND(owner_hwnd as *mut _))).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let raw_pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = raw_pwstr.to_string().ok();
        CoTaskMemFree(Some(raw_pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

pub fn window_contains_top_band(hwnd: isize, px: i32, py: i32) -> bool {
    let h = HWND(hwnd as *mut _);
    if !unsafe { IsWindowVisible(h) }.as_bool() {
        return false;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(h, &mut rect) }.is_err() {
        return false;
    }
    let top_band_bottom = rect.top + 180;
    px >= rect.left && px <= rect.right && py >= rect.top && py <= top_band_bottom
}

pub fn is_cursor_inside_screen_rect(x: f64, y: f64, w: f64, h: f64) -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    let px = pt.x as f64;
    let py = pt.y as f64;
    px >= x && px <= x + w && py >= y && py <= y + h
}

const MYBROWSER_TAB_HOST_PROP: &str = "MyBrowserTabHost";
const MYBROWSER_COPYDATA_MAGIC: usize = 0x4D59_4252_5441_4201;

#[repr(C)]
struct CopyDataStruct {
    dw_data: usize,
    cb_data: u32,
    lp_data: *mut core::ffi::c_void,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MergeTabPayload {
    url: String,
    #[serde(default)]
    private: bool,
}

thread_local! {
    static TAB_MERGE_STATE: RefCell<HashMap<isize, (EventLoopProxy<AppEvent>, WNDPROC)>> =
        RefCell::new(HashMap::new());
    static WINDOW_BG_COLOR: RefCell<HashMap<isize, u32>> =
        RefCell::new(HashMap::new());
}

pub fn set_window_bg_color(hwnd: isize, r: u8, g: u8, b: u8) {
    let colorref = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
    WINDOW_BG_COLOR.with(|m| {
        m.borrow_mut().insert(hwnd, colorref);
    });
}

unsafe extern "system" fn tab_merge_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let key = hwnd.0 as isize;
    if msg == WM_ERASEBKGND && wparam.0 != 0 {
        let color = WINDOW_BG_COLOR.with(|m| m.borrow().get(&key).copied());
        if let Some(rgb) = color {
            unsafe {
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect).is_ok() {
                    let brush = CreateSolidBrush(COLORREF(rgb));
                    if !brush.0.is_null() {
                        FillRect(HDC(wparam.0 as *mut _), &rect, brush);
                        let _ = DeleteObject(brush.into());
                        return LRESULT(1);
                    }
                }
            }
        }
    }
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let cds = unsafe { &*(lparam.0 as *const CopyDataStruct) };
        if cds.dw_data == MYBROWSER_COPYDATA_MAGIC
            && !cds.lp_data.is_null()
            && cds.cb_data > 0
            && cds.cb_data <= 64 * 1024
        {
            let slice = unsafe {
                std::slice::from_raw_parts(cds.lp_data as *const u8, cds.cb_data as usize)
            };
            if let Ok(payload) = serde_json::from_slice::<MergeTabPayload>(slice) {
                let lower = payload.url.trim().to_ascii_lowercase();
                if !lower.starts_with("javascript:") && !lower.starts_with("vbscript:") {
                    let proxy_opt = TAB_MERGE_STATE
                        .with(|m| m.borrow().get(&key).map(|(p, _)| p.clone()));
                    if let Some(proxy) = proxy_opt {
                        let _ = proxy.send_event(AppEvent::MergeTabReceived {
                            url: payload.url,
                            private: payload.private,
                        });
                        return LRESULT(1);
                    }
                }
            }
        }
    }

    let prev = TAB_MERGE_STATE.with(|m| {
        if msg == WM_NCDESTROY {
            WINDOW_BG_COLOR.with(|bg| {
                bg.borrow_mut().remove(&key);
            });
            m.borrow_mut().remove(&key).map(|(_, p)| p)
        } else {
            m.borrow().get(&key).map(|(_, p)| *p)
        }
    });

    if msg == WM_NCDESTROY {
        let prop_w: Vec<u16> = MYBROWSER_TAB_HOST_PROP
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe {
            let _ = RemovePropW(hwnd, PCWSTR(prop_w.as_ptr()));
        }
    }

    if let Some(prev_proc) = prev {
        unsafe { CallWindowProcW(prev_proc, hwnd, msg, wparam, lparam) }
    } else {
        LRESULT(0)
    }
}

pub fn install_tab_merge_hook(hwnd: isize, proxy: EventLoopProxy<AppEvent>) {
    let h = HWND(hwnd as *mut _);
    let prop_w: Vec<u16> = MYBROWSER_TAB_HOST_PROP
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let _ = SetPropW(h, PCWSTR(prop_w.as_ptr()), Some(HANDLE(1 as *mut _)));
        let prev_raw = SetWindowLongPtrW(h, GWLP_WNDPROC, tab_merge_wndproc as *const () as isize);
        let prev: WNDPROC = core::mem::transmute(prev_raw);
        TAB_MERGE_STATE.with(|m| {
            m.borrow_mut().insert(hwnd, (proxy, prev));
        });
    }
}

struct EnumSearchCtx {
    self_hwnd: isize,
    drop_pt: Option<(i32, i32)>,
    found: Option<isize>,
}

unsafe extern "system" fn enum_mybrowser_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut EnumSearchCtx) };
    let candidate = hwnd.0 as isize;
    if candidate == ctx.self_hwnd {
        return BOOL(1);
    }
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }
    let prop_w: Vec<u16> = MYBROWSER_TAB_HOST_PROP
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let prop = unsafe { GetPropW(hwnd, PCWSTR(prop_w.as_ptr())) };
    if prop.0.is_null() {
        return BOOL(1);
    }
    if let Some((px, py)) = ctx.drop_pt {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
            // Match the target window's top bar band (tab strip + toolbar area) so
            // dragging down onto empty content still tears off cleanly into a new window.
            let top_band_bottom = rect.top + 180;
            if px >= rect.left && px <= rect.right && py >= rect.top && py <= top_band_bottom {
                ctx.found = Some(candidate);
                return BOOL(0);
            }
        }
        return BOOL(1);
    }
    ctx.found = Some(candidate);
    BOOL(0)
}

pub fn find_other_mybrowser_window(self_hwnd: isize, drop_pt: Option<(i32, i32)>) -> Option<isize> {
    let mut ctx = EnumSearchCtx {
        self_hwnd,
        drop_pt,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_mybrowser_windows),
            LPARAM(&mut ctx as *mut _ as isize),
        );
    }
    ctx.found
}

fn profile_prop_name(profile_id: &str) -> Vec<u16> {
    format!("MyBrowserProfile_{profile_id}")
        .encode_utf16()
        .chain(Some(0))
        .collect()
}

pub fn mark_profile_window(hwnd: isize, profile_id: &str) {
    let prop_w = profile_prop_name(profile_id);
    unsafe {
        let _ = SetPropW(
            HWND(hwnd as *mut _),
            PCWSTR(prop_w.as_ptr()),
            Some(HANDLE(1 as *mut _)),
        );
    }
}

struct ProfileSearchCtx {
    prop_w: Vec<u16>,
    found: Option<isize>,
}

unsafe extern "system" fn enum_profile_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut ProfileSearchCtx) };
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }
    let prop = unsafe { GetPropW(hwnd, PCWSTR(ctx.prop_w.as_ptr())) };
    if !prop.0.is_null() {
        ctx.found = Some(hwnd.0 as isize);
        return BOOL(0);
    }
    BOOL(1)
}

pub fn find_profile_window(profile_id: &str) -> Option<isize> {
    let mut ctx = ProfileSearchCtx {
        prop_w: profile_prop_name(profile_id),
        found: None,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_profile_windows),
            LPARAM(&mut ctx as *mut _ as isize),
        );
    }
    ctx.found
}

pub struct InstanceLock(HANDLE);

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Acquires an atomic per-profile Win32 kernel mutex (`Local\MyBrowser_Profile_<id>`).
/// Returns `None` immediately if another process for this profile is already starting or running.
pub fn acquire_profile_instance_lock(profile_id: &str) -> Option<InstanceLock> {
    let name: Vec<u16> = format!("Local\\MyBrowser_Profile_{profile_id}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(InstanceLock(handle))
    }
}

pub fn focus_existing_window(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        } else {
            let _ = ShowWindow(h, SW_SHOW);
        }
        let _ = SetForegroundWindow(h);
    }
}

pub fn send_merge_tab(self_hwnd: isize, target_hwnd: isize, url: &str, private: bool) -> bool {
    let Ok(json) = serde_json::to_vec(&MergeTabPayload {
        url: url.to_string(),
        private,
    }) else {
        return false;
    };
    let cds = CopyDataStruct {
        dw_data: MYBROWSER_COPYDATA_MAGIC,
        cb_data: json.len() as u32,
        lp_data: json.as_ptr() as *mut core::ffi::c_void,
    };
    let target = HWND(target_hwnd as *mut _);
    let res = unsafe {
        SendMessageW(
            target,
            WM_COPYDATA,
            Some(WPARAM(self_hwnd as usize)),
            Some(LPARAM(&cds as *const _ as isize)),
        )
    };
    if res.0 == 1 {
        unsafe {
            let _ = SetForegroundWindow(target);
        }
        true
    } else {
        false
    }
}

pub fn get_webview2_version() -> Option<String> {
    let mut raw = PWSTR::null();
    let hr = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut raw) };
    if hr.is_err() || raw.is_null() {
        return None;
    }
    let full = take_pwstr(raw);
    let ver = full.split_whitespace().next().unwrap_or("").trim();
    if ver.is_empty() {
        None
    } else {
        Some(ver.to_string())
    }
}

pub fn get_profile7(webview: &WebView) -> Option<ICoreWebView2Profile7> {
    let core = unsafe { webview.controller().CoreWebView2().ok()? };
    let core13 = core.cast::<ICoreWebView2_13>().ok()?;
    let profile = unsafe { core13.Profile().ok()? };
    profile.cast::<ICoreWebView2Profile7>().ok()
}

pub fn pick_extension_folder(owner_hwnd: isize) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
        let title: Vec<u16> = "Pilih folder ekstensi Chrome/Edge (berisi manifest.json)\0"
            .encode_utf16()
            .collect();
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        if dialog.Show(Some(HWND(owner_hwnd as *mut _))).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let raw_pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = raw_pwstr.to_string().ok();
        CoTaskMemFree(Some(raw_pwstr.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

fn is_builtin_edge_extension(id: &str, name: &str) -> bool {
    let id_l = id.trim().to_ascii_lowercase();
    let name_l = name.trim().to_ascii_lowercase();
    matches!(
        id_l.as_str(),
        "mhjfbmdgcfjbbpaeojofohoefgiehjai"
            | "nkeimhogjdpnpccoofpliimaahmaaome"
            | "ahfgeienlihckogmohjhadlkjgocpleb"
    ) || matches!(
        name_l.as_str(),
        "microsoft clipboard extension"
            | "microsoft edge pdf viewer"
            | "edge pdf viewer"
            | "chromium pdf viewer"
    )
}

pub fn list_extensions(profile: &ICoreWebView2Profile7, proxy: EventLoopProxy<AppEvent>) {
    let handler =
        ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list_opt| {
            let mut items = Vec::new();
            if hr.is_ok() {
                if let Some(list) = list_opt {
                    let mut count = 0u32;
                    if unsafe { list.Count(&mut count) }.is_ok() {
                        for idx in 0..count {
                            if let Ok(ext) = unsafe { list.GetValueAtIndex(idx) } {
                                let mut id_raw = PWSTR::null();
                                let mut name_raw = PWSTR::null();
                                let mut enabled = false.into();
                                let id = if unsafe { ext.Id(&mut id_raw) }.is_ok() {
                                    take_pwstr(id_raw)
                                } else {
                                    String::new()
                                };
                                let name = if unsafe { ext.Name(&mut name_raw) }.is_ok() {
                                    take_pwstr(name_raw)
                                } else {
                                    id.clone()
                                };
                                unsafe {
                                    let _ = ext.IsEnabled(&mut enabled);
                                }
                                if !id.is_empty() && !is_builtin_edge_extension(&id, &name) {
                                    items.push(ExtensionInfo {
                                        id,
                                        name,
                                        enabled: enabled.as_bool(),
                                        version: String::new(),
                                        description: String::new(),
                                        icon: None,
                                        store_id: None,
                                        folder: None,
                                        manifest_version: None,
                                        popup_page: None,
                                        options_page: None,
                                        has_site_access: false,
                                        pinned: false,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            let _ = proxy.send_event(AppEvent::ExtensionsListed(items));
            Ok(())
        }));
    unsafe {
        let _ = profile.GetBrowserExtensions(&handler);
    }
}

pub fn add_extension_folder(
    profile: &ICoreWebView2Profile7,
    folder: &Path,
    store_id: Option<String>,
    proxy: EventLoopProxy<AppEvent>,
) {
    if !folder.join("manifest.json").is_file() {
        let _ = proxy.send_event(AppEvent::ExtensionActionResult {
            ok: false,
            message: "Folder tidak berisi file manifest.json.".into(),
        });
        return;
    }
    let folder_str = folder.to_string_lossy().into_owned();
    let wide: Vec<u16> = folder_str
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let handler =
        ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext_opt| {
            if hr.is_ok() {
                let (id, name) = if let Some(ext) = ext_opt {
                    let mut id_raw = PWSTR::null();
                    let mut name_raw = PWSTR::null();
                    let id = if unsafe { ext.Id(&mut id_raw) }.is_ok() {
                        take_pwstr(id_raw)
                    } else {
                        String::new()
                    };
                    let name = if unsafe { ext.Name(&mut name_raw) }.is_ok() {
                        take_pwstr(name_raw)
                    } else {
                        id.clone()
                    };
                    (id, name)
                } else {
                    (String::new(), "Ekstensi".into())
                };
                if !id.is_empty() {
                    let _ = proxy.send_event(AppEvent::ExtensionInstalled {
                        id,
                        name,
                        folder: folder_str,
                        store_id,
                    });
                } else {
                    let _ = proxy.send_event(AppEvent::ExtensionActionResult {
                        ok: true,
                        message: format!("Berhasil memasang \"{name}\"."),
                    });
                }
            } else {
                let code = hr.err().map(|e| e.code().0 as u32).unwrap_or(0);
                let _ = proxy.send_event(AppEvent::ExtensionActionResult {
                    ok: false,
                    message: format!(
                        "WebView2 menolak ekstensi (kode 0x{code:08X}). Pastikan ekstensi kompatibel MV3/unpacked."
                    ),
                });
            }
            Ok(())
        }));
    unsafe {
        let _ = profile.AddBrowserExtension(PCWSTR(wide.as_ptr()), &handler);
    }
}

pub fn replace_extension_folder(
    profile: &ICoreWebView2Profile7,
    old_id: String,
    new_folder: PathBuf,
    store_id: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    let profile_clone = profile.clone();
    let handler =
        ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list_opt| {
            let mut found = None;
            if hr.is_ok() {
                if let Some(list) = list_opt {
                    let mut count = 0u32;
                    if unsafe { list.Count(&mut count) }.is_ok() {
                        for idx in 0..count {
                            if let Ok(ext) = unsafe { list.GetValueAtIndex(idx) } {
                                let mut raw = PWSTR::null();
                                if unsafe { ext.Id(&mut raw) }.is_ok() && take_pwstr(raw) == old_id {
                                    found = Some(ext);
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            if let Some(ext) = found {
                let p_after = proxy.clone();
                let prof_after = profile_clone.clone();
                let folder_after = new_folder.clone();
                let sid_after = store_id.clone();
                let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |_res| {
                    add_extension_folder(&prof_after, &folder_after, Some(sid_after), p_after);
                    Ok(())
                }));
                unsafe {
                    let _ = ext.Remove(&done);
                }
            } else {
                add_extension_folder(&profile_clone, &new_folder, Some(store_id), proxy);
            }
            Ok(())
        }));
    unsafe {
        let _ = profile.GetBrowserExtensions(&handler);
    }
}

pub fn set_extension_enabled(
    profile: &ICoreWebView2Profile7,
    target_id: String,
    enabled: bool,
    proxy: EventLoopProxy<AppEvent>,
) {
    let handler =
        ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list_opt| {
            if hr.is_err() {
                return Ok(());
            }
            let Some(list) = list_opt else {
                return Ok(());
            };
            let mut count = 0u32;
            if unsafe { list.Count(&mut count) }.is_err() {
                return Ok(());
            }
            for idx in 0..count {
                if let Ok(ext) = unsafe { list.GetValueAtIndex(idx) } {
                    let mut raw = PWSTR::null();
                    if unsafe { ext.Id(&mut raw) }.is_ok() && take_pwstr(raw) == target_id {
                        let p = proxy.clone();
                        let done = BrowserExtensionEnableCompletedHandler::create(Box::new(
                            move |res| {
                                let _ = p.send_event(AppEvent::ExtensionActionResult {
                                    ok: res.is_ok(),
                                    message: if res.is_ok() {
                                        if enabled {
                                            "Ekstensi diaktifkan.".into()
                                        } else {
                                            "Ekstensi dinonaktifkan.".into()
                                        }
                                    } else {
                                        "Gagal mengubah status ekstensi.".into()
                                    },
                                });
                                Ok(())
                            },
                        ));
                        unsafe {
                            let _ = ext.Enable(enabled, &done);
                        }
                        break;
                    }
                }
            }
            Ok(())
        }));
    unsafe {
        let _ = profile.GetBrowserExtensions(&handler);
    }
}

pub fn remove_extension(
    profile: &ICoreWebView2Profile7,
    target_id: String,
    proxy: EventLoopProxy<AppEvent>,
) {
    let handler =
        ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list_opt| {
            if hr.is_err() {
                return Ok(());
            }
            let Some(list) = list_opt else {
                return Ok(());
            };
            let mut count = 0u32;
            if unsafe { list.Count(&mut count) }.is_err() {
                return Ok(());
            }
            for idx in 0..count {
                if let Ok(ext) = unsafe { list.GetValueAtIndex(idx) } {
                    let mut raw = PWSTR::null();
                    if unsafe { ext.Id(&mut raw) }.is_ok() && take_pwstr(raw) == target_id {
                        let p = proxy.clone();
                        let removed_id = target_id.clone();
                        let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(
                            move |res| {
                                if res.is_ok() {
                                    let _ = p.send_event(AppEvent::ExtensionRemoved {
                                        id: removed_id,
                                    });
                                } else {
                                    let _ = p.send_event(AppEvent::ExtensionActionResult {
                                        ok: false,
                                        message: "Gagal menghapus ekstensi.".into(),
                                    });
                                }
                                Ok(())
                            },
                        ));
                        unsafe {
                            let _ = ext.Remove(&done);
                        }
                        break;
                    }
                }
            }
            Ok(())
        }));
    unsafe {
        let _ = profile.GetBrowserExtensions(&handler);
    }
}

fn apply_default_settings(settings: &ICoreWebView2Settings, is_internal: bool) {
    unsafe {
        let _ = settings.SetAreDevToolsEnabled(true);
        let _ = settings.SetIsStatusBarEnabled(!is_internal);
        let _ = settings.SetIsZoomControlEnabled(true);
        let _ = settings.SetAreDefaultContextMenusEnabled(true);
    }
}

fn should_skip_interception(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with(&format!("http://{INTERNAL_HOST}"))
        || lower.starts_with(&format!("https://{INTERNAL_HOST}"))
        || lower.starts_with(&format!("http://{UI_HOST}"))
        || lower.starts_with(&format!("https://{UI_HOST}"))
        || lower.starts_with("about:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("devtools:")
        || lower.starts_with("chrome-extension:")
    {
        return true;
    }
    // Fast-path allow non-ad YouTube video/audio chunks and thumbnails so playback starts immediately.
    if lower.contains("googlevideo.com/videoplayback")
        && !lower.contains("adformat=")
        && !lower.contains("&oad=")
        && !lower.contains("?oad=")
        && !lower.contains("ctier=l")
    {
        return true;
    }
    lower.starts_with("https://i.ytimg.com/vi/")
        || lower.starts_with("https://i.ytimg.com/vi_webp/")
        || lower.starts_with("https://yt3.ggpht.com/")
}

fn context_to_adblock_type(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
        "document"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        "stylesheet"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
        "image"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
        "media"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        "font"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        "script"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
    {
        "xmlhttprequest"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING {
        "ping"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET {
        "websocket"
    } else {
        "other"
    }
}

fn blocked_response_meta(
    ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
) -> (i32, &'static str, &'static str) {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        (200, "OK", "Content-Type: application/javascript\r\n")
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        (200, "OK", "Content-Type: text/css\r\n")
    } else {
        (204, "No Content", "")
    }
}

fn build_cosmetic_script(css: &str) -> String {
    let encoded = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        "(() => {{ \
            const id = '__mybrowser_cosmetic'; \
            if (document.getElementById(id)) return; \
            const s = document.createElement('style'); \
            s.id = id; \
            s.textContent = {encoded}; \
            (document.head || document.documentElement).appendChild(s); \
        }})();"
    )
}

fn map_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<ShortcutAction> {
    // Keys without modifiers.
    match vk {
        0x74 => return Some(ShortcutAction::Reload),            // F5
        0x7A => return Some(ShortcutAction::ToggleFullscreen),  // F11
        0x7B => return Some(ShortcutAction::ToggleDevTools),    // F12
        0x1B => return Some(ShortcutAction::Escape),            // Escape
        _ => {}
    }

    if alt && !ctrl && !shift {
        return match vk {
            0x25 => Some(ShortcutAction::Back),       // Alt+Left
            0x27 => Some(ShortcutAction::Forward),    // Alt+Right
            0x52 => Some(ShortcutAction::ReaderMode), // Alt+R
            0x54 => Some(ShortcutAction::Translate),  // Alt+T
            _ => None,
        };
    }

    if ctrl && !alt {
        if shift {
            return match vk {
                0x41 => Some(ShortcutAction::TabSearch),          // Ctrl+Shift+A
                0x54 => Some(ShortcutAction::ReopenClosedTab),    // Ctrl+Shift+T
                0x4E => Some(ShortcutAction::NewPrivateTab),      // Ctrl+Shift+N
                0x42 => Some(ShortcutAction::ToggleBookmarksBar), // Ctrl+Shift+B
                0x53 => Some(ShortcutAction::Screenshot),         // Ctrl+Shift+S
                0x09 => Some(ShortcutAction::PrevTab),            // Ctrl+Shift+Tab
                0x49 => Some(ShortcutAction::ToggleDevTools),     // Ctrl+Shift+I
                _ => None,
            };
        }
        return match vk {
            0x54 => Some(ShortcutAction::NewTab),         // T
            0x57 => Some(ShortcutAction::CloseTab),       // W
            0x4C => Some(ShortcutAction::FocusOmnibox),   // L
            0x4B => Some(ShortcutAction::CommandPalette), // K
            0x50 => Some(ShortcutAction::Print),          // P
            0x52 => Some(ShortcutAction::Reload),         // R
            0x44 => Some(ShortcutAction::ToggleBookmark), // D
            0x46 => Some(ShortcutAction::Find),           // F
            0x48 => Some(ShortcutAction::OpenHistory),    // H
            0x4A => Some(ShortcutAction::OpenDownloads),  // J
            0x09 => Some(ShortcutAction::NextTab),        // Tab
            0xBB | 0x6B => Some(ShortcutAction::ZoomIn),  // +
            0xBD | 0x6D => Some(ShortcutAction::ZoomOut), // -
            0x30 | 0x60 => Some(ShortcutAction::ZoomReset), // 0
            0x31..=0x39 => Some(ShortcutAction::SwitchTabIndex((vk - 0x31) as usize)),
            _ => None,
        };
    }

    None
}

fn read_istream_capped(stream: &windows::Win32::System::Com::IStream, max_bytes: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if out.len() >= max_bytes {
            return None;
        }
        let mut read = 0u32;
        let hr = unsafe {
            stream.Read(
                chunk.as_mut_ptr() as *mut core::ffi::c_void,
                chunk.len() as u32,
                Some(&mut read),
            )
        };
        if hr.is_err() || read == 0 {
            break;
        }
        let end = (read as usize).min(chunk.len());
        if out.len() + end > max_bytes {
            return None;
        }
        out.extend_from_slice(&chunk[..end]);
    }
    if out.is_empty() { None } else { Some(out) }
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64_encode;

    #[test]
    fn encodes_base64_rfc4648() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn validates_google_avatar_urls() {
        assert!(super::is_safe_google_avatar_url("https://lh3.googleusercontent.com/a/abc=s96-c"));
        assert!(!super::is_safe_google_avatar_url("http://lh3.googleusercontent.com/a/abc"));
        assert!(!super::is_safe_google_avatar_url("https://evil.example/googleusercontent.com/a.png"));
    }
}
