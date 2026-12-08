//! Linux desktop platform integrations: D-Bus StatusNotifierItem tray, notifications,
//! XDG Desktop Portal theme + logind wake events, single-instance socket, autostart,
//! installer, and CLI diagnostics.

pub mod autostart;
pub mod diagnose;
pub mod install;
pub mod notify;
pub mod portal;
pub mod shell_service;
pub mod single_instance;
pub mod tray;

use std::path::Path;
use std::process::{Command, Stdio};

pub const SETUP_GUIDE_URL: &str = "https://github.com/aaadnan259/Claudial#before-you-start";

/// Opens a URL or directory using `xdg-open` without blocking the UI thread.
pub fn open_target(target: &str) {
    let _ = Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn open_folder(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    if let Some(s) = dir.to_str() {
        open_target(s);
    }
}
