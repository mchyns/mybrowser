use crate::events::{
    CustomSearchEngine, INTERNAL_HOST, INTERNAL_SCHEME, InternalPage, OmniboxSuggestion,
    SearchEngine, SuggestionKind, UI_HOST, UI_SCHEME,
};
use crate::storage::{Bookmark, HistoryEntry};
use url::{Url, form_urlencoded};

pub fn match_custom_search(
    raw: &str,
    custom_engines: &[CustomSearchEngine],
) -> Option<(String, String, String)> {
    let trimmed = raw.trim();
    let (kw, rest) = trimmed.split_once(char::is_whitespace)?;
    let query = rest.trim();
    if query.is_empty() {
        return None;
    }
    let kw_l = kw.to_ascii_lowercase();
    let eng = custom_engines
        .iter()
        .find(|e| e.keyword.trim().to_ascii_lowercase() == kw_l)?;
    let tmpl = eng.url_template.trim();
    let tmpl_l = tmpl.to_ascii_lowercase();
    if (!tmpl_l.starts_with("https://") && !tmpl_l.starts_with("http://"))
        || !tmpl.contains("%s")
    {
        return None;
    }
    let encoded: String = form_urlencoded::byte_serialize(query.as_bytes()).collect();
    Some((eng.name.clone(), query.to_string(), tmpl.replace("%s", &encoded)))
}

pub fn resolve_input_with_custom(
    raw: &str,
    search_engine: SearchEngine,
    custom_engines: &[CustomSearchEngine],
) -> String {
    if let Some((_, _, url)) = match_custom_search(raw, custom_engines) {
        return url;
    }
    resolve_input(raw, search_engine)
}

pub fn resolve_input(raw: &str, search_engine: SearchEngine) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return InternalPage::NewTab.webview_url();
    }

    if let Some(page) = parse_internal_scheme(trimmed) {
        return page.webview_url();
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
        return InternalPage::NewTab.webview_url();
    }

    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower == "about:blank"
        || lower.starts_with("data:")
    {
        if let Ok(parsed) = Url::parse(trimmed) {
            return parsed.into();
        }
        return trimmed.to_string();
    }

    // Internal host directly typed in omnibox.
    if lower == INTERNAL_HOST || lower.starts_with(&format!("{INTERNAL_HOST}/")) {
        let rest = trimmed
            .split_once('/')
            .map(|(_, path)| path)
            .unwrap_or("newtab");
        if let Some(page) = InternalPage::from_slug(rest) {
            return page.webview_url();
        }
        return InternalPage::NewTab.webview_url();
    }

    if !trimmed.contains(char::is_whitespace) {
        if is_local_or_ip(trimmed) {
            let candidate = format!("http://{trimmed}");
            if let Ok(parsed) = Url::parse(&candidate) {
                return parsed.into();
            }
        }
        if looks_like_domain(trimmed) {
            let candidate = format!("https://{trimmed}");
            if let Ok(parsed) = Url::parse(&candidate) {
                return parsed.into();
            }
        }
    }

    let encoded: String = form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
    search_engine.search_url(&encoded)
}

pub fn parse_internal_scheme(raw: &str) -> Option<InternalPage> {
    let trimmed = raw.trim();
    let prefix = format!("{INTERNAL_SCHEME}://");
    if trimmed.len() >= prefix.len() && trimmed[..prefix.len()].eq_ignore_ascii_case(&prefix) {
        let rest = &trimmed[prefix.len()..];
        let slug = rest.split(['/', '?', '#']).next().unwrap_or("");
        return InternalPage::from_slug(slug).or(Some(InternalPage::NewTab));
    }
    None
}

pub fn parse_internal_url(raw: &str) -> Option<InternalPage> {
    if let Some(page) = parse_internal_scheme(raw) {
        return Some(page);
    }
    let parsed = Url::parse(raw).ok()?;
    let host = parsed.host_str()?;
    if host.eq_ignore_ascii_case(INTERNAL_HOST) {
        let slug = parsed.path().trim_matches('/').split('/').next().unwrap_or("");
        return InternalPage::from_slug(slug).or(Some(InternalPage::NewTab));
    }
    None
}

pub fn is_ui_url(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with(&format!("{UI_SCHEME}://")) {
        return true;
    }
    Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.eq_ignore_ascii_case(UI_HOST)))
        .unwrap_or(false)
}

pub fn display_url(raw: &str) -> String {
    if let Some(page) = parse_internal_url(raw) {
        return page.display_url();
    }
    raw.to_string()
}

pub fn extract_host(raw: &str) -> Option<String> {
    if parse_internal_url(raw).is_some() || is_ui_url(raw) {
        return None;
    }
    let parsed = Url::parse(raw).ok()?;
    match parsed.scheme() {
        "http" | "https" | "ws" | "wss" => parsed.host_str().map(|h| h.to_ascii_lowercase()),
        _ => None,
    }
}

pub fn build_suggestions_with_custom(
    query: &str,
    bookmarks: &[Bookmark],
    history: &[HistoryEntry],
    search_engine: SearchEngine,
    custom_engines: &[CustomSearchEngine],
    limit: usize,
) -> Vec<OmniboxSuggestion> {
    let mut out = build_suggestions(query, bookmarks, history, search_engine, limit);
    if let Some((name, q, url)) = match_custom_search(query, custom_engines) {
        out.retain(|s| s.url != url);
        out.insert(
            0,
            OmniboxSuggestion {
                kind: SuggestionKind::Search,
                title: format!("Cari \"{q}\" di {name}"),
                url,
                display_url: format!("{name} - {q}"),
                favicon: None,
            },
        );
        out.truncate(limit);
    }
    out
}

pub fn build_suggestions(
    query: &str,
    bookmarks: &[Bookmark],
    history: &[HistoryEntry],
    search_engine: SearchEngine,
    limit: usize,
) -> Vec<OmniboxSuggestion> {
    let trimmed = query.trim();
    let needle = trimmed.to_ascii_lowercase();
    let mut scored: Vec<(i64, OmniboxSuggestion)> = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();

    if !needle.is_empty() {
        let resolved = resolve_input(trimmed, search_engine);
        let is_direct_url = parse_internal_scheme(trimmed).is_some()
            || trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || (!trimmed.contains(char::is_whitespace)
                && (is_local_or_ip(trimmed) || looks_like_domain(trimmed)));

        if is_direct_url {
            let disp = display_url(&resolved);
            seen_urls.insert(resolved.clone());
            scored.push((
                10_000,
                OmniboxSuggestion {
                    kind: SuggestionKind::Url,
                    title: disp.clone(),
                    url: resolved,
                    display_url: disp,
                    favicon: None,
                },
            ));
        } else {
            seen_urls.insert(resolved.clone());
            scored.push((
                9_500,
                OmniboxSuggestion {
                    kind: SuggestionKind::Search,
                    title: format!("Cari \"{trimmed}\" di {}", search_engine.label()),
                    url: resolved,
                    display_url: format!("{} - {trimmed}", search_engine.label()),
                    favicon: None,
                },
            ));
        }
    }

    // Internal pages matching query.
    let internals = [
        InternalPage::NewTab,
        InternalPage::Bookmarks,
        InternalPage::History,
        InternalPage::Downloads,
        InternalPage::Extensions,
        InternalPage::Passwords,
        InternalPage::Workspaces,
        InternalPage::Settings,
    ];
    for page in internals {
        let disp = page.display_url();
        let target = page.webview_url();
        if needle.is_empty() {
            continue;
        }
        if disp.to_ascii_lowercase().contains(&needle)
            || page.title().to_ascii_lowercase().contains(&needle)
        {
            if seen_urls.insert(target.clone()) {
                scored.push((
                    3_500,
                    OmniboxSuggestion {
                        kind: SuggestionKind::Internal,
                        title: format!("Halaman {}", page.title()),
                        url: target,
                        display_url: disp,
                        favicon: None,
                    },
                ));
            }
        }
    }

    for bm in bookmarks {
        let disp = display_url(&bm.url);
        let url_l = bm.url.to_ascii_lowercase();
        let title_l = bm.title.to_ascii_lowercase();
        let disp_l = disp.to_ascii_lowercase();
        let score = if needle.is_empty() {
            2_500
        } else if disp_l.starts_with(&needle) || url_l.starts_with(&needle) {
            8_000
        } else if title_l.starts_with(&needle) {
            7_500
        } else if disp_l.contains(&needle) || url_l.contains(&needle) || title_l.contains(&needle) {
            6_000
        } else {
            continue;
        };
        if seen_urls.insert(bm.url.clone()) {
            scored.push((
                score,
                OmniboxSuggestion {
                    kind: SuggestionKind::Bookmark,
                    title: if bm.title.is_empty() {
                        disp.clone()
                    } else {
                        bm.title.clone()
                    },
                    url: bm.url.clone(),
                    display_url: disp,
                    favicon: None,
                },
            ));
        }
    }

    for entry in history {
        let disp = display_url(&entry.url);
        let url_l = entry.url.to_ascii_lowercase();
        let title_l = entry.title.to_ascii_lowercase();
        let disp_l = disp.to_ascii_lowercase();
        let base = if needle.is_empty() {
            2_000
        } else if disp_l.starts_with(&needle) || url_l.starts_with(&needle) {
            7_000
        } else if title_l.starts_with(&needle) {
            6_500
        } else if disp_l.contains(&needle) || url_l.contains(&needle) || title_l.contains(&needle) {
            5_000
        } else {
            continue;
        };
        let frecency = (entry.visit_count.min(50) as i64) * 20;
        if seen_urls.insert(entry.url.clone()) {
            scored.push((
                base + frecency,
                OmniboxSuggestion {
                    kind: SuggestionKind::History,
                    title: if entry.title.is_empty() {
                        disp.clone()
                    } else {
                        entry.title.clone()
                    },
                    url: entry.url.clone(),
                    display_url: disp,
                    favicon: None,
                },
            ));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(limit).map(|(_, s)| s).collect()
}

fn is_local_or_ip(input: &str) -> bool {
    let authority = input.split(['/', '?', '#']).next().unwrap_or(input);
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>().is_ok()
}

fn looks_like_domain(input: &str) -> bool {
    let authority = input.split(['/', '?', '#']).next().unwrap_or(input);
    let host = authority.split(':').next().unwrap_or(authority);
    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    if host.contains("..") {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.iter().any(|l| {
        l.is_empty()
            || !l
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    }) {
        return false;
    }
    let tld = labels.last().copied().unwrap_or("");
    tld.len() >= 2 && tld.len() <= 24 && tld.chars().all(|c| c.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_internal_scheme() {
        assert_eq!(
            resolve_input("mybrowser://settings", SearchEngine::Brave),
            "http://mybrowser.localhost/settings"
        );
        assert_eq!(
            resolve_input("", SearchEngine::Brave),
            "http://mybrowser.localhost/newtab"
        );
        assert_eq!(
            display_url("http://mybrowser.localhost/history"),
            "mybrowser://history"
        );
    }

    #[test]
    fn resolves_domains_local_and_search() {
        assert_eq!(
            resolve_input("example.com", SearchEngine::Brave),
            "https://example.com/"
        );
        assert_eq!(
            resolve_input("localhost:3000/app", SearchEngine::Brave),
            "http://localhost:3000/app"
        );
        assert_eq!(
            resolve_input("127.0.0.1:8080", SearchEngine::Brave),
            "http://127.0.0.1:8080/"
        );
        assert_eq!(
            resolve_input("rust browser architecture", SearchEngine::Brave),
            "https://search.brave.com/search?q=rust+browser+architecture"
        );
        assert_eq!(
            resolve_input("rust lang", SearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=rust+lang"
        );
        assert_eq!(
            resolve_input("rust lang", SearchEngine::Google),
            "https://www.google.com/search?q=rust+lang"
        );
    }

    #[test]
    fn rejects_javascript_scheme_in_omnibox() {
        assert_eq!(
            resolve_input("javascript:alert(1)", SearchEngine::Brave),
            "http://mybrowser.localhost/newtab"
        );
    }

    #[test]
    fn extracts_host_only_for_web_urls() {
        assert_eq!(
            extract_host("https://Sub.Example.COM/page?x=1").as_deref(),
            Some("sub.example.com")
        );
        assert_eq!(extract_host("http://mybrowser.localhost/newtab"), None);
        assert_eq!(extract_host("about:blank"), None);
    }

    #[test]
    fn suggestions_rank_direct_url_and_matches() {
        let bookmarks = vec![Bookmark {
            title: "Rust Docs".into(),
            url: "https://doc.rust-lang.org/".into(),
            created_at: 10,
        }];
        let history = vec![HistoryEntry {
            title: "GitHub".into(),
            url: "https://github.com/".into(),
            visit_count: 5,
            last_visited: 20,
        }];
        let results = build_suggestions("rust", &bookmarks, &history, SearchEngine::Brave, 6);
        assert_eq!(results[0].kind, SuggestionKind::Search);
        assert!(results.iter().any(|s| s.kind == SuggestionKind::Bookmark));
        assert!(!results.iter().any(|s| s.display_url.contains("github.com")));
    }

    #[test]
    fn resolves_custom_search_keyword() {
        let custom = vec![CustomSearchEngine {
            name: "YouTube".into(),
            keyword: "@yt".into(),
            url_template: "https://www.youtube.com/results?search_query=%s".into(),
        }];
        assert_eq!(
            resolve_input_with_custom("@yt rust async", SearchEngine::Google, &custom),
            "https://www.youtube.com/results?search_query=rust+async"
        );
    }
}
