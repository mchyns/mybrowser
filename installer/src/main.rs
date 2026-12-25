#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::ERROR_SUCCESS;
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED,
    SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderPath, ShellExecuteW, ShellLink,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING,
    MB_OK, MB_YESNO, MessageBoxW, SW_SHOWNORMAL,
};
#[cfg(target_os = "windows")]
use windows::core::{Interface, PCWSTR, PWSTR};

const APP_NAME: &str = "MyBrowser";
const APP_VERSION: &str = "0.1.0";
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

const UNINSTALL_REG_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MyBrowser";
const APP_PATHS_REG_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\App Paths\mybrowser.exe";
const REGISTERED_APPS_KEY: &str = r"Software\RegisteredApplications";
const START_MENU_INTERNET_KEY: &str = r"Software\Clients\StartMenuInternet\MyBrowser";
const URL_ASSOC_KEY: &str = r"Software\Classes\MyBrowserHTML";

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
                msg_box(
                    "Gagal Menghapus MyBrowser",
                    &err,
                    MB_OK | MB_ICONERROR,
                );
            }
            std::process::exit(1);
        }
        return;
    }

    let silent = args.iter().any(|a| a == "--silent");
    if let Err(err) = install(silent, &exe_path) {
        if !silent {
            msg_box("Gagal Memasang MyBrowser", &err, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }
}

#[cfg(target_os = "windows")]
fn verify_payload() -> bool {
    let app_ok = EMBEDDED_APP_EXE.len() > 100_000 && EMBEDDED_APP_EXE.starts_with(b"MZ");
    let dll_ok = EMBEDDED_LOADER_DLL.len() > 10_000 && EMBEDDED_LOADER_DLL.starts_with(b"MZ");
    let ico_ok = EMBEDDED_ICON.len() > 1_000 && EMBEDDED_ICON.starts_with(&[0, 0, 1, 0]);
    let wv2_ver = detect_webview2_version();
    let install_dir = default_install_dir();
    let valid = app_ok && dll_ok && ico_ok;
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(std::env::temp_dir().join("mybrowser_setup_verify.txt"))
    {
        let _ = writeln!(
            f,
            "ok={valid}\napp_bytes={}\ndll_bytes={}\nico_bytes={}\nwebview2={}\ninstall_dir={}",
            EMBEDDED_APP_EXE.len(),
            EMBEDDED_LOADER_DLL.len(),
            EMBEDDED_ICON.len(),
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

#[cfg(target_os = "windows")]
fn install(silent: bool, self_exe: &Path) -> Result<(), String> {
    if detect_webview2_version().is_none() {
        if !silent {
            let open_page = msg_box_yes_no(
                "WebView2 Runtime Belum Terpasang",
                "MyBrowser memerlukan Microsoft Edge WebView2 Runtime.\n\nBuka halaman unduhan resmi Microsoft sekarang?",
                MB_ICONWARNING,
            );
            if open_page {
                shell_open(WEBVIEW2_DOWNLOAD_URL);
            }
        }
        return Err("Microsoft Edge WebView2 Runtime tidak ditemukan di PC ini.".into());
    }

    let install_dir = default_install_dir();
    if !silent {
        let proceed = msg_box_yes_no(
            "Pasang MyBrowser",
            &format!(
                "Pasang MyBrowser v{APP_VERSION} di:\n{}\n\nTermasuk shortcut Start Menu, Desktop, menu Uninstall di Settings Windows, dan registrasi browser default.\n\nLanjutkan pemasangan?",
                install_dir.display()
            ),
            MB_ICONQUESTION,
        );
        if !proceed {
            return Ok(());
        }
    }

    stop_running_mybrowser();

    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", install_dir.display()))?;

    let app_path = install_dir.join(APP_EXE_NAME);
    let dll_path = install_dir.join(LOADER_DLL_NAME);
    let ico_path = install_dir.join(ICON_NAME);
    let uninst_path = install_dir.join(UNINSTALL_EXE_NAME);

    write_file_checked(&app_path, EMBEDDED_APP_EXE)?;
    write_file_checked(&dll_path, EMBEDDED_LOADER_DLL)?;
    write_file_checked(&ico_path, EMBEDDED_ICON)?;

    if self_exe.is_file() && self_exe != uninst_path {
        fs::copy(self_exe, &uninst_path)
            .map_err(|e| format!("Gagal menyalin uninstaller: {e}"))?;
    }

    // Create Start Menu and Desktop shortcuts using native COM IShellLinkW.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if let Some(programs_dir) = known_folder_path(&FOLDERID_Programs) {
        let lnk = programs_dir.join("MyBrowser.lnk");
        let _ = create_shortcut(&lnk, &app_path, &install_dir, &ico_path, "MyBrowser Web Browser");
    }
    if let Some(desktop_dir) = known_folder_path(&FOLDERID_Desktop) {
        let lnk = desktop_dir.join("MyBrowser.lnk");
        let _ = create_shortcut(&lnk, &app_path, &install_dir, &ico_path, "MyBrowser Web Browser");
    }
    unsafe {
        CoUninitialize();
    }

    let total_kb = ((EMBEDDED_APP_EXE.len() + EMBEDDED_LOADER_DLL.len() + EMBEDDED_ICON.len())
        / 1024) as u32
        + 6400;

    register_app(&install_dir, &app_path, &ico_path, &uninst_path, total_kb)?;

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    if !silent {
        let launch = msg_box_yes_no(
            "MyBrowser Berhasil Dipasang",
            &format!(
                "MyBrowser v{APP_VERSION} telah terpasang di:\n{}\n\nAnda dapat membukanya dari Start Menu, Desktop, atau Win+R -> mybrowser.\nUntuk menghapus kapan saja, buka Settings -> Apps -> Installed apps.\n\nJalankan MyBrowser sekarang?",
                install_dir.display()
            ),
            MB_ICONINFORMATION,
        );
        if launch {
            let _ = Command::new(&app_path).current_dir(&install_dir).spawn();
        }
    }

    Ok(())
}

#[cfg(target_os = "windows")]
fn uninstall(silent: bool) -> Result<(), String> {
    let install_dir = default_install_dir();
    if !silent {
        let proceed = msg_box_yes_no(
            "Hapus MyBrowser",
            "Hapus aplikasi MyBrowser dari PC ini?\n\nData bookmark, riwayat, ekstensi, dan pengaturan Anda tidak akan dihapus kecuali Anda menyetujuinya pada langkah berikutnya.",
            MB_ICONWARNING | MB_DEFBUTTON2,
        );
        if !proceed {
            return Ok(());
        }
    }

    stop_running_mybrowser();

    // Remove Start Menu and Desktop shortcuts.
    if let Some(programs_dir) = known_folder_path(&FOLDERID_Programs) {
        let _ = fs::remove_file(programs_dir.join("MyBrowser.lnk"));
    }
    if let Some(desktop_dir) = known_folder_path(&FOLDERID_Desktop) {
        let _ = fs::remove_file(desktop_dir.join("MyBrowser.lnk"));
    }

    // Remove HKCU registry entries cleanly.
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

    // Schedule removal of install_dir after this uninstaller process exits.
    if install_dir.exists() {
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

    // 1. Installed Apps / Add or Remove Programs.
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

    // 2. App Paths (enables Win+R -> mybrowser).
    reg_set_sz(HKEY_CURRENT_USER, APP_PATHS_REG_KEY, "", &app_str)?;
    reg_set_sz(HKEY_CURRENT_USER, APP_PATHS_REG_KEY, "Path", &dir_str)?;

    // 3. Browser ProgID & Default Apps registration (HKCU, no Admin needed).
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
    std::thread::sleep(std::time::Duration::from_millis(600));
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", APP_EXE_NAME, "/T"])
        .status();
    std::thread::sleep(std::time::Duration::from_millis(250));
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
    let mut buf = [0u16; 256];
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
fn msg_box(title: &str, body: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) {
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
