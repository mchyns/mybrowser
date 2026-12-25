use crate::events::{AppEvent, ExtensionInfo, INTERNAL_HOST, ShortcutAction, ThemeMode, UI_HOST};
use crate::omnibox::extract_host;
use crate::shields::{NetworkDecision, ShieldsEngine, maybe_upgrade_https, strip_tracking_params};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
    COREWEBVIEW2_PROCESS_KIND_RENDERER,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST, GetAvailableCoreWebView2BrowserVersionString,
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2_19,
    ICoreWebView2_20, ICoreWebView2Controller, ICoreWebView2Environment13, ICoreWebView2FrameInfo2,
    ICoreWebView2Profile7, ICoreWebView2Settings,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    DocumentTitleChangedEventHandler, FaviconChangedEventHandler, GetFaviconCompletedHandler,
    GetProcessExtendedInfosCompletedHandler, HistoryChangedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
    SourceChangedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{CloseHandle, HWND, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetFocus};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SHCreateMemStream, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, HWND_TOP, IsChild, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow,
};
use windows::core::{Interface, PCWSTR, PWSTR};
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

pub fn attach_tab_hooks(
    webview: &WebView,
    tab_id_cell: Arc<AtomicU64>,
    proxy: EventLoopProxy<AppEvent>,
    shields: SharedShields,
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

    // FaviconChanged (reads PNG straight from WebView2 cache; zero extra network requests).
    if !is_internal {
        if let Ok(core15) = core.cast::<ICoreWebView2_15>() {
            let proxy_fav = proxy.clone();
            let id_fav = tab_id_cell;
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
    }

    attach_shortcut_hook(&controller, proxy)?;
    Ok(())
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
    if let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) {
        if let Ok(core13) = core.cast::<ICoreWebView2_13>() {
            if let Ok(profile) = (unsafe { core13.Profile() }) {
                unsafe {
                    let _ = profile.SetPreferredColorScheme(scheme);
                }
            }
        }
    }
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
                                if !id.is_empty() {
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
            0x25 => Some(ShortcutAction::Back),    // Alt+Left
            0x27 => Some(ShortcutAction::Forward), // Alt+Right
            _ => None,
        };
    }

    if ctrl && !alt {
        if shift {
            return match vk {
                0x54 => Some(ShortcutAction::ReopenClosedTab),    // Ctrl+Shift+T
                0x4E => Some(ShortcutAction::NewPrivateTab),      // Ctrl+Shift+N
                0x42 => Some(ShortcutAction::ToggleBookmarksBar), // Ctrl+Shift+B
                0x09 => Some(ShortcutAction::PrevTab),            // Ctrl+Shift+Tab
                0x49 => Some(ShortcutAction::ToggleDevTools),     // Ctrl+Shift+I
                _ => None,
            };
        }
        return match vk {
            0x54 => Some(ShortcutAction::NewTab),         // T
            0x57 => Some(ShortcutAction::CloseTab),       // W
            0x4C => Some(ShortcutAction::FocusOmnibox),   // L
            0x52 => Some(ShortcutAction::Reload),         // R
            0x44 => Some(ShortcutAction::ToggleBookmark), // D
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
}
