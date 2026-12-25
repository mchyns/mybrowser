use crate::downloads::{resolve_destination, suggest_filename_from_url};
use crate::events::{AppEvent, INTERNAL_SCHEME, InternalPage, TabSummary};
use crate::omnibox::{display_url, extract_host, parse_internal_url};
use crate::protocols::handle_internal_request;
use crate::webview_win::{SharedShields, attach_tab_hooks, set_memory_usage_low};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const MAX_CLOSED_TABS: usize = 25;
const MAX_RECENT_BLOCKED: usize = 20;

#[derive(Debug, Clone)]
pub struct ClosedTabEntry {
    pub url: String,
    pub is_private: bool,
}

pub struct Tab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub favicon: Option<String>,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_private: bool,
    pub is_internal: bool,
    pub blocked_count: u64,
    pub recent_blocked: VecDeque<String>,
    pub zoom_factor: f64,
    pub webview: WebView,
}

impl Tab {
    pub fn summary(&self, shields_enabled: bool) -> TabSummary {
        TabSummary {
            id: self.id,
            title: if self.title.trim().is_empty() {
                if self.is_internal {
                    parse_internal_url(&self.url)
                        .map(|p| p.title().to_string())
                        .unwrap_or_else(|| "Tab Baru".into())
                } else {
                    display_url(&self.url)
                }
            } else {
                self.title.clone()
            },
            display_url: display_url(&self.url),
            favicon: self.favicon.clone(),
            loading: self.loading,
            is_private: self.is_private,
            is_internal: self.is_internal,
            shields_enabled,
            blocked_count: self.blocked_count,
        }
    }

    pub fn record_blocked(&mut self, url: String) {
        self.blocked_count = self.blocked_count.saturating_add(1);
        self.recent_blocked.push_front(url);
        if self.recent_blocked.len() > MAX_RECENT_BLOCKED {
            self.recent_blocked.pop_back();
        }
    }

    pub fn reset_blocked(&mut self) {
        self.blocked_count = 0;
        self.recent_blocked.clear();
    }
}

pub struct TabCreateParams<'a> {
    pub window: &'a Window,
    pub bounds: Rect,
    pub url: String,
    pub is_private: bool,
    pub web_context: &'a mut WebContext,
    pub proxy: EventLoopProxy<AppEvent>,
    pub shields: SharedShields,
    pub downloads_dir: PathBuf,
    pub next_download_id: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

pub struct TabManager {
    tabs: Vec<Tab>,
    active_id: Option<u64>,
    next_id: u64,
    closed_tabs: Vec<ClosedTabEntry>,
    spare_newtab: Option<(WebView, Arc<AtomicU64>)>,
}

impl TabManager {
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active_id: None,
            next_id: 1,
            closed_tabs: Vec::new(),
            spare_newtab: None,
        }
    }

    pub fn has_spare_newtab(&self) -> bool {
        self.spare_newtab.is_some()
    }

    pub fn warm_spare_newtab(
        &mut self,
        window: &Window,
        bounds: Rect,
        web_context: &mut WebContext,
        proxy: EventLoopProxy<AppEvent>,
        shields: SharedShields,
        downloads_dir: PathBuf,
        next_download_id: Arc<AtomicU64>,
    ) {
        if self.spare_newtab.is_some() {
            return;
        }
        let slot_id = Arc::new(AtomicU64::new(0));
        if let Ok(wv) = build_tab_webview(
            slot_id.clone(),
            window,
            bounds,
            true,
            false,
            false,
            web_context,
            proxy,
            shields,
            downloads_dir,
            next_download_id,
        ) {
            let _ = wv.set_visible(false);
            set_memory_usage_low(&wv, true);
            crate::webview_win::navigate_webview(&wv, &InternalPage::NewTab.webview_url());
            self.spare_newtab = Some((wv, slot_id));
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_id(&self) -> Option<u64> {
        self.active_id
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active_id?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let id = self.active_id?;
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn can_reopen_closed(&self) -> bool {
        !self.closed_tabs.is_empty()
    }

    pub fn pop_closed_tab(&mut self) -> Option<ClosedTabEntry> {
        self.closed_tabs.pop()
    }

    pub fn create_tab(&mut self, params: TabCreateParams<'_>) -> Result<(u64, bool), String> {
        let id = self.next_id;
        self.next_id += 1;

        let is_internal = parse_internal_url(&params.url).is_some();
        let is_newtab = !params.is_private && parse_internal_url(&params.url) == Some(InternalPage::NewTab);
        let initial_title = parse_internal_url(&params.url)
            .map(|p| p.title().to_string())
            .unwrap_or_else(|| {
                if params.is_private {
                    "Tab Privat".to_string()
                } else {
                    "Tab Baru".to_string()
                }
            });

        let (webview, used_spare) = if is_newtab {
            if let Some((spare_wv, slot_id)) = self.spare_newtab.take() {
                slot_id.store(id, Ordering::Release);
                let _ = spare_wv.set_bounds(params.bounds);
                set_memory_usage_low(&spare_wv, false);
                let _ = spare_wv.set_visible(true);
                let _ = spare_wv.focus();
                (spare_wv, true)
            } else {
                let slot_id = Arc::new(AtomicU64::new(id));
                let wv = build_tab_webview(
                    slot_id,
                    params.window,
                    params.bounds,
                    true,
                    false,
                    true,
                    params.web_context,
                    params.proxy,
                    params.shields,
                    params.downloads_dir,
                    params.next_download_id,
                )?;
                crate::webview_win::navigate_webview(&wv, &params.url);
                (wv, false)
            }
        } else {
            let slot_id = Arc::new(AtomicU64::new(id));
            let wv = build_tab_webview(
                slot_id,
                params.window,
                params.bounds,
                is_internal,
                params.is_private,
                true,
                params.web_context,
                params.proxy,
                params.shields.clone(),
                params.downloads_dir,
                params.next_download_id,
            )?;
            // Pre-register Brave/uBO document-start scriptlets BEFORE first navigation.
            if !is_internal {
                crate::webview_win::prepare_document_script(&wv, &params.url, &params.shields);
            }
            // Navigate after COM hooks are attached so first-load trackers are blocked.
            crate::webview_win::navigate_webview(&wv, &params.url);
            (wv, false)
        };

        let tab = Tab {
            id,
            title: initial_title,
            url: params.url,
            favicon: None,
            loading: !is_internal,
            can_go_back: false,
            can_go_forward: false,
            is_private: params.is_private,
            is_internal,
            blocked_count: 0,
            recent_blocked: VecDeque::new(),
            zoom_factor: 1.0,
            webview,
        };

        self.tabs.push(tab);
        self.switch_to(id);
        Ok((id, used_spare))
    }

    pub fn navigate_tab(
        &mut self,
        id: u64,
        target_url: String,
        window: &Window,
        bounds: Rect,
        web_context: &mut WebContext,
        proxy: EventLoopProxy<AppEvent>,
        shields: SharedShields,
        downloads_dir: PathBuf,
        next_download_id: std::sync::Arc<std::sync::atomic::AtomicU64>,
    ) -> Result<(), String> {
        let target_is_internal = parse_internal_url(&target_url).is_some();
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return Ok(());
        };
        let current_is_internal = self.tabs[pos].is_internal;
        let is_private = self.tabs[pos].is_private;
        let zoom_factor = self.tabs[pos].zoom_factor;

        // Swap WebView cleanly whenever crossing Internal <-> External origin boundary.
        // External web pages therefore never inherit privileged internal IPC handlers.
        if current_is_internal != target_is_internal {
            let new_wv = build_tab_webview(
                Arc::new(AtomicU64::new(id)),
                window,
                bounds,
                target_is_internal,
                is_private,
                self.active_id == Some(id),
                web_context,
                proxy,
                shields.clone(),
                downloads_dir,
                next_download_id,
            )?;
            if self.active_id != Some(id) {
                let _ = new_wv.set_visible(false);
                set_memory_usage_low(&new_wv, true);
            }
            crate::webview_win::set_zoom_factor(&new_wv, zoom_factor);
            if !target_is_internal {
                crate::webview_win::prepare_document_script(&new_wv, &target_url, &shields);
            }
            crate::webview_win::navigate_webview(&new_wv, &target_url);

            let tab = &mut self.tabs[pos];
            tab.webview = new_wv;
            tab.is_internal = target_is_internal;
            tab.url = target_url.clone();
            tab.favicon = None;
            tab.loading = !target_is_internal;
            tab.can_go_back = false;
            tab.can_go_forward = false;
            tab.reset_blocked();
            if let Some(page) = parse_internal_url(&target_url) {
                tab.title = page.title().to_string();
            }
            return Ok(());
        }

        let tab = &mut self.tabs[pos];
        let prev_host = extract_host(&tab.url);
        let next_host = extract_host(&target_url);
        if prev_host != next_host {
            tab.favicon = None;
        }
        tab.url = target_url.clone();
        tab.loading = !target_is_internal;
        if let Some(page) = parse_internal_url(&target_url) {
            tab.title = page.title().to_string();
        }
        tab.reset_blocked();
        crate::webview_win::navigate_webview(&tab.webview, &target_url);
        Ok(())
    }

    pub fn switch_to(&mut self, id: u64) {
        if !self.tabs.iter().any(|t| t.id == id) {
            return;
        }
        self.active_id = Some(id);
        for tab in &self.tabs {
            let is_active = tab.id == id;
            let _ = tab.webview.set_visible(is_active);
            set_memory_usage_low(&tab.webview, !is_active);
        }
    }

    pub fn close_tab(&mut self, id: u64) -> Option<u64> {
        let pos = self.tabs.iter().position(|t| t.id == id)?;
        let removed = self.tabs.remove(pos);
        if !removed.is_private && parse_internal_url(&removed.url) != Some(InternalPage::NewTab) {
            self.closed_tabs.push(ClosedTabEntry {
                url: removed.url,
                is_private: false,
            });
            if self.closed_tabs.len() > MAX_CLOSED_TABS {
                self.closed_tabs.remove(0);
            }
        }

        if self.tabs.is_empty() {
            self.active_id = None;
            return None;
        }
        if self.active_id == Some(id) {
            let next_idx = pos.min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].id;
            self.switch_to(next_id);
            return Some(next_id);
        }
        self.active_id
    }

    pub fn switch_relative(&mut self, delta: isize) {
        if self.tabs.len() < 2 {
            return;
        }
        let cur = self
            .active_id
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
            .unwrap_or(0) as isize;
        let len = self.tabs.len() as isize;
        let next = ((cur + delta) % len + len) % len;
        let target_id = self.tabs[next as usize].id;
        self.switch_to(target_id);
    }

    pub fn switch_to_index(&mut self, index: usize) {
        if self.tabs.is_empty() {
            return;
        }
        let target = if index == 8 {
            self.tabs.last()
        } else {
            self.tabs.get(index)
        };
        if let Some(tab) = target {
            let id = tab.id;
            self.switch_to(id);
        }
    }

    pub fn resize_all(&self, bounds: Rect) {
        for tab in &self.tabs {
            let _ = tab.webview.set_bounds(bounds);
        }
    }

    pub fn active_host(&self) -> Option<String> {
        self.active_tab().and_then(|t| extract_host(&t.url))
    }

    pub fn create_background_tab(&mut self, params: TabCreateParams<'_>) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;

        let is_internal = parse_internal_url(&params.url).is_some();
        let initial_title = parse_internal_url(&params.url)
            .map(|p| p.title().to_string())
            .unwrap_or_else(|| display_url(&params.url));

        let slot_id = Arc::new(AtomicU64::new(id));
        let wv = build_tab_webview(
            slot_id,
            params.window,
            params.bounds,
            is_internal,
            params.is_private,
            false,
            params.web_context,
            params.proxy,
            params.shields.clone(),
            params.downloads_dir,
            params.next_download_id,
        )?;
        let _ = wv.set_visible(false);
        set_memory_usage_low(&wv, true);
        if !is_internal {
            crate::webview_win::prepare_document_script(&wv, &params.url, &params.shields);
        }
        crate::webview_win::navigate_webview(&wv, &params.url);

        self.tabs.push(Tab {
            id,
            title: initial_title,
            url: params.url,
            favicon: None,
            loading: !is_internal,
            can_go_back: false,
            can_go_forward: false,
            is_private: params.is_private,
            is_internal,
            blocked_count: 0,
            recent_blocked: VecDeque::new(),
            zoom_factor: 1.0,
            webview: wv,
        });
        Ok(id)
    }
}

pub fn content_bounds(width: f64, height: f64, chrome_height: f64, sidebar_width: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(0.0, chrome_height).into(),
        size: LogicalSize::new(
            (width - sidebar_width).max(1.0),
            (height - chrome_height).max(1.0),
        )
        .into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tab_webview(
    tab_id_cell: Arc<AtomicU64>,
    window: &Window,
    bounds: Rect,
    is_internal: bool,
    is_private: bool,
    focused: bool,
    web_context: &mut WebContext,
    proxy: EventLoopProxy<AppEvent>,
    shields: SharedShields,
    downloads_dir: PathBuf,
    next_download_id: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Result<WebView, String> {
    let mut builder = if is_internal {
        let id_ipc = tab_id_cell.clone();
        let id_nav = tab_id_cell.clone();
        WebViewBuilder::new_with_web_context(web_context)
            .with_browser_extensions_enabled(true)
            .with_profile_name("internalpages")
            .with_custom_protocol(INTERNAL_SCHEME.into(), move |_wv_id, req| {
                handle_internal_request(&req.uri().to_string())
            })
            .with_ipc_handler({
                let proxy_ipc = proxy.clone();
                move |req| {
                    // Defense-in-depth: authorize IPC only from internal origin.
                    let origin = req.uri().to_string();
                    let tab_id = id_ipc.load(Ordering::Acquire);
                    if tab_id != 0 && parse_internal_url(&origin).is_some() {
                        let _ = proxy_ipc.send_event(AppEvent::UiCommandFromInternal {
                            tab_id,
                            raw: req.body().clone(),
                        });
                    }
                }
            })
            .with_navigation_handler({
                let proxy_nav = proxy.clone();
                move |url| {
                    if parse_internal_url(&url).is_some() {
                        return true;
                    }
                    // Route external navigations back through TabManager so the WebView swaps cleanly.
                    let tab_id = id_nav.load(Ordering::Acquire);
                    if tab_id != 0 && (url.starts_with("http://") || url.starts_with("https://")) {
                        let _ = proxy_nav.send_event(AppEvent::UiCommandFromInternal {
                            tab_id,
                            raw: serde_json::json!({ "type": "navigate", "input": url }).to_string(),
                        });
                    }
                    false
                }
            })
    } else {
        // Untrusted web pages: NO privileged IPC handler attached at all.
        // Share the single WebView2 environment (via web_context) to avoid duplicating
        // Chromium browser/network/GPU processes, while isolating storage by profile name
        // or InPrivate mode.
        let b = if is_private {
            WebViewBuilder::new_with_web_context(web_context)
                .with_browser_extensions_enabled(true)
                .with_incognito(true)
        } else {
            WebViewBuilder::new_with_web_context(web_context)
                .with_browser_extensions_enabled(true)
                .with_profile_name("default")
        };
        let proxy_nav = proxy.clone();
        let id_nav = tab_id_cell.clone();
        b.with_navigation_handler(move |url| {
            if url.starts_with("mybrowser://") {
                let tab_id = id_nav.load(Ordering::Acquire);
                if tab_id != 0 {
                    let _ = proxy_nav.send_event(AppEvent::UiCommandFromInternal {
                        tab_id,
                        raw: serde_json::json!({ "type": "navigate", "input": url }).to_string(),
                    });
                }
                return false;
            }
            let lower = url.to_ascii_lowercase();
            !(lower.starts_with("javascript:") || lower.starts_with("vbscript:"))
        })
        .with_new_window_req_handler({
            let proxy_win = proxy.clone();
            move |url, _features| {
                let _ = proxy_win.send_event(AppEvent::OpenUrlInNewTab {
                    url,
                    private: is_private,
                });
                NewWindowResponse::Deny
            }
        })
        .with_download_started_handler({
            let proxy_dl = proxy.clone();
            let dl_dir = downloads_dir.clone();
            let id_gen = next_download_id.clone();
            move |url, path| {
                // Route Chrome Web Store CRX downloads straight into our safe local CRX installer.
                let lower = url.to_ascii_lowercase();
                if lower.contains("clients2.google.com/service/update2/crx")
                    || lower.contains("clients2.googleusercontent.com/crx/")
                {
                    if let Some(ext_id) = extract_crx_id_from_download_url(&url) {
                        let _ = proxy_dl.send_event(AppEvent::UiCommandFromChrome(
                            serde_json::json!({
                                "type": "install_extension_from_store",
                                "input": ext_id
                            })
                            .to_string(),
                        ));
                        return false;
                    }
                }

                let hinted = path.file_name().and_then(|n| n.to_str());
                let filename = suggest_filename_from_url(&url, hinted);
                let dest = resolve_destination(&dl_dir, &filename);
                let final_name = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("download")
                    .to_string();
                *path = dest.clone();
                let id = id_gen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let _ = proxy_dl.send_event(AppEvent::DownloadStarted {
                    id,
                    url,
                    path: dest,
                    filename: final_name,
                });
                true
            }
        })
        .with_download_completed_handler({
            let proxy_dl = proxy.clone();
            move |url, path, success| {
                let _ = proxy_dl.send_event(AppEvent::DownloadCompleted {
                    url,
                    path,
                    success,
                });
            }
        })
    };

    builder = builder.with_bounds(bounds).with_focused(focused);

    let webview = builder
        .build_as_child(window)
        .map_err(|e| format!("Gagal membuat tab WebView2: {e}"))?;

    if let Err(err) = attach_tab_hooks(&webview, tab_id_cell, proxy, shields, is_internal) {
        eprintln!("mybrowser: warning attaching WebView2 hooks: {err}");
    }

    Ok(webview)
}

fn extract_crx_id_from_download_url(raw_url: &str) -> Option<String> {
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
