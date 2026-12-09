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

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the card image and the single-instance socket live: `$XDG_RUNTIME_DIR` (private to
/// the user, set by every normal desktop session), else a folder only the user can open
/// (`$XDG_CACHE_HOME/claudial` or `~/.cache/claudial`, mode 0700). Never `/tmp`: another
/// user could read the card there, plant a symlink, or squat the socket name.
pub fn runtime_dir() -> PathBuf {
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(rt);
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::home_dir().join(".cache"));
    private_dir(&base.join("claudial"))
}

/// Creates `dir` (if needed) and makes it 0700, so only the user can list or open it.
pub fn private_dir(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    dir.to_path_buf()
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn private_dir_is_owner_only() {
        let base = std::env::temp_dir().join(format!("cuw-linux-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let d = private_dir(&base.join("claudial"));
        let mode = std::fs::metadata(&d).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        // An existing, more open folder is tightened too.
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&d);
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&base);
    }
}
