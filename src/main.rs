#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod downloads;
mod events;
mod extensions;
mod import;
mod omnibox;
mod protocols;
mod shields;
mod storage;
mod tabs;
mod updater;
#[cfg(target_os = "windows")]
mod webview_win;

fn main() {
    if let Err(err) = app::run() {
        eprintln!("mybrowser error: {err}");
        std::process::exit(1);
    }
}
