use wry::http::{Response, header::CONTENT_TYPE};

const UI_CSP: &str =
    "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'none'; frame-ancestors 'none'; base-uri 'none'";

const PAGE_CSP: &str =
    "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'none'; frame-ancestors 'none'; base-uri 'none'";

pub fn handle_ui_request(uri: &str) -> Response<std::borrow::Cow<'static, [u8]>> {
    let path = extract_safe_path(uri);
    match path.as_deref() {
        Some("chrome") | Some("chrome.html") | Some("") => response(
            200,
            "text/html; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/chrome.html"),
        ),
        Some("chrome.css") => response(
            200,
            "text/css; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/chrome.css"),
        ),
        Some("chrome.js") => response(
            200,
            "application/javascript; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/chrome.js"),
        ),
        Some("popover") | Some("popover.html") => response(
            200,
            "text/html; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/popover.html"),
        ),
        Some("popover.css") => response(
            200,
            "text/css; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/popover.css"),
        ),
        Some("popover.js") => response(
            200,
            "application/javascript; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/popover.js"),
        ),
        Some("sidebar") | Some("sidebar.html") => response(
            200,
            "text/html; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/sidebar.html"),
        ),
        Some("sidebar.css") => response(
            200,
            "text/css; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/sidebar.css"),
        ),
        Some("sidebar.js") => response(
            200,
            "application/javascript; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/sidebar.js"),
        ),
        Some("tokens.css") => response(
            200,
            "text/css; charset=utf-8",
            UI_CSP,
            include_bytes!("../assets/ui/tokens.css"),
        ),
        Some("logo.png") => response(
            200,
            "image/png",
            UI_CSP,
            include_bytes!("../assets/ui/logo.png"),
        ),
        _ => response(
            404,
            "text/plain; charset=utf-8",
            UI_CSP,
            b"Not Found",
        ),
    }
}

pub fn handle_internal_request(uri: &str) -> Response<std::borrow::Cow<'static, [u8]>> {
    let path = extract_safe_path(uri);
    match path.as_deref() {
        Some("") | Some("newtab") | Some("newtab.html") => response(
            200,
            "text/html; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/newtab.html"),
        ),
        Some("bookmarks") | Some("bookmarks.html") => response(
            200,
            "text/html; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/bookmarks.html"),
        ),
        Some("history") | Some("history.html") => response(
            200,
            "text/html; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/history.html"),
        ),
        Some("downloads") | Some("downloads.html") => response(
            200,
            "text/html; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/downloads.html"),
        ),
        Some("extensions") | Some("extensions.html") => response(
            200,
            "text/html; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/extensions.html"),
        ),
        Some("settings") | Some("settings.html") => response(
            200,
            "text/html; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/settings.html"),
        ),
        Some("tokens.css") => response(
            200,
            "text/css; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/tokens.css"),
        ),
        Some("pages.css") => response(
            200,
            "text/css; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/pages.css"),
        ),
        Some("pages.js") => response(
            200,
            "application/javascript; charset=utf-8",
            PAGE_CSP,
            include_bytes!("../assets/ui/pages/pages.js"),
        ),
        Some("logo.png") => response(
            200,
            "image/png",
            PAGE_CSP,
            include_bytes!("../assets/ui/logo.png"),
        ),
        Some("wallpaper.jpg") => response(
            200,
            "image/jpeg",
            PAGE_CSP,
            include_bytes!("../assets/ui/wallpaper.jpg"),
        ),
        _ => response(
            404,
            "text/plain; charset=utf-8",
            PAGE_CSP,
            b"Not Found",
        ),
    }
}

pub fn extract_safe_path(uri: &str) -> Option<String> {
    let raw_lower = uri.to_ascii_lowercase();
    if raw_lower.contains("..")
        || raw_lower.contains('\\')
        || raw_lower.contains("%2e")
        || raw_lower.contains("%5c")
        || raw_lower.contains("%2f")
        || uri.contains('\0')
    {
        return None;
    }
    let parsed = url::Url::parse(uri).ok()?;
    Some(parsed.path().trim_matches('/').to_ascii_lowercase())
}

fn response(
    status: u16,
    mime: &'static str,
    csp: &'static str,
    body: &'static [u8],
) -> Response<std::borrow::Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, mime)
        .header("Content-Security-Policy", csp)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .body(std::borrow::Cow::Borrowed(body))
        .expect("static protocol response must be valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_encoded_paths() {
        assert_eq!(extract_safe_path("http://mybrowser.localhost/../secret"), None);
        assert_eq!(
            extract_safe_path("http://mybrowser.localhost/%2e%2e/secret"),
            None
        );
        assert_eq!(
            extract_safe_path("http://mybrowser.localhost/foo%5cbar"),
            None
        );
        assert_eq!(
            extract_safe_path("http://mybrowser.localhost/settings").as_deref(),
            Some("settings")
        );
        assert_eq!(
            extract_safe_path("http://mybrowser-ui.localhost/chrome.js").as_deref(),
            Some("chrome.js")
        );
    }

    #[test]
    fn unknown_path_returns_404() {
        let resp = handle_internal_request("http://mybrowser.localhost/does-not-exist");
        assert_eq!(resp.status().as_u16(), 404);
    }
}
