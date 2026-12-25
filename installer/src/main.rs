#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::ptr::null_mut;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS, HWND, LPARAM, LRESULT, RECT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
    CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC,
    DeleteObject, DrawTextW, Ellipse, EndPaint, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect,
    GetDC, GetDeviceCaps, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect,
    LOGPIXELSX, LineTo, MoveToEx, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
    ReleaseDC, RoundRect, SRCCOPY, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    StretchDIBits, TRANSPARENT, UpdateWindow, BitBlt,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW, KF_FLAG_DEFAULT,
    SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHCreateItemFromParsingName,
    SHGetKnownFolderPath, SIGDN_FILESYSPATH, ShellExecuteW, ShellLink,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BS_OWNERDRAW, BN_CLICKED, CallWindowProcW, CreateWindowExW,
    DefWindowProcW, DestroyWindow, DispatchMessageW, EN_CHANGE, EN_KILLFOCUS,
    EN_SETFOCUS, ES_AUTOHSCROLL, ES_LEFT, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, IDYES, IMAGE_ICON, IsDialogMessageW,
    LR_DEFAULTSIZE, LR_SHARED, LoadCursorW, LoadImageW, MB_DEFBUTTON2, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO, MSG, MessageBoxW,
    PostMessageW, PostQuitMessage, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SendMessageW, SetCursor,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_DRAWITEM,
    WM_ERASEBKGND, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SETFONT, WM_SETICON, WNDCLASSEXW,
    WNDPROC, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE,
};
#[cfg(target_os = "windows")]
use windows::core::{Interface, PCWSTR, PWSTR};

const APP_NAME: &str = "MyBrowser";
const APP_VERSION: &str = "0.7.0";
const APP_EXE_NAME: &str = "mybrowser.exe";
const LOADER_DLL_NAME: &str = "WebView2Loader.dll";
const ICON_NAME: &str = "mybrowser.ico";
const UNINSTALL_EXE_NAME: &str = "uninstall.exe";
const WEBVIEW2_CLIENT_GUID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const WEBVIEW2_DOWNLOAD_URL: &str =
    "https://developer.microsoft.com/en-us/microsoft-edge/webview2/";

const EMBEDDED_APP_EXE: &[u8] = include_bytes!("../../target/release/mybrowser.exe");
const EMBEDDED_LOADER_DLL: &[u8] = include_bytes!("../../target/release/WebView2Loader.dll");
const EMBEDDED_ICON: &[u8] = include_bytes!("../../assets/mybrowser.ico");
const EMBEDDED_LOGO_RGBA: &[u8] = include_bytes!("../../assets/icon-64.rgba");

const UNINSTALL_REG_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MyBrowser";
const APP_PATHS_REG_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\App Paths\mybrowser.exe";
const REGISTERED_APPS_KEY: &str = r"Software\RegisteredApplications";
const START_MENU_INTERNET_KEY: &str = r"Software\Clients\StartMenuInternet\MyBrowser";
const URL_ASSOC_KEY: &str = r"Software\Classes\MyBrowserHTML";

const BASE_W: i32 = 560;
const BASE_H: i32 = 432;

const ID_BTN_CANCEL: usize = 101;
const ID_BTN_PRIMARY: usize = 102;
const ID_BTN_BROWSE: usize = 103;
const ID_BTN_WEBVIEW2: usize = 104;
const ID_EDIT_PATH: usize = 105;
const ID_CHK_DESKTOP: usize = 106;
const ID_CHK_START_MENU: usize = 107;
const ID_CHK_LAUNCH: usize = 108;

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
#[cfg(target_os = "windows")]
const WM_INSTALL_PROGRESS: u32 = WM_APP + 1;
#[cfg(target_os = "windows")]
const WM_INSTALL_DONE: u32 = WM_APP + 2;

const PROP_HOVERED: &str = "mb_btn_hover";

fn main() {
    #[cfg(not(target_os = "windows"))]
    {
        eprintln!("mybrowser-setup hanya mendukung Windows.");
        std::process::exit(1);
    }

    #[cfg(target_os = "windows")]
    run_windows();
}

#[cfg(target_os = "windows")]
fn run_windows() {
    let args: Vec<String> = std::env::args().collect();
    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_name = exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if args.iter().any(|a| a == "--verify") {
        let ok = verify_payload();
        std::process::exit(if ok { 0 } else { 1 });
    }

    let is_uninstall =
        args.iter().any(|a| a == "--uninstall") || exe_name == UNINSTALL_EXE_NAME;

    if is_uninstall {
        let silent = args.iter().any(|a| a == "--silent");
        if let Err(err) = uninstall(silent) {
            if !silent {
                msg_box("Gagal Menghapus MyBrowser", &err, MB_OK | MB_ICONERROR);
            }
            std::process::exit(1);
        }
        return;
    }

    let silent = args.iter().any(|a| a == "--silent" || a == "--silent-relaunch");
    let relaunch = args.iter().any(|a| a == "--silent-relaunch");
    if silent {
        if detect_webview2_version().is_none() {
            std::process::exit(1);
        }
        // Preserve custom install location when auto-updating an existing install.
        let install_dir = reg_read_sz(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "InstallLocation")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty() && p.is_absolute())
            .unwrap_or_else(default_install_dir);
        let res = install_to_dir(&install_dir, true, true, &exe_path, |_, _| {});
        match res {
            Ok(app_path) => {
                if relaunch {
                    let _ = Command::new(&app_path).current_dir(&install_dir).spawn();
                }
            }
            Err(_) => std::process::exit(1),
        }
        return;
    }

    if let Err(err) = run_installer_gui(exe_path) {
        msg_box("Gagal Membuka Installer", &err, MB_OK | MB_ICONERROR);
        std::process::exit(1);
    }
}

#[cfg(target_os = "windows")]
fn verify_payload() -> bool {
    let app_ok = EMBEDDED_APP_EXE.len() > 100_000 && EMBEDDED_APP_EXE.starts_with(b"MZ");
    let dll_ok = EMBEDDED_LOADER_DLL.len() > 10_000 && EMBEDDED_LOADER_DLL.starts_with(b"MZ");
    let ico_ok = EMBEDDED_ICON.len() > 1_000 && EMBEDDED_ICON.starts_with(&[0, 0, 1, 0]);
    let logo_ok = EMBEDDED_LOGO_RGBA.len() == 64 * 64 * 4;
    let wv2_ver = detect_webview2_version();
    let install_dir = default_install_dir();
    let valid = app_ok && dll_ok && ico_ok && logo_ok;
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(std::env::temp_dir().join("mybrowser_setup_verify.txt"))
    {
        let _ = writeln!(
            f,
            "ok={valid}\nversion={APP_VERSION}\napp_bytes={}\ndll_bytes={}\nico_bytes={}\nlogo_bytes={}\nwebview2={}\ninstall_dir={}",
            EMBEDDED_APP_EXE.len(),
            EMBEDDED_LOADER_DLL.len(),
            EMBEDDED_ICON.len(),
            EMBEDDED_LOGO_RGBA.len(),
            wv2_ver.as_deref().unwrap_or("missing"),
            install_dir.display()
        );
    }
    valid
}

fn default_install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join(APP_NAME)
}

fn user_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("mybrowser")
}

fn estimated_payload_mb() -> u32 {
    let total = EMBEDDED_APP_EXE.len() + EMBEDDED_LOADER_DLL.len() + EMBEDDED_ICON.len();
    // Includes copied uninstall.exe (approximately setup exe size).
    let with_uninst = total + total + 200_000;
    ((with_uninst as f64) / (1024.0 * 1024.0)).ceil() as u32
}

fn normalize_picked_folder(picked: &Path) -> PathBuf {
    let leaf = picked
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if leaf.eq_ignore_ascii_case(APP_NAME) {
        picked.to_path_buf()
    } else {
        picked.join(APP_NAME)
    }
}

fn validate_install_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Lokasi instalasi tidak boleh kosong.".into());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err("Masukkan path lengkap, misalnya C:\\Users\\Nama\\AppData\\Local\\Programs\\MyBrowser.".into());
    }
    if path.components().count() < 2 {
        return Err("Pilih subfolder khusus, bukan root drive.".into());
    }
    Ok(path)
}

#[cfg(target_os = "windows")]
fn install_to_dir(
    install_dir: &Path,
    create_desktop: bool,
    create_start_menu: bool,
    self_exe: &Path,
    on_progress: impl Fn(u32, &str),
) -> Result<PathBuf, String> {
    if detect_webview2_version().is_none() {
        return Err("Microsoft Edge WebView2 Runtime belum terpasang di PC ini.".into());
    }

    on_progress(12, "Menutup sesi MyBrowser yang berjalan...");
    stop_running_mybrowser();

    on_progress(28, "Menyiapkan folder instalasi...");
    fs::create_dir_all(install_dir).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!(
                "Tidak memiliki izin menulis ke {}. Pilih folder lain seperti AppData\\Local\\Programs\\MyBrowser atau D:\\Apps\\MyBrowser.",
                install_dir.display()
            )
        } else {
            format!("Gagal membuat folder {}: {e}", install_dir.display())
        }
    })?;

    let app_path = install_dir.join(APP_EXE_NAME);
    let dll_path = install_dir.join(LOADER_DLL_NAME);
    let ico_path = install_dir.join(ICON_NAME);
    let uninst_path = install_dir.join(UNINSTALL_EXE_NAME);

    on_progress(46, "Menyalin file aplikasi...");
    write_file_checked(&app_path, EMBEDDED_APP_EXE)?;

    on_progress(62, "Menyalin komponen WebView2...");
    write_file_checked(&dll_path, EMBEDDED_LOADER_DLL)?;
    write_file_checked(&ico_path, EMBEDDED_ICON)?;

    on_progress(74, "Menyiapkan uninstaller...");
    if self_exe.is_file() && self_exe != uninst_path {
        fs::copy(self_exe, &uninst_path)
            .map_err(|e| format!("Gagal menyalin uninstaller: {e}"))?;
    }

    on_progress(84, "Membuat shortcut...");
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if create_start_menu {
        if let Some(programs_dir) = known_folder_path(&FOLDERID_Programs) {
            let lnk = programs_dir.join("MyBrowser.lnk");
            let _ =
                create_shortcut(&lnk, &app_path, install_dir, &ico_path, "MyBrowser Web Browser");
        }
    }
    if create_desktop {
        if let Some(desktop_dir) = known_folder_path(&FOLDERID_Desktop) {
            let lnk = desktop_dir.join("MyBrowser.lnk");
            let _ =
                create_shortcut(&lnk, &app_path, install_dir, &ico_path, "MyBrowser Web Browser");
        }
    }
    unsafe {
        CoUninitialize();
    }

    on_progress(94, "Mendaftarkan MyBrowser ke Windows...");
    let total_kb = ((EMBEDDED_APP_EXE.len() + EMBEDDED_LOADER_DLL.len() + EMBEDDED_ICON.len())
        / 1024) as u32
        + 6400;
    register_app(install_dir, &app_path, &ico_path, &uninst_path, total_kb)?;

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    on_progress(100, "Selesai.");
    Ok(app_path)
}

#[cfg(target_os = "windows")]
fn uninstall(silent: bool) -> Result<(), String> {
    let install_dir = reg_read_sz(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "InstallLocation")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .filter(|p| p.join(APP_EXE_NAME).exists())
                .unwrap_or_else(default_install_dir)
        });

    if !silent {
        let proceed = msg_box_yes_no(
            "Hapus MyBrowser",
            &format!(
                "Hapus aplikasi MyBrowser dari:\n{}\n\nData bookmark, riwayat, ekstensi, dan pengaturan Anda tidak akan dihapus kecuali Anda menyetujuinya pada langkah berikutnya.",
                install_dir.display()
            ),
            MB_ICONWARNING | MB_DEFBUTTON2,
        );
        if !proceed {
            return Ok(());
        }
    }

    stop_running_mybrowser();

    if let Some(programs_dir) = known_folder_path(&FOLDERID_Programs) {
        let _ = fs::remove_file(programs_dir.join("MyBrowser.lnk"));
    }
    if let Some(desktop_dir) = known_folder_path(&FOLDERID_Desktop) {
        let _ = fs::remove_file(desktop_dir.join("MyBrowser.lnk"));
    }

    reg_delete_tree(HKEY_CURRENT_USER, UNINSTALL_REG_KEY);
    reg_delete_tree(HKEY_CURRENT_USER, APP_PATHS_REG_KEY);
    reg_delete_tree(HKEY_CURRENT_USER, START_MENU_INTERNET_KEY);
    reg_delete_tree(HKEY_CURRENT_USER, URL_ASSOC_KEY);
    reg_delete_value(HKEY_CURRENT_USER, REGISTERED_APPS_KEY, APP_NAME);

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    if !silent {
        let data_dir = user_data_dir();
        if data_dir.exists() {
            let wipe = msg_box_yes_no(
                "Hapus Data Browsing?",
                &format!(
                    "Hapus juga semua data pengguna (bookmark, riwayat, pengaturan, ekstensi) di:\n{}?",
                    data_dir.display()
                ),
                MB_ICONQUESTION | MB_DEFBUTTON2,
            );
            if wipe {
                let _ = fs::remove_dir_all(&data_dir);
            }
        }
    }

    // Only remove directory if it clearly looks like a dedicated install folder.
    let looks_safe = install_dir.exists()
        && install_dir.components().count() >= 3
        && (install_dir.join(APP_EXE_NAME).exists() || install_dir.join(UNINSTALL_EXE_NAME).exists());
    if looks_safe {
        let dir_str = install_dir.to_string_lossy();
        let script = format!("ping 127.0.0.1 -n 2 > nul & rmdir /S /Q \"{dir_str}\"");
        let _ = Command::new("cmd.exe").args(["/C", &script]).spawn();
    }

    if !silent {
        msg_box(
            "MyBrowser Dihapus",
            "MyBrowser telah berhasil dihapus dari sistem Anda.",
            MB_OK | MB_ICONINFORMATION,
        );
    }

    Ok(())
}

// ---------- Branded GUI Installer ----------

#[cfg(target_os = "windows")]
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
struct Palette {
    is_dark: bool,
    bg_rgb: (u8, u8, u8),
    bg: COLORREF,
    surface: COLORREF,
    surface_hover: COLORREF,
    surface_pressed: COLORREF,
    border: COLORREF,
    hairline: COLORREF,
    text_primary: COLORREF,
    text_secondary: COLORREF,
    accent: COLORREF,
    accent_hover: COLORREF,
    accent_pressed: COLORREF,
    accent_disabled: COLORREF,
    accent_text: COLORREF,
    status_ok: COLORREF,
    status_warn: COLORREF,
    status_err: COLORREF,
    track: COLORREF,
    focus_ring: COLORREF,
}

#[cfg(target_os = "windows")]
fn system_prefers_dark() -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let sub_w = to_wide(key);
    let name_w = to_wide("AppsUseLightTheme");
    let mut hkey = HKEY::default();
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if err != ERROR_SUCCESS {
        return true;
    }
    let mut val = [0u8; 4];
    let mut len = 4u32;
    let q_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            Some(val.as_mut_ptr()),
            Some(&mut len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q_err != ERROR_SUCCESS {
        return true;
    }
    u32::from_le_bytes(val) == 0
}

#[cfg(target_os = "windows")]
fn make_palette(is_dark: bool) -> Palette {
    if is_dark {
        Palette {
            is_dark: true,
            bg_rgb: (14, 19, 29),
            bg: rgb(14, 19, 29),               // #0E131D
            surface: rgb(21, 28, 40),          // #151C28
            surface_hover: rgb(30, 41, 59),    // #1E293B
            surface_pressed: rgb(25, 34, 49),
            border: rgb(38, 50, 68),           // #263244
            hairline: rgb(29, 39, 55),
            text_primary: rgb(241, 245, 249),  // #F1F5F9
            text_secondary: rgb(148, 163, 184),// #94A3B8
            accent: rgb(37, 99, 235),          // #2563EB
            accent_hover: rgb(59, 130, 246),   // #3B82F6
            accent_pressed: rgb(29, 78, 216),  // #1D4ED8
            accent_disabled: rgb(37, 56, 92),
            accent_text: rgb(255, 255, 255),
            status_ok: rgb(74, 222, 128),      // #4ADE80
            status_warn: rgb(251, 191, 36),    // #FBBF24
            status_err: rgb(248, 113, 113),    // #F87171
            track: rgb(30, 41, 59),
            focus_ring: rgb(96, 165, 250),
        }
    } else {
        Palette {
            is_dark: false,
            bg_rgb: (244, 247, 251),
            bg: rgb(244, 247, 251),            // #F4F7FB
            surface: rgb(255, 255, 255),       // #FFFFFF
            surface_hover: rgb(241, 245, 249), // #F1F5F9
            surface_pressed: rgb(226, 232, 240),
            border: rgb(203, 213, 225),        // #CBD5E1
            hairline: rgb(226, 232, 240),
            text_primary: rgb(15, 23, 42),     // #0F172A
            text_secondary: rgb(71, 85, 105),  // #475569
            accent: rgb(37, 99, 235),          // #2563EB
            accent_hover: rgb(29, 78, 216),    // #1D4ED8
            accent_pressed: rgb(30, 64, 175),  // #1E40AF
            accent_disabled: rgb(100, 116, 139),
            accent_text: rgb(255, 255, 255),
            status_ok: rgb(21, 128, 61),       // #15803D
            status_warn: rgb(180, 83, 9),      // #B45309
            status_err: rgb(185, 28, 28),      // #B91C1C
            track: rgb(226, 232, 240),
            focus_ring: rgb(37, 99, 235),
        }
    }
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Setup,
    Installing,
    DoneOk,
    DoneErr,
}

#[cfg(target_os = "windows")]
struct ProgressMsg {
    pct: u32,
    text: String,
}

#[cfg(target_os = "windows")]
enum DoneMsg {
    Ok(PathBuf),
    Err(String),
}

#[cfg(target_os = "windows")]
struct InstallerUi {
    hwnd: HWND,
    scale: f32,
    pal: Palette,
    self_exe: PathBuf,
    page: Page,
    webview2_ver: Option<String>,
    create_desktop: bool,
    create_start_menu: bool,
    launch_after: bool,
    path_focused: bool,
    inline_error: Option<String>,
    install_dir: PathBuf,
    installed_exe: Option<PathBuf>,
    install_pct: u32,
    install_step: String,
    error_text: String,
    logo_bgra: Vec<u8>,
    logo_size: i32,
    font_title: HFONT,
    font_subtitle: HFONT,
    font_label: HFONT,
    font_body: HFONT,
    font_small: HFONT,
    brush_bg: HBRUSH,
    brush_surface: HBRUSH,
    edit_path: HWND,
    btn_browse: HWND,
    btn_webview2: HWND,
    chk_desktop: HWND,
    chk_start_menu: HWND,
    chk_launch: HWND,
    btn_cancel: HWND,
    btn_primary: HWND,
    orig_btn_proc: isize,
}

#[cfg(target_os = "windows")]
impl InstallerUi {
    fn s(&self, px: i32) -> i32 {
        ((px as f32) * self.scale).round() as i32
    }

    fn set_page_visibility(&self) {
        let on_setup = self.page == Page::Setup;
        let show = |h: HWND, vis: bool| unsafe {
            let _ = ShowWindow(h, if vis { SW_SHOW } else { SW_HIDE });
        };
        show(self.edit_path, on_setup);
        show(self.btn_browse, on_setup);
        show(self.btn_webview2, on_setup && self.webview2_ver.is_none());
        show(self.chk_desktop, on_setup);
        show(self.chk_start_menu, on_setup);
        show(self.chk_launch, on_setup);

        match self.page {
            Page::Setup => {
                set_ctrl_text(self.btn_cancel, "Batal");
                set_ctrl_text(self.btn_primary, "Pasang Sekarang");
                show(self.btn_cancel, true);
                show(self.btn_primary, true);
                unsafe {
                    let _ = EnableWindow(self.btn_cancel, true);
                    let _ = EnableWindow(self.btn_primary, true);
                }
            }
            Page::Installing => {
                set_ctrl_text(self.btn_primary, "Memasang...");
                show(self.btn_cancel, false);
                show(self.btn_primary, true);
                unsafe {
                    let _ = EnableWindow(self.btn_primary, false);
                }
            }
            Page::DoneOk => {
                set_ctrl_text(self.btn_cancel, "Tutup");
                set_ctrl_text(self.btn_primary, "Buka MyBrowser");
                show(self.btn_cancel, true);
                show(self.btn_primary, true);
                unsafe {
                    let _ = EnableWindow(self.btn_cancel, true);
                    let _ = EnableWindow(self.btn_primary, true);
                }
            }
            Page::DoneErr => {
                set_ctrl_text(self.btn_cancel, "Tutup");
                set_ctrl_text(self.btn_primary, "Kembali");
                show(self.btn_cancel, true);
                show(self.btn_primary, true);
                unsafe {
                    let _ = EnableWindow(self.btn_cancel, true);
                    let _ = EnableWindow(self.btn_primary, true);
                }
            }
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn read_path_input(&self) -> String {
        unsafe {
            let len = GetWindowTextLengthW(self.edit_path);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = GetWindowTextW(self.edit_path, &mut buf);
            String::from_utf16_lossy(&buf[..copied as usize])
        }
    }

    fn start_install(&mut self) {
        self.webview2_ver = detect_webview2_version();
        if self.webview2_ver.is_none() {
            self.inline_error = Some(
                "WebView2 Runtime belum terpasang. Klik \"Unduh WebView2\" terlebih dahulu.".into(),
            );
            self.set_page_visibility();
            return;
        }

        let raw_path = self.read_path_input();
        let target_dir = match validate_install_dir(&raw_path) {
            Ok(p) => p,
            Err(msg) => {
                self.inline_error = Some(msg);
                unsafe {
                    let _ = InvalidateRect(Some(self.hwnd), None, false);
                    let _ = SetFocus(Some(self.edit_path));
                }
                return;
            }
        };

        self.inline_error = None;
        self.install_dir = target_dir.clone();
        self.install_pct = 5;
        self.install_step = "Memulai pemasangan...".into();
        self.page = Page::Installing;
        self.set_page_visibility();

        let hwnd_raw = self.hwnd.0 as usize;
        let create_desktop = self.create_desktop;
        let create_start_menu = self.create_start_menu;
        let self_exe = self.self_exe.clone();

        std::thread::spawn(move || {
            let res = install_to_dir(
                &target_dir,
                create_desktop,
                create_start_menu,
                &self_exe,
                |pct, step| {
                    let msg = Box::new(ProgressMsg {
                        pct,
                        text: step.to_string(),
                    });
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut c_void)),
                            WM_INSTALL_PROGRESS,
                            WPARAM(0),
                            LPARAM(Box::into_raw(msg) as isize),
                        );
                    }
                },
            );
            let done = Box::new(match res {
                Ok(exe) => DoneMsg::Ok(exe),
                Err(err) => DoneMsg::Err(err),
            });
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut c_void)),
                    WM_INSTALL_DONE,
                    WPARAM(0),
                    LPARAM(Box::into_raw(done) as isize),
                );
            }
        });
    }

    fn pick_folder(&mut self) {
        let initial = self.read_path_input();
        if let Some(chosen) = browse_folder(self.hwnd, Path::new(initial.trim())) {
            let normalized = normalize_picked_folder(&chosen);
            set_ctrl_text(self.edit_path, &normalized.to_string_lossy());
            self.inline_error = None;
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn run_installer_gui(self_exe: PathBuf) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let dpi = unsafe {
        let hdc = GetDC(None);
        let x = GetDeviceCaps(Some(hdc), LOGPIXELSX);
        let _ = ReleaseDC(None, hdc);
        if x > 0 { x as f32 } else { 96.0 }
    };
    let scale = (dpi / 96.0).max(1.0);
    let s = |px: i32| ((px as f32) * scale).round() as i32;

    let is_dark = system_prefers_dark();
    let pal = make_palette(is_dark);

    let hinst = unsafe {
        GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("GetModuleHandleW: {e}"))?
    };

    let class_name = to_wide("MyBrowserSetupWindow");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(installer_wndproc),
        hInstance: hinst.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let style: WINDOW_STYLE =
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let ex_style = WINDOW_EX_STYLE(0);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: s(BASE_W),
        bottom: s(BASE_H),
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut rc, style, false, ex_style);
    }
    let win_w = rc.right - rc.left;
    let win_h = rc.bottom - rc.top;
    let scr_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let scr_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((scr_w - win_w) / 2).max(0);
    let y = ((scr_h - win_h) / 2).max(0);

    let title = to_wide("Setup - MyBrowser");
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?
    };

    // Apply Windows 11 rounded corners and immersive dark titlebar.
    unsafe {
        let dark_flag: u32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_flag as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let corner: u32 = DWMWCP_ROUND.0 as u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        // Set exe icon on window & taskbar.
        if let Ok(icon_obj) = LoadImageW(
            Some(hinst.into()),
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        ) {
            let hicon = HICON(icon_obj.0);
            let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(hicon.0 as isize)));
            let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(hicon.0 as isize)));
        }
    }

    let font_title = make_font("Segoe UI", s(21), FW_SEMIBOLD.0 as i32);
    let font_subtitle = make_font("Segoe UI", s(13), FW_NORMAL.0 as i32);
    let font_label = make_font("Segoe UI", s(13), FW_SEMIBOLD.0 as i32);
    let font_body = make_font("Segoe UI", s(13), FW_NORMAL.0 as i32);
    let font_small = make_font("Segoe UI", s(12), FW_NORMAL.0 as i32);

    let brush_bg = unsafe { CreateSolidBrush(pal.bg) };
    let brush_surface = unsafe { CreateSolidBrush(pal.surface) };

    let logo_size = s(54);
    let logo_bgra = build_alpha_blended_logo_bgra(EMBEDDED_LOGO_RGBA, 64, logo_size, pal.bg_rgb);

    let default_dir = default_install_dir();
    let wv2_ver = detect_webview2_version();

    let edit_class = to_wide("EDIT");
    let btn_class = to_wide("BUTTON");

    let edit_path = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(edit_class.as_ptr()),
            PCWSTR(to_wide(&default_dir.to_string_lossy()).as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE((ES_AUTOHSCROLL | ES_LEFT) as u32),
            s(40),
            s(154),
            s(370),
            s(19),
            Some(hwnd),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT_PATH as *mut c_void)),
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("EDIT: {e}"))?
    };

    let make_btn = |id: usize, text: &str, bx: i32, by: i32, bw: i32, bh: i32| -> Result<HWND, String> {
        let h = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(btn_class.as_ptr()),
                PCWSTR(to_wide(text).as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
                s(bx),
                s(by),
                s(bw),
                s(bh),
                Some(hwnd),
                Some(windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut c_void)),
                Some(hinst.into()),
                None,
            )
            .map_err(|e| format!("BUTTON {id}: {e}"))?
        };
        Ok(h)
    };

    let btn_browse = make_btn(ID_BTN_BROWSE, "Ubah...", 432, 144, 100, 36)?;
    let btn_webview2 = make_btn(ID_BTN_WEBVIEW2, "Unduh WebView2", 268, 185, 126, 26)?;
    let chk_desktop = make_btn(ID_CHK_DESKTOP, "Buat shortcut di Desktop", 44, 232, 472, 30)?;
    let chk_start_menu = make_btn(ID_CHK_START_MENU, "Tambahkan ke Start Menu", 44, 263, 472, 30)?;
    let chk_launch = make_btn(ID_CHK_LAUNCH, "Jalankan MyBrowser setelah selesai", 44, 294, 472, 30)?;
    let btn_cancel = make_btn(ID_BTN_CANCEL, "Batal", 302, 376, 92, 36)?;
    let btn_primary = make_btn(ID_BTN_PRIMARY, "Pasang Sekarang", 404, 376, 128, 36)?;

    unsafe {
        let _ = SendMessageW(edit_path, WM_SETFONT, Some(WPARAM(font_body.0 as usize)), Some(LPARAM(1)));
    }

    let mut orig_btn_proc = 0isize;
    for btn in [
        btn_browse,
        btn_webview2,
        chk_desktop,
        chk_start_menu,
        chk_launch,
        btn_cancel,
        btn_primary,
    ] {
        let prev = unsafe { SetWindowLongPtrW(btn, GWLP_WNDPROC, btn_subclass_proc as *const () as usize as isize) };
        if orig_btn_proc == 0 {
            orig_btn_proc = prev;
        }
        unsafe {
            let _ = SendMessageW(btn, WM_SETFONT, Some(WPARAM(font_label.0 as usize)), Some(LPARAM(1)));
        }
    }

    let state = Box::new(InstallerUi {
        hwnd,
        scale,
        pal,
        self_exe,
        page: Page::Setup,
        webview2_ver: wv2_ver,
        create_desktop: true,
        create_start_menu: true,
        launch_after: true,
        path_focused: false,
        inline_error: None,
        install_dir: default_dir,
        installed_exe: None,
        install_pct: 0,
        install_step: String::new(),
        error_text: String::new(),
        logo_bgra,
        logo_size,
        font_title,
        font_subtitle,
        font_label,
        font_body,
        font_small,
        brush_bg,
        brush_surface,
        edit_path,
        btn_browse,
        btn_webview2,
        chk_desktop,
        chk_start_menu,
        chk_launch,
        btn_cancel,
        btn_primary,
        orig_btn_proc,
    });

    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        (*state_ptr).set_page_visibility();
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetFocus(Some(btn_primary));
    }

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe {
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let boxed = Box::from_raw(state_ptr);
        for f in [
            boxed.font_title,
            boxed.font_subtitle,
            boxed.font_label,
            boxed.font_body,
            boxed.font_small,
        ] {
            let _ = DeleteObject(HGDIOBJ(f.0));
        }
        let _ = DeleteObject(HGDIOBJ(boxed.brush_bg.0));
        let _ = DeleteObject(HGDIOBJ(boxed.brush_surface.0));
        CoUninitialize();
    }

    Ok(())
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn btn_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let parent = unsafe { windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd).unwrap_or_default() };
    let state_ptr = unsafe { GetWindowLongPtrW(parent, GWLP_USERDATA) as *mut InstallerUi };
    if state_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let orig: WNDPROC = unsafe {
        let p = (*state_ptr).orig_btn_proc;
        if p == 0 {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        std::mem::transmute(p)
    };

    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let prop_w = to_wide(PROP_HOVERED);
            let cur = unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, PCWSTR(prop_w.as_ptr())).0
            };
            if cur.is_null() {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
                        hwnd,
                        PCWSTR(prop_w.as_ptr()),
                        Some(windows::Win32::Foundation::HANDLE(1usize as *mut c_void)),
                    );
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
        }
        WM_MOUSELEAVE_MSG => {
            let prop_w = to_wide(PROP_HOVERED);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
                    hwnd,
                    PCWSTR(prop_w.as_ptr()),
                    Some(windows::Win32::Foundation::HANDLE(null_mut())),
                );
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        WM_SETCURSOR => {
            let enabled = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd).as_bool() };
            if enabled {
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(cur));
                        return LRESULT(1);
                    }
                }
            }
        }
        _ => {}
    }
    unsafe { CallWindowProcW(orig, hwnd, msg, wparam, lparam) }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn installer_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut InstallerUi };
    if state_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *state_ptr };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc_screen = unsafe { BeginPaint(hwnd, &mut ps) };
            paint_window(hdc_screen, st);
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            unsafe {
                SetTextColor(hdc, st.pal.text_primary);
                SetBkColor(hdc, st.pal.surface);
            }
            LRESULT(st.brush_surface.0 as isize)
        }
        WM_DRAWITEM => {
            let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            draw_owner_control(dis, st);
            LRESULT(1)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match (id, code) {
                (ID_EDIT_PATH, EN_SETFOCUS) => {
                    st.path_focused = true;
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                (ID_EDIT_PATH, EN_KILLFOCUS) => {
                    st.path_focused = false;
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                (ID_EDIT_PATH, EN_CHANGE) => {
                    if st.inline_error.is_some() {
                        st.inline_error = None;
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
                (ID_BTN_BROWSE, BN_CLICKED) => {
                    st.pick_folder();
                }
                (ID_BTN_WEBVIEW2, BN_CLICKED) => {
                    shell_open(WEBVIEW2_DOWNLOAD_URL);
                }
                (ID_CHK_DESKTOP, BN_CLICKED) => {
                    st.create_desktop = !st.create_desktop;
                    unsafe {
                        let _ = InvalidateRect(Some(st.chk_desktop), None, false);
                    }
                }
                (ID_CHK_START_MENU, BN_CLICKED) => {
                    st.create_start_menu = !st.create_start_menu;
                    unsafe {
                        let _ = InvalidateRect(Some(st.chk_start_menu), None, false);
                    }
                }
                (ID_CHK_LAUNCH, BN_CLICKED) => {
                    st.launch_after = !st.launch_after;
                    unsafe {
                        let _ = InvalidateRect(Some(st.chk_launch), None, false);
                    }
                }
                // Enter (IDOK = 1) or primary button.
                (ID_BTN_PRIMARY, BN_CLICKED) | (1, BN_CLICKED) => match st.page {
                    Page::Setup => st.start_install(),
                    Page::Installing => {}
                    Page::DoneOk => {
                        if let Some(ref exe) = st.installed_exe {
                            let _ = Command::new(exe).current_dir(&st.install_dir).spawn();
                        }
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                    Page::DoneErr => {
                        st.page = Page::Setup;
                        st.set_page_visibility();
                    }
                },
                // Escape (IDCANCEL = 2) or cancel/close button.
                (ID_BTN_CANCEL, BN_CLICKED) | (2, BN_CLICKED) => {
                    if st.page != Page::Installing {
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_INSTALL_PROGRESS => {
            let pmsg = unsafe { Box::from_raw(lparam.0 as *mut ProgressMsg) };
            st.install_pct = pmsg.pct.min(100);
            st.install_step = pmsg.text;
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_INSTALL_DONE => {
            let dmsg = unsafe { Box::from_raw(lparam.0 as *mut DoneMsg) };
            match *dmsg {
                DoneMsg::Ok(exe) => {
                    st.installed_exe = Some(exe);
                    st.install_pct = 100;
                    st.page = Page::DoneOk;
                    st.set_page_visibility();
                    if st.launch_after {
                        if let Some(ref exe_path) = st.installed_exe {
                            let _ = Command::new(exe_path).current_dir(&st.install_dir).spawn();
                            unsafe {
                                let _ = DestroyWindow(hwnd);
                            }
                            return LRESULT(0);
                        }
                    }
                }
                DoneMsg::Err(err) => {
                    st.error_text = err;
                    st.page = Page::DoneErr;
                    st.set_page_visibility();
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if st.page == Page::Installing {
                return LRESULT(0);
            }
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(target_os = "windows")]
fn paint_window(hdc_screen: HDC, st: &InstallerUi) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(st.hwnd, &mut rc);
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return;
    }

    let hdc = unsafe { CreateCompatibleDC(Some(hdc_screen)) };
    let bmp = unsafe { CreateCompatibleBitmap(hdc_screen, w, h) };
    let old_bmp = unsafe { SelectObject(hdc, HGDIOBJ(bmp.0)) };

    let s = |px: i32| st.s(px);
    let pal = st.pal;

    // 1. Background fill.
    unsafe {
        FillRect(hdc, &rc, st.brush_bg);
        SetBkMode(hdc, TRANSPARENT);
    }

    // 2. Brand logo in top-left header.
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: st.logo_size,
            biHeight: -st.logo_size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let _ = StretchDIBits(
            hdc,
            s(28),
            s(24),
            st.logo_size,
            st.logo_size,
            0,
            0,
            st.logo_size,
            st.logo_size,
            Some(st.logo_bgra.as_ptr() as *const c_void),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }

    // 3. Header title & subtitle.
    let (title_text, subtitle_text) = match st.page {
        Page::Setup => (
            "Pasang MyBrowser",
            format!("Versi {APP_VERSION}  |  Browser ringan berbasis Rust dan WebView2"),
        ),
        Page::Installing => (
            "Memasang MyBrowser",
            "Mohon tunggu sebentar hingga proses selesai.".to_string(),
        ),
        Page::DoneOk => (
            "MyBrowser Siap Digunakan",
            format!("Versi {APP_VERSION} telah terpasang di PC Anda."),
        ),
        Page::DoneErr => (
            "Pemasangan Gagal",
            "Tidak dapat menyelesaikan proses instalasi.".to_string(),
        ),
    };

    draw_text_rect(
        hdc,
        s(96),
        s(24),
        s(532),
        s(56),
        &title_text,
        st.font_title,
        pal.text_primary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    draw_text_rect(
        hdc,
        s(96),
        s(56),
        s(532),
        s(78),
        &subtitle_text,
        st.font_subtitle,
        pal.text_secondary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );

    // Header & footer hairlines.
    fill_rect_color(hdc, s(28), s(100), s(532), s(101), pal.hairline);
    fill_rect_color(hdc, s(28), s(358), s(532), s(359), pal.hairline);

    // 4. Page-specific body.
    match st.page {
        Page::Setup => {
            draw_text_rect(
                hdc,
                s(28),
                s(118),
                s(400),
                s(138),
                "Lokasi instalasi",
                st.font_label,
                pal.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            let input_border = if st.inline_error.is_some() {
                pal.status_err
            } else if st.path_focused {
                pal.accent
            } else {
                pal.border
            };
            draw_round_box(
                hdc,
                s(28),
                s(144),
                s(422),
                s(180),
                s(8),
                pal.surface,
                input_border,
                1,
            );

            // Real WebView2 status + real payload size.
            match &st.webview2_ver {
                Some(ver) => {
                    draw_text_rect(
                        hdc,
                        s(28),
                        s(186),
                        s(395),
                        s(208),
                        &format!("WebView2 Runtime {ver} terdeteksi"),
                        st.font_small,
                        pal.status_ok,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
                None => {
                    draw_text_rect(
                        hdc,
                        s(28),
                        s(186),
                        s(262),
                        s(208),
                        "WebView2 Runtime belum terpasang.",
                        st.font_small,
                        pal.status_warn,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
            }
            let mb = estimated_payload_mb();
            draw_text_rect(
                hdc,
                s(398),
                s(186),
                s(532),
                s(208),
                &format!("Ruang disk: ~{mb} MB"),
                st.font_small,
                pal.text_secondary,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            // Options card hosting the 3 owner-drawn checkbox rows.
            draw_round_box(
                hdc,
                s(28),
                s(222),
                s(532),
                s(334),
                s(10),
                pal.surface,
                pal.border,
                1,
            );

            if let Some(ref err) = st.inline_error {
                draw_text_rect(
                    hdc,
                    s(28),
                    s(336),
                    s(532),
                    s(356),
                    err,
                    st.font_small,
                    pal.status_err,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }

            draw_text_rect(
                hdc,
                s(28),
                s(376),
                s(290),
                s(412),
                "Instalasi per-pengguna (tanpa akses admin)",
                st.font_small,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        Page::Installing => {
            draw_round_box(
                hdc,
                s(28),
                s(134),
                s(532),
                s(284),
                s(10),
                pal.surface,
                pal.border,
                1,
            );
            draw_text_rect(
                hdc,
                s(52),
                s(158),
                s(460),
                s(182),
                &st.install_step,
                st.font_label,
                pal.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            draw_text_rect(
                hdc,
                s(460),
                s(158),
                s(508),
                s(182),
                &format!("{}%", st.install_pct),
                st.font_label,
                pal.accent,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            draw_text_rect(
                hdc,
                s(52),
                s(184),
                s(508),
                s(206),
                &st.install_dir.to_string_lossy(),
                st.font_small,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS | DT_NOPREFIX,
            );

            // Progress track & cobalt fill.
            let tx1 = s(52);
            let tx2 = s(508);
            let ty1 = s(226);
            let ty2 = s(238);
            let rad = s(6);
            draw_round_box(hdc, tx1, ty1, tx2, ty2, rad, pal.track, pal.track, 0);
            let pct = st.install_pct.min(100) as f32 / 100.0;
            let fill_w = ((tx2 - tx1) as f32 * pct).round() as i32;
            if fill_w >= s(8) {
                draw_round_box(hdc, tx1, ty1, tx1 + fill_w, ty2, rad, pal.accent, pal.accent, 0);
            }

            draw_text_rect(
                hdc,
                s(28),
                s(376),
                s(380),
                s(412),
                "Menyalin dan mendaftarkan aplikasi...",
                st.font_small,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        Page::DoneOk => {
            draw_round_box(
                hdc,
                s(28),
                s(132),
                s(532),
                s(310),
                s(10),
                pal.surface,
                pal.border,
                1,
            );
            draw_status_badge_circle(hdc, s(52), s(156), s(26), pal.status_ok, pal.is_dark, true);
            draw_text_rect(
                hdc,
                s(90),
                s(154),
                s(508),
                s(182),
                "Pemasangan selesai",
                st.font_label,
                pal.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            draw_text_rect(
                hdc,
                s(52),
                s(200),
                s(508),
                s(222),
                &format!("Lokasi: {}", st.install_dir.to_string_lossy()),
                st.font_body,
                pal.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS | DT_NOPREFIX,
            );

            let mut shortcuts = Vec::new();
            if st.create_desktop {
                shortcuts.push("Desktop");
            }
            if st.create_start_menu {
                shortcuts.push("Start Menu");
            }
            shortcuts.push("Win+R -> mybrowser");
            draw_text_rect(
                hdc,
                s(52),
                s(228),
                s(508),
                s(250),
                &format!("Akses cepat: {}", shortcuts.join(", ")),
                st.font_small,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            draw_text_rect(
                hdc,
                s(52),
                s(260),
                s(508),
                s(284),
                "Hapus kapan saja melalui Settings -> Apps -> Installed apps.",
                st.font_small,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        Page::DoneErr => {
            draw_round_box(
                hdc,
                s(28),
                s(132),
                s(532),
                s(310),
                s(10),
                pal.surface,
                pal.border,
                1,
            );
            draw_status_badge_circle(hdc, s(52), s(156), s(26), pal.status_err, pal.is_dark, false);
            draw_text_rect(
                hdc,
                s(90),
                s(154),
                s(508),
                s(182),
                "Tidak dapat memasang MyBrowser",
                st.font_label,
                pal.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            draw_text_rect(
                hdc,
                s(52),
                s(198),
                s(508),
                s(268),
                &st.error_text,
                st.font_body,
                pal.text_secondary,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
            );
            draw_text_rect(
                hdc,
                s(52),
                s(272),
                s(508),
                s(294),
                "Klik Kembali untuk memilih folder lain atau mencoba lagi.",
                st.font_small,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
    }

    unsafe {
        let _ = BitBlt(hdc_screen, 0, 0, w, h, Some(hdc), 0, 0, SRCCOPY);
        let _ = SelectObject(hdc, old_bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(hdc);
    }
}

#[cfg(target_os = "windows")]
fn draw_owner_control(dis: &DRAWITEMSTRUCT, st: &InstallerUi) {
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let id = dis.CtlID as usize;
    let selected = (dis.itemState.0 & ODS_SELECTED.0) != 0;
    let focused = (dis.itemState.0 & ODS_FOCUS.0) != 0;
    let disabled = (dis.itemState.0 & ODS_DISABLED.0) != 0;
    let prop_w = to_wide(PROP_HOVERED);
    let hovered = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetPropW(dis.hwndItem, PCWSTR(prop_w.as_ptr())).0
            != null_mut()
    };

    let pal = st.pal;
    let s = |px: i32| st.s(px);

    // Owner-drawn modern checkbox rows.
    if id == ID_CHK_DESKTOP || id == ID_CHK_START_MENU || id == ID_CHK_LAUNCH {
        let checked = match id {
            ID_CHK_DESKTOP => st.create_desktop,
            ID_CHK_START_MENU => st.create_start_menu,
            _ => st.launch_after,
        };
        let label = match id {
            ID_CHK_DESKTOP => "Buat shortcut di Desktop",
            ID_CHK_START_MENU => "Tambahkan ke Start Menu",
            _ => "Jalankan MyBrowser setelah selesai",
        };
        unsafe {
            FillRect(hdc, &rc, st.brush_surface);
        }
        let bg = if hovered || focused {
            pal.surface_hover
        } else {
            pal.surface
        };
        draw_round_box(hdc, rc.left, rc.top, rc.right, rc.bottom, s(6), bg, bg, 0);
        if focused {
            draw_round_box(
                hdc,
                rc.left + 1,
                rc.top + 1,
                rc.right - 1,
                rc.bottom - 1,
                s(6),
                bg,
                pal.focus_ring,
                1,
            );
        }

        let box_sz = s(17);
        let bx = rc.left + s(8);
        let by = rc.top + ((rc.bottom - rc.top) - box_sz) / 2;
        if checked {
            draw_round_box(
                hdc,
                bx,
                by,
                bx + box_sz,
                by + box_sz,
                s(4),
                pal.accent,
                pal.accent,
                0,
            );
            // Crisp white checkmark.
            let pen = unsafe { CreatePen(PS_SOLID, s(2).max(2), pal.accent_text) };
            let old = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
            unsafe {
                let _ = MoveToEx(hdc, bx + s(4), by + s(9), None);
                let _ = LineTo(hdc, bx + s(7), by + s(12));
                let _ = LineTo(hdc, bx + s(13), by + s(5));
                let _ = SelectObject(hdc, old);
                let _ = DeleteObject(HGDIOBJ(pen.0));
            }
        } else {
            draw_round_box(
                hdc,
                bx,
                by,
                bx + box_sz,
                by + box_sz,
                s(4),
                pal.surface,
                if hovered { pal.accent } else { pal.border },
                1,
            );
        }

        unsafe {
            SetBkMode(hdc, TRANSPARENT);
        }
        draw_text_rect(
            hdc,
            bx + box_sz + s(10),
            rc.top,
            rc.right - s(8),
            rc.bottom,
            label,
            st.font_body,
            pal.text_primary,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        return;
    }

    // Owner-drawn rounded buttons.
    let is_primary = id == ID_BTN_PRIMARY;
    let is_small = id == ID_BTN_WEBVIEW2;
    let parent_bg = pal.bg;
    let bg_brush = unsafe { CreateSolidBrush(parent_bg) };
    unsafe {
        FillRect(hdc, &rc, bg_brush);
        let _ = DeleteObject(HGDIOBJ(bg_brush.0));
    }

    let (fill, border, fg) = if is_primary {
        let f = if disabled {
            pal.accent_disabled
        } else if selected {
            pal.accent_pressed
        } else if hovered {
            pal.accent_hover
        } else {
            pal.accent
        };
        (f, if focused { pal.focus_ring } else { f }, pal.accent_text)
    } else if id == ID_BTN_WEBVIEW2 {
        let f = if selected {
            pal.surface_pressed
        } else if hovered {
            pal.surface_hover
        } else {
            pal.surface
        };
        (f, pal.status_warn, pal.status_warn)
    } else {
        let f = if selected {
            pal.surface_pressed
        } else if hovered {
            pal.surface_hover
        } else {
            pal.surface
        };
        (f, if focused { pal.focus_ring } else { pal.border }, pal.text_primary)
    };

    let rad = if is_small { s(6) } else { s(8) };
    let border_w = if focused { 2 } else { 1 };
    let inset = if focused { 1 } else { 0 };
    draw_round_box(
        hdc,
        rc.left + inset,
        rc.top + inset,
        rc.right - inset,
        rc.bottom - inset,
        rad,
        fill,
        border,
        border_w,
    );

    let text = unsafe {
        let len = GetWindowTextLengthW(dis.hwndItem);
        if len > 0 {
            let mut buf = vec![0u16; (len as usize) + 1];
            let n = GetWindowTextW(dis.hwndItem, &mut buf);
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        }
    };
    unsafe {
        SetBkMode(hdc, TRANSPARENT);
    }
    draw_text_rect(
        hdc,
        rc.left,
        rc.top,
        rc.right,
        rc.bottom,
        &text,
        if is_small { st.font_small } else { st.font_label },
        fg,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}

#[cfg(target_os = "windows")]
fn draw_status_badge_circle(
    hdc: HDC,
    x: i32,
    y: i32,
    size: i32,
    color: COLORREF,
    is_dark: bool,
    is_ok: bool,
) {
    let brush = unsafe { CreateSolidBrush(color) };
    let pen = unsafe { CreatePen(PS_SOLID, 1, color) };
    let old_b = unsafe { SelectObject(hdc, HGDIOBJ(brush.0)) };
    let old_p = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
    unsafe {
        let _ = Ellipse(hdc, x, y, x + size, y + size);
        let _ = SelectObject(hdc, old_b);
        let _ = SelectObject(hdc, old_p);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }

    let glyph_color = if is_dark {
        rgb(14, 19, 29)
    } else {
        rgb(255, 255, 255)
    };
    let glyph_pen = unsafe { CreatePen(PS_SOLID, 2, glyph_color) };
    let old_gp = unsafe { SelectObject(hdc, HGDIOBJ(glyph_pen.0)) };
    unsafe {
        if is_ok {
            let _ = MoveToEx(hdc, x + size * 27 / 100, y + size * 52 / 100, None);
            let _ = LineTo(hdc, x + size * 43 / 100, y + size * 68 / 100);
            let _ = LineTo(hdc, x + size * 74 / 100, y + size * 34 / 100);
        } else {
            let _ = MoveToEx(hdc, x + size * 34 / 100, y + size * 34 / 100, None);
            let _ = LineTo(hdc, x + size * 66 / 100, y + size * 66 / 100);
            let _ = MoveToEx(hdc, x + size * 66 / 100, y + size * 34 / 100, None);
            let _ = LineTo(hdc, x + size * 34 / 100, y + size * 66 / 100);
        }
        let _ = SelectObject(hdc, old_gp);
        let _ = DeleteObject(HGDIOBJ(glyph_pen.0));
    }
}

#[cfg(target_os = "windows")]
fn draw_round_box(
    hdc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
    fill: COLORREF,
    border: COLORREF,
    border_w: i32,
) {
    let brush = unsafe { CreateSolidBrush(fill) };
    let old_b = unsafe { SelectObject(hdc, HGDIOBJ(brush.0)) };
    let pen = unsafe {
        CreatePen(
            PS_SOLID,
            if border_w > 0 { border_w } else { 1 },
            if border_w > 0 { border } else { fill },
        )
    };
    let old_p = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
    unsafe {
        let _ = RoundRect(hdc, left, top, right, bottom, radius * 2, radius * 2);
        let _ = SelectObject(hdc, old_b);
        let _ = SelectObject(hdc, old_p);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

#[cfg(target_os = "windows")]
fn fill_rect_color(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32, color: COLORREF) {
    let rc = RECT {
        left,
        top,
        right,
        bottom,
    };
    let brush = unsafe { CreateSolidBrush(color) };
    unsafe {
        FillRect(hdc, &rc, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

#[cfg(target_os = "windows")]
fn draw_text_rect(
    hdc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    text: &str,
    font: HFONT,
    color: COLORREF,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut rc = RECT {
        left,
        top,
        right,
        bottom,
    };
    unsafe {
        let old_f = SelectObject(hdc, HGDIOBJ(font.0));
        SetTextColor(hdc, color);
        let _ = DrawTextW(hdc, &mut wide, &mut rc, flags);
        let _ = SelectObject(hdc, old_f);
    }
}

#[cfg(target_os = "windows")]
fn make_font(face: &str, px_height: i32, weight: i32) -> HFONT {
    let face_w = to_wide(face);
    unsafe {
        CreateFontW(
            -px_height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            ((DEFAULT_PITCH.0) | (FF_SWISS.0)) as u32,
            PCWSTR(face_w.as_ptr()),
        )
    }
}

#[cfg(target_os = "windows")]
fn build_alpha_blended_logo_bgra(
    rgba: &[u8],
    src_size: i32,
    dst_size: i32,
    bg_rgb: (u8, u8, u8),
) -> Vec<u8> {
    let dst_u = dst_size.max(1) as usize;
    let src_u = src_size.max(1) as usize;
    let mut out = vec![0u8; dst_u * dst_u * 4];
    if rgba.len() < src_u * src_u * 4 {
        return out;
    }

    for dy in 0..dst_u {
        let sy = (dy as f32 + 0.5) * (src_u as f32 / dst_u as f32) - 0.5;
        let y0 = sy.floor().clamp(0.0, (src_u - 1) as f32) as usize;
        let y1 = (y0 + 1).min(src_u - 1);
        let fy = (sy - y0 as f32).clamp(0.0, 1.0);
        for dx in 0..dst_u {
            let sx = (dx as f32 + 0.5) * (src_u as f32 / dst_u as f32) - 0.5;
            let x0 = sx.floor().clamp(0.0, (src_u - 1) as f32) as usize;
            let x1 = (x0 + 1).min(src_u - 1);
            let fx = (sx - x0 as f32).clamp(0.0, 1.0);

            let sample = |x: usize, y: usize, c: usize| -> f32 {
                rgba[(y * src_u + x) * 4 + c] as f32
            };
            let bilerp = |c: usize| -> f32 {
                let top = sample(x0, y0, c) * (1.0 - fx) + sample(x1, y0, c) * fx;
                let bot = sample(x0, y1, c) * (1.0 - fx) + sample(x1, y1, c) * fx;
                top * (1.0 - fy) + bot * fy
            };
            let a = (bilerp(3) / 255.0).clamp(0.0, 1.0);
            let r = (bilerp(0) * a + bg_rgb.0 as f32 * (1.0 - a)).round() as u8;
            let g = (bilerp(1) * a + bg_rgb.1 as f32 * (1.0 - a)).round() as u8;
            let b = (bilerp(2) * a + bg_rgb.2 as f32 * (1.0 - a)).round() as u8;
            let idx = (dy * dst_u + dx) * 4;
            out[idx] = b;
            out[idx + 1] = g;
            out[idx + 2] = r;
            out[idx + 3] = 255;
        }
    }
    out
}

#[cfg(target_os = "windows")]
fn browse_folder(owner: HWND, start_dir: &Path) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        let _ = dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
        let title_w = to_wide("Pilih Folder Instalasi MyBrowser");
        let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));
        let ok_w = to_wide("Pilih Folder");
        let _ = dialog.SetOkButtonLabel(PCWSTR(ok_w.as_ptr()));

        let initial_existing = if start_dir.is_dir() {
            Some(start_dir)
        } else {
            start_dir.parent().filter(|p| p.is_dir())
        };
        if let Some(dir) = initial_existing {
            let dir_w = to_wide(&dir.to_string_lossy());
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                PCWSTR(dir_w.as_ptr()),
                None,
            ) {
                let _ = dialog.SetFolder(&item);
            }
        }

        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let raw: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const c_void));
        path_str.map(PathBuf::from)
    }
}

#[cfg(target_os = "windows")]
fn set_ctrl_text(hwnd: HWND, text: &str) {
    let w = to_wide(text);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
    }
}

// ---------- Registry & Shell Helpers ----------

#[cfg(target_os = "windows")]
fn register_app(
    install_dir: &Path,
    app_path: &Path,
    ico_path: &Path,
    uninst_path: &Path,
    estimated_kb: u32,
) -> Result<(), String> {
    let app_str = app_path.to_string_lossy();
    let dir_str = install_dir.to_string_lossy();
    let icon_loc = format!("{},0", app_str);
    let ico_file_str = format!("{},0", ico_path.to_string_lossy());
    let uninst_cmd = format!("\"{}\" --uninstall", uninst_path.to_string_lossy());
    let open_cmd = format!("\"{}\" \"%1\"", app_str);

    reg_set_sz(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "DisplayName", APP_NAME)?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        UNINSTALL_REG_KEY,
        "DisplayVersion",
        APP_VERSION,
    )?;
    reg_set_sz(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "Publisher", APP_NAME)?;
    reg_set_sz(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "DisplayIcon", &icon_loc)?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        UNINSTALL_REG_KEY,
        "InstallLocation",
        &dir_str,
    )?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        UNINSTALL_REG_KEY,
        "UninstallString",
        &uninst_cmd,
    )?;
    reg_set_dword(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "NoModify", 1)?;
    reg_set_dword(HKEY_CURRENT_USER, UNINSTALL_REG_KEY, "NoRepair", 1)?;
    reg_set_dword(
        HKEY_CURRENT_USER,
        UNINSTALL_REG_KEY,
        "EstimatedSize",
        estimated_kb,
    )?;

    reg_set_sz(HKEY_CURRENT_USER, APP_PATHS_REG_KEY, "", &app_str)?;
    reg_set_sz(HKEY_CURRENT_USER, APP_PATHS_REG_KEY, "Path", &dir_str)?;

    reg_set_sz(HKEY_CURRENT_USER, URL_ASSOC_KEY, "", "MyBrowser Web Document")?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        &format!(r"{URL_ASSOC_KEY}\DefaultIcon"),
        "",
        &ico_file_str,
    )?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        &format!(r"{URL_ASSOC_KEY}\shell\open\command"),
        "",
        &open_cmd,
    )?;

    reg_set_sz(HKEY_CURRENT_USER, START_MENU_INTERNET_KEY, "", APP_NAME)?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        &format!(r"{START_MENU_INTERNET_KEY}\DefaultIcon"),
        "",
        &icon_loc,
    )?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        &format!(r"{START_MENU_INTERNET_KEY}\shell\open\command"),
        "",
        &format!("\"{app_str}\""),
    )?;
    let cap_key = format!(r"{START_MENU_INTERNET_KEY}\Capabilities");
    reg_set_sz(HKEY_CURRENT_USER, &cap_key, "ApplicationName", APP_NAME)?;
    reg_set_sz(
        HKEY_CURRENT_USER,
        &cap_key,
        "ApplicationDescription",
        "Browser ringan berbasis Rust & WebView2 dengan Shields lokal.",
    )?;
    reg_set_sz(HKEY_CURRENT_USER, &cap_key, "ApplicationIcon", &icon_loc)?;
    let url_assoc = format!(r"{cap_key}\URLAssociations");
    reg_set_sz(HKEY_CURRENT_USER, &url_assoc, "http", "MyBrowserHTML")?;
    reg_set_sz(HKEY_CURRENT_USER, &url_assoc, "https", "MyBrowserHTML")?;
    let file_assoc = format!(r"{cap_key}\FileAssociations");
    reg_set_sz(HKEY_CURRENT_USER, &file_assoc, ".htm", "MyBrowserHTML")?;
    reg_set_sz(HKEY_CURRENT_USER, &file_assoc, ".html", "MyBrowserHTML")?;

    reg_set_sz(
        HKEY_CURRENT_USER,
        REGISTERED_APPS_KEY,
        APP_NAME,
        &cap_key,
    )?;

    Ok(())
}

fn write_file_checked(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = fs::File::create(path)
        .map_err(|e| format!("Gagal menulis {}: {e}", path.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("Gagal menyimpan {}: {e}", path.display()))?;
    f.sync_all()
        .map_err(|e| format!("Gagal sinkronisasi {}: {e}", path.display()))?;
    Ok(())
}

fn stop_running_mybrowser() {
    let _ = Command::new("taskkill")
        .args(["/IM", APP_EXE_NAME, "/T"])
        .status();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", APP_EXE_NAME, "/T"])
        .status();
    std::thread::sleep(std::time::Duration::from_millis(200));
}

#[cfg(target_os = "windows")]
fn detect_webview2_version() -> Option<String> {
    let keys = [
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
        (
            HKEY_LOCAL_MACHINE,
            format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
        (
            HKEY_CURRENT_USER,
            format!(r"Software\Microsoft\EdgeUpdate\Clients\{WEBVIEW2_CLIENT_GUID}"),
        ),
    ];
    for (root, subkey) in keys {
        if let Some(pv) = reg_read_sz(root, &subkey, "pv") {
            if !pv.is_empty() && pv != "0.0.0.0" {
                return Some(pv);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(target_os = "windows")]
fn reg_set_sz(root: HKEY, subkey: &str, name: &str, value: &str) -> Result<(), String> {
    let sub_w = to_wide(subkey);
    let name_w = to_wide(name);
    let val_w = to_wide(value);
    let bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(val_w.as_ptr() as *const u8, val_w.len() * 2) };
    let mut hkey = HKEY::default();
    let err = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(sub_w.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("Gagal membuka registry {subkey}: {err:?}"));
    }
    let set_err = unsafe {
        RegSetValueExW(
            hkey,
            if name.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(name_w.as_ptr())
            },
            None,
            REG_SZ,
            Some(bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if set_err != ERROR_SUCCESS {
        return Err(format!("Gagal menyimpan registry {subkey}\\{name}: {set_err:?}"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn reg_set_dword(root: HKEY, subkey: &str, name: &str, value: u32) -> Result<(), String> {
    let sub_w = to_wide(subkey);
    let name_w = to_wide(name);
    let bytes = value.to_le_bytes();
    let mut hkey = HKEY::default();
    let err = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(sub_w.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("Gagal membuka registry {subkey}: {err:?}"));
    }
    let set_err = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            REG_DWORD,
            Some(&bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if set_err != ERROR_SUCCESS {
        return Err(format!("Gagal menyimpan DWORD {subkey}\\{name}: {set_err:?}"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn reg_read_sz(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let sub_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = HKEY::default();
    let err = unsafe { RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), None, KEY_READ, &mut hkey) };
    if err != ERROR_SUCCESS {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut byte_len = (buf.len() * 2) as u32;
    let q_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q_err != ERROR_SUCCESS {
        return None;
    }
    let units = (byte_len as usize) / 2;
    let end = buf[..units.min(buf.len())]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(units.min(buf.len()));
    Some(String::from_utf16_lossy(&buf[..end]))
}

#[cfg(target_os = "windows")]
fn reg_delete_tree(root: HKEY, subkey: &str) {
    let sub_w = to_wide(subkey);
    unsafe {
        let _ = RegDeleteTreeW(root, PCWSTR(sub_w.as_ptr()));
    }
}

#[cfg(target_os = "windows")]
fn reg_delete_value(root: HKEY, subkey: &str, name: &str) {
    let sub_w = to_wide(subkey);
    let name_w = to_wide(name);
    let mut hkey = HKEY::default();
    let err = unsafe { RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), None, KEY_SET_VALUE, &mut hkey) };
    if err == ERROR_SUCCESS {
        unsafe {
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

#[cfg(target_os = "windows")]
fn known_folder_path(folder_id: &windows::core::GUID) -> Option<PathBuf> {
    let raw: PWSTR = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None).ok()? };
    let text = unsafe { raw.to_string().ok() };
    unsafe { CoTaskMemFree(Some(raw.0 as *const _)) };
    text.map(PathBuf::from)
}

#[cfg(target_os = "windows")]
fn create_shortcut(
    lnk_path: &Path,
    target: &Path,
    work_dir: &Path,
    icon_path: &Path,
    desc: &str,
) -> Result<(), String> {
    let target_w = to_wide(&target.to_string_lossy());
    let dir_w = to_wide(&work_dir.to_string_lossy());
    let icon_w = to_wide(&icon_path.to_string_lossy());
    let desc_w = to_wide(desc);
    let lnk_w = to_wide(&lnk_path.to_string_lossy());

    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("CoCreateInstance ShellLink: {e}"))?;
        let _ = link.SetPath(PCWSTR(target_w.as_ptr()));
        let _ = link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()));
        let _ = link.SetIconLocation(PCWSTR(icon_w.as_ptr()), 0);
        let _ = link.SetDescription(PCWSTR(desc_w.as_ptr()));
        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("Cast IPersistFile: {e}"))?;
        persist
            .Save(PCWSTR(lnk_w.as_ptr()), true)
            .map_err(|e| format!("Save shortcut: {e}"))?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn shell_open(target: &str) {
    let verb = to_wide("open");
    let target_w = to_wide(target);
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(target_os = "windows")]
fn msg_box(
    title: &str,
    body: &str,
    flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) {
    let t = to_wide(title);
    let b = to_wide(body);
    unsafe {
        let _ = MessageBoxW(None, PCWSTR(b.as_ptr()), PCWSTR(t.as_ptr()), flags);
    }
}

#[cfg(target_os = "windows")]
fn msg_box_yes_no(
    title: &str,
    body: &str,
    flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) -> bool {
    let t = to_wide(title);
    let b = to_wide(body);
    unsafe { MessageBoxW(None, PCWSTR(b.as_ptr()), PCWSTR(t.as_ptr()), MB_YESNO | flags) == IDYES }
}
