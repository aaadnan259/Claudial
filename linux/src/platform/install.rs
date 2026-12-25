//! Self-installer (`--install` / `--uninstall`), embedded Dark/Light app icons,
//! and live desktop-entry icon switching when `icon_theme` changes.

use crate::config::{Store, data_dir, home_dir, xdg_data_home};
use crate::data::fetch::curl_available;
use crate::platform::{autostart, single_instance};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ICON_DARK_PNG: &[u8] = include_bytes!("../../../docs/images/icon-dark.png");
pub const ICON_LIGHT_PNG: &[u8] = include_bytes!("../../../docs/images/icon-light.png");

pub const GNOME_EXT_UUID: &str = "claudial@aaadnan259.github.io";
const GNOME_EXT_META: &str = include_str!("../../gnome-extension/claudial@aaadnan259.github.io/metadata.json");
const GNOME_EXT_JS: &str = include_str!("../../gnome-extension/claudial@aaadnan259.github.io/extension.js");
const GNOME_EXT_CSS: &str = include_str!("../../gnome-extension/claudial@aaadnan259.github.io/stylesheet.css");

pub fn gnome_ext_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CUW_INSTALL_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(d).join("gnome-shell/extensions").join(GNOME_EXT_UUID);
    }
    xdg_data_home().join("gnome-shell/extensions").join(GNOME_EXT_UUID)
}

fn is_gnome_session() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .contains("gnome")
}

/// Installs the GNOME Shell extension files. Returns `true` if the user needs to log out
/// and back in once for GNOME Shell (Wayland) to discover the brand-new extension.
fn install_gnome_extension(test_mode: bool) -> bool {
    let dir = gnome_ext_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let _ = fs::write(dir.join("metadata.json"), GNOME_EXT_META);
    let _ = fs::write(dir.join("extension.js"), GNOME_EXT_JS);
    let _ = fs::write(dir.join("stylesheet.css"), GNOME_EXT_CSS);
    if test_mode || !is_gnome_session() {
        return false;
    }
    let enabled_now = Command::new("gnome-extensions")
        .args(["enable", GNOME_EXT_UUID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if enabled_now {
        return false;
    }
    // On Wayland, GNOME Shell discovers newly added user extensions at next login.
    // Pre-add the UUID to enabled-extensions so it activates automatically after re-login.
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.shell", "enabled-extensions"])
        .output()
        && out.status.success()
    {
        let cur = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !cur.contains(GNOME_EXT_UUID) {
            let next = if cur == "@as []" || cur == "[]" {
                format!("['{GNOME_EXT_UUID}']")
            } else if let Some(prefix) = cur.strip_suffix(']') {
                format!("{prefix}, '{GNOME_EXT_UUID}']")
            } else {
                cur
            };
            let _ = Command::new("gsettings")
                .args(["set", "org.gnome.shell", "enabled-extensions", &next])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    true
}

/// True when GNOME is set to ignore all user-installed extensions, which keeps ours off.
fn user_extensions_disabled() -> bool {
    Command::new("gsettings")
        .args(["get", "org.gnome.shell", "disable-user-extensions"])
        .output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
}

pub fn bin_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CUW_INSTALL_BIN_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(d);
    }
    home_dir().join(".local").join("bin")
}

pub fn installed_bin() -> PathBuf {
    bin_dir().join("claudial")
}

pub fn apps_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CUW_INSTALL_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(d).join("applications");
    }
    xdg_data_home().join("applications")
}

pub fn icons_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CUW_INSTALL_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(d).join("icons/hicolor/512x512/apps");
    }
    xdg_data_home().join("icons/hicolor/512x512/apps")
}

pub fn desktop_entry_path() -> PathBuf {
    apps_dir().join("claudial.desktop")
}

pub fn icon_name_for(icon_theme: &str) -> &'static str {
    if icon_theme == "light" {
        "claudial-light"
    } else {
        "claudial-dark"
    }
}

/// Best executable path to record in `.desktop` / autostart files.
pub fn preferred_exec_path() -> String {
    let local = installed_bin();
    if local.is_file() {
        return local.display().to_string();
    }
    if Path::new("/usr/bin/claudial").is_file() {
        return "/usr/bin/claudial".into();
    }
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "claudial".into())
}

pub fn write_icons(icon_theme: &str) -> std::io::Result<()> {
    let dir = icons_dir();
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("claudial-dark.png"), ICON_DARK_PNG)?;
    fs::write(dir.join("claudial-light.png"), ICON_LIGHT_PNG)?;
    let chosen = if icon_theme == "light" { ICON_LIGHT_PNG } else { ICON_DARK_PNG };
    fs::write(dir.join("claudial.png"), chosen)?;
    Ok(())
}

fn write_desktop_entry(exec_path: &str, icon_theme: &str) -> std::io::Result<()> {
    let p = desktop_entry_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    let icon = icon_name_for(icon_theme);
    let exec = autostart::desktop_exec(exec_path);
    let body = format!(
        "[Desktop Entry]\n\
         Version=1.0\n\
         Type=Application\n\
         Name=Claudial\n\
         GenericName=Claude Usage Monitor\n\
         Comment=Your Claude plan limits, always in view\n\
         Exec={exec}\n\
         Icon={icon}\n\
         Terminal=false\n\
         Categories=Utility;Monitor;\n\
         Keywords=claude;anthropic;usage;limits;ai;\n\
         StartupWMClass=claudial\n\
         StartupNotify=false\n"
    );
    fs::write(&p, body)
}

fn refresh_icon_cache() {
    // icons_dir() is .../icons/hicolor/512x512/apps -> 2 parents up is .../icons/hicolor
    let base = icons_dir()
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf);
    if let Some(hicolor) = base
        && hicolor.join("index.theme").is_file()
    {
        let _ = Command::new("gtk-update-icon-cache")
            .args(["-q", "-f", "-t"])
            .arg(&hicolor)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

/// Applies the Dark/Light app icon choice to the user's installed icons, `.desktop` file,
/// and autostart entry (if present). Demo runs never call this.
pub fn apply_app_icon(icon_theme: &str) {
    let _ = write_icons(icon_theme);
    let icon = icon_name_for(icon_theme);
    if desktop_entry_path().is_file() {
        let exec = preferred_exec_path();
        let _ = write_desktop_entry(&exec, icon_theme);
    }
    if autostart::is_enabled() {
        let exec = preferred_exec_path();
        let _ = autostart::set_enabled(true, &exec, icon);
    }
    refresh_icon_cache();
}

pub fn install() -> i32 {
    let test_mode = std::env::var_os("CUW_INSTALL_TEST").is_some();
    let store = Store::load(false);
    let icon_theme = store.icon_theme();
    let icon = icon_name_for(icon_theme);

    if !test_mode && single_instance::send_command("quit") {
        // Wait for the previous instance to release its socket before launching the new copy.
        for _ in 0..50 {
            if !single_instance::socket_path().exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    let Ok(cur) = std::env::current_exe() else {
        eprintln!("Claudial: couldn't locate current executable.");
        return 1;
    };
    let dst = installed_bin();
    if let Some(parent) = dst.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        eprintln!("Claudial: couldn't create {}: {e}", parent.display());
        return 1;
    }

    // Atomic copy-and-rename so replacing a running/mapped binary never fails with ETXTBSY.
    if cur != dst {
        let tmp = dst.with_extension("tmp");
        if let Err(e) = fs::copy(&cur, &tmp) {
            eprintln!("Claudial: couldn't copy binary to {}: {e}", dst.display());
            return 1;
        }
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755));
        if let Err(e) = fs::rename(&tmp, &dst) {
            let _ = fs::remove_file(&tmp);
            eprintln!("Claudial: couldn't install binary at {}: {e}", dst.display());
            return 1;
        }
    }

    if let Err(e) = write_icons(icon_theme) {
        eprintln!("Claudial: couldn't write app icons: {e}");
        return 1;
    }
    let exec = dst.display().to_string();
    if let Err(e) = write_desktop_entry(&exec, icon_theme) {
        eprintln!("Claudial: couldn't write desktop entry: {e}");
        return 1;
    }
    if let Err(e) = autostart::set_enabled(true, &exec, icon) {
        eprintln!("Claudial: couldn't enable autostart: {e}");
    }
    let needs_relogin = if is_gnome_session() || test_mode {
        install_gnome_extension(test_mode)
    } else {
        false
    };
    refresh_icon_cache();

    println!("Installed Claudial to {}", dst.display());
    println!("  Desktop entry: {}", desktop_entry_path().display());
    println!("  Autostart:     {}", autostart::autostart_path().display());
    if is_gnome_session() || test_mode {
        println!("  GNOME ext:     {}", gnome_ext_dir().display());
    }
    println!("  Data folder:   {}", data_dir().display());

    if !test_mode {
        let mut cmd = Command::new(&dst);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let _ = cmd.spawn();
        println!("Claudial is now running in your top bar.");
        if !curl_available() {
            println!("Note: curl isn't installed, and Claudial needs it to fetch your limits.");
            println!("      On Ubuntu or Debian, install it with: sudo apt install curl");
        }
        if needs_relogin {
            println!("Note: log out and back in once for GNOME Shell to activate the native top-bar drop-down popover.");
        }
        if is_gnome_session() && user_extensions_disabled() {
            println!("Note: GNOME has user extensions switched off, so the card will open in a window.");
            println!("      Turn them on with: gsettings set org.gnome.shell disable-user-extensions false");
        }
    }
    0
}

pub fn uninstall() -> i32 {
    let test_mode = std::env::var_os("CUW_INSTALL_TEST").is_some();
    if !test_mode && single_instance::send_command("quit") {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let _ = autostart::set_enabled(false, "", "");
    let _ = fs::remove_file(desktop_entry_path());
    let idir = icons_dir();
    for f in ["claudial.png", "claudial-dark.png", "claudial-light.png"] {
        let _ = fs::remove_file(idir.join(f));
    }
    if !test_mode && is_gnome_session() {
        let _ = Command::new("gnome-extensions")
            .args(["disable", GNOME_EXT_UUID])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = fs::remove_dir_all(gnome_ext_dir());
    let _ = fs::remove_file(installed_bin());
    refresh_icon_cache();
    println!("Uninstalled Claudial.");
    println!(
        "Your settings and history were kept in {} (delete it manually if you want a full wipe).",
        data_dir().display()
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_and_uninstall_in_isolated_dirs() {
        let root = std::env::temp_dir().join(format!("cuw-linux-inst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let data = root.join("share");
        let auto = root.join("autostart");
        let cfg = root.join("cfg");
        unsafe {
            std::env::set_var("CUW_INSTALL_TEST", "1");
            std::env::set_var("CUW_INSTALL_BIN_DIR", &bin);
            std::env::set_var("CUW_INSTALL_DATA_DIR", &data);
            std::env::set_var("CUW_AUTOSTART_DIR", &auto);
            std::env::set_var("CUW_DATA_DIR", &cfg);
        }
        assert_eq!(install(), 0);
        assert!(bin.join("claudial").is_file());
        assert!(data.join("applications/claudial.desktop").is_file());
        assert!(data.join("icons/hicolor/512x512/apps/claudial-dark.png").is_file());
        assert!(data.join("icons/hicolor/512x512/apps/claudial-light.png").is_file());
        assert!(data.join("gnome-shell/extensions/claudial@aaadnan259.github.io/extension.js").is_file());
        assert!(auto.join("claudial.desktop").is_file());

        apply_app_icon("light");
        let dt = fs::read_to_string(data.join("applications/claudial.desktop")).unwrap();
        assert!(dt.contains("Icon=claudial-light"));

        assert_eq!(uninstall(), 0);
        assert!(!bin.join("claudial").exists());
        assert!(!data.join("applications/claudial.desktop").exists());
        assert!(!data.join("gnome-shell/extensions/claudial@aaadnan259.github.io").exists());
        assert!(!auto.join("claudial.desktop").exists());

        unsafe {
            std::env::remove_var("CUW_INSTALL_TEST");
            std::env::remove_var("CUW_INSTALL_BIN_DIR");
            std::env::remove_var("CUW_INSTALL_DATA_DIR");
            std::env::remove_var("CUW_AUTOSTART_DIR");
            std::env::remove_var("CUW_DATA_DIR");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
