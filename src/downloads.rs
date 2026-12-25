use std::path::{Path, PathBuf};
use std::process::Command;
use url::Url;

const MAX_FILENAME_BYTES: usize = 160;

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn sanitize_filename(raw: &str) -> String {
    // Strip directory components from both POSIX and Windows separators.
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw)
        .replace("..", "_");

    let mut cleaned = String::with_capacity(base.len());
    for ch in base.chars() {
        let illegal = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || ch.is_control();
        if illegal {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }

    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let mut name = if trimmed.is_empty() || trimmed.chars().all(|c| c == '_' || c == '.') {
        "download".to_string()
    } else {
        trimmed.to_string()
    };

    // Guard reserved device names on Windows (e.g., CON, NUL.txt).
    let stem = name.split('.').next().unwrap_or(&name).to_ascii_uppercase();
    if RESERVED_WINDOWS_NAMES.contains(&stem.as_str()) {
        name = format!("_{name}");
    }

    // Clamp length while preserving extension when possible.
    if name.len() > MAX_FILENAME_BYTES {
        let (stem_part, ext_part) = match name.rfind('.') {
            Some(dot) if dot > 0 && name.len() - dot <= 16 => (&name[..dot], &name[dot..]),
            _ => (name.as_str(), ""),
        };
        let keep = MAX_FILENAME_BYTES.saturating_sub(ext_part.len());
        let mut truncated = String::new();
        for ch in stem_part.chars() {
            if truncated.len() + ch.len_utf8() > keep {
                break;
            }
            truncated.push(ch);
        }
        name = format!("{truncated}{ext_part}");
    }

    name
}

pub fn suggest_filename_from_url(url: &str, hint: Option<&str>) -> String {
    if let Some(h) = hint {
        let s = sanitize_filename(h);
        if s != "download" {
            return s;
        }
    }
    if let Ok(parsed) = Url::parse(url) {
        if let Some(seg) = parsed.path_segments().and_then(|mut s| s.next_back()) {
            if !seg.trim().is_empty() {
                return sanitize_filename(seg);
            }
        }
    }
    "download".to_string()
}

pub fn resolve_destination(dir: &Path, suggested_name: &str) -> PathBuf {
    let clean = sanitize_filename(suggested_name);
    let candidate = dir.join(&clean);
    if !candidate.exists() {
        return candidate;
    }

    let (stem, ext) = match clean.rfind('.') {
        Some(dot) if dot > 0 => (&clean[..dot], &clean[dot..]),
        _ => (clean.as_str(), ""),
    };

    for idx in 1..=9999 {
        let alt = format!("{stem} ({idx}){ext}");
        let p = dir.join(alt);
        if !p.exists() {
            return p;
        }
    }

    dir.join(format!(
        "{stem} ({}){ext}",
        crate::storage::now_unix_secs()
    ))
}

pub fn reveal_in_explorer(path: &Path) {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            if parent.exists() {
                let _ = Command::new("explorer.exe").arg(parent).spawn();
            }
        }
        return;
    }
    let _ = Command::new("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .spawn();
}

pub fn open_file(path: &Path) {
    if !path.exists() {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCWSTR;

        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            ShellExecuteW(
                None,
                PCWSTR(op.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sanitizes_traversal_and_reserved_names() {
        assert_eq!(sanitize_filename("../../evil:file?.pdf"), "evil_file_.pdf");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("   ...  "), "download");
        assert_eq!(sanitize_filename("dir\\sub\\report.csv"), "report.csv");
    }

    #[test]
    fn resolves_duplicate_filenames() {
        let dir = std::env::temp_dir().join(format!(
            "mybrowser_dl_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let p0 = resolve_destination(&dir, "notes.txt");
        assert_eq!(p0.file_name().unwrap(), "notes.txt");
        fs::write(&p0, b"first").unwrap();

        let p1 = resolve_destination(&dir, "notes.txt");
        assert_eq!(p1.file_name().unwrap(), "notes (1).txt");
        fs::write(&p1, b"second").unwrap();

        let p2 = resolve_destination(&dir, "notes.txt");
        assert_eq!(p2.file_name().unwrap(), "notes (2).txt");

        let _ = fs::remove_dir_all(&dir);
    }
}
