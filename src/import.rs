use serde_json::Value;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportSourceInfo {
    pub id: String,
    pub label: String,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    pub title: String,
    pub url: String,
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn bookmark_file_for_browser(source: &str) -> Option<(&'static str, PathBuf)> {
    let base = local_app_data();
    match source.to_ascii_lowercase().as_str() {
        "chrome" => Some((
            "Google Chrome",
            base.join("Google")
                .join("Chrome")
                .join("User Data")
                .join("Default")
                .join("Bookmarks"),
        )),
        "edge" => Some((
            "Microsoft Edge",
            base.join("Microsoft")
                .join("Edge")
                .join("User Data")
                .join("Default")
                .join("Bookmarks"),
        )),
        "brave" => Some((
            "Brave",
            base.join("BraveSoftware")
                .join("Brave-Browser")
                .join("User Data")
                .join("Default")
                .join("Bookmarks"),
        )),
        _ => None,
    }
}

pub fn detect_available_browsers() -> Vec<ImportSourceInfo> {
    ["chrome", "edge", "brave"]
        .into_iter()
        .filter_map(|id| {
            let (label, path) = bookmark_file_for_browser(id)?;
            Some(ImportSourceInfo {
                id: id.to_string(),
                label: label.to_string(),
                available: path.is_file(),
            })
        })
        .collect()
}

pub fn load_chromium_bookmarks(source: &str) -> Result<(&'static str, Vec<ImportedBookmark>), String> {
    let Some((label, path)) = bookmark_file_for_browser(source) else {
        return Err("Sumber browser tidak dikenal.".into());
    };
    if !path.is_file() {
        return Err(format!("File bookmark {label} tidak ditemukan di PC ini."));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Gagal membaca bookmark {label}: {e}"))?;
    let items = parse_chromium_bookmarks_json(&raw)?;
    Ok((label, items))
}

pub fn parse_chromium_bookmarks_json(raw: &str) -> Result<Vec<ImportedBookmark>, String> {
    let root: Value = serde_json::from_str(raw)
        .map_err(|e| format!("Format JSON bookmark tidak valid: {e}"))?;
    let Some(roots) = root.get("roots").and_then(Value::as_object) else {
        return Err("Struktur bookmark tidak memiliki objek 'roots'.".into());
    };

    let mut out = Vec::new();
    for key in ["bookmark_bar", "other", "synced"] {
        if let Some(node) = roots.get(key) {
            collect_node(node, &mut out);
        }
    }
    Ok(out)
}

fn collect_node(node: &Value, out: &mut Vec<ImportedBookmark>) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "url" {
        if let Some(url) = node.get("url").and_then(Value::as_str) {
            let trimmed = url.trim();
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("https://") || lower.starts_with("http://") {
                let title = node
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(trimmed)
                    .trim();
                out.push(ImportedBookmark {
                    title: if title.is_empty() {
                        trimmed.to_string()
                    } else {
                        title.to_string()
                    },
                    url: trimmed.to_string(),
                });
            }
        }
        return;
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_node(child, out);
        }
    }
}

pub fn format_bookmarks_html(bookmarks: &[crate::storage::Bookmark]) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <!-- This is an automatically generated file.\n\
              It will be read and overwritten.\n\
              DO NOT EDIT! -->\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n\
         <H1>Bookmarks</H1>\n\
         <DL><p>\n\
             <DT><H3 PERSONAL_TOOLBAR_FOLDER=\"true\">MyBrowser Bookmarks</H3>\n\
             <DL><p>\n",
    );
    for bm in bookmarks {
        let lower = bm.url.trim().to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            continue;
        }
        let title = if bm.title.trim().is_empty() {
            bm.url.as_str()
        } else {
            bm.title.trim()
        };
        out.push_str(&format!(
            "        <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
            escape_html(&bm.url),
            bm.created_at,
            escape_html(title)
        ));
    }
    out.push_str("    </DL><p>\n</DL><p>\n");
    out
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_netscape_bookmarks_html_escaped() {
        let items = vec![
            crate::storage::Bookmark {
                title: "A & B <Test>".into(),
                url: "https://example.com/?a=1&b=2".into(),
                created_at: 1700000000,
            },
            crate::storage::Bookmark {
                title: "Bad".into(),
                url: "javascript:alert(1)".into(),
                created_at: 1,
            },
        ];
        let html = format_bookmarks_html(&items);
        assert!(html.contains("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(html.contains("HREF=\"https://example.com/?a=1&amp;b=2\""));
        assert!(html.contains(">A &amp; B &lt;Test&gt;</A>"));
        assert!(!html.contains("javascript:"));
    }

    #[test]
    fn parses_nested_chromium_bookmarks_and_filters_schemes() {
        let sample = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "children": [
                        { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org/" },
                        { "type": "url", "name": "Bad", "url": "javascript:alert(1)" },
                        {
                            "type": "folder",
                            "children": [
                                { "type": "url", "name": "Docs", "url": "https://docs.rs/" }
                            ]
                        }
                    ]
                },
                "other": {
                    "type": "folder",
                    "children": [
                        { "type": "url", "name": "Internal", "url": "chrome://settings" },
                        { "type": "url", "name": "Example", "url": "http://example.com/" }
                    ]
                }
            }
        }"#;

        let items = parse_chromium_bookmarks_json(sample).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Rust");
        assert_eq!(items[1].url, "https://docs.rs/");
        assert_eq!(items[2].url, "http://example.com/");
    }
}
